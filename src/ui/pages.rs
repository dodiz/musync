use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{
    Animation, AnimationExt, AnyElement, AppContext, Context, InteractiveElement, IntoElement,
    MouseButton, ParentElement, StatefulInteractiveElement, Styled, div, ease_out_quint, px,
    uniform_list,
};

use crate::discord::DiscordBotStatus;
use crate::models::{
    AppFont, AppTheme, DiscordOutputMode, EQ_FREQS, NowPlayingPostMode, PlaylistOrigin,
    ReplayGainMode, SlashAccessMode, Track, format_bytes, format_time,
};
use crate::theme::{FS_BODY, FS_EYEBROW, FS_META, FS_SECTION, FS_TITLE, Palette};
use crate::ui::icons::{Icon, render_icon};
use crate::ui::scroll::smooth_scroll_container;
use crate::ui::shell::render_input_text;
use crate::ui::sidebar::render_cover_mosaic;
use crate::ui::state::{
    FocusZone, JumpBackInItem, ModalState, MusyncApp, PlaybackSource, Route, SpotlightFilter,
};
use crate::ui::undo::SettingCoalesceKey;
use crate::ui::widgets::{
    DragGhost, cover_tile, empty_state, icon_btn, icon_btn_tip, make_tooltip, pill_btn,
    playing_wave, seek_bar, toggle_switch,
};

#[derive(Clone, Debug)]
pub struct DraggedTrack {
    pub source_playlist_id: Option<String>,
    pub track_ids: Vec<String>,
    pub from_index: usize,
    pub title: String,
    pub artist: String,
    pub pal: Palette,
}

pub fn render_page(app: &mut MusyncApp, pal: Palette, cx: &mut Context<MusyncApp>) -> AnyElement {
    match app.route.clone() {
        Route::Library => render_home(app, pal, cx),
        Route::Search(q) => render_search_page(app, pal, &q, cx),
        Route::Playlist(id) => render_playlist_detail(app, pal, &id, cx),
        Route::Album(id) => render_album_detail(app, pal, &id, cx),
        Route::Artist(id) => render_artist_detail(app, pal, &id, cx),
        Route::Settings => render_settings(app, pal, cx),
    }
}

fn page_header(
    title: impl Into<gpui::SharedString>,
    subtitle: impl Into<gpui::SharedString>,
    pal: Palette,
) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(FS_TITLE))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(pal.fg)
                .child(title.into()),
        )
        .child(
            div()
                .text_size(px(FS_META))
                .text_color(pal.muted)
                .child(subtitle.into()),
        )
}

fn render_home_album_card(
    app: &mut MusyncApp,
    album_idx: usize,
    key_prefix: &str,
    pal: Palette,
    cx: &mut Context<MusyncApp>,
) -> Option<AnyElement> {
    let alb = app.library.albums.get(album_idx)?.clone();
    let cover = app.covers.get_thumb(
        alb.cover_track_id.as_deref(),
        alb.sibling_cover_path.as_deref(),
    );
    let entity = cx.entity().clone();
    let nav_e = entity.clone();
    let play_e = entity;
    let nav_id = alb.id.clone();
    let play_id = alb.id.clone();
    let play_tracks = alb.tracks.clone();
    let is_playing_this = app.is_source_playing(&PlaybackSource::Album(alb.id.clone()));

    Some(
        div()
            .id(format!("{key_prefix}-alb-{album_idx}"))
            .w(px(164.0))
            .flex_shrink_0()
            .p(px(11.0))
            .rounded(px(12.0))
            .bg(pal.card)
            .border_1()
            .border_color(Palette::alpha(pal.border, 0.7))
            .flex()
            .flex_col()
            .gap(px(9.0))
            .cursor_pointer()
            .hover(move |s| s.bg(pal.card_hover))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                let id_c = nav_id.clone();
                nav_e.update(cx, |a, cx| a.navigate(Route::Album(id_c), cx));
            })
            .child(
                div()
                    .relative()
                    .w(px(140.0))
                    .h(px(140.0))
                    .child(cover_tile(cover, 140.0, 8.0, pal))
                    .child(
                        div()
                            .id(format!("{key_prefix}-alb-play-{album_idx}"))
                            .absolute()
                            .right(px(6.0))
                            .bottom(px(6.0))
                            .w(px(32.0))
                            .h(px(32.0))
                            .rounded(px(999.0))
                            .bg(pal.primary)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(Palette::alpha(pal.primary, 0.88)))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                let src = PlaybackSource::Album(play_id.clone());
                                let trs = play_tracks.clone();
                                play_e.update(cx, |a, cx| a.toggle_or_play_source(src, trs, cx));
                            })
                            .child(render_icon(
                                if is_playing_this {
                                    Icon::PauseFilled
                                } else {
                                    Icon::PlayFilled
                                },
                                13.0,
                                pal.primary_fg,
                            )),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(px(FS_META))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(pal.fg)
                            .child(alb.title),
                    )
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(px(FS_EYEBROW))
                            .text_color(pal.muted)
                            .child(alb.artist),
                    ),
            )
            .into_any_element(),
    )
}

fn render_home_track_card(
    app: &mut MusyncApp,
    track_idx: usize,
    pal: Palette,
    cx: &mut Context<MusyncApp>,
) -> Option<AnyElement> {
    let track = app.library.tracks.get(track_idx)?.clone();
    let cover_key = track.cover_cache_key();
    let cover = app
        .covers
        .get_thumb(cover_key.as_deref(), track.sibling_cover_path.as_deref());
    let is_cur = app.current_track.as_ref().is_some_and(|c| c.id == track.id);
    let is_playing_this = is_cur && app.playing;
    let entity = cx.entity().clone();
    let play_e = entity.clone();
    let ctx_e = entity;
    let t_play = track.clone();
    let t_ctx = track.clone();
    let track_artists = track.display_artists();

    Some(
        div()
            .id(format!("home-recent-track-{track_idx}"))
            .w(px(164.0))
            .flex_shrink_0()
            .p(px(11.0))
            .rounded(px(12.0))
            .bg(if is_cur { pal.card_hover } else { pal.card })
            .border_1()
            .border_color(if is_cur {
                Palette::alpha(pal.primary, 0.75)
            } else {
                Palette::alpha(pal.border, 0.7)
            })
            .flex()
            .flex_col()
            .gap(px(9.0))
            .cursor_pointer()
            .hover(move |s| s.bg(pal.card_hover))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                let tc = t_play.clone();
                play_e.update(cx, |a, cx| {
                    if a.current_track.as_ref().is_some_and(|c| c.id == tc.id) {
                        a.toggle_play(cx);
                    } else {
                        a.play_single_track(tc, cx);
                    }
                });
            })
            .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                cx.stop_propagation();
                let tc = t_ctx.clone();
                let x: f32 = ev.position.x.into();
                let y: f32 = ev.position.y.into();
                ctx_e.update(cx, |a, cx| a.open_context_menu(x, y, tc, cx));
            })
            .child(
                div()
                    .relative()
                    .w(px(140.0))
                    .h(px(140.0))
                    .child(cover_tile(cover, 140.0, 8.0, pal))
                    .child(
                        div()
                            .absolute()
                            .right(px(6.0))
                            .bottom(px(6.0))
                            .w(px(32.0))
                            .h(px(32.0))
                            .rounded(px(999.0))
                            .bg(pal.primary)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(render_icon(
                                if is_playing_this {
                                    Icon::PauseFilled
                                } else {
                                    Icon::PlayFilled
                                },
                                13.0,
                                pal.primary_fg,
                            )),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(px(FS_META))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(if is_cur { pal.primary } else { pal.fg })
                            .child(track.title),
                    )
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(px(FS_EYEBROW))
                            .text_color(pal.muted)
                            .child(track_artists),
                    ),
            )
            .into_any_element(),
    )
}

fn render_home_section_header(
    title: &'static str,
    badge: Option<&'static str>,
    right_action: Option<AnyElement>,
    pal: Palette,
) -> gpui::Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(FS_SECTION))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(pal.fg)
                        .child(title),
                )
                .when_some(badge, |d, b| {
                    d.child(
                        div()
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded(px(999.0))
                            .bg(Palette::alpha(pal.primary, 0.14))
                            .text_size(px(11.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(pal.primary)
                            .child(b),
                    )
                }),
        )
        .when_some(right_action, |d, el| d.child(el))
}

