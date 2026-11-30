use alloc::collections::BTreeSet;

use super::{Effort, ModelChoice, ModelId, Models};

#[test]
fn the_pickers_offer_the_default_then_the_models_and_their_efforts() {
    let models = Models {
        choices: Vec::from([
            ModelChoice {
                id: ModelId(String::from("opus")),
                name: String::from("Opus"),
                description: String::from("best"),
                efforts: BTreeSet::from([Effort::Low, Effort::Max]),
            },
            ModelChoice {
                id: ModelId(String::from("haiku")),
                name: String::from("Haiku"),
                description: String::from("fast"),
                efforts: BTreeSet::from([Effort::High]),
            },
        ]),
        default: Some(ModelId(String::from("opus"))),
    };
    let haiku = ModelId(String::from("haiku"));
    assert_eq!(
        (
            models.default_label(),
            Models::none().default_label(),
            models.efforts(None),
            models.efforts(Some(&haiku)),
            Models::none().efforts(None),
            models.kept_effort(Some(&haiku), Some(Effort::Max)),
            models.kept_effort(Some(&haiku), Some(Effort::High)),
        ),
        (
            String::from("Default (Opus)"),
            String::from("Default"),
            BTreeSet::from([Effort::Low, Effort::Max]),
            BTreeSet::from([Effort::High]),
            BTreeSet::new(),
            None,
            Some(Effort::High),
        )
    );
}

#[test]
fn each_effort_reads_back_from_its_word() {
    let all = [
        Effort::Low,
        Effort::Medium,
        Effort::High,
        Effort::XHigh,
        Effort::Max,
        Effort::Ultra,
    ];
    assert_eq!(
        all.iter().map(Effort::wire).collect::<Vec<_>>(),
        ["low", "medium", "high", "xhigh", "max", "ultra"]
    );
    assert_eq!(
        all.map(|effort| Effort::parse(effort.wire())),
        all.map(Some)
    );
    assert_eq!(Effort::parse("minimal"), None);
}

#[test]
fn a_listing_gives_its_known_efforts_lowest_first_once_each() {
    assert_eq!(
        Effort::listed(&["max", "minimal", "low", "high", "low"])
            .into_iter()
            .collect::<Vec<_>>(),
        [Effort::Low, Effort::High, Effort::Max]
    );
}

#[test]
fn efforts_order_by_rank_from_low_to_ultra() {
    let ranked = BTreeSet::from([
        Effort::Ultra,
        Effort::Max,
        Effort::XHigh,
        Effort::High,
        Effort::Medium,
        Effort::Low,
    ]);
    assert_eq!(
        ranked.iter().map(Effort::wire).collect::<Vec<_>>(),
        ["low", "medium", "high", "xhigh", "max", "ultra"]
    );
    assert_eq!(
        ranked.into_iter().map(Effort::rank).collect::<Vec<_>>(),
        [0, 1, 2, 3, 4, 5]
    );
}

#[test]
fn a_model_is_found_by_its_id() {
    let choice = |id: &str| ModelChoice {
        id: ModelId(String::from(id)),
        name: String::from(id),
        description: String::new(),
        efforts: BTreeSet::new(),
    };
    let models = Models {
        choices: Vec::from([choice("opus"), choice("haiku")]),
        default: None,
    };
    assert_eq!(
        models.find(&ModelId(String::from("haiku"))),
        Some(&choice("haiku"))
    );
    assert_eq!(models.find(&ModelId(String::from("sonnet"))), None);
}
