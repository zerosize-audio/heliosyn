//! XMOD: modulation between all synths that run on this computer.
//!
//! [`Patched`] tells the others what there is to connect, and brings their signals to the voices.
//! [`Seat`] is the synth's place in the studio: it is saved with the project and has the page.
//!
//! Nothing here writes to the OS's memory or to the patch.

mod ports;

use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crossbeam_queue::ArrayQueue;
use heliosyn_core::HeliosynEngine;
use heliosyn_core::patchbay::{Offsets, Patchbay, Signals};
use heliosyn_core::voice::{NUM_VOICES, cv};
use nih_plug::params::persist::PersistentField;
use nih_plug::prelude::{Transport, nih_log};
use nih_plug_egui::egui::{Rect, Ui};
use zerosize_xmod::{
    Clock, Engine, Format, ModBlock, Modulate, Note, Panel, Ports, Studio, SynthInfo, Wait,
};
use zerosize_xmod_ui::Xmod;

pub use ports::{Dest, Source};

use crate::resampler::NATIVE_SAMPLE_RATE;

const INFO: SynthInfo = SynthInfo {
    name: "HELIOSYN",
    version: env!("CARGO_PKG_VERSION"),
};

/// The emulator with the signals that go to and come from other synths.
pub struct Patched {
    emulator: HeliosynEngine,
    /// What the others hear, by source.
    taps: Vec<Vec<f32>>,
    newest: Newest,
}

impl Deref for Patched {
    type Target = HeliosynEngine;

    fn deref(&self) -> &HeliosynEngine {
        &self.emulator
    }
}

impl DerefMut for Patched {
    fn deref_mut(&mut self) -> &mut HeliosynEngine {
        &mut self.emulator
    }
}

impl From<HeliosynEngine> for Patched {
    fn from(emulator: HeliosynEngine) -> Self {
        Self {
            emulator,
            taps: vec![Vec::new(); Source::ALL.len()],
            newest: Newest::default(),
        }
    }
}

/// Finds the voice whose envelopes and LFOs the others follow.
///
/// Only the OS knows which key a voice plays, and with the arpeggiator it plays keys that nobody
/// sent. So this goes by the envelopes' triggers.
#[derive(Default)]
struct Newest {
    voice: usize,
    triggers: [u32; NUM_VOICES],
    /// When each voice was triggered last.
    order: [u64; NUM_VOICES],
    count: u64,
}

impl Newest {
    fn follow(&mut self, voices: &[Signals; NUM_VOICES]) -> usize {
        for (v, signals) in voices.iter().enumerate() {
            if self.triggers[v] != signals.triggers {
                self.triggers[v] = signals.triggers;
                self.count += 1;
                self.order[v] = self.count;
                self.voice = v;
            }
        }
        // Once the newest note is over, an older one may still sound.
        if !voices[self.voice].sounds {
            let sounding = (0..NUM_VOICES).filter(|v| voices[*v].sounds);
            self.voice = sounding
                .max_by_key(|v| self.order[*v])
                .unwrap_or(self.voice);
        }
        self.voice
    }
}

/// The connections of one block.
struct Cables<'a> {
    offsets: [Option<&'a [f32]>; Dest::ALL.len()],
    any_offset: bool,
    wanted: [bool; Source::ALL.len()],
    any_wanted: bool,
    taps: &'a mut [Vec<f32>],
    newest: &'a mut Newest,
}