fn render_home(app: &mut MusyncApp, pal: Palette, cx: &mut Context<MusyncApp>) -> AnyElement {
    let entity = cx.entity().clone();
    let pad_x = if app.viewport_w < 700.0 { 16.0 } else { 28.0 };

    if app.library.tracks.is_empty() {
        let add_e = entity.clone();
        let set_e = entity.clone();
        let scroll_e = entity;
        let onboarding = div()
            .w_full()
            .px(px(pad_x))
            .py(px(56.0))
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .w_full()
                    .max_w(px(520.0))
                    .p(px(28.0))
                    .rounded(px(16.0))
                    .bg(pal.card)
                    .border_1()
                    .border_color(pal.border)
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(14.0))
                    .child(
                        div()
                            .w(px(54.0))
                            .h(px(54.0))
                            .rounded(px(14.0))
                            .bg(Palette::alpha(pal.primary, 0.14))
                            .border_1()
                            .border_color(Palette::alpha(pal.primary, 0.3))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(render_icon(Icon::Music, 24.0, pal.primary)),
                    )
                    .child(
                        div()
                            .text_size(px(FS_TITLE))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(pal.fg)
                            .child(if app.scanning {
                                "Scanning your library…"
                            } else {
                                "Welcome to Musync"
                            }),
                    )
                    .child(
                        div()
                            .text_center()
                            .text_size(px(FS_BODY))
                            .text_color(pal.muted)
                            .child(if app.library.sources.is_empty() {
                                "Add a local music folder or connect an OpenSubsonic / Navidrome server to populate Home and Spotlight Search."
                            } else {
                                "Your configured sources don't have any indexed tracks yet. Try rescanning or managing sources in Settings."
                            }),
                    )
                    .child(
                        div()
                            .mt(px(4.0))
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .id("home-empty-add-source")
                                    .h(px(36.0))
                                    .px(px(16.0))
                                    .rounded(px(999.0))
                                    .bg(pal.primary)
                                    .flex()
                                    .items_center()
                                    .gap(px(7.0))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(Palette::alpha(pal.primary, 0.88)))
                                    .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                                        cx.stop_propagation();
                                        let x: f32 = ev.position.x.into();
                                        let y: f32 = ev.position.y.into();
                                        add_e.update(cx, |a, cx| {
                                            a.open_add_source_menu(x, y + 8.0, cx)
                                        });
                                    })
                                    .child(render_icon(Icon::Plus, 15.0, pal.primary_fg))
                                    .child(
                                        div()
                                            .text_size(px(FS_META))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(pal.primary_fg)
                                            .child("Add Music Source"),
                                    ),
                            )
                            .child(pill_btn(
                                "home-empty-settings",
                                "Open Sources in Settings",
                                false,
                                pal,
                                move |_, cx| {
                                    set_e.update(cx, |a, cx| a.navigate(Route::Settings, cx));
                                },
                            )),
                    ),
            );
        return smooth_scroll_container(
            "home-scroll",
            app.page_scroll.clone(),
            app.page_spring.overscroll_y(),
            onboarding,
            move |ev, window, cx| {
                cx.stop_propagation();
                scroll_e.update(cx, |a, cx| {
                    a.page_spring.on_wheel(&a.page_scroll, ev, window);
                    cx.notify();
                });
            },
        );
    }

    let active_genre = app.active_home_genre.clone();
    let shuffle_count = if let Some(ref g) = active_genre {
        let gl = g.to_lowercase();
        app.library
            .tracks
            .iter()
            .filter(|t| {
                t.genre
                    .as_deref()
                    .is_some_and(|tg| tg.trim().to_lowercase() == gl)
            })
            .count()
    } else {
        app.library.tracks.len()
    };
    let shuffle_label = if let Some(ref g) = active_genre {
        format!("Shuffle {g} ({shuffle_count})")
    } else {
        format!("Shuffle All ({shuffle_count})")
    };

    let shuf_e = entity.clone();
    let recent_mix_e = entity.clone();
    let sim_mix_e = entity.clone();

    let header_row = div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(26.0))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(pal.fg)
                        .child("Welcome back"),
                )
                .when_some(active_genre.clone(), |d, g| {
                    d.child(
                        div()
                            .text_size(px(FS_EYEBROW))
                            .text_color(pal.muted)
                            .child(format!("Showing {g} · {shuffle_count} tracks")),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .id("home-shuffle-all")
                        .h(px(34.0))
                        .px(px(14.0))
                        .rounded(px(999.0))
                        .bg(pal.primary)
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(Palette::alpha(pal.primary, 0.88)))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            shuf_e.update(cx, |a, cx| a.shuffle_all_library(cx));
                        })
                        .child(render_icon(Icon::Shuffle, 14.0, pal.primary_fg))
                        .child(
                            div()
                                .text_size(px(FS_META))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(pal.primary_fg)
                                .child(shuffle_label),
                        ),
                )
                .child(
                    div()
                        .id("home-recent-mix")
                        .h(px(34.0))
                        .px(px(13.0))
                        .rounded(px(999.0))
                        .bg(pal.card)
                        .border_1()
                        .border_color(pal.border)
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(pal.card_hover))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            recent_mix_e.update(cx, |a, cx| a.play_recent_mix(cx));
                        })
                        .child(render_icon(Icon::PlayFilled, 12.0, pal.fg))
                        .child(
                            div()
                                .text_size(px(FS_META))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(pal.fg)
                                .child("Play Recent Mix"),
                        ),
                )
                .child(
                    div()
                        .id("home-instant-mix")
                        .h(px(34.0))
                        .px(px(13.0))
                        .rounded(px(999.0))
                        .bg(pal.card)
                        .border_1()
                        .border_color(pal.border)
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(pal.card_hover))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            sim_mix_e.update(cx, |a, cx| a.start_home_instant_mix(cx));
                        })
                        .child(render_icon(Icon::Music, 13.0, pal.primary))
                        .child(
                            div()
                                .text_size(px(FS_META))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(pal.fg)
                                .child("Similar Mix"),
                        ),
                ),
        );

    let genre_bar = if !app.library.genres.is_empty() {
        let mut strip = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.0));
        let all_e = entity.clone();
        strip = strip.child(pill_btn(
            "home-genre-all",
            "All",
            active_genre.is_none(),
            pal,
            move |_, cx| {
                all_e.update(cx, |a, cx| a.set_home_genre(None, cx));
            },
        ));
        for (idx, (gname, _count)) in app.library.genres.iter().take(14).enumerate() {
            let is_active = active_genre
                .as_deref()
                .is_some_and(|ag| ag.eq_ignore_ascii_case(gname));
            let g_owned = gname.clone();
            let e = entity.clone();
            strip = strip.child(pill_btn(
                format!("home-genre-{idx}"),
                gname.clone(),
                is_active,
                pal,
                move |_, cx| {
                    let next = if is_active {
                        None
                    } else {
                        Some(g_owned.clone())
                    };
                    e.update(cx, |a, cx| a.set_home_genre(next, cx));
                },
            ));
        }
        Some(strip)
    } else {
        None
    };

    let jump_items = app.home_shelves.jump_back_in.clone();
    let jump_section = if !jump_items.is_empty() {
        let inner_est = app.viewport_w
            - if app.is_sidebar_inline() {
                app.effective_sidebar_width() + 24.0
            } else {
                24.0
            }
            - if app.side_panel != crate::ui::state::SidePanel::None {
                app.effective_side_panel_width() + 24.0
            } else {
                0.0
            };
        let cols = if inner_est >= 820.0 {
            3
        } else if inner_est >= 520.0 {
            2
        } else {
            1
        };
        let mut grid = div().w_full().flex().flex_col().gap(px(10.0));
        for (row_idx, chunk) in jump_items.chunks(cols).enumerate() {
            let mut row = div().w_full().flex().items_center().gap(px(10.0));
            for (col_idx, item) in chunk.iter().enumerate() {
                let card_idx = row_idx * cols + col_idx;
                match item {
                    JumpBackInItem::Playlist(pid) => {
                        let Some(pl) = app.find_playlist(pid) else {
                            continue;
                        };
                        let thumbs = app.playlist_covers(&pl);
                        let tracks = app.playlist_tracks(pid);
                        let is_playing =
                            app.is_source_playing(&PlaybackSource::Playlist(pid.clone()));
                        let nav_e = entity.clone();
                        let play_e = entity.clone();
                        let nav_id = pid.clone();
                        let play_id = pid.clone();
                        let sub = format!("{} tracks", pl.track_ids.len());
                        row = row.child(
                            div()
                                .id(format!("home-jump-{card_idx}"))
                                .flex_1()
                                .min_w_0()
                                .h(px(58.0))
                                .pr(px(10.0))
                                .rounded(px(10.0))
                                .overflow_hidden()
                                .bg(pal.card)
                                .border_1()
                                .border_color(Palette::alpha(pal.border, 0.7))
                                .flex()
                                .items_center()
                                .gap(px(12.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(pal.card_hover))
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    let id_c = nav_id.clone();
                                    nav_e.update(cx, |a, cx| a.navigate(Route::Playlist(id_c), cx));
                                })
                                .child(render_cover_mosaic(thumbs, 58.0, 0.0, 20.0, pal))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(FS_META))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(pal.fg)
                                                .child(pl.name),
                                        )
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(FS_EYEBROW))
                                                .text_color(pal.muted)
                                                .child(sub),
                                        ),
                                )
                                .child(
                                    div()
                                        .id(format!("home-jump-play-{card_idx}"))
                                        .w(px(30.0))
                                        .h(px(30.0))
                                        .flex_shrink_0()
                                        .rounded(px(999.0))
                                        .bg(if is_playing {
                                            Palette::alpha(pal.primary, 1.0)
                                        } else {
                                            Palette::alpha(pal.fg, 0.1)
                                        })
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(pal.primary))
                                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                            cx.stop_propagation();
                                            let src = PlaybackSource::Playlist(play_id.clone());
                                            let trs = tracks.clone();
                                            play_e.update(cx, |a, cx| {
                                                a.toggle_or_play_source(src, trs, cx)
                                            });
                                        })
                                        .child(render_icon(
                                            if is_playing {
                                                Icon::PauseFilled
                                            } else {
                                                Icon::PlayFilled
                                            },
                                            12.0,
                                            if is_playing { pal.primary_fg } else { pal.fg },
                                        )),
                                ),
                        );
                    }
                    JumpBackInItem::Album(aid) => {
                        let Some(&aidx) = app.library.album_by_id.get(aid) else {
                            continue;
                        };
                        let alb = app.library.albums[aidx].clone();
                        let cover = app.covers.get_thumb(
                            alb.cover_track_id.as_deref(),
                            alb.sibling_cover_path.as_deref(),
                        );
                        let is_playing = app.is_source_playing(&PlaybackSource::Album(aid.clone()));
                        let nav_e = entity.clone();
                        let play_e = entity.clone();
                        let nav_id = aid.clone();
                        let play_id = aid.clone();
                        let tracks = alb.tracks.clone();
                        row = row.child(
                            div()
                                .id(format!("home-jump-{card_idx}"))
                                .flex_1()
                                .min_w_0()
                                .h(px(58.0))
                                .pr(px(10.0))
                                .rounded(px(10.0))
                                .overflow_hidden()
                                .bg(pal.card)
                                .border_1()
                                .border_color(Palette::alpha(pal.border, 0.7))
                                .flex()
                                .items_center()
                                .gap(px(12.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(pal.card_hover))
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    let id_c = nav_id.clone();
                                    nav_e.update(cx, |a, cx| a.navigate(Route::Album(id_c), cx));
                                })
                                .child(cover_tile(cover, 58.0, 0.0, pal))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(FS_META))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(pal.fg)
                                                .child(alb.title),
                                        )
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(FS_EYEBROW))
                                                .text_color(pal.muted)
                                                .child(alb.artist),
                                        ),
                                )
                                .child(
                                    div()
                                        .id(format!("home-jump-play-{card_idx}"))
                                        .w(px(30.0))
                                        .h(px(30.0))
                                        .flex_shrink_0()
                                        .rounded(px(999.0))
                                        .bg(if is_playing {
                                            Palette::alpha(pal.primary, 1.0)
                                        } else {
                                            Palette::alpha(pal.fg, 0.1)
                                        })
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(pal.primary))
                                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                            cx.stop_propagation();
                                            let src = PlaybackSource::Album(play_id.clone());
                                            let trs = tracks.clone();
                                            play_e.update(cx, |a, cx| {
                                                a.toggle_or_play_source(src, trs, cx)
                                            });
                                        })
                                        .child(render_icon(
                                            if is_playing {
                                                Icon::PauseFilled
                                            } else {
                                                Icon::PlayFilled
                                            },
                                            12.0,
                                            if is_playing { pal.primary_fg } else { pal.fg },
                                        )),
                                ),
                        );
                    }
                }
            }
            for _ in chunk.len()..cols {
                row = row.child(div().flex_1().min_w_0());
            }
            grid = grid.child(row);
        }
        Some(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(render_home_section_header("Jump Back In", None, None, pal))
                .child(grid),
        )
    } else {
        None
    };

    let recent_tracks = app.home_shelves.recently_played.clone();
    let recent_section = if !recent_tracks.is_empty() {
        let mut cards = div().w_full().flex().flex_wrap().gap(px(14.0));
        for tidx in recent_tracks.into_iter().take(10) {
            if let Some(card) = render_home_track_card(app, tidx, pal, cx) {
                cards = cards.child(card);
            }
        }
        Some(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(render_home_section_header(
                    "Recently Played",
                    None,
                    None,
                    pal,
                ))
                .child(cards),
        )
    } else {
        None
    };

    let heavy_albums = app.home_shelves.heavy_rotation.clone();
    let heavy_section = if !heavy_albums.is_empty() {
        let mut cards = div().w_full().flex().flex_wrap().gap(px(14.0));
        for aidx in heavy_albums.into_iter().take(10) {
            if let Some(card) = render_home_album_card(app, aidx, "heavy", pal, cx) {
                cards = cards.child(card);
            }
        }
        Some(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(render_home_section_header(
                    "Heavy Rotation",
                    Some("Navidrome"),
                    None,
                    pal,
                ))
                .child(cards),
        )
    } else {
        None
    };

    let added_albums = app.home_shelves.recently_added.clone();
    let added_section = if !added_albums.is_empty() {
        let mut cards = div().w_full().flex().flex_wrap().gap(px(14.0));
        for aidx in added_albums.into_iter().take(10) {
            if let Some(card) = render_home_album_card(app, aidx, "added", pal, cx) {
                cards = cards.child(card);
            }
        }
        Some(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(render_home_section_header(
                    "Recently Added",
                    None,
                    None,
                    pal,
                ))
                .child(cards),
        )
    } else {
        None
    };

    let rediscover_albums = app.home_shelves.rediscover_albums.clone();
    let rediscover_section = if !rediscover_albums.is_empty() {
        let reroll_e = entity.clone();
        let shuffle_picks_btn = div()
            .id("home-shuffle-picks")
            .h(px(28.0))
            .px(px(11.0))
            .rounded(px(999.0))
            .bg(pal.card)
            .border_1()
            .border_color(pal.border)
            .flex()
            .items_center()
            .gap(px(6.0))
            .cursor_pointer()
            .hover(move |s| s.bg(pal.card_hover))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                reroll_e.update(cx, |a, cx| a.shuffle_rediscover(cx));
            })
            .child(render_icon(Icon::Shuffle, 12.0, pal.muted))
            .child(
                div()
                    .text_size(px(FS_EYEBROW))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(pal.fg)
                    .child("Shuffle picks"),
            )
            .into_any_element();

        let mut cards = div().w_full().flex().flex_wrap().gap(px(14.0));
        for aidx in rediscover_albums.into_iter().take(10) {
            if let Some(card) = render_home_album_card(app, aidx, "rediscover", pal, cx) {
                cards = cards.child(card);
            }
        }
        Some(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(render_home_section_header(
                    "Rediscover Albums",
                    None,
                    Some(shuffle_picks_btn),
                    pal,
                ))
                .child(cards),
        )
    } else {
        None
    };

    let scroll_e = entity;
    let body = div()
        .w_full()
        .px(px(pad_x))
        .py(px(22.0))
        .pb(px(36.0))
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .w_full()
                .max_w(px(1080.0))
                .flex()
                .flex_col()
                .gap(px(24.0))
                .child(header_row)
                .when_some(genre_bar, |d, g| d.child(g))
                .when_some(jump_section, |d, s| d.child(s))
                .when_some(recent_section, |d, s| d.child(s))
                .when_some(heavy_section, |d, s| d.child(s))
                .when_some(added_section, |d, s| d.child(s))
                .when_some(rediscover_section, |d, s| d.child(s)),
        );

    smooth_scroll_container(
        "home-scroll",
        app.page_scroll.clone(),
        app.page_spring.overscroll_y(),
        body,
        move |ev, window, cx| {
            cx.stop_propagation();
            scroll_e.update(cx, |a, cx| {
                a.page_spring.on_wheel(&a.page_scroll, ev, window);
                cx.notify();
            });
        },
    )
}

fn render_search_section_header(
    title: &'static str,
    total: usize,
    shown: usize,
    target_filter: SpotlightFilter,
    btn_id: &'static str,
    pal: Palette,
    cx: &mut Context<MusyncApp>,
) -> gpui::Div {
    let entity = cx.entity().clone();
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(FS_SECTION))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(pal.fg)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(FS_EYEBROW))
                        .text_color(pal.muted)
                        .child(format!("{total}")),
                ),
        )
        .when(total > shown, |d| {
            d.child(
                div()
                    .id(btn_id)
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(8.0))
                    .text_size(px(FS_META))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(pal.primary)
                    .cursor_pointer()
                    .hover(move |s| s.bg(Palette::alpha(pal.primary, 0.14)))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        entity.update(cx, |a, cx| a.set_search_page_filter(target_filter, cx));
                    })
                    .child(format!("See all {total} ›")),
            )
        })
}

