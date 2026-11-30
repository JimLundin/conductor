use std::sync::Arc;

use home::canvas::{Stray, StrayReason};
use home::flow::command::{Asked, asked};
use home::issue::ReadFailure;
use home::issue::storage::fresh;
use home_store::Memory;
use project_runtime::tracker::{Connection, Connector, Reader};

use super::resolve::Trackers;

const FLOW: &str = include_str!("../../home/src/flow/test-flow.toml");

struct Offline;

impl Connector for Offline {
    fn connect(&self) -> Result<Reader, ReadFailure> {
        Err(ReadFailure::Unavailable)
    }
}

#[test]
fn check_reports_a_stray_from_a_tracker_s_store_as_an_error()
-> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir()
        .join(format!("home-tracker-stray-{}", std::process::id()));
    std::fs::create_dir_all(&root)?;
    std::fs::write(
        root.join("home.toml"),
        format!(
            "{FLOW}\n[projects.hyn162]\nname = \"standards\"\ntitle = \"Standards\"\nroot = \"e22b7f7b2976650400965d4147ba771675f96076\"\n[projects.hyn162.backends.tracker]\nadapter = \"github\"\nresource = \"owner/standards\"\n"
        ),
    )?;
    let loaded = home_files::read(&root, adapters::ISSUERS);
    let context = super::context();
    let fresh = fresh(&loaded.snapshot, context.now.secs(), &[7; home::DRAWS]);
    let Asked::Flow(command) =
        asked(&[String::from("check")], &loaded.snapshot, fresh)
    else {
        return Err("check isn't a flow command".into());
    };
    let mut trackers = Trackers::new(&root, loaded, None, |_, _, project| {
        let mut github = Memory::default();
        github.stray(
            project.id,
            None,
            Stray {
                place: String::from("issues/146#issuecomment-7"),
                reason: StrayReason::Unnamed,
            },
        );
        Ok(Connection {
            canvases: Box::new(github),
            milestones: Box::new(home_store::Memory::default()),
            connector: Arc::new(Offline),
        })
    })?;
    let (said, code) = super::issues(&root, &mut trackers, command, &context);
    std::fs::remove_dir_all(&root)?;
    assert!(
        said.contains(
            "error  issues/146#issuecomment-7  isn't a canvas: name it in lowercase words joined by `-`, or move it out of the issue\n"
        ),
        "{said}"
    );
    assert_eq!(code, 1, "{said}");
    Ok(())
}

#[test]
fn a_tracker_whose_mapping_fails_to_load_fails_every_canvas_command_naming_it()
-> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir()
        .join(format!("home-unmapped-{}", std::process::id()));
    std::fs::create_dir_all(&root)?;
    std::fs::write(
        root.join("home.toml"),
        format!(
            "{FLOW}\n[projects.hyn162]\nname = \"standards\"\ntitle = \"Standards\"\nroot = \"e22b7f7b2976650400965d4147ba771675f96076\"\n[projects.hyn162.backends.tracker]\nadapter = \"github\"\nresource = \"owner/standards\"\noptions = 'colour = \"blue\"'\n"
        ),
    )?;
    let canvas = root.join("design.json");
    std::fs::write(
        &canvas,
        "{\"title\":\"Kept by its tracker\",\"blocks\":[{\"kind\":\"prose\",\"text\":\"The tracker keeps it.\"}]}",
    )?;
    let file = canvas.to_string_lossy().into_owned();
    let said = [
        Vec::from([
            "canvas",
            "put",
            "standards",
            "146",
            "design",
            "--file",
            &file,
        ]),
        Vec::from(["canvas", "show", "standards", "146", "design"]),
        Vec::from(["canvas", "show", "standards", "146"]),
    ]
    .map(|words| {
        let args: Vec<String> = words.into_iter().map(String::from).collect();
        let loaded = home_files::read(&root, adapters::ISSUERS);
        let context = super::context();
        let fresh =
            fresh(&loaded.snapshot, context.now.secs(), &[7; home::DRAWS]);
        let Asked::Flow(command) = asked(&args, &loaded.snapshot, fresh) else {
            return (String::from("not a flow command"), 0);
        };
        Trackers::new(
            &root,
            loaded,
            Some(root.join("data")),
            crate::resolve::connect,
        )
        .map_or_else(
            |reason| (reason, 1),
            |mut trackers| {
                super::issues(&root, &mut trackers, command, &context)
            },
        )
    });
    let wrote = root.join("issues").exists();
    std::fs::remove_dir_all(&root)?;
    for (text, code) in &said {
        assert!(text.contains("unknown field `colour`"), "{text}");
        assert_eq!(*code, 1, "{text}");
    }
    assert!(!wrote);
    Ok(())
}