impl Patchbay for Cables<'_> {
    fn hears_pulses(&self) -> bool {
        self.wanted[Source::Vco1Pulse.index()] || self.wanted[Source::Vco2Pulse.index()]
    }

    fn offsets(&mut self, frame: usize) -> Offsets {
        let mut sum = Offsets::NONE;
        if self.any_offset {
            for (dest, offsets) in Dest::ALL.iter().zip(self.offsets) {
                if let Some(offsets) = offsets {
                    plug(*dest, f64::from(offsets[frame]), &mut sum);
                }
            }
        }
        sum
    }

    #[allow(clippy::cast_possible_truncation)]
    fn hear(&mut self, frame: usize, voices: impl Fn(usize) -> Signals) {
        if !self.any_wanted {
            return;
        }
        let voices: [Signals; NUM_VOICES] = std::array::from_fn(voices);
        let newest = &voices[self.newest.follow(&voices)];
        let sum = |signal: fn(&Signals) -> f64| -> f64 {
            voices.iter().filter(|v| v.sounds).map(signal).sum()
        };
        for ((source, tap), wanted) in Source::ALL.iter().zip(&mut *self.taps).zip(self.wanted) {
            if !wanted {
                continue;
            }
            tap[frame] = match source {
                Source::Lfo1 => newest.lfo[0],
                Source::Lfo2 => newest.lfo[1],
                Source::Env1 => newest.env[0],
                Source::Env2 => newest.env[1],
                Source::Key1 => newest.key[0],
                Source::Key2 => newest.key[1],
                Source::Vco1Saw => sum(|v| v.vco_saw[0]),
                Source::Vco1Pulse => sum(|v| v.vco_pulse[0]),
                Source::Vco2Saw => sum(|v| v.vco_saw[1]),
                Source::Vco2Pulse => sum(|v| v.vco_pulse[1]),
                Source::Rco1 => sum(|v| v.rco[0]),
                Source::Rco2 => sum(|v| v.rco[1]),
                Source::Noise => sum(|v| v.noise),
            } as f32;
        }
    }
}

/// Adds the offset of a destination where the emulator takes it.
fn plug(dest: Dest, x: f64, to: &mut Offsets) {
    let socket = match dest {
        Dest::Cutoff => &mut to.cutoff,
        Dest::Resonance => &mut to.cv[cv::RESON],
        Dest::Vco1Pitch => &mut to.pitch[0],
        Dest::Vco2Pitch => &mut to.pitch[1],
        Dest::Vco1Pw => &mut to.cv[cv::VC1PW],
        Dest::Vco2Pw => &mut to.cv[cv::VC2PW],
        Dest::FilterIn => &mut to.filter_in,
        Dest::Vca => &mut to.vca,
        Dest::ExtIn => &mut to.ext_in,
        Dest::FilterEnvAmt => &mut to.cv[cv::FEAMT],
        Dest::FilterKeytrack => &mut to.cv[cv::KYTRC],
        Dest::Pole1 => &mut to.cv[cv::POLE1],
        Dest::Pole2 => &mut to.cv[cv::POLE2],
        Dest::Pole3 => &mut to.cv[cv::POLE3],
        Dest::Pole4 => &mut to.cv[cv::POLE4],
        Dest::Vco1Level => &mut to.cv[cv::VC1LV],
        Dest::Vco2Level => &mut to.cv[cv::VC2LV],
        Dest::Rco1Level => &mut to.cv[cv::RC1LV],
        Dest::Rco2Level => &mut to.cv[cv::RC2LV],
        Dest::NoiseLevel => &mut to.cv[cv::NOILV],
        Dest::Env1Attack => &mut to.cv[cv::E1ATT],
        Dest::Env1Decay => &mut to.cv[cv::E1DEC],
        Dest::Env1Sustain => &mut to.cv[cv::E1SUS],
        Dest::Env1Release => &mut to.cv[cv::E1REL],
        Dest::Env2Attack => &mut to.cv[cv::E2ATT],
        Dest::Env2Decay => &mut to.cv[cv::E2DEC],
        Dest::Env2Sustain => &mut to.cv[cv::E2SUS],
        Dest::Env2Release => &mut to.cv[cv::E2REL],
        Dest::VcaEnvAmt => &mut to.cv[cv::VEAMT],
        Dest::Lfo1Speed => &mut to.lfo_speed[0],
        Dest::Lfo2Speed => &mut to.lfo_speed[1],
        Dest::Lfo1Delay => &mut to.lfo_delay[0],
        Dest::Lfo2Delay => &mut to.lfo_delay[1],
        Dest::R1Amt => &mut to.cv[cv::R1AMT],
        Dest::R2Amt => &mut to.cv[cv::R2AMT],
        Dest::R3Amt => &mut to.cv[cv::R3AMT],
        Dest::R4Amt => &mut to.cv[cv::R4AMT],
        Dest::Pan => &mut to.pan,
        Dest::MasterVol => &mut to.master,
        // Not shared, so no route ever ends here. The conformance test finds a shared one without a socket.
        _ => return,
    };
    *socket += match dest {
        // semitones
        Dest::Vco1Pitch | Dest::Vco2Pitch => x / 12.0,
        _ => x,
    };
}

