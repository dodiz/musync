use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme, StreamOwned};

use crate::models::Track;

const DEFAULT_MEDIA_RECEIVER_APP_ID: &str = "CC1AD845";
const NS_CONNECTION: &str = "urn:x-cast:com.google.cast.tp.connection";
const NS_HEARTBEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
const NS_RECEIVER: &str = "urn:x-cast:com.google.cast.receiver";
const NS_MEDIA: &str = "urn:x-cast:com.google.cast.media";

#[derive(Debug)]
struct CastNoCertVerifier;

impl ServerCertVerifier for CastNoCertVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    #[allow(deprecated)]
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CastMessage {
    pub source_id: String,
    pub destination_id: String,
    pub namespace: String,
    pub payload_utf8: Option<String>,
}

pub(crate) fn encode_cast_message(msg: &CastMessage) -> Vec<u8> {
    let mut pb = Vec::with_capacity(128);
    // field 1: protocol_version = 0 (CASTV2_1_0)
    pb.push(1 << 3);
    pb.push(0);
    write_pb_str(&mut pb, 2, &msg.source_id);
    write_pb_str(&mut pb, 3, &msg.destination_id);
    write_pb_str(&mut pb, 4, &msg.namespace);
    // field 5: payload_type = 0 (STRING)
    pb.push(5 << 3);
    pb.push(0);
    if let Some(payload) = &msg.payload_utf8 {
        write_pb_str(&mut pb, 6, payload);
    }

    let mut framed = Vec::with_capacity(4 + pb.len());
    framed.extend_from_slice(&(pb.len() as u32).to_be_bytes());
    framed.extend_from_slice(&pb);
    framed
}

pub(crate) fn decode_cast_message(pb: &[u8]) -> Result<CastMessage> {
    let mut pos = 0usize;
    let mut source_id = String::new();
    let mut destination_id = String::new();
    let mut namespace = String::new();
    let mut payload_utf8 = None;

    while pos < pb.len() {
        let tag = read_varint(pb, &mut pos)?;
        let field = tag >> 3;
        let wire = tag & 0x07;
        match wire {
            0 => {
                let _ = read_varint(pb, &mut pos)?;
            }
            2 => {
                let len = read_varint(pb, &mut pos)? as usize;
                if pos + len > pb.len() {
                    return Err(anyhow!("Truncated protobuf field"));
                }
                let slice = &pb[pos..pos + len];
                pos += len;
                match field {
                    2 => source_id = String::from_utf8_lossy(slice).into_owned(),
                    3 => destination_id = String::from_utf8_lossy(slice).into_owned(),
                    4 => namespace = String::from_utf8_lossy(slice).into_owned(),
                    6 => payload_utf8 = Some(String::from_utf8_lossy(slice).into_owned()),
                    _ => {}
                }
            }
            1 => {
                if pos + 8 > pb.len() {
                    return Err(anyhow!("Truncated fixed64 field"));
                }
                pos += 8;
            }
            5 => {
                if pos + 4 > pb.len() {
                    return Err(anyhow!("Truncated fixed32 field"));
                }
                pos += 4;
            }
            _ => return Err(anyhow!("Unsupported protobuf wire type {wire}")),
        }
    }

    Ok(CastMessage {
        source_id,
        destination_id,
        namespace,
        payload_utf8,
    })
}

fn write_pb_str(out: &mut Vec<u8>, field: u32, val: &str) {
    out.push(((field << 3) | 2) as u8);
    write_varint(out, val.len() as u64);
    out.extend_from_slice(val.as_bytes());
}

fn write_varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let byte = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(byte);
            break;
        } else {
            out.push(byte | 0x80);
        }
    }
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Result<u64> {
    let mut out = 0u64;
    let mut shift = 0u32;
    for _ in 0..10 {
        if *pos >= buf.len() {
            return Err(anyhow!("Unexpected EOF in varint"));
        }
        let b = buf[*pos];
        *pos += 1;
        out |= ((b & 0x7F) as u64) << shift;
        if (b & 0x80) == 0 {
            return Ok(out);
        }
        shift += 7;
    }
    Err(anyhow!("Malformed varint"))
}