fn render_search_album_card(
    app: &mut MusyncApp,
    album_idx: usize,
    pal: Palette,
    cx: &mut Context<MusyncApp>,
) -> Option<AnyElement> {
    let alb = app.library.albums.get(album_idx)?.clone();
    let cover = app.covers.get_thumb(
        alb.cover_track_id.as_deref(),
        alb.sibling_cover_path.as_deref(),
    );
    let entity = cx.entity().clone();
    let nav_e = entity.clone();
    let play_e = entity.clone();
    let rclick_e = entity;
    let nav_id = alb.id.clone();
    let play_id = alb.id.clone();
    let play_tracks = alb.tracks.clone();
    let menu_tracks = alb.tracks.clone();
    let is_playing_this = app.is_source_playing(&PlaybackSource::Album(alb.id.clone()));

    Some(
        div()
            .id(format!("srch-alb-{album_idx}"))
            .w(px(164.0))
            .flex_shrink_0()
            .p(px(11.0))
            .rounded(px(12.0))
            .bg(pal.card)
            .border_1()
            .border_color(Palette::alpha(pal.border, 0.7))
            .flex()
            .flex_col()
            .gap(px(9.0))
            .cursor_pointer()
            .hover(move |s| s.bg(pal.card_hover))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                let id_c = nav_id.clone();
                nav_e.update(cx, |a, cx| a.navigate(Route::Album(id_c), cx));
            })
            .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                cx.stop_propagation();
                let x: f32 = ev.position.x.into();
                let y: f32 = ev.position.y.into();
                let trs = menu_tracks.clone();
                rclick_e.update(cx, |a, cx| a.open_spotlight_batch_menu(x, y, trs, cx));
            })
            .child(
                div()
                    .relative()
                    .w(px(140.0))
                    .h(px(140.0))
                    .child(cover_tile(cover, 140.0, 8.0, pal))
                    .child(
                        div()
                            .id(format!("srch-alb-play-{album_idx}"))
                            .absolute()
                            .right(px(6.0))
                            .bottom(px(6.0))
                            .w(px(32.0))
                            .h(px(32.0))
                            .rounded(px(999.0))
                            .bg(pal.primary)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(Palette::alpha(pal.primary, 0.88)))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                let src = PlaybackSource::Album(play_id.clone());
                                let trs = play_tracks.clone();
                                play_e.update(cx, |a, cx| a.toggle_or_play_source(src, trs, cx));
                            })
                            .child(render_icon(
                                if is_playing_this {
                                    Icon::PauseFilled
                                } else {
                                    Icon::PlayFilled
                                },
                                13.0,
                                pal.primary_fg,
                            )),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(px(FS_META))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(pal.fg)
                            .child(alb.title),
                    )
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(px(FS_EYEBROW))
                            .text_color(pal.muted)
                            .child(alb.artist),
                    ),
            )
            .into_any_element(),
    )
}

fn render_search_artist_card(
    app: &mut MusyncApp,
    artist_idx: usize,
    pal: Palette,
    cx: &mut Context<MusyncApp>,
) -> Option<AnyElement> {
    let art = app.library.artists.get(artist_idx)?.clone();
    let cover = app.covers.get_thumb(
        art.cover_track_id.as_deref(),
        art.sibling_cover_path.as_deref(),
    );
    let entity = cx.entity().clone();
    let nav_e = entity.clone();
    let play_e = entity;
    let nav_id = art.id.clone();
    let play_id = art.id.clone();
    let play_tracks = art.tracks.clone();
    let is_playing_this = app.is_source_playing(&PlaybackSource::Artist(art.id.clone()));
    let album_word = if art.albums.len() == 1 {
        "album"
    } else {
        "albums"
    };
    let track_word = if art.tracks.len() == 1 {
        "track"
    } else {
        "tracks"
    };
    let meta = format!(
        "{} {album_word} · {} {track_word}",
        art.albums.len(),
        art.tracks.len()
    );

    Some(
        div()
            .id(format!("srch-art-{artist_idx}"))
            .w(px(156.0))
            .flex_shrink_0()
            .p(px(12.0))
            .rounded(px(12.0))
            .bg(pal.card)
            .border_1()
            .border_color(Palette::alpha(pal.border, 0.7))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.0))
            .cursor_pointer()
            .hover(move |s| s.bg(pal.card_hover))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                let id_c = nav_id.clone();
                nav_e.update(cx, |a, cx| a.navigate(Route::Artist(id_c), cx));
            })
            .child(
                div()
                    .relative()
                    .w(px(112.0))
                    .h(px(112.0))
                    .child(cover_tile(cover, 112.0, 56.0, pal))
                    .child(
                        div()
                            .id(format!("srch-art-play-{artist_idx}"))
                            .absolute()
                            .right(px(2.0))
                            .bottom(px(2.0))
                            .w(px(32.0))
                            .h(px(32.0))
                            .rounded(px(999.0))
                            .bg(pal.primary)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(Palette::alpha(pal.primary, 0.88)))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                let src = PlaybackSource::Artist(play_id.clone());
                                let trs = play_tracks.clone();
                                play_e.update(cx, |a, cx| a.toggle_or_play_source(src, trs, cx));
                            })
                            .child(render_icon(
                                if is_playing_this {
                                    Icon::PauseFilled
                                } else {
                                    Icon::PlayFilled
                                },
                                13.0,
                                pal.primary_fg,
                            )),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(2.0))
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .truncate()
                            .text_size(px(FS_META))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(pal.fg)
                            .child(art.name),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .truncate()
                            .text_size(px(FS_EYEBROW))
                            .text_color(pal.muted)
                            .child(meta),
                    ),
            )
            .into_any_element(),
    )
}

fn render_search_playlist_card(
    app: &mut MusyncApp,
    playlist_id: &str,
    card_idx: usize,
    pal: Palette,
    cx: &mut Context<MusyncApp>,
) -> Option<AnyElement> {
    let pl = app.find_playlist(playlist_id)?;
    let thumbs = app.playlist_covers(&pl);
    let play_tracks = app.playlist_tracks(playlist_id);
    let entity = cx.entity().clone();
    let nav_e = entity.clone();
    let play_e = entity.clone();
    let rclick_e = entity;
    let nav_id = pl.id.clone();
    let play_id = pl.id.clone();
    let menu_id = pl.id.clone();
    let is_playing_this = app.is_source_playing(&PlaybackSource::Playlist(pl.id.clone()));
    let track_word = if pl.track_ids.len() == 1 {
        "track"
    } else {
        "tracks"
    };
    let sub = format!("{} {track_word}", pl.track_ids.len());

    Some(
        div()
            .id(format!("srch-pl-{card_idx}"))
            .w(px(164.0))
            .flex_shrink_0()
            .p(px(11.0))
            .rounded(px(12.0))
            .bg(pal.card)
            .border_1()
            .border_color(Palette::alpha(pal.border, 0.7))
            .flex()
            .flex_col()
            .gap(px(9.0))
            .cursor_pointer()
            .hover(move |s| s.bg(pal.card_hover))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                let id_c = nav_id.clone();
                nav_e.update(cx, |a, cx| a.navigate(Route::Playlist(id_c), cx));
            })
            .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                cx.stop_propagation();
                let x: f32 = ev.position.x.into();
                let y: f32 = ev.position.y.into();
                let pid = menu_id.clone();
                rclick_e.update(cx, |a, cx| a.open_playlist_menu(x, y, pid, cx));
            })
            .child(
                div()
                    .relative()
                    .w(px(140.0))
                    .h(px(140.0))
                    .child(render_cover_mosaic(thumbs, 140.0, 8.0, 36.0, pal))
                    .child(
                        div()
                            .id(format!("srch-pl-play-{card_idx}"))
                            .absolute()
                            .right(px(6.0))
                            .bottom(px(6.0))
                            .w(px(32.0))
                            .h(px(32.0))
                            .rounded(px(999.0))
                            .bg(pal.primary)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(Palette::alpha(pal.primary, 0.88)))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                let src = PlaybackSource::Playlist(play_id.clone());
                                let trs = play_tracks.clone();
                                play_e.update(cx, |a, cx| a.toggle_or_play_source(src, trs, cx));
                            })
                            .child(render_icon(
                                if is_playing_this {
                                    Icon::PauseFilled
                                } else {
                                    Icon::PlayFilled
                                },
                                13.0,
                                pal.primary_fg,
                            )),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(px(FS_META))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(pal.fg)
                            .child(pl.name),
                    )
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(px(FS_EYEBROW))
                            .text_color(pal.muted)
                            .child(sub),
                    ),
            )
            .into_any_element(),
    )
}

fn render_search_track_row(
    app: &mut MusyncApp,
    track_idx: usize,
    row_idx: usize,
    show_album: bool,
    pal: Palette,
    cx: &mut Context<MusyncApp>,
) -> Option<AnyElement> {
    let t = app.library.tracks.get(track_idx)?.clone();
    let cover_key = t.cover_cache_key();
    let cover = app
        .covers
        .get_thumb(cover_key.as_deref(), t.sibling_cover_path.as_deref());
    let is_playing = app.current_track.as_ref().is_some_and(|cur| cur.id == t.id);
    let playback_active = app.playing;
    let entity = cx.entity().clone();
    let click_e = entity.clone();
    let rclick_e = entity.clone();
    let menu_btn_e = entity;
    let click_t = t.clone();
    let rclick_t = t.clone();
    let menu_btn_t = t.clone();
    let drag_payload = DraggedTrack {
        source_playlist_id: None,
        track_ids: vec![t.id.clone()],
        from_index: row_idx,
        title: t.title.clone(),
        artist: t.display_artists(),
        pal,
    };

    Some(
        div()
            .id(format!("srch-trk-{row_idx}"))
            .w_full()
            .h(px(TRACK_ROW_H))
            .px(px(12.0))
            .rounded(px(8.0))
            .bg(if is_playing {
                Palette::alpha(pal.primary, 0.1)
            } else {
                Palette::alpha(pal.card, 0.0)
            })
            .flex()
            .items_center()
            .gap(px(12.0))
            .cursor_pointer()
            .hover(move |s| s.bg(pal.card_hover))
            .on_click(move |_, _, cx| {
                let tr = click_t.clone();
                click_e.update(cx, |a, cx| {
                    if a.current_track.as_ref().is_some_and(|cur| cur.id == tr.id) {
                        a.toggle_play(cx);
                    } else {
                        a.play_single_track(tr, cx);
                    }
                });
            })
            .on_drag(drag_payload, |drag, _, _, cx| {
                cx.new(|_| DragGhost::new(drag.title.clone(), drag.artist.clone(), drag.pal))
            })
            .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                cx.stop_propagation();
                let x: f32 = ev.position.x.into();
                let y: f32 = ev.position.y.into();
                let tr = rclick_t.clone();
                rclick_e.update(cx, |a, cx| a.open_context_menu(x, y, tr, cx));
            })
            .child({
                let tile = cover_tile(cover, 40.0, 6.0, pal);
                if is_playing {
                    let lum = 0.299 * pal.primary.r + 0.587 * pal.primary.g + 0.114 * pal.primary.b;
                    let wave_color = if lum > 0.38 {
                        pal.primary
                    } else {
                        gpui::rgb(0xffffff)
                    };
                    div()
                        .relative()
                        .w(px(40.0))
                        .h(px(40.0))
                        .flex_shrink_0()
                        .child(tile)
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded(px(6.0))
                                .bg(Palette::alpha(gpui::rgb(0x000000), 0.56))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(playing_wave(
                                    format!("srch-wave-{row_idx}"),
                                    playback_active,
                                    wave_color,
                                    3.0,
                                    16.0,
                                )),
                        )
                        .into_any_element()
                } else {
                    tile.into_any_element()
                }
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(FS_BODY))
                            .font_weight(if is_playing {
                                gpui::FontWeight::SEMIBOLD
                            } else {
                                gpui::FontWeight::MEDIUM
                            })
                            .text_color(if is_playing { pal.primary } else { pal.fg })
                            .child(t.title.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(FS_META))
                            .text_color(pal.muted)
                            .child(t.display_artists()),
                    ),
            )
            .when(show_album, |d| {
                d.child(
                    div()
                        .w(px(200.0))
                        .flex_shrink_0()
                        .truncate()
                        .text_size(px(FS_META))
                        .text_color(pal.muted)
                        .child(t.album_title.clone()),
                )
            })
            .child(
                div()
                    .w(px(48.0))
                    .flex_shrink_0()
                    .text_right()
                    .text_size(px(FS_META))
                    .text_color(pal.muted)
                    .child(format_time(t.duration)),
            )
            .child(
                div()
                    .id(format!("srch-trk-more-{row_idx}"))
                    .w(px(28.0))
                    .h(px(28.0))
                    .flex_shrink_0()
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(pal.muted)
                    .cursor_pointer()
                    .hover(move |s| s.bg(Palette::alpha(pal.fg, 0.1)).text_color(pal.fg))
                    .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                        cx.stop_propagation();
                        let x: f32 = ev.position.x.into();
                        let y: f32 = ev.position.y.into();
                        let tr = menu_btn_t.clone();
                        menu_btn_e.update(cx, |a, cx| {
                            a.open_context_menu((x - 190.0).max(16.0), y, tr, cx);
                        });
                    })
                    .child(render_icon(Icon::Ellipsis, 16.0, pal.muted)),
            )
            .into_any_element(),
    )
}

