//! Streaming WSOLA time-stretch for speech at 24 kHz mono without changing pitch.

use std::f32::consts::PI;

const FRAME: usize = 480; // 20 ms
const HOP: usize = FRAME / 2; // 10 ms output hop, 50 % overlap
const SEARCH: usize = 120; // 5 ms alignment search
const BATCH: usize = 2400; // emitted chunks stay within the player's 100 ms limit

/// Speech tempo range supported by the UI and preferences.
pub const RATE_MIN: f32 = 0.5;
pub const RATE_MAX: f32 = 2.0;

fn hann() -> [f32; FRAME] {
    let mut window = [0.0_f32; FRAME];
    for (i, value) in window.iter_mut().enumerate() {
        *value = 0.5 - 0.5 * (2.0 * PI * i as f32 / FRAME as f32).cos();
    }
    window
}

fn to_i16(sample: f32) -> i16 {
    (sample * 32768.0).round().clamp(-32768.0, 32767.0) as i16
}

/// Converts PCM into output PCM at the configured tempo. Feeding the same
/// samples in different chunk sizes yields identical audio.
pub(crate) struct Stretcher {
    rate: f32,
    /// Input samples per output hop, kept in f64 so frame targets do not drift.
    step: f64,
    window: [f32; FRAME],
    /// Samples `base..input_end`; older input is dropped after each frame.
    buffer: Vec<f32>,
    base: u64,
    input_end: u64,
    /// Index of the next synthesis frame; its target input is `frame * step`.
    frame: u64,
    prev_start: Option<u64>,
    tail: [f32; HOP],
    has_tail: bool,
    pending: Vec<i16>,
    done: bool,
}

