use super::*;
use alloc::vec;
use home::flow::Role;

fn status(name: &str, role: Role, colour: Colour) -> Status {
    Status {
        name: String::from(name),
        role,
        colour: Some(colour),
    }
}

fn option(
    id: &str,
    name: &str,
    color: &str,
    description: &str,
) -> StatusOption {
    StatusOption {
        id: Some(String::from(id)),
        name: String::from(name),
        color: String::from(color),
        description: String::from(description),
    }
}

fn new(name: &str, color: &str, description: &str) -> StatusOption {
    StatusOption {
        id: None,
        name: String::from(name),
        color: String::from(color),
        description: String::from(description),
    }
}

#[test]
fn an_added_status_gets_a_new_option_and_every_existing_option_keeps_its_id() {
    let statuses = [
        status("open", Role::Idle, Colour::Gray),
        status("ready", Role::Startable, Colour::Blue),
        status("in-progress", Role::Active, Colour::Yellow),
        status("done", Role::Terminal, Colour::Green),
    ];
    let existing = [
        option("a1", "open", "GRAY", "idle"),
        option("b2", "in-progress", "YELLOW", "active"),
        option("c3", "done", "GREEN", "terminal"),
    ];
    let sync = synced(&Wanted::statuses(&statuses), &existing);
    assert_eq!(
        sync.options,
        vec![
            option("a1", "open", "GRAY", "idle"),
            new("ready", "BLUE", "startable"),
            option("b2", "in-progress", "YELLOW", "active"),
            option("c3", "done", "GREEN", "terminal"),
        ]
    );
    assert_eq!(sync.removed, Vec::<String>::new());
    assert!(sync.changes(&existing));
}

#[test]
fn an_adopted_board_keeps_its_option_ids_under_the_statuses_new_names() {
    let statuses = [
        status("backlog", Role::Idle, Colour::Gray),
        status("in-progress", Role::Active, Colour::Yellow),
        status("in-review", Role::Review, Colour::Purple),
        status("not-planned", Role::Dropped, Colour::Gray),
    ];
    let existing = [
        option("7788d3c8", "Backlog", "GRAY", "Awaiting scope"),
        option("63989969", "Blocked", "RED", "An open blocked-by link"),
        option("c447b4f3", "In progress", "YELLOW", "Assigned"),
        option("dddb676f", "In review", "PURPLE", "An open PR closes it"),
    ];
    let sync = synced(&Wanted::statuses(&statuses), &existing);
    assert_eq!(
        sync.options,
        vec![
            option("7788d3c8", "backlog", "GRAY", "Awaiting scope"),
            option("c447b4f3", "in-progress", "YELLOW", "Assigned"),
            option("dddb676f", "in-review", "PURPLE", "An open PR closes it"),
            new("not-planned", "GRAY", "dropped"),
        ]
    );
    assert_eq!(sync.removed, vec![String::from("Blocked")]);
}

#[test]
fn a_board_in_line_with_its_statuses_needs_no_sync() {
    let statuses = [status("ready", Role::Startable, Colour::Blue)];
    let existing = [option("a1", "ready", "BLUE", "startable")];
    assert!(
        !synced(&Wanted::statuses(&statuses), &existing).changes(&existing)
    );
}

#[test]
fn a_status_without_a_colour_is_gray() {
    let statuses = [Status {
        name: String::from("open"),
        role: Role::Idle,
        colour: None,
    }];
    assert_eq!(
        synced(&Wanted::statuses(&statuses), &[]).options,
        vec![new("open", "GRAY", "idle")]
    );
}

#[test]
fn access_names_each_ui_workflow_that_is_off_with_the_board_url() {
    let workflows = [
        Workflow {
            name: String::from("Item closed"),
            enabled: true,
        },
        Workflow {
            name: String::from(AUTO_ADD),
            enabled: true,
        },
        Workflow {
            name: String::from(ITEM_REOPENED),
            enabled: false,
        },
    ];
    assert_eq!(
        workflow_report(
            "https://github.com/users/owner/projects/3",
            &workflows
        ),
        "board workflow Item reopened is off; turn it on at https://github.com/users/owner/projects/3/workflows\n"
    );
    assert_eq!(workflows_off(&[]), vec![AUTO_ADD, ITEM_REOPENED]);
}

#[test]
fn the_board_id_is_written_into_the_projects_tracker_table()
-> Result<(), String> {
    let home = "[projects.a1b2c3]\nname = \"work\"\n\n[projects.a1b2c3.backends.tracker]\nadapter = \"github\"\nresource = \"owner/work\"\n\n[projects.d4e5f6.backends.tracker]\nadapter = \"github\"\n";
    assert_eq!(
        recorded(home, "a1b2c3", "PVT_kw-1")?,
        "[projects.a1b2c3]\nname = \"work\"\n\n[projects.a1b2c3.backends.tracker]\nboard = \"PVT_kw-1\"\nadapter = \"github\"\nresource = \"owner/work\"\n\n[projects.d4e5f6.backends.tracker]\nadapter = \"github\"\n"
    );
    assert!(recorded(home, "zzzzzz", "PVT_kw").is_err());
    assert!(recorded(home, "a1b2c3", "PVT\"\nx = 1").is_err());
    Ok(())
}

#[test]
fn the_board_credential_is_named_after_the_repository_owner()
-> Result<(), crate::access::AccessError> {
    assert_eq!(
        credential(&Repository::parse("JimLundin/sm-decomp")?),
        "fleet/github-boards-jimlundin"
    );
    Ok(())
}