fn render_search_page(
    app: &mut MusyncApp,
    pal: Palette,
    query: &str,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let entity = cx.entity().clone();
    let pad_x = if app.viewport_w < 540.0 {
        14.0
    } else if app.viewport_w < 860.0 {
        20.0
    } else {
        28.0
    };
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return empty_state(
            "Search your library",
            "Press Ctrl+K or use the search bar above to find tracks, albums, artists, and playlists.",
            pal,
        )
        .into_any_element();
    }

    let res = app.search_page_results.clone();
    let filter = app.search_page_filter;
    let limit = app.search_page_limit;
    let show_album = app.viewport_w >= 860.0;

    let mut stat_parts = Vec::new();
    let total = res.total_matches();
    stat_parts.push(format!(
        "{total} {}",
        if total == 1 { "match" } else { "matches" }
    ));
    if !res.tracks.is_empty() {
        let n = res.tracks.len();
        stat_parts.push(format!("{n} {}", if n == 1 { "track" } else { "tracks" }));
    }
    if !res.albums.is_empty() {
        let n = res.albums.len();
        stat_parts.push(format!("{n} {}", if n == 1 { "album" } else { "albums" }));
    }
    if !res.artists.is_empty() {
        let n = res.artists.len();
        stat_parts.push(format!("{n} {}", if n == 1 { "artist" } else { "artists" }));
    }
    if !res.playlists.is_empty() {
        let n = res.playlists.len();
        stat_parts.push(format!(
            "{n} {}",
            if n == 1 { "playlist" } else { "playlists" }
        ));
    }

    let header = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(pal.muted)
                .child("SEARCH RESULTS"),
        )
        .child(page_header(
            format!("“{trimmed}”"),
            stat_parts.join(" · "),
            pal,
        ));

    if res.is_empty() {
        return div()
            .size_full()
            .px(px(pad_x))
            .pt(px(22.0))
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(header)
            .child(div().flex_1().child(empty_state(
                format!("No results for “{trimmed}”"),
                "Try a different track title, artist, album, or playlist name.",
                pal,
            )))
            .into_any_element();
    }

    let make_tab = |id: &'static str, label: String, target: SpotlightFilter| {
        let active = filter == target;
        let tab_e = entity.clone();
        div()
            .id(id)
            .h(px(30.0))
            .px(px(13.0))
            .rounded(px(999.0))
            .bg(if active {
                Palette::alpha(pal.primary, 1.0)
            } else {
                Palette::alpha(pal.fg, 0.07)
            })
            .flex()
            .items_center()
            .text_size(px(FS_META))
            .font_weight(if active {
                gpui::FontWeight::SEMIBOLD
            } else {
                gpui::FontWeight::MEDIUM
            })
            .text_color(if active { pal.primary_fg } else { pal.fg })
            .cursor_pointer()
            .hover(move |s| {
                if active {
                    s
                } else {
                    s.bg(Palette::alpha(pal.fg, 0.13))
                }
            })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                tab_e.update(cx, |a, cx| a.set_search_page_filter(target, cx));
            })
            .child(label)
    };

    let mut tabs = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .child(make_tab(
            "srch-tab-all",
            format!("All ({total})"),
            SpotlightFilter::All,
        ));
    if !res.tracks.is_empty() {
        tabs = tabs.child(make_tab(
            "srch-tab-tracks",
            format!("Tracks ({})", res.tracks.len()),
            SpotlightFilter::Tracks,
        ));
    }
    if !res.albums.is_empty() {
        tabs = tabs.child(make_tab(
            "srch-tab-albums",
            format!("Albums ({})", res.albums.len()),
            SpotlightFilter::Albums,
        ));
    }
    if !res.artists.is_empty() {
        tabs = tabs.child(make_tab(
            "srch-tab-artists",
            format!("Artists ({})", res.artists.len()),
            SpotlightFilter::Artists,
        ));
    }
    if !res.playlists.is_empty() {
        tabs = tabs.child(make_tab(
            "srch-tab-playlists",
            format!("Playlists ({})", res.playlists.len()),
            SpotlightFilter::Playlists,
        ));
    }

    // Tracks tab uses virtualized uniform_list so hundreds of matches scroll at 60fps
    if filter == SpotlightFilter::Tracks {
        let tracks = app.current_visible_tracks();
        let play_all_tracks = tracks.clone();
        let shuf_tracks = tracks.clone();
        let play_e = entity.clone();
        let shuf_e = entity;
        let sel_bar = render_selection_bar(app, pal, cx);
        let tab_bar = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(tabs)
            .when(!tracks.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(pill_btn(
                            "srch-play-all",
                            "Play All",
                            true,
                            pal,
                            move |_, cx| {
                                let trs = play_all_tracks.clone();
                                play_e.update(cx, |a, cx| a.play_queue_from(trs, 0, None, cx));
                            },
                        ))
                        .child(icon_btn_tip(
                            "srch-shuffle-all",
                            Icon::Shuffle,
                            false,
                            pal,
                            34.0,
                            16.0,
                            "Shuffle matching tracks",
                            None,
                            move |_, cx| {
                                let trs = shuf_tracks.clone();
                                shuf_e.update(cx, |a, cx| {
                                    a.shuffle_play_source(PlaybackSource::Library, trs, cx);
                                });
                            },
                        )),
                )
            });

        return div()
            .size_full()
            .px(px(pad_x))
            .pt(px(22.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(header)
            .child(tab_bar)
            .when_some(sel_bar, |d, b| d.child(b))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(render_virtual_track_list(app, pal, tracks, cx)),
            )
            .into_any_element();
    }

    // All / Albums / Artists / Playlists tabs scroll as a unified smooth page
    let mut content = div()
        .w_full()
        .max_w(px(1080.0))
        .flex()
        .flex_col()
        .gap(px(24.0))
        .child(header)
        .child(tabs);

    match filter {
        SpotlightFilter::All => {
            if !res.tracks.is_empty() {
                let preview = &res.tracks[..res.tracks.len().min(6)];
                let mut rows = div().w_full().flex().flex_col().gap(px(2.0));
                for (row_idx, &track_idx) in preview.iter().enumerate() {
                    if let Some(el) =
                        render_search_track_row(app, track_idx, row_idx, show_album, pal, cx)
                    {
                        rows = rows.child(el);
                    }
                }
                content = content.child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(render_search_section_header(
                            "Tracks",
                            res.tracks.len(),
                            preview.len(),
                            SpotlightFilter::Tracks,
                            "srch-see-tracks",
                            pal,
                            cx,
                        ))
                        .child(rows),
                );
            }
            if !res.albums.is_empty() {
                let preview = &res.albums[..res.albums.len().min(10)];
                let mut grid = div().w_full().flex().flex_wrap().gap(px(12.0));
                for &alb_idx in preview {
                    if let Some(card) = render_search_album_card(app, alb_idx, pal, cx) {
                        grid = grid.child(card);
                    }
                }
                content = content.child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(render_search_section_header(
                            "Albums",
                            res.albums.len(),
                            preview.len(),
                            SpotlightFilter::Albums,
                            "srch-see-albums",
                            pal,
                            cx,
                        ))
                        .child(grid),
                );
            }
            if !res.artists.is_empty() {
                let preview = &res.artists[..res.artists.len().min(10)];
                let mut grid = div().w_full().flex().flex_wrap().gap(px(12.0));
                for &art_idx in preview {
                    if let Some(card) = render_search_artist_card(app, art_idx, pal, cx) {
                        grid = grid.child(card);
                    }
                }
                content = content.child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(render_search_section_header(
                            "Artists",
                            res.artists.len(),
                            preview.len(),
                            SpotlightFilter::Artists,
                            "srch-see-artists",
                            pal,
                            cx,
                        ))
                        .child(grid),
                );
            }
            if !res.playlists.is_empty() {
                let preview = &res.playlists[..res.playlists.len().min(8)];
                let mut grid = div().w_full().flex().flex_wrap().gap(px(12.0));
                for (i, hit) in preview.iter().enumerate() {
                    if let Some(card) = render_search_playlist_card(app, &hit.id, i, pal, cx) {
                        grid = grid.child(card);
                    }
                }
                content = content.child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(render_search_section_header(
                            "Playlists",
                            res.playlists.len(),
                            preview.len(),
                            SpotlightFilter::Playlists,
                            "srch-see-playlists",
                            pal,
                            cx,
                        ))
                        .child(grid),
                );
            }
        }
        SpotlightFilter::Albums => {
            let shown = res.albums.len().min(limit);
            let mut grid = div().w_full().flex().flex_wrap().gap(px(12.0));
            for &alb_idx in &res.albums[..shown] {
                if let Some(card) = render_search_album_card(app, alb_idx, pal, cx) {
                    grid = grid.child(card);
                }
            }
            content = content.child(grid);
            if shown < res.albums.len() {
                let rem = res.albums.len() - shown;
                let more_e = entity.clone();
                content = content.child(div().w_full().flex().justify_center().child(pill_btn(
                    "srch-more-albums",
                    format!("Show more ({rem} remaining)"),
                    false,
                    pal,
                    move |_, cx| {
                        more_e.update(cx, |a, cx| a.expand_search_page_limit(cx));
                    },
                )));
            }
        }
        SpotlightFilter::Artists => {
            let shown = res.artists.len().min(limit);
            let mut grid = div().w_full().flex().flex_wrap().gap(px(12.0));
            for &art_idx in &res.artists[..shown] {
                if let Some(card) = render_search_artist_card(app, art_idx, pal, cx) {
                    grid = grid.child(card);
                }
            }
            content = content.child(grid);
            if shown < res.artists.len() {
                let rem = res.artists.len() - shown;
                let more_e = entity.clone();
                content = content.child(div().w_full().flex().justify_center().child(pill_btn(
                    "srch-more-artists",
                    format!("Show more ({rem} remaining)"),
                    false,
                    pal,
                    move |_, cx| {
                        more_e.update(cx, |a, cx| a.expand_search_page_limit(cx));
                    },
                )));
            }
        }
        SpotlightFilter::Playlists => {
            let shown = res.playlists.len().min(limit);
            let mut grid = div().w_full().flex().flex_wrap().gap(px(12.0));
            for (i, hit) in res.playlists[..shown].iter().enumerate() {
                if let Some(card) = render_search_playlist_card(app, &hit.id, i, pal, cx) {
                    grid = grid.child(card);
                }
            }
            content = content.child(grid);
            if shown < res.playlists.len() {
                let rem = res.playlists.len() - shown;
                let more_e = entity.clone();
                content = content.child(div().w_full().flex().justify_center().child(pill_btn(
                    "srch-more-playlists",
                    format!("Show more ({rem} remaining)"),
                    false,
                    pal,
                    move |_, cx| {
                        more_e.update(cx, |a, cx| a.expand_search_page_limit(cx));
                    },
                )));
            }
        }
        SpotlightFilter::Tracks => {}
    }

    let scroll_e = entity;
    let body = div()
        .w_full()
        .px(px(pad_x))
        .py(px(22.0))
        .pb(px(36.0))
        .flex()
        .flex_col()
        .items_center()
        .child(content);

    smooth_scroll_container(
        "search-scroll",
        app.page_scroll.clone(),
        app.page_spring.overscroll_y(),
        body,
        move |ev, window, cx| {
            cx.stop_propagation();
            scroll_e.update(cx, |a, cx| {
                a.page_spring.on_wheel(&a.page_scroll, ev, window);
                cx.notify();
            });
        },
    )
}

fn render_selection_bar(
    app: &MusyncApp,
    pal: Palette,
    cx: &mut Context<MusyncApp>,
) -> Option<AnyElement> {
    if app.selected_ids.is_empty() {
        return None;
    }
    let count = app.selected_ids.len();
    let entity = cx.entity().clone();
    let q_e = entity.clone();
    let pl_e = entity.clone();
    let clr_e = entity;
    let selected_tracks: Vec<Track> = app
        .current_visible_tracks()
        .into_iter()
        .filter(|t| app.selected_ids.contains(&t.id))
        .collect();
    let tracks_q = selected_tracks.clone();
    let tracks_pl = selected_tracks;

    Some(
        div()
            .w_full()
            .mb(px(10.0))
            .px(px(14.0))
            .py(px(8.0))
            .rounded(px(10.0))
            .bg(Palette::alpha(pal.primary, 0.12))
            .border_1()
            .border_color(Palette::alpha(pal.primary, 0.35))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(FS_META))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(pal.fg)
                    .child(format!("{count} selected")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(pill_btn(
                        "sel-queue",
                        "Add to queue",
                        false,
                        pal,
                        move |_, cx| {
                            q_e.update(cx, |a, cx| {
                                a.enqueue_many(tracks_q.clone(), false, cx);
                                a.selected_ids.clear();
                            });
                        },
                    ))
                    .child(pill_btn(
                        "sel-pl",
                        "Add to playlist",
                        true,
                        pal,
                        move |_, cx| {
                            pl_e.update(cx, |a, cx| {
                                a.modal = Some(ModalState::AddToPlaylist {
                                    tracks: tracks_pl.clone(),
                                    new_name: String::new(),
                                });
                                cx.notify();
                            });
                        },
                    ))
                    .child(pill_btn("sel-clr", "Clear", false, pal, move |_, cx| {
                        clr_e.update(cx, |a, cx| {
                            a.selected_ids.clear();
                            cx.notify();
                        });
                    })),
            )
            .with_animation(
                "sel-bar-in",
                Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
                |d, t| d.opacity(t).mt(px((1.0 - t) * -8.0)),
            )
            .into_any_element(),
    )
}

pub const TRACK_ROW_H: f32 = 56.0;

