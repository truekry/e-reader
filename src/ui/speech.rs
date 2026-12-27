//! Read-aloud settings section: voice selection with punctuation pauses,
//! dictionary preview with playback and the inline pronunciation dictionary.

use eframe::egui::{
    pos2, vec2, Align, Align2, Button, Color32, ComboBox, CornerRadius, Frame, Id, Key, Label,
    Layout, Margin, Modal, Rect, RichText, Role, ScrollArea, Sense, Slider, Spinner, Stroke,
    StrokeKind, TextEdit, Ui, WidgetInfo,
};

use super::settings::{column, format_auto_scroll_speed, panel, panel_title, parse_leading_number};
use super::widgets::{nav_button, restore_popup_focus, with_alpha, wrapped_label, Icon};
use super::Chrome;
use crate::model::{
    Action, Preferences, ReadingMode, AUTO_SCROLL_SPEED_MAX, AUTO_SCROLL_SPEED_MIN,
    SPEECH_RATE_MAX, SPEECH_RATE_MIN,
};
use crate::platform::{I18n, Palette};
use crate::tts::dictionary::{self, Dictionary, Rule};
use crate::tts::voices::Voice;
use crate::tts::{Command as SpeechCommand, Playback, SpeechUi};

/// Official Pocket TTS voice overview, opened only when the user activates the link.
const VOICES_URL: &str =
    "https://huggingface.co/kyutai/pocket-tts-without-voice-cloning/tree/main/languages";
/// Upper bound for the sentence, line and paragraph pauses in milliseconds.
const PAUSE_MAX_MS: u32 = 5000;
/// Gap between the two dictionary columns.
const DICTIONARY_GAP: f32 = 16.0;
/// Minimum card width for the single-row (wide) rule form.
const RULE_WIDE_MIN: f32 = 680.0;
/// Horizontal inner margin (10 pt) plus stroke (1 pt) on both sides of a rule card.
const RULE_CARD_INSET: f32 = 22.0;
/// Two dictionary columns only when both cards keep their wide single-row form.
const DICTIONARY_TWO_COLUMN_MIN: f32 = 2.0 * (RULE_WIDE_MIN + RULE_CARD_INSET) + DICTIONARY_GAP;
/// Egui memory key for the preview's natural content height.
const PREVIEW_HEIGHT_KEY: &str = "speech-preview-natural-height";
/// Maximum length of the preview test sentence in Unicode scalar values.
const PREVIEW_TEST_MAX_CHARS: usize = 120;

/// Read-aloud controls: voice and preview side by side with equal height
/// (stacked on narrow windows), dictionary below in one or two columns.
pub(super) fn controls(
    ui: &mut Ui,
    prefs: &mut Preferences,
    i18n: &I18n,
    palette: &Palette,
    chrome: &mut Chrome,
) {
    let Chrome {
        speech,
        speech_info_open,
        dictionary_draft: draft,
        dictionary_synced: synced,
        dictionary_test: test,
        ..
    } = chrome;
    let info_was_open = *speech_info_open;
    let info_focus_key = Id::unique("speech-info-focus-pending");
    if !*speech_info_open && ui.ctx().memory(|memory| memory.top_modal_layer()).is_none() {
        if let Some(target) = ui.ctx().data(|data| data.get_temp::<Id>(info_focus_key)) {
            ui.ctx().data_mut(|data| data.remove::<Id>(info_focus_key));
            ui.ctx().memory_mut(|memory| memory.request_focus(target));
        }
    }

    // First start with exactly one voice: preselect it. A missing earlier
    // choice is never replaced silently.
    if effective_voice_id(speech, prefs).is_none()
        && !speech.scanning
        && speech.catalog.unavailable.is_none()
        && speech.catalog.voices.len() == 1
    {
        prefs.voice_id = Some(speech.catalog.voices[0].id.clone());
    }
    if *synced != speech.rules {
        *draft = speech.rules.clone();
        *synced = speech.rules.clone();
    }

    let stored_preview_height = ui
        .data(|data| data.get_temp::<f32>(Id::unique(PREVIEW_HEIGHT_KEY)))
        .unwrap_or(0.0);
    if ui.available_width() >= 860.0 {
        let gap = 16.0;
        let col_w = ((ui.available_width() - gap) * 0.5).max(120.0);
        let mut voice_height = 0.0;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            column(ui, col_w, |ui| {
                let natural = voice_panel(
                    ui,
                    prefs,
                    i18n,
                    palette,
                    speech,
                    speech_info_open,
                    stored_preview_height,
                );
                voice_height = natural.max(stored_preview_height);
            });
            column(ui, col_w, |ui| {
                let natural =
                    preview_panel(ui, prefs, i18n, palette, speech, test, draft, voice_height);
                ui.data_mut(|data| {
                    data.insert_temp(Id::unique(PREVIEW_HEIGHT_KEY), natural);
                });
                if natural != stored_preview_height {
                    ui.ctx().request_repaint();
                }
            });
        });
    } else {
        voice_panel(ui, prefs, i18n, palette, speech, speech_info_open, 0.0);
        ui.add_space(12.0);
        let natural = preview_panel(ui, prefs, i18n, palette, speech, test, draft, 0.0);
        ui.data_mut(|data| {
            data.insert_temp(Id::unique(PREVIEW_HEIGHT_KEY), natural);
        });
        if natural != stored_preview_height {
            ui.ctx().request_repaint();
        }
    }
    ui.add_space(12.0);
    dictionary_panel(ui, i18n, palette, draft, speech);

    if *speech_info_open {
        speech_info_popup(ui.ctx(), i18n, palette, speech, prefs, speech_info_open);
    }
    if info_was_open && !*speech_info_open {
        ui.ctx().data_mut(|data| {
            data.insert_temp(info_focus_key, Id::unique("speech-info-button"));
        });
        ui.ctx().request_repaint();
    }
}

