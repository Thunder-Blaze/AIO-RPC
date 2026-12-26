use crate::platform::{self, Stream};
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::{Duration, timeout},
};

const LIMIT: usize = 1024 * 1024;
const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;

fn encode(opcode: u32, payload: &[u8]) -> Result<Vec<u8>> {
    ensure!(payload.len() <= LIMIT, "oversized IPC payload");
    let mut bytes = Vec::with_capacity(8 + payload.len());
    bytes.extend(opcode.to_le_bytes());
    bytes.extend((payload.len() as u32).to_le_bytes());
    bytes.extend(payload);
    Ok(bytes)
}

#[derive(Default)]
struct Decoder(Vec<u8>);

impl Decoder {
    fn pop(&mut self) -> Result<Option<(u32, Vec<u8>)>> {
        if self.0.len() < 8 {
            return Ok(None);
        }
        let op = u32::from_le_bytes(self.0[..4].try_into()?);
        let size = u32::from_le_bytes(self.0[4..8].try_into()?) as usize;
        ensure!(size <= LIMIT, "oversized IPC frame");
        if self.0.len() < 8 + size {
            return Ok(None);
        }
        let payload = self.0[8..8 + size].to_vec();
        self.0.drain(..8 + size);
        Ok(Some((op, payload)))
    }
}

pub(crate) struct Connection<S = Stream> {
    stream: S,
    buffer: Decoder,
}

impl Connection {
    pub async fn connect(id: &str) -> Result<Self> {
        for path in platform::endpoints() {
            let attempt = async { Self::handshake(platform::open(path).await?, id).await };
            if let Ok(Ok(conn)) = timeout(Duration::from_secs(3), attempt).await {
                return Ok(conn);
            }
        }
        bail!("no Discord IPC endpoint completed handshake")
    }
}

impl<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin> Connection<S> {
    async fn handshake(stream: S, id: &str) -> Result<Self> {
        let mut conn = Self {
            stream,
            buffer: Decoder::default(),
        };
        conn.send(
            HANDSHAKE,
            &serde_json::to_vec(&json!({"v":1,"client_id":id}))?,
        )
        .await?;
        loop {
            let frame = conn.read().await?;
            if let Some(msg) = conn.handle(frame).await? {
                ensure!(msg["evt"] == "READY", "expected Discord READY");
                return Ok(conn);
            }
        }
    }

    async fn send(&mut self, op: u32, bytes: &[u8]) -> Result<()> {
        timeout(
            Duration::from_secs(3),
            self.stream.write_all(&encode(op, bytes)?),
        )
        .await??;
        Ok(())
    }

    pub async fn publish(&mut self, activity: &Value, nonce: u64) -> Result<()> {
        let command = json!({"cmd":"SET_ACTIVITY","args":{"pid":std::process::id(), "activity":activity},
            "nonce": nonce.to_string()});
        self.send(FRAME, &serde_json::to_vec(&command)?).await
    }

    // Only read() runs inside select! so cancellation can't lose a partial frame or PONG.
    pub async fn read(&mut self) -> Result<(u32, Vec<u8>)> {
        loop {
            if let Some(frame) = self.buffer.pop()? {
                return Ok(frame);
            }
            let mut chunk = [0; 8192];
            let n = self.stream.read(&mut chunk).await?;
            ensure!(n != 0, "IPC disconnected");
            self.buffer.0.extend_from_slice(&chunk[..n]);
        }
    }

    pub async fn handle(&mut self, (op, data): (u32, Vec<u8>)) -> Result<Option<Value>> {
        match op {
            FRAME => {
                let msg: Value = serde_json::from_slice(&data)?;
                ensure!(msg["evt"] != "ERROR", "Discord rejected request");
                return Ok(Some(msg));
            }
            CLOSE => bail!("Discord closed IPC"),
            PING => self.send(PONG, &data).await?,
            PONG => {}
            _ => bail!("unknown IPC opcode"),
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mock_discord_handshake_ping_activity_and_clear() {
        let (client, server) = tokio::io::duplex(4096);
        let mock = async {
            let mut peer = Connection {
                stream: server,
                buffer: Decoder::default(),
            };
            let (op, hello) = peer.read().await.unwrap();
            assert_eq!(op, HANDSHAKE);
            assert_eq!(
                serde_json::from_slice::<Value>(&hello).unwrap()["client_id"],
                "123"
            );
            peer.send(PING, b"heartbeat").await.unwrap();
            assert_eq!(peer.read().await.unwrap(), (PONG, b"heartbeat".to_vec()));
            peer.send(FRAME, br#"{"evt":"READY"}"#).await.unwrap();
            for expected in [json!({"type":2}), Value::Null] {
                let (op, payload) = peer.read().await.unwrap();
                assert_eq!(op, FRAME);
                let message: Value = serde_json::from_slice(&payload).unwrap();
                assert_eq!(message["cmd"], "SET_ACTIVITY");
                assert_eq!(message["args"]["activity"], expected);
            }
        };
        let send = async {
            let mut conn = Connection::handshake(client, "123").await.unwrap();
            conn.publish(&json!({"type":2}), 1).await.unwrap();
            conn.publish(&Value::Null, 2).await.unwrap();
        };
        timeout(Duration::from_secs(3), async { tokio::join!(mock, send) })
            .await
            .unwrap();
    }

    #[test]
    fn little_endian_and_split_frames() {
        let bytes = encode(FRAME, b"{}").unwrap();
        assert_eq!(bytes, [1, 0, 0, 0, 2, 0, 0, 0, 123, 125]);
        let mut decoder = Decoder(bytes[..9].to_vec());
        assert!(decoder.pop().unwrap().is_none());
        decoder.0.push(125);
        decoder.0.extend(encode(PING, b"x").unwrap());
        assert_eq!(decoder.pop().unwrap(), Some((FRAME, b"{}".to_vec())));
        assert_eq!(decoder.pop().unwrap(), Some((PING, vec![120])));
        assert!(decoder.pop().unwrap().is_none());
    }

    #[test]
    fn rejects_oversized_header_before_payload() {
        assert!(Decoder(vec![1, 0, 0, 0, 255, 255, 255, 255]).pop().is_err());
    }
}
