//! WinMM audio playback for synthesized speech.

use std::collections::VecDeque;
use std::mem::size_of;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::thread;
use std::time::Duration;

use windows_sys::Win32::Media::Audio::{
    waveOutClose, waveOutGetPosition, waveOutOpen, waveOutPause, waveOutPrepareHeader,
    waveOutReset, waveOutRestart, waveOutUnprepareHeader, waveOutWrite, CALLBACK_NULL, HWAVEOUT,
    WAVEFORMATEX, WAVEHDR, WAVE_FORMAT_PCM, WAVE_MAPPER,
};
use windows_sys::Win32::Media::{MMSYSERR_NOERROR, MMTIME, TIME_BYTES, TIME_MS, TIME_SAMPLES};

use super::{Chunk, Control, Event};

/// Scale signed 16-bit samples by `percent` (0..=100) with rounding.
fn scale_volume(pcm: &mut [i16], percent: u32) {
    let gain = percent.min(100) as i32;
    if gain == 100 {
        return;
    }
    for sample in pcm {
        let scaled = i32::from(*sample) * gain;
        *sample = ((scaled + if scaled >= 0 { 50 } else { -50 }) / 100) as i16;
    }
}

const ERROR_AUDIO: &str = "tts.error_audio";
const SAMPLE_RATE: u64 = 24_000;
const BYTES_PER_FRAME: u64 = 2;
/// WinMM gets at most 0.5 s of audio beyond what has already been played.
const MAX_AHEAD_FRAMES: u64 = SAMPLE_RATE / 2;
const POLL_INTERVAL: Duration = Duration::from_millis(5);
const WAVEHDR_SIZE: u32 = size_of::<WAVEHDR>() as u32;
const MMTIME_SIZE: u32 = size_of::<MMTIME>() as u32;

/// Play chunks (24 kHz mono 16-bit, at most 2400 frames each) on the default
/// WinMM output device until the sender disconnects and the final frame has
/// been played, or until `control.stopped` is set.
///
/// `Finished` and `Failed` are emitted by the caller, never here.
pub fn play(
    rx: Receiver<Chunk>,
    control: &Control,
    emit: impl Fn(Event),
) -> Result<(), &'static str> {
    if control.stopped.load(Ordering::Acquire) {
        return Ok(());
    }
    let mut output = WinOutput::open()?;
    run(&mut output, rx, control, emit)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Idle,
    Playing,
    Buffering,
}

trait Output {
    fn write(&mut self, pcm: Box<[i16]>, end_frame: u64) -> Result<(), &'static str>;
    fn position(&mut self) -> Result<u64, &'static str>;
    fn pause(&mut self) -> Result<(), &'static str>;
    fn restart(&mut self) -> Result<(), &'static str>;
    fn reset(&mut self) -> Result<(), &'static str>;
    fn wait(&self);
}

