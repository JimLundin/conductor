use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use home_files::git::{self as executable, Output};
use host::log::HostSeq;
#[cfg(test)]
use host::session::SessionDirectory;
mod owned;
mod plan;
use home_files::git::{Index, Instruction};
use host::workspace::Workspace;
pub use owned::Workspaces;
use plan::{Answer, Plan, Step};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Child;
use vcs::Kept;

pub use vcs::Error as GitError;

fn failure(context: &str, error: &str) -> GitError {
    GitError::failed(context, error)
}

fn git(path: &Path, args: &[&str]) -> tokio::process::Command {
    let mut command = tokio::process::Command::new("git");
    command.current_dir(path).args([
        "--no-pager",
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "core.fsmonitor=false",
    ]);
    for key in std::env::vars_os()
        .map(|(key, _)| key)
        .filter(|key| key.to_string_lossy().starts_with("GIT_"))
    {
        command.env_remove(key);
    }
    command
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command
}

const BLOB_LIMIT: usize = 1024 * 1024;

async fn capture(
    mut child: Child,
    capture_limit: usize,
) -> Result<Output, GitError> {
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| failure("git", "missing stdout"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| failure("git", "missing stderr"))?;
    let stderr_task = tokio::spawn(async move {
        let mut bytes = Vec::new();
        stderr
            .take(8192)
            .read_to_end(&mut bytes)
            .await
            .map(|_| String::from_utf8_lossy(&bytes).into_owned())
    });
    let mut bytes = Vec::new();
    stdout
        .take(capture_limit as u64)
        .read_to_end(&mut bytes)
        .await
        .map_err(|error| failure("reading git stdout", &error.to_string()))?;
    if bytes.len() == capture_limit {
        child.kill().await.map_err(|error| {
            failure("stopping oversized git output", &error.to_string())
        })?;
    }
    let status = child
        .wait()
        .await
        .map_err(|error| failure("waiting for git", &error.to_string()))?;
    let error = stderr_task
        .await
        .map_err(|error| failure("reading git stderr", &error.to_string()))?
        .map_err(|error| failure("reading git stderr", &error.to_string()))?;
    Ok(Output {
        bytes,
        success: status.success(),
        error,
    })
}

async fn execute(
    command: &mut tokio::process::Command,
    capture_limit: usize,
) -> Result<Output, GitError> {
    let child = command
        .spawn()
        .map_err(|error| failure("starting git", &error.to_string()))?;
    tokio::time::timeout(
        Duration::from_secs(120),
        capture(child, capture_limit),
    )
    .await
    .map_err(|error| failure("git timeout", &error.to_string()))?
}

pub async fn text(path: &Path, args: &[&str]) -> Result<String, GitError> {
    executable::text(
        execute(
            &mut git(path, args),
            Output::CAPTURE_TO_SEE_AN_OVERSIZED_PATCH,
        )
        .await?,
        args.first().copied().unwrap_or("git"),
    )
}

pub async fn repository_text(
    path: &Path,
    request: Instruction,
) -> Result<String, GitError> {
    let command = executable::command(&request);
    let args: Vec<&str> = command.args.iter().map(String::as_str).collect();
    text(path, &args).await
}

pub async fn blob(path: &Path, object: &str) -> Result<Vec<u8>, GitError> {
    let mut command = git(path, &["cat-file", "blob", object]);
    let output = execute(&mut command, BLOB_LIMIT + 1).await?;
    if output.bytes.len() > BLOB_LIMIT {
        Err(failure(
            "reading git blob",
            "committed metadata exceeds 1 MiB",
        ))
    } else if output.success {
        Ok(output.bytes)
    } else {
        Err(failure("reading git blob", &output.error))
    }
}

fn canonical(path: &Path) -> Result<PathBuf, GitError> {
    std::fs::canonicalize(path).map_err(|error| {
        failure(
            &format!("canonicalizing {}", path.display()),
            &error.to_string(),
        )
    })
}

