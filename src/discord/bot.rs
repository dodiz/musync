use std::collections::HashSet;
use std::sync::{Arc, Once};
use std::time::Duration;

use crossbeam_channel::{Sender, bounded};
use parking_lot::Mutex as SyncMutex;
use serenity::all::{
    ActivityData, ChannelId, ChannelType, Command, CommandOptionType, Context, CreateCommand,
    CreateCommandOption, CreateEmbed, CreateEmbedFooter, CreateInteractionResponse,
    CreateInteractionResponseMessage, CreateMessage, EditInteractionResponse, EditMessage,
    EventHandler, GatewayIntents, GuildId, Interaction, MessageId, Ready, ResolvedValue, UserId,
    VoiceState,
};
use serenity::async_trait;
use serenity::gateway::ShardManager;
use songbird::{SerenityInit, Songbird};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use crate::models::{DiscordSettings, format_time};

use super::audio_tap::{DISCORD_CHANNELS, DISCORD_SAMPLE_RATE, DiscordPcmTap};
use super::{
    DiscordBotStatus, DiscordChannelInfo, DiscordCommand, DiscordEvent, DiscordGuildInfo,
    NowPlayingSnapshot, check_slash_access,
};

static RUSTLS_INIT: Once = Once::new();

pub enum BotAction {
    JoinVoice {
        guild_id: u64,
        channel_id: u64,
    },
    LeaveVoice,
    UpdateConfig(DiscordSettings),
    UpdatePresence(Option<NowPlayingSnapshot>),
    PostNowPlaying {
        channel_id: u64,
        snapshot: NowPlayingSnapshot,
        edit_single: bool,
    },
}

pub struct BotHandle {
    action_tx: UnboundedSender<BotAction>,
    shard_manager: Arc<SyncMutex<Option<Arc<ShardManager>>>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl BotHandle {
    pub fn spawn(
        token: String,
        initial_settings: DiscordSettings,
        audio_tap: Arc<DiscordPcmTap>,
        event_tx: Sender<DiscordEvent>,
        cmd_tx: Sender<DiscordCommand>,
    ) -> Self {
        RUSTLS_INIT.call_once(|| {
            #[allow(deprecated)]
            let _ = rustls::crypto::ring::default_provider().install_default();
        });

        let (action_tx, mut action_rx) = unbounded_channel::<BotAction>();
        let shard_slot: Arc<SyncMutex<Option<Arc<ShardManager>>>> = Arc::new(SyncMutex::new(None));
        let shard_slot_thread = Arc::clone(&shard_slot);

        let thread = std::thread::Builder::new()
            .name("musync-discord-bot".into())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                else {
                    let _ = event_tx.send(DiscordEvent::StatusChanged(DiscordBotStatus::Error(
                        "Failed to start async runtime".into(),
                    )));
                    return;
                };

                rt.block_on(async move {
                    let _ =
                        event_tx.send(DiscordEvent::StatusChanged(DiscordBotStatus::Connecting));

                    let songbird = Songbird::serenity();
                    let shared = Arc::new(BotShared {
                        settings: SyncMutex::new(initial_settings),
                        audio_tap,
                        event_tx: event_tx.clone(),
                        cmd_tx,
                        songbird: Arc::clone(&songbird),
                        ctx_slot: SyncMutex::new(None),
                        bot_user_id: SyncMutex::new(None),
                        active_voice: SyncMutex::new(None),
                        registered_guilds: SyncMutex::new(HashSet::new()),
                        last_np_message: SyncMutex::new(None),
                    });

                    let intents = GatewayIntents::GUILDS | GatewayIntents::GUILD_VOICE_STATES;
                    let handler = Handler {
                        shared: Arc::clone(&shared),
                    };

                    let mut client = match serenity::Client::builder(&token, intents)
                        .event_handler(handler)
                        .register_songbird_with(songbird)
                        .await
                    {
                        Ok(c) => c,
                        Err(e) => {
                            let _ = event_tx.send(DiscordEvent::StatusChanged(
                                DiscordBotStatus::Error(format!("Login failed: {e}")),
                            ));
                            return;
                        }
                    };

                    let mgr = Arc::clone(&client.shard_manager);
                    *shard_slot_thread.lock() = Some(Arc::clone(&mgr));

                    let shared_ctrl = Arc::clone(&shared);
                    let ctrl_task = tokio::spawn(async move {
                        while let Some(action) = action_rx.recv().await {
                            handle_bot_action(&shared_ctrl, action).await;
                        }
                    });

                    if let Err(e) = client.start().await {
                        let _ = event_tx.send(DiscordEvent::StatusChanged(
                            DiscordBotStatus::Error(format!("Gateway error: {e}")),
                        ));
                    }

                    ctrl_task.abort();
                    shared.audio_tap.disconnect();
                    *shared.active_voice.lock() = None;
                    let _ = event_tx.send(DiscordEvent::VoiceDisconnected(None));
                    let _ = event_tx.send(DiscordEvent::StatusChanged(DiscordBotStatus::Offline));
                });
            })
            .ok();