fn run<D: Output>(
    output: &mut D,
    rx: Receiver<Chunk>,
    control: &Control,
    emit: impl Fn(Event),
) -> Result<(), &'static str> {
    let mut written: u64 = 0;
    let mut segments: VecDeque<(u64, usize)> = VecDeque::new();
    let mut last_sentence: Option<usize> = None;
    let mut pending: Option<Chunk> = None;
    let mut disconnected = false;
    let mut paused = false;
    let mut status = Status::Idle;

    loop {
        if control.stopped.load(Ordering::Acquire) {
            let _ = output.reset();
            return Ok(());
        }

        let want_pause = control.paused.load(Ordering::Acquire);
        let mut resumed = false;
        if want_pause != paused {
            if want_pause {
                output.pause()?;
            } else {
                output.restart()?;
                resumed = true;
            }
            paused = want_pause;
        }

        let position = output.position()?;

        // A segment starts once the playback position has moved past its first
        // frame, so queued look-ahead never marks a sentence early.
        while let Some(&(start, sentence)) = segments.front() {
            if start >= position {
                break;
            }
            segments.pop_front();
            #[cfg(test)]
            if std::env::var_os("READER_TTS_ROOT").is_some() {
                eprintln!(
                    "sentence {sentence}: {} frames after boundary",
                    position - start
                );
            }
            emit(Event::SegmentStarted(sentence));
        }

        // Keep WinMM at most MAX_AHEAD_FRAMES ahead of the playback position.
        loop {
            if pending.is_none() && !disconnected {
                match rx.try_recv() {
                    Ok(chunk) => pending = Some(chunk),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
            let Some(chunk) = pending.take() else {
                break;
            };
            let frames = chunk.pcm.len() as u64;
            if frames == 0 {
                continue;
            }
            if written.saturating_sub(position) + frames > MAX_AHEAD_FRAMES {
                pending = Some(chunk);
                break;
            }
            let start = written;
            let mut pcm = chunk.pcm;
            let volume = control.volume.load(Ordering::Relaxed);
            scale_volume(&mut pcm, volume);
            output.write(pcm.into_boxed_slice(), written + frames)?;
            written += frames;
            if last_sentence != Some(chunk.sentence) {
                segments.push_back((start, chunk.sentence));
                last_sentence = Some(chunk.sentence);
            }
        }

        if disconnected && position >= written && pending.is_none() {
            return Ok(());
        }

        let unplayed = written.saturating_sub(position);
        let now_playing = unplayed > 0 && !paused;
        match status {
            Status::Idle | Status::Buffering if now_playing => {
                emit(Event::Playing);
                status = Status::Playing;
            }
            Status::Playing if now_playing && resumed => emit(Event::Playing),
            Status::Playing if !now_playing && !paused && !disconnected && written > 0 => {
                emit(Event::Buffering);
                status = Status::Buffering;
            }
            _ => {}
        }

        output.wait();
    }
}

/// Convert the time unit the driver actually returned into played frames.
fn frames_from_mmtime(mmt: MMTIME) -> Option<u64> {
    let kind = mmt.wType;
    // SAFETY: the union member is selected by the format tag the driver wrote.
    match kind {
        TIME_SAMPLES => Some(u64::from(unsafe { mmt.u.sample })),
        TIME_BYTES => Some(u64::from(unsafe { mmt.u.cb }) / BYTES_PER_FRAME),
        TIME_MS => Some(u64::from(unsafe { mmt.u.ms }) * SAMPLE_RATE / 1000),
        _ => None,
    }
}

struct Buffer {
    data: Box<[i16]>,
    header: WAVEHDR,
    end: u64,
}

struct WinOutput {
    handle: HWAVEOUT,
    pending: VecDeque<Box<Buffer>>,
}

impl WinOutput {
    fn open() -> Result<Self, &'static str> {
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: SAMPLE_RATE as u32,
            nAvgBytesPerSec: (SAMPLE_RATE * BYTES_PER_FRAME) as u32,
            nBlockAlign: BYTES_PER_FRAME as u16,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut handle: HWAVEOUT = std::ptr::null_mut();
        // SAFETY: `format` is a fully initialized PCM descriptor and `handle`
        // is a valid out pointer; no callback is registered.
        let result = unsafe { waveOutOpen(&mut handle, WAVE_MAPPER, &format, 0, 0, CALLBACK_NULL) };
        if result != MMSYSERR_NOERROR || handle.is_null() {
            return Err(ERROR_AUDIO);
        }
        Ok(Self {
            handle,
            pending: VecDeque::new(),
        })
    }

    fn query_position(&self) -> Result<u64, &'static str> {
        // Some drivers ignore TIME_SAMPLES and answer in another unit; keep the
        // format they actually report and fall back to TIME_BYTES once.
        for requested in [TIME_SAMPLES, TIME_BYTES] {
            let mut mmt = MMTIME {
                wType: requested,
                ..Default::default()
            };
            // SAFETY: `mmt` is a writable buffer of MMTIME_SIZE bytes.
            let result = unsafe { waveOutGetPosition(self.handle, &mut mmt, MMTIME_SIZE) };
            if result != MMSYSERR_NOERROR {
                continue;
            }
            if let Some(frames) = frames_from_mmtime(mmt) {
                return Ok(frames);
            }
        }
        Err(ERROR_AUDIO)
    }

    fn release_played(&mut self, position: u64) {
        while self
            .pending
            .front()
            .is_some_and(|buffer| buffer.end <= position)
        {
            let Some(mut buffer) = self.pending.pop_front() else {
                break;
            };
            // SAFETY: the buffer lives on the heap and its header address is
            // stable since waveOutWrite.
            let result =
                unsafe { waveOutUnprepareHeader(self.handle, &mut buffer.header, WAVEHDR_SIZE) };
            if result != MMSYSERR_NOERROR {
                self.pending.push_front(buffer);
                break;
            }
        }
    }
}