#[cfg(test)]
fn host(path: &Path) -> Result<SessionDirectory, GitError> {
    path.to_str()
        .map(|value| SessionDirectory(value.to_owned()))
        .ok_or_else(|| {
            failure("Git workspace path", "non-UTF-8 paths are unsupported")
        })
}

#[cfg(test)]
async fn git_dir(path: &Path) -> Result<PathBuf, GitError> {
    canonical(Path::new(
        &text(path, &["rev-parse", "--absolute-git-dir"]).await?,
    ))
}

fn head(workspace: &Workspace) -> String {
    executable::head(&workspace.branch)
}

#[cfg(test)]
fn snapshots(workspace: &Workspace) -> Result<String, GitError> {
    Ok(format!(
        "refs/conductor/{}/",
        host::workspace::owner(workspace)?
    ))
}

pub fn trace_removed(branch: &str, kept: &Kept) {
    let outcome = match kept {
        Kept::Local => "local",
        Kept::Pushed { .. } => "pushed",
        Kept::PushFailed { .. } => "push_failed",
    };
    tracing::info!(branch, outcome, "removed a workspace");
}

pub async fn landing_receipt(
    workspace: &Workspace,
    issue: &str,
    attempt: HostSeq,
) -> Result<Option<u64>, String> {
    run(Plan::landing_receipt(
        workspace,
        issue,
        vcs::command::IntegrationId(attempt.0.to_string()),
    ))
    .await
    .map_err(|error| error.to_string())
}

pub async fn land(
    workspace: &Workspace,
    issue: &str,
    attempt: HostSeq,
) -> Result<u64, String> {
    run(Plan::land(
        workspace,
        issue,
        vcs::command::IntegrationId(attempt.0.to_string()),
    ))
    .await
    .map_err(|error| error.to_string())
}

pub async fn push_branch(
    workspace: &Workspace,
    branch: &str,
) -> Option<(String, Result<(), String>)> {
    run(Plan::push(workspace, branch)).await.ok().flatten()
}

async fn run<T>(mut plan: Plan<'_, T>) -> Result<T, GitError> {
    let mut runner = Runner { scratch: None };
    let mut answer = None;
    loop {
        match plan.advance(answer) {
            ControlFlow::Continue((step, remaining)) => {
                plan = remaining;
                answer = Some(runner.step(step).await);
            }
            ControlFlow::Break(result) => return result,
        }
    }
}

struct Runner {
    scratch: Option<Scratch>,
}

impl Runner {
    async fn step(&mut self, step: Step) -> Result<Answer, GitError> {
        match step {
            Step::Repository { path, request } => {
                self.repository(&path, request).await
            }
            Step::OpenIndex(directory) => {
                self.scratch = Some(Scratch::create(Path::new(&directory))?);
                Ok(Answer::Done)
            }
            Step::CloseIndex => {
                self.scratch = None;
                Ok(Answer::Done)
            }
            filesystem => Self::filesystem(filesystem),
        }
    }

    async fn repository(
        &self,
        path: &str,
        request: Instruction,
    ) -> Result<Answer, GitError> {
        let output = if let Instruction::Integrate {
            branch,
            commit,
            expected,
            receipt,
        } = &request
        {
            Self::land_refs(path, branch, commit, expected, receipt).await?
        } else {
            let command = executable::command(&request);
            self.git(
                path,
                &command.args,
                command.index == Index::Scratch,
                command.identity,
            )
            .await?
        };
        Ok(Answer::Repository(executable::reply(&request, output)))
    }