        Self {
            action_tx,
            shard_manager: shard_slot,
            thread,
        }
    }

    pub fn send(&self, action: BotAction) {
        let _ = self.action_tx.send(action);
    }

    pub fn shutdown(&mut self) {
        let mgr = self.shard_manager.lock().take();
        if let Some(mgr) = mgr {
            std::thread::spawn(move || {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    rt.block_on(async move {
                        mgr.shutdown_all().await;
                    });
                }
            });
        }
        // Close action channel so ctrl task exits
        let (dead_tx, _) = unbounded_channel();
        self.action_tx = dead_tx;
        if let Some(t) = self.thread.take() {
            let _ = t;
        }
    }
}

impl Drop for BotHandle {
    fn drop(&mut self) {
        let mgr = self.shard_manager.lock().take();
        if let Some(mgr) = mgr {
            std::thread::spawn(move || {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    rt.block_on(async move {
                        mgr.shutdown_all().await;
                    });
                }
            });
        }
    }
}

struct BotShared {
    settings: SyncMutex<DiscordSettings>,
    audio_tap: Arc<DiscordPcmTap>,
    event_tx: Sender<DiscordEvent>,
    cmd_tx: Sender<DiscordCommand>,
    songbird: Arc<Songbird>,
    ctx_slot: SyncMutex<Option<Context>>,
    bot_user_id: SyncMutex<Option<UserId>>,
    active_voice: SyncMutex<Option<(u64, u64)>>, // (guild_id, channel_id)
    registered_guilds: SyncMutex<HashSet<u64>>,
    last_np_message: SyncMutex<Option<(ChannelId, MessageId)>>,
}

struct Handler {
    shared: Arc<BotShared>,
}

#[async_trait]
impl EventHandler for Handler {
    async fn ready(&self, ctx: Context, ready: Ready) {
        *self.shared.ctx_slot.lock() = Some(ctx.clone());
        *self.shared.bot_user_id.lock() = Some(ready.user.id);
        let app_id = ready.application.id.get().to_string();
        let _ =
            self.shared
                .event_tx
                .send(DiscordEvent::StatusChanged(DiscordBotStatus::Connected {
                    username: ready.user.name.clone(),
                    app_id,
                }));

        emit_guilds_snapshot(&ctx, &self.shared.event_tx);

        // Clear any leftover global commands and register per-guild commands in the background
        // so large multi-server bots never delay gateway readiness or UI channel discovery.
        let guild_ids: Vec<GuildId> = ready
            .guilds
            .iter()
            .filter(|g| self.shared.registered_guilds.lock().insert(g.id.get()))
            .map(|g| g.id)
            .collect();
        let http = Arc::clone(&ctx.http);
        tokio::spawn(async move {
            let _ = Command::set_global_commands(&http, Vec::new()).await;
            let cmds = build_slash_commands();
            for gid in guild_ids {
                if let Err(e) = gid.set_commands(&http, cmds.clone()).await {
                    eprintln!("[discord] failed to set guild commands for {gid}: {e}");
                }
            }
        });
    }

