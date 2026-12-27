use super::*;
use crate::model::{ReadingPosition, Target};
use std::sync::Arc;

/// Background footnote popup state. The channel delivers the excerpt from a
/// worker; the modal shows a placeholder until then.
pub(super) struct Note {
    target: Target,
    rx: Receiver<Option<String>>,
    text: Option<String>,
}

/// Reading history, weighted progress and the go-to dialog state for the
/// currently open book. Reset on every book switch.
#[derive(Default)]
pub(super) struct Navigation {
    back: Vec<ReadingPosition>,
    forward: Vec<ReadingPosition>,
    regular: Option<ReadingPosition>,
    open: bool,
    focus_pending: bool,
    chapter: usize,
    percent: f32,
    percent_touched: bool,
    counts: Vec<usize>,
    rx: Option<Receiver<Vec<usize>>>,
    lifetime: Arc<()>,
    note: Option<Note>,
}

fn cumulative_counts(words: impl IntoIterator<Item = usize>) -> Vec<usize> {
    let mut counts = vec![0usize];
    for words in words {
        let last = *counts.last().unwrap_or(&0);
        counts.push(last.saturating_add(words.max(1)));
    }
    counts
}

/// Text of the block an anchor points to. Kept pure for tests; the worker
/// runs it off the UI thread on its own chapter copy.
fn footnote_excerpt(parsed: &ParsedChapter, fragment: &str) -> Option<String> {
    let anchor = parsed.anchor(fragment)?;
    let block = parsed.blocks.get(anchor.block)?;
    Some(block.plain_text.clone())
}

fn valid_speech_rate(rate: f32) -> f32 {
    if rate.is_finite() {
        rate.clamp(0.5, 2.0)
    } else {
        1.0
    }
}

/// Format an estimated remaining time with the shared `time.*` keys.
fn format_duration(i18n: &I18n, minutes: f32) -> String {
    if !minutes.is_finite() || minutes <= 0.0 {
        return i18n.tr_args("time.minutes", &[("minutes", "0")]);
    }
    if minutes < 1.0 {
        return i18n.tr("time.less_than_minute");
    }
    let total = minutes.ceil() as u32;
    if total >= 60 {
        let hours = (total / 60).to_string();
        let minutes = (total % 60).to_string();
        i18n.tr_args(
            "time.hours_minutes",
            &[("hours", hours.as_str()), ("minutes", minutes.as_str())],
        )
    } else {
        let minutes = total.to_string();
        i18n.tr_args("time.minutes", &[("minutes", minutes.as_str())])
    }
}

impl Navigation {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    pub(super) fn dialog_open(&self) -> bool {
        self.open
    }

    pub(super) fn close_dialog(&mut self) -> bool {
        let was_open = self.open;
        self.open = false;
        self.focus_pending = false;
        was_open
    }

    pub(super) fn note_open(&self) -> bool {
        self.note.is_some()
    }

    pub(super) fn close_note(&mut self) -> bool {
        self.note.take().is_some()
    }

