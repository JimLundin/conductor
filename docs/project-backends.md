# Project backend configuration

A project's `[projects.<id>]` table in the home's `home.toml` selects
version control, issue tracking and repository hosting independently.
Omitting a selection configures no backend for that work. The project's
existing `remote` still describes where its checkout can be cloned; it
does not select an issue tracker or hosting service.

```toml
[projects.a1b2c3.backends.version_control]
adapter = "git2"
resource = "/projects/local"

[projects.a1b2c3.backends.tracker]
adapter = "github"
resource = "team/issues"
credential = "fleet/github-issues"
options = '''
namespace = "work/"
'''

[projects.a1b2c3.backends.hosting]
adapter = "github"
resource = "team/builds"
credential = "fleet/github-builds"
```

`credential` names the credential that hosts use for this repository.
Credential references cannot traverse directories, and backend resources
reject URLs with embedded credentials or query strings. `options` is TOML
text interpreted by the selected adapter. GitHub mapping options are
validated against the loaded flow by the pure `github` crate. Its defaults do
not apply to other adapters.

Run `home project capabilities <project>` from the home checkout to
validate the configuration and inspect the available operations. This
reads the project catalog without refreshing issue records. Tracker mapping
validation also reads the issue flow. Local and hosting capability inspection
works when that flow is missing or invalid and no tracker needs it.
Malformed project configuration is still found and reported.
Invalid configuration fails the query. A successful query can report
unavailable operations, including missing backends, missing or expired
credentials, and unsupported capabilities.

The CLI registers the local workspace adapter and the GitHub tracker when
it can construct them. The tracker can always read issues; it can also
write issue comments when its credential declares `write_issues`. Use the access command below to check the
credential against the remote repository.

`project-runtime::Registry` provides the same registration, capability and
preflight query for CLI and daemon construction. A binding includes its
complete selection, resource, credential reference and options. Changing
any of these requires a new binding. Capability checks run before adapter
dispatch and apply to the requested operation. A tracker failure does not
prevent local workspace preparation, snapshots or diffs. Issue work without
a tracker returns `TrackerNotConfigured`.

A comment write, `Project::write_comment`, runs as an operation in the
host's operation store. Its body must carry its handle's marker,
`Handle::marker`. The write re-reads the issue's comments and is refused
when they differ from what its caller saw. It then sends one request and
reads the comments back. It confirms the write only once it finds the
marker. When the reply is lost, the outcome is unknown and stays recorded.
Retrying the same handle looks for the marker again and never sends the
request twice. A request the tracker rejects leaves the operation ready to
send again. A note, `Project::append_note`, is resumed by its issue, signer,
event and text. The record keeps when its request was sent. A rerun that
finds no comment with the note's marker sends it again only when the
issue's comments include one created after that time, which shows the list
has caught up past the attempt. Otherwise the outcome stays unknown, and
the message says to rerun once the tracker's list catches up.

A relation write, `Project::write_relation`, sets one relation of an issue
to a list of targets, as an operation in the same store. The tracker
re-reads the issue and plans the steps that take the relation there. The
runtime refuses the write when the issue's revision differs from what its
caller saw. It sends one step at a time and re-reads the issue after each.
It confirms a step once the re-read no longer needs it. When a reply is
lost, the step stays awaiting evidence. A rerun of the same write resumes
that operation, by its issue and relation, and re-reads the issue: a step
the issue no longer needs is confirmed, and a step it still needs never
reached the tracker and is sent again. A relation without a dependency
summary from GitHub can still go to the footer; only a native `blocked_by`
edge needs the summary.

GitHub's tracker keeps `parent` as a sub-issue and `blocked_by` as a
dependency when the target is an issue of the same repository. A parent in
another project whose GitHub tracker names a repository of the same owner
is a sub-issue too: the tracker maps each repository to the project whose
tracker resource names it, from the home's project catalog, and reads a
native edge into that repository as that project's issue. Any other target
goes to the footer, as does any other relation. A parent
move sends `replace_parent`. The tracker refuses a write that would give a
parent more than 100 sub-issues, nest sub-issues more than eight levels
deep, or give an issue more than 50 blockers, or a blocker more than 50
issues it blocks. It sends nothing for a refused write. GitHub's 422 reply
leaves the operation ready, as an invalid write.

