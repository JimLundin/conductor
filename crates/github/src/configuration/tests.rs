use super::*;

fn flow() -> Result<Flow, String> {
    home::flow::load(include_str!("../../../home/src/flow/test-flow.toml"))
}

#[test]
fn defaults_follow_flow_roles() -> Result<(), String> {
    let config = load("", &flow()?, ProjectId::new(71))?;
    assert_eq!(
        config.defaults,
        Defaults {
            open: String::from("open"),
            completed: String::from("done"),
            not_planned: String::from("dropped"),
            closed: String::from("done"),
        }
    );
    assert_eq!(
        config
            .fields
            .iter()
            .find(|field| field.name == "created")
            .map(|field| &field.source),
        Some(&FieldSource::CreationTime)
    );
    assert_eq!(
        config
            .fields
            .iter()
            .find(|field| field.name == "labels")
            .map(|field| &field.source),
        Some(&FieldSource::OrdinaryLabels)
    );
    assert_eq!(
        config
            .fields
            .iter()
            .find(|field| field.name == "branch")
            .map(|field| &field.source),
        Some(&FieldSource::Metadata)
    );
    assert_eq!(
        config
            .fields
            .iter()
            .find(|field| field.name == "priority")
            .map(|field| &field.source),
        Some(&FieldSource::Board)
    );
    Ok(())
}

#[test]
fn default_statuses_must_be_declared_with_a_fitting_role() -> Result<(), String>
{
    let flow = flow()?;
    for options in [
        "[defaults]\nopen='unknown'\ncompleted='done'\nnot_planned='dropped'\nclosed='done'",
        "[defaults]\nopen='done'\ncompleted='done'\nnot_planned='dropped'\nclosed='done'",
    ] {
        assert!(
            load(options, &flow, ProjectId::new(71)).is_err(),
            "accepted invalid mapping: {options}"
        );
    }
    Ok(())
}

#[test]
fn tracker_options_naming_label_mappings_fail_as_an_unknown_field()
-> Result<(), String> {
    for (options, field) in [
        ("namespace='work/'", "namespace"),
        (
            "[[fields]]\nname='priority'\nsource={kind='metadata'}",
            "fields",
        ),
    ] {
        let refused = load(options, &flow()?, ProjectId::new(71))
            .err()
            .ok_or("accepted a label mapping option")?;
        assert!(
            refused.contains(&format!("unknown field `{field}`")),
            "{refused}"
        );
    }
    Ok(())
}

#[test]
fn tracker_options_naming_relations_fail_as_an_unknown_field()
-> Result<(), String> {
    let refused = load(
        "[[relations]]\nname='parent'\nsource='metadata'",
        &flow()?,
        ProjectId::new(71),
    )
    .err()
    .ok_or("accepted a relations option")?;
    assert!(refused.contains("unknown field `relations`"), "{refused}");
    Ok(())
}
