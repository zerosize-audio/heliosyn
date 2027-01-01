//! The saturator behind the synth: the `SAT` page. The hardware has nothing like it.
//!
//! It is off by default, and then the synth's output passes through untouched. All variants exist
//! from the start, so switching never allocates: the new one runs silently until its delay has
//! filled, and then fades in.

use std::sync::atomic::{AtomicU32, Ordering};

use nice_plug::prelude::*;
use polysat::tanh::TanhConfig;
use polysat::{Config, MidSide, Order, Params as Settings, Stereo};

use tanh::TanhPair;

mod tanh;

/// How long a switch from one variant to another fades, in seconds.
const FADE_S: f64 = 0.01;

/// What shapes the sound.
#[derive(Enum, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// polysat's polynomial, which does not alias. The only one with a [`Knee`], with odd and even
    /// harmonics to choose and lows to keep.
    #[id = "polysat"]
    #[name = "Polysat"]
    Polysat,
    #[id = "tanh"]
    #[name = "Tanh"]
    Tanh,
    /// `tanh` on three bands, split at 300 Hz and 2.5 kHz.
    #[id = "tanh_bands"]
    #[name = "Tanh 3-Band"]
    TanhBands,
}

impl Kind {
    pub const ALL: [Self; 3] = [Self::Polysat, Self::Tanh, Self::TanhBands];
}

/// How sharply the curve bends. Higher orders have a harder knee and more harmonics.
#[derive(Enum, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Knee {
    #[id = "soft"]
    Soft,
    #[id = "medium"]
    Medium,
    #[id = "hard"]
    Hard,
}

impl Knee {
    pub const ALL: [Self; 3] = [Self::Soft, Self::Medium, Self::Hard];

    #[must_use]
    pub const fn order(self) -> Order {
        match self {
            Self::Soft => Order::Three,
            Self::Medium => Order::Seven,
            Self::Hard => Order::Fifteen,
        }
    }
}

/// The knobs of one channel: of both sides in stereo, or of the mid or the side.
#[derive(Params)]
pub struct ChannelParams {
    #[id = "drive"]
    pub drive: IntParam,
    #[id = "odd"]
    pub odd: IntParam,
    #[id = "even"]
    pub even: IntParam,
    #[id = "keep_lows"]
    pub keep_lows: IntParam,
    #[id = "mix"]
    pub mix: IntParam,
    #[id = "output"]
    pub output: IntParam,
}

impl ChannelParams {
    fn new(name: &str) -> Self {
        let knob = |label: &str, default, min, max, unit| {
            IntParam::new(
                format!("{name} {label}"),
                default,
                IntRange::Linear { min, max },
            )
            .with_unit(unit)
        };
        Self {
            drive: knob("Drive", 12, 0, 36, " dB"),
            odd: knob("Odd", 100, 0, 100, " %"),
            even: knob("Even", 0, -100, 100, " %"),
            keep_lows: knob("Keep Lows", 0, 0, 1_000, " Hz"),
            mix: knob("Mix", 100, 0, 100, " %"),
            output: knob("Output", 0, -24, 24, " dB"),
        }
    }

    #[must_use]
    pub fn settings(&self) -> Settings {
        let value = |param: &IntParam| f64::from(param.value());
        Settings {
            drive_db: value(&self.drive),
            odd: value(&self.odd) / 100.0,
            even: value(&self.even) / 200.0,
            cutoff_hz: value(&self.keep_lows),
            balance: value(&self.mix) / 100.0,
            output_db: value(&self.output),
            auto_level: true,
            ..Settings::default()
        }
    }
}

