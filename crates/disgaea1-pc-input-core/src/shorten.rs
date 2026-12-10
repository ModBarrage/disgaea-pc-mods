//! A long sound made shorter with its pitch kept: the ATTACK+SUSTAIN method
//! the operator chose by ear for the rank-up chime on 2026-11-29
//! ("ATTACK+SUSTAINED for both"), ported from its reference implementation,
//! the ear test's `shorten.py` (`attack_sustain`, `_splice`, `_sms_tail`,
//! `match_level`), and on 2026-12-04 applied to every long Geo sound
//! ("each sounds should follow this pattern"), with the stochastic part of
//! Serra and Smith's model for the noise-like ones. One routine serves every
//! sound; what differs is a [`Settings`] row (`crate::sound` holds the
//! table).
//!
//! The opening (`attack` samples, the sound's onset up to its first
//! loudness peak) is kept, its last `xfade` the cross-fade below. The rest
//! is rebuilt on a time axis compressed just enough that the whole output
//! is exactly `round(n / factor)` samples (Glover 2013, Metamorph: transient
//! frames passed unmodified, the non-transient time-scale factor adjusted to
//! hit the length, joined by a short cross-fade; Amatriain et al. 2001:
//! "transform the steady state regions, leaving the rest unmodified"). The
//! rebuilt part is a sum of sine waves (Serra and Smith 1990: spectral peaks
//! refined by parabolic interpolation over three bins, continued from frame
//! to frame by the nearest frequency, amplitudes ramped linearly between
//! frames) and, for a noise-like sound, a stochastic part (the same paper:
//! the residual's magnitude spectrum `||X| - |D||` against the sines
//! resynthesised at their own speed, its envelope per frame, resynthesised
//! as random-phase frames overlap-added under a Hann window on the
//! compressed time axis, the phases from a fixed integer generator). The two
//! parts meet the opening in a linear cross-fade of `xfade` samples. The
//! output is then levelled: its loudest `level_window` window as loud as
//! the input's, and either turned down only where a sample would clip
//! ([`Level::Ceiling`], the chime's rule) or clipped to the 16-bit rails as
//! the stock sound itself is ([`Level::Rails`]).
//!
//! Everything here is a pure function of the PCM it is given: no Windows
//! call, std only, the same arithmetic in the same order as the prototype
//! wherever that order changes a result. Every allocation is fallible, so a
//! failure is an [`Error`], never an abort.

use std::f64::consts::{PI, TAU};

/// One sound's settings: what the ear test settled for it, in one place.
/// They are not tuned here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Settings {
    /// The sound's sample rate (mono, 16-bit).
    pub(crate) rate: u32,
    /// The opening kept, in samples; it ends with the cross-fade.
    pub(crate) attack: usize,
    /// The linear cross-fade into the rebuilt part, in samples.
    pub(crate) xfade: usize,
    /// The analysis window and FFT length: a periodic Hann window.
    pub(crate) fft: usize,
    /// The analysis hop.
    pub(crate) hop: usize,
    /// Spectral peaks below the reference by more than this are ignored.
    pub(crate) floor_db: f64,
    /// At most this many peaks a frame, the loudest.
    pub(crate) max_peaks: usize,
    /// A track continues to the nearest peak closer than this, in Hz.
    pub(crate) track_hz: f64,
    /// A track with fewer peaks than this is not synthesised (0 keeps
    /// every track): what it carried is left to the residual, and so to the
    /// noise part (Glover 2013's guide buffering, here after tracking).
    pub(crate) min_frames: usize,
    /// The stochastic part, for a noise-like sound.
    pub(crate) noise: Option<Noise>,
    /// How the output is levelled.
    pub(crate) level: Level,
    /// The level rule's window, in samples (25 ms).
    pub(crate) level_window: usize,
}

/// The stochastic part's settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Noise {
    /// Bins a section of the residual's envelope covers.
    pub(crate) band_bins: usize,
    /// The synthesis hop; the synthesis frame and window are four of them.
    pub(crate) hop_out: usize,
    /// The sound's id: the generator's seed at a factor is `id * 16 +
    /// factor`.
    pub(crate) id: u32,
}

/// How the output is levelled after its loudest window is matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Level {
    /// Turned down as a whole where a sample would clip (the chime's rule).
    Ceiling,
    /// Clipped sample by sample to the 16-bit rails, as the stock sound is.
    Rails,
}

/// The ceiling rule's limit and the margin it keeps below it when it sets
/// the level.
pub(crate) const CEILING: f64 = 32_767.0;
const CEILING_MARGIN: f64 = 0.9999;

/// Why no shortened sound was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Error {
    /// The input is too short for the opening and its cross-fade.
    TooShort,
    /// An allocation failed.
    Alloc,
    /// The output did not fit 16 bits after the loudness rule.
    Range,
    /// The settings are not ones this routine makes (a zero size or hop, or
    /// an FFT length that is not a power of two).
    Settings,
}

/// One shortened sound.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Shortened {
    /// Exactly `round(input / factor)` samples (halves to even, as Python's
    /// `round`).
    pub(crate) samples: Vec<i16>,
    /// The loudness rule's gain, a factor.
    pub(crate) gain: f64,
    /// The ceiling, not the loudest window, set the gain.
    pub(crate) limited: bool,
    /// Samples clipped to the rails ([`Level::Rails`]).
    pub(crate) clipped: usize,
}

/// A non-negative whole float below 2^32 as an index (0 for anything
/// else, NaN included).
fn to_index(value: f64) -> usize {
    if (0.0..4_294_967_296.0).contains(&value) {
        // The value is whole, finite and below 2^32: the cast is exact.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "checked whole, finite and in range above"
        )]
        let index = value as usize;
        index
    } else {
        0
    }
}

/// `value.floor()` as an index for a non-negative finite value below 2^31,
/// by truncation: on i686 without SSE4.1, `f64::floor` is a library call,
/// slow enough on the game's machine to matter here (measured 2026-11-29).
/// Anything else falls back to [`to_index`] of `f64::floor`.
fn floor_index(value: f64) -> usize {
    if (0.0..2_147_483_648.0).contains(&value) {
        // Non-negative and below 2^31: truncation is the floor and fits.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "checked non-negative and below 2^31 above"
        )]
        let index = value as u32 as usize;
        index
    } else {
        to_index(value.floor())
    }
}

/// `value.ceil()` as an index, as [`floor_index`].
fn ceil_index(value: f64) -> usize {
    if (0.0..2_147_483_648.0).contains(&value) {
        let floor = floor_index(value);
        if float(floor) < value {
            floor + 1
        } else {
            floor
        }
    } else {
        to_index(value.ceil())
    }
}

/// `value.round_ties_even()` without the library call (`rint`) it is on
/// i686 (see [`floor_index`]; LLVM turns the add-and-subtract 2^52 form
/// into that same call, measured 2026-11-29): below 2^31 in magnitude, the
/// floor by truncation, then up when the rest is above a half, or exactly a
/// half and the floor odd. Zero keeps no sign.
fn round_even(value: f64) -> f64 {
    if value.abs() < 2_147_483_648.0 {
        // In i32 range: the truncation is exact and fits.
        #[expect(clippy::cast_possible_truncation, reason = "checked within i32 above")]
        let truncated = value as i32;
        let floor = if f64::from(truncated) > value {
            truncated - 1
        } else {
            truncated
        };
        // value - floor is in [0, 1) and exact.
        let rest = value - f64::from(floor);
        let up = rest >= 0.5 && (rest > 0.5 || floor % 2 != 0);
        f64::from(floor) + f64::from(u8::from(up))
    } else {
        value.round_ties_even()
    }
}

/// The magnitude of `re + i im`, `sqrt(re^2 + im^2)`: `f64::hypot` is a
/// slow library call on i686 (see [`floor_index`]) and its care against
/// overflow is not needed for 16-bit samples.
fn magnitude(re: f64, im: f64) -> f64 {
    (re * re + im * im).sqrt()
}

/// An index or count as a float: every one here is far below 2^53.
#[expect(clippy::cast_precision_loss, reason = "counts here are below 2^53")]
const fn float(value: usize) -> f64 {
    value as f64
}

/// The output length for `n` input samples at `factor`.
pub(crate) fn target_length(n: usize, factor: u32) -> usize {
    to_index((float(n) / f64::from(factor)).round_ties_even())
}

/// `input` shortened to `round(n / factor)` samples by `settings`: one
/// [`prepare`] and one [`Prepared::shorten`].
#[cfg(test)]
pub(crate) fn shorten(input: &[i16], settings: &Settings, factor: u32) -> Result<Shortened, Error> {
    prepare(input, settings)?.shorten(factor)
}

/// What every length of one sound is made from: the input as floats, the
/// sine model of its rebuilt part and, for a noise-like sound, the
/// residual's envelope. None of it depends on the factor.
#[derive(Debug)]
pub(crate) struct Prepared<'a> {
    settings: &'a Settings,
    x: Vec<f64>,
    model: Model,
    envelope: Option<Envelope>,
}

/// The analysis of `input` by `settings`, ready to make any length.
pub(crate) fn prepare<'a>(input: &[i16], settings: &'a Settings) -> Result<Prepared<'a>, Error> {
    let s = settings;
    let sizes_ok = s.fft >= 4
        && s.fft.is_power_of_two()
        && s.hop > 0
        && s.hop <= s.fft / 2
        && s.rate > 0
        && s.xfade > 0
        && s.level_window > 0
        && s.noise.is_none_or(|noise| {
            noise.band_bins > 0 && noise.hop_out > 0 && (4 * noise.hop_out).is_power_of_two()
        });
    if !sizes_ok {
        return Err(Error::Settings);
    }
    let x = floats(input)?;
    if s.attack < s.xfade || x.len() <= s.attack {
        return Err(Error::TooShort);
    }
    let tail = &x[s.attack - s.xfade..];
    let model = Model::analyse(tail, s)?;
    let envelope = match s.noise {
        Some(noise) => Some(Envelope::of(tail, &model, s, noise)?),
        None => None,
    };
    Ok(Prepared {
        settings,
        x,
        model,
        envelope,
    })
}