    async fn guild_create(
        &self,
        ctx: Context,
        guild: serenity::model::guild::Guild,
        _is_new: Option<bool>,
    ) {
        emit_guilds_snapshot(&ctx, &self.shared.event_tx);
        if self.shared.registered_guilds.lock().insert(guild.id.get()) {
            let http = Arc::clone(&ctx.http);
            let gid = guild.id;
            tokio::spawn(async move {
                let cmds = build_slash_commands();
                if let Err(e) = gid.set_commands(&http, cmds).await {
                    eprintln!("[discord] failed to set guild commands for {gid}: {e}");
                }
            });
        }
    }

    async fn channel_create(&self, ctx: Context, _channel: serenity::model::channel::GuildChannel) {
        emit_guilds_snapshot(&ctx, &self.shared.event_tx);
    }

    async fn channel_delete(
        &self,
        ctx: Context,
        _channel: serenity::model::channel::GuildChannel,
        _messages: Option<Vec<serenity::model::channel::Message>>,
    ) {
        emit_guilds_snapshot(&ctx, &self.shared.event_tx);
    }

    async fn channel_update(
        &self,
        ctx: Context,
        _old: Option<serenity::model::channel::GuildChannel>,
        _new: serenity::model::channel::GuildChannel,
    ) {
        emit_guilds_snapshot(&ctx, &self.shared.event_tx);
    }

    async fn voice_state_update(&self, ctx: Context, _old: Option<VoiceState>, new: VoiceState) {
        let bot_uid = *self.shared.bot_user_id.lock();
        if let Some(uid) = bot_uid
            && new.user_id == uid
        {
            match (new.guild_id, new.channel_id) {
                (Some(gid), Some(ch)) => {
                    let ch_name = channel_name_from_cache(&ctx, gid, ch);
                    let g_name = guild_name_from_cache(&ctx, gid);
                    *self.shared.active_voice.lock() = Some((gid.get(), ch.get()));
                    let _ = self.shared.event_tx.send(DiscordEvent::VoiceConnected {
                        guild_id: gid.get(),
                        channel_id: ch.get(),
                        channel_name: ch_name,
                        guild_name: g_name,
                    });
                }
                _ => {
                    let was_connected = self.shared.active_voice.lock().take().is_some();
                    if was_connected {
                        self.shared.audio_tap.disconnect();
                        if let Some(gid) = new.guild_id {
                            let _ = self.shared.songbird.remove(gid).await;
                        }
                        let _ = self
                            .shared
                            .event_tx
                            .send(DiscordEvent::VoiceDisconnected(None));
                    }
                }
            }
            return;
        }

        // Auto-leave if everyone else left the bot's active voice channel
        let auto_leave = self.shared.settings.lock().auto_leave_empty;
        let active = *self.shared.active_voice.lock();
        if auto_leave && let (Some((gid_u64, bot_ch_u64)), Some(uid)) = (active, bot_uid) {
            let gid = GuildId::new(gid_u64);
            let bot_ch = ChannelId::new(bot_ch_u64);
            if new.guild_id == Some(gid) {
                let humans_in_ch = ctx
                    .cache
                    .guild(gid)
                    .map(|g| {
                        g.voice_states
                            .values()
                            .filter(|vs| {
                                vs.channel_id == Some(bot_ch)
                                    && vs.user_id != uid
                                    && !vs.member.as_ref().is_some_and(|m| m.user.bot)
                            })
                            .count()
                    })
                    .unwrap_or(1);
                if humans_in_ch == 0 {
                    *self.shared.active_voice.lock() = None;
                    self.shared.audio_tap.disconnect();
                    let _ = self.shared.songbird.remove(gid).await;
                    let _ = self
                        .shared
                        .event_tx
                        .send(DiscordEvent::VoiceDisconnected(Some(
                            "Left empty voice channel".into(),
                        )));
                }
            }
        }
    }

