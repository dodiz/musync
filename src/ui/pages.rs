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
use crate::theme::{
    FS_BODY, FS_EYEBROW, FS_HEADING, FS_META, FS_SECTION, FS_TITLE, PANEL_W, Palette,
};
use crate::ui::icons::{Icon, render_icon};
use crate::ui::scroll::smooth_scroll_container;
use crate::ui::shell::render_input_text;
use crate::ui::sidebar::render_cover_mosaic;
use crate::ui::state::{
    FocusZone, LibraryTab, ModalState, MusyncApp, PlaybackSource, Route, SidePanel,
};
use crate::ui::undo::SettingCoalesceKey;
use crate::ui::widgets::{
    DragGhost, cover_tile, empty_state, icon_btn, icon_btn_tip, make_tooltip, pill_btn,
    playing_wave, primary_icon_btn_tip, seek_bar, toggle_switch,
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
        Route::Library => render_library(app, pal, cx),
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

fn render_library(app: &mut MusyncApp, pal: Palette, cx: &mut Context<MusyncApp>) -> AnyElement {
    let entity = cx.entity().clone();
    let track_count = app.library.tracks.len();
    let album_count = app.library.albums.len();
    let artist_count = app.library.artists.len();
    let source_count = app.library.sources.len();

    let mut tabs_row = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(4.0));
    for tab in LibraryTab::ALL {
        let active = app.library_tab == tab;
        let is_focused = active && app.focus_zone == FocusZone::Tabs;
        let label = match tab {
            LibraryTab::Tracks => format!("Tracks ({track_count})"),
            LibraryTab::Albums => format!("Albums ({album_count})"),
            LibraryTab::Artists => format!("Artists ({artist_count})"),
            LibraryTab::Sources => format!("Sources ({source_count})"),
        };
        let e = entity.clone();
        tabs_row = tabs_row.child(
            div()
                .p(px(2.0))
                .rounded(px(10.0))
                .border_2()
                .border_color(if is_focused {
                    Palette::alpha(pal.primary, 1.0)
                } else {
                    Palette::alpha(pal.primary, 0.0)
                })
                .child(
                    div()
                        .id(format!("lib-tab-{}", tab.label()))
                        .px(px(14.0))
                        .py(px(7.0))
                        .rounded(px(8.0))
                        .bg(if active {
                            Palette::alpha(pal.primary, 1.0)
                        } else {
                            Palette::alpha(pal.card, 1.0)
                        })
                        .border_1()
                        .border_color(if active {
                            Palette::alpha(pal.primary, 1.0)
                        } else {
                            Palette::alpha(pal.border, 1.0)
                        })
                        .text_size(px(FS_META))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(if active { pal.primary_fg } else { pal.muted })
                        .cursor_pointer()
                        .hover(move |s| {
                            if active {
                                s
                            } else {
                                s.bg(pal.card_hover).text_color(pal.fg)
                            }
                        })
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            e.update(cx, |a, cx| {
                                a.focus_zone = FocusZone::Tabs;
                                a.switch_library_tab(tab, cx);
                                cx.notify();
                            });
                        })
                        .child(label),
                ),
        );
    }

    let has_query = !app.search_query.trim().is_empty();
    let body = match app.library_tab {
        LibraryTab::Tracks => {
            let has_tracks = if has_query {
                !app.search_track_hits.is_empty()
            } else {
                !app.library.tracks.is_empty()
            };
            if !has_tracks {
                empty_state(
                    if has_query {
                        "No matching tracks"
                    } else {
                        "Your library is empty"
                    },
                    if has_query {
                        "Try another search query."
                    } else {
                        "Add a local folder or OpenSubsonic server in the Sources tab to start indexing."
                    },
                    pal,
                )
                .into_any_element()
            } else {
                let backing = if has_query {
                    TrackListBacking::LibraryHits(app.search_track_hits.clone())
                } else {
                    TrackListBacking::LibraryAll(app.library.tracks.len())
                };
                render_virtual_track_list_backing(app, pal, backing, cx)
            }
        }
        LibraryTab::Albums => {
            let indices = app.visible_album_indices();
            render_album_grid(app, pal, indices, cx)
        }
        LibraryTab::Artists => {
            let indices = app.visible_artist_indices();
            render_artist_grid(app, pal, indices, cx)
        }
        LibraryTab::Sources => render_sources(app, pal, cx),
    };

    let sel_bar = render_selection_bar(app, pal, cx);
    let add_source_e = entity;
    let show_add_source = app.library_tab == LibraryTab::Sources;

    div()
        .size_full()
        .px(px(28.0))
        .pt(px(14.0))
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .mt(px(10.0))
                .mb(px(14.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(tabs_row)
                .when(show_add_source, |d| {
                    d.child(primary_icon_btn_tip(
                        "lib-add-source",
                        Icon::Plus,
                        pal,
                        34.0,
                        17.0,
                        "Add Source",
                        None,
                        move |_, cx| {
                            cx.stop_propagation();
                            add_source_e.update(cx, |a, cx| {
                                if a.add_source_menu.is_some() {
                                    a.add_source_menu = None;
                                    cx.notify();
                                    return;
                                }
                                let side_w = if a.side_panel != SidePanel::None {
                                    PANEL_W + 8.0
                                } else {
                                    0.0
                                };
                                let x = (a.viewport_w - side_w - 266.0).max(16.0);
                                let y = 114.0;
                                a.open_add_source_menu(x, y, cx);
                            });
                        },
                    ))
                }),
        )
        .when_some(sel_bar, |d, bar| d.child(bar))
        .child(div().flex_1().min_h_0().w_full().child(body))
        .into_any_element()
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

enum TrackListBacking {
    LibraryAll(usize),
    LibraryHits(Vec<usize>),
    Owned(Vec<Track>),
}

impl TrackListBacking {
    fn len(&self) -> usize {
        match self {
            Self::LibraryAll(n) => *n,
            Self::LibraryHits(h) => h.len(),
            Self::Owned(v) => v.len(),
        }
    }
}

/// Virtualized track list with NO track numbers, matching user preference.
fn render_virtual_track_list(
    app: &mut MusyncApp,
    pal: Palette,
    tracks: Vec<Track>,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    render_virtual_track_list_backing(app, pal, TrackListBacking::Owned(tracks), cx)
}

fn render_virtual_track_list_backing(
    app: &mut MusyncApp,
    pal: Palette,
    backing: TrackListBacking,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let show_album = app.viewport_w >= 860.0;
    let entity = cx.entity().clone();
    let count = backing.len();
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
                let track_opt = match &backing {
                    TrackListBacking::LibraryAll(_) => a.library.tracks.get(i).cloned(),
                    TrackListBacking::LibraryHits(hits) => hits
                        .get(i)
                        .and_then(|&idx| a.library.tracks.get(idx).cloned()),
                    TrackListBacking::Owned(v) => v.get(i).cloned(),
                };
                if let Some(t) = track_opt {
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

#[derive(Clone, Copy)]
enum GridKind {
    Album,
    Artist,
}

#[derive(Clone)]
struct GridCardData {
    idx: usize,
    id: String,
    title: String,
    subtitle: String,
    cover: Option<std::sync::Arc<gpui::RenderImage>>,
}

fn render_virtual_grid(
    app: &mut MusyncApp,
    pal: Palette,
    indices: Vec<usize>,
    kind: GridKind,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    let entity = cx.entity().clone();
    if indices.is_empty() {
        let has_query = !app.search_query.trim().is_empty();
        let (empty_match, empty_all, empty_hint) = match kind {
            GridKind::Album => (
                "No matching albums",
                "No albums yet",
                "Add a local folder or OpenSubsonic server in Sources to index albums.",
            ),
            GridKind::Artist => (
                "No matching artists",
                "No artists yet",
                "Add a local folder or OpenSubsonic server in Sources to index artists.",
            ),
        };
        return empty_state(
            if has_query { empty_match } else { empty_all },
            if has_query {
                "Try another search query."
            } else {
                empty_hint
            },
            pal,
        )
        .into_any_element();
    }

    let cols = app.grid_columns().max(1);
    let row_count = indices.len().div_ceil(cols);
    let (list_id, row_h, card_h) = match kind {
        GridKind::Album => ("album-grid", 238.0, 222.0),
        GridKind::Artist => ("artist-grid", 232.0, 216.0),
    };
    let content_focused = app.focus_zone == FocusZone::Content;
    let active_idx = app.active_index;
    let scroll_handle = app.grid_scroll.clone();

    let list_el = uniform_list(list_id, row_count, move |range, _window, cx| {
        let vis_start = (range.start * cols).min(indices.len());
        let vis_end = (range.end * cols).min(indices.len());
        let mut items: Vec<Option<GridCardData>> =
            Vec::with_capacity(vis_end.saturating_sub(vis_start));
        entity.update(cx, |a, _| {
            for &idx in &indices[vis_start..vis_end] {
                let card = match kind {
                    GridKind::Album => a.library.albums.get(idx).map(|alb| {
                        let cover = a.covers.get_thumb(
                            alb.cover_track_id.as_deref(),
                            alb.sibling_cover_path.as_deref(),
                        );
                        GridCardData {
                            idx,
                            id: alb.id.clone(),
                            title: alb.title.clone(),
                            subtitle: alb.artist.clone(),
                            cover,
                        }
                    }),
                    GridKind::Artist => a.library.artists.get(idx).map(|art| {
                        let cover = a.covers.get_thumb(
                            art.cover_track_id.as_deref(),
                            art.sibling_cover_path.as_deref(),
                        );
                        GridCardData {
                            idx,
                            id: art.id.clone(),
                            title: art.name.clone(),
                            subtitle: format!("{} tracks", art.tracks.len()),
                            cover,
                        }
                    }),
                };
                items.push(card);
            }
        });

        range
            .map(|row_idx| {
                let row_start = row_idx * cols;
                let row_end = (row_start + cols).min(indices.len());
                let scroll_e = entity.clone();
                let mut row = div()
                    .id(format!("{list_id}-row-{row_idx}"))
                    .w_full()
                    .h(px(row_h))
                    .pb(px(16.0))
                    .flex()
                    .items_start()
                    .gap(px(16.0))
                    .on_scroll(move |ev, window, cx| {
                        cx.stop_propagation();
                        scroll_e.update(cx, |a, cx| {
                            let base = a.grid_scroll.0.borrow().base_handle.clone();
                            a.grid_spring.on_wheel(&base, ev, window);
                            cx.notify();
                        });
                    });

                for vis_idx in row_start..row_end {
                    let local_i = vis_idx - vis_start;
                    let Some(GridCardData {
                        idx,
                        id,
                        title,
                        subtitle,
                        cover,
                    }) = items[local_i].clone()
                    else {
                        continue;
                    };
                    let is_focused = content_focused && vis_idx == active_idx;
                    let e = entity.clone();
                    let is_artist = matches!(kind, GridKind::Artist);
                    let card_id = if is_artist {
                        format!("art-card-{idx}")
                    } else {
                        format!("alb-card-{idx}")
                    };
                    let cover_el = if is_artist {
                        cover_tile(cover, 136.0, 68.0, pal)
                    } else {
                        cover_tile(cover, 152.0, 8.0, pal)
                    };
                    let text_box = div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .when(is_artist, |d| d.items_center())
                        .child(
                            div()
                                .w_full()
                                .when(is_artist, |d| d.text_center())
                                .truncate()
                                .text_size(px(FS_META))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(pal.fg)
                                .child(title),
                        )
                        .child(
                            div()
                                .w_full()
                                .when(is_artist, |d| d.text_center())
                                .truncate()
                                .text_size(px(FS_EYEBROW))
                                .text_color(pal.muted)
                                .child(subtitle),
                        );

                    row = row.child(
                        div()
                            .id(card_id)
                            .w(px(176.0))
                            .h(px(card_h))
                            .flex_shrink_0()
                            .p(px(12.0))
                            .rounded(px(12.0))
                            .bg(if is_focused { pal.card_hover } else { pal.card })
                            .border_1()
                            .border_color(if is_focused {
                                Palette::alpha(pal.primary, 1.0)
                            } else {
                                Palette::alpha(pal.border, 0.7)
                            })
                            .flex()
                            .flex_col()
                            .when(is_artist, |d| d.items_center())
                            .gap(px(10.0))
                            .cursor_pointer()
                            .hover(move |s| s.bg(pal.card_hover))
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                e.update(cx, |a, cx| {
                                    let route = if is_artist {
                                        Route::Artist(id.clone())
                                    } else {
                                        Route::Album(id.clone())
                                    };
                                    a.navigate(route, cx);
                                });
                            })
                            .child(cover_el)
                            .child(text_box),
                    );
                }
                row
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
                .mt(px(app.grid_spring.overscroll_y()))
                .child(list_el),
        )
        .into_any_element()
}

fn render_album_grid(
    app: &mut MusyncApp,
    pal: Palette,
    indices: Vec<usize>,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    render_virtual_grid(app, pal, indices, GridKind::Album, cx)
}

fn render_artist_grid(
    app: &mut MusyncApp,
    pal: Palette,
    indices: Vec<usize>,
    cx: &mut Context<MusyncApp>,
) -> AnyElement {
    render_virtual_grid(app, pal, indices, GridKind::Artist, cx)
}

fn render_sources(app: &MusyncApp, pal: Palette, cx: &mut Context<MusyncApp>) -> AnyElement {
    let entity = cx.entity().clone();

    let mut cards = div().flex().flex_col().gap(px(12.0)).pb(px(24.0));
    let q_lower = app.search_query.trim().to_lowercase();
    let sources = app.visible_sources();
    if sources.is_empty() {
        cards = cards.child(empty_state(
            if q_lower.is_empty() {
                "No sources yet"
            } else {
                "No matching sources"
            },
            if q_lower.is_empty() {
                "Click \"+\" to add a local music folder or connect an OpenSubsonic / Navidrome server."
            } else {
                "Try another search query."
            },
            pal,
        ));
    } else {
        for (vis_idx, src) in sources.into_iter().enumerate() {
            let is_focused = app.focus_zone == FocusZone::Content && vis_idx == app.active_index;
            let open_e = entity.clone();
            let scan_e = entity.clone();
            let edit_e = entity.clone();
            let rm_e = entity.clone();
            let sid_scan = src.id.clone();
            let sid_edit = src.id.clone();
            let sid_rm = src.id.clone();
            let is_subsonic = src.is_subsonic();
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
                    .p(px(18.0))
                    .rounded(px(12.0))
                    .bg(if is_focused { pal.card_hover } else { pal.card })
                    .border_1()
                    .border_color(if is_focused { pal.primary } else { pal.border })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(16.0))
                    .child(
                        div()
                            .id(format!("source-hdr-{}", src.id))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(14.0))
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                open_e.update(cx, |a, cx| {
                                    a.switch_library_tab(LibraryTab::Tracks, cx);
                                    a.focus_zone = FocusZone::Content;
                                    cx.notify();
                                });
                            })
                            .child(
                                div()
                                    .w(px(38.0))
                                    .h(px(38.0))
                                    .flex_shrink_0()
                                    .rounded(px(10.0))
                                    .bg(Palette::alpha(pal.primary, 0.12))
                                    .border_1()
                                    .border_color(Palette::alpha(pal.primary, 0.25))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(render_icon(icon, 18.0, pal.primary)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .truncate()
                                                    .text_size(px(FS_HEADING))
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
                            .gap(px(8.0))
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

    let scroll_e = entity;
    smooth_scroll_container(
        "sources-scroll",
        app.page_scroll.clone(),
        app.page_spring.overscroll_y(),
        cards,
        move |ev, window, cx| {
            cx.stop_propagation();
            scroll_e.update(cx, |a, cx| {
                a.page_spring.on_wheel(&a.page_scroll, ev, window);
                cx.notify();
            });
        },
    )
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
        &app.store,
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

    let audio_body = div()
        .flex()
        .flex_col()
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
