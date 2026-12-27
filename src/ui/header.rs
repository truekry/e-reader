//! Top header bar shown in every phase except the empty start view.

use eframe::egui::{self, vec2, Align, Label, Layout, RichText, Spinner, Stroke, Ui};

use crate::model::{Action, Preferences, ReadingMode, ShortcutCommand};
use crate::platform::shortcuts::first_binding_label;
use crate::platform::{I18n, Palette};
use crate::tts::{Command as SpeechCommand, Playback, SpeechUi};

use super::widgets::{
    button_surface, icon_button, lerp_color, nav_button, paint_icon, restore_popup_focus, Icon,
};
use super::ChromeState;

pub(crate) struct HeaderOutcome {
    pub rect: egui::Rect,
    pub open_settings: bool,
}

/// Tooltip text for a command: `shortcut_key` with `{shortcut}` when a binding
/// exists, otherwise the plain `plain_key`.
fn command_tooltip(
    i18n: &I18n,
    prefs: &Preferences,
    command: ShortcutCommand,
    plain_key: &str,
    shortcut_key: &str,
) -> String {
    match first_binding_label(&prefs.keyboard, command) {
        Some(label) => i18n.tr_args(shortcut_key, &[("shortcut", label.as_str())]),
        None => i18n.tr(plain_key),
    }
}

/// Read-aloud controls in the reading header: start, pause/resume and stop.
/// While the voice or audio is being prepared a spinner and status are shown
/// and Stop stays enabled.
fn voice_controls(
    ui: &mut Ui,
    state: &ChromeState<'_>,
    speech: &mut SpeechUi,
    wide: bool,
    compact_chapter_timer: bool,
) {
    let i18n = state.i18n;
    let palette = state.palette;
    // Compact controls also keep medium-width headers from overflowing.
    let spacious = wide && ui.available_width() >= 540.0;
    let mut stop = false;
    let mut toggle = false;
    let mut step: Option<i32> = None;
    let tooltip = |key: &str, command| {
        let text = i18n.tr(key);
        match first_binding_label(&state.prefs.keyboard, command) {
            Some(binding) => format!("{text} ({binding})"),
            None => text,
        }
    };
    match speech.playback {
        Playback::Idle => {
            let ready = speech.selected(state.prefs).is_some();
            let tip = if ready {
                tooltip("header.read_aloud_tooltip", ShortcutCommand::StartReading)
            } else {
                i18n.tr("header.no_voice")
            };
            let label = i18n.tr("header.read_aloud");
            let resp = ui
                .add_enabled_ui(ready, |ui| {
                    nav_button(ui, palette, Icon::Speak, &label, None, &tip)
                })
                .inner;
            if resp.clicked() {
                toggle = true;
            }
        }
        Playback::Loading | Playback::Buffering => {
            let stop_label = i18n.tr("header.stop");
            let stop_tip = tooltip("header.stop_tooltip", ShortcutCommand::StopReading);
            let stopped = if spacious {
                nav_button(ui, palette, Icon::Stop, &stop_label, None, &stop_tip)
            } else {
                icon_button(
                    ui,
                    palette,
                    Icon::Stop,
                    &stop_label,
                    &stop_tip,
                    true,
                    vec2(26.0, 32.0),
                )
            };
            if stopped.clicked() {
                stop = true;
            }
            let status = if speech.playback == Playback::Loading {
                i18n.tr("header.voice_loading")
            } else {
                i18n.tr("header.voice_buffering")
            };
            let spinner = ui.add(Spinner::new().size(16.0).color(palette.accent));
            spinner
                .on_hover_text(&status)
                .accessible_name(status.clone());
            if spacious {
                ui.add(
                    Label::new(RichText::new(&status).size(13.0).color(palette.muted))
                        .truncate()
                        .selectable(false),
                );
            }
        }
        Playback::Playing | Playback::Paused => {
            let stop_label = i18n.tr("header.stop");
            let stop_tip = tooltip("header.stop_tooltip", ShortcutCommand::StopReading);
            let stopped = if spacious {
                nav_button(ui, palette, Icon::Stop, &stop_label, None, &stop_tip)
            } else {
                icon_button(
                    ui,
                    palette,
                    Icon::Stop,
                    &stop_label,
                    &stop_tip,
                    true,
                    vec2(26.0, 32.0),
                )
            };
            if stopped.clicked() {
                stop = true;
            }
            let step_size = if spacious {
                vec2(32.0, 32.0)
            } else {
                vec2(24.0, 32.0)
            };
            let next_label = i18n.tr("header.next_sentence");
            if icon_button(
                ui,
                palette,
                Icon::ChevronRight,
                &next_label,
                &next_label,
                true,
                step_size,
            )
            .clicked()
            {
                step = Some(1);
            }
            let (icon, label_key, tip_key) = if speech.playback == Playback::Playing {
                (Icon::Pause, "header.pause", "header.pause_tooltip")
            } else {
                (Icon::Play, "header.resume", "header.resume_tooltip")
            };
            let label = i18n.tr(label_key);
            let tip = tooltip(tip_key, ShortcutCommand::PauseReading);
            let toggled = if spacious {
                nav_button(ui, palette, icon, &label, None, &tip)
            } else {
                icon_button(ui, palette, icon, &label, &tip, true, vec2(26.0, 32.0))
            };
            if toggled.clicked() {
                toggle = true;
            }
            let prev_label = i18n.tr("header.prev_sentence");
            if icon_button(
                ui,
                palette,
                Icon::ChevronLeft,
                &prev_label,
                &prev_label,
                true,
                step_size,
            )
            .clicked()
            {
                step = Some(-1);
            }
        }
    }
    if speech.playback != Playback::Idle {
        sleep_timer_button(ui, state, speech, spacious, compact_chapter_timer);
    }
    if stop {
        speech.command = Some(SpeechCommand::Stop);
    } else if let Some(delta) = step {
        speech.command = Some(SpeechCommand::StepSentence(delta));
    } else if toggle {
        speech.command = Some(SpeechCommand::Toggle);
    }
}