/// Fade the speed or volume slider into the chapter's bottom-right corner when
/// the pointer approaches. `dragging` keeps it visible while the handle is
/// moved outside the corner.
pub(super) fn chapter_slider(
    ctx: &egui::Context,
    chapter: Rect,
    state: &super::ChromeState<'_>,
    speech_idle: bool,
    dragging: &mut bool,
    actions: &mut Vec<Action>,
) {
    let (prefs, i18n, palette) = (state.prefs, state.i18n, state.palette);
    let scrolling = speech_idle && prefs.auto_scroll && prefs.reading_mode == ReadingMode::Scroll;
    const BOX_WIDTH: f32 = 84.0;
    let hot = Rect::from_min_max(
        pos2(
            (chapter.right() - 220.0).max(chapter.left()),
            (chapter.bottom() - 250.0).max(chapter.top()),
        ),
        chapter.max,
    );
    let pointer_near = ctx
        .input(|input| input.pointer.hover_pos())
        .is_some_and(|pointer| hot.contains(pointer));
    let open = ctx.animate_bool_with_time(
        Id::unique("chapter-volume-fade"),
        pointer_near || *dragging,
        0.16,
    );
    if open <= 0.001 {
        *dragging = false;
        return;
    }
    let anchor = pos2(chapter.right() - 16.0, chapter.bottom() - 16.0);
    let (label, high, low, range, mut value) = if scrolling {
        (
            "settings.auto_scroll_speed",
            "header.scroll_faster",
            "header.scroll_slower",
            AUTO_SCROLL_SPEED_MIN as u32..=AUTO_SCROLL_SPEED_MAX as u32,
            prefs.auto_scroll_speed.round() as u32,
        )
    } else {
        (
            "settings.volume",
            "settings.volume_loud",
            "settings.volume_quiet",
            0..=100,
            prefs.volume,
        )
    };
    let response = egui::Area::new(Id::unique("chapter-volume"))
        .order(egui::Order::Foreground)
        .pivot(Align2::RIGHT_BOTTOM)
        .fixed_pos(anchor)
        .interactable(open > 0.01 || *dragging)
        .show(ctx, |ui| {
            ui.multiply_opacity(open);
            Frame::new()
                .fill(palette.panel)
                .stroke(Stroke::new(1.0, palette.border))
                .corner_radius(12)
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(if scrolling { 112.0 } else { BOX_WIDTH });
                    ui.vertical_centered(|ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        let title = ui.add(
                            Label::new(
                                RichText::new(i18n.tr(label))
                                    .size(11.5)
                                    .color(palette.muted),
                            )
                            .selectable(false),
                        );
                        ui.add(
                            Label::new(
                                RichText::new(i18n.tr(high)).size(11.5).color(palette.muted),
                            )
                            .selectable(false),
                        );
                        let slider = ui
                            .allocate_ui_with_layout(
                                vec2(34.0, 116.0),
                                Layout::top_down(Align::Center),
                                |ui| {
                                    ui.spacing_mut().slider_width = 116.0;
                                    ui.add(
                                        Slider::new(&mut value, range)
                                            .step_by(if scrolling { 5.0 } else { 1.0 })
                                            .vertical()
                                            .show_value(false),
                                    )
                                    .labelled_by(title.id)
                                },
                            )
                            .inner;
                        if slider.changed() {
                            let mut next = prefs.clone();
                            if scrolling {
                                next.auto_scroll_speed = value as f32;
                            } else {
                                next.volume = value;
                            }
                            actions.push(Action::SetPreferences(next));
                        }
                        ui.add(
                            Label::new(RichText::new(i18n.tr(low)).size(11.5).color(palette.muted))
                                .selectable(false),
                        );
                        if scrolling {
                            ui.label(format_auto_scroll_speed(i18n, value as f64));
                        }
                        slider
                    })
                    .inner
                })
                .inner
        });
    *dragging = response.inner.dragged();
}