    async fn interaction_create(&self, ctx: Context, interaction: Interaction) {
        let Interaction::Command(cmd) = interaction else {
            return;
        };
        let Some(gid) = cmd.guild_id else {
            reply_ephemeral(&ctx, &cmd, "Use commands inside a Discord server.").await;
            return;
        };

        let caller_vc = ctx
            .cache
            .guild(gid)
            .and_then(|g| {
                g.voice_states
                    .get(&cmd.user.id)
                    .and_then(|vs| vs.channel_id)
            })
            .map(|c| c.get());
        let bot_vc = self
            .shared
            .active_voice
            .lock()
            .filter(|(bg, _)| *bg == gid.get())
            .map(|(_, ch)| ch);
        let (commands_enabled, access_mode, allowed_ids) = {
            let s = self.shared.settings.lock();
            (
                s.slash_commands_enabled,
                s.slash_access,
                s.allowed_user_ids.clone(),
            )
        };

        let is_join = cmd.data.name == "join";
        if let Err(msg) = check_slash_access(
            commands_enabled,
            access_mode,
            cmd.user.id.get(),
            caller_vc,
            bot_vc,
            is_join,
            &allowed_ids,
        ) {
            reply_ephemeral(&ctx, &cmd, msg).await;
            return;
        }

        match cmd.data.name.as_str() {
            "join" => {
                let Some(ch) = caller_vc else {
                    reply_ephemeral(&ctx, &cmd, "Join a voice channel first.").await;
                    return;
                };
                if let Err(e) = cmd.defer(&ctx.http).await {
                    eprintln!("[discord] defer failed for /join: {e}");
                }
                match join_voice_channel(&self.shared, gid.get(), ch).await {
                    Ok(ch_name) => {
                        edit_text(&ctx, &cmd, &format!("Joined **{ch_name}**")).await;
                    }
                    Err(e) => {
                        edit_text(&ctx, &cmd, &format!("Could not join voice: {e}")).await;
                    }
                }
            }
            "leave" => {
                let _ = cmd.defer(&ctx.http).await;
                leave_voice_channel(&self.shared).await;
                edit_text(&ctx, &cmd, "Left voice channel.").await;
            }
            "play" => {
                let query = string_opt(&cmd, "query").unwrap_or_default();
                let play_now = bool_opt(&cmd, "now").unwrap_or(false);
                if query.trim().is_empty() {
                    reply_ephemeral(&ctx, &cmd, "Provide a track/artist query.").await;
                    return;
                }
                let _ = cmd.defer(&ctx.http).await;
                let msg = dispatch_cmd(&self.shared.cmd_tx, |reply| DiscordCommand::PlayQuery {
                    query,
                    play_now,
                    reply,
                })
                .await;
                edit_text(&ctx, &cmd, &msg).await;
            }
            "search" => {
                let query = string_opt(&cmd, "query").unwrap_or_default();
                let _ = cmd.defer(&ctx.http).await;
                let msg = dispatch_cmd(&self.shared.cmd_tx, |reply| DiscordCommand::SearchQuery {
                    query,
                    reply,
                })
                .await;
                edit_text(&ctx, &cmd, &msg).await;
            }
            "playlist" => {
                let name = string_opt(&cmd, "name").unwrap_or_default();
                let shuffle = bool_opt(&cmd, "shuffle").unwrap_or(false);
                let _ = cmd.defer(&ctx.http).await;
                let msg = dispatch_cmd(&self.shared.cmd_tx, |reply| DiscordCommand::PlayPlaylist {
                    name,
                    shuffle,
                    reply,
                })
                .await;
                edit_text(&ctx, &cmd, &msg).await;
            }
            "pause" => {
                let _ = cmd.defer(&ctx.http).await;
                let msg = dispatch_cmd(&self.shared.cmd_tx, |reply| DiscordCommand::TogglePause {
                    reply,
                })
                .await;
                edit_text(&ctx, &cmd, &msg).await;
            }
            "skip" => {
                let _ = cmd.defer(&ctx.http).await;
                let msg =
                    dispatch_cmd(&self.shared.cmd_tx, |reply| DiscordCommand::Skip { reply }).await;
                edit_text(&ctx, &cmd, &msg).await;
            }
            "prev" => {
                let _ = cmd.defer(&ctx.http).await;
                let msg =
                    dispatch_cmd(&self.shared.cmd_tx, |reply| DiscordCommand::Prev { reply }).await;
                edit_text(&ctx, &cmd, &msg).await;
            }
            "queue" => {
                let _ = cmd.defer(&ctx.http).await;
                let msg = dispatch_cmd(&self.shared.cmd_tx, |reply| DiscordCommand::GetQueue {
                    reply,
                })
                .await;
                edit_text(&ctx, &cmd, &msg).await;
            }
            "clear" => {
                let _ = cmd.defer(&ctx.http).await;
                let msg = dispatch_cmd(&self.shared.cmd_tx, |reply| DiscordCommand::ClearQueue {
                    reply,
                })
                .await;
                edit_text(&ctx, &cmd, &msg).await;
            }
            "shuffle" => {
                let _ = cmd.defer(&ctx.http).await;
                let msg = dispatch_cmd(&self.shared.cmd_tx, |reply| {
                    DiscordCommand::ToggleShuffle { reply }
                })
                .await;
                edit_text(&ctx, &cmd, &msg).await;
            }
            "np" => {
                let _ = cmd.defer(&ctx.http).await;
                let (reply_tx, reply_rx) = bounded::<NowPlayingSnapshot>(1);
                let _ = self
                    .shared
                    .cmd_tx
                    .send(DiscordCommand::GetNowPlaying { reply: reply_tx });
                let snap = tokio::task::spawn_blocking(move || {
                    reply_rx.recv_timeout(Duration::from_secs(2)).ok()
                })
                .await
                .ok()
                .flatten();
                if let Some(np) = snap {
                    if np.track_id.is_empty() {
                        edit_text(&ctx, &cmd, "Nothing is playing right now.").await;
                    } else {
                        let embed = build_np_embed(&np);
                        let _ = cmd
                            .edit_response(&ctx.http, EditInteractionResponse::new().embed(embed))
                            .await;
                    }
                } else {
                    edit_text(&ctx, &cmd, "Musync did not respond in time.").await;
                }
            }
            _ => {}
        }
    }
}

