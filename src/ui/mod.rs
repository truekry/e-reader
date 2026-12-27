//! Window chrome, navigation, settings page and start/error views.
//! Owned by Subagent 3 (`src/ui/`).

pub(crate) mod bookmarks;
mod header;
pub(crate) mod search;
mod settings;
mod shortcuts;
mod sidebar;
mod speech;
mod views;
pub(crate) use views::load_app_icon;
pub(crate) mod widgets;

#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::path::PathBuf;

use eframe::egui;

use crate::model::{Action, BookIndex, Notice, Preferences, ReaderError, ShortcutCommand};
use crate::platform::{I18n, Palette};
use crate::reader::{ReaderOutput, ReaderTexts};

/// Data the coordinator hands to the chrome every frame.
pub struct ChromeState<'a> {
    pub prefs: &'a Preferences,
    pub i18n: &'a I18n,
    pub palette: &'a Palette,
    pub phase: Phase<'a>,
    /// A book or chapter is loading in the background while reading continues.
    pub busy: bool,
    pub notice: Option<&'a Notice>,
    /// Key of the active TOC node (`"0"`, `"0.2"`, ...), if any.
    pub active_toc: Option<&'a str>,
}

/// What the central area currently shows.
pub enum Phase<'a> {
    Start,
    Loading {
        file_name: &'a str,
    },
    OpenError {
        error: &'a ReaderError,
    },
    Reading {
        index: &'a BookIndex,
        chapter: usize,
    },
}

/// Callback into the coordinator's [`crate::reader::ReaderView::show`].
///
/// Arguments: `(ui, texts, has_prev, has_next, input_enabled)`.
pub type ReaderCallback<'a> =
    dyn FnMut(&mut egui::Ui, &ReaderTexts, bool, bool, bool) -> ReaderOutput + 'a;

/// Transient chrome state (open settings page, expanded TOC nodes, ...).
pub struct Chrome {
    pub(crate) bookmarks: bookmarks::Bookmarks,
    pub(crate) search: search::Search,
    pub(crate) source: Option<crate::epub::EpubBook>,
    pub(crate) destination: Option<crate::model::ReadingPosition>,
    /// Whether the header is shown (fullscreen hides it until revealed).
    bars_visible: bool,
    settings_open: bool,
    /// Expanded TOC node keys (`"0"`, `"0.2"`, ...).
    expanded_toc: HashSet<String>,
    /// Last active TOC key, to auto-expand ancestors only on change.
    last_active_toc: Option<String>,
    /// Book id the expansion state belongs to.
    last_book_id: Option<String>,
    /// Sidebar width when the current resize drag started.
    sidebar_drag_base: Option<f32>,
    /// Whether the overlay TOC was already shown last frame (focus handling).
    overlay_was_shown: bool,
    /// Embedded application icon for the start view, loaded on first use.
    app_icon: Option<egui::TextureHandle>,
    /// Shortcut slot currently waiting for a key press in the settings page.
    recording_shortcut: Option<(ShortcutCommand, usize)>,
    /// Command that already owns the last recorded key combination.
    shortcut_conflict: Option<ShortcutCommand>,
    /// Category selected in the settings page.
    settings_tab: settings::SettingsTab,
    pub(crate) system_fonts: Vec<String>,
    speech_info_open: bool,
    /// Speech catalog, dictionary and playback state shown by header and settings.
    pub(crate) speech: crate::tts::SpeechUi,
    /// Text buffer for the highlight hex input (kept while typing partial values).
    highlight_hex: Option<HexField>,
    /// Unsaved dictionary edits shown in the settings page.
    dictionary_draft: Vec<crate::tts::dictionary::Rule>,
    /// Last rules received from [`crate::tts::SpeechUi`], to detect external updates.
    dictionary_synced: Vec<crate::tts::dictionary::Rule>,
    /// Test sentence for the dictionary preview.
    dictionary_test: String,
    /// Keep the chapter slider visible during a drag.
    volume_overlay_drag: bool,
}

