//! The live event feed: just enough Socket.IO v4 (over Engine.IO v4) to listen.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::{net::TcpStream, time::timeout};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};

use crate::api::{Api, encode};

pub struct Socket {
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
    /// The server pings on a schedule; longer silence than this means the line is dead.
    silence: Duration,
}

const HANDSHAKE: Duration = Duration::from_secs(15);

impl Socket {
    pub async fn connect(api: &Api) -> Result<Self, String> {
        timeout(HANDSHAKE, Self::handshake(api))
            .await
            .unwrap_or_else(|_| Err("The live connection took too long to open.".into()))
    }

    async fn handshake(api: &Api) -> Result<Self, String> {
        let base = api.base().replacen("http", "ws", 1);
        let url = format!(
            "{base}/socket.io/?EIO=4&transport=websocket&password={}",
            encode(api.password())
        );
        // Errors are reworded because the originals can quote the URL, password included.
        let (ws, _) = connect_async(url)
            .await
            .map_err(|_| "Couldn't open the live connection.".to_owned())?;
        let mut socket = Self {
            ws,
            silence: HANDSHAKE,
        };
        while let Some(packet) = socket.packet().await? {
            if let Some(open) = packet.strip_prefix('0') {
                let open: Value = serde_json::from_str(open).unwrap_or_default();
                let interval = open["pingInterval"].as_u64().unwrap_or(25_000);
                socket.silence = Duration::from_millis(interval) + Duration::from_secs(15);
                socket.send("40").await?;
            } else if packet.starts_with("40") {
                return Ok(socket);
            } else if packet.starts_with("44") {
                break;
            }
        }
        Err("The server refused the live connection.".into())
    }

    async fn send(&mut self, packet: &str) -> Result<(), String> {
        self.ws
            .send(Message::text(packet))
            .await
            .map_err(|_| "The live connection dropped.".into())
    }

    /// Next text packet, with pings answered along the way. `None` when the server closes.
    async fn packet(&mut self) -> Result<Option<String>, String> {
        loop {
            let next = timeout(self.silence, self.ws.next())
                .await
                .map_err(|_| "The server went quiet.".to_owned())?;
            match next {
                Some(Ok(Message::Text(text))) if text.as_str() == "2" => self.send("3").await?,
                Some(Ok(Message::Text(text))) => return Ok(Some(text.to_string())),
                Some(Ok(Message::Close(_))) | None => return Ok(None),
                Some(Ok(_)) => {}
                Some(Err(_)) => return Err("The live connection dropped.".into()),
            }
        }
    }

    /// Waits for the next event.
    pub async fn event(&mut self) -> Result<(String, Value), String> {
        while let Some(packet) = self.packet().await? {
            if packet == "1" || packet.starts_with("41") {
                break;
            }
            // `42["name", payload]`; an acknowledgement id may sit before the bracket.
            let Some(body) = packet.strip_prefix("42") else {
                continue;
            };
            let body = body.trim_start_matches(|c: char| c.is_ascii_digit());
            if let Ok((name, data)) = serde_json::from_str::<(String, Value)>(body) {
                return Ok((name, data));
            }
        }
        Err("The server closed the connection.".into())
    }
}