/// Saved with the project and open to automation, but no part of the synth's presets.
#[derive(Params)]
pub struct SaturationParams {
    #[id = "sat_on"]
    pub on: BoolParam,
    #[id = "sat_mid_side"]
    pub mid_side: BoolParam,
    #[id = "sat_type"]
    pub kind: EnumParam<Kind>,
    /// The same for the mid and the side, so that both have the same delay.
    #[id = "sat_knee"]
    pub knee: EnumParam<Knee>,
    /// Both channels in stereo, and the mid in mid/side.
    #[nested(id_prefix = "sat", group = "Saturation")]
    pub main: ChannelParams,
    #[nested(id_prefix = "sat_side", group = "Saturation Side")]
    pub side: ChannelParams,
}

impl Default for SaturationParams {
    fn default() -> Self {
        Self {
            on: BoolParam::new("Saturation", false),
            mid_side: BoolParam::new("Saturation Mid/Side", false),
            kind: EnumParam::new("Saturation Type", Kind::Polysat),
            knee: EnumParam::new("Saturation Knee", Knee::Medium),
            main: ChannelParams::new("Sat"),
            side: ChannelParams::new("Sat Side"),
        }
    }
}

impl SaturationParams {
    fn route(&self) -> Option<Route> {
        self.on.value().then(|| Route {
            curve: match self.kind.value() {
                Kind::Polysat => self.knee.value() as usize,
                Kind::Tanh => Knee::ALL.len(),
                Kind::TanhBands => Knee::ALL.len() + 1,
            },
            mid_side: self.mid_side.value(),
        })
    }
}

/// What the audio thread tells the `SAT` page about both channels: stereo uses the first.
#[derive(Default)]
pub struct SaturationMeters([ChannelMeters; 2]);

#[derive(Default)]
struct ChannelMeters {
    /// The peak at the input and the most that the leveller took in dB, since the last reading.
    ///
    /// Both are never negative, so their bits are in the order of their values.
    input: AtomicU32,
    levelling_db: AtomicU32,
    make_up_db: AtomicU32,
}

/// One reading of a channel's meters.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Reading {
    pub input: f32,
    /// How far the leveller turned the sound down. Only the polynomial has one.
    pub levelling_db: f32,
    pub make_up_db: f32,
}

impl SaturationMeters {
    #[allow(clippy::cast_possible_truncation)]
    fn write(&self, channel: usize, input: f64, levelling_db: f64, make_up_db: f64) {
        let meters = &self.0[channel];
        let bits = |x: f64| (x.max(0.0) as f32).to_bits();
        meters.input.fetch_max(bits(input), Ordering::Relaxed);
        meters
            .levelling_db
            .fetch_max(bits(-levelling_db), Ordering::Relaxed);
        meters
            .make_up_db
            .store((make_up_db as f32).to_bits(), Ordering::Relaxed);
    }

    /// Reads a channel and starts its peaks afresh.
    #[must_use]
    pub fn take(&self, channel: usize) -> Reading {
        let meters = &self.0[channel];
        Reading {
            input: f32::from_bits(meters.input.swap(0, Ordering::Relaxed)),
            levelling_db: f32::from_bits(meters.levelling_db.swap(0, Ordering::Relaxed)),
            make_up_db: f32::from_bits(meters.make_up_db.load(Ordering::Relaxed)),
        }
    }
}

/// Which of the saturators the sound goes through.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Route {
    /// Its place in [`Saturation::stages`].
    curve: usize,
    mid_side: bool,
}

/// A saturator for both channels.
enum Stage {
    Stereo(Box<Stereo>),
    MidSide(Box<MidSide>),
    Tanh(Box<TanhPair>),
}

impl Stage {
    /// All of them for one sample rate: for each curve one in stereo and one in mid/side.
    fn all(sample_rate: f64) -> [[Self; 2]; 5] {
        let polynomial = |knee: Knee| {
            let config = Config {
                order: knee.order(),
                ..Config::new(sample_rate)
            };
            let settings = Settings::default();
            [
                Self::Stereo(Box::new(Stereo::new(config, settings))),
                Self::MidSide(Box::new(MidSide::new(config, settings, settings))),
            ]
        };
        let tanh = |config| {
            [false, true].map(|mid_side| Self::Tanh(Box::new(TanhPair::new(config, mid_side))))
        };
        let [soft, medium, hard] = Knee::ALL.map(polynomial);
        let one = tanh(TanhConfig::new(sample_rate));
        let bands = tanh(TanhConfig::bands(sample_rate));
        [soft, medium, hard, one, bands]
    }

