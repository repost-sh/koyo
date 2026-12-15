//! A browser's connection to a worktree's Editor's server, as `ConnectEditor` carries it: the
//! server's socket connected, what the browser sends written to it, and what it answers sent
//! back, until either side ends, which ends the other.

use std::path::Path;
use std::pin::Pin;

use bytes::Bytes;
use koyo_proto::workspace::v1 as pb;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::UnixStream;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tokio_stream::{Stream, StreamExt as _};
use tonic::{Status, Streaming};

/// The most bytes one message carries.
const PIECE: usize = 64 * 1024;
/// How many pieces read may wait to be sent before reading waits.
const PIECES_AHEAD: usize = 8;

/// What the service sends a browser's connection.
pub type Tunnel = Pin<Box<dyn Stream<Item = Result<pb::ConnectEditorResponse, Status>> + Send>>;

/// Joins what the browser sends, `sent`, to the server listening on `socket`.
pub async fn join(
    socket: &Path,
    mut sent: Streaming<pb::ConnectEditorRequest>,
) -> Result<Tunnel, Status> {
    let stream = UnixStream::connect(koyo_daemon::socket_address(socket))
        .await
        .map_err(|error| Status::unavailable(format!("the Editor's server: {error}")))?;
    let (mut reading, mut writing) = stream.into_split();
    tokio::spawn(async move {
        while let Some(Ok(message)) = sent.next().await {
            if let Some(pb::connect_editor_request::Kind::Data(data)) = message.kind
                && writing.write_all(&data).await.is_err()
            {
                break;
            }
        }
        let _ = writing.shutdown().await;
    });
    let (pieces, answered) = mpsc::channel(PIECES_AHEAD);
    tokio::spawn(async move {
        let mut buffer = vec![0u8; PIECE];
        loop {
            let read = match reading.read(&mut buffer).await {
                Ok(0) | Err(_) => return,
                Ok(read) => read,
            };
            let data = Bytes::copy_from_slice(&buffer[..read]);
            if pieces.send(Ok(pb::ConnectEditorResponse { data })).await.is_err() {
                return;
            }
        }
    });
    Ok(Box::pin(ReceiverStream::new(answered)))
}
