//! What can be plugged into the synth from outside, and what can be heard of it there.
//!
//! The hardware has no such sockets, apart from Ext In. Signals from here are added behind the OS and its
//! voltages, so the OS and the patch never see them.

use crate::voice::{AnalogVoice, NUM_VOICES};

/// Signals added to the synth for one host sample, in every voice. All are zero at rest.
#[derive(Clone, Copy, Debug)]
pub struct Offsets {
    /// Pitch of VCO 1 and 2 (octaves).
    pub pitch: [f64; 2],
    /// Voltages of the CV multiplexer, by channel ([`crate::voice::cv`]), each on a range of 0 to 1.
    /// The four pitch channels are ignored: use [`Self::pitch`]. So is the cutoff: use
    /// [`Self::cutoff`].
    pub cv: [f64; 32],
    /// Filter cutoff (octaves).
    pub cutoff: f64,
    /// Sound for the filter's input. A level of 1 is as loud as an RCO.
    pub filter_in: f64,
    /// Gain of the VCA. It cannot open a card that rests.
    pub vca: f64,
    /// The panel's `EXT IN` source.
    pub ext_in: f64,
    /// Speed of LFO 1 and 2 (octaves).
    pub lfo_speed: [f64; 2],
    /// Delay knobs of LFO 1 and 2, on a range of 0 to 1. Read when a key triggers the LFO.
    pub lfo_delay: [f64; 2],
    /// Position in the stereo image; 1 is all the way across.
    pub pan: f64,
    /// Master volume; 1 is the whole range of the knob.
    pub master: f64,
}

impl Offsets {
    pub const NONE: Self = Self {
        pitch: [0.0; 2],
        cv: [0.0; 32],
        cutoff: 0.0,
        filter_in: 0.0,
        vca: 0.0,
        ext_in: 0.0,
        lfo_speed: [0.0; 2],
        lfo_delay: [0.0; 2],
        pan: 0.0,
        master: 0.0,
    };
}

impl Default for Offsets {
    fn default() -> Self {
        Self::NONE
    }
}

/// The signals of a voice card and its share of the digital side, at the end of a host sample.
#[derive(Clone, Copy, Debug)]
pub struct Signals {
    /// Whether the card ran. If it did not, its oscillators and noise stand still.
    pub sounds: bool,
    /// Key triggers since the synth started.
    pub triggers: u32,
    pub vco_saw: [f64; 2],
    /// Only if [`Patchbay::hears_pulses`].
    pub vco_pulse: [f64; 2],
    pub rco: [f64; 2],
    pub noise: f64,
    /// Envelope 1, whatever its polarity switch says, and Envelope 2: 0 to 1.
    pub env: [f64; 2],
    pub lfo: [f64; 2],
    /// Key voltages of VCO 1 and 2 with glide and bend: 0 to 1.
    pub key: [f64; 2],
}

/// Something that is plugged in while the synth renders.
pub trait Patchbay {
    /// Whether anybody listens to the VCOs' pulses, which are only computed on demand.
    fn hears_pulses(&self) -> bool {
        false
    }

    /// What to add to sample `frame` of the block.
    fn offsets(&mut self, _frame: usize) -> Offsets {
        Offsets::NONE
    }

    /// Hears sample `frame` of the block.
    fn hear(&mut self, _frame: usize, _voices: impl Fn(usize) -> Signals) {}
}

/// Nothing is plugged in.
impl Patchbay for () {}

/// Tells the cards whether their pulses are heard from outside.
pub(crate) fn sense_pulses(cards: &mut [AnalogVoice; NUM_VOICES], heard: bool) {
    for card in cards {
        card.set_pulse_heard(heard);
    }
}