GitHub's tracker keeps milestones as the repository's native milestones,
through the project's per-repository issue credential. `home milestone
list` reads them all, open and closed, and a milestone's key is its
number; `new` creates one and `close` sets its state. The flow's
`milestone` field is the issue's native milestone, named by title. A
spec or a standalone issue reads its native milestone into the field, and
an issue with a parent reads none, since it follows its spec. Each issue
gets its spec's native milestone as a journaled edit of its own, planned
from `membership::followers`: when it opens with a parent, when its parent
changes, and when its spec's milestone is set, moved or cleared. That way
the board's Milestone field groups a spec with its children. A sub-issue
in another repository keeps its own, since native milestones belong to
one repository. The revision covers the milestone, so a rerun skips each
issue that already holds it and sends only the writes that failed, and an
undo restores each issue's earlier milestone.

An issue edit, `Project::edit_issue`, such as `home issue set my-project 42
parent=40`, sends its label, title, body and state writes first. It then
hands each relation it sets to `Project::write_relation`, as an operation of
its own, so GitHub keeps the relation natively where it can. A new issue's
relations follow its create the same way. A GitHub issue's revision covers
its title, body, labels and state, not its native relations: a relation
write reads those afresh before each step.

A write to a tracker's issue plans from one fresh read of that issue, not
from the cache, so an edit made on GitHub since the last read doesn't
refuse it. Before it plans a write, the CLI takes each project's issues
from its tracker's listing: the home's files for a Markdown project, and
the cached listing for a tracker. A relation target in a tracker that the
cached listing lacks is read from the tracker before the check. A target
the tracker doesn't have, or can't read, refuses the write and says why.

Repository hosting declares statuses, checks and workflows separately.
Access to statuses does not imply access to required checks. Hosted-result
requests retain their exact revision. Workspace methods use `vcs` values
for preparation, capture, comparison, integration and preservation; Git
commands, indexes and object operations do not cross this interface.

## Reading tracked issues

Run these commands from the home checkout. The project argument accepts
a name or project ID. The issue argument is the issue's ID, which for a
GitHub issue is its number.

```sh
home issue list my-project
home issue show my-project 42
home issue show my-project 42 --offline
```

Both commands print JSON. A refresh reads direct GitHub edits. The list
includes open, closed and invalid issues. Each record includes its ID,
locator, findings and coverage. `home issue show` also reads the issue's
comments, so its log and notes are complete. The list doesn't read
comments, so its records have incomplete notes coverage.

A successful refresh reports `Fresh`. If a page fails, the command exits
with status 1 and reports the failure alongside the previous complete list.
`--offline` reads the host cache and reports `Stale` with the observation
time. Use `--data-dir <dir>` to select the host data directory.

`home issue list` and `home issue show` also read a project without a
tracker, from its Markdown issues, and print the same JSON. Every other command that names an issue, such as
`home canvas put my-project 42 <name>`, takes the same `<project> <id>`
and looks the ID up in the cache first. If the cache lacks it, the command
refreshes the project's tracker once and looks again. An ID still missing
fails with `no issue 42 in my-project`. If the refresh fails, or
`home issue show` was given `--offline`, the command fails and names
`home issue list my-project`.

The CLI refuses to write a second Markdown record for a project with a tracker.
A write to a Markdown issue or its canvas commits the files it wrote to the
home, authored by `HOME_BY`, through the git2 backend.

## Opening issues and adding notes on GitHub

`home issue new my-project task "Title"` on a GitHub project sends one
create through `Project::open_issue`. The issue carries its kind label, a
stage label when it has a stage, and a status label unless its status is
the open default. Its body holds the kind's sections and a project-data
footer whose `operation` field is the create's operation handle. The
command prints the number GitHub gave the issue, as `wrote my-project/147`.

The create runs as an operation in the host's operation store. Before
sending, it lists every issue of the repository and settles on the one
whose footer names its handle and whose title matches. After sending, it
confirms the create by reading the issue GitHub reported, since the list
can lag behind a create. When the reply is lost, the outcome is unknown
and stays recorded. Running the same `issue new` again resumes that
operation, by its project, title and labels, and lists the issues again.
It sends the create again only when the list finds no issue with its
marker and holds an issue created after the create was sent. A list
without a newer issue may lag, so it sends nothing and the outcome stays
unknown.

Every log entry a Markdown write would add becomes one comment on the
GitHub issue, through `Project::append_note`: a note, a move with its
reason or sign-off, a set, and the `opened.` entry of a new issue. A
comment opens with a hidden `conductor-log` marker holding its operation
marker. The entry follows in the Markdown log's format without its
bullet, signed by `HOME_BY`. A read of the issue turns these comments into its log. A
comment without the marker is a person's note, even when its text reads
like a move. A canvas comment is neither.

## Canvases on GitHub

GitHub keeps each canvas of an issue as one comment on it, through
`github_api::Canvases`. The comment opens with a hidden marker holding the
canvas's name, its signer from `HOME_BY` and the write's operation marker.
The canvas follows as Markdown with Mermaid, as `home canvas show` prints
it, and then its data in a collapsed `<details>` block. The data block is
the canvas: an edit to the Markdown on GitHub is lost at the next put. A
canvas's time is its comment's `updated_at`.

`home canvas put` writes through `Project::write_comment`: it edits the
comment of that name, or creates one, and fails before any request when the
comment would pass GitHub's limit of 65,536 characters. A put needs GitHub
reachable and a credential with `write_issues`. The store keeps a create's
operation handle under the canvas's key until GitHub shows the comment: a
create whose result is unknown is settled by its marker on the next put,
and while GitHub's list doesn't show it yet the put fails rather than create
a second comment.

A refresh of the project, such as `home issue list`, ends with the store's
own refresh, which reads the repository's marked comments on the listed
issues into GitHub's canvas cache, `github-canvases.redb` in the host data
directory. `home canvas show` and the app read them from there offline. A
marked comment whose name reads but whose data or signer doesn't is that
canvas, broken, and the next put of its name edits it. A marked comment
whose name doesn't parse is a stray at the comment's URL, and so is a
second comment holding the same canvas; `home check` reports each.

## Boards on GitHub

A GitHub-tracked project has one GitHub Projects board, owned by the
account that owns its repository and named after the project's `title`.
`home project board <project> [host-data-dir]` sets it up and brings it in
line. When the project's tracker table in `home.toml` has no `board`, it
creates the board linked to the repository and writes the board's node id
into that table as `board = "PVT_..."`. It never looks a board up by name,
so a renamed title keeps the link. A tracker table that already names a
board, as sm-decomp's does, keeps it.

The board's Status field then gets one option per status on the project's
board, in order, with the status's colour. An option whose name matches a
status, ignoring case and spaces, hyphens or underscores between words,
keeps its id and description; GitHub clears an item's Status when its
option's id is dropped. A new status gets a new option with its role as
the description, and the command names every option it removed. Last, it
adds the repository's open issues to the board, since GitHub's auto-add
workflow skips issues that already exist. Run it again after changing the
project's statuses in `home.toml`.

A project whose tracker names a board keeps each issue's status in the
board's Status field, read and written with the board credential.
`home issue move` to a status closes or reopens the issue first, as the
status's role says: terminal closes it as completed, dropped as not
planned, and any other role leaves it open. Then it sets the issue's
Status, adding the issue to the board when it isn't an item yet. An issue
with no Status on the board reads as the status its open or closed state
gives. When the Status isn't where the issue's log last moved it, GitHub
moved it, for instance through Item closed or Item reopened. Reading the
issue then ends its log with that move, signed `github`, and checks the
move against the flow's rules like any other move. The line isn't stored:
the next `home` move logs its own line, starting from the Status GitHub
set. A project with no board keeps its status in a `work/status/` label
until the label migration (below) moves it onto its board. A status label left on
an issue of a project with a board reads as a warning, and the next status
move removes it.

`home project board` also brings two more single-select fields in line,
Stage with the flow's stages and Priority with the values of its `priority` field, each in
order. It creates a field that is missing, keeps the id, colour and
description of an option whose name matches, and names every option it
removed.

On a project with a board, an issue's kind is its native issue type, and its
stage and priority are its values in the board's Stage and Priority fields.
Conductor matches a kind to the issue type of the same name, ignoring case,
and adds no `work/kind/`, `work/stage/` or `work/priority/` label. It reads
the repository's types through the GraphQL `repository.issueTypes`
connection with the repository's own credential, since GitHub refuses
`user.issueTypes` to it. `home issue new` opens the issue with its type
through the REST `type` parameter, then sets its Stage and Priority with
the board credential, adding it to the board first. A move or a set
changes the issue type through the REST `type` parameter, and sets a field
as a status move sets the Status. A project without a board keeps the
labels until the label migration.

An account's issue types are Task, Bug and Feature until its owner adds
more under Settings, Issue types. `home project access` names each kind that
no issue type matches.

The API can't turn a board's workflows on. `home project access` names
each of Auto-add to project and Item reopened that is off, with the
board's URL; turn them on there under Workflows, and point Item reopened at
the board's first idle status and Item closed at its first terminal one.

### The label migration

`home project migrate-labels <project> [host-data-dir] [--dry-run]` moves a
board project's `work/` labels onto the board, once. Run
`home project board` first, so that the board names the Stage and Priority
fields and every option a label needs. It reads every issue, open and
closed, and skips pull requests. For each issue:

- a `work/status/`, `work/stage/` or `work/priority/` label sets the
  board's Status, Stage or Priority field, adding the issue to the board
  first when it isn't an item yet;
- a `work/kind/` label sets the issue type of the same name;
- then the label comes off the issue.

A field that already holds a value keeps it, since reads take the board
over the label, and the label just comes off. The label stays, and the
line for its issue says why, when no issue type matches its kind, when the
board lacks its field or option, or when the issue has two labels for one
field. Add the missing issue types in the account's settings, or remove
the extra label, and run it again. Last, it deletes each label definition
of the label mapping that no issue carries any longer.

It prints a line per issue it changes or leaves a label on, the label
definitions it deletes, and a count:

```text
#146: set Status ready, Stage build, issue type Task; remove work/kind/task, work/status/ready, work/stage/build
#151: keep work/kind/spec: no issue type is named spec; add it in the account's settings under Issue types
delete label definitions: work/status/ready, work/kind/task, work/stage/build
issues read: 2; to change: 1; keeping a label: 1
```

With `--dry-run` it writes nothing and prints the same lines as the plan,
under a first line that says so. Each write happens before the label it
replaces comes off, so a run that stops part way leaves labels that the
next run moves. A second run on migrated issues makes no write.

## Repository access and credentials

Run `home project access <project> [host-data-dir]` to check which
GitHub endpoints the configured credentials can read. It looks up the
repository and reads one page of issues, statuses, checks or workflow
runs according to the selected backends. For a GitHub tracker it also
reads the board with the board credential and names each board workflow
that is off. The corresponding host command,
`orchestrator project access <project> [--data-dir <dir>]`, uses the
home checkout synchronized by that host. It reports each access failure
and exits unsuccessfully if any probe fails. The capability query above
reports which project operations the installed adapters can execute.

Enrolled hosts resolve `fleet/` references from their latest verified
fleet configuration. The root shares each entry with the enrolled hosts
in a signed, encrypted configuration. A missing or withdrawn entry makes
access unavailable. Each entry binds one credential to one repository.

Board calls use one account-level entry per repository owner instead,
named `fleet/github-boards-<owner>` with the owner in lower case, such as
`fleet/github-boards-jimlundin`. GitHub lets only a classic personal token
or an OAuth token with the `project` scope reach a board a user owns, so
the entry is `kind = "classic"` or `kind = "oauth"`, and it names the
`account` it covers in place of a `repository`. Give the token `repo`
too if the board holds a private repository's issues. The repository
entries keep the issue calls, and the board entry serves no issue call.

```toml
["fleet/github-boards-jimlundin"]
account = "JimLundin"

