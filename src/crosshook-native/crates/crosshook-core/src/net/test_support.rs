//! Loopback helpers shared by the fetch-policy tests.

use std::sync::Arc;

use reqwest::Url;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::UrlRule;

/// Accepts only URLs on `origin` (scheme, host and port), standing in for a
/// production rule so tests can talk to a loopback server.
pub(crate) fn origin_rule(origin: &str) -> UrlRule {
    let origin = Url::parse(origin).expect("test origin parses").origin();
    Arc::new(move |candidate: &Url| candidate.origin() == origin)
}

/// Serves one chunked RSS response with no `Content-Length`, streaming
/// `chunks` chunks of `chunk_len` bytes, so only a streamed limit can stop
/// it. Returns the server's base URL.
pub(crate) async fn chunked_server(chunks: usize, chunk_len: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = [0_u8; 1024];
        let _ = socket.read(&mut request).await;
        let head = "HTTP/1.1 200 OK\r\ncontent-type: application/rss+xml\r\n\
                    transfer-encoding: chunked\r\nconnection: close\r\n\r\n";
        if socket.write_all(head.as_bytes()).await.is_err() {
            return;
        }
        let chunk = vec![b' '; chunk_len];
        for _ in 0..chunks {
            let frame = format!("{chunk_len:x}\r\n");
            if socket.write_all(frame.as_bytes()).await.is_err()
                || socket.write_all(&chunk).await.is_err()
                || socket.write_all(b"\r\n").await.is_err()
            {
                return;
            }
        }
        let _ = socket.write_all(b"0\r\n\r\n").await;
    });
    format!("http://{address}/")
}