/// Sleep timer button: starts a timer, shows the remaining time and offers
/// cancelling in a small popup. Compact icon form on narrow windows.
fn sleep_timer_button(
    ui: &mut Ui,
    state: &ChromeState<'_>,
    speech: &mut SpeechUi,
    wide: bool,
    compact_chapter_timer: bool,
) {
    let i18n = state.i18n;
    let palette = state.palette;
    let now = std::time::Instant::now();
    let chapter_sleep = speech.sleep_at_chapter_end;
    let active = speech.sleep_deadline.is_some() || chapter_sleep;
    let compact_chapter_icon = chapter_sleep && compact_chapter_timer;
    let (label, accessible) = match speech.sleep_remaining(now) {
        Some(remaining) => {
            let secs = remaining.as_secs().min(99 * 60 + 59);
            let time = format!("{:02}:{:02}", secs / 60, secs % 60);
            let accessible = i18n.tr_args("header.sleep_remaining", &[("time", time.as_str())]);
            (Some(time), accessible)
        }
        None if chapter_sleep => (
            if compact_chapter_icon {
                None
            } else {
                Some(i18n.tr("header.sleep_chapter_short"))
            },
            i18n.tr("header.sleep_chapter_active"),
        ),
        None => (None, i18n.tr("header.sleep_timer")),
    };
    let resp = if let Some(label) = &label {
        let resp = ui.add(
            egui::Button::new(
                RichText::new(label)
                    .size(if wide { 12.5 } else { 11.5 })
                    .color(palette.text),
            )
            .frame(false)
            .min_size(vec2(if wide { 0.0 } else { 26.0 }, 32.0)),
        );
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, accessible.clone())
        });
        if resp.has_focus() {
            ui.painter().rect_stroke(
                resp.rect.shrink(0.5),
                egui::CornerRadius::same(8),
                Stroke::new(2.0, palette.accent),
                egui::StrokeKind::Inside,
            );
        }
        resp.on_hover_text(&accessible)
    } else if compact_chapter_icon {
        // Icons-only selected state keeps the 360x420 header free of overlap.
        let (rect, _) = ui.allocate_exact_size(vec2(26.0, 32.0), egui::Sense::hover());
        let id = ui.make_persistent_id("header-sleep-chapter-compact");
        let resp = ui
            .interact(rect, id, egui::Sense::click())
            .on_hover_text(&accessible);
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, true, true, accessible.clone())
        });
        button_surface(ui, palette, rect, &resp, true);
        paint_icon(ui.painter(), rect, Icon::Timer, palette.accent);
        resp
    } else if wide {
        let resp = ui.add(
            egui::Button::new(RichText::new(&accessible).size(12.5).color(palette.text))
                .frame(false)
                .min_size(vec2(0.0, 32.0)),
        );
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, accessible.clone())
        });
        if resp.has_focus() {
            ui.painter().rect_stroke(
                resp.rect.shrink(0.5),
                egui::CornerRadius::same(8),
                Stroke::new(2.0, palette.accent),
                egui::StrokeKind::Inside,
            );
        }
        resp.on_hover_text(&accessible)
    } else {
        icon_button(
            ui,
            palette,
            Icon::Timer,
            &accessible,
            &accessible,
            true,
            vec2(26.0, 32.0),
        )
    };
    if active {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(1));
    }
    egui::Popup::menu(&resp).show(|ui| {
        for minutes in [5u32, 10, 15, 30, 60] {
            let label = i18n.tr_args("header.sleep_minutes", &[("minutes", &minutes.to_string())]);
            if ui.button(label).clicked() {
                speech.start_sleep_timer(std::time::Instant::now(), minutes);
                ui.close();
            }
        }
        if ui.button(i18n.tr("header.sleep_chapter")).clicked() {
            speech.start_sleep_chapter();
            ui.close();
        }
        if active {
            ui.separator();
            if ui.button(i18n.tr("header.sleep_cancel")).clicked() {
                speech.cancel_sleep_timer();
                ui.close();
            }
        }
    });
    let popup_id = resp.id.with("popup");
    restore_popup_focus(
        ui.ctx(),
        resp.id,
        egui::Popup::is_id_open(ui.ctx(), popup_id),
    );
}