impl Prepared<'_> {
    /// The sound shortened to `round(n / factor)` samples.
    pub(crate) fn shorten(&self, factor: u32) -> Result<Shortened, Error> {
        let s = self.settings;
        let (attack, xfade) = (s.attack, s.xfade);
        let length = target_length(self.x.len(), factor);
        if length <= attack {
            return Err(Error::TooShort);
        }
        let tail = &self.x[attack - xfade..];
        let tail_length = length - attack + xfade;
        let tail_factor = float(tail.len()) / float(tail_length);
        // With noise: the sines at their whole length (`_sms_tail`'s), the
        // noise added over it, then trimmed or padded to the tail's length.
        let mut rebuilt = match (&self.envelope, s.noise) {
            (Some(envelope), Some(noise)) => {
                let whole = self.model.out_length(tail_factor);
                let mut sum = self.model.synthesise(tail_factor, whole, s)?;
                envelope.add_noise(&mut sum, tail_factor, factor, s, noise)?;
                sum
            }
            _ => self.model.synthesise(tail_factor, tail_length, s)?,
        };
        rebuilt.truncate(tail_length);
        rebuilt.resize(tail_length, 0.0);
        let y = join(&self.x[..attack], &rebuilt, xfade)?;
        level(&y, &self.x, s)
    }
}

/// The opening `x` (the attack), its last `xfade` samples faded linearly
/// into the rebuilt part's first `xfade` (`r = (i + 0.5) / xfade` of the
/// rebuilt), then the rest of the rebuilt part (`_splice`).
fn join(x: &[f64], rebuilt: &[f64], xfade: usize) -> Result<Vec<f64>, Error> {
    let attack = x.len();
    let mut y = zeros(attack - xfade + rebuilt.len())?;
    y[..attack].copy_from_slice(x);
    let xf = float(xfade);
    for i in 0..xfade {
        let r = (float(i) + 0.5) / xf;
        y[attack - xfade + i] = x[attack - xfade + i] * (1.0 - r) + rebuilt[i] * r;
    }
    y[attack..].copy_from_slice(&rebuilt[xfade..]);
    Ok(y)
}

/// The samples as floats, in a fallible allocation.
fn floats(input: &[i16]) -> Result<Vec<f64>, Error> {
    let mut x = Vec::new();
    x.try_reserve_exact(input.len()).map_err(|_| Error::Alloc)?;
    x.extend(input.iter().map(|&sample| f64::from(sample)));
    Ok(x)
}

fn zeros(length: usize) -> Result<Vec<f64>, Error> {
    let mut v = Vec::new();
    v.try_reserve_exact(length).map_err(|_| Error::Alloc)?;
    v.resize(length, 0.0);
    Ok(v)
}

fn push<T>(v: &mut Vec<T>, value: T) -> Result<(), Error> {
    v.try_reserve(1).map_err(|_| Error::Alloc)?;
    v.push(value);
    Ok(())
}

/// The periodic Hann window of `n` samples, `0.5 - 0.5 cos(2 pi i / n)`.
fn hann(n: usize) -> Result<Vec<f64>, Error> {
    let mut w = zeros(n)?;
    for (i, value) in w.iter_mut().enumerate() {
        *value = 0.5 - 0.5 * (TAU * float(i) / float(n)).cos();
    }
    Ok(w)
}

/// The loudest `window`-sample window's mean square, in dB relative to a
/// full-scale 16-bit sample (`short_rms_max_db`), its sums taken from a
/// running sum.
fn loudest_window_db(y: &[f64], window: usize) -> Result<f64, Error> {
    if window == 0 || y.len() < window {
        return Ok(10.0 * (1e-18 / FULL_SCALE_SQUARED).log10());
    }
    let mut sums = Vec::new();
    sums.try_reserve_exact(y.len() + 1)
        .map_err(|_| Error::Alloc)?;
    let mut running = 0.0;
    sums.push(0.0);
    for sample in y {
        running += sample * sample;
        sums.push(running);
    }
    let w = float(window);
    let loudest = (0..=y.len() - window)
        .map(|i| (sums[i + window] - sums[i]) / w)
        .fold(f64::NEG_INFINITY, f64::max);
    Ok(10.0 * (loudest.max(1e-18) / FULL_SCALE_SQUARED).log10())
}

const FULL_SCALE_SQUARED: f64 = 32_768.0 * 32_768.0;

/// The loudness rule, then 16-bit samples rounded halves to even
/// (`write_wav`): the gain that makes `y`'s loudest window as loud as
/// `reference`'s, then [`Level::Ceiling`] (`match_level`) or
/// [`Level::Rails`].
fn level(y: &[f64], reference: &[f64], s: &Settings) -> Result<Shortened, Error> {
    let window = s.level_window;
    let gain_db = loudest_window_db(reference, window)? - loudest_window_db(y, window)?;
    let mut gain = 10_f64.powf(gain_db / 20.0);
    let mut limited = false;
    if s.level == Level::Ceiling {
        let loudest = y
            .iter()
            .fold(0.0_f64, |peak, sample| peak.max(sample.abs()));
        let rounded_peak = y.iter().fold(0.0_f64, |peak, sample| {
            peak.max(round_even(sample * gain).abs())
        });
        limited = rounded_peak > CEILING;
        if limited {
            gain = CEILING / loudest * CEILING_MARGIN;
        }
    }
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(y.len())
        .map_err(|_| Error::Alloc)?;
    let mut clipped = 0;
    for sample in y {
        let mut q = round_even(sample * gain);
        if s.level == Level::Rails && !(-32_768.0..=32_767.0).contains(&q) {
            q = q.clamp(-32_768.0, 32_767.0);
            clipped += 1;
        }
        if !(-32_768.0..=32_767.0).contains(&q) {
            return Err(Error::Range);
        }
        // In range and whole after the check above.
        #[expect(
            clippy::cast_possible_truncation,
            reason = "checked whole and within i16 above"
        )]
        samples.push(q as i16);
    }
    Ok(Shortened {
        samples,
        gain,
        limited,
        clipped,
    })
}

/// One spectral peak: frequency (Hz), amplitude, and its bin's value, whose
/// angle is the phase at the frame's centre (taken only for a peak that
/// starts a track, the one place a phase is used).
#[derive(Debug, Clone, Copy)]
struct Peak {
    hz: f64,
    amplitude: f64,
    re: f64,
    im: f64,
    /// Its place in the frame's loudness order, the tie-break that keeps
    /// the sorts below in a stable sort's order.
    rank: usize,
}

/// A sine track: the frame it starts at, its phase there, and its frequency
/// and amplitude at each frame it continues through.
#[derive(Debug)]
struct Track {
    start: usize,
    phase: f64,
    hz: Vec<f64>,
    amplitude: Vec<f64>,
}

/// The deterministic sinusoidal model of the rebuilt part (`_sms_tail`'s
/// analysis), independent of the factor.
#[derive(Debug)]
struct Model {
    tracks: Vec<Track>,
    input_length: usize,
}

impl Model {
    /// Per-frame peaks of `x` (zero-phase Hann frames of `fft` every `hop`,
    /// the input padded by half a frame in front), tracked by nearest
    /// frequency.
    fn analyse(x: &[f64], s: &Settings) -> Result<Self, Error> {
        let size = s.fft;
        let half = size / 2;
        let rate = f64::from(s.rate);
        let window = hann(size)?;
        let window_sum: f64 = window.iter().sum();
        let wnorm = window_sum / 2.0;
        let mut padded = zeros(half + x.len() + size)?;
        padded[half..half + x.len()].copy_from_slice(x);
        let frames = 1 + x.len().div_ceil(s.hop);
        let fft = RealFft::new(size)?;
        let mut frame = zeros(size)?;
        let mut re = zeros(half + 1)?;
        let mut im = zeros(half + 1)?;
        let mut reference: Option<f64> = None;
        let mut tracks: Vec<Track> = Vec::new();
        let mut active: Vec<usize> = Vec::new();
        let mut power = zeros(half + 1)?;
        let mut db = zeros(half + 1)?;
        let mut candidates: Vec<usize> = Vec::new();
        for m in 0..frames {
            // np.roll(w * seg, -n // 2): the frame's centre at index 0.
            for (i, value) in frame.iter_mut().enumerate() {
                let at = (i + half) % size;
                *value = window[at] * padded[m * s.hop + at];
            }
            fft.forward(&frame, &mut re, &mut im);
            let reference = if let Some(value) = reference {
                value
            } else {
                let largest = (0..=half)
                    .map(|k| magnitude(re[k], im[k]))
                    .fold(f64::NEG_INFINITY, f64::max);
                let value = first_reference(x, &window, &fft)?.max(largest);
                reference = Some(value);
                value
            };
            let floor = 20.0 * reference.log10() + s.floor_db;
            // The peaks are the bins louder than the bin below, at least as
            // loud as the bin above and above the floor, in dB. The dB of a
            // bin is only needed near a peak: the squared magnitudes pick a
            // superset (with a margin far wider than the rounding of either
            // form), and the dB test then decides on exactly the values the
            // prototype compares.
            for k in 0..=half {
                power[k] = re[k] * re[k] + im[k] * im[k];
            }
            let wide = 1.0 - 1e-9;
            let floor_power = 10_f64.powf(floor / 10.0) * wide;
            candidates.clear();
            for k in 1..half {
                if power[k] > floor_power
                    && power[k] > power[k - 1] * wide
                    && power[k] >= power[k + 1] * wide
                {
                    push(&mut candidates, k)?;
                }
            }
            let decibels = |k: usize| 20.0 * power[k].sqrt().max(1e-12).log10();
            let mut bins: Vec<usize> = Vec::new();
            for &k in &candidates {
                (db[k - 1], db[k], db[k + 1]) = (decibels(k - 1), decibels(k), decibels(k + 1));
                if db[k] > db[k - 1] && db[k] >= db[k + 1] && db[k] > floor {
                    push(&mut bins, k)?;
                }
            }
            // np.argsort(db[k])[::-1][:max_peaks]: loudest first, equal ones
            // higher bin first (a stable ascending sort, reversed). An
            // unstable sort with the bin as tie-break gives that order
            // without the stable sort's scratch allocation, which cannot
            // fail softly.
            bins.sort_unstable_by(|a, b| db[*b].total_cmp(&db[*a]).then(b.cmp(a)));
            bins.truncate(s.max_peaks);
            let mut peaks: Vec<Peak> = Vec::new();
            for (rank, &bin) in bins.iter().enumerate() {
                let (left, right, centre) = (db[bin - 1], db[bin + 1], db[bin]);
                let den = left - 2.0 * centre + right;
                let offset = if den == 0.0 {
                    0.0
                } else {
                    0.5 * (left - right) / den
                };
                let amplitude_db = centre - 0.25 * (left - right) * offset;
                push(
                    &mut peaks,
                    Peak {
                        hz: (float(bin) + offset) * rate / float(size),
                        amplitude: 10_f64.powf(amplitude_db / 20.0) / wnorm,
                        re: re[bin],
                        im: im[bin],
                        rank,
                    },
                )?;
            }
            active = track_frame(&mut tracks, &active, &mut peaks, m, s.track_hz)?;
        }
        // Short tracks dropped, the others kept in their order.
        tracks.retain(|track| track.hz.len() >= s.min_frames);
        Ok(Self {
            tracks,
            input_length: x.len(),
        })
    }

