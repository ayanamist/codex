//! Adapt stdio JSON lines to the managed daemon's WebSocket transport.
use crate::client;
use anyhow::Context;
use anyhow::Result;
use codex_app_server_protocol::ExperimentalFeatureListResponse;
use codex_app_server_protocol::JSONRPCMessage;
use codex_app_server_protocol::JSONRPCNotification;
use codex_app_server_protocol::JSONRPCRequest;
use codex_app_server_protocol::RequestId;
use codex_uds::UnixStream;
use futures::SinkExt;
use futures::StreamExt;
use std::collections::BTreeMap;
use std::path::Path;
use tokio::io::AsyncRead;
use tokio::io::AsyncWrite;
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::protocol::frame::Frame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::Data;
use tokio_tungstenite::tungstenite::protocol::frame::coding::OpCode;

pub(super) async fn connect(path: &Path) -> Result<(WebSocketStream<UnixStream>, usize)> {
    let stream = UnixStream::connect(path).await?;
    #[cfg(windows)]
    stream.ensure_non_elevated_peer()?;
    // Match the native app-server client's receive limits.
    let config = WebSocketConfig::default()
        .max_frame_size(Some(128 << 20))
        .max_message_size(Some(128 << 20));
    let (ws, response) =
        tokio_tungstenite::client_async_with_config("ws://localhost/", stream, Some(config))
            .await?;
    let frame_limit = response
        .headers()
        .get("x-codex-websocket-max-unfragmented-message-bytes")
        .and_then(|value| value.to_str().ok()?.parse::<usize>().ok())
        .filter(|&limit| limit > 0)
        .unwrap_or(16 << 20)
        .min(16 << 20);
    Ok((ws, frame_limit))
}

// Keep the probe separate so the actual client owns initialize and all IDs.
pub async fn check_launch_features(path: &Path, expected: BTreeMap<&str, bool>) -> Result<()> {
    timeout(
        client::CONTROL_SOCKET_RESPONSE_TIMEOUT,
        compare_features(path, expected),
    )
    .await
    .context("timed out checking daemon features")?
}

async fn compare_features(path: &Path, mut expected: BTreeMap<&str, bool>) -> Result<()> {
    let (mut ws, _) = connect(path).await?;
    client::initialize(&mut ws, true).await?;
    let initialized = JSONRPCMessage::Notification(JSONRPCNotification {
        method: "initialized".into(),
        params: None,
    });
    client::send_message(&mut ws, &initialized).await?;
    let mut cursor = None::<String>;
    let mut id = 2;
    loop {
        let request_id = RequestId::Integer(id);
        let request = JSONRPCMessage::Request(JSONRPCRequest {
            id: request_id.clone(),
            method: "experimentalFeature/list".into(),
            params: Some(serde_json::json!({"cursor": cursor, "limit": 100})),
            trace: None,
        });
        client::send_message(&mut ws, &request).await?;
        let page: ExperimentalFeatureListResponse = loop {
            match client::read_message(&mut ws).await? {
                JSONRPCMessage::Response(reply) if reply.id == request_id => {
                    break serde_json::from_value(reply.result)?;
                }
                JSONRPCMessage::Error(err) if err.id == request_id => {
                    anyhow::bail!("daemon rejected feature lookup")
                }
                _ => {}
            }
        };
        for feature in page.data {
            if let Some(value) = expected.remove(feature.name.as_str()) {
                anyhow::ensure!(
                    feature.enabled == value,
                    "daemon features.{} differs from requested {value}; use codex --no-daemon app-server",
                    feature.name
                );
            }
        }
        cursor = page.next_cursor;
        if expected.is_empty() || cursor.is_none() {
            ws.close(None).await?;
            // Like the TUI, tolerate an older server missing a disabled feature.
            if let Some((name, _)) = expected.iter().find(|(_, enabled)| **enabled) {
                anyhow::bail!(
                    "daemon does not report required feature {name}; use codex --no-daemon app-server"
                );
            }
            return Ok(());
        }
        id += 1;
    }
}

pub async fn relay_stdio(
    path: &Path,
    input: mpsc::Receiver<std::io::Result<String>>,
    output: impl AsyncWrite + Unpin,
) -> Result<()> {
    let (socket, frame_limit) = timeout(client::CONTROL_SOCKET_RESPONSE_TIMEOUT, connect(path))
        .await
        .context("timed out connecting stdio to daemon")??;
    relay(socket, frame_limit, input, output).await
}