/// Fullscreen toggle painted like the header icon buttons: corner brackets
/// point outward in window mode and inward in fullscreen.
fn fullscreen_button(
    ui: &mut Ui,
    palette: &Palette,
    name: &str,
    tip: &str,
    active: bool,
) -> egui::Response {
    let (_id, rect) = ui.allocate_space(vec2(32.0, 32.0));
    let id = ui.make_persistent_id(("fullscreen-button", name));
    let resp = ui
        .interact(rect, id, egui::Sense::click())
        .on_hover_text(tip);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, name));
    let t = button_surface(ui, palette, rect, &resp, active);
    let painter = ui.painter();
    let color = if active {
        palette.accent
    } else {
        lerp_color(palette.muted, palette.text, t)
    };
    let stroke = Stroke::new(1.6, color);
    let c = rect.center();
    let (corner, arm) = if active { (2.0, 3.6) } else { (5.6, -3.6) };
    for (sx, sy) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let p = c + vec2(sx * corner, sy * corner);
        painter.line_segment([p, p + vec2(sx * arm, 0.0)], stroke);
        painter.line_segment([p, p + vec2(0.0, sy * arm)], stroke);
    }
    resp
}

/// Render the top panel. Returns its outer rect and whether the settings
/// button was activated.
pub(crate) fn show_header(
    ui: &mut Ui,
    state: &ChromeState<'_>,
    speech: &mut SpeechUi,
    actions: &mut Vec<Action>,
) -> HeaderOutcome {
    let i18n = state.i18n;
    let palette = state.palette;
    let reading = match &state.phase {
        super::Phase::Reading { index, chapter } => Some((*index, *chapter)),
        _ => None,
    };

    let mut open_settings = false;

    let wide = ui.available_width() >= 640.;
    let frame = egui::Frame::new()
        .fill(palette.panel)
        .inner_margin(egui::Margin::symmetric(if wide { 16 } else { 8 }, 8));

    let panel = egui::Panel::top("header")
        .show_separator_line(false)
        .frame(frame)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = if wide { 6.0 } else { 4.0 };
            let available = ui.available_width();
            let compact_chapter_timer = available < 388.0;
            let show_chapter_nav = speech.playback == Playback::Idle || available >= 450.0;
            ui.horizontal(|ui| {
                // Left group: library (always reachable), contents toggle, open.
                let library_tip = command_tooltip(
                    i18n,
                    state.prefs,
                    ShortcutCommand::Library,
                    "header.library_tooltip",
                    "header.library_tooltip_shortcut",
                );
                let library = nav_button(
                    ui,
                    palette,
                    Icon::Library,
                    &i18n.tr("header.library"),
                    None,
                    &library_tip,
                );
                if library.clicked() {
                    actions.push(Action::Library);
                }

                if reading.is_some() {
                    let contents_tip = command_tooltip(
                        i18n,
                        state.prefs,
                        ShortcutCommand::ToggleContents,
                        "header.contents_tooltip_plain",
                        "header.contents_tooltip_shortcut",
                    );
                    let contents = nav_button(
                        ui,
                        palette,
                        Icon::Contents,
                        &i18n.tr("header.contents"),
                        Some(state.prefs.sidebar_open),
                        &contents_tip,
                    );
                    if contents.clicked() {
                        actions.push(Action::ToggleSidebar);
                    }
                }

                let open_tip = command_tooltip(
                    i18n,
                    state.prefs,
                    ShortcutCommand::OpenFile,
                    "header.open_tooltip_plain",
                    "header.open_tooltip_shortcut",
                );
                let open = nav_button(
                    ui,
                    palette,
                    Icon::Open,
                    &i18n.tr("header.open"),
                    None,
                    &open_tip,
                );
                if open.clicked() {
                    actions.push(Action::OpenDialog);
                }

                // Right group (added right-to-left) and the remaining centre
                // space for the book title.
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if state.busy {
                        let busy = i18n.tr("header.busy");
                        let spinner = ui.add(Spinner::new().size(16.0).color(palette.accent));
                        spinner.on_hover_text(&busy).accessible_name(busy);
                    }

                    let settings_tip = i18n.tr("header.settings_tooltip");
                    let settings = icon_button(
                        ui,
                        palette,
                        Icon::Gear,
                        &settings_tip,
                        &settings_tip,
                        true,
                        vec2(32.0, 32.0),
                    );
                    if settings.clicked() {
                        open_settings = true;
                    }

                    if reading.is_some() {
                        let fullscreen_tip = command_tooltip(
                            i18n,
                            state.prefs,
                            ShortcutCommand::ToggleFullscreen,
                            "fullscreen.tooltip_plain",
                            "fullscreen.tooltip_shortcut",
                        );
                        let fullscreen =
                            ui.ctx().input(|i| i.viewport().fullscreen.unwrap_or(false));
                        let button = fullscreen_button(
                            ui,
                            palette,
                            &i18n.tr("fullscreen.button"),
                            &fullscreen_tip,
                            fullscreen,
                        );
                        if button.clicked() {
                            actions.push(Action::ToggleFullscreen);
                        }
                    }

                    if reading.is_some() {
                        voice_controls(ui, state, speech, wide, compact_chapter_timer);
                        if speech.playback == Playback::Idle {
                            let enabled = state.prefs.reading_mode == ReadingMode::Scroll;
                            let label = i18n.tr("settings.auto_scroll");
                            let tip = if enabled {
                                label.clone()
                            } else {
                                i18n.tr("header.scroll_mode_only")
                            };
                            let auto = ui.add_enabled_ui(enabled && !state.busy, |ui| {
                                nav_button(
                                    ui,
                                    palette,
                                    Icon::AutoScroll,
                                    &label,
                                    Some(enabled && state.prefs.auto_scroll),
                                    &tip,
                                )
                            });
                            if auto.inner.clicked() {
                                let mut prefs = state.prefs.clone();
                                prefs.auto_scroll = !prefs.auto_scroll;
                                actions.push(Action::SetPreferences(prefs));
                            }
                        }
                    }

                    if let Some((index, chapter)) = reading {
                        if index.chapters.len() > 1 && show_chapter_nav {
                            let chapter_button = if wide {
                                vec2(32.0, 32.0)
                            } else {
                                vec2(26.0, 32.0)
                            };
                            let has_next = chapter + 1 < index.chapters.len();
                            let next_tip = command_tooltip(
                                i18n,
                                state.prefs,
                                ShortcutCommand::NextChapter,
                                "header.next_chapter_tooltip_plain",
                                "header.next_chapter_tooltip_shortcut",
                            );
                            let next = icon_button(
                                ui,
                                palette,
                                Icon::ChevronRight,
                                &i18n.tr("header.next_chapter"),
                                &next_tip,
                                has_next,
                                chapter_button,
                            );
                            if next.clicked() {
                                actions.push(Action::NextChapter);
                            }
                            if wide {
                                ui.add(
                                    Label::new(
                                        RichText::new(format!(
                                            "{} / {}",
                                            chapter + 1,
                                            index.chapters.len()
                                        ))
                                        .size(13.0)
                                        .color(palette.muted),
                                    )
                                    .selectable(false),
                                );
                            }

                            let has_prev = chapter > 0;
                            let prev_tip = command_tooltip(
                                i18n,
                                state.prefs,
                                ShortcutCommand::PrevChapter,
                                "header.prev_chapter_tooltip_plain",
                                "header.prev_chapter_tooltip_shortcut",
                            );
                            let prev = icon_button(
                                ui,
                                palette,
                                Icon::ChevronLeft,
                                &i18n.tr("header.prev_chapter"),
                                &prev_tip,
                                has_prev,
                                chapter_button,
                            );
                            if prev.clicked() {
                                actions.push(Action::PrevChapter);
                            }
                        }
                    }

                    if let Some((index, _)) = reading {
                        let avail = ui.available_width();
                        if avail >= 12.0 {
                            let height = ui.available_height().max(24.0);
                            ui.allocate_ui_with_layout(
                                vec2(avail, height),
                                Layout::centered_and_justified(egui::Direction::LeftToRight),
                                |ui| {
                                    let title = index.title.as_str();
                                    let label = Label::new(
                                        RichText::new(title)
                                            .size(if wide { 15. } else { 13. })
                                            .color(palette.text),
                                    )
                                    .truncate()
                                    .selectable(false)
                                    .halign(Align::Center);
                                    let resp = ui.add(label);
                                    resp.on_hover_text(title).accessible_name(title.to_owned());
                                },
                            );
                        }
                    }
                });
            });
        });

    let rect = panel.response.rect;
    // Border from the palette (built-in separators are not palette-styled).
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, palette.border),
    );

    HeaderOutcome {
        rect,
        open_settings,
    }
}