    /// The sines' whole length at `factor` (`_sms_tail`'s `out_len`):
    /// `ceil(n / factor) + 1`.
    fn out_length(&self, factor: f64) -> usize {
        ceil_index(float(self.input_length) / factor) + 1
    }

    /// The model resynthesised on a time axis `factor` times as fast
    /// (`_sms_tail`'s synthesis), trimmed or padded to `length`: amplitude
    /// and frequency interpolated linearly between frame centres, phase
    /// integrated from frequency, each track starting at its analysis phase
    /// at its first frame's centre.
    fn synthesise(&self, factor: f64, length: usize, s: &Settings) -> Result<Vec<f64>, Error> {
        let hop = float(s.hop);
        let rate = f64::from(s.rate);
        let out_length = self.out_length(factor);
        let mut y = zeros(out_length.max(length))?;
        let position = |j: usize| float(j) * factor / hop;
        let mut times: Vec<f64> = Vec::new();
        let mut hz: Vec<f64> = Vec::new();
        let mut amplitude: Vec<f64> = Vec::new();
        for track in &self.tracks {
            times.clear();
            hz.clear();
            amplitude.clear();
            let lead = usize::from(track.start > 0);
            let first_frame = track.start - lead;
            if lead == 1 {
                push(&mut times, float(first_frame))?;
                push(&mut hz, track.hz[0])?;
                push(&mut amplitude, 0.0)?;
            }
            for (offset, (&f, &a)) in track.hz.iter().zip(&track.amplitude).enumerate() {
                push(&mut times, float(track.start + offset))?;
                push(&mut hz, f)?;
                push(&mut amplitude, a)?;
            }
            let last = track.start + track.hz.len();
            push(&mut times, float(last))?;
            push(&mut hz, track.hz[track.hz.len() - 1])?;
            push(&mut amplitude, 0.0)?;
            let (lo, hi) = (float(first_frame), float(last));
            // The output samples whose analysis position is in [lo, hi].
            let mut j0 = floor_index(lo * hop / factor);
            while j0 > 0 && position(j0 - 1) >= lo {
                j0 -= 1;
            }
            while j0 < out_length && position(j0) < lo {
                j0 += 1;
            }
            let mut j1 = j0.max(floor_index(hi * hop / factor).min(out_length));
            while j1 > j0 && position(j1 - 1) > hi {
                j1 -= 1;
            }
            while j1 < out_length && position(j1) <= hi {
                j1 += 1;
            }
            if j1 == j0 {
                continue;
            }
            // Phase: a running sum from the first selected sample, then
            // shifted so the sample nearest the start frame's centre holds
            // the analysis phase. Positions grow with j, so the distance
            // falls then rises: the nearest (the first, on a tie) is found
            // by walking from the estimate.
            let start = float(track.start);
            let distance = |j: usize| (position(j) - start).abs();
            let mut nearest = floor_index(start * hop / factor).clamp(j0, j1 - 1);
            while nearest > j0 && distance(nearest - 1) <= distance(nearest) {
                nearest -= 1;
            }
            while nearest + 1 < j1 && distance(nearest + 1) < distance(nearest) {
                nearest += 1;
            }
            let mut anchor = 0.0;
            for j in j0..=nearest {
                anchor += TAU * interpolate(position(j), &times, &hz) / rate;
            }
            add_track(
                &mut y[j0..j1],
                &Breakpoints {
                    first: j0,
                    factor,
                    hop,
                    rate,
                    times: &times,
                    hz: &hz,
                    amplitude: &amplitude,
                },
                track.phase - anchor,
            );
        }
        y.truncate(length);
        y.resize(length, 0.0);
        Ok(y)
    }
}

/// One track's breakpoints for [`add_track`]: frequency and amplitude at
/// consecutive whole frame times, where its output samples start, and the
/// time axis (`factor`, the analysis `hop`, the `rate`).
struct Breakpoints<'a> {
    first: usize,
    factor: f64,
    hop: f64,
    rate: f64,
    times: &'a [f64],
    hz: &'a [f64],
    amplitude: &'a [f64],
}

/// Adds one track to `out` (the output samples from `track.first` on):
/// `a(u) cos(phase + offset)`, the phase the running sum of
/// `2 pi f(u) / rate` from the first sample, `f` and `a` linear between frame
/// times as `interpolate` gives them, `u` the sample's analysis position.
///
/// Within one frame span `f` and `a` are linear in the sample index, so the
/// cosine is carried by a rotating phasor (`z *= r`, `r *= e^{i d}`) and the
/// amplitude by a running sum, with no cosine or division per sample. At the
/// start of each span `z`, `r` and `a` are set again from the exact phase
/// (the span's phase steps summed in closed form), so rounding cannot build
/// up across spans. Past the last frame time the amplitude is 0 and nothing
/// is added.
fn add_track(out: &mut [f64], track: &Breakpoints<'_>, offset: f64) {
    let times = track.times;
    let rate = track.rate;
    let last = times.len() - 1;
    let per_sample = track.factor / track.hop;
    let position = |k: usize| float(track.first + k) * track.factor / track.hop;
    let mut phase = 0.0;
    let mut k = 0;
    while k < out.len() {
        let u = position(k);
        if u >= times[last] {
            break;
        }
        let span = if u <= times[0] {
            0
        } else {
            floor_index(u - times[0]).min(last - 1)
        };
        // The span's samples: from k up to the first at or past its end.
        let boundary = times[span + 1];
        let mut stop = (k + 1).max(ceil_index(boundary / per_sample).saturating_sub(track.first));
        while stop > k + 1 && position(stop - 1) >= boundary {
            stop -= 1;
        }
        while stop < out.len() && position(stop) < boundary {
            stop += 1;
        }
        let stop = stop.min(out.len());
        let (t, width) = (times[span], boundary - times[span]);
        let hz_slope = (track.hz[span + 1] - track.hz[span]) / width;
        let amplitude_slope = (track.amplitude[span + 1] - track.amplitude[span]) / width;
        let phase_step = |u: f64| TAU * (hz_slope * (u - t) + track.hz[span]) / rate;
        phase += phase_step(u);
        let (mut z_im, mut z_re) = (phase + offset).sin_cos();
        let mut level = amplitude_slope * (u - t) + track.amplitude[span];
        let level_step = amplitude_slope * per_sample;
        out[k] += level * z_re;
        if stop > k + 1 {
            let (d_im, d_re) = (TAU * hz_slope * per_sample / rate).sin_cos();
            let (mut r_im, mut r_re) = phase_step(position(k + 1)).sin_cos();
            for sample in &mut out[k + 1..stop] {
                (z_im, z_re) = (z_re * r_im + z_im * r_re, z_re * r_re - z_im * r_im);
                (r_im, r_re) = (r_re * d_im + r_im * d_re, r_re * d_re - r_im * d_im);
                level += level_step;
                *sample += level * z_re;
            }
            // The steps of samples k + 1 .. stop summed: their positions sum
            // to (sum of their indices) times the position per sample.
            let count = float(stop - k - 1);
            let indices = float(track.first + k + 1 + track.first + stop - 1) * count / 2.0;
            phase += TAU * (hz_slope * (indices * per_sample - count * t) + count * track.hz[span])
                / rate;
        }
        k = stop;
    }
}

/// The analysis level the peak floor is measured from: the largest
/// magnitude of the input's first `fft` samples, Hann-windowed (1.0 when
/// silent), before frame 0's own largest is taken with it.
fn first_reference(x: &[f64], w: &[f64], fft: &RealFft) -> Result<f64, Error> {
    let n = fft.size();
    let mut frame = zeros(n)?;
    let mut re = zeros(n / 2 + 1)?;
    let mut im = zeros(n / 2 + 1)?;
    for i in 0..n.min(x.len()) {
        frame[i] = w[i] * x[i];
    }
    fft.forward(&frame, &mut re, &mut im);
    let largest = (0..=n / 2)
        .map(|k| magnitude(re[k], im[k]))
        .fold(0.0, f64::max);
    Ok(if largest == 0.0 { 1.0 } else { largest })
}