/// Circled "i" button with hover tooltip, visible focus ring and keyboard
/// activation (Enter/Space). `label` is also the accessible name.
fn info_button(ui: &mut Ui, palette: &Palette, label: &str) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
    let resp = ui
        .interact(rect, Id::unique("speech-info-button"), Sense::click())
        .on_hover_text(label);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let activated = resp.clicked()
        || (resp.has_focus()
            && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space)));
    let hot = resp.hovered() || resp.has_focus();
    let stroke = Stroke::new(
        if resp.has_focus() { 2.0 } else { 1.4 },
        if hot { palette.accent } else { palette.muted },
    );
    let painter = ui.painter();
    let center = rect.center();
    painter.circle(
        center,
        9.5,
        if hot {
            palette.selection
        } else {
            Color32::TRANSPARENT
        },
        stroke,
    );
    let glyph = if hot { palette.accent } else { palette.text };
    painter.circle_filled(pos2(center.x, center.y - 4.2), 1.25, glyph);
    painter.line_segment(
        [
            pos2(center.x, center.y - 1.4),
            pos2(center.x, center.y + 4.6),
        ],
        Stroke::new(1.8, glyph),
    );
    activated
}

/// Self-drawn trash can button with localized tooltip and accessible name.
fn delete_button(ui: &mut Ui, palette: &Palette, label: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    let response = response.on_hover_text(label).on_disabled_hover_text(label);
    let activated = enabled
        && (response.clicked()
            || (response.has_focus()
                && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space))));
    let hot = enabled && (response.hovered() || response.has_focus());
    let color = if !enabled {
        with_alpha(palette.muted, 120)
    } else if hot {
        palette.error
    } else {
        palette.muted
    };
    let painter = ui.painter();
    if hot {
        painter.rect_filled(rect.shrink(0.5), CornerRadius::same(6), palette.selection);
    }
    if enabled && response.has_focus() {
        painter.rect_stroke(
            rect.shrink(0.5),
            CornerRadius::same(6),
            Stroke::new(2.0, palette.accent),
            StrokeKind::Inside,
        );
    }
    let c = rect.center();
    let stroke = Stroke::new(1.5, color);
    let top = c.y - 4.4;
    painter.line_segment([pos2(c.x - 6.0, top), pos2(c.x + 6.0, top)], stroke);
    painter.line_segment(
        [pos2(c.x - 2.2, top - 2.4), pos2(c.x + 2.2, top - 2.4)],
        stroke,
    );
    painter.line_segment([pos2(c.x - 2.2, top - 2.4), pos2(c.x - 2.2, top)], stroke);
    painter.line_segment([pos2(c.x + 2.2, top - 2.4), pos2(c.x + 2.2, top)], stroke);
    let body = Rect::from_min_max(pos2(c.x - 4.4, top + 1.8), pos2(c.x + 4.4, c.y + 6.4));
    painter.rect_stroke(body, CornerRadius::same(2), stroke, StrokeKind::Inside);
    for dx in [-1.5, 1.5] {
        painter.line_segment(
            [pos2(c.x + dx, top + 3.4), pos2(c.x + dx, c.y + 4.2)],
            Stroke::new(1.2, color),
        );
    }
    activated
}

/// Localized display name for a model language tag; unknown tags are capitalised.
pub(crate) fn language_label(i18n: &I18n, code: &str) -> String {
    match code {
        dictionary::LANGUAGE_ENGLISH => i18n.tr("settings.voice.language.english"),
        dictionary::LANGUAGE_GERMAN => i18n.tr("settings.voice.language.german"),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        }
    }
}

fn voice_label(i18n: &I18n, voice: &Voice, duplicate: bool) -> String {
    let base = format!("{} · {}", language_label(i18n, &voice.language), voice.name);
    if duplicate {
        format!("{base} ({})", voice.id)
    } else {
        base
    }
}

/// Case-folded comparison key with German umlauts folded to their base letters
/// so "Ärger" sorts like "Arger" and "jürgen" between "anna" and "karl".
fn sort_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            'ä' => out.push('a'),
            'ö' => out.push('o'),
            'ü' => out.push('u'),
            'ß' => out.push_str("ss"),
            _ => out.push(c),
        }
    }
    out
}

