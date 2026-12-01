use std::collections::BTreeMap;
use std::time::Duration;

use crate::{
    Checkout, CheckoutLocation, Cloning, Home, HomeRefusal, HomeSync, Origin,
    ProjectId, UnixSecs,
};

use crate::checkout::{Root, candidates, clone_paths, matched};
use crate::project::{Listing, Project, read as parse, tabled};
use crate::sync::{Git, Sync, next};
use crate::{Found, Stored, cloned, first_checkout, remote_of, view};
use vcs::{discovery::Probe, remote::normal};

const ROOT: &str = "fc27e50efb661d7ef4a45d3edbe0234ff0a6fbd5";
const OTHER: &str = "d2cef7849f3ce7cc16f17979e0acb8c21d9aed2a";
const REMOTE: &str = "https://github.com/JimLundin/conductor.git";

fn id(name: &str) -> ProjectId {
    const IDS: [(&str, &str); 8] = [
        ("conductor", "cnd000"),
        ("sop", "s0p000"),
        ("other", "0th000"),
        ("nope", "n0pe00"),
        ("a", "a00000"),
        ("b", "b00000"),
        ("zeta", "zeta00"),
        ("alpha", "a1fa00"),
    ];
    let known = IDS.iter().find(|(known, _)| *known == name);
    ProjectId::parse(known.map_or(name, |(_, id)| id))
        .unwrap_or(ProjectId::new(0))
}

const X: &str = "x00000";

fn project(name: &str, remote: Option<&str>) -> Project {
    Project {
        id: id(name),
        name: String::from(name),
        title: format!("The {name}"),
        remote: remote.map(String::from),
        root: String::from(ROOT),
        profiles: Vec::from([String::from("rust")]),
        profile_paths: BTreeMap::new(),
        provides: Vec::new(),
        backends: crate::backend::Backends::default(),
    }
}

fn checkout(path: &str, origin: Origin) -> Checkout {
    Checkout {
        path: CheckoutLocation(String::from(path)),
        origin,
    }
}

fn probe(path: &str, roots: &[&str], remote: Option<&str>) -> Probe {
    Probe {
        path: String::from(path),
        roots: roots.iter().copied().map(String::from).collect(),
        remote: remote.map(String::from),
    }
}

#[test]
fn a_project_table_gives_every_field_and_skips_ones_it_doesnt_know() {
    let folder = "7r5n23";
    let text = format!(
        "name = \"conductor\"\ntitle = \"Conductor\"\nremote = \"{REMOTE}\"\n\
         root = \"{ROOT}\"\nbranch = \"main\"\nprofiles = [\"rust\"]\n\
         path = \"apps/conductor\"\nissues = 3\n"
    );
    assert_eq!(
        parse(folder, &text),
        Ok(Project {
            id: id(folder),
            title: String::from("Conductor"),
            ..project("conductor", Some(REMOTE))
        })
    );
    let local =
        format!("name = \"sop\"\ntitle = \"The sop\"\nroot = \"{ROOT}\"\n");
    assert_eq!(
        parse("s0p000", &local),
        Ok(Project {
            profiles: Vec::new(),
            provides: Vec::new(),
            ..project("sop", None)
        })
    );
}

#[test]
fn profile_paths_require_a_declared_profile_and_relative_directories() {
    for entry in [
        r#"python = ["checks"]"#,
        "rust = []",
        r#"rust = [""]"#,
        r#"rust = ["/outside"]"#,
        r#"rust = ["C:/outside"]"#,
        r#"rust = ["nested/../../outside"]"#,
    ] {
        let config = format!(
            r#"
name = "standards"
title = "Standards"
root = "{ROOT}"
profiles = ["rust"]
[profile_paths]
{entry}
"#
        );
        assert!(
            parse(X, &config)
                .is_err_and(|error| error.starts_with("profile_paths")),
            "{entry}"
        );
    }
}

#[test]
fn a_project_table_that_wont_do_says_why() {
    let fields = |root: &str| {
        format!("name = \"x\"\ntitle = \"X\"\nroot = \"{root}\"\n")
    };
    let good = fields(ROOT);
    assert_eq!(
        [
            parse("Sales0", &good),
            parse("", &good),
            parse("x-2000", &good),
            parse("x0000", &good),
            parse("01m7r5n23kp17wyfj138e0bcnf", &good),
            parse(X, "name = \"x\"\n"),
            parse(X, &fields("FC27E50EFB661D7EF4A45D3EDBE0234FF0A6FBD5")),
            parse(X, &fields("fc27e50")),
            parse(X, &fields(&"g".repeat(40))),
        ]
        .map(|parsed| parsed.err().map(|err: String| first_words(&err))),
        [
            Some(String::from("the table's key")),
            Some(String::from("the table's key")),
            Some(String::from("the table's key")),
            Some(String::from("the table's key")),
            Some(String::from("the table's key")),
            Some(String::from("missing field `title`")),
            Some(String::from("root is not")),
            Some(String::from("root is not")),
            Some(String::from("root is not")),
        ]
    );
    assert!(parse(X, &good).is_ok());
    assert!(parse(X, &fields(&"a".repeat(64))).is_ok());
}