async fn handle_bot_action(shared: &Arc<BotShared>, action: BotAction) {
    match action {
        BotAction::JoinVoice {
            guild_id,
            channel_id,
        } => {
            if let Err(e) = join_voice_channel(shared, guild_id, channel_id).await {
                let _ = shared
                    .event_tx
                    .send(DiscordEvent::VoiceDisconnected(Some(format!(
                        "Voice connect failed: {e}"
                    ))));
            }
        }
        BotAction::LeaveVoice => {
            leave_voice_channel(shared).await;
            let _ = shared.event_tx.send(DiscordEvent::VoiceDisconnected(None));
        }
        BotAction::UpdateConfig(cfg) => {
            *shared.settings.lock() = cfg;
        }
        BotAction::UpdatePresence(snap) => {
            let ctx = shared.ctx_slot.lock().clone();
            if let Some(ctx) = ctx {
                let act = snap.filter(|s| s.playing && !s.title.is_empty()).map(|s| {
                    let text = if s.artist.is_empty() {
                        s.title
                    } else {
                        format!("{} — {}", s.artist, s.title)
                    };
                    ActivityData::listening(text)
                });
                ctx.set_activity(act);
            }
        }
        BotAction::PostNowPlaying {
            channel_id,
            snapshot,
            edit_single,
        } => {
            let ctx = shared.ctx_slot.lock().clone();
            let Some(ctx) = ctx else {
                return;
            };
            let ch = ChannelId::new(channel_id);
            let embed = build_np_embed(&snapshot);
            if edit_single {
                let prev = *shared.last_np_message.lock();
                if let Some((prev_ch, prev_msg)) = prev
                    && prev_ch == ch
                    && ch
                        .edit_message(&ctx.http, prev_msg, EditMessage::new().embed(embed.clone()))
                        .await
                        .is_ok()
                {
                    return;
                }
            }
            if let Ok(msg) = ch
                .send_message(&ctx.http, CreateMessage::new().embed(embed))
                .await
            {
                *shared.last_np_message.lock() = Some((ch, msg.id));
            }
        }
    }
}

