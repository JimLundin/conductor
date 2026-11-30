use crate::CodexCredential;
use agents::Exit;
use serde_json::json;

use super::{
    Ask, Command, EarlyEvents, Effect, Hub, Input, Overflowed, Routed,
};
use crate::{CodexEvent, ThreadEvent, ThreadId, TurnId};

type Step = Effect<u8, char, &'static str, u16, &'static str>;
type Seen = Input<u8, char, &'static str, u16, &'static str>;

fn walk(hub: &mut Hub<u8, char, u16>, inputs: Vec<Seen>) -> Vec<Vec<Step>> {
    inputs.into_iter().map(|input| hub.step(input)).collect()
}

fn thread(asked: u8) -> Seen {
    Input::Command(Command::Thread(asked))
}

fn models(asked: char) -> Seen {
    Input::Command(Command::Models(asked))
}

fn credential(key: &str, reply: &'static str) -> Seen {
    Input::Command(Command::Credential {
        credential: Some(key_credential(key)),
        reply,
    })
}

fn key_credential(key: &str) -> CodexCredential {
    CodexCredential::Provider {
        name: String::from("gateway"),
        base_url: String::from("https://gateway.test"),
        key: String::from(key),
        model: String::from("m"),
    }
}

fn id(name: &str) -> ThreadId {
    ThreadId(String::from(name))
}

fn opened(name: &str, route: u16) -> Seen {
    Input::Opened {
        thread: id(name),
        route,
        generation: u64::from(route),
    }
}

fn turn(name: &str) -> CodexEvent {
    CodexEvent::Thread {
        thread: id(name),
        event: ThreadEvent::TurnStarted {
            turn: TurnId(String::from("tu_1")),
        },
    }
}

fn exit() -> Exit {
    Exit::Status(String::from("exit status: 1"))
}

fn exited() -> Routed {
    Routed::Codex(CodexEvent::Exited { status: exit() })
}

fn running() -> Hub<u8, char, u16> {
    let mut hub = Hub::new(None);
    let _ = walk(
        &mut hub,
        Vec::from([
            thread(1),
            Input::Spawned(Ok(())),
            opened("th_1", 1),
            thread(2),
            opened("th_2", 2),
        ]),
    );
    hub
}

#[test]
fn asks_wait_for_the_server_the_first_one_starts() {
    let mut hub = Hub::new(Some(key_credential("k1")));
    let seen = walk(
        &mut hub,
        Vec::from([
            thread(1),
            models('a'),
            thread(2),
            Input::Spawned(Ok(())),
            models('b'),
        ]),
    );
    assert_eq!(
        seen,
        [
            Vec::from([Effect::Spawn(Some(key_credential("k1")))]),
            Vec::new(),
            Vec::new(),
            Vec::from([Effect::Open(1), Effect::List('a'), Effect::Open(2)]),
            Vec::from([Effect::List('b')]),
        ]
    );
}

#[test]
fn a_server_that_does_not_start_fails_every_waiting_ask() {
    let mut hub = Hub::new(None);
    let seen = walk(
        &mut hub,
        Vec::from([
            thread(1),
            models('a'),
            Input::Spawned(Err("no codex")),
            thread(2),
        ]),
    );
    assert_eq!(
        &seen[2..],
        [
            Vec::from([
                Effect::Fail(Ask::Thread(1), "no codex"),
                Effect::Fail(Ask::Models('a'), "no codex"),
            ]),
            Vec::from([Effect::Spawn(None)]),
        ]
    );
}

#[test]
fn each_event_goes_to_its_thread_until_its_session_is_gone() {
    let mut hub = running();
    let unknown = CodexEvent::Unknown(json!({ "method": "x" }));
    let seen = walk(
        &mut hub,
        Vec::from([
            Input::Event(Some(turn("th_2"))),
            Input::Gone {
                thread: id("th_2"),
                generation: 2,
            },
            Input::Event(Some(turn("th_2"))),
            Input::Event(Some(unknown.clone())),
        ]),
    );
    assert_eq!(
        seen,
        [
            Vec::from([Effect::Route {
                thread: id("th_2"),
                route: 2,
                routed: Routed::Codex(turn("th_2")),
            }]),
            Vec::new(),
            Vec::from([Effect::Unrouted(turn("th_2"))]),
            Vec::from([Effect::Unrouted(unknown)]),
        ]
    );
}

