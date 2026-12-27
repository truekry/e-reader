//! Local speech synthesis.

pub mod dictionary;
mod player;
pub mod sentence;
mod server;
mod stretch;
mod transport;
pub mod voices;

use crate::model::Preferences;
use dictionary::Rule;
use sentence::{Pause, Sentence};
use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    mpsc, Arc,
};
use voices::{Catalog, Voice};

pub(crate) struct Control {
    pub stopped: AtomicBool,
    pub paused: AtomicBool,
    /// Output volume in percent (0..=100), read by the player for each buffer.
    pub volume: AtomicU32,
}

impl Default for Control {
    fn default() -> Self {
        Self {
            stopped: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            volume: AtomicU32::new(100),
        }
    }
}

impl Control {
    pub(crate) fn set_volume(&self, percent: u32) {
        self.volume.store(percent.min(100), Ordering::Release);
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(crate) enum Event {
    /// Index into the full `sentences` slice passed to [`run`], also with `start > 0`.
    SegmentStarted(usize),
    Buffering,
    Playing,
    Finished,
    Failed(&'static str),
}

struct Chunk {
    sentence: usize,
    pcm: Vec<i16>,
}

#[derive(Clone, Copy)]
pub(crate) struct Pauses {
    sentence: u32,
    line: u32,
    paragraph: u32,
}

impl From<&Preferences> for Pauses {
    fn from(prefs: &Preferences) -> Self {
        Self {
            sentence: prefs.sentence_pause_ms,
            line: prefs.line_pause_ms,
            paragraph: prefs.paragraph_pause_ms,
        }
    }
}

impl Pauses {
    fn frames(self, kind: Pause) -> usize {
        let ms = match kind {
            Pause::Sentence => self.sentence,
            Pause::Line => self.line,
            Pause::Paragraph => self.paragraph,
        };
        ms.min(5000) as usize * 24
    }
}

fn silence(
    mut frames: usize,
    send: &mut impl FnMut(Vec<i16>) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    while frames > 0 {
        let n = frames.min(2400);
        send(vec![0; n])?;
        frames -= n;
    }
    Ok(())
}

// Hold only the count of trailing zeros: Pocket TTS pads every response by 200 ms.
fn unpad(
    mut pcm: Vec<i16>,
    pending: &mut usize,
    send: &mut impl FnMut(Vec<i16>) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    if let Some(last) = pcm.iter().rposition(|&s| s != 0) {
        silence(*pending, send)?;
        *pending = pcm.len() - last - 1;
        pcm.truncate(last + 1);
        send(pcm)?;
    } else {
        *pending += pcm.len();
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn synthesize(
    root: &Path,
    voice: &Voice,
    sentences: &[Sentence],
    rules: &[Rule],
    pauses: Pauses,
    rate: f32,
    start: usize,
    control: &Control,
    tx: mpsc::SyncSender<Chunk>,
) -> Result<(), &'static str> {
    let dictionary = dictionary::Dictionary::prepare(rules, &voice.language);
    let server = server::Server::start(root, voice, control)?;
    for (sentence, original) in sentences.iter().enumerate().skip(start) {
        let mut send_raw = |pcm: Vec<i16>| {
            tx.send(Chunk { sentence, pcm })
                .map_err(|_| "tts.error_audio")
        };
        let mut stretch = stretch::Stretcher::new(rate);
        let mut send = |pcm: Vec<i16>| stretch.push(&pcm, &mut send_raw);
        let spoken = dictionary.apply(&original.text);
        for part in sentence::split_long(&spoken) {
            if control.stopped.load(Ordering::Acquire) {
                return Ok(());
            }
            let mut pending = 0;
            transport::stream(server.connect()?, part, control, |pcm| {
                unpad(pcm, &mut pending, &mut send)
            })?;
            silence(pending.saturating_sub(4800), &mut send)?;
        }
        drop(send);
        stretch.finish(&mut send_raw)?;
        if sentence + 1 < sentences.len() {
            silence(pauses.frames(original.pause), &mut send_raw)?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run(
    root: &Path,
    voice: Voice,
    sentences: Arc<[Sentence]>,
    rules: Vec<Rule>,
    pauses: Pauses,
    rate: f32,
    start: usize,
    control: &Control,
    emit: impl Fn(Event),
) {
    let (tx, rx) = mpsc::sync_channel(24);
    let result = std::thread::scope(|scope| {
        let producer = scope.spawn(move || {
            synthesize(
                root, &voice, &sentences, &rules, pauses, rate, start, control, tx,
            )
        });
        let played = player::play(rx, control, &emit);
        if played.is_err() {
            control.stopped.store(true, Ordering::Release);
        }
        played.and(producer.join().unwrap_or(Err("tts.error_engine")))
    });
    emit(match result {
        Ok(()) => Event::Finished,
        Err(key) => Event::Failed(key),
    });
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Playback {
    #[default]
    Idle,
    Loading,
    Playing,
    Paused,
    Buffering,
}

#[derive(Debug)]
pub enum Command {
    Preview(String, Vec<Rule>),
    Scan,
    Save(Vec<Rule>),
    Toggle,
    Stop,
    /// Jump to the previous (-1) or next (+1) sentence of the active session.
    StepSentence(i32),
}

#[derive(Default, Debug)]
pub struct SpeechUi {
    pub catalog: Catalog,
    pub languages_missing: bool,
    pub scanning: bool,
    pub rules: Vec<Rule>,
    pub dictionary_error: Option<&'static str>,
    pub saving: bool,
    pub playback: Playback,
    pub command: Option<Command>,
    /// Effective voice for the open book; falls back to the global preference.
    pub active_voice_id: Option<String>,
    /// Wall-clock instant when the sleep timer pauses playback.
    pub sleep_deadline: Option<std::time::Instant>,
    /// Pause before the automatic chapter switch; exclusive with `sleep_deadline`.
    pub sleep_at_chapter_end: bool,
}

impl SpeechUi {
    pub fn selected(&self, prefs: &Preferences) -> Option<&Voice> {
        if self.catalog.unavailable.is_some() || self.scanning {
            return None;
        }
        let id = self.active_voice_id.as_ref().or(prefs.voice_id.as_ref())?;
        self.catalog.voices.iter().find(|voice| &voice.id == id)
    }

    pub fn sleep_remaining(&self, now: std::time::Instant) -> Option<std::time::Duration> {
        self.sleep_deadline
            .map(|deadline| deadline.saturating_duration_since(now))
    }

    pub fn start_sleep_timer(&mut self, now: std::time::Instant, minutes: u32) {
        self.sleep_at_chapter_end = false;
        self.sleep_deadline =
            now.checked_add(std::time::Duration::from_secs(u64::from(minutes) * 60));
    }

    pub fn start_sleep_chapter(&mut self) {
        self.sleep_deadline = None;
        self.sleep_at_chapter_end = true;
    }

    pub fn cancel_sleep_timer(&mut self) {
        self.sleep_deadline = None;
        self.sleep_at_chapter_end = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn pauses_replace_engine_padding_without_losing_samples() {
        let settings = Preferences {
            sentence_pause_ms: 0,
            line_pause_ms: 123,
            paragraph_pause_ms: 5000,
            ..Default::default()
        };
        let pauses = Pauses::from(&settings);
        assert_eq!(pauses.frames(Pause::Sentence), 0);
        assert_eq!(pauses.frames(Pause::Line), 2952);
        assert_eq!(pauses.frames(Pause::Paragraph), 120000);
        let mut output = vec![];
        let mut send = |v: Vec<i16>| {
            assert!(v.len() <= 2400);
            output.extend(v);
            Ok(())
        };
        let mut pending = 0;
        for samples in [vec![2, 0, 0], vec![0, 4], vec![0; 2400], vec![0; 2400]] {
            unpad(samples, &mut pending, &mut send).unwrap();
        }
        assert_eq!(pending, 4800);
        silence(pauses.frames(Pause::Line), &mut send).unwrap();
        assert_eq!(output.len(), 2957);
        assert_eq!(output[..5], [2, 0, 0, 0, 4]);
    }

    #[test]
    fn sleep_timer_counts_down_and_can_be_cancelled() {
        let now = Instant::now();
        let mut ui = SpeechUi::default();
        assert_eq!(ui.sleep_remaining(now), None);
        ui.start_sleep_timer(now, 15);
        assert_eq!(ui.sleep_remaining(now), Some(Duration::from_secs(15 * 60)));
        assert_eq!(
            ui.sleep_remaining(now + Duration::from_secs(60)),
            Some(Duration::from_secs(14 * 60))
        );
        assert_eq!(
            ui.sleep_remaining(now + Duration::from_secs(16 * 60)),
            Some(Duration::ZERO)
        );
        ui.start_sleep_chapter();
        assert!(ui.sleep_at_chapter_end);
        assert_eq!(ui.sleep_remaining(now), None);
        ui.start_sleep_timer(now, 5);
        assert!(!ui.sleep_at_chapter_end, "time timer replaces chapter mode");
        assert_eq!(ui.sleep_remaining(now), Some(Duration::from_secs(5 * 60)));
        ui.start_sleep_chapter();
        assert_eq!(
            ui.sleep_remaining(now),
            None,
            "chapter mode replaces time timer"
        );
        ui.cancel_sleep_timer();
        assert_eq!(ui.sleep_remaining(now), None);
        assert!(!ui.sleep_at_chapter_end);
    }

    #[test]
    fn preview_never_matches_across_sentence_boundaries() {
        let rule = Rule {
            phrase: "fly. Pegasus".into(),
            spoken: "wrong".into(),
            ..Rule::default()
        };
        let input = " Two Pegasi fly. Pegasus stays. ";
        assert_eq!(
            dictionary::Dictionary::prepare(&[rule], "english").apply(input),
            input
        );
    }

    #[test]
    #[ignore = "requires installed English voice and Windows audio device"]
    fn windows_speech_stop_while_paused() {
        let root = std::path::PathBuf::from(std::env::var_os("READER_TTS_ROOT").unwrap());
        let voice = voices::scan(&root)
            .voices
            .into_iter()
            .find(|v| v.id == "english/alba")
            .unwrap();
        let sentence = Sentence {
            pause: Pause::Sentence,
            block: 0,
            start: 0,
            end: 15,
            text: "Two Pegasi fly.".into(),
        };
        let control = Control::default();
        let (tx, rx) = mpsc::channel();
        std::thread::scope(|scope| {
            let handle = scope.spawn(|| {
                run(
                    &root,
                    voice,
                    vec![sentence; 10].into(),
                    vec![],
                    Pauses::from(&Preferences::default()),
                    1.0,
                    0,
                    &control,
                    |event| {
                        tx.send(event).unwrap();
                    },
                )
            });
            assert_eq!(
                rx.recv_timeout(Duration::from_secs(40)).unwrap(),
                Event::Playing
            );
            control.paused.store(true, Ordering::Release);
            std::thread::sleep(Duration::from_secs(2));
            let stop = Instant::now();
            control.stopped.store(true, Ordering::Release);
            handle.join().unwrap();
            eprintln!("Stopped in {:?}", stop.elapsed());
            assert!(stop.elapsed() < Duration::from_secs(2));
            assert!(!rx.try_iter().any(|e| e == Event::SegmentStarted(1)));
        });
    }

    #[test]
    #[ignore = "plays audible samples; set READER_TTS_ROOT to an installed test directory"]
    fn windows_speech_session() {
        let root = std::path::PathBuf::from(std::env::var_os("READER_TTS_ROOT").unwrap());
        let catalog = voices::scan(&root);
        assert_eq!(catalog.unavailable, None, "{catalog:?}");
        let rules = vec![Rule {
            language: Some("english".into()),
            phrase: "Pegasi".into(),
            spoken: "pegasee".into(),
            case_sensitive: false,
        }];
        for id in ["english/alba", "english/anna", "german/juergen"] {
            let voice = catalog
                .voices
                .iter()
                .find(|v| v.id == id)
                .unwrap_or_else(|| panic!("{catalog:?}"));
            let (text, boundary) = match id {
                "english/alba" => ("Two Pegasi fly. *** Pegasus stays.", Pause::Sentence),
                "english/anna" => ("Two Pegasi fly.\nPegasus stays.", Pause::Line),
                _ => (
                    "Heute lesen wir zusammen.\n\nDas ist der zweite Satz.",
                    Pause::Paragraph,
                ),
            };
            let sentences: Arc<[Sentence]> = sentence::block_sentences(0, text).into();
            assert_eq!(sentences.len(), 2);
            assert_eq!(sentences[0].pause, boundary);
            assert!(!sentences[0].text.contains('*'));
            let start = Instant::now();
            let control = Control::default();
            let (tx, rx) = mpsc::channel();
            let events = std::thread::scope(|scope| {
                let rules = if id == "english/alba" {
                    vec![]
                } else {
                    rules.clone()
                };
                let handle = scope.spawn(|| {
                    run(
                        &root,
                        voice.clone(),
                        sentences,
                        rules,
                        Pauses::from(&Preferences::default()),
                        1.0,
                        0,
                        &control,
                        |event| {
                            tx.send(event).unwrap();
                        },
                    )
                });
                let mut events = Vec::new();
                loop {
                    let event = rx.recv_timeout(Duration::from_secs(40)).unwrap();
                    eprintln!("{id} {:?} {event:?}", start.elapsed());
                    events.push(event);
                    if event == Event::SegmentStarted(0) {
                        control.paused.store(true, Ordering::Release);
                        std::thread::sleep(Duration::from_millis(300));
                        control.paused.store(false, Ordering::Release);
                    }
                    if matches!(event, Event::Finished | Event::Failed(_)) {
                        break;
                    }
                }
                handle.join().unwrap();
                events
            });
            assert_eq!(events.last(), Some(&Event::Finished));
            let indices = events
                .iter()
                .filter_map(|e| match e {
                    Event::SegmentStarted(i) => Some(*i),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(indices, [0, 1]);
        }
    }
}