/// Virtualized track list with NO track numbers, matching user preference.
fn render_virtual_track_list(
    app: &mut MusyncApp,
    pal: Palette,
    tracks: Vec<Track>,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let show_album = app.viewport_w >= 860.0;
    let entity = cx.entity().clone();
    let count = tracks.len();
    let current_id = app.current_track.as_ref().map(|t| t.id.clone());
    let playback_active = app.playing;
    let content_focused = app.focus_zone == FocusZone::Content;
    let active_idx = app.active_index;
    let selected = app.selected_ids.clone();
    let scroll_handle = app.list_scroll.clone();
    let in_playlist_route = matches!(&app.route, Route::Playlist(_));
    let reorder_playlist_id = match &app.route {
        Route::Playlist(id) if app.playlist_filter_query.trim().is_empty() => Some(id.clone()),
        _ => None,
    };

    // Resolve ONLY the visible uniform_list rows, thumbnails, and playlist memberships
    let list_el = uniform_list("track-list", count, move |range, _window, cx| {
        let mut row_tracks = Vec::with_capacity(range.len());
        let mut row_covers = Vec::with_capacity(range.len());
        let mut row_pl_names: Vec<Vec<String>> = vec![Vec::new(); range.len()];
        entity.update(cx, |a, _| {
            for i in range.clone() {
                if let Some(t) = tracks.get(i).cloned() {
                    let cover_key = t.cover_cache_key();
                    row_covers.push(
                        a.covers
                            .get_thumb(cover_key.as_deref(), t.sibling_cover_path.as_deref()),
                    );
                    row_tracks.push(t);
                }
            }
            let mut visible_id_to_local =
                std::collections::HashMap::<&str, usize>::with_capacity(row_tracks.len());
            for (local_i, t) in row_tracks.iter().enumerate() {
                visible_id_to_local.insert(t.id.as_str(), local_i);
            }
            for pl in a
                .app_playlists
                .iter()
                .chain(a.library.source_playlists.iter())
            {
                for tid in &pl.track_ids {
                    if let Some(&local_i) = visible_id_to_local.get(tid.as_str()) {
                        row_pl_names[local_i].push(pl.name.clone());
                    }
                }
            }
        });
        row_tracks
            .into_iter()
            .enumerate()
            .map(|(local_i, t)| {
                let i = range.start + local_i;
                let is_playing = current_id.as_deref() == Some(t.id.as_str());
                let is_active = content_focused && i == active_idx;
                let is_selected = selected.contains(&t.id);
                let pl_names = &row_pl_names[local_i];
                let is_in_playlist = !pl_names.is_empty();
                let cover = row_covers[local_i].clone();
                let row_e = entity.clone();
                let row_t = t.clone();
                let menu_e = entity.clone();
                let menu_t = t.clone();

                let bg = if is_selected {
                    Palette::alpha(pal.primary, 0.16)
                } else if is_active {
                    Palette::alpha(pal.card_hover, 0.9)
                } else {
                    Palette::alpha(pal.card, 0.0)
                };

                let row_group: gpui::SharedString = format!("trk-grp-{i}").into();
                let scroll_e = entity.clone();
                let row = div()
                    .id(format!("trk-row-{i}"))
                    .group(row_group.clone())
                    .w_full()
                    .h(px(TRACK_ROW_H))
                    .px(px(12.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(if is_active {
                        Palette::alpha(pal.primary, 1.0)
                    } else {
                        Palette::alpha(pal.primary, 0.0)
                    })
                    .bg(bg)
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(pal.card_hover))
                    .on_scroll(move |ev, window, cx| {
                        cx.stop_propagation();
                        scroll_e.update(cx, |a, cx| {
                            let base = a.list_scroll.0.borrow().base_handle.clone();
                            a.list_spring.on_wheel(&base, ev, window);
                            cx.notify();
                        });
                    });

                let drag_ids: Vec<String> = if selected.contains(&t.id) && selected.len() > 1 {
                    selected.iter().cloned().collect()
                } else {
                    vec![t.id.clone()]
                };
                let drag_title = if drag_ids.len() > 1 {
                    format!("{} tracks", drag_ids.len())
                } else {
                    t.title.clone()
                };
                let drag_payload = DraggedTrack {
                    source_playlist_id: reorder_playlist_id.clone(),
                    track_ids: drag_ids,
                    from_index: i,
                    title: drag_title,
                    artist: t.display_artists(),
                    pal,
                };
                let row = row
                    .on_click(move |ev, _, cx| {
                        row_e.update(cx, |a, cx| {
                            a.handle_row_click(i, &row_t, ev.modifiers(), cx);
                        });
                    })
                    .on_drag(drag_payload, |drag, _, _, cx| {
                        cx.new(|_| {
                            DragGhost::new(drag.title.clone(), drag.artist.clone(), drag.pal)
                        })
                    });

                let row = if let Some(pid) = reorder_playlist_id.clone() {
                    let drop_e = entity.clone();
                    let target_tid = t.id.clone();
                    let first_drag_tid = t.id.clone();
                    let drag_pid = pid.clone();
                    row.drag_over::<DraggedTrack>(move |style, drag, _, _| {
                        if drag.source_playlist_id.as_deref() != Some(drag_pid.as_str())
                            || drag.track_ids.len() > 1
                        {
                            return style;
                        }
                        if drag.from_index == i {
                            style.opacity(0.45)
                        } else if drag.from_index > i {
                            style
                                .border_t_2()
                                .border_color(pal.primary)
                                .bg(Palette::alpha(pal.primary, 0.14))
                        } else {
                            style
                                .border_b_2()
                                .border_color(pal.primary)
                                .bg(Palette::alpha(pal.primary, 0.14))
                        }
                    })
                    .on_drop::<DraggedTrack>(move |drag, _, cx| {
                        if drag.source_playlist_id.as_deref() != Some(pid.as_str())
                            || drag.track_ids.len() > 1
                        {
                            return;
                        }
                        let from_tid = drag
                            .track_ids
                            .first()
                            .cloned()
                            .unwrap_or_else(|| first_drag_tid.clone());
                        drop_e.update(cx, |a, cx| {
                            a.reorder_playlist_track(&pid, &from_tid, &target_tid, cx);
                        });
                    })
                } else {
                    row
                };

                row.on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                    cx.stop_propagation();
                    let x: f32 = ev.position.x.into();
                    let y: f32 = ev.position.y.into();
                    menu_e.update(cx, |a, cx| {
                        a.focus_zone = FocusZone::Content;
                        a.active_index = i;
                        a.open_context_menu(x, y, menu_t.clone(), cx);
                    });
                })
                .child({
                    let tile = cover_tile(cover, 40.0, 6.0, pal);
                    if is_playing {
                        let lum =
                            0.299 * pal.primary.r + 0.587 * pal.primary.g + 0.114 * pal.primary.b;
                        let wave_color = if lum > 0.38 {
                            pal.primary
                        } else {
                            gpui::rgb(0xffffff)
                        };
                        div()
                            .relative()
                            .w(px(40.0))
                            .h(px(40.0))
                            .flex_shrink_0()
                            .child(tile)
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .rounded(px(6.0))
                                    .bg(Palette::alpha(gpui::rgb(0x000000), 0.56))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(playing_wave(
                                        format!("trk-wave-{i}"),
                                        playback_active,
                                        wave_color,
                                        3.0,
                                        16.0,
                                    )),
                            )
                            .into_any_element()
                    } else {
                        tile
                    }
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(FS_BODY))
                                .font_weight(if is_playing {
                                    gpui::FontWeight::SEMIBOLD
                                } else {
                                    gpui::FontWeight::MEDIUM
                                })
                                .text_color(if is_playing { pal.primary } else { pal.fg })
                                .child(t.title.clone()),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(FS_EYEBROW))
                                .text_color(pal.muted)
                                .child(t.display_artists()),
                        ),
                )
                .when(show_album, |d| {
                    d.child(
                        div()
                            .w(px(200.0))
                            .flex_shrink_0()
                            .truncate()
                            .text_size(px(FS_META))
                            .text_color(pal.muted)
                            .child(t.album_title.clone()),
                    )
                })
                .child({
                    let pl_e = entity.clone();
                    let pl_t = t.clone();
                    let tip_label: gpui::SharedString = if !pl_names.is_empty() {
                        if pl_names.len() <= 2 {
                            format!("In {}", pl_names.join(", ")).into()
                        } else {
                            format!(
                                "In {}, +{} more",
                                pl_names[..2].join(", "),
                                pl_names.len() - 2
                            )
                            .into()
                        }
                    } else {
                        "Add to playlist".into()
                    };
                    let base = div()
                        .id(format!("trk-pl-{i}"))
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex_shrink_0()
                        .rounded(px(11.0))
                        .border_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .tooltip_show_delay(Duration::from_millis(240))
                        .tooltip(make_tooltip(tip_label, Some("P"), pal))
                        .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                            cx.stop_propagation();
                            let x: f32 = ev.position.x.into();
                            let y: f32 = ev.position.y.into();
                            pl_e.update(cx, |a, cx| {
                                a.focus_zone = FocusZone::Content;
                                a.active_index = i;
                                a.open_playlist_picker(x, y, pl_t.clone(), cx);
                            });
                        });
                    if is_in_playlist && !in_playlist_route {
                        base.bg(Palette::alpha(pal.primary, 0.16))
                            .border_color(Palette::alpha(pal.primary, 0.45))
                            .hover(move |s| {
                                s.bg(Palette::alpha(pal.primary, 0.28))
                                    .border_color(pal.primary)
                            })
                            .child(render_icon(Icon::Check, 11.0, pal.primary))
                    } else {
                        base.bg(Palette::alpha(pal.card, 0.0))
                            .border_color(Palette::alpha(pal.muted, 0.45))
                            .opacity(0.0)
                            .group_hover(row_group, |s| s.opacity(1.0))
                            .hover(move |s| {
                                s.bg(Palette::alpha(pal.primary, 0.16))
                                    .border_color(pal.primary)
                            })
                            .child(render_icon(Icon::Plus, 11.0, pal.muted))
                    }
                })
                .child(
                    div()
                        .min_w(px(58.0))
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .pr(px(4.0))
                        .text_right()
                        .text_size(px(FS_META))
                        .text_color(pal.muted)
                        .child(format_time(t.duration)),
                )
                .child({
                    let dot_e = entity.clone();
                    let dot_t = t;
                    div()
                        .id(format!("trk-dot-{i}"))
                        .w(px(28.0))
                        .h(px(28.0))
                        .flex_shrink_0()
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(move |s| s.bg(pal.card))
                        .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                            cx.stop_propagation();
                            let x: f32 = ev.position.x.into();
                            let y: f32 = ev.position.y.into();
                            dot_e.update(cx, |a, cx| {
                                a.focus_zone = FocusZone::Content;
                                a.active_index = i;
                                a.open_context_menu((x - 190.0).max(16.0), y, dot_t.clone(), cx);
                            });
                        })
                        .child(render_icon(Icon::Ellipsis, 16.0, pal.muted))
                })
            })
            .collect()
    })
    .track_scroll(&scroll_handle)
    .size_full();

    div()
        .size_full()
        .overflow_hidden()
        .child(
            div()
                .size_full()
                .mt(px(app.list_spring.overscroll_y()))
                .child(list_el),
        )
        .into_any_element()
}