#[derive(Clone, Debug, Default)]
pub struct GoogleCastSync {
    pub position_sec: f64,
    pub duration_sec: f64,
    pub playing: bool,
    pub buffering: bool,
    pub volume: Option<f32>,
    pub muted: Option<bool>,
    pub track_ended: bool,
    pub last_error: Option<String>,
}

pub struct GoogleCastClient {
    stream: StreamOwned<ClientConnection, TcpStream>,
    transport_id: Option<String>,
    connected_transport: Option<String>,
    media_session_id: Option<i64>,
    req_id: i64,
    last_ping: Instant,
    last_status_poll: Instant,
    awaiting_media_load: bool,
    last_state: GoogleCastSync,
}

impl GoogleCastClient {
    #[allow(deprecated)]
    pub fn connect(host: &str, port: u16) -> Result<Self> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let cfg = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(CastNoCertVerifier))
            .with_no_client_auth();

        let addrs: Vec<SocketAddr> = format!("{host}:{port}")
            .to_socket_addrs()
            .context("Failed to resolve Cast address")?
            .collect();
        let addr = *addrs
            .first()
            .ok_or_else(|| anyhow!("No resolved address for {host}:{port}"))?;

        let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(4))
            .with_context(|| format!("Failed to connect to {host}:{port}"))?;
        let _ = tcp.set_nodelay(true);
        // Keep generous timeouts during TLS handshake before switching to short poll reads
        tcp.set_read_timeout(Some(Duration::from_secs(5)))?;
        tcp.set_write_timeout(Some(Duration::from_secs(5)))?;

        let server_name = ServerName::try_from(host.to_string())
            .map_err(|_| anyhow!("Invalid Cast server name: {host}"))?;
        let mut conn = ClientConnection::new(Arc::new(cfg), server_name)?;
        let mut tcp = tcp;
        while conn.is_handshaking() {
            match conn.complete_io(&mut tcp) {
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e).context("CastV2 TLS handshake failed"),
            }
        }
        tcp.set_read_timeout(Some(Duration::from_millis(60)))?;

        let mut client = Self {
            stream: StreamOwned::new(conn, tcp),
            transport_id: None,
            connected_transport: None,
            media_session_id: None,
            req_id: 1,
            last_ping: Instant::now(),
            last_status_poll: Instant::now(),
            awaiting_media_load: false,
            last_state: GoogleCastSync::default(),
        };

        client.send_json("receiver-0", NS_CONNECTION, r#"{"type":"CONNECT"}"#)?;
        client.request_receiver_status()?;
        let _ = client.drain_until(Duration::from_millis(800), true);
        Ok(client)
    }

    fn next_req_id(&mut self) -> i64 {
        self.req_id += 1;
        self.req_id
    }

    fn send_json(&mut self, dest: &str, ns: &str, json: &str) -> Result<()> {
        let frame = encode_cast_message(&CastMessage {
            source_id: "sender-0".into(),
            destination_id: dest.to_string(),
            namespace: ns.to_string(),
            payload_utf8: Some(json.to_string()),
        });
        self.stream.write_all(&frame)?;
        self.stream.flush()?;
        Ok(())
    }

    fn request_receiver_status(&mut self) -> Result<()> {
        let rid = self.next_req_id();
        self.send_json(
            "receiver-0",
            NS_RECEIVER,
            &serde_json::json!({ "type": "GET_STATUS", "requestId": rid }).to_string(),
        )
    }

    fn ensure_media_receiver(&mut self) -> Result<String> {
        if let Some(tid) = self.transport_id.clone() {
            if self.connected_transport.as_deref() != Some(tid.as_str()) {
                self.send_json(&tid, NS_CONNECTION, r#"{"type":"CONNECT"}"#)?;
                self.connected_transport = Some(tid.clone());
            }
            return Ok(tid);
        }

        let rid = self.next_req_id();
        self.send_json(
            "receiver-0",
            NS_RECEIVER,
            &serde_json::json!({
                "type": "LAUNCH",
                "appId": DEFAULT_MEDIA_RECEIVER_APP_ID,
                "requestId": rid
            })
            .to_string(),
        )?;

        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline && self.transport_id.is_none() {
            let _ = self.poll_once()?;
        }

        let tid = self
            .transport_id
            .clone()
            .ok_or_else(|| anyhow!("Timed out launching Default Media Receiver"))?;
        if self.connected_transport.as_deref() != Some(tid.as_str()) {
            self.send_json(&tid, NS_CONNECTION, r#"{"type":"CONNECT"}"#)?;
            self.connected_transport = Some(tid.clone());
        }
        Ok(tid)
    }

    pub fn load(
        &mut self,
        track: &Track,
        media_url: &str,
        mime: &str,
        cover_url: Option<&str>,
        start_sec: f64,
        autoplay: bool,
    ) -> Result<()> {
        let tid = self.ensure_media_receiver()?;
        let rid = self.next_req_id();
        self.awaiting_media_load = true;
        self.media_session_id = None;

        let mut meta = serde_json::json!({
            "metadataType": 3,
            "title": track.title,
            "artist": track.display_artists(),
            "albumName": track.album_title,
            "albumArtist": track.album_artist,
        });
        if let Some(tn) = track.track_number {
            meta["trackNumber"] = serde_json::json!(tn);
        }
        if let Some(dn) = track.disc_number {
            meta["discNumber"] = serde_json::json!(dn);
        }
        if let Some(cu) = cover_url {
            meta["images"] = serde_json::json!([{ "url": cu }]);
        }

        let mut media = serde_json::json!({
            "contentId": media_url,
            "contentUrl": media_url,
            "contentType": mime,
            "streamType": "BUFFERED",
            "metadata": meta,
        });
        if track.duration > 0.0 {
            media["duration"] = serde_json::json!(track.duration);
        }

        let payload = serde_json::json!({
            "type": "LOAD",
            "requestId": rid,
            "autoplay": autoplay,
            "currentTime": start_sec.max(0.0),
            "media": media,
        });
        self.send_json(&tid, NS_MEDIA, &payload.to_string())?;
        let _ = self.drain_until(Duration::from_millis(500), false);
        if let Some(err) = self.last_state.last_error.take() {
            return Err(anyhow!("{err}"));
        }
        Ok(())
    }

    pub fn has_media_session(&self) -> bool {
        self.media_session_id.is_some()
    }

    pub fn play(&mut self) -> Result<()> {
        let Some(tid) = self.transport_id.clone() else {
            return Ok(());
        };
        let Some(msid) = self.media_session_id else {
            return Ok(());
        };
        let rid = self.next_req_id();
        self.send_json(
            &tid,
            NS_MEDIA,
            &serde_json::json!({
                "type": "PLAY",
                "mediaSessionId": msid,
                "requestId": rid
            })
            .to_string(),
        )
    }

    pub fn pause(&mut self) -> Result<()> {
        let Some(tid) = self.transport_id.clone() else {
            return Ok(());
        };
        let Some(msid) = self.media_session_id else {
            return Ok(());
        };
        let rid = self.next_req_id();
        self.send_json(
            &tid,
            NS_MEDIA,
            &serde_json::json!({
                "type": "PAUSE",
                "mediaSessionId": msid,
                "requestId": rid
            })
            .to_string(),
        )
    }

    pub fn seek(&mut self, sec: f64) -> Result<()> {
        let Some(tid) = self.transport_id.clone() else {
            return Ok(());
        };
        let Some(msid) = self.media_session_id else {
            return Ok(());
        };
        let rid = self.next_req_id();
        self.send_json(
            &tid,
            NS_MEDIA,
            &serde_json::json!({
                "type": "SEEK",
                "mediaSessionId": msid,
                "currentTime": sec.max(0.0),
                "requestId": rid
            })
            .to_string(),
        )
    }

    pub fn set_volume(&mut self, vol: f32) -> Result<()> {
        let rid = self.next_req_id();
        self.send_json(
            "receiver-0",
            NS_RECEIVER,
            &serde_json::json!({
                "type": "SET_VOLUME",
                "volume": { "level": vol.clamp(0.0, 1.0) },
                "requestId": rid
            })
            .to_string(),
        )
    }

    pub fn set_muted(&mut self, muted: bool) -> Result<()> {
        let rid = self.next_req_id();
        self.send_json(
            "receiver-0",
            NS_RECEIVER,
            &serde_json::json!({
                "type": "SET_VOLUME",
                "volume": { "muted": muted },
                "requestId": rid
            })
            .to_string(),
        )
    }

    pub fn disconnect(&mut self) {
        if let Some(tid) = self.connected_transport.take() {
            let rid = self.next_req_id();
            let _ = self.send_json(
                "receiver-0",
                NS_RECEIVER,
                &serde_json::json!({ "type": "STOP", "sessionId": tid, "requestId": rid })
                    .to_string(),
            );
            let _ = self.send_json(&tid, NS_CONNECTION, r#"{"type":"CLOSE"}"#);
        }
        let _ = self.send_json("receiver-0", NS_CONNECTION, r#"{"type":"CLOSE"}"#);
    }

    pub fn tick_poll(&mut self) -> Result<Option<GoogleCastSync>> {
        if self.last_ping.elapsed() >= Duration::from_secs(4) {
            self.last_ping = Instant::now();
            let _ = self.send_json("receiver-0", NS_HEARTBEAT, r#"{"type":"PING"}"#);
        }
        if self.last_state.playing
            && self.last_status_poll.elapsed() >= Duration::from_millis(950)
            && let Some(tid) = self.transport_id.clone()
        {
            self.last_status_poll = Instant::now();
            let rid = self.next_req_id();
            let _ = self.send_json(
                &tid,
                NS_MEDIA,
                &serde_json::json!({ "type": "GET_STATUS", "requestId": rid }).to_string(),
            );
        }

        self.last_state.track_ended = false;
        self.last_state.last_error = None;
        let updated = self.poll_once()?;
        if updated || self.last_state.track_ended || self.last_state.last_error.is_some() {
            Ok(Some(self.last_state.clone()))
        } else {
            Ok(None)
        }
    }

    fn drain_until(&mut self, dur: Duration, stop_on_volume: bool) -> Result<()> {
        let deadline = Instant::now() + dur;
        while Instant::now() < deadline {
            if self.poll_once()? && stop_on_volume && self.last_state.volume.is_some() {
                break;
            }
        }
        Ok(())
    }

    fn read_exact_deadline(&mut self, buf: &mut [u8], deadline: Instant) -> Result<()> {
        let mut read = 0usize;
        while read < buf.len() {
            match self.stream.read(&mut buf[read..]) {
                Ok(0) => return Err(anyhow!("Cast connection closed mid-frame")),
                Ok(n) => read += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    if Instant::now() >= deadline {
                        return Err(anyhow!("Timed out reading Cast frame"));
                    }
                }
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    fn poll_once(&mut self) -> Result<bool> {
        let mut len_buf = [0u8; 4];
        loop {
            match self.stream.read(&mut len_buf[..1]) {
                Ok(0) => return Err(anyhow!("Cast connection closed")),
                Ok(_) => break,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    return Ok(false);
                }
                Err(e) => return Err(e.into()),
            }
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        self.read_exact_deadline(&mut len_buf[1..], deadline)?;

        let len = u32::from_be_bytes(len_buf) as usize;
        if len == 0 || len > 1024 * 1024 {
            return Err(anyhow!("Invalid CastV2 frame length {len}"));
        }

        let mut body = vec![0u8; len];
        self.read_exact_deadline(&mut body, deadline)?;

        let msg = decode_cast_message(&body)?;
        self.handle_message(msg)?;
        Ok(true)
    }

    fn handle_message(&mut self, msg: CastMessage) -> Result<()> {
        let Some(payload) = msg.payload_utf8.as_deref() else {
            return Ok(());
        };
        if std::env::var_os("MUSYNC_CAST_DEBUG").is_some() {
            eprintln!(
                "[cast][recv] {} -> {}: {}",
                msg.namespace, msg.destination_id, payload
            );
        }
        let Ok(val) = serde_json::from_str::<serde_json::Value>(payload) else {
            return Ok(());
        };

        if msg.namespace == NS_HEARTBEAT && val.get("type").and_then(|v| v.as_str()) == Some("PING")
        {
            let _ = self.send_json("receiver-0", NS_HEARTBEAT, r#"{"type":"PONG"}"#);
            return Ok(());
        }

        if msg.namespace == NS_RECEIVER
            && val.get("type").and_then(|v| v.as_str()) == Some("RECEIVER_STATUS")
        {
            if let Some(level) = val.pointer("/status/volume/level").and_then(|v| v.as_f64()) {
                self.last_state.volume = Some((level as f32).clamp(0.0, 1.0));
            }
            if let Some(muted) = val
                .pointer("/status/volume/muted")
                .and_then(|v| v.as_bool())
            {
                self.last_state.muted = Some(muted);
            }
            if let Some(apps) = val
                .pointer("/status/applications")
                .and_then(|v| v.as_array())
            {
                let receiver_app = apps.iter().find(|a| {
                    a.get("appId").and_then(|v| v.as_str()) == Some(DEFAULT_MEDIA_RECEIVER_APP_ID)
                });
                if let Some(app) = receiver_app
                    && let Some(tid) = app.get("transportId").and_then(|v| v.as_str())
                {
                    self.transport_id = Some(tid.to_string());
                } else if receiver_app.is_none() && self.transport_id.is_some() {
                    self.transport_id = None;
                    self.connected_transport = None;
                }
            }
            return Ok(());
        }

        if msg.namespace == NS_MEDIA {
            let msg_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
            match msg_type {
                "MEDIA_STATUS" => {
                    if let Some(items) = val.get("status").and_then(|v| v.as_array())
                        && let Some(st) = items.first()
                    {
                        let parsed = parse_media_status(
                            st,
                            &mut self.media_session_id,
                            &mut self.awaiting_media_load,
                        );
                        if let Some(pos) = parsed.position_sec {
                            self.last_state.position_sec = pos;
                        }
                        if let Some(dur) = parsed.duration_sec {
                            self.last_state.duration_sec = dur;
                        }
                        self.last_state.playing = parsed.playing;
                        self.last_state.buffering = parsed.buffering;
                        if parsed.track_ended {
                            self.last_state.track_ended = true;
                        }
                    }
                }
                "LOAD_FAILED" | "INVALID_REQUEST" | "ERROR" => {
                    self.awaiting_media_load = false;
                    self.last_state.playing = false;
                    self.last_state.buffering = false;
                    let reason = val
                        .get("reason")
                        .and_then(|v| v.as_str())
                        .or_else(|| val.get("type").and_then(|v| v.as_str()))
                        .unwrap_or(msg_type);
                    let code = val.get("detailedErrorCode").and_then(|v| v.as_i64());
                    let detail = match code {
                        Some(c) => format!("Receiver rejected stream ({reason}, code {c})"),
                        None => format!("Receiver rejected stream ({reason})"),
                    };
                    self.last_state.last_error = Some(detail);
                }
                _ => {}
            }
        }
        Ok(())
    }
}

pub(crate) struct ParsedMediaStatus {
    pub position_sec: Option<f64>,
    pub duration_sec: Option<f64>,
    pub playing: bool,
    pub buffering: bool,
    pub track_ended: bool,
}

pub(crate) fn parse_media_status(
    st: &serde_json::Value,
    active_session_id: &mut Option<i64>,
    awaiting_media_load: &mut bool,
) -> ParsedMediaStatus {
    let msid = st.get("mediaSessionId").and_then(|v| v.as_i64());
    let state = st
        .get("playerState")
        .and_then(|v| v.as_str())
        .unwrap_or("IDLE");
    let ext_state = st
        .pointer("/extendedStatus/playerState")
        .and_then(|v| v.as_str());
    let idle_reason = st.get("idleReason").and_then(|v| v.as_str());

    if let Some(id) = msid
        && (matches!(state, "PLAYING" | "BUFFERING" | "PAUSED") || ext_state == Some("LOADING"))
    {
        *active_session_id = Some(id);
        *awaiting_media_load = false;
    }

    let position_sec = st.get("currentTime").and_then(|v| v.as_f64());
    let duration_sec = st.pointer("/media/duration").and_then(|v| v.as_f64());
    let loading = ext_state == Some("LOADING");
    let playing = matches!(state, "PLAYING" | "BUFFERING");
    let buffering = state == "BUFFERING" || loading;

    let track_ended = state == "IDLE"
        && idle_reason == Some("FINISHED")
        && !*awaiting_media_load
        && msid.is_some()
        && msid == *active_session_id;

    if track_ended {
        *active_session_id = None;
    }

    ParsedMediaStatus {
        position_sec,
        duration_sec,
        playing,
        buffering,
        track_ended,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cast_message_protobuf_roundtrip() {
        let orig = CastMessage {
            source_id: "sender-0".into(),
            destination_id: "web-42".into(),
            namespace: NS_MEDIA.into(),
            payload_utf8: Some(r#"{"type":"PLAY","requestId":7}"#.into()),
        };
        let framed = encode_cast_message(&orig);
        let len = u32::from_be_bytes(framed[..4].try_into().unwrap()) as usize;
        assert_eq!(len, framed.len() - 4);
        let decoded = decode_cast_message(&framed[4..]).unwrap();
        assert_eq!(decoded, orig);
    }

    #[test]
    fn media_status_finished_ignores_stale_sessions() {
        let mut active = Some(10);
        let mut awaiting = true;

        // Stale FINISHED for previous session 10 while waiting for new LOAD -> ignored
        let stale = serde_json::json!({
            "mediaSessionId": 10,
            "playerState": "IDLE",
            "idleReason": "FINISHED"
        });
        let p1 = parse_media_status(&stale, &mut active, &mut awaiting);
        assert!(!p1.track_ended);

        // New track starts playing under session 11
        let playing = serde_json::json!({
            "mediaSessionId": 11,
            "playerState": "PLAYING",
            "currentTime": 1.25,
            "media": { "duration": 210.0 }
        });
        let p2 = parse_media_status(&playing, &mut active, &mut awaiting);
        assert!(p2.playing);
        assert!(!p2.track_ended);
        assert_eq!(active, Some(11));

        // Session 11 finishes cleanly
        let finished = serde_json::json!({
            "mediaSessionId": 11,
            "playerState": "IDLE",
            "idleReason": "FINISHED"
        });
        let p3 = parse_media_status(&finished, &mut active, &mut awaiting);
        assert!(p3.track_ended);
        assert_eq!(active, None);

        // extendedStatus LOADING adopts session id and reports buffering cleanly
        let mut active2 = None;
        let mut awaiting2 = true;
        let loading = serde_json::json!({
            "mediaSessionId": 12,
            "playerState": "IDLE",
            "extendedStatus": { "playerState": "LOADING" }
        });
        let p4 = parse_media_status(&loading, &mut active2, &mut awaiting2);
        assert_eq!(active2, Some(12));
        assert!(!awaiting2);
        assert!(p4.buffering);
        assert!(!p4.track_ended);
    }
}
