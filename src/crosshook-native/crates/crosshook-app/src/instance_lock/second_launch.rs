//! What a second launch does when another CrossHook holds the instance lock:
//! activate the running instance, and tell the user what happened. Shared by
//! every shell (Classic and the native UI) so the messages stay identical.

use super::{activate_running_instance, ActivationError, ActivationRequest, ACTIVATE_TIMEOUT};

/// Printed after the running instance raised its window.
pub const ACTIVATED_MESSAGE: &str = "CrossHook is already running; activated the existing window.";

/// Asks the running instance to raise its window (reading the launcher's
/// activation token from the environment). `Ok` carries the message for an
/// exit with status 0, `Err` the message for status 1. Call it outside any
/// Tokio runtime, before the shell starts one.
pub fn activate_second_launch() -> Result<&'static str, String> {
    activate_running_instance(ActivationRequest::from_env(), ACTIVATE_TIMEOUT)
        .map(|()| ACTIVATED_MESSAGE)
        .map_err(|error| second_launch_failure_message(&error))
}

/// What a failed second launch tells the user.
pub fn second_launch_failure_message(error: &ActivationError) -> String {
    const RETRY: &str = "close it or end the process and try again.";
    match error {
        ActivationError::TimedOut => format!(
            "CrossHook is already running but did not respond within {} s; {RETRY}",
            ACTIVATE_TIMEOUT.as_secs()
        ),
        ActivationError::ShuttingDown => {
            "The existing CrossHook is shutting down; try again in a few seconds.".to_owned()
        }
        // The name is claimed after the lock, so no owner also covers a first
        // start that is still migrating.
        ActivationError::NoOwner | ActivationError::Starting => {
            "The existing CrossHook is starting up or shutting down; try again in a few seconds."
                .to_owned()
        }
        ActivationError::RaiseFailed => {
            "CrossHook is already running but could not bring its window to the front.".to_owned()
        }
        ActivationError::Rejected(detail) => format!(
            "CrossHook is already running but the activation request was rejected ({detail}); {RETRY}"
        ),
        ActivationError::Bus(detail) => format!(
            "CrossHook is already running but could not be reached over the session bus \
             ({detail}); {RETRY}"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_messages_distinguish_each_error() {
        let timeout = second_launch_failure_message(&ActivationError::TimedOut);
        assert!(timeout.starts_with("CrossHook is already running but did not respond within 2 s"));
        assert!(timeout.contains("close it or end the process"));
        assert_eq!(
            second_launch_failure_message(&ActivationError::ShuttingDown),
            "The existing CrossHook is shutting down; try again in a few seconds."
        );
        for starting in [ActivationError::NoOwner, ActivationError::Starting] {
            assert_eq!(
                second_launch_failure_message(&starting),
                "The existing CrossHook is starting up or shutting down; try again in a few seconds."
            );
        }
        assert_eq!(
            second_launch_failure_message(&ActivationError::RaiseFailed),
            "CrossHook is already running but could not bring its window to the front."
        );
        // An unrelated owner's error is shown with its detail, not as a shutdown.
        let rejected = second_launch_failure_message(&ActivationError::Rejected(
            "org.example.Error.Nope: no".into(),
        ));
        assert!(rejected.contains("activation request was rejected (org.example.Error.Nope: no)"));
        assert!(!rejected.contains("shutting down"));
        let bus = second_launch_failure_message(&ActivationError::Bus("no socket".into()));
        assert!(bus.contains("could not be reached over the session bus (no socket)"));
    }
}