fn render_sources_settings_body(
    app: &MusyncApp,
    pal: Palette,
    cx: &mut Context<MusyncApp>,
) -> gpui::Div {
    let entity = cx.entity().clone();
    let add_e = entity.clone();
    let rescan_e = entity.clone();
    let sources = app.visible_sources();

    let header_actions = div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .pb(px(10.0))
        .child(
            div()
                .text_size(px(FS_EYEBROW))
                .text_color(pal.muted)
                .child("Local music folders and OpenSubsonic / Navidrome servers"),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .when(!sources.is_empty(), |d| {
                    d.child(pill_btn(
                        "settings-sources-rescan",
                        if app.scanning {
                            "Scanning…"
                        } else {
                            "Rescan All"
                        },
                        false,
                        pal,
                        move |_, cx| {
                            rescan_e.update(cx, |a, cx| a.rescan_all(true, cx));
                        },
                    ))
                })
                .child(
                    div()
                        .id("settings-add-source")
                        .h(px(30.0))
                        .px(px(12.0))
                        .rounded(px(8.0))
                        .bg(pal.primary)
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(Palette::alpha(pal.primary, 0.88)))
                        .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                            cx.stop_propagation();
                            let x: f32 = ev.position.x.into();
                            let y: f32 = ev.position.y.into();
                            add_e.update(cx, |a, cx| {
                                if a.add_source_menu.is_some() {
                                    a.add_source_menu = None;
                                    cx.notify();
                                    return;
                                }
                                a.open_add_source_menu((x - 140.0).max(16.0), y + 8.0, cx);
                            });
                        })
                        .child(render_icon(Icon::Plus, 14.0, pal.primary_fg))
                        .child(
                            div()
                                .text_size(px(FS_EYEBROW))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(pal.primary_fg)
                                .child("Add Source"),
                        ),
                ),
        );

    let mut cards = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(header_actions);

    if sources.is_empty() {
        cards = cards.child(
            div()
                .w_full()
                .py(px(20.0))
                .px(px(16.0))
                .rounded(px(10.0))
                .bg(Palette::alpha(pal.fg, 0.03))
                .border_1()
                .border_color(Palette::alpha(pal.border, 0.6))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(FS_META))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(pal.fg)
                        .child("No sources yet"),
                )
                .child(div().text_size(px(FS_EYEBROW)).text_color(pal.muted).child(
                    "Click \"Add Source\" above to attach a local folder or connect Navidrome.",
                )),
        );
    } else {
        for src in sources {
            let open_e = entity.clone();
            let scan_e = entity.clone();
            let server_scan_e = entity.clone();
            let edit_e = entity.clone();
            let rm_e = entity.clone();
            let sid_scan = src.id.clone();
            let sid_server_scan = src.id.clone();
            let sid_edit = src.id.clone();
            let sid_rm = src.id.clone();
            let is_subsonic = src.is_subsonic();
            let is_server_scanning = app.scanning_remote_sources.contains(&src.id);
            let icon = if is_subsonic {
                Icon::Server
            } else {
                Icon::Folder
            };
            let track_word = if src.track_count == 1 {
                "track"
            } else {
                "tracks"
            };
            let subtitle = format!("{} · {} {track_word}", src.subtitle(), src.track_count);
            let sync_label = if is_subsonic { "Sync" } else { "Rescan" };
            let sync_toast = if is_subsonic {
                format!("Syncing {}…", src.name)
            } else {
                format!("Rescanning {}…", src.name)
            };

            cards = cards.child(
                div()
                    .w_full()
                    .p(px(14.0))
                    .rounded(px(10.0))
                    .bg(Palette::alpha(pal.fg, 0.03))
                    .border_1()
                    .border_color(Palette::alpha(pal.border, 0.7))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .id(format!("source-hdr-{}", src.id))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                open_e.update(cx, |a, cx| {
                                    a.navigate(Route::Library, cx);
                                });
                            })
                            .child(
                                div()
                                    .w(px(36.0))
                                    .h(px(36.0))
                                    .flex_shrink_0()
                                    .rounded(px(9.0))
                                    .bg(Palette::alpha(pal.primary, 0.12))
                                    .border_1()
                                    .border_color(Palette::alpha(pal.primary, 0.25))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(render_icon(icon, 17.0, pal.primary)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .truncate()
                                                    .text_size(px(FS_BODY))
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(pal.fg)
                                                    .child(src.name.clone()),
                                            )
                                            .child(
                                                div()
                                                    .px(px(7.0))
                                                    .py(px(2.0))
                                                    .rounded(px(999.0))
                                                    .bg(Palette::alpha(pal.fg, 0.08))
                                                    .text_size(px(FS_EYEBROW))
                                                    .font_weight(gpui::FontWeight::MEDIUM)
                                                    .text_color(pal.muted)
                                                    .child(src.kind_label()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(FS_EYEBROW))
                                            .text_color(pal.muted)
                                            .child(subtitle),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(pill_btn(
                                format!("source-sync-{}", src.id),
                                sync_label,
                                false,
                                pal,
                                move |_, cx| {
                                    let toast_msg = sync_toast.clone();
                                    scan_e.update(cx, |a, cx| {
                                        let _ = a.scanner.cmd_tx.send(
                                            crate::library::ScannerCmd::ScanSource {
                                                source_id: sid_scan.clone(),
                                                incremental: false,
                                            },
                                        );
                                        a.toast(toast_msg);
                                        cx.notify();
                                    });
                                },
                            ))
                            .when(is_subsonic, |d| {
                                d.child(pill_btn(
                                    format!("source-srv-scan-{}", src.id),
                                    if is_server_scanning {
                                        "Scanning…"
                                    } else {
                                        "Scan Server"
                                    },
                                    is_server_scanning,
                                    pal,
                                    move |_, cx| {
                                        server_scan_e.update(cx, |a, cx| {
                                            a.trigger_subsonic_server_scan(&sid_server_scan, cx);
                                        });
                                    },
                                ))
                                .child(pill_btn(
                                    format!("source-edit-{}", src.id),
                                    "Edit",
                                    false,
                                    pal,
                                    move |_, cx| {
                                        edit_e.update(cx, |a, cx| {
                                            a.open_edit_subsonic_modal(&sid_edit, cx);
                                        });
                                    },
                                ))
                            })
                            .child(pill_btn(
                                format!("source-rm-{}", src.id),
                                "Remove",
                                false,
                                pal,
                                move |_, cx| {
                                    rm_e.update(cx, |a, cx| a.remove_source(&sid_rm, cx));
                                },
                            )),
                    ),
            );
        }
    }

    cards
}

fn render_playlist_detail(
    app: &mut MusyncApp,
    pal: Palette,
    id: &str,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let Some(pl) = app.find_playlist(id) else {
        return empty_state("Playlist not found", "It may have been deleted.", pal)
            .into_any_element();
    };
    let all_tracks = app.playlist_tracks(id);
    let total_dur: f64 = all_tracks.iter().map(|t| t.duration.max(0.0)).sum();
    let tracks = app.current_visible_tracks();
    let thumbs = app.playlist_covers(&pl);
    let mosaic_dim = if app.viewport_w < 540.0 {
        76.0
    } else if app.viewport_w < 860.0 {
        108.0
    } else {
        140.0
    };
    let mosaic = render_cover_mosaic(thumbs, mosaic_dim, 12.0, 40.0, pal);

    let entity = cx.entity().clone();
    let play_e = entity.clone();
    let shuf_e = entity.clone();
    let ren_e = entity.clone();
    let pin_e = entity.clone();
    let del_e = entity.clone();
    let flt_focus_e = entity.clone();
    let flt_clear_e = entity;
    let tracks_play = all_tracks.clone();
    let tracks_shuf = all_tracks.clone();
    let href = format!("/playlist/{id}");
    let is_pinned = app.pinned.iter().any(|p| p.href == href);
    let pid_ren = pl.id.clone();
    let pid_del = pl.id.clone();
    let pl_source = PlaybackSource::Playlist(pl.id.clone());
    let pl_source_shuf = pl_source.clone();
    let is_playing_pl = app.is_source_playing(&pl_source);
    let play_label = if is_playing_pl {
        "Pause"
    } else if app.is_source_active(&pl_source) {
        "Resume"
    } else {
        "Play All"
    };
    let pl_name = pl.name.clone();
    let eyebrow = match &pl.origin {
        PlaylistOrigin::App => "PLAYLIST".to_string(),
        PlaylistOrigin::LocalFile { source_name, .. } => {
            format!("LOCAL M3U8 · {}", source_name.to_uppercase())
        }
        PlaylistOrigin::Subsonic { source_name, .. } => {
            format!("OPENSUBSONIC · {}", source_name.to_uppercase())
        }
    };
    let track_word = if all_tracks.len() == 1 {
        "track"
    } else {
        "tracks"
    };
    let stats_line = if !pl.description.trim().is_empty() && pl.description != "Local playlist" {
        format!(
            "{} · {} {track_word} · {}",
            pl.description,
            all_tracks.len(),
            format_time(total_dur)
        )
    } else {
        format!(
            "{} {track_word} · {}",
            all_tracks.len(),
            format_time(total_dur)
        )
    };
    let sel_bar = render_selection_bar(app, pal, cx);

    let filter_box = div()
        .id("pl-filter-box")
        .flex_1()
        .min_w(px(140.0))
        .max_w(px(220.0))
        .h(px(34.0))
        .px(px(10.0))
        .rounded(px(8.0))
        .bg(pal.bg)
        .border_1()
        .border_color(if app.playlist_filter_focused {
            pal.primary
        } else {
            pal.border
        })
        .flex()
        .items_center()
        .gap(px(6.0))
        .cursor_text()
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            cx.stop_propagation();
            flt_focus_e.update(cx, |a, cx| {
                a.focus_playlist_filter(cx);
            });
        })
        .child(render_icon(Icon::Search, 13.0, pal.muted))
        .child(render_input_text(
            &app.playlist_filter_query,
            "Filter in playlist…",
            app.playlist_filter_input,
            app.playlist_filter_focused,
            FS_EYEBROW,
            pal,
        ))
        .when(!app.playlist_filter_query.is_empty(), |d| {
            d.child(icon_btn(
                "pl-filter-clear",
                Icon::X,
                false,
                pal,
                20.0,
                12.0,
                move |_, cx| {
                    cx.stop_propagation();
                    flt_clear_e.update(cx, |a, cx| {
                        a.playlist_filter_query.clear();
                        a.playlist_filter_input.reset();
                        a.playlist_filter_undo.clear();
                        a.active_index = 0;
                        a.selected_ids.clear();
                        cx.notify();
                    });
                },
            ))
        });

    div()
        .size_full()
        .px(px(28.0))
        .pt(px(20.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .w_full()
                .p(px(18.0))
                .rounded(px(12.0))
                .bg(Palette::alpha(pal.primary, 0.06))
                .border_1()
                .border_color(Palette::alpha(pal.border, 0.65))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_end()
                        .gap(px(18.0))
                        .child(mosaic)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(pal.muted)
                                        .truncate()
                                        .child(eyebrow),
                                )
                                .child(
                                    div()
                                        .text_size(px(FS_TITLE))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(pal.fg)
                                        .truncate()
                                        .child(pl.name),
                                )
                                .child(
                                    div()
                                        .text_size(px(FS_META))
                                        .text_color(pal.muted)
                                        .truncate()
                                        .child(stats_line),
                                ),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .id("pl-play")
                                        .w(px(38.0))
                                        .h(px(38.0))
                                        .flex_shrink_0()
                                        .rounded(px(19.0))
                                        .bg(pal.primary)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .when(!is_playing_pl, |d| d.pl(px(2.0)))
                                        .cursor_pointer()
                                        .hover(|s| s.opacity(0.88))
                                        .tooltip_show_delay(Duration::from_millis(240))
                                        .tooltip(make_tooltip(play_label, None, pal))
                                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                            play_e.update(cx, |a, cx| {
                                                a.toggle_or_play_source(
                                                    pl_source.clone(),
                                                    tracks_play.clone(),
                                                    cx,
                                                );
                                            });
                                        })
                                        .child(render_icon(
                                            if is_playing_pl {
                                                Icon::PauseFilled
                                            } else {
                                                Icon::PlayFilled
                                            },
                                            16.0,
                                            pal.primary_fg,
                                        )),
                                )
                                .child(icon_btn_tip(
                                    "pl-shuffle",
                                    Icon::Shuffle,
                                    false,
                                    pal,
                                    34.0,
                                    16.0,
                                    "Shuffle",
                                    None,
                                    move |_, cx| {
                                        shuf_e.update(cx, |a, cx| {
                                            a.shuffle_play_source(
                                                pl_source_shuf.clone(),
                                                tracks_shuf.clone(),
                                                cx,
                                            );
                                        });
                                    },
                                ))
                                .child(icon_btn_tip(
                                    "pl-pin",
                                    Icon::Pin,
                                    is_pinned,
                                    pal,
                                    34.0,
                                    16.0,
                                    if is_pinned { "Unpin" } else { "Pin" },
                                    None,
                                    move |_, cx| {
                                        pin_e.update(cx, |a, cx| {
                                            a.toggle_pin(pl_name.clone(), href.clone(), cx)
                                        });
                                    },
                                ))
                                .child(icon_btn_tip(
                                    "pl-rename",
                                    Icon::Pencil,
                                    false,
                                    pal,
                                    34.0,
                                    15.0,
                                    "Rename",
                                    None,
                                    move |_, cx| {
                                        ren_e.update(cx, |a, cx| {
                                            a.open_rename_playlist(&pid_ren, cx)
                                        });
                                    },
                                ))
                                .child(icon_btn_tip(
                                    "pl-del",
                                    Icon::Trash,
                                    false,
                                    pal,
                                    34.0,
                                    15.0,
                                    "Delete",
                                    None,
                                    move |_, cx| {
                                        del_e.update(cx, |a, cx| a.delete_playlist(&pid_del, cx));
                                    },
                                )),
                        )
                        .child(filter_box),
                ),
        )
        .when_some(sel_bar, |d, b| d.child(b))
        .child(div().flex_1().min_h_0().child(if tracks.is_empty() {
            if app.playlist_filter_query.trim().is_empty() {
                empty_state(
                    "Playlist is empty",
                    "Drag tracks onto this playlist in the sidebar or use + to add songs.",
                    pal,
                )
            } else {
                empty_state(
                    "No matching tracks in playlist",
                    "Try a different filter.",
                    pal,
                )
            }
            .into_any_element()
        } else {
            render_virtual_track_list(app, pal, tracks, cx)
        }))
        .into_any_element()
}

fn render_album_detail(
    app: &mut MusyncApp,
    pal: Palette,
    id: &str,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let Some(&idx) = app.library.album_by_id.get(id) else {
        return empty_state("Album not found", "", pal).into_any_element();
    };
    let alb = app.library.albums[idx].clone();
    let cover = app.covers.get_full(
        alb.cover_track_id.as_deref(),
        alb.sibling_cover_path.as_deref(),
    );
    let tracks = app.current_visible_tracks();
    let entity = cx.entity().clone();
    let tracks_play = alb.tracks.clone();
    let alb_source = PlaybackSource::Album(alb.id.clone());
    let alb_play_label = if app.is_source_playing(&alb_source) {
        "Pause"
    } else if app.is_source_active(&alb_source) {
        "Resume"
    } else {
        "Play Album"
    };
    let sel_bar = render_selection_bar(app, pal, cx);

    div()
        .size_full()
        .px(px(28.0))
        .pt(px(22.0))
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(20.0))
                .child(cover_tile(cover, 148.0, 12.0, pal))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(page_header(
                            alb.title,
                            format!(
                                "{} · {} tracks · {}",
                                alb.artist,
                                alb.tracks.len(),
                                format_time(alb.duration)
                            ),
                            pal,
                        ))
                        .child(div().flex().child(pill_btn(
                            "alb-play",
                            alb_play_label,
                            true,
                            pal,
                            move |_, cx| {
                                entity.update(cx, |a, cx| {
                                    a.toggle_or_play_source(
                                        alb_source.clone(),
                                        tracks_play.clone(),
                                        cx,
                                    );
                                });
                            },
                        ))),
                ),
        )
        .when_some(sel_bar, |d, b| d.child(b))
        .child(div().flex_1().min_h_0().child(if tracks.is_empty() {
            empty_state("No matching tracks", "Try a different search query.", pal)
                .into_any_element()
        } else {
            render_virtual_track_list(app, pal, tracks, cx)
        }))
        .into_any_element()
}

