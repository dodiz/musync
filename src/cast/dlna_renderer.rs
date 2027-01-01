use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};

use crate::cast::DlnaEndpoints;
use crate::cast::http_bridge::dlna_profile_for_mime;
use crate::models::{Track, format_time};

pub struct DlnaSync {
    pub position_sec: f64,
    pub duration_sec: f64,
    pub playing: bool,
    pub buffering: bool,
    pub volume: Option<f32>,
    pub muted: Option<bool>,
    pub track_ended: bool,
}

pub struct DlnaClient {
    endpoints: DlnaEndpoints,
    agent: ureq::Agent,
    last_poll: Instant,
    loaded_at: Instant,
    has_played_current: bool,
    last_playing: bool,
    last_pos: f64,
    last_dur: f64,
    volume_supported: bool,
}

impl DlnaClient {
    pub fn new(endpoints: DlnaEndpoints, volume_supported: bool) -> Self {
        let cfg = ureq::config::Config::builder()
            .timeout_global(Some(Duration::from_secs(5)))
            .build();
        Self {
            endpoints,
            agent: ureq::Agent::new_with_config(cfg),
            last_poll: Instant::now() - Duration::from_secs(5),
            loaded_at: Instant::now(),
            has_played_current: false,
            last_playing: false,
            last_pos: 0.0,
            last_dur: 0.0,
            volume_supported,
        }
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
        let didl = build_didl_metadata(track, media_url, mime, cover_url);
        let args = format!(
            "<InstanceID>0</InstanceID><CurrentURI>{}</CurrentURI><CurrentURIMetaData>{}</CurrentURIMetaData>",
            xml_escape(media_url),
            xml_escape(&didl),
        );
        self.soap_call(
            &self.endpoints.av_transport_url,
            &self.endpoints.av_transport_type,
            "SetAVTransportURI",
            &args,
        )?;
        self.has_played_current = false;
        self.loaded_at = Instant::now();
        self.last_pos = start_sec.max(0.0);
        self.last_dur = track.duration.max(0.0);
        self.last_playing = autoplay;

        if autoplay {
            self.play()?;
            if start_sec > 0.75 {
                let _ = self.seek(start_sec);
            }
        } else {
            let _ = self.pause();
        }
        Ok(())
    }

    pub fn play(&mut self) -> Result<()> {
        self.last_playing = true;
        self.soap_call(
            &self.endpoints.av_transport_url,
            &self.endpoints.av_transport_type,
            "Play",
            "<InstanceID>0</InstanceID><Speed>1</Speed>",
        )?;
        Ok(())
    }

    pub fn pause(&mut self) -> Result<()> {
        self.last_playing = false;
        self.soap_call(
            &self.endpoints.av_transport_url,
            &self.endpoints.av_transport_type,
            "Pause",
            "<InstanceID>0</InstanceID>",
        )?;
        Ok(())
    }

    pub fn stop(&mut self) -> Result<()> {
        self.last_playing = false;
        self.has_played_current = false;
        self.soap_call(
            &self.endpoints.av_transport_url,
            &self.endpoints.av_transport_type,
            "Stop",
            "<InstanceID>0</InstanceID>",
        )?;
        Ok(())
    }

    pub fn seek(&mut self, sec: f64) -> Result<()> {
        let target = format_dlna_hms(sec);
        let args =
            format!("<InstanceID>0</InstanceID><Unit>REL_TIME</Unit><Target>{target}</Target>");
        self.last_pos = sec.max(0.0);
        self.soap_call(
            &self.endpoints.av_transport_url,
            &self.endpoints.av_transport_type,
            "Seek",
            &args,
        )?;
        Ok(())
    }

    pub fn set_volume(&mut self, vol: f32) -> Result<()> {
        let Some(rc_url) = self.endpoints.rendering_control_url.as_deref() else {
            return Ok(());
        };
        let pct = (vol.clamp(0.0, 1.0) * 100.0).round() as u32;
        let args = format!(
            "<InstanceID>0</InstanceID><Channel>Master</Channel><DesiredVolume>{pct}</DesiredVolume>"
        );
        self.soap_call(
            rc_url,
            &self.endpoints.rendering_control_type,
            "SetVolume",
            &args,
        )?;
        Ok(())
    }