async fn relay<S: AsyncRead + AsyncWrite + Unpin>(
    socket: WebSocketStream<S>,
    frame_limit: usize,
    mut input: mpsc::Receiver<std::io::Result<String>>,
    mut output: impl AsyncWrite + Unpin,
) -> Result<()> {
    let (mut writer, mut reader) = socket.split();
    let upstream = async {
        while let Some(line) = input.recv().await {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            if line.len() <= frame_limit {
                writer.send(Message::Text(line.into())).await?;
            } else {
                let mut bytes = tokio_tungstenite::tungstenite::Bytes::from(line);
                let mut opcode = OpCode::Data(Data::Text);
                while !bytes.is_empty() {
                    let chunk = bytes.split_to(frame_limit.min(bytes.len()));
                    let frame = Frame::message(chunk, opcode, bytes.is_empty());
                    writer.feed(Message::Frame(frame)).await?;
                    opcode = OpCode::Data(Data::Continue);
                }
                writer.flush().await?;
            }
        }
        writer.close().await?;
        Ok::<_, anyhow::Error>(())
    };
    let downstream = async {
        while let Some(frame) = reader.next().await {
            match frame? {
                Message::Text(text) => {
                    output.write_all(text.as_bytes()).await?;
                    output.write_all(b"\n").await?;
                    output.flush().await?;
                }
                Message::Close(_) => break,
                Message::Binary(_) => anyhow::bail!("unexpected binary daemon frame"),
                _ => {}
            }
        }
        Ok::<_, anyhow::Error>(())
    };
    tokio::pin!(downstream);
    tokio::select! {
        result = upstream => {
            result?;
            // Deliver replies already in flight, without hanging on a peer that
            // does not acknowledge close.
            // The daemon may drop the socket without echoing our Close frame.
            let _ = timeout(client::CONTROL_SOCKET_RESPONSE_TIMEOUT, downstream).await;
            Ok(())
        }
        result = &mut downstream => {
            result?;
            anyhow::bail!("daemon disconnected while stdio was still open")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncBufReadExt;
    use tokio::io::BufReader;
    use tokio::io::duplex;
    use tokio_tungstenite::tungstenite::protocol::Role;

    #[tokio::test]
    async fn stdio_relay_preserves_client_and_server_requests() -> Result<()> {
        let (client, server) = duplex(4096);
        let client = WebSocketStream::from_raw_socket(client, Role::Client, None).await;
        let mut server = WebSocketStream::from_raw_socket(server, Role::Server, None).await;
        let (tx, rx) = mpsc::channel(2);
        let (output, reader) = duplex(4096);
        let mut lines = BufReader::new(reader).lines();
        let task = tokio::spawn(relay(client, 10, rx, output));
        let init = r#"{"id":"desktop","method":"initialize","params":{}}"#;
        tx.send(Ok(String::new())).await?;
        tx.send(Ok(init.to_string())).await?;
        assert_eq!(server.next().await.transpose()?, Some(Message::text(init)));
        for json in [
            r#"{"id":"desktop","result":{}}"#,
            r#"{"method":"remoteControl/status/changed","params":{"status":"connected"}}"#,
            r#"{"id":42,"method":"item/commandExecution/requestApproval","params":{}}"#,
        ] {
            server.send(Message::text(json)).await?;
            assert_eq!(lines.next_line().await?.as_deref(), Some(json));
        }
        let reply = r#"{"id":42,"result":{"decision":"decline"}}"#;
        tx.send(Ok(reply.to_string())).await?;
        assert_eq!(server.next().await.transpose()?, Some(Message::text(reply)));
        // Desktop detaching should close just this session.
        drop(tx);
        assert!(matches!(server.next().await, Some(Ok(Message::Close(_)))));
        server.flush().await?;
        task.await??;
        Ok(())
    }

    #[tokio::test]
    async fn daemon_disconnect_does_not_wait_for_stdin() -> Result<()> {
        let (client, server) = duplex(4096);
        let client = WebSocketStream::from_raw_socket(client, Role::Client, None).await;
        let mut server = WebSocketStream::from_raw_socket(server, Role::Server, None).await;
        let (_tx, rx) = mpsc::channel(1);
        server.close(None).await?;
        let result = timeout(
            client::CONTROL_SOCKET_RESPONSE_TIMEOUT,
            relay(client, 1024, rx, tokio::io::sink()),
        )
        .await?;
        assert!(result.is_err());
        Ok(())
    }
}