/// Text being typed into the highlight hex field and the RGB it was synced from.
#[derive(Clone, Debug, Default)]
pub(crate) struct HexField {
    pub text: String,
    pub value: Option<[u8; 3]>,
}

impl Default for Chrome {
    fn default() -> Self {
        Self::new()
    }
}

impl Chrome {
    pub(crate) fn tools_open(&self) -> bool {
        self.search.is_open() || self.bookmarks.is_open()
    }

    pub(crate) fn close_tools(&mut self) {
        self.search.close();
        self.bookmarks.close();
    }

    pub fn new() -> Self {
        Self {
            bookmarks: Default::default(),
            search: Default::default(),
            source: None,
            destination: None,
            bars_visible: true,
            settings_open: false,
            expanded_toc: HashSet::new(),
            last_active_toc: None,
            last_book_id: None,
            sidebar_drag_base: None,
            overlay_was_shown: false,
            app_icon: None,
            recording_shortcut: None,
            shortcut_conflict: None,
            settings_tab: settings::SettingsTab::default(),
            system_fonts: Vec::new(),
            speech_info_open: false,
            speech: crate::tts::SpeechUi::default(),
            highlight_hex: None,
            dictionary_draft: Vec::new(),
            dictionary_synced: Vec::new(),
            dictionary_test: String::new(),
            volume_overlay_drag: false,
        }
    }

    /// Whether the settings page is open (global shortcuts are suppressed).
    pub fn settings_open(&self) -> bool {
        self.settings_open
    }

    /// Show or hide the header. Fullscreen hides it until the bars are revealed.
    pub(crate) fn set_bars_visible(&mut self, visible: bool) {
        self.bars_visible = visible;
    }

    pub(crate) fn speech_settings_open(&self) -> bool {
        self.settings_open && self.settings_tab == settings::SettingsTab::ReadAloud
    }

    /// Open the settings page. Call before [`Chrome::show`] or
    /// [`Chrome::show_settings_only`] in the same frame. Used by the
    /// library/shelf settings button and by the coordinator's settings shortcut.
    pub fn open_settings(&mut self) {
        self.settings_open = true;
        self.settings_tab = settings::SettingsTab::default();
        self.volume_overlay_drag = false;
    }

    fn reset_settings_transient(&mut self, ctx: &egui::Context) {
        self.speech_info_open = false;
        self.recording_shortcut = None;
        self.shortcut_conflict = None;
        self.settings_tab = settings::SettingsTab::default();
        // Restart the short page entrance transition on the next open.
        ctx.animate_bool_with_time(egui::Id::unique("ui-settings-page-enter"), false, 0.0);
    }