impl Modulate for Patched {
    type Source = Source;
    type Dest = Dest;

    fn source(source: Source) -> zerosize_xmod::Share<zerosize_xmod::SourceInfo> {
        ports::source(source)
    }

    fn dest(dest: Dest) -> zerosize_xmod::Share<zerosize_xmod::DestInfo> {
        ports::dest(dest)
    }

    fn inventory(&self) -> Vec<String> {
        ports::inventory()
    }

    fn render(&mut self, block: &mut ModBlock<'_, Self>, [left, right]: [&mut [f32]; 2]) {
        let frames = block.frames();
        for tap in &mut self.taps {
            // Allocates for the first block only.
            tap.resize(frames.max(tap.len()), 0.0);
        }
        let offsets = std::array::from_fn(|i| block.audio(Dest::ALL[i], None));
        let wanted = std::array::from_fn(|i| block.wanted(Source::ALL[i]));
        let mut cables = Cables {
            offsets,
            any_offset: offsets.iter().any(Option::is_some),
            wanted,
            any_wanted: wanted.contains(&true),
            taps: &mut self.taps,
            newest: &mut self.newest,
        };
        self.emulator.render_patched(left, right, &mut cables);
        for ((source, tap), wanted) in Source::ALL.iter().zip(&self.taps).zip(wanted) {
            if wanted {
                // The voices are already one signal, so there is no voice to name.
                block.tap(*source, None, 0, &tap[..frames]);
            }
        }
    }
}

/// Where the song is at one moment of the synth's input, and the macros.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moment {
    /// The native frame that the synth renders for it.
    pub frame: u64,
    /// Song position in host frames.
    song: f64,
    playing: bool,
    tempo: f64,
    macros: [f32; 4],
    /// The host bounces: then it waits for everybody.
    offline: bool,
}

impl Default for Moment {
    fn default() -> Self {
        Self {
            frame: 0,
            song: 0.0,
            playing: false,
            tempo: 120.0,
            macros: [0.0; 4],
            offline: false,
        }
    }
}

impl Moment {
    /// `frame` is what the synth renders for the start of this buffer.
    #[allow(clippy::cast_precision_loss)]
    #[must_use]
    pub fn new(frame: u64, transport: &Transport, macros: [f32; 4], offline: bool) -> Self {
        let song = transport.pos_samples().filter(|_| transport.playing);
        Self {
            frame,
            song: song.unwrap_or(0) as f64,
            playing: song.is_some(),
            tempo: transport.tempo.unwrap_or(120.0),
            macros,
            offline,
        }
    }

    /// The clock at native frame `frame`, which may be before the moment.
    #[allow(clippy::cast_precision_loss)]
    fn clock(&self, frame: u64, host_rate: f64) -> Clock {
        let since = frame as f64 - self.frame as f64;
        let passed = since * host_rate / NATIVE_SAMPLE_RATE;
        Clock {
            song: self.song + if self.playing { passed } else { 0.0 },
            playing: self.playing,
            tempo: self.tempo,
        }
    }
}

/// What the worker needs to take part. It comes from the thread that prepares the plugin.
pub enum Wiring {
    Join(Box<Engine<Patched>>),
    Format(Format),
}

/// Renders for the worker, connected once there is something to connect to.
#[derive(Default)]
pub struct Renderer {
    engine: Option<Box<Engine<Patched>>>,
    format: Option<Format>,
    pub moment: Moment,
    notes: Vec<Note>,
}

impl Renderer {
    /// Takes over what the plugin has set up since.
    pub fn follow(&mut self, seat: &Seat) {
        while let Some(wiring) = seat.0.wiring.pop() {
            match wiring {
                Wiring::Join(engine) => self.engine = Some(engine),
                Wiring::Format(format) => self.format = Some(format),
            }
            if let (Some(engine), Some(format)) = (&mut self.engine, self.format) {
                engine.prepare(format);
            }
        }
    }