fn first_words(text: &str) -> String {
    text.split(' ').take(3).collect::<Vec<&str>>().join(" ")
}

#[test]
fn a_listing_is_by_id_and_names_the_tables_that_arent_projects() {
    let table = |key: &str, name: &str| {
        let text = format!(
            "name = \"{name}\"\ntitle = \"{name}\"\nroot = \"{ROOT}\"\n"
        );
        let read = toml::from_str(&text).unwrap_or_default();
        (String::from(key), toml::Value::Table(read))
    };
    let Listing {
        projects, problems, ..
    } = tabled(Vec::from([
        table("zeta00", "zeta"),
        table("a1fa00", "alpha"),
        table("Bad", "bad"),
        table("01m7r5n23kp17wyfj138e0bcnf", "old"),
        (String::from("g0ne00"), toml::Value::from("no table")),
        table("000001", "same"),
        table("000002", "same"),
    ]));
    assert_eq!(
        projects
            .iter()
            .map(|known| known.name.as_str())
            .collect::<Vec<_>>(),
        ["alpha", "zeta"]
    );
    assert_eq!(
        problems,
        [
            "home.toml [projects.Bad]: the table's key is not a project id of 6 base 32 digits",
            "home.toml [projects.01m7r5n23kp17wyfj138e0bcnf]: the table's key is not a project id of 6 base 32 digits",
            "home.toml [projects.g0ne00]: invalid type: string \"no table\", expected struct File",
            "home.toml [projects.000001]: another project is also called \"same\"",
            "home.toml [projects.000002]: another project is also called \"same\"",
        ]
    );
}

#[test]
fn a_renamed_project_keeps_its_id_and_its_checkouts() {
    let folder = "7r5n23";
    let renamed = parse(
        folder,
        &format!(
            "name = \"orchestra\"\ntitle = \"Orchestra\"\nremote = \"{REMOTE}\"\n\
             root = \"{ROOT}\"\n"
        ),
    );
    let found = BTreeMap::from([(
        id(folder),
        Vec::from([checkout("/a", Origin::Found)]),
    )]);
    let shown = renamed.clone().map(|project| {
        view(
            REMOTE,
            &Sync::new(),
            &[project],
            Found {
                checkouts: &found,
                cloning: &BTreeMap::new(),
                flow: None,
                issues: &BTreeMap::new(),
                canvases: &BTreeMap::new(),
                milestones: &BTreeMap::new(),
                graph: &[],
                unpushed: 0,
            },
        )
        .projects
    });
    assert_eq!(
        (
            renamed.map(|project| (project.id, project.name, project.title)),
            shown.map(|projects| {
                projects
                    .into_iter()
                    .map(|project| project.checkouts)
                    .collect::<Vec<_>>()
            }),
            Stored::kept(None, &found).checkouts.get("/a"),
        ),
        (
            Ok((
                id(folder),
                String::from("orchestra"),
                String::from("Orchestra"),
            )),
            Ok(Vec::from([Vec::from([checkout("/a", Origin::Found)])])),
            Some(&id(folder)),
        )
    );
}

#[test]
fn candidates_are_known_paths_then_each_root_s_directories_each_once() {
    let roots = [
        Root {
            path: String::from("/home/me/projects/"),
            entries: Vec::from([
                String::from(".cache"),
                String::from(".cache/sop"),
                String::from("apps"),
                String::from("apps/.git"),
                String::from("apps/conductor"),
                String::from("conductor"),
                String::from("_old"),
                String::from("_old/conductor"),
                String::from("Archives/sop"),
            ]),
        },
        Root {
            path: String::from("/srv"),
            entries: Vec::from([String::from("sop")]),
        },
    ];
    assert_eq!(
        candidates(
            &roots,
            &[
                String::from("/home/me/projects/conductor"),
                String::from("/data/projects/cnd000"),
            ],
        ),
        [
            "/home/me/projects/conductor",
            "/data/projects/cnd000",
            "/home/me/projects/apps",
            "/home/me/projects/apps/conductor",
            "/srv/sop",
        ]
    );
}

#[test]
fn the_host_clones_each_project_into_a_folder_of_its_id() {
    let projects = [project("conductor", Some(REMOTE)), project("sop", None)];
    assert_eq!(
        clone_paths("/data/projects/", &projects),
        ["/data/projects/cnd000", "/data/projects/s0p000"]
    );
}

