use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use home::flow::Flow;
use home::flow::command::{Change, Mutation};
use home::issue::{
    Datum, Issue, IssueWrite, Locator, NativeIssue, Observation, body::Body,
};
use home::tracker::Ids;
use home::{IssueId, ProjectId, UnixMillis};

use crate::access::Repositories;
use crate::configuration::{self, Configuration};
use crate::mapping::{Native, Record, observe, settling, writes};

const PROJECT: ProjectId = ProjectId::new(71);

fn flow() -> Result<Flow, String> {
    home::flow::load(include_str!("../../../../home/src/flow/test-flow.toml"))
}

fn mapping(flow: &Flow) -> Result<Configuration, String> {
    configuration::load("", flow, PROJECT)
}

fn number(value: u64) -> Result<IssueId, String> {
    Ok(IssueId::of(
        &crate::IssueNumber::new(value).ok_or("no issue number")?,
    ))
}

fn native(kind: &str, milestone: Option<&str>) -> NativeIssue {
    NativeIssue {
        title: String::from("Native issue"),
        issue_type: None,
        body: String::from("Words"),
        labels: Vec::from([alloc::format!("work/kind/{kind}")]),
        open: true,
        reason: None,
        board: BTreeMap::new(),
        milestone: milestone.map(String::from),
    }
}

fn observed(
    native: NativeIssue,
    parent: Option<Native>,
) -> Result<Issue, String> {
    let flow = flow()?;
    let record = Record {
        id: number(42)?,
        locator: Locator {
            repository: String::from("owner/repo"),
            url: None,
            addresses: BTreeMap::new(),
        },
        created: UnixMillis(1000),
        native,
        parent,
        blocked_by: Some(Vec::new()),
    };
    let observation = observe(
        &flow,
        &mapping(&flow)?,
        &Ids::default().with(PROJECT, crate::ISSUER),
        &Repositories::default(),
        PROJECT,
        record,
    );
    Ok(observation.editable()?.0.clone())
}

fn set(title: &str) -> Mutation {
    Mutation::Set {
        field: String::from("milestone"),
        value: Datum::Text(String::from(title)),
    }
}

#[test]
fn a_spec_reads_its_native_milestone_as_its_milestone() -> Result<(), String> {
    let spec = observed(native("spec", Some("3. Owned playable slice")), None)?;
    assert_eq!(spec.text("milestone"), Some("3. Owned playable slice"));
    Ok(())
}

#[test]
fn an_issue_without_a_native_milestone_names_none() -> Result<(), String> {
    assert_eq!(
        observed(native("spec", None), None)?.text("milestone"),
        None
    );
    Ok(())
}

#[test]
fn a_spec_s_task_follows_its_spec_and_reads_no_milestone_of_its_own()
-> Result<(), String> {
    let task = observed(native("task", Some("Beta")), Some(Native::Here(40)))?;
    assert_eq!(task.text("milestone"), None);
    Ok(())
}

#[test]
fn a_standalone_task_reads_its_native_milestone() -> Result<(), String> {
    let task = observed(native("task", Some("Beta")), None)?;
    assert_eq!(task.text("milestone"), Some("Beta"));
    Ok(())
}

#[test]
fn setting_a_milestone_plans_the_native_milestone_and_nothing_else()
-> Result<(), String> {
    let flow = flow()?;
    let planned = writes(
        &flow,
        &mapping(&flow)?,
        &native("spec", None),
        &[set("Beta")],
    )?;
    assert_eq!(
        planned,
        [IssueWrite::Milestone {
            from: None,
            to: Some(String::from("Beta")),
        }]
    );
    Ok(())
}

#[test]
fn moving_and_clearing_a_milestone_plan_the_native_change() -> Result<(), String>
{
    let flow = flow()?;
    let config = mapping(&flow)?;
    let held = native("spec", Some("Alpha"));
    assert_eq!(
        writes(&flow, &config, &held, &[set("Beta")])?,
        [IssueWrite::Milestone {
            from: Some(String::from("Alpha")),
            to: Some(String::from("Beta")),
        }]
    );
    assert_eq!(
        writes(&flow, &config, &held, &[set("")])?,
        [IssueWrite::Milestone {
            from: Some(String::from("Alpha")),
            to: None,
        }]
    );
    assert_eq!(writes(&flow, &config, &held, &[set("Alpha")])?, []);
    Ok(())
}

#[test]
fn a_milestone_write_holds_once_the_issue_has_it_and_undoes_to_the_old_one() {
    let write = IssueWrite::Milestone {
        from: Some(String::from("Alpha")),
        to: Some(String::from("Beta")),
    };
    let moved = native("spec", Some("Beta"));
    assert!(write.holds(&moved));
    assert!(!write.holds(&native("spec", Some("Alpha"))));
    assert_eq!(write.undone(&moved).milestone.as_deref(), Some("Alpha"));
}

#[test]
fn a_new_spec_with_a_milestone_settles_onto_the_native_milestone()
-> Result<(), String> {
    let flow = flow()?;
    let issue = Issue {
        id: number(7)?,
        project: PROJECT,
        created: Some(UnixMillis(1000)),
        title: String::from("Open me on GitHub"),
        kind: String::from("spec"),
        status: String::from("open"),
        stage: Some(String::from("shape")),
        fields: BTreeMap::new(),
        links: BTreeMap::new(),
        body: String::new(),
        sections: Vec::new(),
        checklist: Vec::new(),
        log: Vec::new(),
        notes: Vec::new(),
        branch: String::new(),
        canvases: Vec::new(),
    };
    let change = Change {
        observation: Observation::mapped(issue, Body::of("")),
        created: true,
        mutations: Vec::from([set("Beta")]),
    };
    assert_eq!(
        settling(&flow, &mapping(&flow)?, &change)?,
        [
            IssueWrite::Board {
                field: String::from("Stage"),
                from: None,
                to: String::from("shape"),
            },
            IssueWrite::Milestone {
                from: None,
                to: Some(String::from("Beta")),
            },
        ]
    );
    Ok(())
}