#[test]
fn every_thread_gets_the_exit_and_the_next_ask_starts_a_server() {
    let mut hub = running();
    let seen = walk(
        &mut hub,
        Vec::from([
            Input::Event(Some(CodexEvent::Exited { status: exit() })),
            Input::Event(Some(turn("th_1"))),
            thread(3),
        ]),
    );
    assert_eq!(
        seen,
        [
            Vec::from([
                Effect::Lost(exit()),
                Effect::Close {
                    route: 1,
                    routed: exited()
                },
                Effect::Close {
                    route: 2,
                    routed: exited()
                },
            ]),
            Vec::from([Effect::Unrouted(turn("th_1"))]),
            Vec::from([Effect::Spawn(None)]),
        ]
    );
}

#[test]
fn events_that_end_count_as_an_exit() {
    let mut hub = running();
    let seen: Vec<Step> = hub.step(Input::Event(None));
    let status = Exit::Unknown(String::from("the app-server's events ended"));
    assert_eq!(seen.first(), Some(&Effect::Lost(status)));
}

#[test]
fn a_new_credential_stops_the_server_and_closes_its_threads() {
    let mut hub = running();
    let stopped = || Routed::Stopped {
        reason: String::from("new Codex credential"),
    };
    let seen = walk(
        &mut hub,
        Vec::from([
            credential("k2", "first"),
            credential("k3", "again"),
            Input::Applied(true),
            models('a'),
        ]),
    );
    assert_eq!(
        seen,
        [
            Vec::from([
                Effect::Stop,
                Effect::Close {
                    route: 1,
                    routed: stopped()
                },
                Effect::Close {
                    route: 2,
                    routed: stopped()
                },
                Effect::Configured("first"),
            ]),
            Vec::from([Effect::Configured("again")]),
            Vec::new(),
            Vec::from([Effect::SpawnConfigured(Some(key_credential("k3")))]),
        ]
    );
}

#[test]
fn a_server_starting_with_an_old_credential_is_replaced_before_use() {
    let mut hub = Hub::new(None);
    let seen = walk(
        &mut hub,
        Vec::from([
            models('a'),
            credential("k2", "set"),
            Input::Spawned(Ok(())),
            Input::Spawned(Ok(())),
        ]),
    );
    assert_eq!(
        &seen[1..],
        [
            Vec::from([Effect::Configured("set")]),
            Vec::from([
                Effect::Stop,
                Effect::Spawn(Some(key_credential("k2")))
            ]),
            Vec::from([Effect::List('a')]),
        ]
    );
}

#[test]
fn a_thread_opened_after_its_server_went_gets_the_exit() {
    let mut hub = Hub::<u8, char, u16>::new(None);
    let seen: Vec<Step> = hub.step(opened("th_1", 1));
    assert_eq!(
        seen,
        Vec::from([Effect::Close {
            route: 1,
            routed: Routed::Codex(CodexEvent::Exited {
                status: Exit::Unknown(String::from("the app-server had gone")),
            }),
        }])
    );
}

#[test]
fn closing_the_hub_ends_it() {
    let mut hub = running();
    let seen: Vec<Step> = hub.step(Input::Closed);
    assert_eq!(seen, Vec::from([Effect::End]));
}

#[test]
fn early_events_past_the_limit_fail_opens_until_the_batch_settles() {
    let mut early = EarlyEvents::default();
    for _ in 0..EarlyEvents::LIMIT {
        assert_eq!(early.capture(turn("th_1"), true), None);
    }
    assert_eq!(early.open(&id("th_2")), Ok(Vec::new()));
    assert_eq!(early.capture(turn("th_1"), true), None);
    assert_eq!(early.open(&id("th_1")), Err(Overflowed));
    assert_eq!(early.open(&id("th_2")), Err(Overflowed));
    early.settle();
    assert_eq!(early.capture(turn("th_2"), true), None);
    assert_eq!(early.open(&id("th_2")), Ok(Vec::from([turn("th_2")])));
}