    pub fn set_muted(&mut self, muted: bool) -> Result<()> {
        let Some(rc_url) = self.endpoints.rendering_control_url.as_deref() else {
            return Ok(());
        };
        let m = if muted { "1" } else { "0" };
        let args = format!(
            "<InstanceID>0</InstanceID><Channel>Master</Channel><DesiredMute>{m}</DesiredMute>"
        );
        self.soap_call(
            rc_url,
            &self.endpoints.rendering_control_type,
            "SetMute",
            &args,
        )?;
        Ok(())
    }

    pub fn tick_poll(&mut self) -> Result<Option<DlnaSync>> {
        if self.last_poll.elapsed() < Duration::from_secs(1) {
            return Ok(None);
        }
        self.last_poll = Instant::now();

        let transport_xml = self.soap_call(
            &self.endpoints.av_transport_url,
            &self.endpoints.av_transport_type,
            "GetTransportInfo",
            "<InstanceID>0</InstanceID>",
        )?;
        let transport_state = extract_xml_tag(&transport_xml, "CurrentTransportState")
            .unwrap_or_else(|| "STOPPED".to_string());

        let pos_xml = self
            .soap_call(
                &self.endpoints.av_transport_url,
                &self.endpoints.av_transport_type,
                "GetPositionInfo",
                "<InstanceID>0</InstanceID>",
            )
            .ok();
        let (rel_sec, dur_sec) = pos_xml
            .as_deref()
            .map(parse_position_info)
            .unwrap_or((self.last_pos, self.last_dur));

        let buffering = transport_state == "TRANSITIONING";
        let playing = transport_state == "PLAYING" || buffering;
        if transport_state == "PLAYING" {
            self.has_played_current = true;
        }

        let track_ended = self.has_played_current
            && matches!(transport_state.as_str(), "STOPPED" | "NO_MEDIA_PRESENT")
            && self.loaded_at.elapsed() > Duration::from_secs(2)
            && (dur_sec <= 0.0 || rel_sec + 3.0 >= dur_sec || self.last_pos + 3.0 >= dur_sec);

        if track_ended {
            self.has_played_current = false;
        }

        self.last_playing = playing;
        self.last_pos = rel_sec;
        if dur_sec > 0.0 {
            self.last_dur = dur_sec;
        }

        let (volume, muted) = if self.volume_supported
            && let Some(rc_url) = self.endpoints.rendering_control_url.as_deref()
        {
            let vol = self
                .soap_call(
                    rc_url,
                    &self.endpoints.rendering_control_type,
                    "GetVolume",
                    "<InstanceID>0</InstanceID><Channel>Master</Channel>",
                )
                .ok()
                .and_then(|x| extract_xml_tag(&x, "CurrentVolume"))
                .and_then(|s| s.parse::<f32>().ok())
                .map(|pct| (pct / 100.0).clamp(0.0, 1.0));
            let mute = self
                .soap_call(
                    rc_url,
                    &self.endpoints.rendering_control_type,
                    "GetMute",
                    "<InstanceID>0</InstanceID><Channel>Master</Channel>",
                )
                .ok()
                .and_then(|x| extract_xml_tag(&x, "CurrentMute"))
                .map(|s| s == "1" || s.eq_ignore_ascii_case("true"));
            (vol, mute)
        } else {
            (None, None)
        };

        Ok(Some(DlnaSync {
            position_sec: rel_sec,
            duration_sec: self.last_dur,
            playing,
            buffering,
            volume,
            muted,
            track_ended,
        }))
    }

    fn soap_call(
        &self,
        url: &str,
        service_type: &str,
        action: &str,
        body_args: &str,
    ) -> Result<String> {
        let envelope = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
             <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\">\
             <s:Body><u:{action} xmlns:u=\"{service_type}\">{body_args}</u:{action}></s:Body>\
             </s:Envelope>"
        );
        let soap_action = format!("\"{service_type}#{action}\"");
        let resp = self
            .agent
            .post(url)
            .header("Content-Type", "text/xml; charset=\"utf-8\"")
            .header("SOAPAction", &soap_action)
            .send(envelope.as_str())
            .map_err(|e| anyhow!("DLNA SOAP {action} failed: {e}"))?;
        let text = resp.into_body().read_to_string()?;
        Ok(text)
    }
}

