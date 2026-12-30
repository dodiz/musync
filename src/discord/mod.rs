pub mod audio_tap;
#[cfg(feature = "discord")]
mod bot;
pub mod rpc;

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use gpui::Rgba;

use crate::models::{
    DiscordSettings, NowPlayingPostMode, RepeatMode, SlashAccessMode, Track, format_time,
};

use audio_tap::DiscordPcmTap;
#[cfg(feature = "discord")]
use bot::{BotAction, BotHandle};
use rpc::{DiscordRpcClient, RpcActivity};

pub const DISCORD_DEV_PORTAL_URL: &str = "https://discord.com/developers/applications";
/// Permissions bitmask: VIEW_CHANNEL (1024) | SEND_MESSAGES (2048) | EMBED_LINKS (16384)
/// | CONNECT (1048576) | SPEAK (2097152) = 3165184
pub const DISCORD_BOT_PERMISSIONS: u64 = 3_165_184;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(not(feature = "discord"), allow(dead_code))]
pub enum DiscordBotStatus {
    #[default]
    Offline,
    Connecting,
    Connected {
        username: String,
        app_id: String,
    },
    Error(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscordChannelInfo {
    pub id: u64,
    pub name: String,
    pub is_voice: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscordGuildInfo {
    pub id: u64,
    pub name: String,
    pub voice_channels: Vec<DiscordChannelInfo>,
    pub text_channels: Vec<DiscordChannelInfo>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiscordUiState {
    pub status: DiscordBotStatus,
    pub guilds: Vec<DiscordGuildInfo>,
    pub active_voice: Option<(u64, u64, String, String)>, // (guild_id, channel_id, channel_name, guild_name)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NowPlayingSnapshot {
    pub track_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_sec: u64,
    pub position_sec: u64,
    pub playing: bool,
    pub shuffle: bool,
    pub repeat_label: String,
    pub source_label: String,
    pub accent_rgb: u32,
    pub queue_len: usize,
    pub queue_pos: usize,
}

#[cfg_attr(not(feature = "discord"), allow(dead_code))]
pub enum DiscordCommand {
    PlayQuery {
        query: String,
        play_now: bool,
        reply: Sender<String>,
    },
    SearchQuery {
        query: String,
        reply: Sender<String>,
    },
    PlayPlaylist {
        name: String,
        shuffle: bool,
        reply: Sender<String>,
    },
    TogglePause {
        reply: Sender<String>,
    },
    Skip {
        reply: Sender<String>,
    },
    Prev {
        reply: Sender<String>,
    },
    GetQueue {
        reply: Sender<String>,
    },
    ClearQueue {
        reply: Sender<String>,
    },
    GetNowPlaying {
        reply: Sender<NowPlayingSnapshot>,
    },
    ToggleShuffle {
        reply: Sender<String>,
    },
}

#[derive(Clone, Debug)]
#[cfg_attr(not(feature = "discord"), allow(dead_code))]
pub enum DiscordEvent {
    StatusChanged(DiscordBotStatus),
    GuildsUpdated(Vec<DiscordGuildInfo>),
    VoiceConnected {
        guild_id: u64,
        channel_id: u64,
        channel_name: String,
        guild_name: String,
    },
    VoiceDisconnected(Option<String>),
    TokenTestResult(Result<String, String>),
}

pub struct DiscordManager {
    audio_tap: Arc<DiscordPcmTap>,
    event_tx: Sender<DiscordEvent>,
    pub event_rx: Receiver<DiscordEvent>,
    #[cfg_attr(not(feature = "discord"), allow(dead_code))]
    cmd_tx: Sender<DiscordCommand>,
    pub cmd_rx: Receiver<DiscordCommand>,
    #[cfg(feature = "discord")]
    bot: Option<BotHandle>,
    #[cfg_attr(not(feature = "discord"), allow(dead_code))]
    active_bot_token: String,
    detected_app_id: Option<String>,
    rpc: Option<DiscordRpcClient>,
    settings: DiscordSettings,
    last_snapshot: Option<(NowPlayingSnapshot, Instant)>,
    np_pending: Option<(NowPlayingSnapshot, Instant, bool)>,
    np_last_sent_id: Option<String>,
}

impl DiscordManager {
    pub fn new(audio_tap: Arc<DiscordPcmTap>, initial_settings: &DiscordSettings) -> Self {
        let (event_tx, event_rx) = unbounded();
        let (cmd_tx, cmd_rx) = unbounded();
        let mut mgr = Self {
            audio_tap,
            event_tx,
            event_rx,
            cmd_tx,
            cmd_rx,
            #[cfg(feature = "discord")]
            bot: None,
            active_bot_token: String::new(),
            detected_app_id: None,
            rpc: None,
            settings: DiscordSettings::default(),
            last_snapshot: None,
            np_pending: None,
            np_last_sent_id: None,
        };
        mgr.apply_settings(initial_settings);
        mgr
    }

    pub fn set_detected_app_id(&mut self, app_id: String) {
        if !app_id.is_empty() {
            self.detected_app_id = Some(app_id);
            let s = self.settings.clone();
            self.sync_rpc(&s);
        }
    }

    pub fn apply_settings(&mut self, next: &DiscordSettings) {
        self.audio_tap.set_bot_volume(next.bot_volume);
        self.settings = next.clone();

        #[cfg(feature = "discord")]
        {
            let trimmed_token = next.bot_token.trim().to_string();
            let wants_bot = next.bot_enabled && !trimmed_token.is_empty();
            if wants_bot {
                if self.bot.is_none() || self.active_bot_token != trimmed_token {
                    if let Some(mut old) = self.bot.take() {
                        old.shutdown();
                    }
                    self.audio_tap.disconnect();
                    self.active_bot_token = trimmed_token.clone();
                    let handle = BotHandle::spawn(
                        trimmed_token,
                        next.clone(),
                        Arc::clone(&self.audio_tap),
                        self.event_tx.clone(),
                        self.cmd_tx.clone(),
                    );
                    self.bot = Some(handle);
                } else if let Some(bot) = &self.bot {
                    bot.send(BotAction::UpdateConfig(next.clone()));
                }
            } else {
                if let Some(mut old) = self.bot.take() {
                    old.shutdown();
                }
                if !self.active_bot_token.is_empty() {
                    self.active_bot_token.clear();
                    self.audio_tap.disconnect();
                    let _ = self.event_tx.send(DiscordEvent::VoiceDisconnected(None));
                    let _ = self
                        .event_tx
                        .send(DiscordEvent::StatusChanged(DiscordBotStatus::Offline));
                    let _ = self.event_tx.send(DiscordEvent::GuildsUpdated(Vec::new()));
                }
            }
        }

        self.sync_rpc(next);
    }

    fn resolved_rpc_app_id(&self, settings: &DiscordSettings) -> Option<String> {
        let manual = settings.rpc_app_id.trim();
        if !manual.is_empty() && manual.chars().all(|c| c.is_ascii_digit()) {
            return Some(manual.to_string());
        }
        if let Some(aid) = &self.detected_app_id {
            return Some(aid.clone());
        }
        extract_app_id_from_token(&settings.bot_token)
    }

    fn sync_rpc(&mut self, settings: &DiscordSettings) {
        if !settings.rpc_enabled {
            if let Some(mut rpc) = self.rpc.take() {
                rpc.shutdown();
            }
            return;
        }
        let Some(app_id) = self.resolved_rpc_app_id(settings) else {
            if let Some(mut rpc) = self.rpc.take() {
                rpc.shutdown();
            }
            return;
        };
        let needs_restart = self
            .rpc
            .as_ref()
            .is_none_or(|r| r.app_id() != app_id.as_str());
        if needs_restart {
            if let Some(mut old) = self.rpc.take() {
                old.shutdown();
            }
            self.rpc = Some(DiscordRpcClient::start(app_id.clone()));
        }
        if let Some(rpc) = &self.rpc {
            rpc.set_activity(
                self.last_snapshot
                    .as_ref()
                    .map(|(s, _)| snapshot_to_rpc(s, &app_id)),
            );
        }
    }

    pub fn join_voice(&self, guild_id: u64, channel_id: u64) {
        #[cfg(feature = "discord")]
        if let Some(bot) = &self.bot {
            bot.send(BotAction::JoinVoice {
                guild_id,
                channel_id,
            });
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = (guild_id, channel_id);
        }
    }

    pub fn leave_voice(&self) {
        self.audio_tap.disconnect();
        #[cfg(feature = "discord")]
        if let Some(bot) = &self.bot {
            bot.send(BotAction::LeaveVoice);
        }
    }

    pub fn test_bot_token(&self, token: String) {
        let tx = self.event_tx.clone();
        std::thread::spawn(move || {
            let trimmed = token.trim().to_string();
            if trimmed.is_empty() {
                let _ = tx.send(DiscordEvent::TokenTestResult(Err(
                    "Bot token cannot be empty".into(),
                )));
                return;
            }
            let res = ureq::get("https://discord.com/api/v10/users/@me")
                .header("Authorization", &format!("Bot {trimmed}"))
                .header(
                    "User-Agent",
                    concat!(
                        "Musync (https://github.com/dodiz/musync, ",
                        env!("CARGO_PKG_VERSION"),
                        ")"
                    ),
                )
                .call()
                .map_err(|e| format!("Discord API error: {e}"))
                .and_then(|mut resp| {
                    let v: serde_json::Value = resp
                        .body_mut()
                        .read_json()
                        .map_err(|e| format!("Invalid Discord response: {e}"))?;
                    let name = v.get("username").and_then(|u| u.as_str()).unwrap_or("Bot");
                    let id = v.get("id").and_then(|i| i.as_str()).unwrap_or("");
                    if id.is_empty() {
                        Ok(format!("Connected as {name}"))
                    } else {
                        Ok(format!("Valid token: {name} ({id})"))
                    }
                });
            let _ = tx.send(DiscordEvent::TokenTestResult(res));
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_playback(
        &mut self,
        track: Option<&Track>,
        playing: bool,
        pos_sec: f64,
        dur_sec: f64,
        shuffle: bool,
        repeat: RepeatMode,
        queue_len: usize,
        queue_pos: usize,
        accent: Option<Rgba>,
    ) {
        let snap = match track {
            Some(t) => NowPlayingSnapshot {
                track_id: t.id.clone(),
                title: t.title.clone(),
                artist: t.display_artists(),
                album: t.album_title.clone(),
                duration_sec: dur_sec.max(0.0).round() as u64,
                position_sec: pos_sec.max(0.0).round() as u64,
                playing,
                shuffle,
                repeat_label: match repeat {
                    RepeatMode::Off => "Off",
                    RepeatMode::All => "All",
                    RepeatMode::One => "One",
                }
                .to_string(),
                source_label: t.source_name.clone(),
                accent_rgb: rgba_to_u32_rgb(accent),
                queue_len,
                queue_pos,
            },
            None => NowPlayingSnapshot {
                track_id: String::new(),
                title: String::new(),
                artist: String::new(),
                album: String::new(),
                duration_sec: 0,
                position_sec: 0,
                playing: false,
                shuffle,
                repeat_label: "Off".into(),
                source_label: String::new(),
                accent_rgb: 0x3b82f6,
                queue_len: 0,
                queue_pos: 0,
            },
        };

        let now = Instant::now();
        let track_changed = self
            .last_snapshot
            .as_ref()
            .is_none_or(|(prev, _)| prev.track_id != snap.track_id);
        let play_changed = self
            .last_snapshot
            .as_ref()
            .is_none_or(|(prev, _)| prev.playing != snap.playing);
        let seeked = self.last_snapshot.as_ref().is_some_and(|(prev, prev_at)| {
            if prev.track_id != snap.track_id {
                return false;
            }
            let elapsed = if prev.playing {
                now.saturating_duration_since(*prev_at).as_secs_f64()
            } else {
                0.0
            };
            let expected_pos = prev.position_sec as f64 + elapsed;
            (expected_pos - pos_sec.max(0.0)).abs() >= 2.0
        });

        if track_changed || play_changed || seeked {
            if let (Some(rpc), Some(app_id)) = (&self.rpc, self.resolved_rpc_app_id(&self.settings))
            {
                rpc.set_activity(Some(snapshot_to_rpc(&snap, &app_id)));
            }
            #[cfg(feature = "discord")]
            if let Some(bot) = &self.bot {
                bot.send(BotAction::UpdatePresence(Some(snap.clone())));
            }
            self.last_snapshot = Some((snap.clone(), now));
        }

        if track_changed && snap.playing && !snap.track_id.is_empty() {
            self.np_pending = Some((snap, now + Duration::from_secs(2), false));
        } else if seeked
            && snap.playing
            && !snap.track_id.is_empty()
            && self.settings.now_playing_mode == NowPlayingPostMode::BotChannel
            && self.settings.now_playing_edit_single
        {
            self.np_pending = Some((snap, now + Duration::from_millis(800), true));
        } else if !snap.playing && snap.track_id.is_empty() {
            self.np_pending = None;
        }
    }

    pub fn poll_debounced_now_playing(&mut self) {
        let Some((snap, due, force_edit)) = &self.np_pending else {
            return;
        };
        if Instant::now() < *due {
            return;
        }
        let snap = snap.clone();
        let force_edit = *force_edit;
        self.np_pending = None;
        if !force_edit && self.np_last_sent_id.as_deref() == Some(snap.track_id.as_str()) {
            return;
        }
        self.np_last_sent_id = Some(snap.track_id.clone());

        match self.settings.now_playing_mode {
            NowPlayingPostMode::Off => {}
            NowPlayingPostMode::BotChannel => {
                #[cfg(feature = "discord")]
                if let (Some(bot), Some(ch_id)) = (&self.bot, self.settings.now_playing_channel_id)
                {
                    bot.send(BotAction::PostNowPlaying {
                        channel_id: ch_id,
                        snapshot: snap,
                        edit_single: self.settings.now_playing_edit_single,
                    });
                }
            }
            NowPlayingPostMode::Webhook => {
                let url = self.settings.webhook_url.trim().to_string();
                if !url.is_empty() && (url.starts_with("https://") || url.starts_with("http://")) {
                    std::thread::spawn(move || {
                        let body = build_np_webhook_json(&snap);
                        let _ = ureq::post(&url)
                            .header("Content-Type", "application/json")
                            .send_json(&body);
                    });
                }
            }
        }
    }

    pub fn shutdown(&mut self) {
        self.audio_tap.disconnect();
        #[cfg(feature = "discord")]
        if let Some(mut bot) = self.bot.take() {
            bot.shutdown();
        }
        if let Some(mut rpc) = self.rpc.take() {
            rpc.shutdown();
        }
    }
}

impl Drop for DiscordManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn snapshot_to_rpc(snap: &NowPlayingSnapshot, app_id: &str) -> RpcActivity {
    RpcActivity {
        app_id: app_id.to_string(),
        track_id: snap.track_id.clone(),
        title: snap.title.clone(),
        artist: snap.artist.clone(),
        album: snap.album.clone(),
        playing: snap.playing && !snap.track_id.is_empty(),
        position_sec: snap.position_sec as f64,
        duration_sec: snap.duration_sec as f64,
    }
}

fn rgba_to_u32_rgb(c: Option<Rgba>) -> u32 {
    let Some(c) = c else {
        return 0x3b82f6;
    };
    let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u32;
    let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u32;
    let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u32;
    (r << 16) | (g << 8) | b
}

pub fn build_np_webhook_json(np: &NowPlayingSnapshot) -> serde_json::Value {
    let mut desc = format!("**{}**", np.artist);
    if !np.album.is_empty() {
        desc.push_str(&format!(" — *{}*", np.album));
    }
    desc.push_str(&format!(
        "\n`{} / {}`",
        format_time(np.position_sec as f64),
        format_time(np.duration_sec as f64)
    ));
    serde_json::json!({
        "embeds": [{
            "title": format!("Now Playing: {}", np.title),
            "description": desc,
            "color": np.accent_rgb,
            "footer": { "text": format!("Musync · {}", np.source_label) }
        }]
    })
}

/// Decodes Discord's base64url-encoded Application/Bot ID from the first segment
/// of a Bot Token (before the first `.`).
pub fn extract_app_id_from_token(token: &str) -> Option<String> {
    let first = token.trim().split('.').next()?.trim();
    if first.is_empty() {
        return None;
    }
    let bytes = decode_base64url(first)?;
    let s = String::from_utf8(bytes).ok()?;
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) {
        Some(s)
    } else {
        None
    }
}

pub fn bot_invite_url(app_id: &str) -> String {
    format!(
        "https://discord.com/oauth2/authorize?client_id={}&permissions={}&scope=bot%20applications.commands",
        app_id.trim(),
        DISCORD_BOT_PERMISSIONS
    )
}

#[cfg_attr(not(feature = "discord"), allow(dead_code))]
pub fn parse_allowed_user_ids(raw: &str) -> HashSet<u64> {
    raw.split([',', ';', ' ', '\n', '\t'])
        .filter_map(|part| {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                None
            } else {
                trimmed.parse::<u64>().ok()
            }
        })
        .collect()
}

#[cfg_attr(not(feature = "discord"), allow(dead_code))]
pub fn check_slash_access(
    commands_enabled: bool,
    mode: SlashAccessMode,
    caller_id: u64,
    caller_vc: Option<u64>,
    bot_vc: Option<u64>,
    is_join: bool,
    allowed_ids_raw: &str,
) -> Result<(), &'static str> {
    if !commands_enabled {
        return Err("Discord commands are currently disabled in Musync.");
    }
    match mode {
        SlashAccessMode::Everyone => Ok(()),
        SlashAccessMode::Allowlist => {
            let set = parse_allowed_user_ids(allowed_ids_raw);
            if set.contains(&caller_id) {
                Ok(())
            } else {
                Err("You are not in the Musync bot allowlist.")
            }
        }
        SlashAccessMode::VoiceChannelOnly => {
            let Some(cvc) = caller_vc else {
                return Err("Join a voice channel first.");
            };
            if is_join {
                return Ok(());
            }
            match bot_vc {
                Some(bvc) if bvc == cvc => Ok(()),
                Some(_) => Err("Join the same voice channel as the bot to control playback."),
                None => Err("Bot is not in a voice channel. Use /join first."),
            }
        }
    }
}

fn decode_base64url(input: &str) -> Option<Vec<u8>> {
    let clean = input.trim_end_matches('=');
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    let mut out = Vec::with_capacity((clean.len() * 3) / 4);
    for b in clean.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::AppSettings;

    #[test]
    fn extracts_app_id_and_builds_invite_url() {
        // "123456789012345678" base64 = "MTIzNDU2Nzg5MDEyMzQ1Njc4"
        let token = "MTIzNDU2Nzg5MDEyMzQ1Njc4.fakeSig.fakeHmac";
        assert_eq!(
            extract_app_id_from_token(token).as_deref(),
            Some("123456789012345678")
        );
        assert!(extract_app_id_from_token("not-digits.a.b").is_none());
        assert_eq!(
            bot_invite_url("123456789012345678"),
            "https://discord.com/oauth2/authorize?client_id=123456789012345678&permissions=3165184&scope=bot%20applications.commands"
        );
    }

    #[test]
    fn slash_access_modes_enforce_rules() {
        assert!(
            check_slash_access(
                false,
                SlashAccessMode::Everyone,
                1,
                Some(555),
                Some(555),
                true,
                ""
            )
            .is_err()
        );
        assert!(
            check_slash_access(true, SlashAccessMode::Everyone, 1, None, None, false, "").is_ok()
        );
        assert!(
            check_slash_access(
                true,
                SlashAccessMode::Allowlist,
                42,
                None,
                None,
                false,
                "10, 42 99"
            )
            .is_ok()
        );
        assert!(
            check_slash_access(
                true,
                SlashAccessMode::Allowlist,
                7,
                None,
                None,
                false,
                "10, 42"
            )
            .is_err()
        );
        // VoiceChannelOnly allows /join from any VC even if bot isn't in one yet
        assert!(
            check_slash_access(
                true,
                SlashAccessMode::VoiceChannelOnly,
                1,
                Some(555),
                None,
                true,
                ""
            )
            .is_ok()
        );
        assert!(
            check_slash_access(
                true,
                SlashAccessMode::VoiceChannelOnly,
                1,
                Some(555),
                Some(555),
                false,
                ""
            )
            .is_ok()
        );
        assert!(
            check_slash_access(
                true,
                SlashAccessMode::VoiceChannelOnly,
                1,
                Some(555),
                Some(999),
                false,
                ""
            )
            .is_err()
        );
    }

    #[test]
    fn app_settings_backwards_compatible_without_discord_field() {
        let mut val = serde_json::to_value(AppSettings::default()).unwrap();
        val.as_object_mut().unwrap().remove("discord");
        let parsed: AppSettings = serde_json::from_value(val).unwrap();
        assert!(!parsed.discord.bot_enabled);
        assert!(!parsed.discord.rpc_enabled);
        assert!(parsed.discord.slash_commands_enabled);
        assert_eq!(parsed.discord.bot_volume, 1.0);
        assert!(parsed.discord.auto_leave_empty);

        // Missing slash_commands_enabled inside existing discord object also defaults to true
        let mut val2 = serde_json::to_value(AppSettings::default()).unwrap();
        val2.get_mut("discord")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove("slash_commands_enabled");
        let parsed2: AppSettings = serde_json::from_value(val2).unwrap();
        assert!(parsed2.discord.slash_commands_enabled);
    }
}