/// Voices sorted by their translated language name and voice name, with the
/// index into `voices` and the menu label. Duplicate language/name pairs also
/// show the stable id.
pub(super) fn ordered_voice_labels(i18n: &I18n, voices: &[Voice]) -> Vec<(usize, String)> {
    let mut order: Vec<usize> = (0..voices.len()).collect();
    order.sort_by(|&a, &b| {
        let va = &voices[a];
        let vb = &voices[b];
        sort_text(&language_label(i18n, &va.language))
            .cmp(&sort_text(&language_label(i18n, &vb.language)))
            .then_with(|| sort_text(&va.name).cmp(&sort_text(&vb.name)))
            .then_with(|| va.id.cmp(&vb.id))
    });
    order
        .into_iter()
        .map(|index| {
            let voice = &voices[index];
            let lang = language_label(i18n, &voice.language);
            let duplicate = voices
                .iter()
                .filter(|other| {
                    other.name == voice.name && language_label(i18n, &other.language) == lang
                })
                .count()
                > 1;
            (index, voice_label(i18n, voice, duplicate))
        })
        .collect()
}

/// Voice shown and used for the open book: `active_voice_id` wins over the
/// stored global preference.
fn effective_voice_id<'a>(speech: &'a SpeechUi, prefs: &'a Preferences) -> Option<&'a str> {
    speech
        .active_voice_id
        .as_deref()
        .or(prefs.voice_id.as_deref())
}

/// Slider for a pause in milliseconds (0..=5000) with typed value support.
fn pause_slider(ui: &mut Ui, label_text: &str, value: &mut u32) {
    *value = (*value).min(PAUSE_MAX_MS);
    let label = ui.label(label_text);
    ui.add(
        Slider::new(value, 0..=PAUSE_MAX_MS)
            .custom_formatter(|n, _| format!("{} ms", n.round() as i32))
            .custom_parser(parse_leading_number),
    )
    .labelled_by(label.id);
}