impl Stretcher {
    pub(crate) fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() {
            rate.clamp(RATE_MIN, RATE_MAX)
        } else {
            1.0
        };
        Self {
            rate,
            step: HOP as f64 * f64::from(rate),
            window: hann(),
            buffer: Vec::new(),
            base: 0,
            input_end: 0,
            frame: 0,
            prev_start: None,
            tail: [0.0; HOP],
            has_tail: false,
            pending: Vec::new(),
            done: false,
        }
    }

    fn passthrough(&self) -> bool {
        (self.rate - 1.0).abs() < f32::EPSILON
    }

    pub(crate) fn push(
        &mut self,
        pcm: &[i16],
        emit: &mut impl FnMut(Vec<i16>) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        if pcm.is_empty() || self.done {
            return Ok(());
        }
        if self.passthrough() {
            for part in pcm.chunks(BATCH) {
                emit(part.to_vec())?;
            }
            return Ok(());
        }
        for part in pcm.chunks(BATCH) {
            self.buffer
                .extend(part.iter().map(|&s| f32::from(s) / 32768.0));
            self.input_end += part.len() as u64;
            self.run(false, emit)?;
        }
        Ok(())
    }

    pub(crate) fn finish(
        &mut self,
        emit: &mut impl FnMut(Vec<i16>) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        if self.done {
            return Ok(());
        }
        if self.passthrough() {
            self.done = true;
            return Ok(());
        }
        self.run(true, emit)?;
        if self.has_tail {
            let tail: [i16; HOP] = std::array::from_fn(|i| to_i16(self.tail[i]));
            self.queue(&tail, emit)?;
            self.has_tail = false;
        }
        self.flush_pending(emit)?;
        self.buffer.clear();
        self.done = true;
        Ok(())
    }

    fn queue(
        &mut self,
        samples: &[i16],
        emit: &mut impl FnMut(Vec<i16>) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        self.pending.extend_from_slice(samples);
        while self.pending.len() >= BATCH {
            let out: Vec<i16> = self.pending.drain(..BATCH).collect();
            emit(out)?;
        }
        Ok(())
    }

    fn flush_pending(
        &mut self,
        emit: &mut impl FnMut(Vec<i16>) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        if self.pending.is_empty() {
            return Ok(());
        }
        let out = std::mem::take(&mut self.pending);
        emit(out)
    }

    fn sample(&self, abs: u64) -> f32 {
        if abs < self.base || abs >= self.input_end {
            return 0.0;
        }
        self.buffer
            .get((abs - self.base) as usize)
            .copied()
            .unwrap_or(0.0)
    }

    fn nominal(&self) -> u64 {
        (self.frame as f64 * self.step).round() as u64
    }

    /// Best-aligned start in `lo..=hi` for a frame continuing the previous one.
    fn aligned_start(&self, nominal: u64, lo: u64, hi: u64) -> u64 {
        let Some(prev) = self.prev_start else {
            return 0;
        };
        let template_start = prev + HOP as u64;
        let mut template = [0.0_f32; HOP];
        let mut template_energy = 0.0_f32;
        for (i, value) in template.iter_mut().enumerate() {
            let s = self.sample(template_start + i as u64);
            *value = s;
            template_energy += s * s;
        }
        let fallback = nominal.clamp(lo, hi);
        if template_energy <= 1e-9 {
            return fallback;
        }
        let score = |candidate: u64| -> f32 {
            let mut dot = 0.0_f32;
            let mut energy = 0.0_f32;
            for (i, &t) in template.iter().enumerate() {
                let s = self.sample(candidate + i as u64);
                dot += s * t;
                energy += s * s;
            }
            dot / (energy * template_energy).sqrt().max(1e-9)
        };
        let mut best = fallback;
        let mut best_score = score(fallback);
        for candidate in lo..=hi {
            if candidate == fallback {
                continue;
            }
            let candidate_score = score(candidate);
            if candidate_score > best_score {
                best_score = candidate_score;
                best = candidate;
            }
        }
        best
    }

    fn frame_start(&self, flushing: bool) -> Option<u64> {
        let nominal = self.nominal();
        if self.prev_start.is_none() {
            if self.input_end == 0 {
                return None;
            }
            return (flushing || self.input_end >= FRAME as u64).then_some(0);
        }
        if flushing {
            if nominal >= self.input_end {
                return None;
            }
        } else if nominal + (SEARCH + FRAME) as u64 > self.input_end {
            return None;
        }
        let prev = self.prev_start?;
        // Never step backwards: at RATE_MIN a full search window can reach prev.
        let lo = nominal.saturating_sub(SEARCH as u64).max(prev + 1);
        let mut hi = nominal + SEARCH as u64;
        if flushing {
            hi = hi.min(self.input_end.saturating_sub(1));
        }
        if lo > hi {
            return None;
        }
        Some(self.aligned_start(nominal, lo, hi))
    }

    /// Drop input that no later frame or alignment template can read again.
    fn discard_before(&mut self, keep: u64) {
        if keep <= self.base {
            return;
        }
        let drop = (keep - self.base).min(self.buffer.len() as u64) as usize;
        self.buffer.drain(..drop);
        self.base += drop as u64;
    }

    fn run(
        &mut self,
        flushing: bool,
        emit: &mut impl FnMut(Vec<i16>) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        while let Some(start) = self.frame_start(flushing) {
            let mut out = [0.0_f32; FRAME];
            if self.has_tail {
                out[..HOP].copy_from_slice(&self.tail);
            }
            for (i, value) in out.iter_mut().enumerate() {
                *value += self.sample(start + i as u64) * self.window[i];
            }
            self.tail.copy_from_slice(&out[HOP..]);
            self.has_tail = true;
            let hop: [i16; HOP] = std::array::from_fn(|i| to_i16(out[i]));
            self.prev_start = Some(start);
            self.frame += 1;
            self.discard_before(start);
            self.queue(&hop, emit)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_RATE: f32 = 24_000.0;

    fn sine(hz: f32, samples: usize) -> Vec<i16> {
        (0..samples)
            .map(|i| {
                let t = i as f32 / SAMPLE_RATE;
                (f32::sin(2.0 * PI * hz * t) * 20_000.0) as i16
            })
            .collect()
    }

    fn run_rate(rate: f32, input: &[i16], chunk: usize) -> Vec<i16> {
        let mut stretch = Stretcher::new(rate);
        let mut out = Vec::new();
        let mut emit = |pcm: Vec<i16>| {
            assert!(pcm.len() <= BATCH, "chunk exceeds player limit");
            out.extend(pcm);
            Ok(())
        };
        for part in input.chunks(chunk.max(1)) {
            stretch.push(part, &mut emit).unwrap();
        }
        stretch.finish(&mut emit).unwrap();
        out
    }

    fn zero_crossings_frequency(pcm: &[i16]) -> f32 {
        let crossings = pcm.windows(2).filter(|w| (w[0] < 0) != (w[1] < 0)).count();
        crossings as f32 / 2.0 * SAMPLE_RATE / pcm.len() as f32
    }

    fn rms(pcm: &[i16]) -> f32 {
        let sum: f64 = pcm.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
        (sum / pcm.len() as f64).sqrt() as f32
    }

    #[test]
    fn one_x_is_bit_identical_for_any_chunking() {
        let input = sine(440.0, 8_000);
        for chunk in [1, 7, 256, 2400, input.len()] {
            assert_eq!(run_rate(1.0, &input, chunk), input, "chunk {chunk}");
        }
        assert!(run_rate(1.0, &[], 4).is_empty());
        // Non-finite rates fall back to 1x; out-of-range rates are clamped.
        assert_eq!(run_rate(f32::NAN, &input[..500], 64), input[..500]);
        let slow = run_rate(0.01, &input[..2_400], 256);
        assert!((slow.len() as i64 - 4_800).abs() < 600);
    }

    #[test]
    fn tempo_scales_length_and_keeps_pitch() {
        let input = sine(440.0, 24_000);
        let input_rms = rms(&input);
        for (rate, expected) in [
            (0.5_f32, 48_000_usize),
            (0.75, 32_000),
            (1.25, 19_200),
            (1.5, 16_000),
            (2.0, 12_000),
        ] {
            let out = run_rate(rate, &input, 512);
            let tolerance = (SAMPLE_RATE * 0.05) as usize;
            assert!(
                (out.len() as i64 - expected as i64).unsigned_abs() as usize <= tolerance,
                "rate {rate}: {} samples, expected about {expected}",
                out.len()
            );
            let body = &out[HOP..out.len() - HOP];
            let hz = zero_crossings_frequency(body);
            assert!(
                (hz - 440.0).abs() < 20.0,
                "rate {rate}: pitch changed to {hz} Hz"
            );
            let level = rms(body);
            assert!(
                (level - input_rms).abs() / input_rms < 0.15,
                "rate {rate}: level {level} vs input {input_rms}"
            );
        }
    }

    #[test]
    fn other_tone_keeps_pitch() {
        let input = sine(220.0, 12_000);
        for rate in [0.5_f32, 2.0] {
            let out = run_rate(rate, &input, 333);
            let body = &out[HOP..out.len() - HOP];
            let hz = zero_crossings_frequency(body);
            assert!(
                (hz - 220.0).abs() < 12.0,
                "rate {rate}: pitch changed to {hz} Hz"
            );
        }
    }

    #[test]
    fn chunking_does_not_change_output() {
        let input = sine(330.0, 8_000);
        let whole = run_rate(1.75, &input, input.len());
        for chunk in [1, 137, 511, 2_400] {
            assert_eq!(whole, run_rate(1.75, &input, chunk), "chunk {chunk}");
        }
        let slow = run_rate(0.5, &input, input.len());
        assert_eq!(slow, run_rate(0.5, &input, 1));
        assert_eq!(slow, run_rate(0.5, &input, 97));
    }

    #[test]
    fn silence_short_and_empty_inputs_are_bounded() {
        let silence = run_rate(2.0, &vec![0_i16; 4_800], 300);
        assert!(silence.iter().all(|&s| s == 0));
        assert!(silence.len() > 2_000 && silence.len() < 3_000);
        for rate in [0.5_f32, 1.0, 2.0] {
            assert!(run_rate(rate, &[], 8).is_empty());
            for short in [&[100_i16][..], &[100, -100, 50][..], &[0; 17][..]] {
                let out = run_rate(rate, short, 2);
                if rate == 1.0 {
                    assert_eq!(out, short, "rate 1 stays bit-identical");
                    continue;
                }
                assert!(!out.is_empty(), "rate {rate}, {} samples", short.len());
                if rate == 2.0 && short.len() < FRAME {
                    assert!(out.len() <= 2 * HOP, "short input must stay short");
                }
                assert!(out.len() <= 4 * HOP, "rate {rate}: {} samples", out.len());
            }
        }
    }

    #[test]
    fn output_chunks_fit_player_limit_from_stream_sized_input() {
        // Transport and silence feed at most 2400-sample chunks; WinMM would
        // stall forever on a single chunk above 12_000 frames.
        const PLAYER_MAX_FRAMES: usize = 12_000;
        let input = sine(440.0, 24_000);
        let silence = vec![0_i16; 4_800];
        for (rate, expected) in [
            (0.5_f32, 48_000_usize),
            (0.75, 32_000),
            (1.0, 24_000),
            (1.5, 16_000),
            (2.0, 12_000),
        ] {
            for (source, is_silence) in [(&input[..], false), (&silence[..], true)] {
                let mut stretch = Stretcher::new(rate);
                let mut out = Vec::new();
                let mut largest = 0usize;
                let mut emit = |pcm: Vec<i16>| {
                    largest = largest.max(pcm.len());
                    assert!(
                        pcm.len() <= BATCH && pcm.len() <= PLAYER_MAX_FRAMES,
                        "rate {rate}: emitted {} frames at once",
                        pcm.len()
                    );
                    out.extend(pcm);
                    Ok(())
                };
                for part in source.chunks(2_400) {
                    stretch.push(part, &mut emit).unwrap();
                }
                stretch.finish(&mut emit).unwrap();
                if is_silence {
                    assert!(
                        out.iter().all(|&s| s == 0),
                        "rate {rate}: silence stayed silent"
                    );
                    assert!(out.len() <= 12_000, "rate {rate}: {} samples", out.len());
                } else {
                    let tolerance = (SAMPLE_RATE * 0.05) as usize;
                    assert!(
                        (out.len() as i64 - expected as i64).unsigned_abs() as usize <= tolerance,
                        "rate {rate}: {} samples, expected about {expected}",
                        out.len()
                    );
                }
                assert!(largest > 0 && largest <= BATCH, "rate {rate}: {largest}");
            }
        }
    }

    #[test]
    fn streaming_buffer_stays_bounded() {
        let input = sine(440.0, 24_000);
        let mut stretch = Stretcher::new(0.5);
        let mut out = Vec::new();
        let mut emit = |pcm: Vec<i16>| {
            out.extend(pcm);
            Ok(())
        };
        for part in input.chunks(1_000) {
            stretch.push(part, &mut emit).unwrap();
            assert!(
                stretch.buffer.len() <= 4_000,
                "stretch buffer grew to {} samples",
                stretch.buffer.len()
            );
            assert!(stretch.pending.len() < BATCH);
        }
        stretch.finish(&mut emit).unwrap();
        assert!(stretch.buffer.is_empty());
        assert!(stretch.pending.is_empty());
        let tolerance = (SAMPLE_RATE * 0.05) as usize;
        assert!((out.len() as i64 - 48_000).unsigned_abs() as usize <= tolerance);

        // A single huge push is processed in bounded internal pieces too.
        let mut stretch = Stretcher::new(0.5);
        let mut out = Vec::new();
        let mut emit = |pcm: Vec<i16>| {
            out.extend(pcm);
            Ok(())
        };
        stretch.push(&input, &mut emit).unwrap();
        assert!(
            stretch.buffer.capacity() <= 8_192,
            "buffer kept {} samples",
            stretch.buffer.capacity()
        );
        stretch.finish(&mut emit).unwrap();
        assert!((out.len() as i64 - 48_000).unsigned_abs() as usize <= tolerance);
    }
}