/// One frame of tracking. Active tracks, loudest last amplitude first, each
/// take the nearest free peak closer than `track_hz`; a track that finds
/// none ends. Every peak left starts a track. Returns the tracks active
/// after the frame: the continued ones in that order, then the new ones.
fn track_frame(
    tracks: &mut Vec<Track>,
    active: &[usize],
    peaks: &mut [Peak],
    frame: usize,
    track_hz: f64,
) -> Result<Vec<usize>, Error> {
    // Stable orders (equal ones keep their places) without the stable
    // sort's scratch allocation: the place is the tie-break.
    peaks.sort_unstable_by(|a, b| {
        b.amplitude
            .total_cmp(&a.amplitude)
            .then(a.rank.cmp(&b.rank))
    });
    let mut taken: Vec<bool> = Vec::new();
    taken
        .try_reserve_exact(peaks.len())
        .map_err(|_| Error::Alloc)?;
    taken.resize(peaks.len(), false);
    let mut order: Vec<(usize, usize)> = Vec::new();
    order
        .try_reserve_exact(active.len())
        .map_err(|_| Error::Alloc)?;
    order.extend(active.iter().copied().enumerate());
    let last_amplitude = |index: usize| tracks[index].amplitude[tracks[index].amplitude.len() - 1];
    order.sort_unstable_by(|(place_a, a), (place_b, b)| {
        last_amplitude(*b)
            .total_cmp(&last_amplitude(*a))
            .then(place_a.cmp(place_b))
    });
    let mut still: Vec<usize> = Vec::new();
    for (_, index) in order {
        let last_hz = tracks[index].hz[tracks[index].hz.len() - 1];
        let mut best = None;
        let mut best_distance = track_hz;
        for (i, peak) in peaks.iter().enumerate() {
            let distance = (peak.hz - last_hz).abs();
            if !taken[i] && distance < best_distance {
                best = Some(i);
                best_distance = distance;
            }
        }
        let Some(best) = best else {
            continue;
        };
        taken[best] = true;
        push(&mut tracks[index].hz, peaks[best].hz)?;
        push(&mut tracks[index].amplitude, peaks[best].amplitude)?;
        push(&mut still, index)?;
    }
    for (i, peak) in peaks.iter().enumerate() {
        if taken[i] {
            continue;
        }
        let mut hz = Vec::new();
        push(&mut hz, peak.hz)?;
        let mut amplitude = Vec::new();
        push(&mut amplitude, peak.amplitude)?;
        push(
            tracks,
            Track {
                start: frame,
                phase: peak.im.atan2(peak.re),
                hz,
                amplitude,
            },
        )?;
        push(&mut still, tracks.len() - 1)?;
    }
    Ok(still)
}

/// `np.interp(u, times, values)` for times that are consecutive whole
/// numbers and `u` inside them: linear between frames, and at a frame its
/// value (the slope times 0 added to it).
fn interpolate(u: f64, times: &[f64], values: &[f64]) -> f64 {
    let last = times.len() - 1;
    if u >= times[last] {
        return values[last];
    }
    if u <= times[0] {
        return values[0];
    }
    let j = floor_index(u - times[0]).min(last - 1);
    let slope = (values[j + 1] - values[j]) / (times[j + 1] - times[j]);
    slope * (u - times[j]) + values[j]
}

/// `np.interp(u, xs, values)` for increasing `xs`: the value at the first
/// point at or past `u` from the left (`xs[j] <= u < xs[j + 1]`), linear
/// between points, held flat outside them; at the last point its value.
fn interpolate_at(u: f64, xs: &[f64], values: &[f64]) -> f64 {
    let last = xs.len() - 1;
    if u >= xs[last] {
        return values[last];
    }
    if u <= xs[0] {
        return values[0];
    }
    // The last j with xs[j] <= u.
    let j = xs.partition_point(|&x| x <= u) - 1;
    let slope = (values[j + 1] - values[j]) / (xs[j + 1] - xs[j]);
    slope * (u - xs[j]) + values[j]
}

/// The stochastic part's model (Serra and Smith 1990): per analysis frame
/// of the rebuilt part, the noise variance per sample at each analysis bin,
/// from the residual's magnitude spectrum against the sines resynthesised at
/// their own speed. Independent of the factor.
#[derive(Debug)]
struct Envelope {
    /// `frames` rows of `bins` values.
    values: Vec<f64>,
    frames: usize,
    bins: usize,
}

impl Envelope {
    /// `E2[l][k] = (|X_l(k)| - |D_l(k)|)^2` on the same frames, `D` the
    /// model's sines at factor 1 over `x`'s length; each frame's `E2` as one
    /// mean per section of `band_bins` bins, linear between section centres
    /// and flat beyond the first and last; divided by the window's energy.
    fn of(x: &[f64], model: &Model, s: &Settings, noise: Noise) -> Result<Self, Error> {
        let d = model.synthesise(1.0, x.len(), s)?;
        let bins = s.fft / 2 + 1;
        let window = hann(s.fft)?;
        let energy = pairwise_sum(&squares(&window)?);
        let mut stft = Stft::new(&window, s.hop)?;
        let measured = stft.padded(x)?;
        let rebuilt = stft.padded(&d)?;
        let frames = stft.frames(x.len());
        let mut values = zeros(frames * bins)?;
        let mut stock = zeros(bins)?;
        let mut sines = zeros(bins)?;
        let mut residual = zeros(bins)?;
        let sections = bins.div_ceil(noise.band_bins);
        let mut centres = zeros(sections)?;
        let mut points = zeros(sections)?;
        for (section, centre) in centres.iter_mut().enumerate() {
            let first = section * noise.band_bins;
            let end = (first + noise.band_bins).min(bins);
            *centre = float(first + end - 1) / 2.0;
        }
        for l in 0..frames {
            stft.magnitudes(&measured, l, &mut stock);
            stft.magnitudes(&rebuilt, l, &mut sines);
            for ((e, x), d) in residual.iter_mut().zip(&stock).zip(&sines) {
                let difference = x - d;
                *e = difference * difference;
            }
            for (section, point) in points.iter_mut().enumerate() {
                let first = section * noise.band_bins;
                let end = (first + noise.band_bins).min(bins);
                *point = mean(&residual[first..end]);
            }
            for (k, value) in values[l * bins..(l + 1) * bins].iter_mut().enumerate() {
                *value = interpolate_at(float(k), &centres, &points) / energy;
            }
        }
        Ok(Self {
            values,
            frames,
            bins,
        })
    }

    fn row(&self, l: usize) -> &[f64] {
        &self.values[l * self.bins..(l + 1) * self.bins]
    }

    /// The stochastic part added to `out` (the sines at their whole length)
    /// on the time axis `tail_factor` times as fast, its phases drawn from
    /// splitmix64 seeded `id * 16 + factor`.
    ///
    /// Synthesis frames of `M = 4 hop_out` samples every `hop_out`: frame
    /// `j` takes the envelope at analysis position `j hop_out tail_factor /
    /// hop` (linear between analysis frames, the last held), read at its own
    /// bins' frequencies; each bin `1 .. M/2 - 1` gets amplitude
    /// `sqrt(variance)` and a drawn phase (in ascending bin order, one draw
    /// each), the frame is `(2 / sqrt(M)) sum a cos(2 pi k m / M + theta)`
    /// (an inverse FFT here), and it is added centred on `j hop_out` under
    /// a periodic Hann window, scaled so the variance per sample is the
    /// envelope's.
    fn add_noise(
        &self,
        out: &mut [f64],
        tail_factor: f64,
        factor: u32,
        s: &Settings,
        noise: Noise,
    ) -> Result<(), Error> {
        let hop_out = noise.hop_out;
        let size = 4 * hop_out;
        if !size.is_power_of_two() || self.frames == 0 {
            return Err(Error::Settings);
        }
        let window = hann(size)?;
        let squares = squares(&window)?;
        let gain = 1.0 / (pairwise_sum(&squares) / float(hop_out)).sqrt();
        let scale = 2.0 / float(size).sqrt();
        let rate = f64::from(s.rate);
        // The analysis bins' frequencies; each a whole product below 2^53
        // divided once, as the prototype's integer product is.
        let mut analysis_hz = zeros(self.bins)?;
        for (k, hz) in analysis_hz.iter_mut().enumerate() {
            *hz = float(k) * rate / float(s.fft);
        }
        let mut generator = SplitMix64::new(u64::from(noise.id) * 16 + u64::from(factor));
        let fft = Fft::new(size)?;
        let mut envelope = zeros(self.bins)?;
        let mut re = zeros(size)?;
        let mut im = zeros(size)?;
        let frames = out.len().div_ceil(hop_out) + 2;
        for j in 0..frames {
            let u = float(j * hop_out) * tail_factor / float(s.hop);
            let l0 = floor_index(u);
            let a = u - float(l0);
            let (i0, i1) = (l0.min(self.frames - 1), (l0 + 1).min(self.frames - 1));
            for ((e, &e0), &e1) in envelope.iter_mut().zip(self.row(i0)).zip(self.row(i1)) {
                *e = e0 * (1.0 - a) + e1 * a;
            }
            re.fill(0.0);
            im.fill(0.0);
            for k in 1..size / 2 {
                let hz = float(k) * rate / float(size);
                let amplitude = interpolate_at(hz, &analysis_hz, &envelope).sqrt();
                let (sin, cos) = generator.phase().sin_cos();
                // The conjugate spectrum: its forward transform is the
                // conjugate of the inverse one, whose real part is the sum
                // of cosines.
                re[k] = amplitude * cos;
                im[k] = -(amplitude * sin);
            }
            fft.forward(&mut re, &mut im);
            // Sample m of the frame lands at j hop_out - size / 2 + m.
            let skip = (size / 2).saturating_sub(j * hop_out);
            let first = j * hop_out + skip - size / 2;
            let samples = out.iter_mut().skip(first);
            for ((sample, &w), &value) in samples.zip(&window[skip..]).zip(&re[skip..]) {
                *sample += gain * w * (scale * value);
            }
        }
        Ok(())
    }
}

/// A whole number below 2^53 as a float.
#[expect(clippy::cast_precision_loss, reason = "products here are below 2^53")]
const fn u64_float(value: u64) -> f64 {
    value as f64
}

/// The mean of `values` as numpy takes it (`np.mean`, pairwise summation):
/// fewer than 8 summed in order; 8 to 128 in eight running sums
/// (`((r0 + r1) + (r2 + r3)) + ((r4 + r5) + (r6 + r7))`, then the rest in
/// order); more split in halves at a multiple of 8.
fn mean(values: &[f64]) -> f64 {
    pairwise_sum(values) / float(values.len())
}

