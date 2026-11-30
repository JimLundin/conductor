use super::{Lifecycle, Report};
use crate::runtime::{Command, Event, Outcome, Started};
use crate::{CloseReason, Provider};
use crate::{NativeTurn, Note, Step};

fn start(lifecycle: &mut Lifecycle) {
    let started = Started {
        conversation: String::from("conversation"),
    };
    assert_eq!(
        lifecycle.started::<Report>(started.clone()),
        [Report::Emit(Event::Outcome(Outcome::Started(Ok(started))))],
    );
}

#[test]
fn calls_require_a_running_agent_and_shutdown_clears_it() {
    let mut lifecycle = Lifecycle::new();
    let call = Command::Interrupt(NativeTurn(String::from("turn")));
    let refused = Some(vec![Report::Emit(Event::Outcome(
        Outcome::Interrupted(Err(String::from("the agent is not running"))),
    ))]);
    assert_eq!(lifecycle.refusal::<Report>(&call), refused);
    assert_eq!(lifecycle.refusal::<Report>(&Command::Shutdown), None);

    start(&mut lifecycle);
    assert_eq!(lifecycle.refusal::<Report>(&call), None);
    assert_eq!(
        lifecycle.shut_down::<Report>(Ok(())),
        [Report::Emit(Event::Outcome(Outcome::ShutDown(Ok(()))))],
    );
    assert_eq!(lifecycle.refusal::<Report>(&call), refused);
    assert_eq!(lifecycle.ended::<Report>(), Vec::<Report>::new());
}

#[test]
fn closing_reports_the_reason_then_releases_once_the_events_end() {
    let mut lifecycle = Lifecycle::new();
    let frame = String::from("unmapped frame");
    assert_eq!(
        lifecycle.steps::<Report>(
            Vec::new(),
            Some(Note::unmapped(Provider::new("claude"), frame.clone(), None))
        ),
        [Report::Log(Note::Unmapped {
            provider: Provider::new("claude"),
            frame
        })],
    );
    assert_eq!(lifecycle.ended::<Report>(), Vec::<Report>::new());

    start(&mut lifecycle);
    let closed = |status: &str| {
        Step::Closed(CloseReason::Exited {
            status: String::from(status),
        })
    };
    let exited = closed("exit status: 1");
    assert_eq!(
        lifecycle.steps::<Report>(vec![exited.clone()], None),
        [Report::Emit(Event::Step(exited)), Report::Release],
    );
    assert_eq!(lifecycle.ended::<Report>(), Vec::<Report>::new());

    start(&mut lifecycle);
    assert_eq!(
        lifecycle.ended::<Report>(),
        [
            Report::Emit(Event::Step(closed("the agent's events ended"))),
            Report::Release,
        ],
    );
    assert_eq!(lifecycle.ended::<Report>(), Vec::<Report>::new());
}