    /// Draw only the frame-level overlays for a view drawn outside
    /// [`Chrome::show`], such as the library/shelf: the settings page
    /// (opened via [`Chrome::open_settings`], closed by its Back button or
    /// Escape), the notice toast and the drop overlay. The caller draws its own
    /// shelf/title bar. With settings closed this only draws notices and the
    /// drop overlay, so coordinators can call it after drawing their view.
    /// Returns whether the settings page is open afterwards.
    pub fn show_settings_only(
        &mut self,
        ui: &mut egui::Ui,
        state: &ChromeState<'_>,
        actions: &mut Vec<Action>,
    ) -> bool {
        let ctx = ui.ctx().clone();
        if self.settings_open
            && ((!self.speech_info_open
                && !egui::Popup::is_any_open(&ctx)
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)))
                || settings::show_settings_page(ui, state, self, actions))
        {
            self.settings_open = false;
            actions.push(Action::CloseSettings);
            self.reset_settings_transient(&ctx);
            ctx.request_repaint();
        }
        if let Some(notice) = state.notice {
            views::show_notice(&ctx, 50.0, state.i18n, state.palette, notice, actions);
        }
        if !self.settings_open && ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            views::show_drop_overlay(&ctx, state.i18n, state.palette);
        }
        self.settings_open
    }

    /// Render the current view (header, sidebar, central area, or the settings
    /// page) and notices. Returns every action produced this frame (including
    /// reader link/chapter events converted into [`Action`]s).
    ///
    /// While the settings page is open it replaces header, sidebar and reader
    /// completely; the reader callback is not invoked for that frame.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        state: ChromeState<'_>,
        reader: &mut ReaderCallback<'_>,
    ) -> Vec<Action> {
        let mut actions = Vec::new();
        let ctx = ui.ctx().clone();
        let i18n = state.i18n;
        let palette = state.palette;

        // Drag-and-drop works in every phase: open the first .epub or else the
        // first dropped file.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });
        if let Some(path) = pick_dropped_path(&dropped) {
            actions.push(Action::OpenPath(path));
        }

        // Settings opened before this frame (shortcut, shelf gear, ...) replace
        // the whole view; nothing below is drawn and the reader is not called.
        if self.settings_open
            && !self.speech_info_open
            && !egui::Popup::is_any_open(&ctx)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.settings_open = false;
            self.reset_settings_transient(&ctx);
            actions.push(Action::CloseSettings);
        } else if self.settings_open {
            self.show_settings_only(ui, &state, &mut actions);
            return actions;
        }

        sidebar::sync_state(self, &state);

        let sidebar_index = sidebar::should_show(&state);
        let overlay_mode = sidebar_index.is_some() && sidebar::is_overlay(&ctx, state.prefs);

        // Escape closes the overlay sidebar (settings were handled above).
        let escape = overlay_mode
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let mut overlay_closed_now = false;
        if escape && overlay_mode {
            overlay_closed_now = true;
            actions.push(Action::CloseSidebar);
        }

        let mut header_bottom = 0.0_f32;

        if self.bars_visible && !matches!(state.phase, Phase::Start) {
            let outcome = header::show_header(ui, &state, &mut self.speech, &mut actions);
            header_bottom = outcome.rect.bottom();
            if outcome.open_settings {
                self.open_settings();
            }
        }

        // Rebuild without the reader header before laying out the settings page.
        if self.settings_open {
            ctx.request_repaint();
            return actions;
        }

        // Area below the header, used for the overlay sidebar.
        let content_region = ui.available_rect_before_wrap();
        if let Some(book) = &self.source {
            if let Some(hit) = self.search.show(ui, &state, book) {
                let index = book.index();
                if let Some(chapter) = index.chapters.get(hit.chapter) {
                    self.destination = Some(crate::model::ReadingPosition {
                        book_id: index.id.clone(),
                        chapter: chapter.path.clone(),
                        block: hit.block,
                        char_offset: hit.start,
                    });
                }
            }
            if let Some(pos) = self.bookmarks.show(ui, &state) {
                self.destination = Some(pos);
            }
        }

        // Docked TOC sidebar (wide windows) must be added before the central panel.
        let mut docked_rect = None;
        if let Some(index) = sidebar_index {
            if !overlay_mode {
                docked_rect = sidebar::show_docked(ui, index, &state, self, &mut actions);
            }
        }

        let overlay_visible = overlay_mode && !overlay_closed_now;
        let input_enabled = !overlay_visible;

        let central = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(palette.bg))
            .show(ui, |ui| match &state.phase {
                Phase::Start => {
                    let app_icon = self
                        .app_icon
                        .get_or_insert_with(|| views::load_app_icon(ui.ctx()));
                    views::show_start(ui, i18n, palette, app_icon, &mut actions);
                }
                Phase::Loading { file_name } => views::show_loading(ui, i18n, palette, file_name),
                Phase::OpenError { error } => {
                    views::show_open_error(ui, i18n, palette, error, &mut actions)
                }
                Phase::Reading { index, chapter } => {
                    let texts = ReaderTexts {
                        next_chapter: i18n.tr("reader.next_chapter"),
                        prev_chapter: i18n.tr("reader.prev_chapter"),
                        end_of_book: i18n.tr("reader.end_of_book"),
                        image_unavailable: i18n.tr("reader.image_unavailable"),
                    };
                    let has_prev = *chapter > 0;
                    let has_next = *chapter + 1 < index.chapters.len();
                    let output = reader(ui, &texts, has_prev, has_next, input_enabled);
                    if output.auto_scroll_finished {
                        let mut prefs = state.prefs.clone();
                        prefs.auto_scroll = false;
                        actions.push(Action::SetPreferences(prefs));
                    }
                    reader_output_to_actions(output, &mut actions);
                }
            });

        if let Some(rect) = docked_rect {
            sidebar::show_resize_handle(&ctx, rect, &state, self, &mut actions);
        }
        if overlay_visible {
            if let Some(index) = sidebar_index {
                sidebar::show_overlay(&ctx, content_region, index, &state, self, &mut actions);
            }
        } else {
            self.overlay_was_shown = false;
        }

        if matches!(state.phase, Phase::Reading { .. }) && !overlay_visible {
            speech::chapter_slider(
                &ctx,
                central.response.rect,
                &state,
                self.speech.playback == crate::tts::Playback::Idle,
                &mut self.volume_overlay_drag,
                &mut actions,
            );
        } else {
            self.volume_overlay_drag = false;
        }

        if let Some(notice) = state.notice {
            let top = if matches!(state.phase, Phase::Start) {
                24.0
            } else {
                header_bottom + 10.0
            };
            views::show_notice(&ctx, top, i18n, palette, notice, &mut actions);
        }

        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            views::show_drop_overlay(&ctx, i18n, palette);
        }

        actions
    }
}