impl Output for WinOutput {
    fn write(&mut self, pcm: Box<[i16]>, end: u64) -> Result<(), &'static str> {
        let mut buffer = Box::new(Buffer {
            data: pcm,
            header: WAVEHDR::default(),
            end,
        });
        buffer.header.lpData = buffer.data.as_ptr() as *mut u8;
        buffer.header.dwBufferLength = (buffer.data.len() * size_of::<i16>()) as u32;
        // SAFETY: the header is zero-initialized except for the data pointer
        // and length, and `buffer` stays at a fixed heap address.
        unsafe {
            if waveOutPrepareHeader(self.handle, &mut buffer.header, WAVEHDR_SIZE)
                != MMSYSERR_NOERROR
            {
                return Err(ERROR_AUDIO);
            }
            if waveOutWrite(self.handle, &mut buffer.header, WAVEHDR_SIZE) != MMSYSERR_NOERROR {
                waveOutUnprepareHeader(self.handle, &mut buffer.header, WAVEHDR_SIZE);
                return Err(ERROR_AUDIO);
            }
        }
        self.pending.push_back(buffer);
        Ok(())
    }

    fn position(&mut self) -> Result<u64, &'static str> {
        let frames = self.query_position()?;
        self.release_played(frames);
        Ok(frames)
    }

    fn pause(&mut self) -> Result<(), &'static str> {
        // SAFETY: `self.handle` is an open waveform-audio output handle.
        if unsafe { waveOutPause(self.handle) } != MMSYSERR_NOERROR {
            return Err(ERROR_AUDIO);
        }
        Ok(())
    }

    fn restart(&mut self) -> Result<(), &'static str> {
        // SAFETY: `self.handle` is an open waveform-audio output handle.
        if unsafe { waveOutRestart(self.handle) } != MMSYSERR_NOERROR {
            return Err(ERROR_AUDIO);
        }
        Ok(())
    }

    fn reset(&mut self) -> Result<(), &'static str> {
        // SAFETY: `self.handle` is an open waveform-audio output handle; reset
        // marks every queued buffer as done before we unprepare and drop them.
        let result = unsafe { waveOutReset(self.handle) };
        self.release_played(u64::MAX);
        if result != MMSYSERR_NOERROR {
            return Err(ERROR_AUDIO);
        }
        Ok(())
    }

    fn wait(&self) {
        thread::sleep(POLL_INTERVAL);
    }
}

