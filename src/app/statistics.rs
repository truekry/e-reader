//! Active reading time, words read and book progress statistics.

use super::*;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Quiet time after the last input still counts as reading; longer pauses do not.
pub(super) const IDLE_LIMIT: Duration = Duration::from_secs(120);
/// Forward anchor steps above this are jumps (search, TOC, scroll bar), not reading.
const MAX_READ_WORDS_STEP: usize = 500;
/// A progress jump larger than this without direct input is not reading progress.
const MAX_PROGRESS_STEP: f32 = 0.35;
const PROGRESS_EPSILON: f32 = 1e-4;

pub(super) fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

fn first_text_block(parsed: &ParsedChapter) -> Option<usize> {
    parsed
        .blocks
        .iter()
        .position(|block| !block.plain_text.trim().is_empty())
}

fn char_to_byte(text: &str, char_offset: usize) -> usize {
    text.char_indices()
        .nth(char_offset)
        .map_or(text.len(), |(index, _)| index)
}

#[derive(Clone, Copy)]
struct WordAnchor {
    block: usize,
    char_offset: usize,
    byte_offset: usize,
}

impl WordAnchor {
    fn new(parsed: &ParsedChapter, block: usize, char_offset: usize) -> Self {
        let text = parsed
            .blocks
            .get(block)
            .map_or("", |item| item.plain_text.as_str());
        Self {
            block,
            char_offset,
            byte_offset: char_to_byte(text, char_offset),
        }
    }
}

/// Words in the traversed text range only; `None` for backward or >500-word jumps.
fn words_between(parsed: &ParsedChapter, old: WordAnchor, new: WordAnchor) -> Option<usize> {
    if new.block < old.block || (new.block == old.block && new.byte_offset <= old.byte_offset) {
        return None;
    }
    let mut total = 0usize;
    for index in old.block..=new.block {
        let block = parsed.blocks.get(index)?;
        let text = block.plain_text.as_str();
        let start = if index == old.block {
            old.byte_offset
        } else {
            0
        };
        let end = if index == new.block {
            new.byte_offset
        } else {
            text.len()
        };
        if start > end
            || end > text.len()
            || !text.is_char_boundary(start)
            || !text.is_char_boundary(end)
        {
            return None;
        }
        let cap = MAX_READ_WORDS_STEP + 1 - total;
        let count = text[start..end].split_whitespace().take(cap).count();
        total += count;
        if total > MAX_READ_WORDS_STEP {
            return None;
        }
    }
    Some(total)
}

#[derive(Clone, Copy)]
pub(super) struct Sample {
    pub active: bool,
    /// Any raw input event (including pointer motion) resets the pause limit.
    pub input: bool,
    /// A key, button or wheel event (not mere pointer motion) may arm progress.
    pub read_input: bool,
    pub playback_paused: bool,
    pub chapter_progress: f32,
    pub weighted_progress: Option<f32>,
    pub anchor: Option<(usize, usize)>,
    pub anchor_is_start: bool,
}

#[derive(Default, Clone, Copy, Debug)]
pub(super) struct Outcome {
    pub seconds: u64,
    pub words: u64,
    pub progress: Option<f32>,
}

#[derive(Default)]
pub(super) struct Tracker {
    last_frame: Option<Instant>,
    last_activity: Option<Instant>,
    was_active: bool,
    remainder_ns: u64,
    anchor: Option<WordAnchor>,
    chapter_progress: Option<f32>,
    chapter_armed: bool,
    playback_paused: Option<bool>,
    manual_reading: bool,
}

impl Tracker {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    /// Start a newly opened book or chapter. The fractional second remainder
    /// belongs to the profile statistics and is kept.
    pub(super) fn start_chapter(&mut self, now: Instant) {
        self.last_frame = Some(now);
        self.last_activity = Some(now);
        self.was_active = false;
        self.manual_reading = false;
        self.anchor = None;
        self.chapter_progress = None;
        self.chapter_armed = false;
    }

    /// Forget the chapter-local position after a jump or chapter request.
    pub(super) fn reset_chapter_view(&mut self) {
        self.anchor = None;
        self.chapter_progress = None;
        self.chapter_armed = false;
    }

