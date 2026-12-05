use std::future::Future;

use tokio_util::sync::CancellationToken;

use super::errors::InstallError;

pub(super) fn check_cancelled(cancel: Option<&CancellationToken>) -> Result<(), InstallError> {
    if cancel.is_some_and(CancellationToken::is_cancelled) {
        return Err(InstallError::Cancelled);
    }
    Ok(())
}

/// Only wrap operations that are safe to drop, such as waiting for HTTP data.
pub(super) async fn until_cancelled<T, E: From<InstallError>>(
    cancel: Option<&CancellationToken>,
    operation: impl Future<Output = Result<T, E>>,
) -> Result<T, E> {
    if let Some(token) = cancel {
        tokio::select! {
            biased;
            () = token.cancelled() => Err(InstallError::Cancelled.into()),
            result = operation => result,
        }
    } else {
        operation.await
    }
}