    /// Notes a key for the next block.
    pub fn midi(&mut self, [status, key, velocity]: [u8; 3]) {
        let (channel, key) = (status & 0x0F, key & 0x7F);
        match (status & 0xF0, velocity) {
            (0x90, 1..) => self.notes.push(Note::On {
                frame: 0,
                key,
                channel,
                velocity: f32::from(velocity) / 127.0,
            }),
            (0x80 | 0x90, _) => self.notes.push(Note::Off {
                frame: 0,
                key,
                channel,
            }),
            // All notes off
            (0xB0, _) if key == 123 => {
                let keys = 0..128;
                self.notes.extend(keys.map(|key| Note::Off {
                    frame: 0,
                    key,
                    channel,
                }));
            }
            _ => {}
        }
    }

    /// Renders the block that starts at native frame `frame`.
    pub fn render(&mut self, synth: &mut Patched, frame: u64, [left, right]: [&mut [f32]; 2]) {
        if let (Some(engine), Some(format)) = (&mut self.engine, self.format) {
            let clock = self.moment.clock(frame, format.host_rate);
            engine.set_offline(self.moment.offline);
            engine.render(synth, clock, &self.notes, self.moment.macros, [left, right]);
        } else {
            synth.render_stereo(left, right);
        }
        self.notes.clear();
    }
}

/// The synth's place in the studio. It has none until the host prepares the plugin, so that a host
/// that only looks for plugins starts nothing.
#[derive(Clone, Default)]
pub struct Seat(Arc<Inner>);

struct Inner {
    /// For the worker.
    wiring: ArrayQueue<Wiring>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The page, with the panel behind it.
    joined: Option<(Panel, Xmod)>,
    /// What the project says, until the synth takes its place.
    loaded: Option<String>,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            wiring: ArrayQueue::new(32),
            state: Mutex::default(),
        }
    }
}

impl Seat {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes the synth's place in the studio, or goes back to the one that a project remembers. Both may
    /// come after the host has started the plugin, or never.
    ///
    /// Returns how long the plugin has to delay its input, so that its routes arrive on time.
    pub fn prepare(&self, studio: impl FnOnce() -> Studio, format: Format) -> Wait {
        let mut state = self.state();
        let loaded = state.loaded.take();
        let stays = state
            .joined
            .as_ref()
            .is_some_and(|(panel, _)| loaded.as_ref().is_none_or(|saved| panel.restore(saved)));
        if !stays {
            // The old one leaves first: its id may be the one that the project remembers.
            state.joined = None;
            let (engine, panel) = studio().join::<Patched>(&INFO, loaded.as_deref());
            if let Some(problem) = panel.problem() {
                nih_log!("XMOD: {problem}");
            }
            state.joined = Some((panel.clone(), Xmod::new(panel)));
            self.0.wiring.force_push(Wiring::Join(Box::new(engine)));
        }
        self.0.wiring.force_push(Wiring::Format(format));
        let panel = state.joined.as_ref().map(|(panel, _)| panel);
        panel.map(|panel| panel.wait(&format)).unwrap_or_default()
    }

    /// The panel, once the synth has its place.
    #[must_use]
    pub fn panel(&self) -> Option<Panel> {
        self.state().joined.as_ref().map(|(panel, _)| panel.clone())
    }

    /// Draws the page. Returns whether there is one.
    pub fn show(&self, ui: &mut Ui, rect: Rect) -> bool {
        let mut state = self.state();
        let Some((_, page)) = &mut state.joined else {
            return false;
        };
        page.show(ui, rect);
        true
    }

    /// The page's readouts, for the header.
    pub fn readouts(&self, ui: &mut Ui) {
        if let Some((_, page)) = &self.state().joined {
            page.readouts(ui);
        }
    }

    /// The page's buttons, for the header.
    pub fn tools(&self, ui: &mut Ui) {
        if let Some((_, page)) = &self.state().joined {
            page.tools(ui);
        }
    }
}

/// The host saves the synth's id, name and routes with the project.
impl PersistentField<'_, String> for Seat {
    fn set(&self, saved: String) {
        self.state().loaded = Some(saved);
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&String) -> R,
    {
        let state = self.state();
        // A state that the synth has not taken over yet is newer than what the synth has.
        let joined = || state.joined.as_ref().map(|(panel, _)| panel.save());
        f(&state.loaded.clone().or_else(joined).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests;