async fn join_voice_channel(
    shared: &Arc<BotShared>,
    guild_id: u64,
    channel_id: u64,
) -> Result<String, String> {
    let ctx_check = shared.ctx_slot.lock().clone();
    let bot_uid = *shared.bot_user_id.lock();
    if let (Some(ctx), Some(uid)) = (ctx_check, bot_uid) {
        let cached = ctx.cache.guild(GuildId::new(guild_id)).and_then(|g| {
            let ch = g.channels.get(&ChannelId::new(channel_id))?.clone();
            let member = g.members.get(&uid).cloned();
            let perms = member.as_ref().map(|m| g.user_permissions_in(&ch, m));
            let in_ch_count = g
                .voice_states
                .values()
                .filter(|vs| vs.channel_id == Some(ch.id))
                .count() as u32;
            Some((ch, perms, in_ch_count))
        });
        if let Some((ch, cached_perms, in_ch_count)) = cached {
            let perms = match cached_perms {
                Some(p) => Some(p),
                None => {
                    if let (Ok(member), Some(g)) = (
                        ctx.http.get_member(GuildId::new(guild_id), uid).await,
                        ctx.cache.guild(GuildId::new(guild_id)),
                    ) {
                        Some(g.user_permissions_in(&ch, &member))
                    } else {
                        None
                    }
                }
            };
            if let Some(p) = perms {
                if !p.view_channel() || !p.connect() {
                    return Err(format!(
                        "Bot lacks **View Channel / Connect** permission in **#{}**.",
                        ch.name
                    ));
                }
                if !p.speak() {
                    eprintln!(
                        "[discord] warning: bot lacks SPEAK permission in #{}",
                        ch.name
                    );
                }
                if let Some(limit) = ch.user_limit
                    && limit > 0
                    && in_ch_count >= limit
                    && !p.move_members()
                    && !p.administrator()
                {
                    return Err(format!("**#{}** is full ({in_ch_count}/{limit}).", ch.name));
                }
            }
        }
    }

    let prev = *shared.active_voice.lock();
    if let Some((prev_gid, _)) = prev
        && prev_gid != guild_id
    {
        let _ = shared.songbird.remove(GuildId::new(prev_gid)).await;
    }

    let reader = shared.audio_tap.open_reader();
    let raw =
        songbird::input::RawAdapter::new(reader, DISCORD_SAMPLE_RATE, DISCORD_CHANNELS as u32);
    let join_res = tokio::time::timeout(
        Duration::from_secs(12),
        shared
            .songbird
            .join(GuildId::new(guild_id), ChannelId::new(channel_id)),
    )
    .await;
    let call_lock = match join_res {
        Ok(Ok(lock)) => lock,
        Ok(Err(e)) => {
            shared.audio_tap.disconnect();
            let _ = shared.songbird.remove(GuildId::new(guild_id)).await;
            let detail = e.to_string();
            if matches!(e, songbird::error::JoinError::TimedOut) {
                return Err(
                    "Voice gateway timed out — check channel Connect permission and quit any duplicate Musync tray instance."
                        .into(),
                );
            }
            return Err(detail);
        }
        Err(_) => {
            shared.audio_tap.disconnect();
            let _ = shared.songbird.remove(GuildId::new(guild_id)).await;
            return Err("Timed out connecting to Discord voice (check firewall/UDP)".into());
        }
    };
    {
        let mut call = call_lock.lock().await;
        let handle = call.play_only_input(raw.into());
        let _ = handle.add_event(
            songbird::Event::Track(songbird::TrackEvent::Error),
            TrackErrorReporter {
                event_tx: shared.event_tx.clone(),
            },
        );
    }

    *shared.active_voice.lock() = Some((guild_id, channel_id));
    let ctx_opt = shared.ctx_slot.lock().clone();
    let (g_name, ch_name) = if let Some(ctx) = ctx_opt {
        (
            guild_name_from_cache(&ctx, GuildId::new(guild_id)),
            channel_name_from_cache(&ctx, GuildId::new(guild_id), ChannelId::new(channel_id)),
        )
    } else {
        ("Server".into(), "Voice Channel".into())
    };
    let _ = shared.event_tx.send(DiscordEvent::VoiceConnected {
        guild_id,
        channel_id,
        channel_name: ch_name.clone(),
        guild_name: g_name,
    });
    Ok(ch_name)
}