fn pairwise_sum(values: &[f64]) -> f64 {
    let n = values.len();
    if n < 8 {
        let mut sum = -0.0;
        for value in values {
            sum += value;
        }
        sum
    } else if n <= 128 {
        let mut r = [0.0; 8];
        r.copy_from_slice(&values[..8]);
        let mut i = 8;
        while i < n - n % 8 {
            for (lane, value) in r.iter_mut().zip(&values[i..i + 8]) {
                *lane += value;
            }
            i += 8;
        }
        let mut sum = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
        for value in &values[i..] {
            sum += value;
        }
        sum
    } else {
        let mut half = n / 2;
        half -= half % 8;
        pairwise_sum(&values[..half]) + pairwise_sum(&values[half..])
    }
}

/// splitmix64: the state steps by the golden-ratio constant, and each
/// output is the state mixed by two multiply-xorshift rounds.
#[derive(Debug, Clone)]
pub(crate) struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    pub(crate) const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub(crate) const fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A phase in `[-pi, pi)`: `2 pi u - pi`, `u` the top 53 bits over
    /// 2^53.
    pub(crate) fn phase(&mut self) -> f64 {
        TAU * (u64_float(self.next() >> 11) * (1.0 / 9_007_199_254_740_992.0)) - PI
    }
}

/// The squares of `values`, in a fallible allocation.
fn squares(values: &[f64]) -> Result<Vec<f64>, Error> {
    let mut out = zeros(values.len())?;
    for (square, value) in out.iter_mut().zip(values) {
        *square = value * value;
    }
    Ok(out)
}

/// The magnitude spectra of a signal's frames as the prototype's `stft`
/// takes them: the signal padded with `fft / 2` zeros in front and `fft`
/// behind; `1 + ceil(n / hop)` frames, frame `l` the window times the `fft`
/// samples from `l hop`.
struct Stft<'a> {
    window: &'a [f64],
    hop: usize,
    fft: RealFft,
    frame: Vec<f64>,
    re: Vec<f64>,
    im: Vec<f64>,
}

impl<'a> Stft<'a> {
    fn new(window: &'a [f64], hop: usize) -> Result<Self, Error> {
        let size = window.len();
        Ok(Self {
            window,
            hop,
            fft: RealFft::new(size)?,
            frame: zeros(size)?,
            re: zeros(size / 2 + 1)?,
            im: zeros(size / 2 + 1)?,
        })
    }

    /// `x` padded for its frames.
    fn padded(&self, x: &[f64]) -> Result<Vec<f64>, Error> {
        let size = self.window.len();
        let mut padded = zeros(size / 2 + x.len() + size)?;
        padded[size / 2..size / 2 + x.len()].copy_from_slice(x);
        Ok(padded)
    }

    /// The frames of a signal of `n` samples.
    const fn frames(&self, n: usize) -> usize {
        1 + n.div_ceil(self.hop)
    }

    /// Frame `l`'s magnitudes, bins 0 to `fft / 2`, of a [`Self::padded`]
    /// signal into `out`.
    fn magnitudes(&mut self, padded: &[f64], l: usize, out: &mut [f64]) {
        let samples = &padded[l * self.hop..l * self.hop + self.window.len()];
        for ((value, &w), &sample) in self.frame.iter_mut().zip(self.window).zip(samples) {
            *value = w * sample;
        }
        self.fft.forward(&self.frame, &mut self.re, &mut self.im);
        for ((value, &re), &im) in out.iter_mut().zip(&self.re).zip(&self.im) {
            *value = magnitude(re, im);
        }
    }
}
/// The FFT of a real frame of one power-of-two size `n`, bins 0 to `n / 2`:
/// the even and odd samples packed as one complex sequence of `n / 2`,
/// transformed by [`Fft`], and the two halves' spectra separated and joined
/// (`X[k] = E[k] + e^{-2 pi i k / n} O[k]`, with `X[n/2 - k]` its mirror).
struct RealFft {
    half: Fft,
    cos: Vec<f64>,
    sin: Vec<f64>,
}

impl RealFft {
    fn new(size: usize) -> Result<Self, Error> {
        let half = Fft::new(size / 2)?;
        let mut cos = zeros(size / 4 + 1)?;
        let mut sin = zeros(size / 4 + 1)?;
        for k in 0..=size / 4 {
            let angle = TAU * float(k) / float(size);
            cos[k] = angle.cos();
            sin[k] = -angle.sin();
        }
        Ok(Self { half, cos, sin })
    }

    const fn size(&self) -> usize {
        self.half.size * 2
    }

    /// Bins 0 to `n / 2` of `frame`'s transform into `re` and `im` (each
    /// `n / 2 + 1` long).
    fn forward(&self, frame: &[f64], re: &mut [f64], im: &mut [f64]) {
        let h = self.half.size;
        for (n, pair) in frame[..2 * h].as_chunks::<2>().0.iter().enumerate() {
            re[n] = pair[0];
            im[n] = pair[1];
        }
        self.half.forward(&mut re[..h], &mut im[..h]);
        let (a, b) = (re[0], im[0]);
        (re[0], im[0], re[h], im[h]) = (a + b, 0.0, a - b, 0.0);
        for k in 1..=h / 2 {
            let m = h - k;
            // Z[k] and the conjugate of Z[n/2 - k].
            let (zr, zi, cr, ci) = (re[k], im[k], re[m], -im[m]);
            let (er, ei) = (f64::midpoint(zr, cr), f64::midpoint(zi, ci));
            // (Z[k] - conj Z[n/2 - k]) / 2i.
            let (or, oi) = (0.5 * (zi - ci), -0.5 * (zr - cr));
            let (wr, wi) = (self.cos[k], self.sin[k]);
            let (tr, ti) = (wr * or - wi * oi, wr * oi + wi * or);
            (re[k], im[k]) = (er + tr, ei + ti);
            (re[m], im[m]) = (er - tr, ti - ei);
        }
    }
}

/// An in-place radix-2 complex FFT of one power-of-two size, `e^{-i...}`.
struct Fft {
    size: usize,
    cos: Vec<f64>,
    sin: Vec<f64>,
}

impl Fft {
    fn new(size: usize) -> Result<Self, Error> {
        let mut cos = zeros(size / 2)?;
        let mut sin = zeros(size / 2)?;
        for k in 0..size / 2 {
            let angle = TAU * float(k) / float(size);
            cos[k] = angle.cos();
            sin[k] = -angle.sin();
        }
        Ok(Self { size, cos, sin })
    }

