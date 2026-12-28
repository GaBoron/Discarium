// SPDX-License-Identifier: AGPL-3.0-only
// Adapted from GaBoron's AMLL into SPW, native/core/src/time (ef66cb7).
// Discarium replaces the JNI entry points with WebAssembly bindings.
use super::motion::curve;
use std::cell::RefCell;

const MAX_GLYPHS_PER_WORD: usize = 4_000_000;

fn progress(start: i64, end: i64, now: i64, timed: bool) -> f32 {
    if !timed {
        return 1.;
    }
    let duration = end.saturating_sub(start).max(1) as f32;
    let elapsed = now.saturating_sub(start) as f32;
    (elapsed / duration).clamp(0., 1.)
}

fn base(start: i64, end: i64, now: i64, timed: bool, multiplier: f32) -> (f32, f32) {
    if !timed {
        return (1., 0.);
    }
    let duration = end.saturating_sub(start).max(1) as f32;
    let elapsed = now.saturating_sub(start) as f32;
    (
        progress(start, end, now, true),
        0.05 * multiplier * curve([0., 0., 0.58, 1.], elapsed / duration.max(1000.)),
    )
}
fn strength(v: f32) -> f32 {
    if v > 1. { v.sqrt() } else { v.powi(3) }
}

struct WordSpec {
    start: i64,
    end: i64,
    timed: bool,
    emphasizable: bool,
    count: usize,
    anchor: f32,
}

struct WordRow {
    words: Vec<WordSpec>,
    bg: bool,
    output: Vec<f32>,
}

impl WordRow {
    fn new(input: &[i64], bg: bool) -> Result<Self, Box<dyn std::error::Error>> {
        if input.len() % 6 != 0 {
            return Err("invalid word layout".into());
        }
        let mut words = Vec::with_capacity(input.len() / 6);
        let mut frame_len = 0usize;
        for w in input.as_chunks::<6>().0 {
            let count = usize::try_from(w[4])?;
            if count > MAX_GLYPHS_PER_WORD {
                return Err("invalid glyph count".into());
            }
            frame_len = frame_len
                .checked_add(2)
                .and_then(|n| n.checked_add(count.checked_mul(5)?))
                .ok_or("word frame layout overflow")?;
            words.push(WordSpec {
                start: w[0],
                end: w[1],
                timed: w[2] != 0,
                emphasizable: w[3] != 0,
                count,
                anchor: w[5].max(1) as f32,
            });
        }
        Ok(Self {
            words,
            bg,
            output: vec![0.; frame_len],
        })
    }

    fn render(&mut self, now: i64, include_transforms: bool) -> &[f32] {
        let word_count = self.words.len();
        if !include_transforms {
            for (index, w) in self.words.iter().enumerate() {
                self.output[index] = progress(w.start, w.end, now, w.timed);
            }
            return &self.output[..word_count];
        }
        let mult = if self.bg { 2. } else { 1. };
        let (progresses, rest) = self.output.split_at_mut(word_count);
        let (glows, transforms) = rest.split_at_mut(word_count);
        let mut cursor = 0;
        for (index, w) in self.words.iter().enumerate() {
            let (progress, lift) = base(w.start, w.end, now, w.timed, mult);
            let duration = w.end.saturating_sub(w.start).max(1) as f32;
            let emphasize = w.timed && duration >= 1000. && w.emphasizable;
            let last = index + 1 == word_count;
            let amount = (strength(duration / 2000.) * 0.6 * if last { 1.6 } else { 1. }).min(1.2);
            let blur = if emphasize {
                (strength(duration / 3000.) * 0.5 * if last { 1.5 } else { 1. }).min(0.8)
            } else {
                0.
            };
            let span = duration * if last { 1.2 } else { 1. };
            progresses[index] = progress;
            glows[index] = blur;
            for character in 0..w.count {
                let dst = &mut transforms[cursor..cursor + 5];
                cursor += 5;
                if !emphasize {
                    dst.copy_from_slice(&[lift, 1., 0., 0., 0.]);
                    continue;
                }
                let t =
                    now.saturating_sub(w.start) as f32 - span / 2.5 / w.anchor * character as f32;
                let p = (t / span).clamp(0., 1.);
                let pulse = if p < 0.5 {
                    curve([0.2, 0.4, 0.58, 1.], p * 2.)
                } else {
                    1. - curve([0.3, 0., 0.58, 1.], (p - 0.5) * 2.)
                };
                let floating =
                    (((t + 400.) / (span * 1.4)).clamp(0., 1.) * std::f32::consts::PI).sin();
                dst.copy_from_slice(&[
                    lift + floating * 0.05 * mult + pulse * 0.025 * amount,
                    1. + pulse * 0.1 * amount,
                    -pulse * 0.03 * amount * (w.count as f32 / 2. - character as f32),
                    pulse * blur,
                    (blur * 0.3).min(0.3),
                ]);
            }
        }
        &self.output
    }
}

// One module instance per active voice. Layout is uploaded only on a cue edit.
// JS reads the frame immediately and never retains a view across allocations.
thread_local! {
    static INPUT:RefCell<Vec<i64>> = const { RefCell::new(Vec::new()) };
    static ROW:RefCell<Option<WordRow>> = const { RefCell::new(None) };
}

#[unsafe(no_mangle)]
pub extern "C" fn layout(words: usize) -> *mut i64 {
    INPUT.with_borrow_mut(|input| {
        input.resize(words * 6, 0);
        input.as_mut_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn prepare(bg: bool) {
    let row = INPUT.with_borrow(|input| WordRow::new(input, bg).unwrap());
    ROW.set(Some(row));
}

#[unsafe(no_mangle)]
pub extern "C" fn frame(ms: i64, transforms: bool) -> *const f32 {
    ROW.with_borrow_mut(|row| row.as_mut().unwrap().render(ms, transforms).as_ptr())
}