#[test]
fn check_fails_naming_a_project_whose_tracker_cant_be_built()
-> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir()
        .join(format!("home-check-unbuilt-{}", std::process::id()));
    std::fs::create_dir_all(&root)?;
    std::fs::write(
        root.join("home.toml"),
        format!(
            "{FLOW}\n[projects.hyn162]\nname = \"standards\"\ntitle = \"Standards\"\nroot = \"e22b7f7b2976650400965d4147ba771675f96076\"\n[projects.hyn162.backends.tracker]\nadapter = \"github\"\nresource = \"owner/standards\"\n"
        ),
    )?;
    let loaded = home_files::read(&root, adapters::ISSUERS);
    let context = super::context();
    let fresh = fresh(&loaded.snapshot, context.now.secs(), &[7; home::DRAWS]);
    let Asked::Flow(command) =
        asked(&[String::from("check")], &loaded.snapshot, fresh)
    else {
        return Err("check isn't a flow command".into());
    };
    let mut trackers = Trackers::new(&root, loaded, None, |_, _, _| {
        Err(String::from("unknown field `colour`"))
    })?;
    let (said, code) = super::issues(&root, &mut trackers, command, &context);
    std::fs::remove_dir_all(&root)?;
    assert!(
        said.contains(
            "error  the tracker of standards: unknown field `colour`\n"
        ),
        "{said}"
    );
    assert_eq!(code, 1, "{said}");
    Ok(())
}

#[test]
fn check_fails_on_a_github_tracker_with_no_board_naming_the_board_command()
-> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir()
        .join(format!("home-check-boardless-{}", std::process::id()));
    std::fs::create_dir_all(&root)?;
    std::fs::write(
        root.join("home.toml"),
        format!(
            "{FLOW}\n[projects.hyn162]\nname = \"standards\"\ntitle = \"Standards\"\nroot = \"e22b7f7b2976650400965d4147ba771675f96076\"\n[projects.hyn162.backends.tracker]\nadapter = \"github\"\nresource = \"owner/standards\"\n"
        ),
    )?;
    let loaded = home_files::read(&root, adapters::ISSUERS);
    let context = super::context();
    let fresh = fresh(&loaded.snapshot, context.now.secs(), &[7; home::DRAWS]);
    let Asked::Flow(command) =
        asked(&[String::from("check")], &loaded.snapshot, fresh)
    else {
        return Err("check isn't a flow command".into());
    };
    let mut trackers = Trackers::new(
        &root,
        loaded,
        Some(root.join("data")),
        crate::resolve::connect,
    )?;
    let (said, code) = super::issues(&root, &mut trackers, command, &context);
    std::fs::remove_dir_all(&root)?;
    assert!(
        said.contains(
            "error  the tracker of standards: it has no board; `home project board standards` makes one\n"
        ),
        "{said}"
    );
    assert_eq!(code, 1, "{said}");
    Ok(())
}

#[test]
fn a_home_is_the_nearest_folder_holding_home_toml_only() -> std::io::Result<()>
{
    let root = std::env::temp_dir()
        .join(format!("home-discovery-{}", std::process::id()));
    let within = root.join("projects/a1b2c3");
    std::fs::create_dir_all(within.join("docs/agents"))?;
    std::fs::write(within.join("docs/agents/flow.toml"), "")?;
    std::fs::write(within.join("project.toml"), "")?;
    let before = super::root_from(&within);
    std::fs::write(root.join("home.toml"), "")?;
    let found = super::root_from(&within);
    std::fs::remove_dir_all(&root)?;
    assert_eq!(before, None);
    assert_eq!(found, Some(root));
    Ok(())
}