impl Drop for WinOutput {
    fn drop(&mut self) {
        let _ = self.reset();
        // SAFETY: a failed close can leave a driver holding these pointers.
        if unsafe { waveOutClose(self.handle) } != MMSYSERR_NOERROR {
            for buffer in self.pending.drain(..) {
                Box::leak(buffer);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::time::Instant;
    use windows_sys::Win32::Media::{MMTIME_0, TIME_SMPTE};

    #[derive(Clone, Default)]
    struct FakeState {
        position: u64,
        written_end: u64,
        paused: bool,
        writes: u32,
        pause_calls: u32,
        restart_calls: u32,
        reset_calls: u32,
        max_ahead: u64,
        fail_write: bool,
        written: Vec<i16>,
    }

    struct FakeOutput {
        state: Arc<Mutex<FakeState>>,
    }

    impl Output for FakeOutput {
        fn write(&mut self, pcm: Box<[i16]>, end: u64) -> Result<(), &'static str> {
            let mut state = self.state.lock().unwrap();
            if state.fail_write {
                return Err(ERROR_AUDIO);
            }
            state.written_end = end;
            state.writes += 1;
            state.max_ahead = state.max_ahead.max(end.saturating_sub(state.position));
            state.written.extend_from_slice(&pcm);
            let frames = pcm.len() as u64;
            assert!(end.saturating_sub(frames) + frames == end);
            Ok(())
        }

        fn position(&mut self) -> Result<u64, &'static str> {
            Ok(self.state.lock().unwrap().position)
        }

        fn pause(&mut self) -> Result<(), &'static str> {
            let mut state = self.state.lock().unwrap();
            state.paused = true;
            state.pause_calls += 1;
            Ok(())
        }

        fn restart(&mut self) -> Result<(), &'static str> {
            let mut state = self.state.lock().unwrap();
            state.paused = false;
            state.restart_calls += 1;
            Ok(())
        }