/// Panel card that is at least `min_height` of content tall and reports its
/// natural content height, so side-by-side cards can match the taller one.
fn card<R>(
    ui: &mut Ui,
    palette: &Palette,
    min_height: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> (R, f32) {
    panel(ui, palette, |ui| {
        ui.set_min_height(min_height);
        ui.scope(|ui| {
            let ret = add(ui);
            (ret, ui.min_rect().height())
        })
        .inner
    })
}

/// Top left: voice selection, rescan and pause options. The circled "i" in the
/// title row opens the installation status popup.
fn voice_panel(
    ui: &mut Ui,
    prefs: &mut Preferences,
    i18n: &I18n,
    palette: &Palette,
    speech: &mut SpeechUi,
    info_open: &mut bool,
    min_height: f32,
) -> f32 {
    card(ui, palette, min_height, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (bar, _) = ui.allocate_exact_size(vec2(3.5, 16.0), Sense::hover());
            ui.painter().rect_filled(bar, 2.0, palette.accent);
            ui.add(
                Label::new(
                    RichText::new(i18n.tr("settings.read_aloud_voices"))
                        .size(15.5)
                        .strong()
                        .color(palette.text),
                )
                .selectable(false),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if info_button(ui, palette, &i18n.tr("settings.voice_info")) {
                    *info_open = true;
                }
            });
        });
        ui.add_space(4.0);

        let scanning = speech.scanning;
        let ordered = ordered_voice_labels(i18n, &speech.catalog.voices);
        let ids: Vec<String> = ordered
            .iter()
            .map(|(index, _)| speech.catalog.voices[*index].id.clone())
            .collect();
        let effective_voice = effective_voice_id(speech, prefs).map(str::to_owned);
        let choose_label = i18n.tr("settings.read_aloud_choose");
        let selected_text = effective_voice
            .as_deref()
            .and_then(|id| {
                ids.iter()
                    .position(|known| known == id)
                    .map(|index| ordered[index].1.clone())
            })
            .unwrap_or_else(|| choose_label.clone());
        let combo_width = ui.available_width().clamp(140.0, 420.0);
        let mut picked: Option<String> = None;
        let has_choices = !speech.catalog.voices.is_empty() && !scanning;
        let combo = ui
            .add_enabled_ui(has_choices, |ui| {
                ComboBox::from_id_salt("settings-voice-select")
                    .selected_text(selected_text.clone())
                    .width(combo_width)
                    .show_ui(ui, |ui| {
                        for ((_, label), id) in ordered.iter().zip(ids.iter()) {
                            let selected = effective_voice.as_deref() == Some(id.as_str());
                            if ui.selectable_label(selected, label).clicked() {
                                picked = Some(id.clone());
                                ui.close();
                            }
                        }
                    })
            })
            .inner;
        let combo_label = i18n.tr("settings.read_aloud_select");
        restore_popup_focus(
            ui.ctx(),
            combo.response.id,
            ComboBox::is_open(ui.ctx(), combo.response.id),
        );
        combo.response.widget_info(|| {
            let mut info = WidgetInfo::new(Role::ComboBox);
            info.enabled = has_choices;
            info.label = Some(combo_label.clone());
            info.current_text_value = Some(selected_text.clone());
            info
        });
        let shown_voice = picked.clone().or(effective_voice);
        if let Some(id) = picked {
            prefs.voice_id = Some(id);
        }
        if let Some(id) = shown_voice.as_deref() {
            if !scanning && !speech.catalog.voices.iter().any(|v| v.id == id) {
                let message = i18n.tr_args("settings.read_aloud_missing", &[("id", id)]);
                wrapped_label(ui, &message, palette.warning, true);
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            let rescan = i18n.tr("settings.read_aloud_rescan");
            if ui.add_enabled(!scanning, Button::new(rescan)).clicked() {
                speech.command = Some(SpeechCommand::Scan);
            }
            if scanning {
                ui.add(
                    Label::new(
                        RichText::new(i18n.tr("settings.read_aloud_scanning")).color(palette.muted),
                    )
                    .selectable(false),
                );
            }
        });
        let volume_label = i18n.tr("settings.volume");
        let volume_label_id = ui
            .horizontal(|ui| {
                let label = ui.add(
                    Label::new(RichText::new(&volume_label).color(palette.text)).selectable(false),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(
                        Label::new(
                            RichText::new(format!("{} %", prefs.volume)).color(palette.muted),
                        )
                        .selectable(false),
                    );
                });
                label.id
            })
            .inner;
        let quiet = i18n.tr("settings.volume_quiet");
        let loud = i18n.tr("settings.volume_loud");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.add(Label::new(RichText::new(&quiet).color(palette.muted)).selectable(false));
            let width = (ui.available_width() - 64.0).clamp(60.0, 260.0);
            ui.spacing_mut().slider_width = width;
            let slider = ui
                .add(Slider::new(&mut prefs.volume, 0..=100).show_value(false))
                .on_hover_text(&volume_label);
            slider.labelled_by(volume_label_id);
            ui.add(Label::new(RichText::new(&loud).color(palette.muted)).selectable(false));
        });
        let rate_label = i18n.tr("settings.speech_rate");
        let rate_text = format!("{:.2}", prefs.speech_rate);
        let rate_value = i18n.tr_args(
            "settings.speech_rate_value",
            &[("value", rate_text.as_str())],
        );
        let rate_label_id = ui
            .horizontal(|ui| {
                let label = ui.add(
                    Label::new(RichText::new(&rate_label).color(palette.text)).selectable(false),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(
                        Label::new(RichText::new(&rate_value).color(palette.muted))
                            .selectable(false),
                    );
                });
                label.id
            })
            .inner;
        let rate = ui
            .scope(|ui| {
                ui.spacing_mut().slider_width = (ui.available_width() - 16.0).clamp(120.0, 320.0);
                ui.add(
                    Slider::new(&mut prefs.speech_rate, SPEECH_RATE_MIN..=SPEECH_RATE_MAX)
                        .step_by(0.05)
                        .show_value(false),
                )
                .on_hover_text(&rate_label)
            })
            .inner;
        rate.labelled_by(rate_label_id);
        if !scanning && speech.catalog.unavailable.is_none() && speech.catalog.voices.is_empty() {
            wrapped_label(
                ui,
                &i18n.tr("settings.read_aloud_empty"),
                palette.muted,
                false,
            );
        }
        if shown_voice.is_none() && !scanning {
            wrapped_label(
                ui,
                &i18n.tr("settings.read_aloud_none"),
                palette.muted,
                false,
            );
        }

        ui.add_space(6.0);
        let pause_sentence = i18n.tr("settings.pause_sentence");
        pause_slider(ui, &pause_sentence, &mut prefs.sentence_pause_ms);
        let pause_line = i18n.tr("settings.pause_line");
        pause_slider(ui, &pause_line, &mut prefs.line_pause_ms);
        let pause_paragraph = i18n.tr("settings.pause_paragraph");
        pause_slider(ui, &pause_paragraph, &mut prefs.paragraph_pause_ms);
    })
    .1
}