["fleet/github-boards-jimlundin".source]
kind = "classic"
token = "<token>"
```

A standalone host reads the same reference from its private credential
store. The root uses that store to provision the shared entry. On Unix
the store is `project-credentials.toml` under the host data directory.
The process user must own the file and restrict its permissions to that
user. A fine-grained token entry has this form.

```toml
["fleet/github-issues"]
repository = "team/issues"

["fleet/github-issues".source]
kind = "fine_grained"
token = "<token>"
```

After provisioning or rotating the root entry, publish it with
`orchestrator fleet --data-dir <dir> credential share fleet/github-issues`.
See the [fleet instructions](fleet.md) for sharing and withdrawal.

An optional `expires_unix` on the entry declares its expiry in Unix
seconds. Add `write_issues = true` to let Conductor create and edit issue
comments with the credential. Without it, a comment write is refused
before any request is sent. Use `kind = "classic"` for a classic personal token or
`kind = "oauth"` for an OAuth token. A GitHub App installation uses
`kind = "installation"` with numeric `app_id` and `installation_id` and
an RSA PEM `private_key`. Git over HTTPS acquires its token from the
same credential. A Git SSH credential uses `kind = "ssh_agent"` with
the pinned server key blob in base64 as `host_key`. It uses the agent
with the `git` user on `github.com`. On Windows, the same entry lives in
Windows Credential Manager under the service `Conductor project credential`.
The account is the canonical host data directory, a vertical bar and the
credential reference. Its secret is the entry's TOML with a `[source]` table.