        fn reset(&mut self) -> Result<(), &'static str> {
            let mut state = self.state.lock().unwrap();
            state.reset_calls += 1;
            state.paused = false;
            Ok(())
        }

        fn wait(&self) {
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn chunk(sentence: usize, frames: usize) -> Chunk {
        Chunk {
            sentence,
            pcm: vec![0; frames],
        }
    }

    fn names(events: &Mutex<Vec<Event>>) -> Vec<String> {
        let events = events.lock().unwrap();
        events
            .iter()
            .map(|event| match event {
                Event::SegmentStarted(index) => format!("SegmentStarted({index})"),
                Event::Buffering => "Buffering".to_owned(),
                Event::Playing => "Playing".to_owned(),
                Event::Finished => "Finished".to_owned(),
                Event::Failed(key) => format!("Failed({key})"),
            })
            .collect()
    }

    fn expected(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    fn wait_for<T>(what: &str, mut probe: impl FnMut() -> Option<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(value) = probe() {
                return value;
            }
            assert!(Instant::now() < deadline, "timeout waiting for {what}");
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn set_position(state: &Mutex<FakeState>, position: u64) {
        state.lock().unwrap().position = position;
    }

    fn snapshot(state: &Mutex<FakeState>) -> FakeState {
        state.lock().unwrap().clone()
    }

    /// Stops a running player even if a test assertion panics first.
    struct StopGuard(Arc<Control>);

    impl Drop for StopGuard {
        fn drop(&mut self) {
            self.0.stopped.store(true, Ordering::Release);
        }
    }

    fn fresh_state() -> (Arc<Mutex<FakeState>>, FakeOutput) {
        let state = Arc::new(Mutex::new(FakeState::default()));
        let output = FakeOutput {
            state: Arc::clone(&state),
        };
        (state, output)
    }

    fn fresh_control() -> Arc<Control> {
        Arc::new(Control::default())
    }

    #[test]
    fn volume_scales_samples_and_reaches_the_output() {
        let original = [-32768, -201, -100, -1, 0, 1, 100, 201, 32767];
        let mut pcm = original;
        scale_volume(&mut pcm, 100);
        assert_eq!(pcm, original, "100% keeps samples unchanged");
        scale_volume(&mut pcm, 50);
        assert_eq!(pcm, [-16384, -101, -50, -1, 0, 1, 50, 101, 16384]);
        scale_volume(&mut pcm, 0);
        assert!(pcm.iter().all(|&sample| sample == 0));
        assert_eq!(Control::default().volume.load(Ordering::Relaxed), 100);

        let (state, mut output) = fresh_state();
        let control = fresh_control();
        control.set_volume(25);
        let (tx, rx) = std::sync::mpsc::sync_channel(24);
        tx.send(Chunk {
            sentence: 0,
            pcm: vec![400, -400, 1],
        })
        .unwrap();
        drop(tx);
        set_position(&state, 3);
        assert_eq!(run(&mut output, rx, &control, |_| {}), Ok(()));
        assert_eq!(snapshot(&state).written, [100, -100, 0]);
    }

    #[test]
    fn mmtime_units_convert_to_frames() {
        assert_eq!(
            frames_from_mmtime(MMTIME {
                wType: TIME_SAMPLES,
                u: MMTIME_0 { sample: 1234 },
            }),
            Some(1234)
        );
        assert_eq!(
            frames_from_mmtime(MMTIME {
                wType: TIME_BYTES,
                u: MMTIME_0 { cb: 4801 },
            }),
            Some(2400)
        );
        assert_eq!(
            frames_from_mmtime(MMTIME {
                wType: TIME_MS,
                u: MMTIME_0 { ms: 100 },
            }),
            Some(2400)
        );
        assert_eq!(
            frames_from_mmtime(MMTIME {
                wType: TIME_SMPTE,
                u: MMTIME_0 { ms: 5 },
            }),
            None
        );
    }

    #[test]
    fn preloaded_sentences_are_marked_only_when_reached() {
        let (state, mut output) = fresh_state();
        let control = fresh_control();
        let events = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = std::sync::mpsc::sync_channel(24);
        tx.send(chunk(0, 300)).unwrap();
        tx.send(chunk(0, 100)).unwrap();
        tx.send(chunk(1, 200)).unwrap();
        tx.send(chunk(2, 400)).unwrap();
        drop(tx);

        std::thread::scope(|scope| {
            let _guard = StopGuard(Arc::clone(&control));
            let worker = {
                let control = Arc::clone(&control);
                let events = Arc::clone(&events);
                scope.spawn(move || {
                    run(&mut output, rx, &control, |event| {
                        events.lock().unwrap().push(event);
                    })
                })
            };

            wait_for("all preloaded chunks written", || {
                let state = snapshot(&state);
                (state.writes == 4 && state.written_end == 1000).then_some(())
            });
            wait_for("initial Playing", || {
                (names(&events) == expected(&["Playing"])).then_some(())
            });

            set_position(&state, 1);
            wait_for("segment 0", || {
                (names(&events) == expected(&["Playing", "SegmentStarted(0)"])).then_some(())
            });

            // Same sentence in a second chunk and the exact boundary of the
            // next sentence must not mark anything.
            set_position(&state, 350);
            thread::sleep(Duration::from_millis(20));
            set_position(&state, 400);
            thread::sleep(Duration::from_millis(20));
            assert_eq!(names(&events), expected(&["Playing", "SegmentStarted(0)"]));

            set_position(&state, 401);
            wait_for("segment 1", || {
                (names(&events) == expected(&["Playing", "SegmentStarted(0)", "SegmentStarted(1)"]))
                    .then_some(())
            });
            set_position(&state, 601);
            wait_for("segment 2", || {
                (names(&events)
                    == expected(&[
                        "Playing",
                        "SegmentStarted(0)",
                        "SegmentStarted(1)",
                        "SegmentStarted(2)",
                    ]))
                .then_some(())
            });

            set_position(&state, 1000);
            assert_eq!(worker.join().unwrap(), Ok(()));
            assert_eq!(
                names(&events),
                expected(&[
                    "Playing",
                    "SegmentStarted(0)",
                    "SegmentStarted(1)",
                    "SegmentStarted(2)",
                ])
            );
        });
    }

    #[test]
    fn underrun_buffers_and_resumes_playing() {
        let (state, mut output) = fresh_state();
        let control = fresh_control();
        let events = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = std::sync::mpsc::sync_channel(24);

        std::thread::scope(|scope| {
            let _guard = StopGuard(Arc::clone(&control));
            let worker = {
                let control = Arc::clone(&control);
                let events = Arc::clone(&events);
                scope.spawn(move || {
                    run(&mut output, rx, &control, |event| {
                        events.lock().unwrap().push(event);
                    })
                })
            };

            tx.send(chunk(0, 240)).unwrap();
            wait_for("first chunk written", || {
                (snapshot(&state).writes == 1).then_some(())
            });
            wait_for("initial Playing", || {
                (names(&events) == expected(&["Playing"])).then_some(())
            });

            set_position(&state, 1);
            wait_for("segment 0", || {
                (names(&events) == expected(&["Playing", "SegmentStarted(0)"])).then_some(())
            });

            set_position(&state, 240);
            wait_for("Buffering on underrun", || {
                (names(&events) == expected(&["Playing", "SegmentStarted(0)", "Buffering"]))
                    .then_some(())
            });
            thread::sleep(Duration::from_millis(20));
            assert_eq!(
                names(&events),
                expected(&["Playing", "SegmentStarted(0)", "Buffering"])
            );

            tx.send(chunk(1, 240)).unwrap();
            wait_for("second chunk written", || {
                let state = snapshot(&state);
                (state.writes == 2 && state.written_end == 480).then_some(())
            });
            wait_for("Playing after underrun", || {
                (names(&events)
                    == expected(&["Playing", "SegmentStarted(0)", "Buffering", "Playing"]))
                .then_some(())
            });

            set_position(&state, 241);
            wait_for("segment 1", || {
                (names(&events)
                    == expected(&[
                        "Playing",
                        "SegmentStarted(0)",
                        "Buffering",
                        "Playing",
                        "SegmentStarted(1)",
                    ]))
                .then_some(())
            });

            drop(tx);
            set_position(&state, 480);
            assert_eq!(worker.join().unwrap(), Ok(()));
            assert_eq!(
                names(&events),
                expected(&[
                    "Playing",
                    "SegmentStarted(0)",
                    "Buffering",
                    "Playing",
                    "SegmentStarted(1)",
                ])
            );
        });
    }

    #[test]
    fn pause_bounds_buffer_and_stop_resets() {
        let (state, mut output) = fresh_state();
        let control = fresh_control();
        let events = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = std::sync::mpsc::sync_channel(24);
        for index in 0..10 {
            tx.send(chunk(index, 2400)).unwrap();
        }

        std::thread::scope(|scope| {
            let _guard = StopGuard(Arc::clone(&control));
            let worker = {
                let control = Arc::clone(&control);
                let events = Arc::clone(&events);
                scope.spawn(move || {
                    run(&mut output, rx, &control, |event| {
                        events.lock().unwrap().push(event);
                    })
                })
            };

            wait_for("five chunks written", || {
                let state = snapshot(&state);
                (state.writes == 5 && state.written_end == 12_000).then_some(())
            });
            thread::sleep(Duration::from_millis(20));
            let state_now = snapshot(&state);
            assert_eq!(state_now.writes, 5);
            assert!(state_now.max_ahead <= MAX_AHEAD_FRAMES);
            wait_for("initial Playing", || {
                (names(&events) == expected(&["Playing"])).then_some(())
            });

            set_position(&state, 1);
            wait_for("segment 0", || {
                (names(&events) == expected(&["Playing", "SegmentStarted(0)"])).then_some(())
            });

            // Free 0.1 s so one more chunk fits, exactly at the 0.5 s limit.
            set_position(&state, 2400);
            wait_for("sixth chunk written", || {
                let state = snapshot(&state);
                (state.writes == 6 && state.written_end == 14_400).then_some(())
            });
            thread::sleep(Duration::from_millis(20));
            assert_eq!(names(&events), expected(&["Playing", "SegmentStarted(0)"]));
            assert!(snapshot(&state).max_ahead <= MAX_AHEAD_FRAMES);

            control.paused.store(true, Ordering::Release);
            wait_for("device paused", || {
                let state = snapshot(&state);
                (state.paused && state.pause_calls == 1).then_some(())
            });
            thread::sleep(Duration::from_millis(30));
            let paused = snapshot(&state);
            assert_eq!(paused.writes, 6);
            assert!(paused.max_ahead <= MAX_AHEAD_FRAMES);
            assert_eq!(names(&events), expected(&["Playing", "SegmentStarted(0)"]));

            control.paused.store(false, Ordering::Release);
            wait_for("device restarted", || {
                let state = snapshot(&state);
                (!state.paused && state.restart_calls == 1).then_some(())
            });
            wait_for("Playing after resume", || {
                (names(&events) == expected(&["Playing", "SegmentStarted(0)", "Playing"]))
                    .then_some(())
            });

            // Advance 0.1 s: the pending seventh chunk fits and the second
            // sentence starts; the next boundary at 4800 stays untouched.
            set_position(&state, 4800);
            wait_for("seventh chunk written", || {
                let state = snapshot(&state);
                (state.writes == 7 && state.written_end == 16_800).then_some(())
            });
            wait_for("segment 1", || {
                (names(&events)
                    == expected(&[
                        "Playing",
                        "SegmentStarted(0)",
                        "Playing",
                        "SegmentStarted(1)",
                    ]))
                .then_some(())
            });
            assert!(snapshot(&state).max_ahead <= MAX_AHEAD_FRAMES);

            control.stopped.store(true, Ordering::Release);
            assert_eq!(worker.join().unwrap(), Ok(()));
            assert!(snapshot(&state).reset_calls >= 1);
            assert_eq!(
                names(&events),
                expected(&[
                    "Playing",
                    "SegmentStarted(0)",
                    "Playing",
                    "SegmentStarted(1)",
                ])
            );
        });
    }

    #[test]
    fn stop_is_immediate_while_paused_and_before_opening() {
        let stopped = Control::default();
        stopped.stopped.store(true, Ordering::Release);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        drop(tx);
        let events = Mutex::new(Vec::new());
        assert_eq!(
            play(rx, &stopped, |event| events.lock().unwrap().push(event)),
            Ok(())
        );
        assert!(names(&events).is_empty());

        let (state, mut output) = fresh_state();
        let control = fresh_control();
        let events = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = std::sync::mpsc::sync_channel(24);
        std::thread::scope(|scope| {
            let _guard = StopGuard(Arc::clone(&control));
            let worker = {
                let control = Arc::clone(&control);
                let events = Arc::clone(&events);
                scope.spawn(move || {
                    run(&mut output, rx, &control, |event| {
                        events.lock().unwrap().push(event);
                    })
                })
            };

            tx.send(chunk(0, 240)).unwrap();
            wait_for("chunk written", || {
                (snapshot(&state).writes == 1).then_some(())
            });
            wait_for("initial Playing", || {
                (names(&events) == expected(&["Playing"])).then_some(())
            });
            control.paused.store(true, Ordering::Release);
            wait_for("device paused", || (snapshot(&state).paused).then_some(()));

            control.stopped.store(true, Ordering::Release);
            assert_eq!(worker.join().unwrap(), Ok(()));
            let state = snapshot(&state);
            assert!(state.reset_calls >= 1);
            assert_eq!(names(&events), expected(&["Playing"]));
        });
    }

    #[test]
    fn device_errors_return_audio_key_without_events() {
        let (state, mut output) = fresh_state();
        state.lock().unwrap().fail_write = true;
        let control = fresh_control();
        let events = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = std::sync::mpsc::sync_channel(24);
        tx.send(chunk(0, 240)).unwrap();
        drop(tx);

        std::thread::scope(|scope| {
            let _guard = StopGuard(Arc::clone(&control));
            let worker = {
                let control = Arc::clone(&control);
                let events = Arc::clone(&events);
                scope.spawn(move || {
                    run(&mut output, rx, &control, |event| {
                        events.lock().unwrap().push(event);
                    })
                })
            };
            assert_eq!(worker.join().unwrap(), Err("tts.error_audio"));
            assert!(names(&events).is_empty());
        });
    }
}
