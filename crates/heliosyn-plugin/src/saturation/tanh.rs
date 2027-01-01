//! The two `tanh` types for both channels, with what polysat has only for its polynomial: one
//! make-up gain for left and right, or mid and side with settings of their own.
//!
//! `tanh` takes level the harder it is driven. As in polysat, the make-up gain compares the mean
//! power before the curve with that behind it, over seconds. For a new drive it does not wait for
//! that: the same sound's power behind the curve is known for a row of drives, so the change that
//! a new one brings can be calculated.

#![allow(clippy::cast_precision_loss)]

use nice_plug::prelude::{Smoother, SmoothingStyle};
use polysat::Params as Settings;
use polysat::tanh::{TanhConfig, TanhParams, TanhSaturator};

/// How long the two powers are averaged, in seconds.
const MEMORY_S: f64 = 3.0;
/// The drives for which the power behind the curve is known: this many dB apart, from 0 to 36.
const DRIVE_STEP_DB: f64 = 6.0;
const DRIVES: usize = 7;
/// Only one frame in so many counts for them, which is enough for an average.
const THINNING: u32 = 4;
/// A mean power too small to be matched, so that silence is not turned up: about -73 dB.
const FLOOR: f64 = 5e-8;
/// Averages below this are zero.
const TINY: f64 = 1e-30;

/// Follows the power before and behind the curve.
#[derive(Clone, Copy)]
struct Level {
    before: f64,
    behind: f64,
    /// What `behind` would be at each of [`DRIVES`], on everything rather than on bands.
    at_drives: [f64; DRIVES],
    gains: [f64; DRIVES],
    rate: f64,
    frame: u32,
    /// A new drive on its way into `behind`: a factor per frame, and for how many.
    drift: f64,
    drift_left: u32,
}

impl Level {
    fn new(sample_rate: f64) -> Self {
        Self {
            before: 0.0,
            behind: 0.0,
            at_drives: [0.0; DRIVES],
            gains: std::array::from_fn(|i| gain(DRIVE_STEP_DB * i as f64)),
            rate: 1.0 - (-1.0 / (MEMORY_S * sample_rate)).exp(),
            frame: 0,
            drift: 1.0,
            drift_left: 0,
        }
    }

    /// A reset forgets the sound and keeps its level. Emptied, the averages would be found again
    /// from the first milliseconds of the next note, and the gain would rise by all of its size
    /// while they play: a host resets when its transport starts, and playback began with a crack.
    /// A drive that was on its way has arrived.
    fn reset(&mut self) {
        self.behind *= self.drift.powf(f64::from(self.drift_left));
        (self.drift, self.drift_left, self.frame) = (1.0, 0, 0);
    }

    /// The logarithm of the power behind the curve at any drive.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn log_power(&self, drive_db: f64) -> f64 {
        let place = (drive_db / DRIVE_STEP_DB).clamp(0.0, (DRIVES - 1) as f64);
        let below = (place as usize).min(DRIVES - 2);
        let [a, b] = [below, below + 1].map(|i| self.at_drives[i].ln());
        a + (place - below as f64) * (b - a)
    }

    /// The drive glides from one to another, in dB, over this many frames.
    fn expect(&mut self, [from, to]: [f64; 2], frames: u32) {
        if self.before < FLOOR {
            return;
        }
        let change = self.log_power(to) - self.log_power(from);
        let on_its_way = self.drift.ln() * f64::from(self.drift_left);
        self.drift = ((on_its_way + change) / f64::from(frames)).exp();
        self.drift_left = frames;
    }

    /// The make-up gain after a frame of the channels that share it.
    fn follow(&mut self, dry: &[f64], wet: &[f64]) -> f64 {
        if self.drift_left > 0 {
            self.drift_left -= 1;
            self.behind *= self.drift;
        }
        let power = |frame: &[f64]| frame.iter().map(|x| x * x).sum::<f64>();
        let follow = |mean: &mut f64, rate: f64, new: f64| {
            *mean += rate * (new - *mean);
            if *mean < TINY {
                *mean = 0.0;
            }
        };
        follow(&mut self.before, self.rate, power(dry));
        follow(&mut self.behind, self.rate, power(wet));
        if self.frame == 0 {
            let rate = f64::from(THINNING) * self.rate;
            for (mean, drive) in self.at_drives.iter_mut().zip(self.gains) {
                let shaped = dry.iter().map(|x| ((drive * x).tanh() / drive).powi(2));
                follow(mean, rate, shaped.sum());
            }
        }
        self.frame = (self.frame + 1) % THINNING;
        self.gain()
    }

    fn gain(&self) -> f64 {
        ((self.before + FLOOR) / (self.behind + FLOOR)).sqrt()
    }
}