/// Installation status contents shared by the popup.
fn status_contents(ui: &mut Ui, i18n: &I18n, palette: &Palette, speech: &SpeechUi) {
    let languages_dir = speech.catalog.root.join("languages");
    let folder_path = languages_dir.display().to_string();
    let folder = i18n.tr_args(
        "settings.read_aloud_folder",
        &[("path", folder_path.as_str())],
    );
    wrapped_label(ui, &folder, palette.text, true);
    if speech.languages_missing {
        wrapped_label(
            ui,
            &i18n.tr("settings.read_aloud_create_folder"),
            palette.warning,
            false,
        );
    }
    ui.add_space(4.0);
    wrapped_label(
        ui,
        &i18n.tr("settings.read_aloud_instructions"),
        palette.muted,
        false,
    );
    wrapped_label(
        ui,
        &i18n.tr("settings.read_aloud_link_hint"),
        palette.muted,
        false,
    );
    ui.add_space(4.0);
    let link_label = i18n.tr("settings.read_aloud_link");
    let link =
        ui.add(Button::new(RichText::new(link_label).color(palette.link).underline()).frame(false));
    let link = link.on_hover_text(i18n.tr("settings.read_aloud_link_tooltip"));
    if link.clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(VOICES_URL));
    }
    if let Some(message) = speech.catalog.unavailable {
        ui.add_space(6.0);
        ui.add(
            Label::new(
                RichText::new(i18n.tr("settings.read_aloud_unavailable_title"))
                    .strong()
                    .color(palette.error),
            )
            .selectable(false),
        );
        wrapped_label(ui, &i18n.tr(message), palette.error, false);
    }
    if !speech.catalog.problems.is_empty() {
        ui.add_space(6.0);
        ui.add(
            Label::new(
                RichText::new(i18n.tr("settings.read_aloud_problems"))
                    .strong()
                    .color(palette.warning),
            )
            .selectable(false),
        );
        for (path, reason) in &speech.catalog.problems {
            let line = format!("{}: {}", path.display(), i18n.tr(reason));
            wrapped_label(ui, &line, palette.warning, true);
        }
    }
}

/// Closable installation status popup (backdrop click, Escape or button).
fn speech_info_popup(
    ctx: &egui::Context,
    i18n: &I18n,
    palette: &Palette,
    speech: &SpeechUi,
    prefs: &Preferences,
    open: &mut bool,
) {
    let title = i18n.tr("settings.read_aloud_status_title");
    let close_label = i18n.tr("notice.dismiss");
    let width = (ctx.content_rect().width() - 48.0).clamp(240.0, 520.0);
    let frame = Frame::new()
        .fill(palette.panel)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(12)
        .inner_margin(Margin::same(14));
    let modal = Modal::new(Id::unique("speech-info-popup"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.add(
                    Label::new(
                        RichText::new(&title)
                            .size(15.5)
                            .strong()
                            .color(palette.text),
                    )
                    .selectable(false),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(Button::new(close_label)).clicked() {
                        *open = false;
                    }
                });
            });
            ui.add_space(4.0);
            let max_height = (ctx.content_rect().height() - 120.0).max(100.0);
            ScrollArea::vertical()
                .max_height(max_height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if let Some(voice) = speech.selected(prefs) {
                        let path = voice.path.display().to_string();
                        let line =
                            i18n.tr_args("settings.read_aloud_selected_path", &[("path", &path)]);
                        wrapped_label(ui, &line, palette.muted, true);
                    }
                    status_contents(ui, i18n, palette, speech);
                });
        });
    if modal.should_close() {
        *open = false;
    }
}

