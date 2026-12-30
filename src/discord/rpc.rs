use std::io::{Read, Write};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::json;

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;

#[derive(Clone, Debug, PartialEq)]
pub struct RpcActivity {
    pub app_id: String,
    pub track_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    pub position_sec: f64,
    pub duration_sec: f64,
}

#[derive(Debug)]
enum RpcMsg {
    SetActivity(Option<RpcActivity>),
    Shutdown,
}

pub struct DiscordRpcClient {
    tx: Option<Sender<RpcMsg>>,
    handle: Option<JoinHandle<()>>,
    app_id: String,
}

impl DiscordRpcClient {
    pub fn start(app_id: String) -> Self {
        let (tx, rx) = mpsc::channel::<RpcMsg>();
        let thread_app_id = app_id.clone();
        let handle = std::thread::Builder::new()
            .name("musync-discord-rpc".into())
            .spawn(move || {
                let mut conn: Option<IpcConn> = None;
                let mut desired: Option<RpcActivity> = None;
                let mut last_sent: Option<(RpcActivity, Instant)> = None;
                let mut next_reconnect_at = Instant::now();
                let mut backoff_secs = 2u64;

                loop {
                    let timeout = if conn.is_none() && desired.is_some() {
                        Duration::from_secs(2)
                    } else {
                        Duration::from_secs(60)
                    };

                    match rx.recv_timeout(timeout) {
                        Ok(RpcMsg::SetActivity(act)) => {
                            desired = act;
                            // Coalesce bursts of messages queued back-to-back
                            while let Ok(more) = rx.try_recv() {
                                match more {
                                    RpcMsg::SetActivity(a) => desired = a,
                                    RpcMsg::Shutdown => {
                                        if let Some(mut c) = conn.take() {
                                            let _ = send_activity(&mut c, None);
                                            c.close();
                                        }
                                        return;
                                    }
                                }
                            }
                        }
                        Ok(RpcMsg::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                            if let Some(mut c) = conn.take() {
                                let _ = send_activity(&mut c, None);
                                c.close();
                            }
                            return;
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                    }

                    let active_desired = desired.as_ref().filter(|a| a.playing);

                    if conn.is_none()
                        && active_desired.is_some()
                        && Instant::now() >= next_reconnect_at
                    {
                        let aid = active_desired
                            .map(|a| a.app_id.as_str())
                            .filter(|s| !s.is_empty())
                            .unwrap_or(thread_app_id.as_str());
                        if !aid.is_empty() {
                            match IpcConn::connect_and_handshake(aid) {
                                Ok(c) => {
                                    conn = Some(c);
                                    backoff_secs = 2;
                                    last_sent = None;
                                }
                                Err(_) => {
                                    next_reconnect_at =
                                        Instant::now() + Duration::from_secs(backoff_secs);
                                    backoff_secs = (backoff_secs * 2).min(30);
                                }
                            }
                        }
                    }

                    if let Some(c) = conn.as_mut() {
                        let now = Instant::now();
                        let needs_update = match (&last_sent, active_desired) {
                            (None, None) => false,
                            (Some(_), None) => true,
                            (None, Some(_)) => true,
                            (Some((prev, sent_at)), Some(next)) => {
                                !same_rpc_state(prev, *sent_at, next, now)
                            }
                        };
                        if needs_update {
                            if send_activity(c, active_desired).is_ok() {
                                last_sent = active_desired.cloned().map(|a| (a, now));
                            } else {
                                conn = None;
                                last_sent = None;
                                next_reconnect_at = Instant::now() + Duration::from_secs(2);
                            }
                        }
                    }
                }
            })
            .ok();

        Self {
            tx: Some(tx),
            handle,
            app_id,
        }
    }

    pub fn app_id(&self) -> &str {
        &self.app_id
    }

    pub fn set_activity(&self, activity: Option<RpcActivity>) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(RpcMsg::SetActivity(activity));
        }
    }

    pub fn shutdown(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(RpcMsg::Shutdown);
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for DiscordRpcClient {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn same_rpc_state(prev: &RpcActivity, sent_at: Instant, next: &RpcActivity, now: Instant) -> bool {
    let expected_pos = if prev.playing {
        prev.position_sec + now.duration_since(sent_at).as_secs_f64()
    } else {
        prev.position_sec
    };
    prev.app_id == next.app_id
        && prev.track_id == next.track_id
        && prev.title == next.title
        && prev.artist == next.artist
        && prev.album == next.album
        && prev.playing == next.playing
        && (expected_pos - next.position_sec).abs() < 2.0
        && (prev.duration_sec - next.duration_sec).abs() < 1.0
}

fn send_activity(conn: &mut IpcConn, activity: Option<&RpcActivity>) -> std::io::Result<()> {
    let payload = build_set_activity_payload(std::process::id(), activity);
    let bytes = serde_json::to_vec(&payload).unwrap_or_default();
    conn.write_frame(OP_FRAME, &bytes)?;
    let _ = conn.read_frame();
    Ok(())
}

pub fn build_set_activity_payload(pid: u32, activity: Option<&RpcActivity>) -> serde_json::Value {
    let nonce = format!(
        "musync-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let act_val = match activity.filter(|a| a.playing) {
        Some(a) => {
            let now_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            let start_ms = now_ms - (a.position_sec.max(0.0) * 1000.0).round() as i64;
            let mut obj = serde_json::Map::new();
            // ActivityType::Listening = 2
            obj.insert("type".into(), json!(2));
            obj.insert("details".into(), json!(truncate_rpc(&a.title, 128)));
            if !a.artist.is_empty() {
                obj.insert("state".into(), json!(truncate_rpc(&a.artist, 128)));
            }
            if !a.album.is_empty() {
                obj.insert(
                    "assets".into(),
                    json!({
                        "large_text": truncate_rpc(&a.album, 128),
                    }),
                );
            }
            if a.duration_sec > 1.0 {
                let end_ms = start_ms + (a.duration_sec * 1000.0).round() as i64;
                obj.insert(
                    "timestamps".into(),
                    json!({
                        "start": start_ms,
                        "end": end_ms,
                    }),
                );
            } else {
                obj.insert("timestamps".into(), json!({ "start": start_ms }));
            }
            serde_json::Value::Object(obj)
        }
        None => serde_json::Value::Null,
    };

    json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
            "activity": act_val,
        },
        "nonce": nonce,
    })
}