struct TrackErrorReporter {
    event_tx: Sender<DiscordEvent>,
}

#[async_trait]
impl songbird::EventHandler for TrackErrorReporter {
    async fn act(&self, ctx: &songbird::EventContext<'_>) -> Option<songbird::Event> {
        if let songbird::EventContext::Track(items) = ctx
            && let Some((state, _)) = items.first()
        {
            eprintln!("[discord] voice track state error: {:?}", state.playing);
            let _ = self
                .event_tx
                .send(DiscordEvent::StatusChanged(DiscordBotStatus::Error(
                    format!("Voice audio error: {:?}", state.playing),
                )));
        }
        Some(songbird::Event::Cancel)
    }
}

async fn leave_voice_channel(shared: &Arc<BotShared>) {
    let prev = shared.active_voice.lock().take();
    shared.audio_tap.disconnect();
    if let Some((gid, _)) = prev {
        let _ = shared.songbird.remove(GuildId::new(gid)).await;
    }
}

fn emit_guilds_snapshot(ctx: &Context, tx: &Sender<DiscordEvent>) {
    let mut guilds = Vec::new();
    for gid in ctx.cache.guilds() {
        if let Some(g) = ctx.cache.guild(gid) {
            let mut voice_channels = Vec::new();
            let mut text_channels = Vec::new();
            for ch in g.channels.values() {
                match ch.kind {
                    ChannelType::Voice | ChannelType::Stage => {
                        voice_channels.push(DiscordChannelInfo {
                            id: ch.id.get(),
                            name: ch.name.clone(),
                            is_voice: true,
                        });
                    }
                    ChannelType::Text | ChannelType::News => {
                        text_channels.push(DiscordChannelInfo {
                            id: ch.id.get(),
                            name: ch.name.clone(),
                            is_voice: false,
                        });
                    }
                    _ => {}
                }
            }
            voice_channels.sort_by_key(|c| c.name.to_lowercase());
            text_channels.sort_by_key(|c| c.name.to_lowercase());
            guilds.push(DiscordGuildInfo {
                id: g.id.get(),
                name: g.name.clone(),
                voice_channels,
                text_channels,
            });
        }
    }
    guilds.sort_by_key(|g| g.name.to_lowercase());
    let _ = tx.send(DiscordEvent::GuildsUpdated(guilds));
}

fn guild_name_from_cache(ctx: &Context, gid: GuildId) -> String {
    ctx.cache
        .guild(gid)
        .map(|g| g.name.clone())
        .unwrap_or_else(|| "Server".into())
}

fn channel_name_from_cache(ctx: &Context, gid: GuildId, cid: ChannelId) -> String {
    ctx.cache
        .guild(gid)
        .and_then(|g| g.channels.get(&cid).map(|c| c.name.clone()))
        .unwrap_or_else(|| "Voice Channel".into())
}