#[test]
fn a_checkout_has_the_root_and_the_remote_however_it_is_spelled() {
    let projects = [
        project("conductor", Some(REMOTE)),
        project("sop", None),
        project("other", Some("https://github.com/JimLundin/other.git")),
    ];
    let probes = [
        probe(
            "/a",
            &[ROOT],
            Some("git@github.com:JimLundin/conductor.git"),
        ),
        probe(
            "/b",
            &[OTHER, ROOT],
            Some("https://GitHub.com/JimLundin/conductor/"),
        ),
        probe("/c", &[OTHER], Some(REMOTE)),
        probe(
            "/d",
            &[ROOT],
            Some("https://github.com/someone/conductor.git"),
        ),
        probe("/e", &[ROOT], None),
        probe("/a", &[ROOT], Some(REMOTE)),
        probe("/data/projects/cnd000", &[ROOT], Some(REMOTE)),
        probe("/data/projects/s0p000", &[OTHER], None),
    ];
    assert_eq!(
        matched(&projects, &probes, "/data/projects"),
        BTreeMap::from([
            (
                id("conductor"),
                Vec::from([
                    checkout("/a", Origin::Found),
                    checkout("/b", Origin::Found),
                    checkout("/data/projects/cnd000", Origin::Cloned),
                ])
            ),
            (id("sop"), Vec::from([checkout("/e", Origin::Found)])),
        ])
    );
}

#[test]
fn home_and_project_snapshots_use_credential_free_addresses()
-> Result<(), serde_json::Error> {
    let private = "https://synthetic-user:synthetic-password@github.com/JimLundin/conductor.git?access_token=synthetic-query#synthetic-fragment";
    let projects = [project("conductor", Some(private))];
    let shown = view(
        private,
        &Sync::new(),
        &projects,
        Found {
            checkouts: &BTreeMap::new(),
            cloning: &BTreeMap::new(),
            flow: None,
            issues: &BTreeMap::new(),
            canvases: &BTreeMap::new(),
            milestones: &BTreeMap::new(),
            graph: &[],
            unpushed: 0,
        },
    );
    assert_eq!(shown.remote, REMOTE);
    assert_eq!(
        shown
            .projects
            .first()
            .and_then(|project| project.remote.as_deref()),
        Some(REMOTE)
    );
    assert_eq!(
        remote_of(&projects, &id("conductor")),
        Ok(String::from(private))
    );
    assert_eq!(normal(private), normal(REMOTE));
    let local = "/srv/repository?literal#local.git";
    assert_eq!(vcs::remote::display(local), local);
    let file = "file:///srv/repository%3Fliteral%23local.git";
    assert_eq!(vcs::remote::display(file), file);
    let json = serde_json::to_string(&shown)?;
    assert!(json.contains(REMOTE));
    assert!(!json.contains("synthetic-"));
    assert!(!format!("{shown:?}").contains("synthetic-"));
    Ok(())
}

#[test]
fn the_host_clones_without_a_clone_pulls_with_one_and_replays_its_changes() {
    assert_eq!(
        [next(false, false), next(true, false), next(true, true)],
        [Git::Clone, Git::Pull, Git::Replay]
    );
    assert_eq!(next(false, true), Git::Clone);
}

#[test]
fn a_sync_succeeds_falls_behind_or_fails_and_keeps_its_last_success() {
    let reason = || String::from("could not resolve host");
    let first = Sync::default();
    assert_eq!(first, Sync::new());
    assert_eq!(first.status, HomeSync::Syncing);
    let failed = first.after(Err(reason()), false, UnixSecs(10));
    assert_eq!(
        failed,
        Sync {
            synced: None,
            attempted: Some(UnixSecs(10)),
            status: HomeSync::Failed { reason: reason() },
        }
    );
    let synced = failed.after(Ok(()), true, UnixSecs(20));
    assert_eq!(
        synced,
        Sync {
            synced: Some(UnixSecs(20)),
            attempted: Some(UnixSecs(20)),
            status: HomeSync::Synced,
        }
    );
    assert_eq!(
        synced.after(Err(reason()), true, UnixSecs(30)),
        Sync {
            synced: Some(UnixSecs(20)),
            attempted: Some(UnixSecs(30)),
            status: HomeSync::Behind { reason: reason() },
        }
    );
}

#[test]
fn a_read_pulls_first_unless_the_host_tried_within_the_bound() {
    const FRESH: Duration = Duration::from_secs(30);
    let tried = Sync::new().after(Ok(()), true, UnixSecs(100));
    assert_eq!(
        [
            Sync::new().due(UnixSecs(0), FRESH),
            tried.due(UnixSecs(129), FRESH),
            tried.due(UnixSecs(130), FRESH),
            tried.due(UnixSecs(50), FRESH),
        ],
        [true, false, true, false]
    );
}