    pub(super) fn update(
        &mut self,
        now: Instant,
        sample: Sample,
        parsed: Option<&ParsedChapter>,
    ) -> Outcome {
        let mut outcome = Outcome::default();
        if self.last_frame.is_some_and(|last| now < last) {
            self.last_frame = Some(now);
        }
        if !sample.active {
            self.manual_reading = false;
        }
        if sample.playback_paused {
            match self.playback_paused {
                Some(true) => {
                    if sample.active && sample.read_input {
                        self.manual_reading = true;
                    }
                }
                Some(false) => {
                    self.playback_paused = Some(true);
                    self.manual_reading = false;
                }
                None => {
                    self.playback_paused = Some(true);
                    self.manual_reading = sample.active && sample.read_input;
                }
            }
        } else {
            self.playback_paused = Some(false);
            self.manual_reading = false;
        }
        let effective_active = sample.active && (!sample.playback_paused || self.manual_reading);

        let activity_at = match self.last_activity {
            Some(at) => at,
            None => {
                self.last_activity = Some(now);
                now
            }
        };
        let paused_gap = now.saturating_duration_since(activity_at) > IDLE_LIMIT;

        if sample.active && self.was_active {
            if let Some(last) = self.last_frame {
                let cutoff = activity_at + IDLE_LIMIT;
                let end = now.min(cutoff);
                if end > last {
                    let gap = end - last;
                    let total = u128::from(self.remainder_ns) + gap.as_nanos();
                    outcome.seconds = (total / 1_000_000_000) as u64;
                    self.remainder_ns = (total % 1_000_000_000) as u64;
                }
            }
        }
        if sample.input {
            self.last_activity = Some(now);
        }
        if !effective_active {
            self.was_active = false;
            self.last_frame = Some(now);
            self.reset_chapter_view();
            return outcome;
        }
        if paused_gap {
            self.was_active = true;
            self.last_frame = Some(now);
            self.reset_chapter_view();
            return outcome;
        }
        self.was_active = true;
        self.last_frame = Some(now);

        let progress = if sample.chapter_progress.is_finite() {
            sample.chapter_progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let previous = self.chapter_progress.replace(progress);
        if let Some(previous) = previous {
            let delta = progress - previous;
            let read_forward =
                delta > PROGRESS_EPSILON && (sample.read_input || delta <= MAX_PROGRESS_STEP);
            if read_forward || sample.read_input {
                self.chapter_armed = true;
            }
        }

        match (self.anchor.take(), sample.anchor) {
            (None, Some((block, offset))) => {
                if let Some(parsed) = parsed {
                    self.anchor = Some(WordAnchor::new(parsed, block, offset));
                }
            }
            (Some(old), Some((block, offset))) => {
                if old.block == block && old.char_offset == offset {
                    self.anchor = Some(old);
                } else if let Some(parsed) = parsed {
                    let new = WordAnchor::new(parsed, block, offset);
                    if let Some(count) = words_between(parsed, old, new) {
                        outcome.words = count as u64;
                    }
                    self.anchor = Some(new);
                }
            }
            _ => {}
        }

        if let Some(weighted) = sample.weighted_progress.filter(|value| value.is_finite()) {
            let untrusted_end = progress >= 1.0 && !self.chapter_armed && sample.anchor_is_start;
            if !untrusted_end {
                outcome.progress = Some(weighted.clamp(0.0, 1.0));
            }
        }
        outcome
    }
}

impl ReaderApp {
    pub(super) fn update_reading_stats(&mut self, ctx: &egui::Context, now: Instant) {
        let focused = ctx.input(|input| input.focused);
        let input = ctx.input(|input| !input.raw.events.is_empty());
        let read_input = ctx.input(|input| {
            input.raw.events.iter().any(|event| {
                !matches!(
                    event,
                    egui::Event::PointerMoved(_) | egui::Event::MouseMoved(_)
                )
            })
        });
        let overlay = self.editor.is_some()
            || self.chrome.settings_open()
            || self.chrome.tools_open()
            || self.nav.dialog_open()
            || self.nav.note_open()
            || self.reader.zoom.is_some()
            || self.library_error.is_some()
            || self.dialog_in_flight
            || egui::Popup::is_any_open(ctx);
        let active = focused
            && self.view.book.is_some()
            && self.view.opening.is_none()
            && self.view.pending_chapter.is_none()
            && !self.library_busy
            && !overlay;

        let book_id = self.view.book.as_ref().map(|book| book.index.id.clone());
        let chapter_idx = self
            .view
            .book
            .as_ref()
            .map(|book| book.chapter_idx)
            .unwrap_or(0);
        let chapter_progress = if active {
            self.reader.chapter_progress()
        } else {
            0.0
        };
        let weighted_progress = if active {
            self.nav
                .progress(chapter_idx, chapter_progress)
                .map(|progress| progress.0)
        } else {
            None
        };
        let playback_paused = self.chrome.speech.playback == crate::tts::Playback::Paused;
        let (anchor, anchor_is_start, parsed) = if active {
            let parsed = self.reader.parsed();
            let anchor = self.reader.visible_anchor();
            let first = first_text_block(parsed);
            let at_start = anchor.is_none_or(|(block, offset)| offset == 0 && first == Some(block));
            (anchor, at_start, Some(parsed))
        } else {
            (None, true, None)
        };
        let outcome = self.stats.update(
            now,
            Sample {
                active,
                input,
                read_input,
                playback_paused,
                chapter_progress,
                weighted_progress,
                anchor,
                anchor_is_start,
            },
            parsed,
        );

        let mut changed = false;
        if outcome.seconds > 0 {
            self.data.stats.reading_seconds = self
                .data
                .stats
                .reading_seconds
                .saturating_add(outcome.seconds);
            changed = true;
        }
        if outcome.words > 0 {
            self.data.stats.words_read = self.data.stats.words_read.saturating_add(outcome.words);
            changed = true;
        }
        if let Some(book_id) = book_id {
            if let Some(progress) = outcome.progress {
                let record = self.data.library.entry(book_id).or_default();
                if (record.progress - progress).abs() > 0.0005 {
                    record.progress = progress;
                    changed = true;
                }
                if progress >= crate::settings::FINISHED_PROGRESS && record.finished == 0 {
                    record.finished = unix_now();
                    changed = true;
                }
            }
        }
        if changed {
            self.prefs_due = Some(now + PREFS_SAVE_DELAY);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_for(active: bool) -> Sample {
        Sample {
            active,
            input: false,
            read_input: false,
            playback_paused: false,
            chapter_progress: 0.0,
            weighted_progress: None,
            anchor: None,
            anchor_is_start: true,
        }
    }

    fn chapter() -> ParsedChapter {
        parse_chapter(&crate::model::ChapterSource {
            path: "OEBPS/ch.xhtml".into(),
            xhtml: "<html><body><p>eins zwei drei</p><p>vier fünf sechs</p><p>sieben acht neun</p></body></html>".into(),
        })
    }

    fn large_chapter(words: usize) -> ParsedChapter {
        let text = (0..words)
            .map(|index| format!("w{index}"))
            .collect::<Vec<_>>()
            .join(" ");
        parse_chapter(&crate::model::ChapterSource {
            path: "OEBPS/large.xhtml".into(),
            xhtml: format!("<html><body><p>{text}</p></body></html>"),
        })
    }

    #[test]
    fn seconds_keep_fractions_and_stop_after_idle_limit() {
        let start = Instant::now();
        let mut tracker = Tracker::default();
        tracker.start_chapter(start);
        let active = sample_for(true);
        assert_eq!(tracker.update(start, active, None).seconds, 0);
        assert_eq!(
            tracker
                .update(start + Duration::from_millis(400), active, None)
                .seconds,
            0
        );
        assert_eq!(
            tracker
                .update(start + Duration::from_millis(900), active, None)
                .seconds,
            0
        );
        assert_eq!(
            tracker
                .update(start + Duration::from_millis(1100), active, None)
                .seconds,
            1
        );
        assert_eq!(
            tracker
                .update(start + Duration::from_millis(1200), active, None)
                .seconds,
            0
        );

        // A long gap still credits active seconds up to the idle boundary once.
        let huge = start + IDLE_LIMIT + Duration::from_secs(30);
        assert_eq!(tracker.update(huge, active, None).seconds, 119);
        assert_eq!(
            tracker
                .update(huge + Duration::from_secs(1), active, None)
                .seconds,
            0
        );

        // Frames without input stop counting once the limit since last input is reached.
        let mut tracker = Tracker::default();
        tracker.start_chapter(start);
        tracker.update(start, active, None);
        let mut now = start;
        let mut counted = 0;
        for _ in 0..130 {
            now += Duration::from_secs(1);
            counted += tracker.update(now, active, None).seconds;
        }
        assert_eq!(counted, 120);
    }

    #[test]
    fn words_forward_and_jumps_are_filtered() {
        let start = Instant::now();
        let parsed = chapter();
        let mut tracker = Tracker::default();
        tracker.start_chapter(start);
        let mut sample = sample_for(true);
        sample.anchor = Some((0, 0));
        assert_eq!(tracker.update(start, sample, Some(&parsed)).words, 0);
        sample.anchor = Some((1, 0));
        assert_eq!(
            tracker
                .update(start + Duration::from_millis(16), sample, Some(&parsed))
                .words,
            3
        );
        // Identical anchor does nothing.
        assert_eq!(
            tracker
                .update(start + Duration::from_millis(32), sample, Some(&parsed))
                .words,
            0
        );
        // Backward scrolling never subtracts or counts words.
        sample.anchor = Some((0, 0));
        assert_eq!(
            tracker
                .update(start + Duration::from_millis(48), sample, Some(&parsed))
                .words,
            0
        );

        // A large forward jump (search/TOC/scroll bar) is not counted.
        let large = large_chapter(1200);
        let mut tracker = Tracker::default();
        tracker.start_chapter(start);
        let mut jump = sample_for(true);
        jump.anchor = Some((0, 0));
        tracker.update(start, jump, Some(&large));
        jump.anchor = Some((0, large.blocks[0].plain_text.chars().count()));
        assert_eq!(
            tracker
                .update(start + Duration::from_millis(64), jump, Some(&large))
                .words,
            0
        );
    }

    #[test]
    fn words_between_counts_only_traversed_segments() {
        let parsed = chapter();
        let a = WordAnchor::new(&parsed, 0, 0);
        let b = WordAnchor::new(&parsed, 1, 0);
        assert_eq!(words_between(&parsed, a, b), Some(3));
        let c = WordAnchor::new(&parsed, 1, 5);
        assert_eq!(words_between(&parsed, a, c), Some(4));
        assert_eq!(words_between(&parsed, c, a), None);

        let large = large_chapter(600);
        let start = WordAnchor::new(&large, 0, 0);
        let end = WordAnchor::new(&large, 0, large.blocks[0].plain_text.chars().count());
        assert_eq!(words_between(&large, start, end), None);
    }

    #[test]
    fn inactivity_focus_loss_and_paused_playback_stop_time_and_words() {
        let start = Instant::now();
        let parsed = chapter();

        // Inactivity: time is credited up to the boundary, words in the gap are not.
        let mut tracker = Tracker::default();
        tracker.start_chapter(start);
        let mut sample = sample_for(true);
        sample.anchor = Some((0, 0));
        tracker.update(start, sample, Some(&parsed));
        sample.anchor = Some((1, 0));
        let outcome = tracker.update(
            start + IDLE_LIMIT + Duration::from_secs(5),
            sample,
            Some(&parsed),
        );
        assert_eq!(outcome.seconds, 120);
        assert_eq!(outcome.words, 0);
        sample.anchor = Some((2, 0));
        let outcome = tracker.update(
            start + IDLE_LIMIT + Duration::from_secs(6),
            sample,
            Some(&parsed),
        );
        assert_eq!(outcome.seconds, 0);
        assert_eq!(outcome.words, 0);

        // Focus loss resets the anchor and never counts background time.
        let mut tracker = Tracker::default();
        tracker.start_chapter(start);
        let mut active = sample_for(true);
        active.anchor = Some((0, 0));
        tracker.update(start, active, Some(&parsed));
        let inactive = sample_for(false);
        let outcome = tracker.update(start + Duration::from_secs(5), inactive, Some(&parsed));
        assert_eq!(outcome.seconds, 0);
        active.anchor = Some((1, 0));
        let outcome = tracker.update(start + Duration::from_secs(6), active, Some(&parsed));
        assert_eq!(outcome.seconds, 0);
        assert_eq!(outcome.words, 0);
        let outcome = tracker.update(start + Duration::from_secs(7), active, Some(&parsed));
        assert_eq!(outcome.seconds, 1);

        // Paused playback without manual reading counts neither time nor words.
        let mut tracker = Tracker::default();
        tracker.start_chapter(start);
        let mut paused = sample_for(true);
        paused.playback_paused = true;
        paused.anchor = Some((0, 0));
        tracker.update(start, paused, Some(&parsed));
        paused.anchor = Some((1, 0));
        let outcome = tracker.update(start + Duration::from_secs(2), paused, Some(&parsed));
        assert_eq!(outcome.seconds, 0);
        assert_eq!(outcome.words, 0);

        // Manual reading input while paused enables normal tracking again.
        paused.read_input = true;
        paused.anchor = Some((2, 0));
        tracker.update(start + Duration::from_secs(3), paused, Some(&parsed));
        paused.read_input = false;
        paused.anchor = Some((2, 6));
        let outcome = tracker.update(start + Duration::from_secs(4), paused, Some(&parsed));
        assert_eq!(outcome.seconds, 1);
        assert_eq!(outcome.words, 1);
    }

    #[test]
    fn app_counts_active_reading_time_and_persists_it() {
        let root = std::env::temp_dir().join(format!(
            "reader-stats-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let ctx = egui::Context::default();
        let storage = Storage::with_paths(&root, Some(&root));
        let mut app = ReaderApp::with_storage(ctx, storage, None);
        if app.library_busy {
            let WorkerResult::Library(result) =
                app.rx.recv_timeout(Duration::from_secs(10)).unwrap()
            else {
                panic!("initial library refresh expected");
            };
            app.finish_library(result);
        }
        let path = PathBuf::from("tests/fixtures/epub2_nested.epub");
        let book = EpubBook::open(&path).unwrap();
        app.finish_open(path, open_book_worker(book, &app.data.positions).unwrap());
        let run = |app: &mut ReaderApp, now: Instant| {
            let ctx = app.ctx.clone();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000., 720.),
                )),
                ..Default::default()
            };
            ctx.run_ui(input, |_ui| app.update_reading_stats(&ctx, now))
                .drop_without_applying_deltas();
        };
        app.chrome.speech.playback = crate::tts::Playback::Paused;
        let paused_at = Instant::now();
        run(&mut app, paused_at);
        run(&mut app, paused_at + Duration::from_secs(2));
        assert_eq!(app.data.stats.reading_seconds, 0);
        app.chrome.speech.playback = crate::tts::Playback::Idle;
        let t0 = Instant::now();
        app.stats.start_chapter(t0);
        run(&mut app, t0);
        run(&mut app, t0 + Duration::from_millis(1100));
        assert_eq!(app.data.stats.reading_seconds, 1);
        assert!(app.prefs_due.is_some());

        // Settings and popups pause reading time.
        app.chrome.open_settings();
        run(&mut app, t0 + Duration::from_secs(6));
        assert_eq!(app.data.stats.reading_seconds, 1);

        app.save_due(t0 + Duration::from_secs(7));
        assert_eq!(app.storage.load().stats.reading_seconds, 1);
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn short_chapter_progress_does_not_complete_before_interaction() {
        let start = Instant::now();
        let mut tracker = Tracker::default();
        tracker.start_chapter(start);
        let mut sample = sample_for(true);
        sample.chapter_progress = 0.0;
        sample.weighted_progress = Some(0.0);
        tracker.update(start, sample, None);
        // Layout of a short chapter reports 1.0 immediately; still unarmed.
        sample.chapter_progress = 1.0;
        sample.weighted_progress = Some(1.0);
        assert_eq!(
            tracker
                .update(start + Duration::from_millis(16), sample, None)
                .progress,
            None
        );
        // The same end reached by a small reading step is accepted.
        sample.chapter_progress = 0.5;
        sample.weighted_progress = Some(0.5);
        tracker.reset_chapter_view();
        tracker.update(start + Duration::from_millis(32), sample, None);
        sample.chapter_progress = 0.6;
        sample.weighted_progress = Some(0.6);
        assert_eq!(
            tracker
                .update(start + Duration::from_millis(48), sample, None)
                .progress,
            Some(0.6)
        );
    }
}