fn render_artist_detail(
    app: &mut MusyncApp,
    pal: Palette,
    id: &str,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let Some(&idx) = app.library.artist_by_id.get(id) else {
        return empty_state("Artist not found", "", pal).into_any_element();
    };
    let art = app.library.artists[idx].clone();
    let tracks = app.current_visible_tracks();
    let entity = cx.entity().clone();
    let tracks_play = art.tracks.clone();
    let art_source = PlaybackSource::Artist(art.id.clone());
    let art_play_label = if app.is_source_playing(&art_source) {
        "Pause"
    } else if app.is_source_active(&art_source) {
        "Resume"
    } else {
        "Play Artist"
    };
    let sel_bar = render_selection_bar(app, pal, cx);

    div()
        .size_full()
        .px(px(28.0))
        .pt(px(22.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(page_header(
                    art.name,
                    format!("{} albums · {} tracks", art.albums.len(), art.tracks.len()),
                    pal,
                ))
                .child(pill_btn(
                    "art-play",
                    art_play_label,
                    true,
                    pal,
                    move |_, cx| {
                        entity.update(cx, |a, cx| {
                            a.toggle_or_play_source(art_source.clone(), tracks_play.clone(), cx);
                        });
                    },
                )),
        )
        .when_some(sel_bar, |d, b| d.child(b))
        .child(div().flex_1().min_h_0().child(if tracks.is_empty() {
            empty_state("No matching tracks", "Try a different search query.", pal)
                .into_any_element()
        } else {
            render_virtual_track_list(app, pal, tracks, cx)
        }))
        .into_any_element()
}

fn settings_row(
    title: impl Into<gpui::SharedString>,
    desc: impl Into<gpui::SharedString>,
    pal: Palette,
    control: impl IntoElement,
) -> gpui::Div {
    div()
        .w_full()
        .py(px(12.0))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .border_b_1()
        .border_color(Palette::alpha(pal.border, 0.55))
        .child(
            div()
                .flex_1()
                .min_w(px(180.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(FS_BODY))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(pal.fg)
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_size(px(FS_EYEBROW))
                        .text_color(pal.muted)
                        .child(desc.into()),
                ),
        )
        .child(control)
}

fn settings_card(title: &str, pal: Palette, body: impl IntoElement) -> gpui::Div {
    div()
        .w_full()
        .max_w(px(760.0))
        .p(px(20.0))
        .rounded(px(14.0))
        .bg(pal.card)
        .border_1()
        .border_color(pal.border)
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .mb(px(6.0))
                .text_size(px(FS_SECTION))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(pal.fg)
                .child(title.to_string()),
        )
        .child(body)
}