fn build_slash_commands() -> Vec<CreateCommand> {
    vec![
        CreateCommand::new("join").description("Join your current voice channel"),
        CreateCommand::new("leave").description("Disconnect Musync from voice"),
        CreateCommand::new("play")
            .description("Search Musync library and play or queue a track")
            .add_option(
                CreateCommandOption::new(CommandOptionType::String, "query", "Song or artist")
                    .required(true),
            )
            .add_option(
                CreateCommandOption::new(
                    CommandOptionType::Boolean,
                    "now",
                    "Play next / immediately instead of end of queue",
                )
                .required(false),
            ),
        CreateCommand::new("search")
            .description("Search Musync library without queuing")
            .add_option(
                CreateCommandOption::new(CommandOptionType::String, "query", "Search query")
                    .required(true),
            ),
        CreateCommand::new("playlist")
            .description("Play one of your Musync playlists")
            .add_option(
                CreateCommandOption::new(CommandOptionType::String, "name", "Playlist name")
                    .required(true),
            )
            .add_option(
                CreateCommandOption::new(
                    CommandOptionType::Boolean,
                    "shuffle",
                    "Shuffle the playlist",
                )
                .required(false),
            ),
        CreateCommand::new("pause").description("Toggle play / pause"),
        CreateCommand::new("skip").description("Skip to the next track"),
        CreateCommand::new("prev").description("Go back to the previous track"),
        CreateCommand::new("queue").description("Show the current playback queue"),
        CreateCommand::new("clear").description("Clear the playback queue"),
        CreateCommand::new("np").description("Show the currently playing track"),
        CreateCommand::new("shuffle").description("Toggle shuffle mode"),
    ]
}

fn build_np_embed(np: &NowPlayingSnapshot) -> CreateEmbed {
    let status = if np.playing { "Now Playing" } else { "Paused" };
    let pos = format_time(np.position_sec as f64);
    let dur = format_time(np.duration_sec as f64);
    let mut desc = format!("**{}**", np.artist);
    if !np.album.is_empty() {
        desc.push_str(&format!(" — *{}*", np.album));
    }
    desc.push_str(&format!("\n`{pos} / {dur}`"));
    if np.queue_len > 0 {
        desc.push_str(&format!(" · Track {}/{}", np.queue_pos + 1, np.queue_len));
    }
    if np.shuffle {
        desc.push_str(" · Shuffle");
    }
    if np.repeat_label != "Off" {
        desc.push_str(&format!(" · Repeat: {}", np.repeat_label));
    }

    CreateEmbed::new()
        .title(format!("{status}: {}", np.title))
        .description(desc)
        .color(np.accent_rgb)
        .footer(CreateEmbedFooter::new(format!(
            "Musync · {}",
            np.source_label
        )))
}

async fn dispatch_cmd(
    cmd_tx: &Sender<DiscordCommand>,
    make_cmd: impl FnOnce(Sender<String>) -> DiscordCommand,
) -> String {
    let (reply_tx, reply_rx) = bounded::<String>(1);
    let _ = cmd_tx.send(make_cmd(reply_tx));
    tokio::task::spawn_blocking(move || reply_rx.recv_timeout(Duration::from_secs(2)))
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_else(|| "Musync took too long to respond.".into())
}

fn string_opt(
    cmd: &serenity::model::application::CommandInteraction,
    name: &str,
) -> Option<String> {
    cmd.data.options().into_iter().find_map(|o| {
        if o.name == name
            && let ResolvedValue::String(s) = o.value
        {
            Some(s.to_string())
        } else {
            None
        }
    })
}

fn bool_opt(cmd: &serenity::model::application::CommandInteraction, name: &str) -> Option<bool> {
    cmd.data.options().into_iter().find_map(|o| {
        if o.name == name
            && let ResolvedValue::Boolean(b) = o.value
        {
            Some(b)
        } else {
            None
        }
    })
}

async fn edit_text(
    ctx: &Context,
    cmd: &serenity::model::application::CommandInteraction,
    content: &str,
) {
    if let Err(e) = cmd
        .edit_response(&ctx.http, EditInteractionResponse::new().content(content))
        .await
    {
        eprintln!("[discord] edit_response failed: {e}");
    }
}

async fn reply_ephemeral(
    ctx: &Context,
    cmd: &serenity::model::application::CommandInteraction,
    content: &str,
) {
    let resp = CreateInteractionResponse::Message(
        CreateInteractionResponseMessage::new()
            .ephemeral(true)
            .content(content),
    );
    let _ = cmd.create_response(&ctx.http, resp).await;
}