    fn set_params(&mut self, [main, side]: [Settings; 2]) {
        match self {
            Self::Stereo(stage) => stage.set_params(main),
            Self::MidSide(stage) => stage.set_params(main, side),
            Self::Tanh(stage) => stage.set_params(main, side),
        }
    }

    fn reset(&mut self) {
        match self {
            Self::Stereo(stage) => stage.reset(),
            Self::MidSide(stage) => stage.reset(),
            Self::Tanh(stage) => stage.reset(),
        }
    }

    fn latency(&self) -> usize {
        match self {
            Self::Stereo(stage) => stage.latency(),
            Self::MidSide(stage) => stage.latency(),
            Self::Tanh(stage) => stage.latency(),
        }
    }

    fn process(&mut self, frame: [f64; 2]) -> [f64; 2] {
        match self {
            Self::Stereo(stage) => stage.process(frame),
            Self::MidSide(stage) => stage.process(frame),
            Self::Tanh(stage) => stage.process(frame),
        }
    }

    /// What the leveller took of a channel since the last call, and its make-up gain, in dB.
    fn take_levels_db(&mut self, channel: usize) -> [f64; 2] {
        match self {
            Self::Stereo(stage) => [stage.take_levelling_db(), stage.make_up_db()],
            Self::MidSide(stage) => {
                let [mid, side] = stage.channels();
                let part = if channel == 0 { mid } else { side };
                [part.take_levelling_db(), part.make_up_db()]
            }
            Self::Tanh(stage) => [0.0, stage.make_up_db(channel)],
        }
    }
}

/// A switch to another route. `None` is the untouched sound.
struct Switch {
    to: Option<Route>,
    /// Frames until the delay of the new route has filled.
    wait: usize,
    /// Frames that have been faded.
    faded: usize,
}

pub struct Saturation {
    sample_rate: f64,
    stages: [[Stage; 2]; 5],
    settings: [Settings; 2],
    wanted: Option<Route>,
    active: Option<Route>,
    switch: Option<Switch>,
    fade: usize,
    /// The peaks of the block so far: of the louder side, or of the mid and the side.
    peaks: [f64; 2],
}

impl Saturation {
    #[must_use]
    pub fn new(sample_rate: f64) -> Self {
        Self {
            sample_rate,
            stages: Stage::all(sample_rate),
            settings: [Settings::default(); 2],
            wanted: None,
            active: None,
            switch: None,
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            fade: ((FADE_S * sample_rate) as usize).max(1),
            peaks: [0.0; 2],
        }
    }

    /// Prepares for a host's sample rate. The only method besides `new` that allocates.
    pub fn set_sample_rate(&mut self, sample_rate: f64) {
        if sample_rate.to_bits() != self.sample_rate.to_bits() {
            *self = Self::new(sample_rate);
        }
    }

    /// Forgets all sound and is at once where the parameters are.
    pub fn reset(&mut self, params: &SaturationParams) {
        self.follow(params);
        self.active = self.wanted;
        self.switch = None;
        self.start(self.active);
    }

    /// Takes over the parameters. Call it before every block.
    pub fn follow(&mut self, params: &SaturationParams) {
        self.wanted = params.route();
        if self.wanted.is_none() && self.active.is_none() && self.switch.is_none() {
            return;
        }
        self.settings = [params.main.settings(), params.side.settings()];
        for route in [self.active, self.switch.as_ref().and_then(|s| s.to)] {
            self.apply_settings(route);
        }
    }

