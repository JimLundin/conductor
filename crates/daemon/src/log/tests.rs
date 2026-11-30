use agents::Output;
use agents::{Auth, Models, Provider};
use host::log::{Epoch, HostSeq};
use host::registry::{
    Availability, Catalog, InstanceId, InstanceStatus, Instances,
};
use host::session::{EventKind, SessionId};

use super::{Log, Welcome};

fn delta(text: &str) -> EventKind {
    EventKind::Agent(Output::AssistantDelta {
        text: String::from(text),
    })
}

fn message(text: &str) -> EventKind {
    EventKind::Agent(Output::AssistantMessage {
        text: String::from(text),
    })
}

fn instances() -> Instances {
    Instances(
        [Provider::new("claude"), Provider::new("codex")]
            .into_iter()
            .zip([
                Availability::Available {
                    auth: Auth::SignedIn,
                    models: Models::none(),
                },
                Availability::Unavailable {
                    reason: String::from("not in this test"),
                },
            ])
            .map(|(provider, availability)| {
                (InstanceId::own(provider), InstanceStatus { availability })
            })
            .collect(),
    )
}

#[tokio::test]
async fn deltas_go_live_with_the_last_seq_and_are_never_replayed()
-> Result<(), Box<dyn std::error::Error>> {
    let log = Log::spawn(String::from("test"), host::log::Epoch(5));
    let mut live = log.subscribe(HostSeq::BEFORE_FIRST).await?.live;
    log.append(SessionId(1), EventKind::SessionReady).await?;
    log.append(SessionId(1), delta("a")).await?;
    log.append(
        SessionId(1),
        EventKind::Agent(Output::ReasoningDelta {
            text: String::from("thinking"),
        }),
    )
    .await?;
    log.append(SessionId(1), message("a")).await?;
    assert_eq!(
        log.welcome(instances(), Catalog::default(), None).await?,
        Welcome {
            host: String::from("test"),
            epoch: Epoch(5),
            head_seq: HostSeq(2),
            instances: instances(),
            catalog: Catalog::default(),
            home: None,
        }
    );
    let seen = [
        live.recv().await?,
        live.recv().await?,
        live.recv().await?,
        live.recv().await?,
    ];
    assert_eq!(
        seen.into_iter()
            .map(|event| (event.seq, event.kind))
            .collect::<Vec<(HostSeq, EventKind)>>(),
        [
            (HostSeq(1), EventKind::SessionReady),
            (HostSeq(1), delta("a")),
            (
                HostSeq(1),
                EventKind::Agent(Output::ReasoningDelta {
                    text: String::from("thinking"),
                }),
            ),
            (HostSeq(2), message("a")),
        ]
    );
    let replay = log.subscribe(HostSeq(1)).await?.replay;
    assert_eq!(
        replay
            .into_iter()
            .map(|event| (event.seq, event.kind))
            .collect::<Vec<(HostSeq, EventKind)>>(),
        [(HostSeq(2), message("a"))]
    );
    Ok(())
}