fn render_settings(app: &MusyncApp, pal: Palette, cx: &mut Context<MusyncApp>) -> AnyElement {
    let entity = cx.entity().clone();

    // Theme selector
    let mut theme_btns = div().flex().flex_wrap().gap(px(6.0));
    for t in AppTheme::ALL {
        let e = entity.clone();
        theme_btns = theme_btns.child(pill_btn(
            format!("th-{}", t.label()),
            t.label(),
            app.settings.theme == t,
            pal,
            move |_, cx| {
                e.update(cx, |a, cx| a.set_theme(t, cx));
            },
        ));
    }

    // Font selector (Inter and Monospace ONLY per user request)
    let mut font_btns = div().flex().gap(px(6.0));
    for f in AppFont::ALL {
        let e = entity.clone();
        font_btns = font_btns.child(pill_btn(
            format!("fn-{}", f.label()),
            f.label(),
            app.settings.font == f,
            pal,
            move |_, cx| {
                e.update(cx, |a, cx| a.set_font(f, cx));
            },
        ));
    }

    let dyn_e = entity.clone();
    let appearance = div()
        .flex()
        .flex_col()
        .child(settings_row(
            "Theme",
            "Color scheme for the player",
            pal,
            theme_btns,
        ))
        .child(settings_row("Font", "Inter or Monospace", pal, font_btns))
        .child(settings_row(
            "Dynamic Accent Color",
            "Extract accent color from cover art",
            pal,
            toggle_switch("st-dyn", app.settings.dynamic_color, pal, move |_, cx| {
                dyn_e.update(cx, |a, cx| {
                    a.mutate_settings(
                        "Dynamic accent color",
                        None,
                        |s| s.dynamic_color = !s.dynamic_color,
                        cx,
                    );
                });
            }),
        ));

    // ReplayGain modes
    let mut rg_btns = div().flex().gap(px(6.0));
    for m in ReplayGainMode::ALL {
        let e = entity.clone();
        rg_btns = rg_btns.child(pill_btn(
            format!("rg-{}", m.label()),
            m.label(),
            app.settings.replay_gain_mode == m,
            pal,
            move |_, cx| {
                e.update(cx, |a, cx| a.set_rg_mode(m, cx));
            },
        ));
    }

    let preamp_e = entity.clone();
    let spd_e = entity.clone();
    let exp_e = entity.clone();
    let mono_e = entity.clone();
    let eq_e = entity.clone();
    let autoeq_e = entity.clone();
    let cf_e = entity.clone();
    let reset_eq_e = entity.clone();

    let mut sleep_btns = div().flex().gap(px(6.0));
    for (lbl, mins) in [
        ("Off", None),
        ("15m", Some(15)),
        ("30m", Some(30)),
        ("60m", Some(60)),
    ] {
        let e = entity.clone();
        sleep_btns = sleep_btns.child(pill_btn(
            format!("slp-{lbl}"),
            lbl,
            false,
            pal,
            move |_, cx| {
                e.update(cx, |a, cx| a.set_sleep_timer(mins, cx));
            },
        ));
    }

    let autoplay_e = entity.clone();
    let audio_body = div()
        .flex()
        .flex_col()
        .child(settings_row(
            "Autoplay Similar Songs",
            "Automatically play a similar song when the queue ends outside playlists",
            pal,
            toggle_switch(
                "st-autoplay",
                app.settings.autoplay_similar,
                pal,
                move |_, cx| {
                    autoplay_e.update(cx, |a, cx| a.toggle_autoplay_similar(cx));
                },
            ),
        ))
        .child(settings_row(
            "ReplayGain",
            "Normalize loudness from tags",
            pal,
            rg_btns,
        ))
        .child(settings_row(
            "ReplayGain Preamp (dB)",
            format!("{:+.1} dB", app.settings.replay_gain_preamp_db),
            pal,
            div().w(px(180.0)).child(seek_bar(
                "st-preamp",
                (app.settings.replay_gain_preamp_db + 12.0) / 24.0,
                pal,
                20.0,
                move |rel, _, cx| {
                    preamp_e.update(cx, |a, cx| {
                        let val = (rel * 24.0 - 12.0).round();
                        a.mutate_settings(
                            "ReplayGain preamp",
                            Some(SettingCoalesceKey::ReplayGainPreamp),
                            |s| s.replay_gain_preamp_db = val,
                            cx,
                        );
                    });
                },
            )),
        ))
        .child(settings_row(
            "Playback Speed",
            format!("{:.2}x (0.25x to 3.0x)", app.settings.speed),
            pal,
            div().w(px(180.0)).child(seek_bar(
                "st-speed",
                (app.settings.speed - 0.25) / 2.75,
                pal,
                20.0,
                move |rel, _, cx| {
                    spd_e.update(cx, |a, cx| {
                        let val = ((0.25 + rel * 2.75) * 20.0).round() / 20.0;
                        a.mutate_settings(
                            "Playback speed",
                            Some(SettingCoalesceKey::PlaybackSpeed),
                            |s| s.speed = val,
                            cx,
                        );
                    });
                },
            )),
        ))
        .child(settings_row(
            "Exponential Volume",
            "More natural volume curve",
            pal,
            toggle_switch(
                "st-exp",
                app.settings.exponential_volume,
                pal,
                move |_, cx| {
                    exp_e.update(cx, |a, cx| {
                        a.mutate_settings(
                            "Exponential volume",
                            None,
                            |s| s.exponential_volume = !s.exponential_volume,
                            cx,
                        );
                    });
                },
            ),
        ))
        .child(settings_row(
            "Mono Audio",
            "Sum stereo channels to mono",
            pal,
            toggle_switch("st-mono", app.settings.mono, pal, move |_, cx| {
                mono_e.update(cx, |a, cx| {
                    a.mutate_settings("Mono audio", None, |s| s.mono = !s.mono, cx);
                });
            }),
        ))
        .child(settings_row(
            "Sleep Timer",
            "Pause playback automatically",
            pal,
            sleep_btns,
        ));

    // EQ bands
    let mut eq_bands = div().flex().flex_col().gap(px(4.0)).mt(px(8.0));
    for (i, &default_freq) in EQ_FREQS.iter().enumerate() {
        let freq = app
            .settings
            .eq_freqs
            .get(i)
            .copied()
            .unwrap_or(default_freq);
        let gain = app.settings.eq_gains.get(i).copied().unwrap_or(0.0);
        let e_down = entity.clone();
        let e_bar = entity.clone();
        let e_up = entity.clone();
        let lbl = if freq >= 1000.0 {
            format!("{:.0} kHz", freq / 1000.0)
        } else {
            format!("{:.0} Hz", freq)
        };
        let eq_lbl_dn = format!("EQ {lbl}");
        let eq_lbl_bar = format!("EQ {lbl}");
        let eq_lbl_up = format!("EQ {lbl}");
        eq_bands = eq_bands.child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .w(px(64.0))
                        .text_size(px(FS_EYEBROW))
                        .text_color(pal.muted)
                        .child(lbl),
                )
                .child(icon_btn(
                    format!("eq-dn-{i}"),
                    Icon::Minus,
                    false,
                    pal,
                    24.0,
                    13.0,
                    move |_, cx| {
                        let label = eq_lbl_dn.clone();
                        e_down.update(cx, |a, cx| {
                            a.mutate_settings(
                                label,
                                Some(SettingCoalesceKey::EqBand(i)),
                                |s| {
                                    if let Some(g) = s.eq_gains.get_mut(i) {
                                        *g = (*g - 1.0).clamp(-12.0, 12.0);
                                    }
                                },
                                cx,
                            );
                        });
                    },
                ))
                .child(div().flex_1().child(seek_bar(
                    format!("eq-bar-{i}"),
                    (gain + 12.0) / 24.0,
                    pal,
                    16.0,
                    move |rel, _, cx| {
                        let label = eq_lbl_bar.clone();
                        e_bar.update(cx, |a, cx| {
                            let val = ((rel * 24.0 - 12.0) * 2.0).round() / 2.0;
                            a.mutate_settings(
                                label,
                                Some(SettingCoalesceKey::EqBand(i)),
                                |s| {
                                    if let Some(g) = s.eq_gains.get_mut(i) {
                                        *g = val;
                                    }
                                },
                                cx,
                            );
                        });
                    },
                )))
                .child(icon_btn(
                    format!("eq-up-{i}"),
                    Icon::Plus,
                    false,
                    pal,
                    24.0,
                    13.0,
                    move |_, cx| {
                        let label = eq_lbl_up.clone();
                        e_up.update(cx, |a, cx| {
                            a.mutate_settings(
                                label,
                                Some(SettingCoalesceKey::EqBand(i)),
                                |s| {
                                    if let Some(g) = s.eq_gains.get_mut(i) {
                                        *g = (*g + 1.0).clamp(-12.0, 12.0);
                                    }
                                },
                                cx,
                            );
                        });
                    },
                ))
                .child(
                    div()
                        .w(px(50.0))
                        .text_right()
                        .text_size(px(FS_EYEBROW))
                        .text_color(pal.muted)
                        .child(format!("{:+.1} dB", gain)),
                ),
        );
    }

    let dsp_body = div()
        .flex()
        .flex_col()
        .child(settings_row(
            "Parametric EQ",
            "10-band biquad equalizer",
            pal,
            toggle_switch("st-eq", app.settings.eq_enabled, pal, move |_, cx| {
                eq_e.update(cx, |a, cx| {
                    a.mutate_settings("Parametric EQ", None, |s| s.eq_enabled = !s.eq_enabled, cx);
                });
            }),
        ))
        .child(settings_row(
            "AutoEq Profile",
            "Import .txt or .csv headphone curve",
            pal,
            div()
                .flex()
                .gap(px(8.0))
                .child(pill_btn(
                    "st-autoeq",
                    "Import…",
                    false,
                    pal,
                    move |_, cx| {
                        autoeq_e.update(cx, |a, cx| a.import_autoeq_dialog(cx));
                    },
                ))
                .child(pill_btn(
                    "st-eq-reset",
                    "Reset",
                    false,
                    pal,
                    move |_, cx| {
                        reset_eq_e.update(cx, |a, cx| a.reset_eq(cx));
                    },
                )),
        ))
        .child(settings_row(
            "Headphone Crossfeed",
            "Bauer bs2b stereo blending",
            pal,
            toggle_switch(
                "st-cf",
                app.settings.crossfeed_enabled,
                pal,
                move |_, cx| {
                    cf_e.update(cx, |a, cx| {
                        a.mutate_settings(
                            "Headphone crossfeed",
                            None,
                            |s| s.crossfeed_enabled = !s.crossfeed_enabled,
                            cx,
                        );
                    });
                },
            ),
        ))
        .child(eq_bands);

    let clear_cache_e = entity.clone();
    let mut cache_btns = div().flex().flex_wrap().items_center().gap(px(6.0));
    for (lbl, mb) in [
        ("Off", 0u64),
        ("256 MB", 256),
        ("512 MB", 512),
        ("1 GB", 1024),
        ("2 GB", 2048),
    ] {
        let e = entity.clone();
        cache_btns = cache_btns.child(pill_btn(
            format!("st-cache-{mb}"),
            lbl,
            app.settings.stream_cache_max_mb == mb,
            pal,
            move |_, cx| {
                e.update(cx, |a, cx| a.set_stream_cache_max_mb(mb, cx));
            },
        ));
    }
    cache_btns = cache_btns.child(pill_btn(
        "st-cache-clear",
        "Clear",
        false,
        pal,
        move |_, cx| {
            clear_cache_e.update(cx, |a, cx| a.clear_stream_cache_action(cx));
        },
    ));

    let streaming_body = div().flex().flex_col().child(settings_row(
        "Stream Cache",
        format!(
            "{} cached on disk for instant seeking & replay",
            format_bytes(app.stream_cache_bytes)
        ),
        pal,
        cache_btns,
    ));

    let dc_rpc_e = entity.clone();
    let dc_cfg_e = entity.clone();
    let dc_bot_e = entity.clone();
    let dc_cmds_e = entity.clone();
    let dc_auto_e = entity.clone();
    let dc_edit_e = entity.clone();

    let bot_status_label = match &app.discord_ui.status {
        DiscordBotStatus::Offline => {
            if app.settings.discord.bot_token.trim().is_empty() {
                "Opt-in · Set your bot token via Configure".to_string()
            } else {
                "Offline · Zero network calls while disabled".to_string()
            }
        }
        DiscordBotStatus::Connecting => "Connecting to Discord gateway…".to_string(),
        DiscordBotStatus::Connected { username, .. } => {
            format!("Online as {username} · Click Discord icon in player bar to join voice")
        }
        DiscordBotStatus::Error(err) => format!("Error: {err}"),
    };

    let mut dc_out_btns = div().flex().flex_wrap().gap(px(6.0));
    for m in DiscordOutputMode::ALL {
        let e = entity.clone();
        dc_out_btns = dc_out_btns.child(pill_btn(
            format!("dc-out-{}", m.label()),
            m.label(),
            app.settings.discord.output_mode == m,
            pal,
            move |_, cx| {
                e.update(cx, |a, cx| a.set_discord_output_mode(m, cx));
            },
        ));
    }

    let mut dc_slash_btns = div().flex().flex_wrap().gap(px(6.0));
    for m in SlashAccessMode::ALL {
        let e = entity.clone();
        dc_slash_btns = dc_slash_btns.child(pill_btn(
            format!("dc-slash-{}", m.label()),
            m.label(),
            app.settings.discord.slash_access == m,
            pal,
            move |_, cx| {
                e.update(cx, |a, cx| a.set_discord_slash_access(m, cx));
            },
        ));
    }

    let mut dc_np_btns = div().flex().flex_wrap().gap(px(6.0));
    for m in NowPlayingPostMode::ALL {
        let e = entity.clone();
        dc_np_btns = dc_np_btns.child(pill_btn(
            format!("dc-np-{}", m.label()),
            m.label(),
            app.settings.discord.now_playing_mode == m,
            pal,
            move |_, cx| {
                e.update(cx, |a, cx| a.set_discord_now_playing_mode(m, cx));
            },
        ));
    }

    let mut discord_body = div()
        .flex()
        .flex_col()
        .child(settings_row(
            "Discord Rich Presence",
            "Show \"Listening to…\" on your profile via local Discord app",
            pal,
            toggle_switch(
                "dc-rpc",
                app.settings.discord.rpc_enabled,
                pal,
                move |_, cx| {
                    dc_rpc_e.update(cx, |a, cx| {
                        let next = !a.settings.discord.rpc_enabled;
                        a.set_discord_rpc_enabled(next, cx);
                    });
                },
            ),
        ))
        .child(settings_row(
            "Discord Voice Bot",
            bot_status_label,
            pal,
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(pill_btn(
                    "dc-configure",
                    "Configure…",
                    false,
                    pal,
                    move |_, cx| {
                        dc_cfg_e.update(cx, |a, cx| a.open_discord_config_modal(cx));
                    },
                ))
                .child(toggle_switch(
                    "dc-bot",
                    app.settings.discord.bot_enabled,
                    pal,
                    move |_, cx| {
                        dc_bot_e.update(cx, |a, cx| {
                            let next = !a.settings.discord.bot_enabled;
                            a.set_discord_bot_enabled(next, cx);
                        });
                    },
                )),
        ))
        .child(settings_row(
            "Voice Audio Output",
            "Route playback to Discord only or both speakers",
            pal,
            dc_out_btns,
        ))
        .child(settings_row(
            "Commands",
            "Allow Discord users to control playback with /commands",
            pal,
            toggle_switch(
                "dc-cmds-enabled",
                app.settings.discord.slash_commands_enabled,
                pal,
                move |_, cx| {
                    dc_cmds_e.update(cx, |a, cx| {
                        let next = !a.settings.discord.slash_commands_enabled;
                        a.set_discord_slash_commands_enabled(next, cx);
                    });
                },
            ),
        ))
        .child(settings_row(
            "Command Access",
            "Who can run /play, /skip, /pause in Discord",
            pal,
            dc_slash_btns,
        ))
        .child(settings_row(
            "Auto-Leave Empty Channel",
            "Disconnect when no listeners remain in voice",
            pal,
            toggle_switch(
                "dc-autoleave",
                app.settings.discord.auto_leave_empty,
                pal,
                move |_, cx| {
                    dc_auto_e.update(cx, |a, cx| {
                        let next = !a.settings.discord.auto_leave_empty;
                        a.set_discord_auto_leave(next, cx);
                    });
                },
            ),
        ))
        .child(settings_row(
            "Now Playing Posts",
            "Auto-post rich track embeds to a channel or Webhook",
            pal,
            dc_np_btns,
        ));

    if app.settings.discord.now_playing_mode == NowPlayingPostMode::BotChannel {
        let text_guilds: Vec<_> = app
            .discord_ui
            .guilds
            .iter()
            .filter(|g| !g.text_channels.is_empty())
            .collect();
        let multi_text_guilds = text_guilds.len() > 1;
        let mut ch_groups = div().flex().flex_col().gap(px(8.0));

        if text_guilds.is_empty() {
            ch_groups = ch_groups.child(
                div()
                    .text_size(px(FS_EYEBROW))
                    .text_color(pal.muted)
                    .child("Connect the bot to load text channels"),
            );
        } else {
            for g in &text_guilds {
                let mut ch_btns = div().flex().flex_wrap().gap(px(6.0));
                for ch in &g.text_channels {
                    let ch_id = ch.id;
                    let selected = app.settings.discord.now_playing_channel_id == Some(ch_id);
                    let e = entity.clone();
                    ch_btns = ch_btns.child(pill_btn(
                        format!("dc-np-ch-{ch_id}"),
                        format!("#{}", ch.name),
                        selected,
                        pal,
                        move |_, cx| {
                            let next = if selected { None } else { Some(ch_id) };
                            e.update(cx, |a, cx| a.set_discord_now_playing_channel(next, cx));
                        },
                    ));
                }
                if multi_text_guilds {
                    ch_groups = ch_groups.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(FS_EYEBROW))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(pal.muted)
                                    .child(g.name.clone()),
                            )
                            .child(ch_btns),
                    );
                } else {
                    ch_groups = ch_groups.child(ch_btns);
                }
            }
        }
        discord_body = discord_body
            .child(settings_row(
                "Now Playing Channel",
                "Target text channel for bot updates (click again to clear)",
                pal,
                ch_groups,
            ))
            .child(settings_row(
                "Update Single Message",
                "Edit the last Now Playing message instead of spamming",
                pal,
                toggle_switch(
                    "dc-np-edit",
                    app.settings.discord.now_playing_edit_single,
                    pal,
                    move |_, cx| {
                        dc_edit_e.update(cx, |a, cx| {
                            let next = !a.settings.discord.now_playing_edit_single;
                            a.set_discord_now_playing_edit_single(next, cx);
                        });
                    },
                ),
            ));
    }

    let cast_recon_e = entity.clone();
    let cast_trans_e = entity.clone();
    let cast_cover_e = entity.clone();
    let cast_add_e = entity.clone();

    let mut cast_saved_box = div().flex().flex_wrap().gap(px(6.0));
    if app.settings.cast.manual_devices.is_empty() {
        cast_saved_box = cast_saved_box.child(
            div()
                .text_size(px(FS_EYEBROW))
                .text_color(pal.muted)
                .child("No saved manual devices"),
        );
    } else {
        for dev in &app.settings.cast.manual_devices {
            let rm_id = dev.id.clone();
            let e = entity.clone();
            cast_saved_box = cast_saved_box.child(pill_btn(
                format!("cast-rm-{}", dev.id),
                format!("{} ×", dev.name),
                false,
                pal,
                move |_, cx| {
                    let id_c = rm_id.clone();
                    e.update(cx, |a, cx| a.remove_saved_cast_device(&id_c, cx));
                },
            ));
        }
    }

    let cast_body = div()
        .flex()
        .flex_col()
        .child(settings_row(
            "Auto-Reconnect Last Device",
            "Reconnect to your last cast target on launch (off preserves zero startup LAN traffic)",
            pal,
            toggle_switch(
                "st-cast-recon",
                app.settings.cast.auto_reconnect,
                pal,
                move |_, cx| {
                    cast_recon_e.update(cx, |a, cx| {
                        let next = !a.settings.cast.auto_reconnect;
                        a.set_cast_auto_reconnect(next, cx);
                    });
                },
            ),
        ))
        .child(settings_row(
            "Transcode Unsupported Codecs",
            "Stream 16-bit WAV PCM via Symphonia for formats receivers reject (ALAC, APE, WV, AIFF)",
            pal,
            toggle_switch(
                "st-cast-trans",
                app.settings.cast.transcode_unsupported,
                pal,
                move |_, cx| {
                    cast_trans_e.update(cx, |a, cx| {
                        let next = !a.settings.cast.transcode_unsupported;
                        a.set_cast_transcode(next, cx);
                    });
                },
            ),
        ))
        .child(settings_row(
            "Share Album Art on LAN",
            "Serve cover artwork to Chromecast & DLNA receivers",
            pal,
            toggle_switch(
                "st-cast-cover",
                app.settings.cast.send_cover_art,
                pal,
                move |_, cx| {
                    cast_cover_e.update(cx, |a, cx| {
                        let next = !a.settings.cast.send_cover_art;
                        a.set_cast_send_cover(next, cx);
                    });
                },
            ),
        ))
        .child(settings_row(
            "Manual Cast Devices",
            "Click a saved device pill to remove it, or add an IP / description URL",
            pal,
            div()
                .flex()
                .flex_col()
                .items_end()
                .gap(px(6.0))
                .child(pill_btn(
                    "st-cast-add",
                    "Add Device…",
                    false,
                    pal,
                    move |_, cx| {
                        cast_add_e.update(cx, |a, cx| a.open_cast_manual_modal(cx));
                    },
                ))
                .child(cast_saved_box),
        ));

    let sources_body = render_sources_settings_body(app, pal, cx);
    let pad_x = if app.viewport_w < 700.0 { 16.0 } else { 28.0 };
    let scroll_e = cx.entity().clone();
    let content = div()
        .w_full()
        .px(px(pad_x))
        .py(px(22.0))
        .pb(px(32.0))
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .w_full()
                .max_w(px(760.0))
                .flex()
                .flex_col()
                .gap(px(18.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(page_header(
                            "Settings",
                            "All preferences stay local in SQLite",
                            pal,
                        ))
                        .child(
                            div()
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(999.0))
                                .bg(Palette::alpha(pal.fg, 0.07))
                                .border_1()
                                .border_color(Palette::alpha(pal.border, 0.7))
                                .text_size(px(FS_EYEBROW))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(pal.muted)
                                .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
                        ),
                )
                .child(settings_card("Music Sources", pal, sources_body))
                .child(settings_card("Appearance", pal, appearance))
                .child(settings_card("Audio & Playback", pal, audio_body))
                .child(settings_card("Streaming & Cache", pal, streaming_body))
                .child(settings_card("Equalizer & DSP", pal, dsp_body))
                .child(settings_card("Discord", pal, discord_body))
                .child(settings_card("Cast & Output", pal, cast_body)),
        );

    smooth_scroll_container(
        "settings-scroll",
        app.page_scroll.clone(),
        app.page_spring.overscroll_y(),
        content,
        move |ev, window, cx| {
            cx.stop_propagation();
            scroll_e.update(cx, |a, cx| {
                a.page_spring.on_wheel(&a.page_scroll, ev, window);
                cx.notify();
            });
        },
    )
}