    /// The delay of the route that the parameters ask for, in samples.
    #[must_use]
    #[allow(clippy::cast_possible_truncation)]
    pub fn latency(&self) -> u32 {
        self.latency_of(self.wanted) as u32
    }

    fn stage(&mut self, route: Route) -> &mut Stage {
        &mut self.stages[route.curve][usize::from(route.mid_side)]
    }

    fn latency_of(&self, route: Option<Route>) -> usize {
        // Stereo and mid/side have the same.
        route.map_or(0, |route| self.stages[route.curve][0].latency())
    }

    fn apply_settings(&mut self, route: Option<Route>) {
        let settings = self.settings;
        if let Some(route) = route {
            self.stage(route).set_params(settings);
        }
    }

    fn start(&mut self, route: Option<Route>) {
        self.apply_settings(route);
        if let Some(route) = route {
            self.stage(route).reset();
        }
    }

    fn run(&mut self, route: Option<Route>, frame: [f64; 2]) -> [f64; 2] {
        route.map_or(frame, |route| self.stage(route).process(frame))
    }

    /// One frame. While the saturator is off it comes back as it was.
    #[inline]
    pub fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.wanted.is_none() && self.active.is_none() && self.switch.is_none() {
            return (left, right);
        }
        self.process_on(left, right)
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    fn process_on(&mut self, left: f32, right: f32) -> (f32, f32) {
        // A switch that nobody has heard yet can be given up, one that fades has to finish.
        if self
            .switch
            .as_ref()
            .is_some_and(|s| s.faded == 0 && s.to != self.wanted)
        {
            self.switch = None;
        }
        if self.switch.is_none() && self.active != self.wanted {
            self.start(self.wanted);
            self.switch = Some(Switch {
                to: self.wanted,
                wait: self.latency_of(self.wanted),
                faded: 0,
            });
        }

        let frame = [f64::from(left), f64::from(right)];
        let shown = self.shown().is_some_and(|route| route.mid_side);
        let levels = if shown {
            [0.5 * (frame[0] + frame[1]), 0.5 * (frame[0] - frame[1])].map(f64::abs)
        } else {
            [frame[0].abs().max(frame[1].abs()), 0.0]
        };
        for (peak, level) in self.peaks.iter_mut().zip(levels) {
            *peak = peak.max(level);
        }

        let mut out = self.run(self.active, frame);
        if let Some(Switch { to, wait, faded }) = self.switch {
            let new = self.run(to, frame);
            if wait > 0 {
                self.switch = Some(Switch {
                    to,
                    wait: wait - 1,
                    faded,
                });
            } else {
                let faded = faded + 1;
                let part = faded as f64 / self.fade as f64;
                out = std::array::from_fn(|c| out[c] + part * (new[c] - out[c]));
                self.switch = Some(Switch { to, wait, faded });
                if faded == self.fade {
                    self.active = to;
                    self.switch = None;
                }
            }
        }
        (out[0] as f32, out[1] as f32)
    }

    /// The route whose meters the page shows: the new one during a switch.
    fn shown(&self) -> Option<Route> {
        self.switch
            .as_ref()
            .and_then(|switch| switch.to)
            .or(self.active)
    }

