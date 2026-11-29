use std::path::Path;

use home::milestone::{self, Asked, Listing, membership};
use home_files::FolderStore;
use project_runtime::tracker::Trackers;

pub fn answer(root: &Path, args: &[String]) -> Option<(String, u8)> {
    Some(match milestone::asked(args)? {
        Ok(asked) => super::project::run(answered(root, asked)),
        Err(usage) => (format!("usage: {usage}\n"), 2),
    })
}

async fn answered(
    root: &Path,
    asked: Asked<'_>,
) -> Result<(String, u8), String> {
    let home = home_files::read(root, adapters::ISSUERS).snapshot;
    let project = home.project(asked.project()).ok_or_else(|| {
        home.listing_problems()
            .first()
            .cloned()
            .unwrap_or_else(|| format!("unknown project {:?}", asked.project()))
    })?;
    let (id, name) = (project.id, project.name.clone());
    let data = project_runtime::data_dir_or_default(None)
        .map_err(|error| error.to_string())?;
    let mut trackers = Trackers::new(
        data,
        Box::new(FolderStore::new(root.to_path_buf())),
        crate::resolve::connect,
    );
    trackers.follow(&home);
    let held = trackers.milestones(id).await?;
    match asked {
        Asked::List { .. } => {
            let known = crate::resolve::cataloged(&trackers, home).await;
            let flow = known.flow().map_err(String::from)?;
            let tallies = membership::tallied(flow, &known.graph().issues, id);
            shown(serde_json::to_string_pretty(&Listing::of(held, &tallies)))
        }
        Asked::Show { title, .. } => shown(serde_json::to_string_pretty(
            &milestone::named(&name, &held, title)?.milestone,
        )),
        Asked::New {
            title, due, file, ..
        } => {
            let description = file.map_or_else(
                || Ok(String::new()),
                |path| super::read(Path::new(path)),
            )?;
            let opened =
                milestone::opened(&name, &held, title, due, &description)?;
            let context = super::context();
            let record = trackers.open_milestone(id, &opened).await?;
            let touched = trackers.touches_milestone(id, &record.key);
            let fresh: Vec<super::Prior> = touched
                .iter()
                .map(|place| super::Prior {
                    place: place.clone(),
                    bytes: None,
                    made: None,
                })
                .collect();
            committed(
                root,
                &touched,
                &context.by,
                &milestone::opening_message(&opened),
            )
            .map_err(|failed| super::restored(root, &fresh, failed))?;
            Ok((format!("wrote {name} milestone {:?}\n", opened.title), 0))
        }
        Asked::Close { title, reason, .. } => {
            let closing =
                milestone::closed(milestone::named(&name, &held, title)?)?;
            let context = super::context();
            let touched = trackers.touches_milestone(id, &closing.key);
            let before = touched
                .iter()
                .map(|place| super::prior(root, place))
                .collect::<Result<Vec<super::Prior>, String>>()?;
            trackers
                .save_milestone(id, &closing)
                .await
                .and_then(|_| {
                    committed(
                        root,
                        &touched,
                        &context.by,
                        &milestone::closing_message(
                            &closing.milestone,
                            &reason,
                        ),
                    )
                })
                .map_err(|failed| super::restored(root, &before, failed))?;
            Ok((
                format!(
                    "closed {name} milestone {:?}\n",
                    closing.milestone.title
                ),
                0,
            ))
        }
    }
}

fn committed(
    root: &Path,
    touched: &[String],
    by: &str,
    message: &str,
) -> Result<(), String> {
    if touched.is_empty() {
        return Ok(());
    }
    super::opened(root)?
        .commit(touched, by, message)
        .map(drop)
        .map_err(|error| format!("committing the home: {error}"))
}

fn shown(
    json: Result<String, serde_json::Error>,
) -> Result<(String, u8), String> {
    json.map(|text| (format!("{text}\n"), 0))
        .map_err(|error| error.to_string())
}
