use super::{Command, Outcome};
use crate::NativeTurn;

#[test]
fn a_command_that_could_not_run_fails_with_its_own_outcome() {
    let reason = "the agent is not running";
    let failed = |command: Command| command.failed(reason);
    let error = || String::from(reason);
    assert_eq!(
        [
            failed(Command::Interrupt(NativeTurn(String::from("t")))),
            failed(Command::Shutdown),
        ],
        [
            Outcome::Interrupted(Err(error())),
            Outcome::ShutDown(Err(error())),
        ]
    );
}