    /// The forward transform of `re + i im`, in place.
    fn forward(&self, re: &mut [f64], im: &mut [f64]) {
        let n = self.size;
        let mut j = 0;
        for i in 1..n {
            let mut bit = n >> 1;
            while j & bit != 0 {
                j ^= bit;
                bit >>= 1;
            }
            j |= bit;
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut length = 2;
        while length <= n {
            let step = n / length;
            let half = length / 2;
            if half < n / length {
                // Few twiddles, many blocks: each twiddle once, across blocks.
                for k in 0..half {
                    let (wr, wi) = (self.cos[k * step], self.sin[k * step]);
                    for a in (k..n).step_by(length) {
                        let b = a + half;
                        let tr = re[b] * wr - im[b] * wi;
                        let ti = re[b] * wi + im[b] * wr;
                        re[b] = re[a] - tr;
                        im[b] = im[a] - ti;
                        re[a] += tr;
                        im[a] += ti;
                    }
                }
                length <<= 1;
                continue;
            }
            for (re, im) in re[..n]
                .chunks_exact_mut(length)
                .zip(im[..n].chunks_exact_mut(length))
            {
                let (re_a, re_b) = re.split_at_mut(half);
                let (im_a, im_b) = im.split_at_mut(half);
                let twiddles = self
                    .cos
                    .iter()
                    .step_by(step)
                    .zip(self.sin.iter().step_by(step));
                for ((((ra, rb), ia), ib), (&wr, &wi)) in re_a
                    .iter_mut()
                    .zip(re_b.iter_mut())
                    .zip(im_a.iter_mut())
                    .zip(im_b.iter_mut())
                    .zip(twiddles)
                {
                    let tr = *rb * wr - *ib * wi;
                    let ti = *rb * wi + *ib * wr;
                    *rb = *ra - tr;
                    *ib = *ia - ti;
                    *ra += tr;
                    *ia += ti;
                }
            }
            length <<= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Breakpoints, CEILING, Envelope, Error, Fft, Level, Noise, RealFft, Settings, Shortened,
        SplitMix64, add_track, ceil_index, float, floor_index, interpolate, interpolate_at, join,
        level, mean, pairwise_sum, prepare, round_even, shorten, target_length, to_index,
    };
    use crate::sound::{CHIME, SOUNDS};
    use std::f64::consts::TAU;

    /// The chime's row of the table.
    fn chime_settings() -> &'static Settings {
        &SOUNDS[CHIME].settings
    }

    const RATE: f64 = 22_050.0;

    /// A float already in 16-bit range as a sample.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "test signals stay in range"
    )]
    fn sample(value: f64) -> i16 {
        assert!((-32_768.0..=32_767.0).contains(&value));
        value as i16
    }

    /// A chime-like test signal, nothing taken from the game: a run of
    /// short bright notes over the first 250 ms, then a held chord of
    /// `partials` decaying for the rest, at `peak` full scale.
    fn chime(length: usize, partials: &[f64], peak: f64) -> Vec<i16> {
        let bright = [1760.0, 3520.0, 2350.0, 5930.0, 6960.0];
        let mut x = vec![0.0; length];
        for (i, value) in x.iter_mut().enumerate() {
            let t = float(i) / RATE;
            let note = to_index((t / 0.05).floor()).min(bright.len() - 1);
            let mut v = 0.0;
            if t < 0.25 {
                let local = t - 0.05 * float(note);
                v += 0.5 * (-local / 0.015).exp() * (TAU * bright[note] * t).sin();
            }
            let rise = (t / 0.03).min(1.0);
            for (p, hz) in partials.iter().enumerate() {
                v += rise * (-t / 0.6).exp() * 0.3 / float(p + 1) * (TAU * hz * t + float(p)).sin();
            }
            *value = v;
        }
        let largest = x.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
        x.iter()
            .map(|v| sample((v / largest * peak * 32_767.0).round()))
            .collect()
    }

    /// A quiet click, then a chord that swells to its loudest at 0.5 s and
    /// beats (two close partials) as it decays: the loudest 25 ms is in the
    /// part that is rebuilt, so the level rule's gain is not 1.
    fn swell(length: usize) -> Vec<i16> {
        (0..length)
            .map(|i| {
                let t = float(i) / RATE;
                let click = if i < 40 { 3000.0 } else { 0.0 };
                let envelope = (t / 0.5).min(1.0) * (-(t - 0.5).max(0.0) / 0.4).exp();
                let chord = (TAU * 440.0 * t).sin()
                    + (TAU * 443.0 * t).sin()
                    + 0.5 * (TAU * 1320.0 * t).sin();
                sample((click + 12_000.0 * envelope * chord).round())
            })
            .collect()
    }

    /// An explosion-like test signal, nothing taken from the game: a loud
    /// burst of noise from a fixed generator over a low hum, decaying, with
    /// samples driven onto the rails in its first 30 ms.
    fn blast(length: usize) -> Vec<i16> {
        let mut generator = SplitMix64::new(7);
        (0..length)
            .map(|i| {
                let t = float(i) / RATE;
                let noise = generator.phase() / std::f64::consts::PI;
                let hum = (TAU * 61.0 * t).sin() + 0.4 * (TAU * 187.0 * t).sin();
                let level = 60_000.0 * (-t / 0.35).exp();
                sample(
                    (level * (0.7 * noise + 0.3 * hum))
                        .round()
                        .clamp(-32_768.0, 32_767.0),
                )
            })
            .collect()
    }

    /// A noise-like sound's settings, as the table's rows for the
    /// explosions are shaped (synthetic values here).
    const NOISY: Settings = Settings {
        rate: 22_050,
        attack: 900,
        xfade: 220,
        fft: 2048,
        hop: 256,
        floor_db: -70.0,
        max_peaks: 60,
        track_hz: 12.0,
        min_frames: 0,
        noise: Some(Noise {
            band_bins: 8,
            hop_out: 64,
            id: 0x7,
        }),
        level: Level::Rails,
        level_window: 551,
    };

    const CHORD: [f64; 4] = [293.66, 587.33, 783.99, 1174.66];

    /// The input at 2x and at 4x.
    fn both(x: &[i16], settings: &Settings) -> [Shortened; 2] {
        [
            shorten(x, settings, 2).unwrap(),
            shorten(x, settings, 4).unwrap(),
        ]
    }

    /// The frequency of the strongest peak near `hz` in `x[a..b]`: a Hann
    /// window zero-padded to 65536, parabolic interpolation over the
    /// log-magnitude.
    fn measured_hz(signal: &[i16], from: usize, to: usize, hz: f64, rate: f64) -> f64 {
        let size = 65_536;
        let fft = Fft::new(size).unwrap();
        let mut re = vec![0.0; size];
        let mut im = vec![0.0; size];
        let span = &signal[from..to];
        for (i, (real, value)) in re.iter_mut().zip(span).enumerate() {
            let weight = 0.5 - 0.5 * (TAU * float(i) / float(span.len())).cos();
            *real = weight * f64::from(*value);
        }
        fft.forward(&mut re, &mut im);
        let bin = |frequency: f64| to_index((frequency * float(size) / rate).floor());
        let db = |k: usize| 20.0 * re[k].hypot(im[k]).max(1e-12).log10();
        let peak = (bin(hz - 20.0)..bin(hz + 20.0))
            .max_by(|p, q| db(*p).total_cmp(&db(*q)))
            .unwrap();
        let (left, centre, right) = (db(peak - 1), db(peak), db(peak + 1));
        let offset = 0.5 * (left - right) / (left - 2.0 * centre + right);
        (float(peak) + offset) * rate / float(size)
    }

    /// FNV-1a 64 of the samples' little-endian bytes.
    fn fnv(samples: &[i16]) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for byte in samples.iter().flat_map(|v| v.to_le_bytes()) {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
        hash
    }

    /// The chime's output is the one the chime's own routine made before
    /// the routine served every long sound: these hashes, gains and limits
    /// were printed by that routine (`shorten.rs` at 1db684aad5f) on the
    /// same synthetic signals, before any line changed.
    #[test]
    fn the_chimes_output_is_unchanged_to_the_byte() {
        let cases = [
            (
                chime(37_617, &CHORD, 0.5),
                [(0x211c_d080_75c7_f6a1, 1.0), (0x27ed_7232_3023_0293, 1.0)],
            ),
            (
                chime(37_617, &[220.0, 330.0, 440.0, 1320.0, 2640.0], 0.97),
                [(0xc34c_8217_d1b0_09b3, 1.0), (0x74cc_6885_a027_048f, 1.0)],
            ),
            (
                swell(30_000),
                [
                    (0xfbb0_583e_e6e2_1265, 1.026_503_567_379_068_1),
                    (0xa187_c8fa_41e3_6280, 1.221_213_915_256_184_5),
                ],
            ),
        ];
        for (x, expected) in cases {
            for (out, (hash, gain)) in both(&x, chime_settings()).iter().zip(expected) {
                assert_eq!(fnv(&out.samples), hash);
                assert_eq!(out.gain.to_bits(), f64::to_bits(gain));
                assert!(!out.limited);
                assert_eq!(out.clipped, 0);
            }
        }
    }

    #[test]
    fn the_fft_is_the_discrete_fourier_transform() {
        let n = 64;
        let x: Vec<f64> = (0..n).map(|i| float((i * 37 + 11) % 23) - 11.0).collect();
        let fft = Fft::new(n).unwrap();
        let mut re = x.clone();
        let mut im = vec![0.0; n];
        fft.forward(&mut re, &mut im);
        for k in 0..n {
            let (mut sr, mut si) = (0.0, 0.0);
            for (t, v) in x.iter().enumerate() {
                let angle = -TAU * float(k * t) / float(n);
                sr += v * angle.cos();
                si += v * angle.sin();
            }
            assert!(
                (re[k] - sr).abs() < 1e-9 && (im[k] - si).abs() < 1e-9,
                "bin {k}"
            );
        }
    }

    #[test]
    fn the_real_fft_is_the_complex_one_on_a_real_frame() {
        for n in [2048, 4096] {
            let x: Vec<f64> = (0..n)
                .map(|i| float((i * 7919 + 13) % 1009) - 504.0)
                .collect();
            let complex = Fft::new(n).unwrap();
            let (mut re, mut im) = (x.clone(), vec![0.0; n]);
            complex.forward(&mut re, &mut im);
            let real = RealFft::new(n).unwrap();
            assert_eq!(real.size(), n);
            let (mut real_re, mut real_im) = (vec![0.0; n / 2 + 1], vec![0.0; n / 2 + 1]);
            real.forward(&x, &mut real_re, &mut real_im);
            for k in 0..=n / 2 {
                assert!(
                    (re[k] - real_re[k]).abs() < 1e-7 && (im[k] - real_im[k]).abs() < 1e-7,
                    "bin {k} of {n}: {} {} against {} {}",
                    re[k],
                    im[k],
                    real_re[k],
                    real_im[k]
                );
            }
        }
    }

    #[test]
    fn the_rounding_helpers_are_the_library_ones() {
        let values = [
            0.0,
            0.4,
            0.5,
            0.6,
            1.5,
            2.5,
            3.5,
            -0.5,
            -1.5,
            -2.5,
            -2.6,
            -2.4,
            32_766.5,
            32_767.5,
            -32_768.5,
            1e-300,
            -1e-300,
            0.499_999_999_999_999_94,
            2_147_483_647.5,
            -2_147_483_647.5,
            4e9,
            -4e9,
            1e300,
        ];
        for value in values {
            assert_eq!(round_even(value), value.round_ties_even(), "{value}");
        }
        for value in [
            0.0,
            0.3,
            1.0,
            1.7,
            255.999,
            256.0,
            2_147_483_647.5,
            3e9,
            1e20,
            -0.3,
            -2.0,
        ] {
            assert_eq!(floor_index(value), to_index(value.floor()), "{value}");
            assert_eq!(ceil_index(value), to_index(value.ceil()), "{value}");
        }
    }

    #[test]
    fn the_join_fades_the_opening_into_the_rebuilt_part() {
        // An opening of zeros, a rebuilt part of 1000s: the cross-fade's
        // weights show directly, (i + 0.5) / 4 of the rebuilt.
        let (x, rebuilt) = (vec![0.0; 10], vec![1000.0; 8]);
        let y = join(&x, &rebuilt, 4).unwrap();
        assert_eq!(y.len(), 10 - 4 + 8);
        assert_eq!(&y[..6], &[0.0; 6]);
        assert_eq!(&y[6..10], &[125.0, 375.0, 625.0, 875.0]);
        assert_eq!(&y[10..], &[1000.0; 4]);
    }

    #[test]
    fn the_phasor_synthesis_is_the_direct_form() {
        // One gliding, swelling track over 6 frames on a non-whole time
        // axis, against a cosine per sample of the running phase, at both
        // rates and hops the table uses.
        for (rate, hop) in [(22_050.0_f64, 256.0_f64), (48_000.0, 512.0)] {
            let times: Vec<f64> = (3..10).map(float).collect();
            let hz = [440.0, 447.5, 455.0, 451.0, 463.0, 470.5, 470.5];
            let amplitude = [0.0, 900.0, 1500.0, 1200.0, 1700.0, 600.0, 0.0];
            let factor = 2.337;
            let first = to_index((3.0 * hop / factor).ceil());
            let last = to_index((9.0 * hop / factor).floor());
            let offset = 0.9;
            let mut fast = vec![0.0; last + 1 - first];
            add_track(
                &mut fast,
                &Breakpoints {
                    first,
                    factor,
                    hop,
                    rate,
                    times: &times,
                    hz: &hz,
                    amplitude: &amplitude,
                },
                offset,
            );
            let mut phase = 0.0;
            for (k, value) in fast.iter().enumerate() {
                let u = float(first + k) * factor / hop;
                phase += TAU * interpolate(u, &times, &hz) / rate;
                let direct = interpolate(u, &times, &amplitude) * (phase + offset).cos();
                assert!(
                    (value - direct).abs() < 1e-9,
                    "sample {k} at {rate}: {value} against {direct}"
                );
            }
        }
    }

    #[test]
    fn the_chimes_row_is_the_one_he_heard() {
        // candidates.json, ATTACK+SUSTAIN: attack_ms 220, xfade_ms 10, n 2048,
        // ha 256, floor_db -70, max_peaks 60, df_hz 12; 25 ms windows.
        assert_eq!(
            *chime_settings(),
            Settings {
                rate: 22_050,
                attack: 4851,
                xfade: 220,
                fft: 2048,
                hop: 256,
                floor_db: -70.0,
                max_peaks: 60,
                track_hz: 12.0,
                min_frames: 0,
                noise: None,
                level: Level::Ceiling,
                level_window: 551,
            }
        );
        // The chime's 37,617 samples become 18,808 and 9,404: halves round
        // to even, as Python's round does.
        assert_eq!(target_length(37_617, 2), 18_808);
        assert_eq!(target_length(37_617, 4), 9_404);
        assert_eq!(target_length(37_619, 2), 18_810);
    }

    #[test]
    fn the_output_has_the_exact_length_and_the_opening_is_the_input_times_the_gain() {
        let tonal = chime(37_617, &CHORD, 0.5);
        let noisy = blast(30_001);
        for (x, settings) in [(&tonal, chime_settings()), (&noisy, &NOISY)] {
            for (factor, out) in [2, 4].into_iter().zip(both(x, settings)) {
                assert_eq!(out.samples.len(), target_length(x.len(), factor));
                let opening = settings.attack - settings.xfade;
                for (i, (input, output)) in x.iter().zip(&out.samples).take(opening).enumerate() {
                    let expected = (f64::from(*input) * out.gain)
                        .round_ties_even()
                        .clamp(-32_768.0, 32_767.0);
                    assert_eq!(f64::from(*output), expected, "sample {i} at {factor}x");
                }
                // The cross-fade starts at the input and leaves it.
                assert_ne!(
                    &out.samples[opening..settings.attack],
                    &x[opening..settings.attack]
                );
            }
        }
    }

    #[test]
    fn the_output_keeps_the_inputs_loudest_window() {
        // Quiet: the rule sets the output's loudest 25 ms to the input's,
        // which the shortened chord (its decay compressed) cannot exceed
        // here without clipping, so the gain is the window ratio.
        let quiet = chime(37_617, &CHORD, 0.25);
        for out in both(&quiet, chime_settings()) {
            assert!(!out.limited);
            let window = chime_settings().level_window;
            let loudest = |x: &[f64]| {
                (0..=x.len() - window)
                    .map(|i| x[i..i + window].iter().map(|v| v * v).sum::<f64>() / float(window))
                    .fold(0.0, f64::max)
            };
            let input: Vec<f64> = quiet.iter().map(|&v| f64::from(v)).collect();
            let output: Vec<f64> = out.samples.iter().map(|&v| f64::from(v)).collect();
            let difference = 10.0 * (loudest(&output) / loudest(&input)).log10();
            assert!(difference.abs() < 0.01, "{difference} dB");
        }
    }

    #[test]
    fn a_gain_that_would_clip_is_lowered_to_the_ceilings_margin() {
        // The rule alone: an output 6 dB below its reference's loudest 25 ms,
        // with one sample near full scale that the 6 dB would push past it.
        let settings = chime_settings();
        let window = settings.level_window;
        let reference = vec![16_000.0; 4 * window];
        let mut y = vec![8_000.0; 4 * window];
        y[3] = -30_000.0;
        let out = level(&y, &reference, settings).unwrap();
        assert!(out.limited);
        assert!((out.gain - CEILING / 30_000.0 * 0.9999).abs() < 1e-12);
        let peak = out
            .samples
            .iter()
            .map(|v| i32::from(*v).abs())
            .max()
            .unwrap();
        assert_eq!(peak, 32_764, "-30000 times the lowered gain, rounded");
        assert!(out.samples.iter().all(|&v| v != i16::MIN));
        // The same output without the loud sample takes the full 6 dB.
        y[3] = 8_000.0;
        let out = level(&y, &reference, settings).unwrap();
        assert!(!out.limited);
        assert!((20.0 * out.gain.log10() - 20.0 * 2.0_f64.log10()).abs() < 1e-9);
        assert!(out.samples.iter().all(|&v| v == 16_000));
    }

    #[test]
    fn the_rails_rule_keeps_the_gain_and_clips_sample_by_sample() {
        // An output about 6 dB below its reference with two loud samples,
        // under the rails rule: the window's gain kept (the loud samples
        // raise the output's loudest window a little, so a little under
        // 6 dB), those two clipped to the rails and counted, nothing refused.
        let window = NOISY.level_window;
        let reference = vec![16_000.0; 4 * window];
        let mut y = vec![8_000.0; 4 * window];
        y[3] = -30_000.0;
        y[5] = 20_000.0;
        let out = level(&y, &reference, &NOISY).unwrap();
        assert!(!out.limited);
        assert!(out.gain > 1.9 && out.gain < 2.0, "{}", out.gain);
        assert_eq!((out.samples[3], out.samples[5]), (i16::MIN, i16::MAX));
        assert_eq!(out.clipped, 2);
        assert_eq!(
            f64::from(out.samples[4]),
            round_even(8_000.0 * out.gain),
            "the rest is the gain alone"
        );
        // The ceiling rule on it lowers the gain instead.
        let ceiling = Settings {
            level: Level::Ceiling,
            ..NOISY
        };
        let out = level(&y, &reference, &ceiling).unwrap();
        assert!(out.limited);
        assert_eq!(out.clipped, 0);
    }

    #[test]
    fn the_held_chord_keeps_its_pitch_within_two_cents() {
        let x = chime(37_617, &CHORD, 0.5);
        // The input's own chord over 0.30..0.90 s against the same span of
        // the output, mapped through the shortened time axis.
        let stock: Vec<f64> = CHORD
            .iter()
            .map(|&hz| measured_hz(&x, 6615, 19_845, hz, RATE))
            .collect();
        for (factor, out) in [2_u32, 4].into_iter().zip(both(&x, chime_settings())) {
            let attack = chime_settings().attack;
            let tail_factor = float(x.len() - attack) / float(out.samples.len() - attack);
            let map = |at: usize| attack + to_index((float(at - attack) / tail_factor).floor());
            let (a, b) = (map(6615), map(19_845));
            for (&hz, &reference) in CHORD.iter().zip(&stock) {
                let got = measured_hz(&out.samples, a, b, hz, RATE);
                let cents = 1200.0 * (got / reference).log2();
                assert!(cents.abs() < 2.0, "{hz} Hz at {factor}x: {cents} cents");
            }
        }
    }

    #[test]
    fn a_tone_at_48_khz_keeps_its_pitch_with_its_own_transform() {
        // The table's 48 kHz shape (a 4096-point transform, hop 512, a
        // 480-sample fade): a held two-note chord after a short burst.
        let settings = Settings {
            rate: 48_000,
            attack: 5926,
            xfade: 480,
            fft: 4096,
            hop: 512,
            level_window: 1200,
            ..*chime_settings()
        };
        let rate = 48_000.0;
        let x: Vec<i16> = (0..47_411)
            .map(|i| {
                let t = float(i) / rate;
                let burst = if t < 0.05 {
                    (TAU * 3000.0 * t).sin()
                } else {
                    0.0
                };
                let held = (TAU * 330.0 * t).sin() + 0.5 * (TAU * 495.0 * t).sin();
                sample((8000.0 * (burst + held * (-t / 0.7).exp())).round())
            })
            .collect();
        for (factor, out) in [2_u32, 4].into_iter().zip(both(&x, &settings)) {
            assert_eq!(out.samples.len(), target_length(x.len(), factor));
            let attack = settings.attack;
            let tail_factor = float(x.len() - attack) / float(out.samples.len() - attack);
            let map = |at: usize| attack + to_index((float(at - attack) / tail_factor).floor());
            for hz in [330.0, 495.0] {
                let reference = measured_hz(&x, 14_400, 33_600, hz, rate);
                let got = measured_hz(&out.samples, map(14_400), map(33_600), hz, rate);
                let cents = 1200.0 * (got / reference).log2();
                assert!(cents.abs() < 2.0, "{hz} Hz at {factor}x: {cents} cents");
            }
        }
    }

    #[test]
    fn one_analysis_makes_every_length_as_a_fresh_one_does() {
        let x = blast(30_001);
        let prepared = prepare(&x, &NOISY).unwrap();
        for factor in [2, 4] {
            assert_eq!(
                prepared.shorten(factor).unwrap(),
                shorten(&x, &NOISY, factor).unwrap()
            );
        }
        let x = chime(37_617, &CHORD, 0.5);
        let prepared = prepare(&x, chime_settings()).unwrap();
        assert_eq!(
            [prepared.shorten(2).unwrap(), prepared.shorten(4).unwrap()],
            both(&x, chime_settings())
        );
    }

    #[test]
    fn the_noise_part_is_there_and_is_its_seeds() {
        let x = blast(30_001);
        let sines = Settings {
            noise: None,
            ..NOISY
        };
        for factor in [2, 4] {
            let with = shorten(&x, &NOISY, factor).unwrap();
            let without = shorten(&x, &sines, factor).unwrap();
            // After the opening, the noise part carries real energy: the
            // two differ by more than a few dB's worth of samples.
            let tail = NOISY.attack..with.samples.len();
            let energy = |s: &[i16]| s.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>();
            let difference: Vec<i16> = with.samples[tail.clone()]
                .iter()
                .zip(&without.samples[tail.clone()])
                .map(|(a, b)| a.saturating_sub(*b))
                .collect();
            assert!(
                energy(&difference) > 0.05 * energy(&with.samples[tail]),
                "{factor}x"
            );
            // Another sound's id draws other phases.
            let other = Settings {
                noise: Some(Noise {
                    id: 0x8,
                    ..NOISY.noise.unwrap()
                }),
                ..NOISY
            };
            assert_ne!(shorten(&x, &other, factor).unwrap(), with);
        }
    }

    /// The noise part's samples and gains, pinned: printed by this routine
    /// on a synthetic blast at the explosions' shape and at `0x135`'s
    /// (a 4096-point transform, tracks shorter than 8 frames dropped, bands
    /// of 16 bins), so that a change to the residual's envelope, its bands
    /// or the noise frames' scale shows here.
    #[test]
    fn the_noise_parts_output_is_pinned() {
        let x = blast(30_001);
        let long = Settings {
            fft: 4096,
            min_frames: 8,
            noise: Some(Noise {
                band_bins: 16,
                ..NOISY.noise.unwrap()
            }),
            ..NOISY
        };
        let expected = [
            [(0xc665_bf01_e2e0_c68a, 77), (0xc80d_9dc8_e9cb_1610, 36)],
            [(0x0c7b_a458_e255_a9ed, 120), (0x7744_4f6f_399b_d080, 46)],
        ];
        for (settings, expected) in [NOISY, long].iter().zip(expected) {
            for (out, (hash, clipped)) in both(&x, settings).iter().zip(expected) {
                assert_eq!(fnv(&out.samples), hash);
                // The blast is loudest in its opening: the level rule's gain
                // is 1, and the rebuilt part's peaks go to the rails.
                assert_eq!(out.gain.to_bits(), 1.0_f64.to_bits());
                assert_eq!((out.clipped, out.limited), (clipped, false));
            }
        }
    }

    #[test]
    fn short_tracks_are_left_out_of_the_sines() {
        // Every track shorter than the whole tail left out: the rebuilt part
        // is silent, and only the opening and its fade into silence remain.
        let x = chime(37_617, &CHORD, 0.5);
        let settings = Settings {
            min_frames: usize::MAX,
            ..*chime_settings()
        };
        for out in both(&x, &settings) {
            assert!(out.samples[settings.attack..].iter().all(|&v| v == 0));
            assert!(out.samples[..settings.attack].iter().any(|&v| v != 0));
        }
        // A bound below every track's length changes nothing.
        let one = Settings {
            min_frames: 1,
            ..*chime_settings()
        };
        assert_eq!(both(&x, &one), both(&x, chime_settings()));
        // A bound between drops some: the output differs, its length not.
        let some = Settings {
            min_frames: 8,
            ..NOISY
        };
        let x = blast(30_001);
        let filtered = both(&x, &some);
        let kept = both(&x, &NOISY);
        for (filtered, kept) in filtered.iter().zip(&kept) {
            assert_eq!(filtered.samples.len(), kept.samples.len());
            assert_ne!(filtered, kept);
        }
    }

    #[test]
    fn the_generator_is_splitmix64_as_the_prototype_draws_it() {
        // Printed by the prototype's SplitMix64 class (Python integers).
        let mut zero = SplitMix64::new(0);
        assert_eq!(
            [zero.next(), zero.next()],
            [0xe220_a839_7b1d_cdaf, 0x6e78_9e6a_a1b9_65f4]
        );
        let mut seeded = SplitMix64::new(4898);
        assert_eq!(
            [seeded.next(), seeded.next(), seeded.next()],
            [
                0x2547_c2a4_3a8b_3f4a,
                0x85bf_48ac_5ad6_119b,
                0x4930_e890_2f59_9721
            ]
        );
        let mut phases = SplitMix64::new(4898);
        assert_eq!(
            phases.phase().to_bits(),
            (-2.226_596_092_798_647_2_f64).to_bits()
        );
        assert_eq!(
            phases.phase().to_bits(),
            0.141_057_575_333_268_13_f64.to_bits()
        );
    }

    /// The noise synthesis against its definition: each frame the sum of
    /// cosines with the drawn phases, overlap-added under the window.
    #[test]
    fn the_noise_synthesis_is_the_direct_form() {
        let settings = NOISY;
        let noise = settings.noise.unwrap();
        let bins = settings.fft / 2 + 1;
        let frames = 9;
        let values: Vec<f64> = (0..frames * bins)
            .map(|i| {
                let (l, k) = (i / bins, i % bins);
                (1.0 + float(l)) * 40.0 / (1.0 + float(k) / 50.0)
            })
            .collect();
        let envelope = Envelope {
            values,
            frames,
            bins,
        };
        let tail_factor = 2.4;
        let mut fast = vec![0.0; 1000];
        envelope
            .add_noise(&mut fast, tail_factor, 4, &settings, noise)
            .unwrap();
        let size = 4 * noise.hop_out;
        let window: Vec<f64> = (0..size)
            .map(|m| 0.5 - 0.5 * (TAU * float(m) / float(size)).cos())
            .collect();
        let gain = 1.0 / (window.iter().map(|w| w * w).sum::<f64>() / float(noise.hop_out)).sqrt();
        let analysis: Vec<f64> = (0..bins).map(|k| float(k) * RATE / 2048.0).collect();
        let mut generator = SplitMix64::new(0x7 * 16 + 4);
        let mut direct = vec![0.0; 1000];
        for j in 0..1000_usize.div_ceil(noise.hop_out) + 2 {
            let u = float(j * noise.hop_out) * tail_factor / 256.0;
            let l0 = floor_index(u);
            let a = u - float(l0);
            let (i0, i1) = (l0.min(frames - 1), (l0 + 1).min(frames - 1));
            let e: Vec<f64> = (0..bins)
                .map(|k| {
                    envelope.values[i0 * bins + k] * (1.0 - a) + envelope.values[i1 * bins + k] * a
                })
                .collect();
            let draws: Vec<(f64, f64)> = (1..size / 2)
                .map(|k| {
                    let v = interpolate_at(float(k) * RATE / float(size), &analysis, &e);
                    (v.sqrt(), generator.phase())
                })
                .collect();
            for (m, w) in window.iter().enumerate() {
                let Some(at) = (j * noise.hop_out + m).checked_sub(size / 2) else {
                    continue;
                };
                if at >= direct.len() {
                    continue;
                }
                let sum: f64 = draws
                    .iter()
                    .enumerate()
                    .map(|(i, (amplitude, theta))| {
                        amplitude * (TAU * float((i + 1) * m) / float(size) + theta).cos()
                    })
                    .sum();
                direct[at] += gain * w * (2.0 / float(size).sqrt() * sum);
            }
        }
        let largest = direct.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
        assert!(largest > 1.0);
        for (k, (a, b)) in fast.iter().zip(&direct).enumerate() {
            assert!(
                (a - b).abs() < 1e-9 * largest,
                "sample {k}: {a} against {b}"
            );
        }
    }

    #[test]
    fn the_interpolations_are_numpys() {
        let xs = [0.0, 3.5, 11.5, 19.5];
        let values = [4.0, 8.0, 0.0, 2.0];
        // Flat outside the points, the point's value at a point, linear
        // between.
        assert_eq!(interpolate_at(-1.0, &xs, &values), 4.0);
        assert_eq!(interpolate_at(25.0, &xs, &values), 2.0);
        for (x, v) in xs.iter().zip(values) {
            assert_eq!(interpolate_at(*x, &xs, &values), v);
        }
        assert_eq!(interpolate_at(7.5, &xs, &values), 4.0);
        assert_eq!(interpolate_at(1.75, &xs, &values), 6.0);
        // numpy's pairwise mean: eight lanes summed as a tree.
        let eight = [0.1, 0.7, 1e-3, 5.0, 3.3, 0.25, 9.0, 1e5];
        assert_eq!(mean(&eight).to_bits(), 12_502.293_875_000_001_f64.to_bits());
        for n in [1, 7, 8, 9, 63, 128, 129, 300, 1025] {
            let values: Vec<f64> = (0..n).map(|i| float(i % 17) * 0.37 + 1.0).collect();
            let plain: f64 = values.iter().sum();
            assert!((pairwise_sum(&values) - plain).abs() < 1e-9 * plain, "{n}");
        }
    }

    #[test]
    fn the_result_is_deterministic() {
        let x = chime(37_617, &CHORD, 0.7);
        let first = both(&x, chime_settings());
        assert_eq!(both(&x, chime_settings()), first);
        let x = blast(30_001);
        let first = both(&x, &NOISY);
        assert_eq!(both(&x, &NOISY), first);
    }

    #[test]
    fn an_input_too_short_for_the_opening_is_refused() {
        let settings = chime_settings();
        let attack = settings.attack;
        assert_eq!(
            shorten(&vec![100; attack * 4], settings, 4),
            Err(Error::TooShort)
        );
        assert!(shorten(&vec![100; attack * 4 + 8], settings, 4).is_ok());
        assert_eq!(
            shorten(&vec![100; attack * 2], settings, 2),
            Err(Error::TooShort)
        );
        assert!(shorten(&vec![100; attack * 2 + 4], settings, 2).is_ok());
        assert_eq!(
            shorten(&vec![100; attack], settings, 2),
            Err(Error::TooShort)
        );
        // Silence stays silence, with and without the noise part.
        for silent in both(&vec![0; 37_617], settings)
            .into_iter()
            .chain(both(&vec![0; 37_617], &NOISY))
        {
            assert!(silent.samples.iter().all(|&v| v == 0));
        }
    }

    #[test]
    fn settings_the_routine_cannot_make_are_refused() {
        let x = vec![100; 30_000];
        for settings in [
            Settings { fft: 3000, ..NOISY },
            Settings { hop: 0, ..NOISY },
            Settings { hop: 1025, ..NOISY },
            Settings {
                level_window: 0,
                ..NOISY
            },
            Settings {
                noise: Some(Noise {
                    hop_out: 0,
                    ..NOISY.noise.unwrap()
                }),
                ..NOISY
            },
            Settings {
                noise: Some(Noise {
                    band_bins: 0,
                    ..NOISY.noise.unwrap()
                }),
                ..NOISY
            },
        ] {
            assert_eq!(shorten(&x, &settings, 2), Err(Error::Settings));
        }
        let odd = Settings {
            noise: Some(Noise {
                hop_out: 48,
                ..NOISY.noise.unwrap()
            }),
            ..NOISY
        };
        assert_eq!(shorten(&x, &odd, 2), Err(Error::Settings));
    }
}