fn truncate_rpc(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

pub fn encode_frame(opcode: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&opcode.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

pub fn decode_frame<R: Read>(reader: &mut R) -> std::io::Result<(u32, Vec<u8>)> {
    let mut header = [0u8; 8];
    reader.read_exact(&mut header)?;
    let opcode = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if len > 1024 * 1024 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Discord IPC frame too large",
        ));
    }
    let mut payload = vec![0u8; len];
    reader.read_exact(&mut payload)?;
    Ok((opcode, payload))
}

enum IpcSocket {
    #[cfg(unix)]
    Unix(std::os::unix::net::UnixStream),
    #[cfg(windows)]
    Pipe(std::fs::File),
}

impl Read for IpcSocket {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            #[cfg(unix)]
            Self::Unix(s) => s.read(buf),
            #[cfg(windows)]
            Self::Pipe(f) => f.read(buf),
        }
    }
}

impl Write for IpcSocket {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            #[cfg(unix)]
            Self::Unix(s) => s.write(buf),
            #[cfg(windows)]
            Self::Pipe(f) => f.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix(s) => s.flush(),
            #[cfg(windows)]
            Self::Pipe(f) => f.flush(),
        }
    }
}

struct IpcConn {
    sock: IpcSocket,
}

impl IpcConn {
    fn connect_and_handshake(app_id: &str) -> std::io::Result<Self> {
        let sock = open_discord_ipc_socket()?;
        let mut conn = Self { sock };
        let hs = serde_json::to_vec(&json!({
            "v": 1,
            "client_id": app_id,
        }))
        .unwrap_or_default();
        conn.write_frame(OP_HANDSHAKE, &hs)?;
        let _ = conn.read_frame()?;
        Ok(conn)
    }

    fn write_frame(&mut self, opcode: u32, payload: &[u8]) -> std::io::Result<()> {
        let frame = encode_frame(opcode, payload);
        self.sock.write_all(&frame)?;
        self.sock.flush()
    }

