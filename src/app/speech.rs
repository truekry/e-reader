use super::{Notice, ReaderApp, Severity, WorkerResult};
use crate::tts::{
    self,
    dictionary::{self, Rule},
    sentence::Sentence,
    voices, Command, Control, Event, Playback,
};
use std::sync::{atomic::Ordering, Arc};

pub(super) struct Session {
    control: Arc<Control>,
    sentences: Arc<[Sentence]>,
    preview: bool,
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
            self.prefs_due = Some(std::time::Instant::now() + super::PREFS_SAVE_DELAY);
        }
        self.chrome.speech.catalog = catalog;
    }

    pub(super) fn dictionary_job(&mut self, update: Option<Vec<Rule>>) {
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
                if let Some(session) = &self.speech {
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
            _ => {}
        }
    }

    fn start_speech(&mut self, sample: Option<(String, Vec<Rule>)>) {
        let preview = sample.is_some();
        let ui = &mut self.chrome.speech;
        if self.speech.is_some()
            || (!preview && self.view.book.is_none())
            || self.view.pending_chapter.is_some()
            || self.view.opening.is_some()
            || ui.saving
        {
            return;
        }
        let Some(voice) = ui.selected(&self.data.preferences).cloned() else {
            return;
        };
        let (sentences, rules) = match sample {
            Some((text, rules)) => (tts::sentence::block_sentences(0, &text), rules),
            None => (self.reader.speech_sentences(), ui.rules.clone()),
        };
        let sentences: Arc<[Sentence]> = sentences.into();
        if sentences.is_empty() {
            self.show_notice(Notice::key(0, Severity::Info, "tts.no_text"));
            return;
        }
        if !preview {
            // A manual scroll before pressing play disabled following; a new
            // playback start always re-arms it.
            self.reader.mark_sentence(None);
        }
        self.speech_seq = self.speech_seq.wrapping_add(1);
        let seq = self.speech_seq;
        let control = Arc::new(Control::default());
        control.set_volume(self.data.preferences.volume);
        self.speech = Some(Session {
            preview,
            control: control.clone(),
            sentences: sentences.clone(),
        });
        ui.playback = Playback::Loading;
        let root = ui.catalog.root.clone();
        let pauses = tts::Pauses::from(&self.data.preferences);
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            tts::run(&root, voice, sentences, rules, pauses, &control, |event| {
                let _ = tx.send(WorkerResult::Speech(seq, event));
                ctx.request_repaint();
            });
        });
    }

    pub(super) fn stop_speech(&mut self) {
        if let Some(session) = self.speech.take() {
            session.control.stopped.store(true, Ordering::Release);
            if !session.preview {
                self.reader.mark_sentence(None);
            }
            self.chrome.speech.playback = Playback::Idle;
            self.ctx.request_repaint();
        }
    }

    pub(super) fn speech_event(&mut self, seq: u64, event: Event) {
        let Some(session) = self.speech.as_ref().filter(|_| self.speech_seq == seq) else {
            return;
        };
        match event {
            Event::SegmentStarted(index) => {
                if !session.preview {
                    self.reader.mark_sentence(session.sentences.get(index));
                }
            }
            Event::Buffering | Event::Playing => {
                if !session.control.paused.load(Ordering::Acquire) {
                    self.chrome.speech.playback = if event == Event::Playing {
                        Playback::Playing
                    } else {
                        Playback::Buffering
                    };
                }
            }
            Event::Finished => self.stop_speech(),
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
    fn speech_sentence_updates_do_not_undo_search_or_bookmark_jumps_in_chapter() {
        use crate::app::open_book_worker;
        use crate::epub::EpubBook;
        use crate::model::ReadingPosition;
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
        app.speech_event(11, Event::SegmentStarted(1));
        render(&mut app, Vec::new());
        render(&mut app, Vec::new());
        assert_eq!(
            app.reader.current_position().as_ref(),
            Some(&search_pos),
            "new sentence during playback must not undo the search jump"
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
        assert_eq!(app.chrome.speech.playback, Playback::Paused);
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
