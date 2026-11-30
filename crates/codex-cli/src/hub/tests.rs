use codex::{ThreadEvent, TurnId};
use install::Home;
use tokio::sync::{mpsc, oneshot, watch};

use super::{
    Command, Input, OVERFLOW, Route, Routed, ServerOptions, Task, connect,
    relay,
};
use codex::{CodexEvent, ThreadId};

fn task() -> Task {
    let mut task = Task::new(ServerOptions {
        codex_path: "codex".into(),
        home: Home::User,
        credential: None,
        cwd: ".".into(),
    });
    let (reply, _) = oneshot::channel();
    let _: Vec<super::Effect> =
        task.machine.step(Input::Command(Command::Models(reply)));
    let _: Vec<super::Effect> = task.machine.step(Input::Spawned(Ok(())));
    task
}

fn event(thread: &ThreadId, turn: &str) -> CodexEvent {
    CodexEvent::Thread {
        thread: thread.clone(),
        event: ThreadEvent::TurnStarted {
            turn: TurnId(String::from(turn)),
        },
    }
}

#[tokio::test]
async fn a_paused_receiver_preserves_order_without_blocking_another_thread()
-> Result<(), &'static str> {
    let mut task = task();
    let paused = ThreadId(String::from("paused"));
    let active = ThreadId(String::from("active"));
    let (paused_sender, mut paused_receiver) = mpsc::channel(1);
    let (active_sender, mut active_receiver) = mpsc::channel(1);
    task.install_route(paused.clone(), paused_sender, Vec::new())
        .await
        .map_err(|_| "stopped")?;
    task.install_route(active.clone(), active_sender, Vec::new())
        .await
        .map_err(|_| "stopped")?;

    let first = event(&paused, "first");
    let second = event(&paused, "second");
    let other = event(&active, "other");
    for event in [&first, &second, &other] {
        task.apply_input_depth_first(Input::Event(Some(event.clone())))
            .await
            .map_err(|_| "stopped")?;
    }
    assert_eq!(active_receiver.recv().await, Some(Routed::Codex(other)));
    assert_eq!(paused_receiver.recv().await, Some(Routed::Codex(first)));
    assert_eq!(paused_receiver.recv().await, Some(Routed::Codex(second)));
    Ok(())
}

#[tokio::test]
async fn a_full_route_delivers_accepted_events_then_disconnects()
-> Result<(), &'static str> {
    let mut task = task();
    let thread = ThreadId(String::from("paused"));
    let (events, queued) = mpsc::channel(1);
    let (terminal, closing) = watch::channel(None);
    task.apply_input_depth_first(Input::Opened {
        thread: thread.clone(),
        route: Route {
            events,
            terminal,
            generation: 1,
        },
        generation: 1,
    })
    .await
    .map_err(|_| "stopped")?;

    let accepted = event(&thread, "accepted");
    for event in [accepted.clone(), event(&thread, "over capacity")] {
        task.apply_input_depth_first(Input::Event(Some(event)))
            .await
            .map_err(|_| "stopped")?;
    }
    assert!(matches!(
        task.machine
            .step::<(), ()>(codex::hub::Input::Event(Some(event(
                &thread, "later"
            ))))
            .as_slice(),
        [codex::hub::Effect::Unrouted(_)]
    ));
    let (sender, mut receiver) = mpsc::channel(1);
    let task = tokio::spawn(relay(thread.clone(), 1, queued, closing, sender));
    assert_eq!(receiver.recv().await, Some(Routed::Codex(accepted)));
    assert_eq!(
        receiver.recv().await,
        Some(Routed::Stopped {
            reason: String::from(OVERFLOW)
        })
    );
    assert!(receiver.recv().await.is_none());
    assert_eq!(task.await.map_err(|_| "relay failed")?, (thread, 1));
    Ok(())
}

#[tokio::test]
async fn early_events_are_delivered_when_an_open_completes()
-> Result<(), &'static str> {
    let mut task = task();
    let (unblock, blocked) = oneshot::channel();
    let (reply, _) = oneshot::channel();
    task.opens.spawn(async move {
        let _ = blocked.await;
        super::Completed {
            reply,
            outcome: Err(super::Error::Exited),
        }
    });
    let thread = ThreadId(String::from("opening"));
    let first = event(&thread, "early");
    task.apply_input_depth_first(Input::Event(Some(first.clone())))
        .await
        .map_err(|_| "stopped")?;
    assert!(unblock.send(()).is_ok());
    let _ = task.opens.join_next().await;

    let (sender, mut events) = mpsc::channel(1);
    let early = task.early.open(&thread).map_err(|_| "overflowed")?;
    task.install_route(thread.clone(), sender, early)
        .await
        .map_err(|_| "stopped")?;
    let later = event(&thread, "later");
    task.apply_input_depth_first(Input::Event(Some(later.clone())))
        .await
        .map_err(|_| "stopped")?;
    assert_eq!(events.recv().await, Some(Routed::Codex(first)));
    assert_eq!(events.recv().await, Some(Routed::Codex(later)));
    Ok(())
}

#[tokio::test]
async fn quiet_and_cancelled_sessions_leave_no_routes()
-> Result<(), &'static str> {
    let mut task = task();
    let thread = ThreadId(String::from("quiet"));
    let (reply, cancel) = oneshot::channel();
    drop(cancel);
    assert!(connect((), reply).is_none());

    for _ in 0..3 {
        let (sender, events) = mpsc::channel(1);
        task.install_route(thread.clone(), sender, Vec::new())
            .await
            .map_err(|_| "stopped")?;
        drop(events);
        let (gone, generation) = task
            .relays
            .join_next()
            .await
            .ok_or("no relay")?
            .map_err(|_| "relay failed")?;
        task.apply_input_depth_first(Input::Gone {
            thread: gone,
            generation,
        })
        .await
        .map_err(|_| "stopped")?;
        assert!(matches!(
            task.machine
                .step::<(), ()>(codex::hub::Input::Event(Some(event(
                    &thread, "later"
                ))))
                .as_slice(),
            [codex::hub::Effect::Unrouted(_)]
        ));
    }
    Ok(())
}