    async fn land_refs(
        repository: &str,
        issue: &str,
        commit: &str,
        old: &str,
        receipt: &str,
    ) -> Result<Output, GitError> {
        let updates = format!(
            "update {issue}\0{commit}\0{old}\0create {receipt}\0{commit}\0"
        );
        let mut child =
            git(Path::new(repository), &["update-ref", "--stdin", "-z"])
                .stdin(Stdio::piped())
                .spawn()
                .map_err(|error| {
                    failure("starting git update-ref", &error.to_string())
                })?;
        let output = tokio::time::timeout(Duration::from_secs(120), async {
            let mut stdin = child
                .stdin
                .take()
                .ok_or_else(|| failure("update-ref", "missing stdin"))?;
            stdin.write_all(updates.as_bytes()).await.map_err(|error| {
                failure("writing git update-ref", &error.to_string())
            })?;
            drop(stdin);
            capture(child, Output::CAPTURE_TO_SEE_AN_OVERSIZED_PATCH).await
        })
        .await
        .map_err(|error| {
            failure("git update-ref timeout", &error.to_string())
        })??;
        Ok(output)
    }

    async fn git(
        &self,
        path: &str,
        args: &[String],
        index: bool,
        identity: bool,
    ) -> Result<Output, GitError> {
        let cwd = Path::new(path);
        let words = args.iter().map(String::as_str).collect::<Vec<_>>();
        let mut command = git(cwd, &words);
        if index {
            let scratch = self
                .scratch
                .as_ref()
                .ok_or_else(|| failure("git", "missing scratch index"))?;
            command.env("GIT_INDEX_FILE", scratch.path.join("index"));
        }
        if identity {
            command
                .env("GIT_AUTHOR_NAME", "Conductor")
                .env("GIT_AUTHOR_EMAIL", "conductor@localhost")
                .env("GIT_COMMITTER_NAME", "Conductor")
                .env("GIT_COMMITTER_EMAIL", "conductor@localhost");
        }
        execute(&mut command, Output::CAPTURE_TO_SEE_AN_OVERSIZED_PATCH).await
    }

    fn filesystem(step: Step) -> Result<Answer, GitError> {
        match step {
            Step::Canonicalize(path) => canonical(Path::new(&path))
                .map(|resolved| path_answer(&resolved)),
            Step::Relative {
                path,
                root,
                context,
            } => Path::new(&path)
                .strip_prefix(root)
                .map(path_answer)
                .map_err(|error| failure(context, &error.to_string())),
            Step::Join { root, suffix } => {
                Ok(path_answer(&Path::new(&root).join(suffix)))
            }
            Step::Parent(path) => Path::new(&path)
                .parent()
                .map(path_answer)
                .ok_or_else(|| failure("workspace", "missing parent")),
            Step::Within { path, root } => {
                Ok(Answer::Found(Path::new(&path).starts_with(root)))
            }
            Step::IsDirectory(path) => {
                directory_present(Path::new(&path)).map(Answer::Found)
            }
            Step::ReadOwner(directory) => std::fs::read_to_string(
                Path::new(&directory).join("conductor-workspace"),
            )
            .map(Answer::Text)
            .map_err(|error| {
                failure("reading workspace ownership", &error.to_string())
            }),
            Step::Repository { .. } | Step::OpenIndex(_) | Step::CloseIndex => {
                Err(failure("workspace", "unexpected filesystem step"))
            }
        }
    }
}

fn path_answer(path: &Path) -> Answer {
    Answer::Path(path.to_str().map(str::to_owned))
}

fn directory_present(path: &Path) -> Result<bool, GitError> {
    match path_metadata(path)? {
        Some(metadata) if metadata.is_dir() => Ok(true),
        Some(_) => Err(failure("worktree path", "expected a directory")),
        None => Ok(false),
    }
}

fn path_metadata(path: &Path) -> Result<Option<std::fs::Metadata>, GitError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(failure("worktree path", &error.to_string())),
    }
}

struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn create(dir: &Path) -> Result<Self, GitError> {
        let path = dir.join(format!("conductor-index-{}", ulid::Ulid::new()));
        std::fs::create_dir(&path).map_err(|error| {
            failure("creating snapshot scratch directory", &error.to_string())
        })?;
        Ok(Self { path })
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.path) {
            tracing::warn!(
                "removing snapshot scratch {}: {error}",
                self.path.display()
            );
        }
    }
}

#[cfg(test)]
mod tests;