/// Top right: dictionary preview with an empty test sentence (no example, no
/// hint), preview playback and the Stop button.
#[allow(clippy::too_many_arguments)]
fn preview_panel(
    ui: &mut Ui,
    prefs: &Preferences,
    i18n: &I18n,
    palette: &Palette,
    speech: &mut SpeechUi,
    test: &mut String,
    draft: &[Rule],
    min_height: f32,
) -> f32 {
    card(ui, palette, min_height, |ui| {
        panel_title(ui, &i18n.tr("settings.dictionary_preview"), palette);
        let test_label_text = i18n.tr("settings.dictionary_test");
        let test_label = ui.label(&test_label_text);
        let width = ui.available_width();
        // Starts empty and shows no placeholder example.
        let edit = ui.add(
            TextEdit::singleline(test)
                .char_limit(PREVIEW_TEST_MAX_CHARS)
                .desired_width(width),
        );
        edit.labelled_by(test_label.id);
        ui.add_space(6.0);
        let book_line = i18n.tr_args(
            "settings.dictionary_preview_book",
            &[("text", test.as_str())],
        );
        wrapped_label(ui, &book_line, palette.text, false);
        let validation = dictionary::validate(draft);
        if validation.is_ok() {
            for (key, code) in [
                (
                    "settings.dictionary_preview_english",
                    dictionary::LANGUAGE_ENGLISH,
                ),
                (
                    "settings.dictionary_preview_german",
                    dictionary::LANGUAGE_GERMAN,
                ),
            ] {
                let spoken = Dictionary::prepare(draft, code).apply(test);
                let line = i18n.tr_args(key, &[("text", spoken.as_str())]);
                wrapped_label(ui, &line, palette.text, false);
            }
        }
        if let Err(key) = validation {
            if !draft.is_empty() {
                wrapped_label(ui, &i18n.tr(key), palette.error, false);
            }
        }
        ui.add_space(8.0);

        let has_voice = speech.selected(prefs).is_some();
        let can_play = has_voice
            && !speech.saving
            && speech.dictionary_error.is_none()
            && validation.is_ok()
            && !test.trim().is_empty()
            && speech.playback == Playback::Idle;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            let play_label = i18n.tr("settings.preview_play");
            let tip = if has_voice {
                &play_label
            } else {
                &i18n.tr("header.no_voice")
            };
            let play = ui
                .add_enabled_ui(can_play, |ui| {
                    nav_button(ui, palette, Icon::Play, &play_label, None, tip)
                })
                .inner;
            if play.clicked() {
                // Unsaved draft rules apply to the preview as edited.
                speech.command = Some(SpeechCommand::Preview(test.clone(), draft.to_vec()));
            }
            let stop_label = i18n.tr("header.stop");
            let stop = ui
                .add_enabled_ui(speech.playback != Playback::Idle, |ui| {
                    nav_button(ui, palette, Icon::Stop, &stop_label, None, &stop_label)
                })
                .inner;
            if stop.clicked() {
                speech.command = Some(SpeechCommand::Stop);
            }
            if matches!(speech.playback, Playback::Loading | Playback::Buffering) {
                let status = if speech.playback == Playback::Loading {
                    i18n.tr("header.voice_loading")
                } else {
                    i18n.tr("header.voice_buffering")
                };
                let spinner = ui.add(Spinner::new().size(16.0).color(palette.accent));
                spinner
                    .on_hover_text(&status)
                    .accessible_name(status.clone());
                ui.add(
                    Label::new(RichText::new(status).size(13.0).color(palette.muted))
                        .selectable(false),
                );
            }
        });
    })
    .1
}

// ---------------------------------------------------------------------------
// Dictionary: rules list with inline editing and save
// ---------------------------------------------------------------------------

fn rule_language_combo(ui: &mut Ui, index: usize, rule: &mut Rule, i18n: &I18n, width: f32) {
    let current_label = match rule.language.as_deref() {
        Some(code) => language_label(i18n, code),
        None => i18n.tr("settings.dictionary_all_languages"),
    };
    let combo = ComboBox::from_id_salt(("settings-dict-language", index))
        .selected_text(current_label.clone())
        .width(width)
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(
                    rule.language.is_none(),
                    i18n.tr("settings.dictionary_all_languages"),
                )
                .clicked()
            {
                rule.language = None;
                ui.close();
            }
            let mut codes = vec![
                dictionary::LANGUAGE_ENGLISH.to_owned(),
                dictionary::LANGUAGE_GERMAN.to_owned(),
            ];
            if let Some(current) = rule.language.as_deref() {
                if !codes.iter().any(|code| code == current) {
                    codes.push(current.to_owned());
                }
            }
            for code in codes {
                let selected = rule.language.as_deref() == Some(code.as_str());
                if ui
                    .selectable_label(selected, language_label(i18n, &code))
                    .clicked()
                {
                    rule.language = Some(code);
                    ui.close();
                }
            }
        });
    let accessible_label = i18n.tr("settings.dictionary_language");
    restore_popup_focus(
        ui.ctx(),
        combo.response.id,
        ComboBox::is_open(ui.ctx(), combo.response.id),
    );
    combo.response.widget_info(|| {
        let mut info = WidgetInfo::new(Role::ComboBox);
        info.label = Some(accessible_label.clone());
        info.current_text_value = Some(current_label.clone());
        info
    });
}