    /// Reports the block that has just been processed.
    pub fn write_meters(&mut self, meters: &SaturationMeters) {
        let Some(route) = self.shown() else {
            return;
        };
        let peaks = std::mem::take(&mut self.peaks);
        let channels = if route.mid_side { 2 } else { 1 };
        for (i, &peak) in peaks.iter().enumerate().take(channels) {
            let [levelling_db, make_up_db] = self.stage(route).take_levels_db(i);
            meters.write(i, peak, levelling_db, make_up_db);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    const RATE: f64 = 48_000.0;

    /// Every curve, as the type and the knee that choose it.
    const CURVES: [(Kind, Knee); 5] = [
        (Kind::Polysat, Knee::Soft),
        (Kind::Polysat, Knee::Medium),
        (Kind::Polysat, Knee::Hard),
        (Kind::Tanh, Knee::Medium),
        (Kind::TanhBands, Knee::Medium),
    ];

    fn params(on: bool, mid_side: bool, (kind, knee): (Kind, Knee)) -> SaturationParams {
        SaturationParams {
            on: BoolParam::new("", on),
            mid_side: BoolParam::new("", mid_side),
            kind: EnumParam::new("", kind),
            knee: EnumParam::new("", knee),
            ..SaturationParams::default()
        }
    }

    #[allow(clippy::cast_possible_truncation)]
    fn frame(n: u32) -> (f32, f32) {
        let tone = |hz: f64| (0.3 * (TAU * hz * f64::from(n) / RATE).sin()) as f32;
        (tone(110.0) + tone(331.0), tone(110.0) - tone(331.0))
    }

    #[test]
    fn it_is_off_by_default_and_then_changes_nothing() {
        let params = SaturationParams::default();
        assert!(!params.on.value());
        let mut saturation = Saturation::new(RATE);
        saturation.reset(&params);
        assert_eq!(saturation.latency(), 0);
        for n in 0..5_000 {
            if n % 64 == 0 {
                saturation.follow(&params);
            }
            let (l, r) = frame(n);
            let (a, b) = saturation.process(l, r);
            assert_eq!((a.to_bits(), b.to_bits()), (l.to_bits(), r.to_bits()));
        }
    }

    #[test]
    fn the_reported_delay_is_the_real_one() {
        for rate in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
            for curve in CURVES {
                // Three bands also turn the phase, which is no delay.
                if curve.0 == Kind::TanhBands {
                    continue;
                }
                for mid_side in [false, true] {
                    let mut params = params(true, mid_side, curve);
                    // Without MIX the sound is only delayed.
                    for channel in [&mut params.main, &mut params.side] {
                        channel.mix = IntParam::new("", 0, IntRange::Linear { min: 0, max: 100 });
                    }
                    let mut saturation = Saturation::new(44_100.0);
                    saturation.set_sample_rate(rate);
                    saturation.reset(&params);
                    let latency = saturation.latency();
                    assert!(latency > 0);
                    for n in 0..2_000 {
                        let (a, b) = saturation.process(frame(n).0, frame(n).1);
                        let (l, r) = n.checked_sub(latency).map_or((0.0, 0.0), frame);
                        assert!(
                            (a - l).abs() < 1e-4 && (b - r).abs() < 1e-4,
                            "{curve:?} {n}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_type_chooses_the_curve_and_the_knee_only_that_of_polysat() {
        assert_eq!(SaturationParams::default().kind.value(), Kind::Polysat);
        let routes = CURVES.map(|curve| params(true, false, curve).route().unwrap().curve);
        assert_eq!(routes, [0, 1, 2, 3, 4]);
        for kind in [Kind::Tanh, Kind::TanhBands] {
            let routes = Knee::ALL.map(|knee| params(true, false, (kind, knee)).route());
            assert!(routes.iter().all(|route| *route == routes[0]));
        }
    }

    #[test]
    fn every_type_keeps_the_level() {
        for curve in CURVES {
            for mid_side in [false, true] {
                let mut params = params(true, mid_side, curve);
                params.main.drive = IntParam::new("", 24, IntRange::Linear { min: 0, max: 36 });
                params.side.drive = IntParam::new("", 24, IntRange::Linear { min: 0, max: 36 });
                let mut saturation = Saturation::new(RATE);
                saturation.reset(&params);
                let (mut before, mut behind) = (0.0, 0.0);
                for n in 0..48_000 {
                    let (l, r) = frame(n);
                    let (a, b) = saturation.process(l, r);
                    if n >= 24_000 {
                        before += l * l + r * r;
                        behind += a * a + b * b;
                    }
                }
                let change = 10.0 * (behind / before).log10();
                assert!(change.abs() < 0.5, "{curve:?} {mid_side}: {change:.2} dB");
            }
        }
    }

    #[test]
    fn it_switches_without_a_click_and_ends_up_off() {
        let mut saturation = Saturation::new(RATE);
        saturation.reset(&SaturationParams::default());
        let steps = [
            (4_000, true, false, (Kind::Polysat, Knee::Medium)),
            (4_000, true, true, (Kind::Polysat, Knee::Medium)),
            (4_000, true, true, (Kind::Polysat, Knee::Hard)),
            (4_000, false, true, (Kind::Polysat, Knee::Hard)),
            (4_000, true, false, (Kind::Tanh, Knee::Hard)),
            (4_000, true, false, (Kind::TanhBands, Knee::Hard)),
            (4_000, true, true, (Kind::TanhBands, Knee::Hard)),
            (4_000, true, false, (Kind::Polysat, Knee::Hard)),
            // Changes of mind before and during a fade.
            (64, true, false, (Kind::Polysat, Knee::Soft)),
            (1_000, false, false, (Kind::Polysat, Knee::Soft)),
            (320, true, false, (Kind::Polysat, Knee::Hard)),
            (4_000, false, false, (Kind::Polysat, Knee::Hard)),
        ];
        let mut last = 0.0;
        let mut now = 0;
        for (length, on, mid_side, curve) in steps {
            let params = params(on, mid_side, curve);
            for i in 0..length {
                if i % 64 == 0 {
                    saturation.follow(&params);
                }
                let (left, right) = frame(now);
                let out = saturation.process(left, right);
                assert!(out.0.is_finite() && out.1.is_finite());
                // The dry tone moves by at most 0.018 per sample.
                assert!((out.0 - last).abs() < 0.05, "a jump at {now}");
                (now, last) = (now + 1, out.0);
            }
        }
        assert_eq!(saturation.active, None);
        assert!(saturation.switch.is_none());
        assert_eq!(saturation.process(0.3, -0.2), (0.3, -0.2));
    }

    #[test]
    fn mid_side_reaches_only_the_part_that_is_edited() {
        // No drive on the mid, all of it on the side: a mono sound must stay clean.
        let mut params = params(true, true, (Kind::Polysat, Knee::Medium));
        params.main.drive = IntParam::new("", 0, IntRange::Linear { min: 0, max: 36 });
        params.main.odd = IntParam::new("", 0, IntRange::Linear { min: 0, max: 100 });
        params.side.drive = IntParam::new("", 36, IntRange::Linear { min: 0, max: 36 });
        let mut saturation = Saturation::new(RATE);
        saturation.reset(&params);
        let latency = saturation.latency();
        for n in 0..5_000 {
            let mono = frame(n).0 * 0.3;
            let (a, b) = saturation.process(mono, mono);
            assert!((a - b).abs() < 1e-6);
            if n > 2 * latency {
                assert!((a - frame(n - latency).0 * 0.3).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn the_meters_show_both_parts() {
        let mut saturation = Saturation::new(RATE);
        saturation.reset(&params(true, true, (Kind::Polysat, Knee::Medium)));
        let meters = SaturationMeters::default();
        for n in 0..9_600 {
            let (l, r) = frame(n);
            // Four times the mid, and hardly any side.
            saturation.process(
                2.0 * (l + r) + 0.01 * (l - r),
                2.0 * (l + r) - 0.01 * (l - r),
            );
        }
        saturation.write_meters(&meters);
        let [mid, side] = [0, 1].map(|channel| meters.take(channel));
        assert!((mid.input - 1.2).abs() < 0.01, "{mid:?}");
        assert!((side.input - 0.006).abs() < 0.001, "{side:?}");
        assert!(
            mid.levelling_db > 6.0 && side.levelling_db < 0.01,
            "{mid:?} {side:?}"
        );
        assert!(mid.make_up_db > 6.0 && side.make_up_db < 1.0);
        assert!(meters.take(0).input < 1e-9, "a peak is read once");
    }
}