    fn read_frame(&mut self) -> std::io::Result<(u32, Vec<u8>)> {
        decode_frame(&mut self.sock)
    }

    fn close(mut self) {
        let _ = self.write_frame(OP_CLOSE, b"{}");
    }
}

#[cfg(unix)]
fn open_discord_ipc_socket() -> std::io::Result<IpcSocket> {
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;

    let mut dirs = Vec::new();
    for var in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
        if let Ok(val) = std::env::var(var)
            && !val.is_empty()
        {
            let p = PathBuf::from(&val);
            dirs.push(p.clone());
            dirs.push(p.join("app").join("com.discordapp.Discord"));
            dirs.push(p.join("snap.discord"));
        }
    }
    dirs.push(PathBuf::from("/tmp"));

    for dir in dirs {
        for i in 0..10 {
            let path = dir.join(format!("discord-ipc-{i}"));
            if let Ok(stream) = UnixStream::connect(&path) {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                return Ok(IpcSocket::Unix(stream));
            }
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        "Discord IPC socket not found",
    ))
}

#[cfg(windows)]
fn open_discord_ipc_socket() -> std::io::Result<IpcSocket> {
    use std::fs::OpenOptions;
    for i in 0..10 {
        let path = format!(r"\\.\pipe\discord-ipc-{i}");
        if let Ok(file) = OpenOptions::new().read(true).write(true).open(&path) {
            return Ok(IpcSocket::Pipe(file));
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        "Discord IPC named pipe not found",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_encode_decode_roundtrip() {
        let body = br#"{"v":1,"client_id":"123"}"#;
        let bytes = encode_frame(OP_HANDSHAKE, body);
        let mut cursor = std::io::Cursor::new(bytes);
        let (op, out) = decode_frame(&mut cursor).unwrap();
        assert_eq!(op, OP_HANDSHAKE);
        assert_eq!(out, body);
    }

    #[test]
    fn build_activity_payload_listening_and_clear() {
        let act = RpcActivity {
            app_id: "123456".into(),
            track_id: "t1".into(),
            title: "Safe Room".into(),
            artist: "Capcom Sound Team".into(),
            album: "Resident Evil".into(),
            playing: true,
            position_sec: 15.0,
            duration_sec: 120.0,
        };
        let v = build_set_activity_payload(42, Some(&act));
        assert_eq!(v["cmd"], "SET_ACTIVITY");
        assert_eq!(v["args"]["pid"], 42);
        assert_eq!(v["args"]["activity"]["type"], 2);
        assert_eq!(v["args"]["activity"]["details"], "Safe Room");
        assert_eq!(v["args"]["activity"]["state"], "Capcom Sound Team");
        assert_eq!(
            v["args"]["activity"]["assets"]["large_text"],
            "Resident Evil"
        );
        assert!(v["args"]["activity"]["timestamps"]["start"].is_i64());
        assert!(v["args"]["activity"]["timestamps"]["end"].is_i64());

        let cleared = build_set_activity_payload(42, None);
        assert!(cleared["args"]["activity"].is_null());
    }

    #[test]
    fn same_rpc_state_detects_backward_and_forward_seeks() {
        let t0 = Instant::now();
        let a = RpcActivity {
            app_id: "123".into(),
            track_id: "t1".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            album: "Album".into(),
            playing: true,
            position_sec: 10.0,
            duration_sec: 180.0,
        };
        // Normal progression after 10s (10s -> ~20s) does not require re-send
        let mut normal = a.clone();
        normal.position_sec = 20.2;
        assert!(same_rpc_state(
            &a,
            t0,
            &normal,
            t0 + Duration::from_secs(10)
        ));

        // Seeking back to 10.5s after 10s of playback MUST trigger an update
        let mut seek_back = a.clone();
        seek_back.position_sec = 10.5;
        assert!(!same_rpc_state(
            &a,
            t0,
            &seek_back,
            t0 + Duration::from_secs(10)
        ));

        // Seeking forward to 45s MUST trigger an update
        let mut seek_fwd = a.clone();
        seek_fwd.position_sec = 45.0;
        assert!(!same_rpc_state(
            &a,
            t0,
            &seek_fwd,
            t0 + Duration::from_secs(2)
        ));
    }
}