fn gain(db: f64) -> f64 {
    10_f64.powf(db / 20.0)
}

/// One of the two channels.
struct Channel {
    settings: Settings,
    wet: TanhSaturator,
    /// The same without `tanh`: it has the delay, and on three bands the phase, of `wet`.
    dry: TanhSaturator,
    mix: Smoother<f32>,
    output: Smoother<f32>,
}

impl Channel {
    fn new(config: TanhConfig) -> Self {
        let at = |balance| TanhParams {
            balance,
            ..TanhParams::default()
        };
        #[allow(clippy::cast_possible_truncation)]
        let glide = || Smoother::new(SmoothingStyle::Linear(config.smoothing_ms as f32));
        let channel = Self {
            settings: Settings::default(),
            wet: TanhSaturator::new(config, at(1.0)),
            dry: TanhSaturator::new(config, at(0.0)),
            mix: glide(),
            output: glide(),
        };
        channel.arrive();
        channel
    }

    #[allow(clippy::cast_possible_truncation)]
    fn targets(&self) -> [f32; 2] {
        [self.settings.balance, gain(self.settings.output_db)].map(|x| x as f32)
    }

    fn arrive(&self) {
        let [mix, output] = self.targets();
        self.mix.reset(mix);
        self.output.reset(output);
    }

    fn reset(&mut self) {
        self.wet.reset();
        self.dry.reset();
        self.arrive();
    }

    /// Takes over new settings, and tells the old and the new drive in dB if it changes.
    #[allow(clippy::cast_possible_truncation)]
    fn set(&mut self, settings: Settings) -> Option<[f64; 2]> {
        if settings == self.settings {
            return None;
        }
        let drives = [self.settings.drive_db, settings.drive_db];
        self.settings = settings;
        self.wet.set_params(TanhParams {
            drive_db: settings.drive_db,
            ..self.wet.params()
        });
        let rate = self.wet.config().sample_rate as f32;
        let [mix, output] = self.targets();
        self.mix.set_target(rate, mix);
        self.output.set_target(rate, output);
        (drives[0].to_bits() != drives[1].to_bits()).then_some(drives)
    }

    fn finish(&self, dry: f64, wet: f64) -> f64 {
        let [mix, output] = [&self.mix, &self.output].map(|knob| f64::from(knob.next()));
        output * (dry + mix * (wet - dry))
    }
}

/// `tanh` on left and right, or on the mid and the side.
pub struct TanhPair {
    channels: [Channel; 2],
    mid_side: bool,
    /// Left and right share the first, so that the image stays where it is.
    levels: [Level; 2],
    glide: u32,
}

impl TanhPair {
    pub fn new(config: TanhConfig, mid_side: bool) -> Self {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let glide = (config.smoothing_ms * 1e-3 * config.sample_rate).round() as u32;
        Self {
            channels: [Channel::new(config), Channel::new(config)],
            mid_side,
            levels: [Level::new(config.sample_rate); 2],
            glide: glide.max(1),
        }
    }

    /// `side` counts only in mid/side.
    pub fn set_params(&mut self, main: Settings, side: Settings) {
        let second = if self.mid_side { side } else { main };
        for (i, settings) in [main, second].into_iter().enumerate() {
            if let Some(drives) = self.channels[i].set(settings) {
                self.levels[i].expect(drives, self.glide);
            }
        }
    }

    pub fn reset(&mut self) {
        self.channels.iter_mut().for_each(Channel::reset);
        self.levels.iter_mut().for_each(Level::reset);
    }

    pub fn latency(&self) -> usize {
        self.channels[0].wet.latency()
    }

    pub fn make_up_db(&self, channel: usize) -> f64 {
        let part = self.channels[channel].settings.balance;
        20.0 * (1.0 + part * (self.levels[channel].gain() - 1.0)).log10()
    }

