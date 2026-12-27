use super::{
    ChapterRequest, Notice, ReaderApp, ReadingPosition, Severity, StartPosition, WorkerResult,
};
use crate::tts::{
    self,
    dictionary::{self, Rule},
    sentence::Sentence,
    voices, Command, Control, Event, Playback,
};
use std::sync::{atomic::Ordering, Arc};
use std::time::{Duration, Instant};

/// Speech that waits for a chapter load to finish (automatic continuation).
pub(super) struct PendingSpeech {
    pub paused: bool,
}

pub(super) struct Session {
    control: Arc<Control>,
    /// Full sentence list the worker indexes into; `current` is the absolute
    /// sentence index being played.
    sentences: Arc<[Sentence]>,
    #[allow(dead_code)]
    base: usize,
    current: usize,
    pub(super) preview: bool,
    /// Continue with the next chapter after the last sentence.
    continues: bool,
}

impl Session {
    pub(super) fn set_volume(&self, percent: u32) {
        self.control.set_volume(percent);
    }
}

impl ReaderApp {
    pub(super) fn scan_voices(&mut self) {
        if self.chrome.speech.scanning {
            return;
        }
        self.chrome.speech.scanning = true;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let catalog = match std::env::current_exe() {
                Ok(exe) => voices::scan(&exe.with_file_name("tts")),
                Err(_) => voices::Catalog {
                    unavailable: Some("tts.error_engine"),
                    ..Default::default()
                },
            };
            let missing = !catalog.root.join("languages").is_dir();
            let _ = tx.send(WorkerResult::Voices(catalog, missing));
            ctx.request_repaint();
        });
    }

    pub(super) fn voices_loaded(&mut self, catalog: voices::Catalog) {
        self.chrome.speech.scanning = false;
        if let ([voice], None) = (catalog.voices.as_slice(), &self.data.preferences.voice_id) {
            self.data.preferences.voice_id = Some(voice.id.clone());
            self.prefs_due = Some(Instant::now() + super::PREFS_SAVE_DELAY);
        }
        self.chrome.speech.catalog = catalog;
        if let Some(book) = &self.view.book {
            let book_id = book.index.id.clone();
            let language = book.book.language().map(str::to_owned);
            self.apply_book_voice(&book_id, language.as_deref());
        }
    }

    /// Apply the voice stored for this book, else suggest an installed voice
    /// matching the book language. The global preference and other book
    /// choices stay untouched; a stored missing id is kept.
    pub(super) fn apply_book_voice(&mut self, book_id: &str, language: Option<&str>) {
        let chosen = match self.data.book_voices.get(book_id) {
            Some(saved) => Some(saved.clone()),
            None => voices::suggest_voice(
                &self.chrome.speech.catalog.voices,
                language,
                self.data.preferences.voice_id.as_deref(),
            ),
        };
        let active = chosen.or_else(|| self.data.preferences.voice_id.clone());
        if self.chrome.speech.active_voice_id != active {
            self.chrome.speech.active_voice_id = active;
            self.ctx.request_repaint();
        }
    }

    pub(super) fn dictionary_job(&mut self, update: Option<Vec<Rule>>) {
        if self.persist_locked && update.is_some() {
            self.show_recovery_error();
            return;
        }
        let ui = &mut self.chrome.speech;
        if ui.saving || ui.dictionary_error.is_some() {
            return;
        }
        ui.saving = true;
        let dir = self.storage.data_dir().to_owned();
        let read_only = self.storage.read_only();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let result = match update {
                None => dictionary::load(&dir).map_err(|_| "tts.dictionary_read"),
                Some(_) if read_only => Err("tts.dictionary_write"),
                Some(rules) => dictionary::save(&dir, &rules)
                    .map(|_| rules)
                    .map_err(|_| "tts.dictionary_write"),
            };
            let _ = tx.send(WorkerResult::Dictionary(result));
            ctx.request_repaint();
        });
    }

    pub(super) fn dictionary_loaded(&mut self, result: Result<Vec<Rule>, &'static str>) {
        let ui = &mut self.chrome.speech;
        ui.saving = false;
        match result {
            Ok(rules) => ui.rules = rules,
            Err(key) => {
                if key == "tts.dictionary_read" {
                    ui.dictionary_error = Some(key);
                }
                self.show_notice(Notice::key(0, Severity::Error, key));
            }
        }
    }

    pub(super) fn handle_speech(&mut self) {
        if self.editor.is_some()
            || self.speech.as_ref().is_some_and(|session| {
                if session.preview {
                    !self.chrome.speech_settings_open()
                } else {
                    self.chrome.settings_open()
                }
            })
        {
            self.stop_speech();
        }
        let Some(command) = self.chrome.speech.command.take() else {
            return;
        };
        self.ctx.request_repaint();
        match command {
            Command::Scan => self.scan_voices(),
            Command::Save(rules) => self.dictionary_job(Some(rules)),
            Command::Stop => self.stop_speech(),
            Command::Preview(text, rules) if self.chrome.speech_settings_open() => {
                if dictionary::validate(&rules).is_ok() {
                    self.start_speech(Some((text, rules)));
                }
            }
            Command::Toggle if !self.chrome.settings_open() && self.editor.is_none() => {
                if self.paused_at_chapter_end {
                    // Resume after the chapter-end pause starts the next readable chapter.
                    if !self.continue_with_next_chapter(false) {
                        self.stop_speech();
                    }
                } else if let Some(session) = &self.speech {
                    let was_paused = session.control.paused.fetch_xor(true, Ordering::AcqRel);
                    self.chrome.speech.playback = if was_paused {
                        Playback::Playing
                    } else {
                        Playback::Paused
                    };
                } else {
                    self.start_speech(None);
                }
            }
            Command::StepSentence(delta)
                if !self.chrome.settings_open() && self.editor.is_none() =>
            {
                self.step_speech(delta);
            }
            _ => {}
        }
    }

    fn start_speech(&mut self, sample: Option<(String, Vec<Rule>)>) {
        let preview = sample.is_some();
        if self.speech.is_some()
            || (!preview && self.view.book.is_none())
            || self.view.pending_chapter.is_some()
            || self.view.opening.is_some()
            || self.chrome.speech.saving
        {
            return;
        }
        if self
            .chrome
            .speech
            .selected(&self.data.preferences)
            .is_none()
        {
            return;
        }
        let (sentences, rules, start, continues) = match sample {
            Some((text, rules)) => (tts::sentence::block_sentences(0, &text), rules, 0, false),
            None => {
                let all = self.reader.chapter_sentences();
                // Resume at the last heard sentence while the stored reading
                // position still points to that sentence.
                let saved_speech = self.view.book.as_ref().and_then(|book| {
                    let speech = self.data.speech_positions.get(&book.index.id)?;
                    let reading = self.data.positions.get(&book.index.id)?;
                    if speech.chapter != book.chapter_path || reading.chapter != book.chapter_path {
                        return None;
                    }
                    let speech_index =
                        tts::sentence::sentence_index_at(&all, speech.block, speech.char_offset);
                    let reading_index =
                        tts::sentence::sentence_index_at(&all, reading.block, reading.char_offset);
                    (speech_index < all.len() && speech_index == reading_index)
                        .then_some((speech.block, speech.char_offset))
                });
                let anchor = saved_speech.or_else(|| self.reader.visible_anchor());
                let start = anchor
                    .map(|(block, offset)| tts::sentence::sentence_index_at(&all, block, offset))
                    .unwrap_or(0);
                (all, self.chrome.speech.rules.clone(), start, true)
            }
        };
        if start >= sentences.len() {
            if !preview {
                self.show_notice(Notice::key(0, Severity::Info, "tts.no_text"));
            }
            return;
        }
        self.begin_speech(sentences.into(), start, false, continues, preview, rules);
    }

    /// Shared start path for start, stepping, click/selection and automatic
    /// chapter continuation. Returns false when playback cannot start.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn begin_speech(
        &mut self,
        sentences: Arc<[Sentence]>,
        start: usize,
        paused: bool,
        continues: bool,
        preview: bool,
        rules: Vec<Rule>,
    ) -> bool {
        if self.speech.is_some()
            || sentences.is_empty()
            || start >= sentences.len()
            || (!preview
                && (self.view.book.is_none()
                    || self.view.pending_chapter.is_some()
                    || self.view.opening.is_some()))
            || self.chrome.speech.saving
        {
            return false;
        }
        let Some(voice) = self.chrome.speech.selected(&self.data.preferences).cloned() else {
            return false;
        };
        if self.data.preferences.auto_scroll {
            self.data.preferences.auto_scroll = false;
            self.prefs_due = Some(Instant::now() + super::PREFS_SAVE_DELAY);
        }
        self.pending_speech = None;
        self.paused_at_chapter_end = false;
        self.position_override = None;
        self.speech_manual = false;
        if !preview {
            // A manual scroll before pressing play disabled following; a new
            // playback start always re-arms it.
            self.reader.mark_sentence(None);
        }
        self.speech_seq = self.speech_seq.wrapping_add(1);
        let seq = self.speech_seq;
        let control = Arc::new(Control::default());
        control.set_volume(self.data.preferences.volume);
        control.paused.store(paused, Ordering::Release);
        self.speech = Some(Session {
            preview,
            control: control.clone(),
            sentences: sentences.clone(),
            base: start,
            current: start,
            continues,
        });
        self.chrome.speech.playback = if paused {
            Playback::Paused
        } else {
            Playback::Loading
        };
        let root = self.chrome.speech.catalog.root.clone();
        let pauses = tts::Pauses::from(&self.data.preferences);
        let rate = self.data.preferences.speech_rate;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            tts::run(
                &root,
                voice,
                sentences,
                rules,
                pauses,
                rate,
                start,
                &control,
                |event| {
                    let _ = tx.send(WorkerResult::Speech(seq, event));
                    ctx.request_repaint();
                },
            );
        });
        true
    }

    /// Stop the worker and clear the highlight; keeps the sleep timer and
    /// remembers the last heard sentence as reading position.
    fn halt_speech(&mut self) {
        self.paused_at_chapter_end = false;
        if let Some(session) = self.speech.take() {
            session.control.stopped.store(true, Ordering::Release);
            if !session.preview {
                if !self.speech_manual {
                    if let (Some(sentence), Some(book)) =
                        (self.reader.marked_sentence().cloned(), &self.view.book)
                    {
                        self.position_override = Some(ReadingPosition {
                            book_id: book.index.id.clone(),
                            chapter: book.chapter_path.clone(),
                            block: sentence.block,
                            char_offset: sentence.start,
                        });
                    }
                }
                self.reader.mark_sentence(None);
            }
            self.speech_manual = false;
            self.chrome.speech.playback = Playback::Idle;
            self.ctx.request_repaint();
        }
    }

    pub(super) fn stop_speech(&mut self) {
        self.halt_speech();
        self.paused_at_chapter_end = false;
        self.speech_manual = false;
        self.chrome.speech.cancel_sleep_timer();
        self.pending_speech = None;
    }

    /// Pause at the last sentence of the chapter without loading or advancing.
    fn pause_at_chapter_end(&mut self) {
        let Some(session) = self.speech.as_ref() else {
            return;
        };
        session.control.paused.store(true, Ordering::Release);
        self.paused_at_chapter_end = true;
        self.chrome.speech.playback = Playback::Paused;
        self.show_notice(Notice::key(0, Severity::Info, "header.sleep_chapter_done"));
        self.ctx.request_repaint();
    }

    /// Finish the current chapter and continue in the next one.
    fn continue_with_next_chapter(&mut self, paused: bool) -> bool {
        let Some(book) = &self.view.book else {
            return false;
        };
        let next = book.chapter_idx + 1;
        if next >= book.index.chapters.len() {
            return false;
        }
        let deadline = self.chrome.speech.sleep_deadline;
        self.stop_speech();
        self.request_chapter(ChapterRequest {
            index: next,
            start: StartPosition::ChapterStart,
        });
        self.pending_speech = Some(PendingSpeech { paused });
        self.chrome.speech.sleep_deadline = deadline;
        true
    }

    /// Start speech automatically after the next chapter has been installed.
    /// Chapters without readable sentences are skipped until one has text.
    pub(super) fn finish_pending_speech(&mut self) {
        let Some(pending) = self.pending_speech.take() else {
            return;
        };
        let sentences: Arc<[Sentence]> = self.reader.chapter_sentences().into();
        if sentences.is_empty() {
            if !self.continue_with_next_chapter(pending.paused) {
                self.stop_speech();
            }
            return;
        }
        let rules = self.chrome.speech.rules.clone();
        if !self.begin_speech(sentences, 0, pending.paused, true, false, rules) {
            self.show_notice(Notice::key(0, Severity::Info, "header.no_voice"));
        }
    }

    fn step_speech(&mut self, delta: i32) {
        let (paused, continues, sentences, target) = {
            let Some(session) = self.speech.as_ref().filter(|session| !session.preview) else {
                return;
            };
            let target = session.current as i64 + i64::from(delta);
            if target < 0 {
                return;
            }
            let paused = session.control.paused.load(Ordering::Acquire)
                || self.chrome.speech.playback == Playback::Paused;
            (paused, session.continues, session.sentences.clone(), target)
        };
        let len = sentences.len();
        if target as usize >= len {
            if delta > 0 {
                if continues {
                    self.continue_with_next_chapter(paused);
                } else {
                    // Selections and samples never spill into the next chapter.
                    self.stop_speech();
                }
            }
            return;
        }
        self.halt_speech();
        let rules = self.chrome.speech.rules.clone();
        self.begin_speech(sentences, target as usize, paused, continues, false, rules);
    }

    /// Start read-aloud at an arbitrary text position of the current chapter.
    pub(super) fn speak_from(&mut self, block: usize, offset: usize) {
        if self.view.book.is_none()
            || self.view.pending_chapter.is_some()
            || self.view.opening.is_some()
        {
            return;
        }
        if self
            .chrome
            .speech
            .selected(&self.data.preferences)
            .is_none()
        {
            self.show_notice(Notice::key(0, Severity::Info, "header.no_voice"));
            return;
        }
        let sentences: Arc<[Sentence]> = self.reader.chapter_sentences().into();
        let start = tts::sentence::sentence_index_at(&sentences, block, offset);
        if start >= sentences.len() {
            self.show_notice(Notice::key(0, Severity::Info, "tts.no_text"));
            return;
        }
        self.close_sidebar_if_overlay();
        self.stop_speech();
        let rules = self.chrome.speech.rules.clone();
        self.begin_speech(sentences, start, false, true, false, rules);
    }

    /// Read aloud only the currently selected text, then stop.
    pub(super) fn speak_selection(&mut self) {
        if self.view.book.is_none()
            || self.view.pending_chapter.is_some()
            || self.view.opening.is_some()
        {
            return;
        }
        let sentences: Arc<[Sentence]> = self.reader.selection_sentences().into();
        if sentences.is_empty() {
            return;
        }
        if self
            .chrome
            .speech
            .selected(&self.data.preferences)
            .is_none()
        {
            self.show_notice(Notice::key(0, Severity::Info, "header.no_voice"));
            return;
        }
        self.close_sidebar_if_overlay();
        self.stop_speech();
        let rules = self.chrome.speech.rules.clone();
        self.begin_speech(sentences, 0, false, false, false, rules);
    }

    /// Pause playback when the sleep timer expires; a pending chapter
    /// continuation starts paused instead.
    pub(super) fn update_sleep_timer(&mut self, now: Instant) {
        let Some(remaining) = self.chrome.speech.sleep_remaining(now) else {
            return;
        };
        if !remaining.is_zero() {
            self.ctx
                .request_repaint_after(remaining.min(Duration::from_secs(1)));
            return;
        }
        self.chrome.speech.cancel_sleep_timer();
        if let Some(session) = &self.speech {
            if !session.preview {
                session.control.paused.store(true, Ordering::Release);
                self.chrome.speech.playback = Playback::Paused;
                self.show_notice(Notice::key(0, Severity::Info, "header.sleep_done"));
            }
        } else if let Some(pending) = &mut self.pending_speech {
            pending.paused = true;
            self.show_notice(Notice::key(0, Severity::Info, "header.sleep_done"));
        }
        self.ctx.request_repaint();
    }

    pub(super) fn speech_event(&mut self, seq: u64, event: Event) {
        if self.speech_seq != seq || self.speech.is_none() {
            return;
        }
        if self.paused_at_chapter_end {
            // Late worker events after the chapter-end pause must not advance or resume.
            if let Event::Failed(key) = event {
                self.stop_speech();
                self.show_notice(Notice::key(0, Severity::Error, key));
            }
            return;
        }
        match event {
            Event::SegmentStarted(index) => {
                let (preview, sentence) = match self.speech.as_mut() {
                    Some(session) => {
                        let Some(sentence) = session.sentences.get(index).cloned() else {
                            return;
                        };
                        session.current = index;
                        (session.preview, sentence)
                    }
                    None => return,
                };
                if preview {
                    return;
                }
                self.reader.mark_sentence(Some(&sentence));
                if let Some(book) = &self.view.book {
                    let position = ReadingPosition {
                        book_id: book.index.id.clone(),
                        chapter: book.chapter_path.clone(),
                        block: sentence.block,
                        char_offset: sentence.start,
                    };
                    if self.data.speech_positions.get(&book.index.id) != Some(&position) {
                        self.data
                            .speech_positions
                            .insert(book.index.id.clone(), position);
                        self.position_due = Some(Instant::now() + super::POSITION_SAVE_DELAY);
                        self.ctx.request_repaint();
                    }
                }
            }
            Event::Buffering | Event::Playing => {
                let Some(session) = self.speech.as_ref() else {
                    return;
                };
                if !session.control.paused.load(Ordering::Acquire) {
                    self.chrome.speech.playback = if event == Event::Playing {
                        Playback::Playing
                    } else {
                        Playback::Buffering
                    };
                }
            }
            Event::Finished => {
                let (preview, continues, paused) = match self.speech.as_ref() {
                    Some(session) => (
                        session.preview,
                        session.continues,
                        session.control.paused.load(Ordering::Acquire)
                            || self.chrome.speech.playback == Playback::Paused,
                    ),
                    None => return,
                };
                if !preview && continues && !self.chrome.settings_open() && self.editor.is_none() {
                    if self.chrome.speech.sleep_at_chapter_end {
                        let has_next =
                            self.view.book.as_ref().is_some_and(|book| {
                                book.chapter_idx + 1 < book.index.chapters.len()
                            });
                        if has_next {
                            self.chrome.speech.cancel_sleep_timer();
                            self.pause_at_chapter_end();
                            return;
                        }
                    } else if self.data.preferences.auto_chapter
                        && self.continue_with_next_chapter(paused)
                    {
                        return;
                    }
                }
                self.stop_speech();
            }
            Event::Failed(key) => {
                self.stop_speech();
                self.show_notice(Notice::key(0, Severity::Error, key));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{open_book_worker, LibraryResult};
    use crate::model::ReadingPosition;
    use crate::reader::ReaderView;
    use crate::settings::Storage;
    use std::time::Duration;

    #[test]
    fn reading_shortcuts_start_pause_resume_and_stop() {
        let dir = std::env::temp_dir().join(format!("reader-keys-{}", std::process::id()));
        let ctx = egui::Context::default();
        let mut app =
            ReaderApp::with_storage(ctx.clone(), Storage::with_paths(&dir, Some(&dir)), None);
        let WorkerResult::Library(result) = app.rx.recv_timeout(Duration::from_secs(10)).unwrap()
        else {
            panic!()
        };
        app.finish_library(result);
        let press = |app: &mut ReaderApp, key: egui::Key| {
            let raw = egui::RawInput {
                events: vec![
                    egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers {
                            ctrl: true,
                            ..egui::Modifiers::NONE
                        },
                    },
                    egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: false,
                        repeat: false,
                        modifiers: egui::Modifiers {
                            ctrl: true,
                            ..egui::Modifiers::NONE
                        },
                    },
                ],
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| app.handle_shortcuts(ui.ctx()));
            out.textures_delta.clear();
        };

        press(&mut app, egui::Key::R);
        assert!(matches!(
            app.chrome.speech.command.take(),
            Some(Command::Toggle)
        ));
        press(&mut app, egui::Key::P);
        assert!(
            app.chrome.speech.command.is_none(),
            "pause needs active speech"
        );
        press(&mut app, egui::Key::S);
        assert!(matches!(
            app.chrome.speech.command.take(),
            Some(Command::Stop)
        ));

        let control = Arc::new(Control::default());
        app.speech = Some(Session {
            preview: false,
            control: control.clone(),
            sentences: Arc::from([]),
            base: 0,
            current: 0,
            continues: false,
        });
        app.speech_seq = 1;
        app.chrome.speech.playback = Playback::Playing;
        let mut prefs = app.data.preferences.clone();
        prefs.volume = 37;
        app.apply_preferences(prefs);
        assert_eq!(control.volume.load(Ordering::Relaxed), 37);
        press(&mut app, egui::Key::ArrowUp);
        assert_eq!(app.data.preferences.volume, 42);
        assert_eq!(control.volume.load(Ordering::Relaxed), 42);
        press(&mut app, egui::Key::ArrowDown);
        assert_eq!(app.data.preferences.volume, 37);
        let mut prefs = app.data.preferences.clone();
        prefs.volume = 98;
        app.apply_preferences(prefs);
        press(&mut app, egui::Key::ArrowUp);
        assert_eq!(app.data.preferences.volume, 100);
        press(&mut app, egui::Key::ArrowUp);
        assert_eq!(app.data.preferences.volume, 100);
        let mut prefs = app.data.preferences.clone();
        prefs.volume = 3;
        app.apply_preferences(prefs);
        press(&mut app, egui::Key::ArrowDown);
        assert_eq!(app.data.preferences.volume, 0);
        press(&mut app, egui::Key::R);
        assert!(app.chrome.speech.command.is_none(), "start only when idle");
        press(&mut app, egui::Key::P);
        assert!(matches!(app.chrome.speech.command, Some(Command::Toggle)));
        app.handle_speech();
        assert!(control.paused.load(Ordering::Acquire));
        assert_eq!(app.chrome.speech.playback, Playback::Paused);
        press(&mut app, egui::Key::P);
        assert!(matches!(app.chrome.speech.command, Some(Command::Toggle)));
        app.handle_speech();
        assert!(!control.paused.load(Ordering::Acquire));
        assert_eq!(app.chrome.speech.playback, Playback::Playing);
        press(&mut app, egui::Key::S);
        assert!(matches!(app.chrome.speech.command, Some(Command::Stop)));
        app.handle_speech();
        assert!(control.stopped.load(Ordering::Acquire));
        assert!(app.speech.is_none());
        assert_eq!(app.chrome.speech.playback, Playback::Idle);
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn stale_speech_cannot_end_a_new_session_or_replace_missing_voice() {
        let dir = std::env::temp_dir().join(format!("reader-session-{}", std::process::id()));
        let mut app = ReaderApp::with_storage(
            egui::Context::default(),
            Storage::with_paths(&dir, Some(&dir)),
            None,
        );
        let WorkerResult::Library(result) = app.rx.recv_timeout(Duration::from_secs(10)).unwrap()
        else {
            panic!()
        };
        app.finish_library(result);
        app.data.preferences.voice_id = Some("english/removed".into());
        app.voices_loaded(voices::Catalog {
            voices: vec![voices::Voice {
                id: "english/alba".into(),
                language: "english".into(),
                name: "alba".into(),
                path: dir.clone(),
            }],
            ..Default::default()
        });
        assert!(app.chrome.speech.selected(&app.data.preferences).is_none());
        let control = Arc::new(Control::default());
        app.speech = Some(Session {
            preview: false,
            control: control.clone(),
            sentences: Arc::from([]),
            base: 0,
            current: 0,
            continues: false,
        });
        app.speech_seq = 2;
        app.chrome.speech.playback = Playback::Playing;
        app.speech_event(1, Event::Failed("tts.error_engine"));
        assert_eq!(app.chrome.speech.playback, Playback::Playing);
        app.chrome.open_settings();
        app.handle_speech();
        assert!(control.stopped.load(Ordering::Acquire));
        app.speech_event(2, Event::Playing);
        assert_eq!(app.chrome.speech.playback, Playback::Idle);
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sleep_timer_pauses_active_playback_and_is_cancelled_by_stop() {
        let dir = std::env::temp_dir().join(format!("reader-timer-{}", std::process::id()));
        let mut app = ReaderApp::with_storage(
            egui::Context::default(),
            Storage::with_paths(&dir, Some(&dir)),
            None,
        );
        let WorkerResult::Library(result) = app.rx.recv_timeout(Duration::from_secs(10)).unwrap()
        else {
            panic!()
        };
        app.finish_library(result);
        let control = Arc::new(Control::default());
        app.speech = Some(Session {
            preview: false,
            control: control.clone(),
            sentences: Arc::from([]),
            base: 0,
            current: 0,
            continues: false,
        });
        app.speech_seq = 3;
        app.chrome.speech.playback = Playback::Playing;
        let now = Instant::now();
        app.chrome.speech.start_sleep_timer(now, 5);
        app.update_sleep_timer(now + Duration::from_secs(60));
        assert!(!control.paused.load(Ordering::Acquire));
        assert_eq!(app.chrome.speech.playback, Playback::Playing);
        app.update_sleep_timer(now + Duration::from_secs(5 * 60));
        assert!(control.paused.load(Ordering::Acquire));
        assert_eq!(app.chrome.speech.playback, Playback::Paused);
        assert!(app.chrome.speech.sleep_deadline.is_none());
        assert!(app.notice.is_some(), "timer end is announced");
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn speech_sentence_updates_do_not_undo_search_or_bookmark_jumps_in_chapter() {
        use crate::epub::EpubBook;
        use eframe::App;
        use std::path::PathBuf;

        let dir = std::env::temp_dir().join(format!("reader-speech-jump-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ctx = egui::Context::default();
        let mut app =
            ReaderApp::with_storage(ctx.clone(), Storage::with_paths(&dir, Some(&dir)), None);
        let WorkerResult::Library(result) = app.rx.recv_timeout(Duration::from_secs(10)).unwrap()
        else {
            panic!()
        };
        app.finish_library(result);
        app.data.preferences.sidebar_open = false;
        app.data.preferences.font_size = 20.0;
        app.data.preferences.line_height = 1.6;
        let path = PathBuf::from("tests/fixtures/epub2_nested.epub");
        let book = EpubBook::open(&path).unwrap();
        app.finish_open(path, open_book_worker(book, &app.data.positions).unwrap());
        let mut frame = eframe::Frame::_new_kittest();
        let mut render = |app: &mut ReaderApp, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(380.0, 260.0),
                )),
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| app.ui(ui, &mut frame))
                .drop_without_applying_deltas();
        };
        for _ in 0..3 {
            render(&mut app, Vec::new());
        }
        let origin = app.reader.current_position().expect("chapter loaded");
        let parsed = app.reader.parsed();
        let search_block = parsed
            .blocks
            .iter()
            .position(|b| b.plain_text.contains("EPUB2-ZIELSATZ-UNTERKAPITEL"))
            .expect("search target paragraph");
        let bookmark_block = parsed
            .blocks
            .iter()
            .position(|b| b.plain_text.contains("zweiter Absatz"))
            .expect("bookmark target paragraph");
        assert_ne!(search_block, bookmark_block);

        let control = Arc::new(Control::default());
        let sentences: Arc<[Sentence]> = app.reader.speech_sentences().into();
        assert!(
            sentences.len() >= 3,
            "need several sentences to report new ones"
        );
        app.speech = Some(Session {
            preview: false,
            control: control.clone(),
            sentences,
            base: 0,
            current: 0,
            continues: true,
        });
        app.speech_seq = 11;
        app.chrome.speech.playback = Playback::Playing;
        app.speech_event(11, Event::Playing);
        app.speech_event(11, Event::SegmentStarted(0));
        render(&mut app, Vec::new());
        assert_eq!(app.chrome.speech.playback, Playback::Playing);

        // Both the search panel and the bookmarks panel hand a ReadingPosition
        // to `destination`, which `ui` applies via `go_to_position`.
        let in_chapter = |block: usize| ReadingPosition {
            book_id: origin.book_id.clone(),
            chapter: origin.chapter.clone(),
            block,
            char_offset: 0,
        };
        app.chrome.destination = Some(in_chapter(search_block));
        render(&mut app, Vec::new());
        render(&mut app, Vec::new());
        let search_pos = app.reader.current_position().unwrap();
        assert_ne!(search_pos, origin, "search jump moves within the chapter");
        assert_eq!(search_pos.chapter, origin.chapter);
        assert_eq!(
            app.data.positions.get(&origin.book_id),
            Some(&search_pos),
            "search jump stays the stored reading position"
        );
        app.speech_event(11, Event::SegmentStarted(1));
        render(&mut app, Vec::new());
        render(&mut app, Vec::new());
        assert_eq!(
            app.reader.current_position().as_ref(),
            Some(&search_pos),
            "new sentence during playback must not undo the search jump"
        );
        assert_eq!(
            app.data.positions.get(&origin.book_id),
            Some(&search_pos),
            "speech must not overwrite the deliberate search jump"
        );

        app.chrome.speech.command = Some(Command::Toggle);
        app.handle_speech();
        assert!(control.paused.load(Ordering::Acquire));
        assert_eq!(app.chrome.speech.playback, Playback::Paused);
        app.chrome.destination = Some(in_chapter(bookmark_block));
        render(&mut app, Vec::new());
        render(&mut app, Vec::new());
        let bookmark_pos = app.reader.current_position().unwrap();
        assert_ne!(
            bookmark_pos, search_pos,
            "bookmark jump moves within the chapter"
        );
        assert_eq!(bookmark_pos.chapter, origin.chapter);
        app.speech_event(11, Event::SegmentStarted(2));
        app.speech_event(11, Event::Playing);
        render(&mut app, Vec::new());
        render(&mut app, Vec::new());
        assert_eq!(
            app.reader.current_position().as_ref(),
            Some(&bookmark_pos),
            "new sentence while paused must not undo the bookmark jump"
        );
        assert_eq!(
            app.data.positions.get(&origin.book_id),
            Some(&bookmark_pos),
            "stored position keeps the bookmark jump"
        );
        assert_eq!(app.chrome.speech.playback, Playback::Paused);
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn open_fixture(name: &str) -> (ReaderApp, std::path::PathBuf, String) {
        use crate::epub::EpubBook;
        use std::path::PathBuf;
        let dir = std::env::temp_dir().join(format!("reader-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = ReaderApp::with_storage(
            egui::Context::default(),
            Storage::with_paths(&dir, Some(&dir)),
            None,
        );
        let WorkerResult::Library(result) = app.rx.recv_timeout(Duration::from_secs(10)).unwrap()
        else {
            panic!()
        };
        app.finish_library(result);
        let path = PathBuf::from("tests/fixtures/epub2_nested.epub");
        let book = EpubBook::open(&path).unwrap();
        let id = book.index().id.clone();
        app.finish_open(path, open_book_worker(book, &app.data.positions).unwrap());
        (app, dir, id)
    }

    fn wait_chapter(app: &mut ReaderApp) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.view.pending_chapter.is_some() {
            assert!(Instant::now() < deadline, "chapter load timed out");
            app.handle_worker_results();
            std::thread::sleep(Duration::from_millis(5));
        }
        app.handle_worker_results();
    }

    fn pump(
        ctx: &egui::Context,
        app: &mut ReaderApp,
        frame: &mut eframe::Frame,
        events: Vec<egui::Event>,
    ) {
        use eframe::App;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(380.0, 260.0),
            )),
            events,
            ..Default::default()
        };
        ctx.run_ui(input, |ui| app.ui(ui, frame))
            .drop_without_applying_deltas();
    }

    fn english_catalog(dir: &std::path::Path) -> voices::Catalog {
        voices::Catalog {
            voices: vec![voices::Voice {
                id: "english/alba".into(),
                language: "english".into(),
                name: "alba".into(),
                path: dir.to_path_buf(),
            }],
            root: dir.to_path_buf(),
            ..Default::default()
        }
    }

    #[test]
    fn absolute_sentence_events_mark_hearing_position_and_respect_manual_jump() {
        let (mut app, dir, book_id) = open_fixture("speech-abs");
        let sentences: Arc<[Sentence]> = app.reader.chapter_sentences().into();
        assert!(sentences.len() >= 3);
        let first = sentences[0].clone();
        let third = sentences[2].clone();
        let control = Arc::new(Control::default());
        app.speech = Some(Session {
            preview: false,
            control: control.clone(),
            sentences: sentences.clone(),
            base: 1,
            current: 1,
            continues: true,
        });
        app.speech_seq = 21;
        app.chrome.speech.playback = Playback::Playing;

        app.speech_event(21, Event::SegmentStarted(2));
        assert_eq!(
            app.speech.as_ref().unwrap().current,
            2,
            "SegmentStarted carries the absolute sentence index"
        );
        assert_eq!(app.reader.marked_sentence(), Some(&third));
        let chapter = app.view.book.as_ref().unwrap().chapter_path.clone();
        let heard = ReadingPosition {
            book_id: book_id.clone(),
            chapter: chapter.clone(),
            block: third.block,
            char_offset: third.start,
        };
        assert_eq!(app.data.speech_positions.get(&book_id), Some(&heard));
        assert!(app.capture_reader_position());
        assert_eq!(app.data.positions.get(&book_id), Some(&heard));

        // A deliberate jump while read-aloud runs must not be overwritten by
        // later sentence marks; the hearing position still advances.
        let jump = ReadingPosition {
            book_id: book_id.clone(),
            chapter: chapter.clone(),
            block: third.block,
            char_offset: third.end,
        };
        app.go_to_position(jump.clone());
        app.speech_event(21, Event::SegmentStarted(0));
        assert_eq!(app.reader.marked_sentence(), Some(&first));
        assert_eq!(
            app.data.speech_positions.get(&book_id),
            Some(&ReadingPosition {
                book_id: book_id.clone(),
                chapter: chapter.clone(),
                block: first.block,
                char_offset: first.start,
            })
        );
        app.capture_reader_position();
        assert_eq!(
            app.data.positions.get(&book_id),
            Some(&jump),
            "manual jump is the stored reading position"
        );
        app.stop_speech();
        app.capture_reader_position();
        assert_eq!(
            app.data.positions.get(&book_id),
            Some(&jump),
            "stopping keeps the deliberate jump"
        );
        assert!(control.stopped.load(Ordering::Acquire));
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn preview_never_marks_or_stores_book_positions() {
        let (mut app, dir, book_id) = open_fixture("speech-preview");
        app.capture_reader_position();
        let sentences: Arc<[Sentence]> =
            tts::sentence::block_sentences(0, "Vorschau Satz eins. Vorschau Satz zwei.").into();
        let control = Arc::new(Control::default());
        app.speech = Some(Session {
            preview: true,
            control: control.clone(),
            sentences,
            base: 0,
            current: 0,
            continues: false,
        });
        app.speech_seq = 22;
        app.chrome.speech.playback = Playback::Playing;
        let positions_before = app.data.positions.get(&book_id).cloned();
        assert!(positions_before.is_some());
        app.speech_event(22, Event::SegmentStarted(0));
        assert!(app.reader.marked_sentence().is_none());
        assert!(!app.data.speech_positions.contains_key(&book_id));
        app.stop_speech();
        assert!(app.position_override.is_none());
        app.capture_reader_position();
        assert_eq!(
            app.data.positions.get(&book_id),
            positions_before.as_ref(),
            "preview must not change the book position"
        );
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn selection_step_never_enters_next_chapter_and_end_stops() {
        let (mut app, dir, _) = open_fixture("speech-selection");
        let all: Vec<Sentence> = app.reader.chapter_sentences();
        assert!(all.len() >= 3);
        let selection: Arc<[Sentence]> = vec![all[1].clone(), all[2].clone()].into();
        let control = Arc::new(Control::default());
        app.speech = Some(Session {
            preview: false,
            control: control.clone(),
            sentences: selection,
            base: 0,
            current: 1,
            continues: false,
        });
        app.speech_seq = 23;
        app.chrome.speech.playback = Playback::Playing;
        app.chrome.speech.command = Some(Command::StepSentence(1));
        app.handle_speech();
        assert!(app.speech.is_none(), "selection ends at its last sentence");
        assert!(app.chrome.speech.playback == Playback::Idle);
        assert!(app.view.pending_chapter.is_none());
        assert!(app.pending_speech.is_none());
        let chapter_idx = app.view.book.as_ref().unwrap().chapter_idx;
        assert_eq!(chapter_idx, 0, "selection must not load the next chapter");
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn automatic_continuation_crosses_two_chapters_preserves_timer_and_skips_empty() {
        let (mut app, dir, _) = open_fixture("speech-continue");
        let sentences: Arc<[Sentence]> = app.reader.chapter_sentences().into();
        assert!(!sentences.is_empty());
        let now = Instant::now();
        app.chrome.speech.start_sleep_timer(now, 10);
        let deadline = app.chrome.speech.sleep_deadline;
        let control = Arc::new(Control::default());
        app.speech = Some(Session {
            preview: false,
            control: control.clone(),
            sentences: sentences.clone(),
            base: 0,
            current: sentences.len() - 1,
            continues: true,
        });
        app.speech_seq = 24;
        app.chrome.speech.playback = Playback::Playing;

        app.speech_event(24, Event::Finished);
        assert!(control.stopped.load(Ordering::Acquire));
        assert!(app.speech.is_none());
        assert!(app.pending_speech.is_some());
        assert_eq!(app.view.pending_chapter.as_ref().map(|r| r.index), Some(1));
        assert_eq!(
            app.chrome.speech.sleep_deadline, deadline,
            "sleep timer survives the chapter change"
        );
        wait_chapter(&mut app);
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 1);
        assert!(app.pending_speech.is_none());

        // A second finished playback reaches the following chapter as well.
        let sentences2: Arc<[Sentence]> = app.reader.chapter_sentences().into();
        let control2 = Arc::new(Control::default());
        app.speech = Some(Session {
            preview: false,
            control: control2.clone(),
            sentences: sentences2.clone(),
            base: 0,
            current: sentences2.len() - 1,
            continues: true,
        });
        app.speech_seq = 25;
        app.chrome.speech.playback = Playback::Playing;
        app.chrome.speech.sleep_deadline = deadline;
        app.speech_event(25, Event::Finished);
        wait_chapter(&mut app);
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 2);
        assert!(app.pending_speech.is_none());

        // At the end of the book the chain stops instead of loading again.
        let sentences3: Arc<[Sentence]> = app.reader.chapter_sentences().into();
        app.speech = Some(Session {
            preview: false,
            control: Arc::new(Control::default()),
            sentences: sentences3.clone(),
            base: 0,
            current: sentences3.len() - 1,
            continues: true,
        });
        app.speech_seq = 26;
        app.chrome.speech.playback = Playback::Playing;
        app.speech_event(26, Event::Finished);
        assert!(app.view.pending_chapter.is_none());
        assert!(app.pending_speech.is_none());
        assert!(app.speech.is_none());

        // An empty current chapter is skipped to the next readable one.
        app.view.book.as_mut().unwrap().chapter_idx = 0;
        app.reader = ReaderView::new();
        app.pending_speech = Some(PendingSpeech { paused: false });
        app.finish_pending_speech();
        assert_eq!(app.view.pending_chapter.as_ref().map(|r| r.index), Some(1));
        wait_chapter(&mut app);
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 1);
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sleep_timer_pauses_pending_load_and_loading_playback_and_resumes() {
        let (mut app, dir, _) = open_fixture("speech-timer-load");
        let now = Instant::now();
        app.pending_speech = Some(PendingSpeech { paused: false });
        app.chrome.speech.start_sleep_timer(now, 5);
        app.update_sleep_timer(now + Duration::from_secs(5 * 60));
        assert_eq!(
            app.pending_speech.as_ref().map(|p| p.paused),
            Some(true),
            "timer pauses a waiting chapter continuation"
        );
        assert!(app.chrome.speech.sleep_deadline.is_none());
        assert!(app.notice.is_some());

        let control = Arc::new(Control::default());
        let sentences: Arc<[Sentence]> = app.reader.chapter_sentences().into();
        app.pending_speech = None;
        app.speech = Some(Session {
            preview: false,
            control: control.clone(),
            sentences,
            base: 0,
            current: 0,
            continues: true,
        });
        app.speech_seq = 27;
        app.chrome.speech.playback = Playback::Loading;
        app.chrome.speech.start_sleep_timer(now, 5);
        app.update_sleep_timer(now + Duration::from_secs(5 * 60));
        assert!(control.paused.load(Ordering::Acquire));
        assert_eq!(app.chrome.speech.playback, Playback::Paused);

        // A worker sentence change while paused keeps it paused.
        app.speech_event(27, Event::SegmentStarted(0));
        app.speech_event(27, Event::Playing);
        assert_eq!(app.chrome.speech.playback, Playback::Paused);

        // Resuming and cancelling the timer work through the normal actions.
        app.chrome.speech.command = Some(Command::Toggle);
        app.handle_speech();
        assert!(!control.paused.load(Ordering::Acquire));
        assert_eq!(app.chrome.speech.playback, Playback::Playing);
        app.chrome.speech.start_sleep_timer(now, 10);
        app.stop_speech();
        assert!(app.chrome.speech.sleep_deadline.is_none());
        assert!(app.speech.is_none());
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn finish_with_chapter_sleep(app: &mut ReaderApp, seq: u64) -> (Arc<Control>, Sentence) {
        app.chrome.speech.start_sleep_chapter();
        let sentences: Arc<[Sentence]> = app.reader.chapter_sentences().into();
        assert!(!sentences.is_empty());
        let last_index = sentences.len() - 1;
        let last = sentences[last_index].clone();
        let control = Arc::new(Control::default());
        app.speech = Some(Session {
            preview: false,
            control: control.clone(),
            sentences,
            base: 0,
            current: last_index,
            continues: true,
        });
        app.speech_seq = seq;
        app.chrome.speech.playback = Playback::Playing;
        app.speech_event(seq, Event::SegmentStarted(last_index));
        app.speech_event(seq, Event::Finished);
        (control, last)
    }

    #[test]
    fn chapter_sleep_pauses_at_end_and_resume_opens_next_readable_chapter_once() {
        let (mut app, dir, book_id) = open_fixture("sleep-chapter");
        let now = Instant::now();
        app.chrome.speech.start_sleep_timer(now, 10);
        app.chrome.speech.start_sleep_chapter();
        assert!(
            app.chrome.speech.sleep_deadline.is_none(),
            "chapter mode replaces the time timer"
        );
        assert!(app.chrome.speech.sleep_at_chapter_end);

        let sentences: Arc<[Sentence]> = app.reader.chapter_sentences().into();
        assert!(sentences.len() >= 2);
        let last_index = sentences.len() - 1;
        let last = sentences[last_index].clone();
        let control = Arc::new(Control::default());
        app.speech = Some(Session {
            preview: false,
            control: control.clone(),
            sentences,
            base: 0,
            current: 0,
            continues: true,
        });
        app.speech_seq = 41;
        app.chrome.speech.playback = Playback::Playing;
        app.speech_event(41, Event::SegmentStarted(last_index));
        app.capture_reader_position();
        let chapter = app.view.book.as_ref().unwrap().chapter_path.clone();
        let heard = ReadingPosition {
            book_id: book_id.clone(),
            chapter,
            block: last.block,
            char_offset: last.start,
        };
        assert_eq!(app.data.speech_positions.get(&book_id), Some(&heard));
        assert_eq!(app.data.positions.get(&book_id), Some(&heard));

        app.speech_event(41, Event::Finished);
        assert!(control.paused.load(Ordering::Acquire));
        assert_eq!(app.chrome.speech.playback, Playback::Paused);
        assert!(app.paused_at_chapter_end);
        assert!(
            !app.chrome.speech.sleep_at_chapter_end,
            "chapter mode is consumed once"
        );
        assert!(app.chrome.speech.sleep_deadline.is_none());
        assert!(
            app.speech.is_some(),
            "paused session stays without reloading"
        );
        assert!(
            app.view.pending_chapter.is_none(),
            "no automatic chapter switch"
        );
        assert!(app.pending_speech.is_none());
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 0);
        assert!(app.notice.is_some());
        assert_eq!(app.reader.marked_sentence(), Some(&last));
        assert_eq!(app.data.speech_positions.get(&book_id), Some(&heard));
        assert_eq!(app.data.positions.get(&book_id), Some(&heard));

        // Late worker events must neither advance nor undo the chapter-end pause.
        app.speech_event(41, Event::SegmentStarted(0));
        app.speech_event(41, Event::Playing);
        app.speech_event(41, Event::Finished);
        assert!(control.paused.load(Ordering::Acquire));
        assert_eq!(app.chrome.speech.playback, Playback::Paused);
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 0);
        assert!(app.view.pending_chapter.is_none());
        assert_eq!(app.speech.as_ref().map(|s| s.current), Some(last_index));
        assert_eq!(app.reader.marked_sentence(), Some(&last));
        assert_eq!(app.data.speech_positions.get(&book_id), Some(&heard));

        // Deliberate resume opens the next chapter and continues playing there.
        app.chrome.speech.command = Some(Command::Toggle);
        app.handle_speech();
        assert!(!app.paused_at_chapter_end);
        assert!(app.speech.is_none());
        assert_eq!(app.pending_speech.as_ref().map(|p| p.paused), Some(false));
        assert_eq!(app.view.pending_chapter.as_ref().map(|r| r.index), Some(1));
        wait_chapter(&mut app);
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 1);
        assert!(app.pending_speech.is_none());

        // The resumed pending speech starts the loaded chapter unpaused.
        app.chrome.speech.catalog = english_catalog(&dir);
        app.data.preferences.voice_id = Some("english/alba".into());
        app.apply_book_voice(&book_id, Some("de"));
        app.pending_speech = Some(PendingSpeech { paused: false });
        app.finish_pending_speech();
        let resumed = app.speech.as_ref().expect("next chapter starts speaking");
        assert_eq!(resumed.current, 0);
        assert!(resumed.continues);
        assert!(!resumed.control.paused.load(Ordering::Acquire));
        assert_ne!(app.chrome.speech.playback, Playback::Paused);
        assert!(!app.chrome.speech.sleep_at_chapter_end);
        app.stop_speech();

        // With the mode consumed, the next chapter continues automatically.
        let next_sentences: Arc<[Sentence]> = app.reader.chapter_sentences().into();
        let control2 = Arc::new(Control::default());
        app.speech = Some(Session {
            preview: false,
            control: control2.clone(),
            sentences: next_sentences,
            base: 0,
            current: 0,
            continues: true,
        });
        app.speech_seq = 142;
        app.chrome.speech.playback = Playback::Playing;
        app.speech_event(142, Event::Finished);
        assert_eq!(app.view.pending_chapter.as_ref().map(|r| r.index), Some(2));
        assert!(!app.paused_at_chapter_end);
        wait_chapter(&mut app);
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 2);
        assert!(app.pending_speech.is_none());
        app.stop_speech();
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn chapter_sleep_cancels_before_end_and_time_timer_replaces_it() {
        let (mut app, dir, _) = open_fixture("sleep-cancel");
        let now = Instant::now();
        app.chrome.speech.start_sleep_chapter();
        app.chrome.speech.cancel_sleep_timer();
        let sentences: Arc<[Sentence]> = app.reader.chapter_sentences().into();
        let control = Arc::new(Control::default());
        app.speech = Some(Session {
            preview: false,
            control: control.clone(),
            sentences: sentences.clone(),
            base: 0,
            current: sentences.len() - 1,
            continues: true,
        });
        app.speech_seq = 43;
        app.chrome.speech.playback = Playback::Playing;
        app.speech_event(43, Event::Finished);
        assert!(!app.paused_at_chapter_end, "cancelled timer does not pause");
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 0);
        assert_eq!(app.view.pending_chapter.as_ref().map(|r| r.index), Some(1));
        assert_eq!(app.pending_speech.as_ref().map(|p| p.paused), Some(false));
        app.stop_speech();

        // A time timer replaces chapter mode and keeps its deadline across the switch.
        app.chrome.speech.start_sleep_chapter();
        app.chrome.speech.start_sleep_timer(now, 5);
        assert!(!app.chrome.speech.sleep_at_chapter_end);
        let deadline = app.chrome.speech.sleep_deadline;
        assert!(deadline.is_some());
        let control = Arc::new(Control::default());
        app.speech = Some(Session {
            preview: false,
            control: control.clone(),
            sentences,
            base: 0,
            current: 0,
            continues: true,
        });
        app.speech_seq = 44;
        app.chrome.speech.playback = Playback::Playing;
        app.speech_event(44, Event::Finished);
        assert_eq!(app.view.pending_chapter.as_ref().map(|r| r.index), Some(1));
        assert!(!app.paused_at_chapter_end);
        assert_eq!(app.chrome.speech.sleep_deadline, deadline);
        app.stop_speech();
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn chapter_sleep_never_pauses_selection_preview_or_book_end() {
        let (mut app, dir, _) = open_fixture("sleep-end");
        let sentences: Arc<[Sentence]> = app.reader.chapter_sentences().into();
        for (seq, preview, continues) in [(45, false, false), (46, true, true)] {
            app.chrome.speech.start_sleep_chapter();
            let control = Arc::new(Control::default());
            app.speech = Some(Session {
                preview,
                control: control.clone(),
                sentences: sentences.clone(),
                base: 0,
                current: 0,
                continues,
            });
            app.speech_seq = seq;
            app.chrome.speech.playback = Playback::Playing;
            app.speech_event(seq, Event::Finished);
            assert!(app.speech.is_none(), "selection/preview stops normally");
            assert_eq!(app.chrome.speech.playback, Playback::Idle);
            assert!(!control.paused.load(Ordering::Acquire));
            assert!(!app.paused_at_chapter_end);
            assert!(app.view.pending_chapter.is_none());
            assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 0);
            assert!(app.chrome.speech.sleep_deadline.is_none());
            assert!(!app.chrome.speech.sleep_at_chapter_end);
        }

        app.request_chapter(ChapterRequest {
            index: 2,
            start: StartPosition::ChapterStart,
        });
        wait_chapter(&mut app);
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 2);
        app.notice = None;
        let last_sentences: Arc<[Sentence]> = app.reader.chapter_sentences().into();
        app.chrome.speech.start_sleep_chapter();
        let control = Arc::new(Control::default());
        app.speech = Some(Session {
            preview: false,
            control: control.clone(),
            sentences: last_sentences.clone(),
            base: 0,
            current: last_sentences.len() - 1,
            continues: true,
        });
        app.speech_seq = 47;
        app.chrome.speech.playback = Playback::Playing;
        app.speech_event(47, Event::Finished);
        assert!(app.speech.is_none());
        assert_eq!(app.chrome.speech.playback, Playback::Idle);
        assert!(!control.paused.load(Ordering::Acquire));
        assert!(!app.paused_at_chapter_end, "no phantom pause at book end");
        assert!(app.view.pending_chapter.is_none());
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 2);
        assert!(app.notice.is_none());
        assert!(app.chrome.speech.sleep_deadline.is_none());
        assert!(!app.chrome.speech.sleep_at_chapter_end);
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn chapter_sleep_pause_is_cleared_by_stop_jump_and_error() {
        let (mut app, dir, book_id) = open_fixture("sleep-clear");
        let first_sentences: Arc<[Sentence]> = app.reader.chapter_sentences().into();

        let (control, _) = finish_with_chapter_sleep(&mut app, 48);
        assert!(app.paused_at_chapter_end);
        app.chrome.speech.command = Some(Command::Stop);
        app.handle_speech();
        assert!(control.stopped.load(Ordering::Acquire));
        assert!(app.speech.is_none());
        assert_eq!(app.chrome.speech.playback, Playback::Idle);
        assert!(!app.paused_at_chapter_end);
        assert!(app.view.pending_chapter.is_none());
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 0);

        let _ = finish_with_chapter_sleep(&mut app, 49);
        assert!(app.paused_at_chapter_end);
        let first = first_sentences[0].clone();
        let jump = ReadingPosition {
            book_id: book_id.clone(),
            chapter: app.view.book.as_ref().unwrap().chapter_path.clone(),
            block: first.block,
            char_offset: first.start,
        };
        app.go_to_position(jump);
        assert!(app.speech.is_none(), "manual jump drops the pending pause");
        assert_eq!(app.chrome.speech.playback, Playback::Idle);
        assert!(!app.paused_at_chapter_end);
        assert!(app.view.pending_chapter.is_none());
        assert_eq!(app.view.book.as_ref().unwrap().chapter_idx, 0);

        let _ = finish_with_chapter_sleep(&mut app, 50);
        assert!(app.paused_at_chapter_end);
        app.speech_event(50, Event::Failed("tts.error_engine"));
        assert!(app.speech.is_none());
        assert_eq!(app.chrome.speech.playback, Playback::Idle);
        assert!(!app.paused_at_chapter_end);
        assert!(app.notice.is_some());
        assert!(app.view.pending_chapter.is_none());
        assert!(app.chrome.speech.sleep_deadline.is_none());
        assert!(!app.chrome.speech.sleep_at_chapter_end);
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn book_voice_wins_over_suggestion_and_late_scan_uses_book_language() {
        let (mut app, dir, book_id) = open_fixture("speech-voices");
        let catalog = || voices::Catalog {
            voices: vec![
                voices::Voice {
                    id: "english/alba".into(),
                    language: "english".into(),
                    name: "alba".into(),
                    path: dir.clone(),
                },
                voices::Voice {
                    id: "german/juergen".into(),
                    language: "german".into(),
                    name: "juergen".into(),
                    path: dir.clone(),
                },
            ],
            ..Default::default()
        };
        app.chrome.speech.catalog = catalog();
        app.data
            .book_voices
            .insert("other-book".into(), "english/alba".into());
        app.data.preferences.voice_id = Some("english/alba".into());
        app.data
            .book_voices
            .insert(book_id.clone(), "german/juergen".into());
        app.apply_book_voice(&book_id, Some("en-US"));
        assert_eq!(
            app.chrome
                .speech
                .selected(&app.data.preferences)
                .map(|v| v.id.as_str()),
            Some("german/juergen"),
            "stored book choice beats language suggestion"
        );
        assert_eq!(
            app.data.preferences.voice_id.as_deref(),
            Some("english/alba"),
            "book voice must not change the global preference"
        );
        assert_eq!(
            app.data.book_voices.get("other-book").map(String::as_str),
            Some("english/alba"),
            "other book choices stay untouched"
        );

        // Late voice scan suggests the book language without touching the
        // global choice or storing a new book entry.
        app.data.book_voices.remove(&book_id);
        app.voices_loaded(catalog());
        assert_eq!(
            app.chrome
                .speech
                .selected(&app.data.preferences)
                .map(|v| v.id.as_str()),
            Some("german/juergen"),
            "book language suggests an installed German voice"
        );
        assert_eq!(
            app.data.preferences.voice_id.as_deref(),
            Some("english/alba"),
            "language suggestion keeps the global preference"
        );
        assert!(!app.data.book_voices.contains_key(&book_id));
        assert_eq!(
            app.data.book_voices.get("other-book").map(String::as_str),
            Some("english/alba")
        );

        // Unknown language or missing stored voice never overwrites silently.
        app.apply_book_voice("unknown", Some("fr"));
        assert_eq!(
            app.chrome
                .speech
                .selected(&app.data.preferences)
                .map(|v| v.id.as_str()),
            Some("english/alba"),
            "unknown language falls back to the global voice"
        );
        app.data
            .book_voices
            .insert("missing-book".into(), "english/removed".into());
        app.apply_book_voice("missing-book", Some("de"));
        assert_eq!(
            app.chrome.speech.active_voice_id.as_deref(),
            Some("english/removed"),
            "stored missing voice is kept for the missing-voice warning"
        );
        assert!(app.chrome.speech.selected(&app.data.preferences).is_none());
        assert_eq!(
            app.data.preferences.voice_id.as_deref(),
            Some("english/alba")
        );
        assert_eq!(
            app.data.book_voices.get("other-book").map(String::as_str),
            Some("english/alba")
        );

        // Selecting a voice in the open book updates only that book's choice.
        app.data
            .book_voices
            .insert(book_id.clone(), "english/alba".into());
        app.apply_book_voice(&book_id, Some("de"));
        assert_eq!(
            app.chrome.speech.active_voice_id.as_deref(),
            Some("english/alba")
        );
        let mut prefs = app.current_preferences();
        prefs.voice_id = Some("german/juergen".into());
        prefs.volume = 41;
        app.apply_ui_preferences(prefs);
        assert_eq!(
            app.data.book_voices.get(&book_id).map(String::as_str),
            Some("german/juergen")
        );
        assert_eq!(
            app.data.book_voices.get("other-book").map(String::as_str),
            Some("english/alba")
        );
        assert_eq!(
            app.data.preferences.voice_id.as_deref(),
            Some("english/alba")
        );
        assert_eq!(app.data.preferences.volume, 41);
        assert_eq!(
            app.chrome.speech.active_voice_id.as_deref(),
            Some("german/juergen")
        );

        // Volume shortcuts use the effective voice and keep the book choice.
        app.adjust_volume(5);
        assert_eq!(app.data.preferences.volume, 46);
        assert_eq!(
            app.data.book_voices.get(&book_id).map(String::as_str),
            Some("german/juergen")
        );
        assert_eq!(
            app.data.preferences.voice_id.as_deref(),
            Some("english/alba")
        );
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn book_voice_switch_back_and_other_settings_keep_global_and_book_choices() {
        let (mut app, dir, book_id) = open_fixture("speech-voice-ui");
        app.chrome.speech.catalog = voices::Catalog {
            voices: vec![
                voices::Voice {
                    id: "english/alba".into(),
                    language: "english".into(),
                    name: "alba".into(),
                    path: dir.clone(),
                },
                voices::Voice {
                    id: "german/juergen".into(),
                    language: "german".into(),
                    name: "juergen".into(),
                    path: dir.clone(),
                },
            ],
            root: dir.clone(),
            ..Default::default()
        };
        app.data.preferences.voice_id = Some("english/alba".into());
        app.data
            .book_voices
            .insert("other-book".into(), "english/alba".into());
        app.data
            .book_voices
            .insert(book_id.clone(), "german/juergen".into());
        app.apply_book_voice(&book_id, Some("de"));
        assert_eq!(
            app.current_preferences().voice_id.as_deref(),
            Some("german/juergen"),
            "settings show the active book voice"
        );

        // Other settings use the effective prefs and keep the book voice.
        let mut prefs = app.current_preferences();
        prefs.volume = 57;
        app.apply_ui_preferences(prefs);
        assert_eq!(app.data.preferences.volume, 57);
        assert_eq!(
            app.data.book_voices.get(&book_id).map(String::as_str),
            Some("german/juergen")
        );
        assert_eq!(
            app.chrome.speech.active_voice_id.as_deref(),
            Some("german/juergen")
        );
        assert_eq!(
            app.data.preferences.voice_id.as_deref(),
            Some("english/alba")
        );

        // Selecting the global voice A while book B is active updates only the book.
        let mut prefs = app.current_preferences();
        prefs.voice_id = Some("english/alba".into());
        app.apply_ui_preferences(prefs);
        assert_eq!(
            app.data.book_voices.get(&book_id).map(String::as_str),
            Some("english/alba"),
            "switching back to global A reaches the book choice"
        );
        assert_eq!(
            app.chrome
                .speech
                .selected(&app.data.preferences)
                .map(|v| v.id.as_str()),
            Some("english/alba")
        );
        assert_eq!(
            app.data.preferences.voice_id.as_deref(),
            Some("english/alba"),
            "global A stays unchanged"
        );
        assert_eq!(
            app.data.book_voices.get("other-book").map(String::as_str),
            Some("english/alba")
        );
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn stop_keeps_last_heard_sentence_and_resume_survives_storage_roundtrip() {
        use crate::epub::EpubBook;
        use std::path::PathBuf;

        let (mut app, dir, book_id) = open_fixture("speech-roundtrip");
        app.data.preferences.sidebar_open = false;
        app.data.preferences.font_size = 20.0;
        app.data.preferences.line_height = 1.6;
        let ctx = app.ctx.clone();
        let mut frame = eframe::Frame::_new_kittest();
        for _ in 0..3 {
            pump(&ctx, &mut app, &mut frame, Vec::new());
        }
        let sentences: Arc<[Sentence]> = app.reader.chapter_sentences().into();
        assert!(sentences.len() >= 4);
        let last_index = sentences.len() - 1;
        let last = sentences[last_index].clone();
        let control = Arc::new(Control::default());
        app.speech = Some(Session {
            preview: false,
            control,
            sentences: sentences.clone(),
            base: 0,
            current: 0,
            continues: true,
        });
        app.speech_seq = 31;
        app.chrome.speech.playback = Playback::Playing;
        app.speech_event(31, Event::SegmentStarted(last_index));
        for _ in 0..4 {
            pump(&ctx, &mut app, &mut frame, Vec::new());
        }
        let anchor = app.reader.visible_anchor().expect("reader anchor");
        assert!(
            anchor < (last.block, last.start),
            "the heard sentence lies below the visible anchor: {anchor:?} vs {last:?}"
        );
        app.chrome.speech.command = Some(Command::Stop);
        app.handle_speech();
        for _ in 0..3 {
            pump(&ctx, &mut app, &mut frame, Vec::new());
        }
        let chapter = app.view.book.as_ref().unwrap().chapter_path.clone();
        let heard = ReadingPosition {
            book_id: book_id.clone(),
            chapter,
            block: last.block,
            char_offset: last.start,
        };
        assert_eq!(app.data.speech_positions.get(&book_id), Some(&heard));
        assert_eq!(
            app.data.positions.get(&book_id),
            Some(&heard),
            "later frames after stop keep the last heard sentence"
        );
        assert_ne!(
            app.reader.visible_anchor(),
            Some((last.block, last.start)),
            "visible anchor stays elsewhere after stop"
        );
        // Repeated explicit saves and extra frames must not replace the held
        // hearing position with the visible anchor.
        app.save_reading_now();
        app.save_all();
        pump(&ctx, &mut app, &mut frame, Vec::new());
        app.save_reading_now();
        app.save_all();
        assert_eq!(
            app.data.positions.get(&book_id),
            Some(&heard),
            "repeated saves keep the last heard sentence"
        );
        assert_eq!(app.data.speech_positions.get(&book_id), Some(&heard));
        assert_eq!(app.chrome.speech.playback, Playback::Idle);
        drop(app);

        // Reopen through a fresh app/storage roundtrip.
        let ctx2 = egui::Context::default();
        let mut app2 =
            ReaderApp::with_storage(ctx2.clone(), Storage::with_paths(&dir, Some(&dir)), None);
        let WorkerResult::Library(result) = app2.rx.recv_timeout(Duration::from_secs(10)).unwrap()
        else {
            panic!()
        };
        app2.finish_library(result);
        assert_eq!(app2.data.positions.get(&book_id), Some(&heard));
        assert_eq!(app2.data.speech_positions.get(&book_id), Some(&heard));
        let path = PathBuf::from("tests/fixtures/epub2_nested.epub");
        let book = EpubBook::open(&path).unwrap();
        app2.finish_open(
            path.clone(),
            open_book_worker(book, &app2.data.positions).unwrap(),
        );
        app2.data.preferences.sidebar_open = false;
        app2.data.preferences.font_size = 20.0;
        app2.data.preferences.line_height = 1.6;
        app2.chrome.speech.catalog = english_catalog(&dir);
        app2.data.preferences.voice_id = Some("english/alba".into());
        app2.apply_book_voice(&book_id, Some("de"));
        app2.save_reading_now();
        assert_eq!(
            app2.data.positions.get(&book_id),
            Some(&heard),
            "pre-render save keeps the saved hearing position"
        );
        let mut frame2 = eframe::Frame::_new_kittest();
        for _ in 0..3 {
            pump(&ctx2, &mut app2, &mut frame2, Vec::new());
        }
        assert_eq!(
            app2.data.positions.get(&book_id),
            Some(&heard),
            "opening the saved position keeps it instead of a line start"
        );
        app2.save_reading_now();
        app2.save_reading_now();
        assert_eq!(app2.data.positions.get(&book_id), Some(&heard));
        app2.start_speech(None);
        let session = app2.speech.as_ref().expect("speech session starts");
        assert_eq!(
            session.base, last_index,
            "resumes at the last heard sentence after restart"
        );
        assert_eq!(session.current, last_index);

        // A deliberate in-chapter jump still wins over the hearing position.
        let first = sentences[0].clone();
        let jump = ReadingPosition {
            book_id: book_id.clone(),
            chapter: app2.view.book.as_ref().unwrap().chapter_path.clone(),
            block: first.block,
            char_offset: first.start,
        };
        app2.go_to_position(jump.clone());
        assert!(app2.speech_manual);
        for _ in 0..2 {
            pump(&ctx2, &mut app2, &mut frame2, Vec::new());
        }
        app2.save_reading_now();
        assert_eq!(
            app2.data.positions.get(&book_id),
            Some(&jump),
            "manual jump stays the reading position"
        );
        app2.stop_speech();
        for _ in 0..2 {
            pump(&ctx2, &mut app2, &mut frame2, Vec::new());
        }
        app2.save_all();
        assert_eq!(app2.data.positions.get(&book_id), Some(&jump));
        assert_eq!(app2.data.speech_positions.get(&book_id), Some(&heard));
        drop(app2);

        // After the manual jump, starting again continues from the visible
        // manual position instead of the older hearing position.
        let ctx3 = egui::Context::default();
        let mut app3 =
            ReaderApp::with_storage(ctx3.clone(), Storage::with_paths(&dir, Some(&dir)), None);
        let WorkerResult::Library(result) = app3.rx.recv_timeout(Duration::from_secs(10)).unwrap()
        else {
            panic!()
        };
        app3.finish_library(result);
        let book = EpubBook::open(&path).unwrap();
        app3.finish_open(path, open_book_worker(book, &app3.data.positions).unwrap());
        app3.data.preferences.sidebar_open = false;
        app3.chrome.speech.catalog = english_catalog(&dir);
        app3.data.preferences.voice_id = Some("english/alba".into());
        app3.apply_book_voice(&book_id, Some("de"));
        app3.start_speech(None);
        let session = app3.speech.as_ref().expect("speech starts after jump");
        assert_eq!(
            session.base, 0,
            "manual position wins over the stored hearing position"
        );
        app3.stop_speech();
        drop(app3);
        drop(frame);
        drop(frame2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn manual_scroll_during_playback_keeps_scroll_position_and_stop_does_not_jump_back() {
        use egui::{MouseWheelSource, MouseWheelUnit, TouchPhase, Vec2};

        let (mut app, dir, book_id) = open_fixture("speech-scroll");
        app.data.preferences.sidebar_open = false;
        app.data.preferences.font_size = 20.0;
        app.data.preferences.line_height = 1.6;
        let ctx = app.ctx.clone();
        let mut frame = eframe::Frame::_new_kittest();
        for _ in 0..3 {
            pump(&ctx, &mut app, &mut frame, Vec::new());
        }
        let sentences: Arc<[Sentence]> = app.reader.chapter_sentences().into();
        assert!(sentences.len() >= 4);
        let last_index = sentences.len() - 1;
        let last = sentences[last_index].clone();
        let control = Arc::new(Control::default());
        app.speech = Some(Session {
            preview: false,
            control,
            sentences: sentences.clone(),
            base: 0,
            current: 0,
            continues: true,
        });
        app.speech_seq = 32;
        app.chrome.speech.playback = Playback::Playing;
        app.speech_event(32, Event::SegmentStarted(0));
        for _ in 0..2 {
            pump(&ctx, &mut app, &mut frame, Vec::new());
        }
        let top = app.reader.current_position().unwrap();
        let pointer = egui::pos2(190.0, 130.0);
        pump(
            &ctx,
            &mut app,
            &mut frame,
            vec![egui::Event::PointerMoved(pointer)],
        );
        pump(
            &ctx,
            &mut app,
            &mut frame,
            vec![egui::Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -240.0),
                phase: TouchPhase::Move,
                source: MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        for _ in 0..40 {
            pump(&ctx, &mut app, &mut frame, Vec::new());
        }
        let scrolled = app.reader.current_position().unwrap();
        assert_ne!(scrolled, top, "wheel must scroll the reader");
        assert!(app.speech_manual, "manual scroll is navigation");
        assert_eq!(
            app.data.positions.get(&book_id),
            Some(&scrolled),
            "manual scroll sets the reading position"
        );

        app.speech_event(32, Event::SegmentStarted(last_index));
        for _ in 0..3 {
            pump(&ctx, &mut app, &mut frame, Vec::new());
        }
        assert_eq!(app.reader.current_position(), Some(scrolled.clone()));
        assert_eq!(
            app.data.positions.get(&book_id),
            Some(&scrolled),
            "new spoken sentence must not undo a manual scroll"
        );
        assert_eq!(
            app.data.speech_positions.get(&book_id).map(|p| p.block),
            Some(last.block),
            "hearing position still advances"
        );

        app.chrome.speech.command = Some(Command::Stop);
        app.handle_speech();
        for _ in 0..3 {
            pump(&ctx, &mut app, &mut frame, Vec::new());
        }
        assert_eq!(
            app.data.positions.get(&book_id),
            Some(&scrolled),
            "stop keeps the manually scrolled reading position"
        );
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn speak_from_and_selection_keep_original_offsets_and_absolute_index() {
        let (mut app, dir, book_id) = open_fixture("speech-from-selection");
        app.data.preferences.sidebar_open = false;
        app.chrome.speech.catalog = english_catalog(&dir);
        app.data.preferences.voice_id = Some("english/alba".into());
        app.apply_book_voice(&book_id, Some("de"));
        let sentences = app.reader.chapter_sentences();
        assert!(sentences.len() >= 4);
        let target_index = 2;
        let target = sentences[target_index].clone();
        let offset = target.start + 2;
        assert!(offset < target.end);
        app.data.preferences.auto_scroll = true;
        app.data.preferences.auto_chapter = false;
        let volume = app.data.preferences.volume;
        app.adjust_volume(5);
        assert_eq!(app.data.preferences.volume, volume);
        assert_eq!(app.data.preferences.auto_scroll_speed, 45.);
        app.speak_from(target.block, offset);
        assert!(!app.data.preferences.auto_scroll);
        let mut prefs = app.current_preferences();
        prefs.auto_scroll = true;
        app.apply_ui_preferences(prefs);
        assert!(!app.data.preferences.auto_scroll);
        let session = app.speech.as_ref().expect("speak_from starts a session");
        assert_eq!(session.base, target_index);
        assert_eq!(session.current, target_index);
        assert!(session.continues);
        app.speech_event(app.speech_seq, Event::Finished);
        assert!(app.speech.is_none());
        assert!(app.pending_speech.is_none() && app.view.pending_chapter.is_none());

        app.reader.selection = Some((
            (sentences[1].block, sentences[1].start + 2),
            (sentences[2].block, sentences[2].start + 3),
        ));
        let expected = app.reader.selection_sentences();
        assert_eq!(expected.len(), 2);
        assert_eq!(expected[0].start, sentences[1].start + 2);
        assert_eq!(expected[1].end, sentences[2].start + 3);
        app.data.preferences.auto_scroll = true;
        app.speak_selection();
        assert!(!app.data.preferences.auto_scroll);
        let session = app.speech.as_ref().expect("selection starts a session");
        assert_eq!(&session.sentences[..], &expected[..]);
        assert_eq!(session.base, 0);
        assert_eq!(session.current, 0);
        assert!(!session.continues, "selection stops at its end");
        assert_eq!(
            session.sentences[0].text,
            sentences[1].text.chars().skip(2).collect::<String>()
        );
        app.stop_speech();
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn deleting_book_removes_voice_and_speech_positions() {
        let dir = std::env::temp_dir().join(format!("reader-delete-speech-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = ReaderApp::with_storage(
            egui::Context::default(),
            Storage::with_paths(&dir, Some(&dir)),
            None,
        );
        let WorkerResult::Library(result) = app.rx.recv_timeout(Duration::from_secs(10)).unwrap()
        else {
            panic!()
        };
        app.finish_library(result);
        let pos = ReadingPosition {
            book_id: "gone".into(),
            chapter: "ch1.xhtml".into(),
            block: 2,
            char_offset: 4,
        };
        app.data.positions.insert("gone".into(), pos.clone());
        app.data.bookmarks.insert("gone".into(), Vec::new());
        app.data
            .book_voices
            .insert("gone".into(), "german/juergen".into());
        app.data.speech_positions.insert("gone".into(), pos);
        app.data
            .book_voices
            .insert("keep".into(), "english/alba".into());
        app.finish_library(Ok(LibraryResult::Deleted("gone".into())));
        assert!(!app.data.positions.contains_key("gone"));
        assert!(!app.data.bookmarks.contains_key("gone"));
        assert!(!app.data.book_voices.contains_key("gone"));
        assert!(!app.data.speech_positions.contains_key("gone"));
        assert_eq!(
            app.data.book_voices.get("keep").map(String::as_str),
            Some("english/alba")
        );
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