fn rule_row(
    ui: &mut Ui,
    index: usize,
    rule: &mut Rule,
    i18n: &I18n,
    palette: &Palette,
    remove: &mut Option<usize>,
) {
    Frame::new()
        .fill(palette.panel_alt)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(10)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            let width = ui.available_width();
            ui.set_min_width(width);
            let wide = width >= RULE_WIDE_MIN;
            let phrase_label_text = i18n.tr("settings.dictionary_phrase");
            let spoken_label_text = i18n.tr("settings.dictionary_spoken");
            let language_label_text = i18n.tr("settings.dictionary_language");
            let case_text = i18n.tr("settings.dictionary_case_sensitive");
            let delete_text = i18n.tr("settings.dictionary_delete");
            // Validation messages above the row appear and disappear while typing.
            let phrase_id = Id::unique(("dictionary-phrase", index));
            let spoken_id = Id::unique(("dictionary-spoken", index));
            if wide {
                let field_w = ((width - 480.0) * 0.5).clamp(100.0, 300.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                    ui.vertical(|ui| {
                        let label = ui.label(&phrase_label_text);
                        let edit = ui.add(
                            TextEdit::singleline(&mut rule.phrase)
                                .id(phrase_id)
                                .desired_width(field_w)
                                .hint_text(&phrase_label_text),
                        );
                        edit.labelled_by(label.id);
                    });
                    ui.vertical(|ui| {
                        let label = ui.label(&spoken_label_text);
                        let edit = ui.add(
                            TextEdit::singleline(&mut rule.spoken)
                                .id(spoken_id)
                                .desired_width(field_w)
                                .hint_text(&spoken_label_text),
                        );
                        edit.labelled_by(label.id);
                    });
                    ui.vertical(|ui| {
                        ui.label(&language_label_text);
                        rule_language_combo(ui, index, rule, i18n, 140.0);
                    });
                    ui.vertical(|ui| {
                        ui.add_space(18.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.checkbox(&mut rule.case_sensitive, &case_text);
                            if delete_button(ui, palette, &delete_text) {
                                *remove = Some(index);
                            }
                        });
                    });
                });
            } else {
                let label = ui.label(&phrase_label_text);
                let edit = ui.add(
                    TextEdit::singleline(&mut rule.phrase)
                        .id(phrase_id)
                        .desired_width(width)
                        .hint_text(&phrase_label_text),
                );
                edit.labelled_by(label.id);
                ui.add_space(4.0);
                let label = ui.label(&spoken_label_text);
                let edit = ui.add(
                    TextEdit::singleline(&mut rule.spoken)
                        .id(spoken_id)
                        .desired_width(width)
                        .hint_text(&spoken_label_text),
                );
                edit.labelled_by(label.id);
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    ui.label(&language_label_text);
                    let combo_w = (ui.available_width() - 8.0).clamp(110.0, 200.0);
                    rule_language_combo(ui, index, rule, i18n, combo_w);
                });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.checkbox(&mut rule.case_sensitive, &case_text);
                    if delete_button(ui, palette, &delete_text) {
                        *remove = Some(index);
                    }
                });
            }
        });
}

/// Inline dictionary below the voice and preview cards, one or two columns
/// depending on the available width.
fn dictionary_panel(
    ui: &mut Ui,
    i18n: &I18n,
    palette: &Palette,
    draft: &mut Vec<Rule>,
    speech: &mut SpeechUi,
) {
    panel(ui, palette, |ui| {
        panel_title(ui, &i18n.tr("settings.dictionary"), palette);
        wrapped_label(
            ui,
            &i18n.tr("settings.dictionary_hint"),
            palette.muted,
            false,
        );
        ui.add_space(4.0);
        let saving = speech.saving;
        let validation = dictionary::validate(draft);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            let add_label = i18n.tr("settings.dictionary_add");
            if ui.add_enabled(!saving, Button::new(add_label)).clicked() {
                draft.push(Rule::default());
            }
            let save_label = i18n.tr("settings.dictionary_save");
            let can_save = !saving
                && speech.dictionary_error.is_none()
                && validation.is_ok()
                && *draft != speech.rules;
            if ui.add_enabled(can_save, Button::new(save_label)).clicked() {
                speech.command = Some(SpeechCommand::Save(draft.clone()));
            }
            if saving {
                ui.add(
                    Label::new(
                        RichText::new(i18n.tr("settings.dictionary_saving")).color(palette.muted),
                    )
                    .selectable(false),
                );
            }
        });
        if draft.is_empty() {
            ui.add_space(4.0);
            wrapped_label(
                ui,
                &i18n.tr("settings.dictionary_empty"),
                palette.muted,
                false,
            );
        }
        if let Err(key) = validation {
            if !draft.is_empty() {
                wrapped_label(ui, &i18n.tr(key), palette.error, false);
            }
        }
        if let Some(key) = speech.dictionary_error {
            wrapped_label(ui, &i18n.tr(key), palette.error, false);
        }
        ui.add_space(4.0);
        let two_columns = ui.available_width() >= DICTIONARY_TWO_COLUMN_MIN;
        let mut remove: Option<usize> = None;
        ui.add_enabled_ui(!saving, |ui| {
            let mut start = 0;
            while start < draft.len() {
                if two_columns {
                    let gap = DICTIONARY_GAP;
                    let col_w = ((ui.available_width() - gap) * 0.5).max(120.0);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for index in start..(start + 2).min(draft.len()) {
                            column(ui, col_w, |ui| {
                                rule_row(ui, index, &mut draft[index], i18n, palette, &mut remove);
                            });
                        }
                    });
                    start += 2;
                } else {
                    rule_row(ui, start, &mut draft[start], i18n, palette, &mut remove);
                    start += 1;
                }
                ui.add_space(4.0);
            }
        });
        if let Some(index) = remove {
            draft.remove(index);
        }
    });
}