/// Choose the file to open from a drop: first `.epub` (case-insensitive),
/// otherwise the first dropped file.
pub(crate) fn pick_dropped_path(paths: &[PathBuf]) -> Option<PathBuf> {
    paths
        .iter()
        .find(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("epub"))
        })
        .or_else(|| paths.first())
        .cloned()
}

fn reader_output_to_actions(output: ReaderOutput, actions: &mut Vec<Action>) {
    if let Some(target) = output.link_clicked {
        actions.push(Action::Jump(target));
    }
    if output.prev_clicked {
        actions.push(Action::PrevChapter);
    }
    if output.next_clicked {
        actions.push(Action::NextChapter);
    }
    if output.anchor_missing {
        actions.push(Action::AnchorMissing);
    }
    if output.position_reset {
        actions.push(Action::PositionReset);
    }
}

/// Native file chooser. Blocking: call from a worker thread, not the UI thread.
pub fn pick_epub_file() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("EPUB", &["epub"])
        .pick_file()
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn dropped_file_prefers_first_epub() {
        let paths = vec![
            PathBuf::from("C:/tmp/notes.txt"),
            PathBuf::from("C:/tmp/Book.EPUB"),
            PathBuf::from("C:/tmp/other.epub"),
        ];
        assert_eq!(
            pick_dropped_path(&paths),
            Some(PathBuf::from("C:/tmp/Book.EPUB"))
        );
        let fallback = vec![PathBuf::from("C:/tmp/cover.png")];
        assert_eq!(
            pick_dropped_path(&fallback),
            Some(PathBuf::from("C:/tmp/cover.png"))
        );
        assert_eq!(pick_dropped_path(&[]), None);
    }

    #[test]
    fn reader_output_converts_to_actions() {
        let mut actions = Vec::new();
        reader_output_to_actions(
            ReaderOutput {
                link_clicked: Some(crate::model::Target::new("a.xhtml", Some("x".into()))),
                prev_clicked: true,
                next_clicked: true,
                auto_scroll_finished: false,
                anchor_missing: true,
                position_reset: true,
            },
            &mut actions,
        );
        assert_eq!(actions.len(), 5);
        assert!(matches!(actions[0], Action::Jump(_)));
        assert_eq!(actions[1], Action::PrevChapter);
        assert_eq!(actions[2], Action::NextChapter);
        assert_eq!(actions[3], Action::AnchorMissing);
        assert_eq!(actions[4], Action::PositionReset);
    }
}