    pub fn process(&mut self, [left, right]: [f64; 2]) -> [f64; 2] {
        let frame = if self.mid_side {
            [0.5 * (left + right), 0.5 * (left - right)]
        } else {
            [left, right]
        };
        let [first, second] = &mut self.channels;
        let dry = [first.dry.process(frame[0]), second.dry.process(frame[1])];
        let wet = [first.wet.process(frame[0]), second.wet.process(frame[1])];
        let make_up = if self.mid_side {
            std::array::from_fn(|i| self.levels[i].follow(&dry[i..=i], &wet[i..=i]))
        } else {
            [self.levels[0].follow(&dry, &wet); 2]
        };
        let [a, b] = std::array::from_fn(|i| self.channels[i].finish(dry[i], make_up[i] * wet[i]));
        if self.mid_side {
            [a + b, a - b]
        } else {
            [a, b]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    const RATE: u32 = 48_000;

    /// Plucked notes, two a second, with a bass, a middle and a treble.
    fn note(n: u32) -> f64 {
        let t = f64::from(n) / f64::from(RATE);
        let decay = (-5.0 * (t % 0.5)).exp();
        let saw = |hz: f64| -> f64 {
            (1..20)
                .map(|k| (2.0 * PI * hz * f64::from(k) * t).sin() / f64::from(k))
                .sum()
        };
        decay * (0.5 * saw(110.0) + 0.3 * saw(277.2) + 0.2 * saw(880.0))
    }

    fn drive(drive_db: f64) -> Settings {
        Settings {
            drive_db,
            ..Settings::default()
        }
    }

    /// The change of level in dB over frames `from..to`, while the drive changes at `at`.
    fn change(config: TanhConfig, size: f64, drives: [f64; 2], [at, from, to]: [u32; 3]) -> f64 {
        let mut pair = TanhPair::new(config, false);
        pair.set_params(drive(drives[0]), drive(0.0));
        pair.reset();
        let late = u32::try_from(pair.latency()).unwrap();
        let (mut before, mut behind) = (0.0, 0.0);
        for n in 0..to + late {
            if n == at {
                pair.set_params(drive(drives[1]), drive(0.0));
            }
            let x = size * note(n);
            let [y, _] = pair.process([x, x]);
            if (from..to).contains(&n) {
                before += x * x;
            }
            if (from + late..to + late).contains(&n) {
                behind += y * y;
            }
        }
        10.0 * (behind / before).log10()
    }

    fn configs() -> [TanhConfig; 2] {
        [
            TanhConfig::new(f64::from(RATE)),
            TanhConfig::bands(f64::from(RATE)),
        ]
    }

    #[test]
    fn the_drive_does_not_change_the_level() {
        for config in configs() {
            for size in [0.05, 0.3, 1.0] {
                for db in [0.0, 12.0, 36.0] {
                    let change = change(config, size, [db; 2], [0, RATE, 3 * RATE]);
                    assert!(change.abs() < 1.0, "{size} at {db} dB: {change:.2} dB");
                }
            }
        }
    }

    #[test]
    fn a_new_drive_is_met_at_once() {
        // On bands the row of drives is an estimate, and the average corrects it over seconds.
        for (config, limit) in configs().into_iter().zip([1.0, 4.0]) {
            for size in [0.1, 0.5] {
                for drives in [[0.0, 36.0], [36.0, 0.0], [6.0, 24.0]] {
                    // As a note starts, and in its middle.
                    for at in [2 * RATE, 2 * RATE + RATE / 4] {
                        let change = change(config, size, drives, [at, at + 2400, at + RATE]);
                        assert!(change.abs() < limit, "{size}, {drives:?}: {change:.2} dB");
                    }
                }
            }
        }
    }

    #[test]
    fn a_reset_keeps_the_level() {
        for config in configs() {
            for db in [12.0, 24.0, 36.0] {
                let mut pair = TanhPair::new(config, false);
                pair.set_params(drive(db), drive(0.0));
                pair.reset();
                for n in 0..4 * RATE {
                    pair.process([note(n); 2]);
                }
                let learnt = pair.make_up_db(0);
                assert!(learnt > 3.0, "only {learnt:.1} dB to keep at {db} dB");
                pair.reset();
                assert!((pair.make_up_db(0) - learnt).abs() < 1e-9);
                // The transport starts, and the first note plays.
                for n in 0..RATE / 10 {
                    pair.process([note(n); 2]);
                    let moved = pair.make_up_db(0) - learnt;
                    assert!(moved.abs() < 0.5, "{db} dB: moved by {moved:.2} dB at {n}");
                }
                // New settings with a reset take what they are expected to do.
                pair.set_params(drive(db - 12.0), drive(0.0));
                pair.reset();
                assert!(pair.make_up_db(0) < learnt - 2.0);
            }
        }
    }

    #[test]
    fn left_and_right_keep_their_balance() {
        let mut pair = TanhPair::new(configs()[0], false);
        // Far below the curve only a gain is left, and it has to be the same for both.
        pair.set_params(drive(-60.0), drive(0.0));
        pair.reset();
        for n in 0..RATE {
            let [l, r] = pair.process([note(n), 0.25 * note(n)]);
            assert!((0.25 * l - r).abs() < 1e-6);
        }
    }

    #[test]
    fn silence_stays_silent() {
        let mut pair = TanhPair::new(configs()[1], true);
        pair.set_params(drive(36.0), drive(36.0));
        for n in 0..RATE {
            pair.process([note(n), 0.0]);
        }
        for _ in 0..RATE {
            pair.process([0.0; 2]);
        }
        assert!((0..100).all(|_| pair.process([0.0; 2]).iter().all(|y| y.abs() < 1e-30)));
    }
}