pub(crate) fn build_didl_metadata(
    track: &Track,
    media_url: &str,
    mime: &str,
    cover_url: Option<&str>,
) -> String {
    let dlna_feat = dlna_profile_for_mime(mime);
    let dur_str = if track.duration > 0.0 {
        format!(" duration=\"{}\"", format_dlna_hms(track.duration))
    } else {
        String::new()
    };
    let art_tag = cover_url
        .map(|u| format!("<upnp:albumArtURI>{}</upnp:albumArtURI>", xml_escape(u)))
        .unwrap_or_default();

    format!(
        "<DIDL-Lite xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\" \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
         xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\">\
         <item id=\"0\" parentID=\"-1\" restricted=\"1\">\
         <dc:title>{}</dc:title>\
         <upnp:artist>{}</upnp:artist>\
         <upnp:album>{}</upnp:album>\
         {art_tag}\
         <upnp:class>object.item.audioItem.musicTrack</upnp:class>\
         <res protocolInfo=\"http-get:*:{mime}:{dlna_feat}\"{dur_str}>{}</res>\
         </item></DIDL-Lite>",
        xml_escape(&track.title),
        xml_escape(&track.display_artists()),
        xml_escape(&track.album_title),
        xml_escape(media_url),
    )
}

fn format_dlna_hms(seconds: f64) -> String {
    let s = seconds.max(0.0).floor() as u64;
    let h = s / 3600;
    let m = (s % 3600) / 60;
    let sec = s % 60;
    format!("{h:02}:{m:02}:{sec:02}")
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

pub(crate) fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    for node in doc.descendants() {
        if node.tag_name().name() == tag {
            return node.text().map(|t| t.trim().to_string());
        }
    }
    None
}

pub(crate) fn parse_position_info(xml: &str) -> (f64, f64) {
    let rel = extract_xml_tag(xml, "RelTime")
        .as_deref()
        .and_then(parse_hms)
        .unwrap_or(0.0);
    let dur = extract_xml_tag(xml, "TrackDuration")
        .as_deref()
        .and_then(parse_hms)
        .unwrap_or(0.0);
    (rel, dur)
}

pub(crate) fn parse_hms(s: &str) -> Option<f64> {
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed == "NOT_IMPLEMENTED" {
        return None;
    }
    let parts: Vec<&str> = trimmed.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h: f64 = parts[0].parse().ok()?;
    let m: f64 = parts[1].parse().ok()?;
    let sec: f64 = parts[2].parse().ok()?;
    Some((h * 3600.0 + m * 60.0 + sec).max(0.0))
}

#[allow(dead_code)]
fn _keep_format_time_linked(_s: f64) -> String {
    format_time(_s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_track() -> Track {
        Track {
            id: "1".into(),
            source_id: "src".into(),
            source_name: "Local".into(),
            relative_path: "a & b.flac".into(),
            file_path: "/tmp/a.flac".into(),
            dir_path: String::new(),
            size: 0,
            last_modified: 0,
            title: "Rock & Roll <Live>".into(),
            artist: "AC/DC".into(),
            artists: vec!["AC/DC".into()],
            album_id: "alb".into(),
            album_title: "Live '91".into(),
            album_artist: "AC/DC".into(),
            release_date: None,
            genre: None,
            track_number: Some(1),
            disc_number: Some(1),
            duration: 245.0,
            replay_gain: None,
            lyrics: None,
            lrc_path: None,
            has_embedded_cover: false,
            sibling_cover_path: None,
            remote_id: None,
            remote_cover_id: None,
            content_ext: Some("flac".into()),
        }
    }

    #[test]
    fn builds_escaped_didl_and_parses_soap_position() {
        let didl = build_didl_metadata(
            &mk_track(),
            "http://192.168.1.10:5000/media/tok/1.flac",
            "audio/flac",
            Some("http://192.168.1.10:5000/cover/tok/1"),
        );
        assert!(didl.contains("Rock &amp; Roll &lt;Live&gt;"));
        assert!(didl.contains("duration=\"00:04:05\""));
        assert!(didl.contains("upnp:albumArtURI"));

        let soap = r#"<?xml version="1.0"?>
        <s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/">
          <s:Body><u:GetPositionInfoResponse xmlns:u="urn:schemas-upnp-org:service:AVTransport:1">
            <TrackDuration>00:04:05</TrackDuration>
            <RelTime>00:01:23</RelTime>
          </u:GetPositionInfoResponse></s:Body>
        </s:Envelope>"#;
        let (rel, dur) = parse_position_info(soap);
        assert_eq!(rel, 83.0);
        assert_eq!(dur, 245.0);
    }
}
