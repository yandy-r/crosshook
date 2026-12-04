use super::FetchError;

/// Reads `response`'s body, failing with [`FetchError::TooLarge`] as soon as
/// it would exceed `max_bytes`.
///
/// A declared `Content-Length` over the cap fails before any read, and an
/// undeclared or understated length is stopped chunk by chunk, so no more
/// than `max_bytes` is ever buffered.
pub(crate) async fn read_body_limited(
    mut response: reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, FetchError> {
    if response
        .content_length()
        .is_some_and(|declared| declared > max_bytes as u64)
    {
        return Err(FetchError::TooLarge);
    }

    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(FetchError::network)? {
        if body.len() + chunk.len() > max_bytes {
            return Err(FetchError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}