fn home(checkouts: &[&str]) -> Home {
    view(
        REMOTE,
        &Sync::new().after(Ok(()), true, UnixSecs(5)),
        &[project("conductor", Some(REMOTE)), project("sop", None)],
        Found {
            checkouts: &BTreeMap::from([(
                id("conductor"),
                checkouts
                    .iter()
                    .map(|path| checkout(path, Origin::Found))
                    .collect(),
            )]),
            cloning: &BTreeMap::from([(
                id("sop"),
                Cloning::Failed {
                    reason: String::from("no"),
                },
            )]),
            flow: None,
            issues: &BTreeMap::new(),
            canvases: &BTreeMap::new(),
            milestones: &BTreeMap::new(),
            graph: &[],
            unpushed: 2,
        },
    )
}

#[test]
fn the_home_sends_its_last_sync_as_synced_secs() {
    let sent = serde_json::to_value(home(&[])).unwrap_or_default();
    assert_eq!(
        (sent.get("synced_secs"), sent.get("synced")),
        (Some(&serde_json::Value::from(5)), None)
    );
}

#[test]
fn the_view_gives_each_project_its_checkouts_and_its_clone() {
    let shown = home(&["/a", "/b"]);
    assert_eq!(
        (
            shown.remote.as_str(),
            shown.synced_secs,
            &shown.sync,
            shown.unpushed
        ),
        (REMOTE, Some(UnixSecs(5)), &HomeSync::Synced, 2)
    );
    assert_eq!(
        shown.projects,
        [
            crate::Project {
                id: id("conductor"),
                name: String::from("conductor"),
                title: String::from("The conductor"),
                remote: Some(String::from(REMOTE)),
                profiles: Vec::from([String::from("rust")]),
                provides: Vec::new(),
                checkouts: Vec::from([
                    checkout("/a", Origin::Found),
                    checkout("/b", Origin::Found),
                ]),
                cloning: Cloning::Idle,
                issues: Vec::new(),
                milestones: Vec::new(),
                milestones_failure: None,
            },
            crate::Project {
                id: id("sop"),
                name: String::from("sop"),
                title: String::from("The sop"),
                remote: None,
                profiles: Vec::from([String::from("rust")]),
                provides: Vec::new(),
                checkouts: Vec::new(),
                cloning: Cloning::Failed {
                    reason: String::from("no"),
                },
                issues: Vec::new(),
                milestones: Vec::new(),
                milestones_failure: None,
            },
        ]
    );
}

#[test]
fn a_session_on_a_project_starts_in_its_first_checkout() {
    let shown = home(&["/a", "/b"]);
    let unchecked = home(&[]);
    assert_eq!(
        [
            first_checkout(Some(&shown), id("conductor")),
            first_checkout(None, id("conductor")),
            first_checkout(Some(&shown), id("nope")),
            first_checkout(Some(&unchecked), id("conductor")),
        ],
        [
            Ok(CheckoutLocation(String::from("/a"))),
            Err(HomeRefusal::NoHome),
            Err(HomeRefusal::UnknownProject),
            Err(HomeRefusal::NotCheckedOut),
        ]
    );
}

#[test]
fn only_a_known_project_with_a_remote_clones() {
    let projects = [project("conductor", Some(REMOTE)), project("sop", None)];
    assert_eq!(
        [
            remote_of(&projects, &id("conductor")),
            remote_of(&projects, &id("sop")),
            remote_of(&projects, &id("nope")),
        ],
        [
            Ok(String::from(REMOTE)),
            Err(HomeRefusal::NoRemote),
            Err(HomeRefusal::UnknownProject),
        ]
    );
    assert_eq!(
        [cloned(Ok(())), cloned(Err(String::from("denied")))],
        [
            Cloning::Idle,
            Cloning::Failed {
                reason: String::from("denied")
            }
        ]
    );
}

#[test]
fn the_store_keeps_the_remote_unless_given_one_and_every_checkout() {
    let stored = Stored::kept(
        Some(String::from("kept")),
        &BTreeMap::from([
            (
                id("a"),
                Vec::from([
                    checkout("/a2", Origin::Found),
                    checkout("/a", Origin::Cloned),
                ]),
            ),
            (id("b"), Vec::from([checkout("/b", Origin::Found)])),
        ]),
    );
    assert_eq!(
        stored.checkouts,
        BTreeMap::from([
            (String::from("/a"), id("a")),
            (String::from("/a2"), id("a")),
            (String::from("/b"), id("b")),
        ])
    );
    assert_eq!(
        [
            stored.remote(Some(String::from("given"))),
            stored.remote(None),
            Stored::default().remote(None),
        ],
        [
            Some(String::from("given")),
            Some(String::from("kept")),
            None
        ]
    );
    assert_eq!(stored.known(), ["/a", "/a2", "/b"]);
}