    /// Compute chapter word counts in the background. The worker stops at the
    /// next chapter boundary when a newer book replaced this navigation state.
    pub(super) fn start(&mut self, book: EpubBook, ctx: egui::Context) {
        *self = Self::default();
        let alive = Arc::downgrade(&self.lifetime);
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let chapter_count = book.index().chapters.len();
        std::thread::spawn(move || {
            let collect = || -> Option<Vec<usize>> {
                let mut archive = book.archive().ok()?;
                let mut words = Vec::with_capacity(chapter_count);
                for chapter in &book.index().chapters {
                    alive.upgrade()?;
                    let count = archive
                        .chapter(&chapter.path)
                        .map(|source| {
                            parse_chapter(&source)
                                .blocks
                                .iter()
                                .map(|block| block.plain_text.split_whitespace().count())
                                .sum::<usize>()
                        })
                        .unwrap_or(0);
                    words.push(count);
                }
                Some(cumulative_counts(words))
            };
            let counts = collect()
                .unwrap_or_else(|| cumulative_counts(std::iter::repeat_n(0, chapter_count)));
            if alive.upgrade().is_none() {
                return;
            }
            if tx.send(counts).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    fn remember(&mut self, pos: ReadingPosition) {
        self.regular.get_or_insert_with(|| pos.clone());
        if self.back.last() != Some(&pos) {
            if self.back.len() == 256 {
                self.back.remove(0);
            }
            self.back.push(pos);
        }
        self.forward.clear();
    }

    fn step(&mut self, forward: bool, current: ReadingPosition) -> Option<ReadingPosition> {
        let (from, to) = if forward {
            (&mut self.forward, &mut self.back)
        } else {
            (&mut self.back, &mut self.forward)
        };
        let pos = from.pop()?;
        if to.last() != Some(&current) {
            if to.len() == 256 {
                to.remove(0);
            }
            to.push(current);
        }
        Some(pos)
    }

    fn take_regular(&mut self) -> Option<ReadingPosition> {
        let pos = self.regular.take()?;
        self.back.clear();
        self.forward.clear();
        Some(pos)
    }

    /// Weighted overall progress, remaining words in the chapter and remaining
    /// words in the book.
    pub(super) fn progress(&self, chapter: usize, fraction: f32) -> Option<(f32, usize, usize)> {
        let start = *self.counts.get(chapter)?;
        let end = *self.counts.get(chapter + 1)?;
        let total = *self.counts.last()?;
        if total == 0 || end <= start {
            return None;
        }
        let fraction = if fraction.is_finite() {
            fraction.clamp(0., 1.)
        } else {
            0.
        };
        let left = ((end - start) as f32 * (1. - fraction)).round() as usize;
        Some(((end - left) as f32 / total as f32, left, total - end + left))
    }

    fn destination(&self, fraction: f32) -> Option<(usize, f32)> {
        let total = *self.counts.last()?;
        if self.counts.len() < 2 || total == 0 {
            return None;
        }
        let fraction = if fraction.is_finite() {
            fraction.clamp(0., 1.)
        } else {
            0.
        };
        let word = fraction * total as f32;
        let chapter = self
            .counts
            .partition_point(|&n| n as f32 <= word)
            .saturating_sub(1)
            .min(self.counts.len() - 2);
        let start = self.counts[chapter];
        let span = self.counts[chapter + 1] - start;
        let local = if span == 0 {
            0.
        } else {
            (word - start as f32) / span as f32
        };
        Some((chapter, local.clamp(0., 1.)))
    }

    #[cfg(test)]
    pub(super) fn history_state(&self) -> (usize, usize, bool) {
        (self.back.len(), self.forward.len(), self.regular.is_some())
    }

    #[cfg(test)]
    pub(super) fn note_state(&self) -> Option<Option<String>> {
        self.note.as_ref().map(|note| note.text.clone())
    }

    #[cfg(test)]
    pub(super) fn counts_loaded(&self) -> bool {
        self.counts.len() > 1
    }

    #[cfg(test)]
    pub(super) fn destination_at(&self, fraction: f32) -> Option<(usize, f32)> {
        self.destination(fraction)
    }
}

impl ReaderApp {
    pub(super) fn remember_jump(&mut self) {
        if let Some(pos) = self.reader.current_position() {
            self.nav.remember(pos);
        }
    }

    pub(super) fn navigate(&mut self, forward: bool) {
        if self.view.pending_chapter.is_some() {
            return;
        }
        let Some(current) = self.reader.current_position() else {
            return;
        };
        let Some(pos) = self.nav.step(forward, current) else {
            return;
        };
        self.go_to_position(pos);
    }

    pub(super) fn resume_regular(&mut self) {
        if let Some(pos) = self.nav.take_regular() {
            self.go_to_position(pos);
        }
    }

    pub(super) fn open_navigation(&mut self) {
        if self.nav.note.is_some() {
            return;
        }
        let Some((chapter_idx, chapter_count)) = self
            .view
            .book
            .as_ref()
            .map(|book| (book.chapter_idx, book.index.chapters.len()))
        else {
            return;
        };
        if chapter_count == 0 {
            return;
        }
        self.close_sidebar_if_overlay();
        self.chrome.close_tools();
        self.nav.chapter = (chapter_idx + 1).min(chapter_count);
        self.nav.percent = self
            .nav
            .progress(chapter_idx, self.reader.chapter_progress())
            .map_or(0., |p| p.0 * 100.);
        self.nav.percent_touched = false;
        self.nav.open = true;
        self.nav.focus_pending = true;
        self.ctx.request_repaint();
    }

    /// Open the local footnote popup for `target`. The chapter is read and
    /// parsed on a worker; the UI only displays the finished excerpt.
    pub(super) fn show_footnote(&mut self, target: Target) {
        let Some(book) = self.view.book.as_ref() else {
            return;
        };
        let source = book.book.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.ctx.clone();
        self.nav.note = Some(Note {
            target: target.clone(),
            rx,
            text: None,
        });
        std::thread::spawn(move || {
            let text = source.chapter(&target.path).ok().and_then(|source| {
                let parsed = parse_chapter(&source);
                footnote_excerpt(&parsed, target.fragment.as_deref()?)
            });
            let _ = tx.send(text);
            ctx.request_repaint();
        });
    }

    fn footnote_ui(&mut self, ui: &mut egui::Ui) {
        let Some(mut note) = self.nav.note.take() else {
            return;
        };
        // Poll the channel only until an excerpt or the missing notice arrived.
        // A disconnected channel must not overwrite a successfully shown text.
        if note.text.is_none() {
            match note.rx.try_recv() {
                Ok(result) => {
                    note.text = Some(result.unwrap_or_else(|| self.i18n.tr("footnote.missing")));
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    note.text = Some(self.i18n.tr("footnote.missing"));
                }
            }
        }
        let title = self.i18n.tr("footnote.title");
        let go = self.i18n.tr("nav.go");
        let dismiss = self.i18n.tr("notice.dismiss");
        let mut jump = false;
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("footnote")).show(ui.ctx(), |ui| {
            ui.set_max_width(420.);
            ui.strong(&title);
            egui::ScrollArea::vertical()
                .max_height(240.)
                .show(ui, |ui| ui.label(note.text.as_deref().unwrap_or("…")));
            ui.horizontal(|ui| {
                if ui.button(&go).clicked() {
                    jump = true;
                    ui.close();
                }
                if ui.button(&dismiss).clicked() {
                    close = true;
                    ui.close();
                }
            });
        });
        if modal.should_close() {
            close = true;
        }
        if jump {
            let target = note.target.clone();
            self.nav.note = None;
            self.remember_jump();
            self.jump_to(target);
            ui.ctx()
                .memory_mut(|m| m.request_focus(chapter::document_id()));
            self.ctx.request_repaint();
            return;
        }
        if !close {
            self.nav.note = Some(note);
        } else if self.view.book.is_some() {
            ui.ctx()
                .memory_mut(|m| m.request_focus(chapter::document_id()));
        }
    }

    #[cfg(test)]
    pub(super) fn progress_summary_for(
        &self,
        chapter_idx: usize,
        chapter_count: usize,
        chapter_progress: f32,
    ) -> Vec<String> {
        self.progress_summary_lines(chapter_idx, chapter_count, chapter_progress)
    }

    /// Full progress summary for the tooltip and go-to dialog: chapter number,
    /// weighted percentage and remaining reading/listening times for both
    /// chapter and book. Uses explicit chapter/book labels.
    fn progress_summary_lines(
        &self,
        chapter_idx: usize,
        chapter_count: usize,
        chapter_progress: f32,
    ) -> Vec<String> {
        let i18n = &self.i18n;
        let current = (chapter_idx + 1).to_string();
        let total = chapter_count.to_string();
        let chapter_line = i18n.tr_args(
            "progress.chapter",
            &[("current", current.as_str()), ("total", total.as_str())],
        );
        let mut lines = vec![i18n.tr("progress.title")];
        let Some((fraction, chapter_words, book_words)) =
            self.nav.progress(chapter_idx, chapter_progress)
        else {
            lines.push(chapter_line);
            return lines;
        };
        let percent_text = format!("{:.0}", fraction * 100.);
        let percent = i18n.tr_args("progress.percent", &[("value", percent_text.as_str())]);
        lines.push(format!("{chapter_line} · {percent}"));
        let rate = valid_speech_rate(self.data.preferences.speech_rate);
        let reading = |words: usize| format_duration(i18n, words as f32 / 220.);
        let listening = |words: usize| format_duration(i18n, words as f32 / (150. * rate));
        let chapter_read_time = reading(chapter_words);
        let chapter_listen_time = listening(chapter_words);
        let book_read_time = reading(book_words);
        let book_listen_time = listening(book_words);
        let chapter_read = i18n.tr_args(
            "progress.remaining_reading",
            &[("time", chapter_read_time.as_str())],
        );
        let chapter_listen = i18n.tr_args(
            "progress.remaining_listening",
            &[("time", chapter_listen_time.as_str())],
        );
        let book_read = i18n.tr_args(
            "progress.remaining_reading",
            &[("time", book_read_time.as_str())],
        );
        let book_listen = i18n.tr_args(
            "progress.remaining_listening",
            &[("time", book_listen_time.as_str())],
        );
        lines.push(format!(
            "{}: {} · {}",
            i18n.tr("nav.chapter"),
            chapter_read,
            chapter_listen
        ));
        lines.push(format!(
            "{}: {} · {}",
            i18n.tr("progress.book"),
            book_read,
            book_listen
        ));
        lines
    }

    pub(super) fn navigation_ui(&mut self, ui: &mut egui::Ui, bar: egui::Rect) {
        let Some((chapter_idx, chapter_count)) = self
            .view
            .book
            .as_ref()
            .map(|book| (book.chapter_idx, book.index.chapters.len()))
        else {
            return;
        };
        let chapter_progress = self.reader.chapter_progress();

        if self.nav.note.is_none() {
            if let Some(target) = self.reader.take_footnote() {
                self.show_footnote(target);
            }
        }

        if let Some(rx) = &self.nav.rx {
            match rx.try_recv() {
                Ok(counts) => {
                    self.nav.counts = counts;
                    self.nav.rx = None;
                    if self.nav.open && !self.nav.percent_touched {
                        if let Some(progress) = self.nav.progress(chapter_idx, chapter_progress) {
                            self.nav.percent = progress.0 * 100.;
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.nav.rx = None;
                }
            }
        }

        self.footnote_ui(ui);
        if self.nav.note.is_some() {
            return;
        }
        let summary_lines =
            self.progress_summary_lines(chapter_idx, chapter_count, chapter_progress);

        if bar.is_positive()
            && !self.nav.open
            && self.nav.note.is_none()
            && self.reader.zoom.is_none()
        {
            let strip = egui::Rect::from_min_max(
                bar.left_bottom() - egui::vec2(0., 6.),
                bar.right_bottom(),
            );
            let go = self.i18n.tr("nav.go");
            let tooltip = summary_lines.join("\n");
            let response = ui
                .interact(strip, ui.scope_id().with("progress"), egui::Sense::click())
                .on_hover_text(&tooltip)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &go));
            if response.clicked() {
                let target = response.interact_pointer_pos().and_then(|pos| {
                    let fraction = ((pos.x - bar.left()) / bar.width().max(1.)).clamp(0., 1.);
                    self.nav.destination(fraction)
                });
                if let Some((chapter, local)) = target {
                    self.remember_jump();
                    self.request_chapter_fraction(chapter, local);
                } else {
                    self.open_navigation();
                }
            } else if response.secondary_clicked() {
                self.open_navigation();
            }
        }

        let t_go = self.i18n.tr("nav.go");
        let t_back = self.i18n.tr("nav.back");
        let t_forward = self.i18n.tr("nav.forward");
        let t_resume = self.i18n.tr("nav.resume");
        let t_chapter = self.i18n.tr("nav.chapter");
        let t_percent = self.i18n.tr("nav.percent");
        let was_open = self.nav.open;
        let mut open = self.nav.open;
        let mut target: Option<(usize, f32)> = None;
        let mut history: Option<bool> = None;
        let mut resume = false;
        if open {
            let chapters = chapter_count.max(1);
            let nav = &mut self.nav;
            let focus_pending = nav.focus_pending;
            nav.focus_pending = false;
            egui::Window::new(&t_go)
                .id(egui::Id::unique("go-to"))
                .default_width(320.0)
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(!nav.back.is_empty(), egui::Button::new(&t_back))
                            .clicked()
                        {
                            history = Some(false);
                        }
                        if ui
                            .add_enabled(!nav.forward.is_empty(), egui::Button::new(&t_forward))
                            .clicked()
                        {
                            history = Some(true);
                        }
                    });
                    if ui
                        .add_enabled(nav.regular.is_some(), egui::Button::new(&t_resume))
                        .clicked()
                    {
                        resume = true;
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        let label = ui.label(&t_chapter);
                        let response = ui
                            .add(egui::DragValue::new(&mut nav.chapter).range(1..=chapters))
                            .labelled_by(label.id);
                        if focus_pending {
                            response.request_focus();
                        }
                        let go = ui.button(&t_go);
                        go.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Button,
                                true,
                                format!("{t_go} {t_chapter}"),
                            )
                        });
                        if go.clicked() {
                            let chapter = nav.chapter.clamp(1, chapters);
                            target = Some((chapter - 1, 0.));
                        }
                    });
                    ui.add_enabled_ui(!nav.counts.is_empty(), |ui| {
                        ui.horizontal(|ui| {
                            let label = ui.label(&t_percent);
                            let response = ui
                                .add(egui::Slider::new(&mut nav.percent, 0.0..=100.0).suffix("%"))
                                .labelled_by(label.id);
                            if response.changed() {
                                nav.percent_touched = true;
                            }
                            let go = ui.button(&t_go);
                            go.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Button,
                                    true,
                                    format!("{t_go} {t_percent}"),
                                )
                            });
                            if go.clicked() {
                                target = nav.destination(nav.percent / 100.);
                            }
                        });
                    });
                    ui.separator();
                    for line in &summary_lines {
                        ui.label(line);
                    }
                });
            nav.chapter = nav.chapter.clamp(1, chapters);
            nav.open = open && !resume && history.is_none() && target.is_none();
            if !nav.open {
                nav.focus_pending = false;
            }
        } else {
            self.nav.focus_pending = false;
        }

        let closed = was_open && !self.nav.open;
        if resume {
            self.resume_regular();
        } else if let Some(direction) = history {
            self.navigate(direction);
        } else if let Some((chapter, fraction)) = target {
            self.remember_jump();
            self.request_chapter_fraction(chapter, fraction);
        }
        if closed && self.view.book.is_some() {
            ui.ctx()
                .memory_mut(|m| m.request_focus(chapter::document_id()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(chapter: &str, block: usize) -> ReadingPosition {
        ReadingPosition {
            book_id: "book".into(),
            chapter: chapter.into(),
            block,
            char_offset: 0,
        }
    }

    #[test]
    fn weighted_progress_handles_uneven_and_empty_chapters() {
        // Word counts 2, 500, 1 (empty clamps to one), 50 -> total 553.
        let nav = Navigation {
            counts: cumulative_counts([2, 500, 0, 50]),
            ..Default::default()
        };
        assert_eq!(nav.counts, vec![0, 2, 502, 503, 553]);

        let (fraction, left, remaining) = nav.progress(1, 0.5).unwrap();
        assert!((fraction - 252. / 553.).abs() < 1e-6);
        assert_eq!(left, 250);
        assert_eq!(remaining, 51 + 250);
        assert_eq!(nav.progress(0, 0.0).unwrap(), (0., 2, 553));
        let (fraction, left, remaining) = nav.progress(3, 1.0).unwrap();
        assert!((fraction - 1.).abs() < 1e-6);
        assert_eq!((left, remaining), (0, 0));
        assert!(nav.progress(4, 0.0).is_none());
    }

    #[test]
    fn percent_destination_inverse_and_end_of_book() {
        let nav = Navigation {
            counts: cumulative_counts([2, 500, 0, 50]),
            ..Default::default()
        };
        assert_eq!(nav.destination(0.0), Some((0, 0.)));
        let (chapter, local) = nav.destination(252. / 553.).unwrap();
        assert_eq!(chapter, 1);
        assert!((local - 0.5).abs() < 1e-5);
        // A jump to the next chapter boundary lands at its start.
        assert_eq!(nav.destination(2. / 553.), Some((1, 0.)));
        // 100 % and beyond go to the last word of the last chapter.
        assert_eq!(nav.destination(1.0), Some((3, 1.0)));
        assert_eq!(nav.destination(2.0), Some((3, 1.0)));
        assert_eq!(nav.destination(f32::NAN), Some((0, 0.)));
        assert_eq!(
            Navigation::default().destination(0.5),
            None,
            "counts are not loaded yet"
        );
    }

    #[test]
    fn history_keeps_regular_position_and_does_not_recurse() {
        let mut nav = Navigation::default();
        let a = pos("ch1", 1);
        let b = pos("ch1", 2);
        let c = pos("ch2", 0);
        assert_eq!(nav.step(false, a.clone()), None);
        nav.remember(a.clone());
        nav.remember(a.clone());
        assert_eq!(nav.history_state(), (1, 0, true));
        nav.remember(b.clone());
        assert_eq!(nav.history_state(), (2, 0, true));
        // Back from C returns to B and stores C forward; regular stays A.
        assert_eq!(nav.step(false, c.clone()), Some(b.clone()));
        assert_eq!(nav.history_state(), (1, 1, true));
        assert_eq!(nav.step(false, b.clone()), Some(a.clone()));
        assert_eq!(nav.history_state(), (0, 2, true));
        assert_eq!(nav.step(false, a.clone()), None);
        assert_eq!(nav.step(true, a.clone()), Some(b.clone()));
        assert_eq!(nav.history_state(), (1, 1, true));
        assert_eq!(nav.step(true, b.clone()), Some(c.clone()));
        assert_eq!(nav.history_state(), (2, 0, true));
        assert_eq!(nav.step(true, c.clone()), None);
        assert_eq!(nav.take_regular(), Some(a));
        assert_eq!(nav.history_state(), (0, 0, false));
        // A fresh jump clears the forward stack.
        nav.remember(b.clone());
        assert_eq!(nav.step(false, c.clone()), Some(b.clone()));
        nav.remember(c.clone());
        assert_eq!(nav.history_state(), (1, 0, true));
    }

    #[test]
    fn remaining_time_formats_with_shared_time_keys() {
        use crate::model::{Language, LanguagePref};
        let i18n = I18n::load(LanguagePref::En, Language::En);
        assert_eq!(format_duration(&i18n, 0.0), "0 min");
        assert_eq!(
            format_duration(&i18n, 0.2),
            i18n.tr("time.less_than_minute")
        );
        assert_eq!(format_duration(&i18n, 12.0), "12 min");
        assert_eq!(format_duration(&i18n, 65.0), "1 h 5 min");
        assert_eq!(format_duration(&i18n, f32::NAN), "0 min");
    }

    #[test]
    fn footnote_excerpt_uses_local_anchor_and_reports_missing() {
        let parsed = parse_chapter(&crate::model::ChapterSource {
            path: "OEBPS/ch.xhtml".into(),
            xhtml: "<html><body><p>Main text<a id=\"fn\" href=\"#n\">1</a></p><p id=\"note\">The footnote text.</p></body></html>".into(),
        });
        assert_eq!(
            footnote_excerpt(&parsed, "note"),
            Some("The footnote text.".into())
        );
        assert_eq!(footnote_excerpt(&parsed, "missing"), None);
    }
}
