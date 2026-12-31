//! The one place that knows what RANDOM changes: the list of settings, how to read them from a
//! Single and how to write them back. `igfx/param_manifest.json`, which the training reads, is
//! generated from it, so the network and the plugin can't disagree about the order.
//!
//! Values are what the editor's knobs show. What RANDOM leaves alone is in [`LEFT_ALONE`].

use crate::engine::extract_ccs_from_words;
use crate::params::{NUM_CC_PARAMS, PersistedPatch};
use zerosize_randomize::{IgfxCategory, NeutralParam, OctaveParam};

/// Where a setting is kept.
#[derive(Clone, Copy)]
enum At {
    /// A knob with a MIDI controller of its own, by its place in `PARAM_CC`.
    Knob(usize),
    /// The amount of a routing.
    Amount(usize),
    Switch(fn(&mut PersistedPatch) -> &mut bool),
    Byte(fn(&mut PersistedPatch) -> &mut u8),
    Signed(fn(&mut PersistedPatch) -> &mut i8),
    /// How far an RCO runs on through the waves, as the number of low bits that count: 0 is one
    /// wave, 3 is eight. Masks with gaps are left to the RCO page.
    Run(fn(&mut PersistedPatch) -> &mut u8),
    /// The second source of a routing, by the routing.
    Source2(usize),
}

pub struct Param {
    pub id: &'static str,
    kind: Kind,
    pub min: i16,
    pub max: i16,
    pub default: i16,
    /// Index into [`IGFX_SCOPES`].
    pub scope: u8,
    at: At,
}

#[derive(Clone, Copy)]
enum Kind {
    /// Choices without an order.
    Enum,
    Integer,
    Switch,
}

const fn knob(id: &'static str, scope: u8, index: usize, default: i16) -> Param {
    number(id, scope, 0, 127, default, At::Knob(index))
}

const fn number(id: &'static str, scope: u8, min: i16, max: i16, default: i16, at: At) -> Param {
    Param {
        id,
        kind: Kind::Integer,
        min,
        max,
        default,
        scope,
        at,
    }
}

const fn choice(
    id: &'static str,
    scope: u8,
    max: i16,
    default: i16,
    field: fn(&mut PersistedPatch) -> &mut u8,
) -> Param {
    Param {
        id,
        kind: Kind::Enum,
        min: 0,
        max,
        default,
        scope,
        at: At::Byte(field),
    }
}

const fn source2(id: &'static str, routing: usize) -> Param {
    Param {
        id,
        kind: Kind::Enum,
        min: 0,
        max: 8,
        default: 0,
        scope: ROUTING,
        at: At::Source2(routing),
    }
}

const fn switch(
    id: &'static str,
    scope: u8,
    default: i16,
    field: fn(&mut PersistedPatch) -> &mut bool,
) -> Param {
    Param {
        id,
        kind: Kind::Switch,
        min: 0,
        max: 1,
        default,
        scope,
        at: At::Switch(field),
    }
}

const VCO: u8 = 1;
const RCO: u8 = 2;
const FILTER: u8 = 3;
const ENV_LFO: u8 = 4;
const ROUTING: u8 = 5;

/// The routings' `to` ends before VCA AM, which can leave a sound ringing with no key held.
///
/// The order is part of the model: change anything here and it has to be trained again.
#[rustfmt::skip]
pub const PARAMS: &[Param] = &[
    number("vco1.octave", VCO, 0, 4, 1, At::Byte(|p| &mut p.vco1_octave)),
    number("vco2.octave", VCO, 0, 4, 1, At::Byte(|p| &mut p.vco2_octave)),
    number("vco2.tune", VCO, 0, 15, 0, At::Knob(VCO2_TUNE)),
    knob("vco2.detune", VCO, 17, 6),
    switch("vco1.pulse", VCO, 0, |p| &mut p.vco1_pulse),
    switch("vco2.pulse", VCO, 0, |p| &mut p.vco2_pulse),
    knob("vco1.width", VCO, 14, 58),
    knob("vco2.width", VCO, 15, 58),
    switch("vco2.sync", VCO, 0, |p| &mut p.vco2_sync),
    switch("vco1.restart", VCO, 0, |p| &mut p.vco1_restart),
    knob("vco1.level", VCO, 8, 100),
    knob("vco2.level", VCO, 9, 100),
    knob("noise.level", VCO, 12, 0),
    switch("noise.pink", VCO, 1, |p| &mut p.noise_pink),

    choice("rco.bank", RCO, 7, 0, |p| &mut p.rco_bank),
    number("rco1.wave", RCO, 0, 251, 2, At::Byte(|p| &mut p.deep.rco1_wave_full)),
    number("rco2.wave", RCO, 0, 251, 2, At::Byte(|p| &mut p.deep.rco2_wave_full)),
    number("rco1.octave", RCO, 0, 2, 1, At::Byte(|p| &mut p.deep.rco1_octave)),
    number("rco2.octave", RCO, 0, 2, 1, At::Byte(|p| &mut p.deep.rco2_octave)),
    number("rco1.fine", RCO, -128, 127, 0, At::Signed(|p| &mut p.deep.rco1_fine)),
    number("rco2.fine", RCO, -128, 127, 1, At::Signed(|p| &mut p.deep.rco2_fine)),
    knob("rco1.level", RCO, 10, 80),
    knob("rco2.level", RCO, 11, 80),
    number("rco1.loop", RCO, 0, 8, 0, At::Run(|p| &mut p.deep.rco1_loop_range)),
    number("rco2.loop", RCO, 0, 8, 0, At::Run(|p| &mut p.deep.rco2_loop_range)),
    number("rco.loop_start", RCO, 0, 251, 0, At::Byte(|p| &mut p.deep.rco_loop_start)),
    number("rco.sample_start", RCO, 0, 251, 0, At::Byte(|p| &mut p.deep.rco_sample_start)),
    number("rco.fm", RCO, 0, 250, 0, At::Byte(|p| &mut p.deep.rco_fm)),
    number("rco.fine_loop", RCO, 0, 255, 0, At::Byte(|p| &mut p.deep.rco_fine_loop)),

    knob("filter.cutoff", FILTER, 0, 72),
    knob("filter.resonance", FILTER, 1, 10),
    knob("filter.env", FILTER, 3, 40),
    switch("env1.invert", FILTER, 0, |p| &mut p.env1_invert),
    knob("filter.track", FILTER, 25, 64),
    knob("pole1.offset", FILTER, 21, 0),
    knob("pole2.offset", FILTER, 22, 0),
    knob("pole3.offset", FILTER, 23, 0),
    knob("pole4.offset", FILTER, 24, 0),
    switch("pole1.lowpass", FILTER, 1, |p| &mut p.pole_lp[0]),
    switch("pole2.lowpass", FILTER, 1, |p| &mut p.pole_lp[1]),
    switch("pole3.lowpass", FILTER, 1, |p| &mut p.pole_lp[2]),
    switch("pole4.lowpass", FILTER, 1, |p| &mut p.pole_lp[3]),
    switch("filter.four_poles", FILTER, 1, |p| &mut p.filter_4pole),

    knob("env1.attack", ENV_LFO, 4, 0),
    knob("env1.decay", ENV_LFO, 5, 64),
    knob("env1.sustain", ENV_LFO, 26, 64),
    knob("env1.release", ENV_LFO, 27, 50),
    knob("env2.attack", ENV_LFO, 28, 0),
    knob("env2.decay", ENV_LFO, 29, 80),
    knob("env2.sustain", ENV_LFO, 30, 110),
    knob("env2.release", ENV_LFO, 6, 50),
    knob("vca.env", ENV_LFO, 31, 127),
    choice("lfo1.wave", ENV_LFO, 4, 2, |p| &mut p.lfo1_wave),
    choice("lfo2.wave", ENV_LFO, 4, 2, |p| &mut p.lfo2_wave),
    switch("lfo1.key", ENV_LFO, 0, |p| &mut p.lfo1_sync),
    switch("lfo2.key", ENV_LFO, 0, |p| &mut p.lfo2_sync),
    switch("lfo1.fast", ENV_LFO, 1, |p| &mut p.deep.lfo1_fast),
    switch("lfo2.fast", ENV_LFO, 1, |p| &mut p.deep.lfo2_fast),
    knob("lfo1.speed", ENV_LFO, 32, 50),
    knob("lfo2.speed", ENV_LFO, 34, 50),
    knob("lfo1.delay", ENV_LFO, 33, 0),
    knob("lfo2.delay", ENV_LFO, 35, 0),

    choice("route1.source1", ROUTING, 8, 0, |p| &mut p.routing_slots[0][0]),
    source2("route1.source2", 0),
    choice("route1.by", ROUTING, 8, 0, |p| &mut p.routing_slots[0][2]),
    choice("route1.to", ROUTING, 7, 0, |p| &mut p.routing_slots[0][3]),
    number("route1.amount", ROUTING, 0, 127, 50, At::Amount(0)),
    choice("route2.source1", ROUTING, 8, 0, |p| &mut p.routing_slots[1][0]),
    source2("route2.source2", 1),
    choice("route2.by", ROUTING, 8, 0, |p| &mut p.routing_slots[1][2]),
    choice("route2.to", ROUTING, 7, 0, |p| &mut p.routing_slots[1][3]),
    number("route2.amount", ROUTING, 0, 127, 50, At::Amount(1)),
    choice("route3.source1", ROUTING, 8, 0, |p| &mut p.routing_slots[2][0]),
    source2("route3.source2", 2),
    choice("route3.by", ROUTING, 8, 0, |p| &mut p.routing_slots[2][2]),
    choice("route3.to", ROUTING, 7, 0, |p| &mut p.routing_slots[2][3]),
    number("route3.amount", ROUTING, 0, 127, 50, At::Amount(2)),
    choice("route4.source1", ROUTING, 8, 0, |p| &mut p.routing_slots[3][0]),
    source2("route4.source2", 3),
    choice("route4.by", ROUTING, 8, 0, |p| &mut p.routing_slots[3][2]),
    choice("route4.to", ROUTING, 7, 0, |p| &mut p.routing_slots[3][3]),
    number("route4.amount", ROUTING, 0, 127, 50, At::Amount(3)),
];

/// The settings that RANDOM never invents, for the manifest. [`start_afresh`] puts some at rest.
const LEFT_ALONE: &[&str] = &[
    "master.volume",
    "ext_in.level",
    "output",
    "pan",
    "key.mode",
    "glide",
    "filter.morph",
    "lfo.clock",
    "velocity.matrix",
    "controller.matrix",
    "arpeggiator",
    "saturation",
];

/// `PARAM_CC` index of VCO 2's tune. Its knob has 8 steps for every semitone.
const VCO2_TUNE: usize = 16;
/// The external input as a routing's second source. It is silent here, so RANDOM writes OFF.
const EXT_IN: u8 = 7;

/// A Single as the editor shows it.
struct Fields {
    patch: PersistedPatch,
    knobs: [i32; NUM_CC_PARAMS],
    extra: [i32; 5],
}

impl Fields {
    fn of(words: &[u16; 64]) -> Self {
        let mut patch = PersistedPatch::default();
        patch.unpack_from_words(words);
        let (knobs, extra) = extract_ccs_from_words(words);
        Self {
            patch,
            knobs,
            extra,
        }
    }

    fn get(&mut self, at: At) -> i32 {
        match at {
            At::Knob(VCO2_TUNE) => self.knobs[VCO2_TUNE] >> 3,
            At::Knob(i) => self.knobs[i],
            At::Amount(i) => self.extra[i],
            At::Switch(field) => i32::from(*field(&mut self.patch)),
            At::Byte(field) => i32::from(*field(&mut self.patch)),
            At::Signed(field) => i32::from(*field(&mut self.patch)),
            At::Source2(i) => i32::from(self.patch.routing_slots[i][1]),
            At::Run(field) => (u8::BITS - field(&mut self.patch).leading_zeros()).cast_signed(),
        }
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn set(&mut self, at: At, value: i32) {
        match at {
            At::Knob(VCO2_TUNE) => self.knobs[VCO2_TUNE] = value << 3,
            At::Knob(i) => self.knobs[i] = value,
            At::Amount(i) => self.extra[i] = value,
            At::Switch(field) => *field(&mut self.patch) = value != 0,
            At::Byte(field) => *field(&mut self.patch) = value as u8,
            At::Signed(field) => *field(&mut self.patch) = value as i8,
            At::Source2(i) => {
                let source = value as u8;
                self.patch.routing_slots[i][1] = if source == EXT_IN { 0 } else { source };
            }
            At::Run(field) => *field(&mut self.patch) = ((1_u16 << value) - 1) as u8,
        }
    }

    fn pack(mut self) -> [u16; 64] {
        // The hardware has one waveform or the other.
        self.patch.vco1_saw = !self.patch.vco1_pulse;
        self.patch.vco2_saw = !self.patch.vco2_pulse;
        self.patch.pack_words(&self.knobs, &self.extra)
    }
}

/// The settings of the Single `words`, in list order.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn extract_igfx_params(words: &[u16; 64]) -> Vec<f32> {
    let mut fields = Fields::of(words);
    PARAMS.iter().map(|p| fields.get(p.at) as f32).collect()
}

/// Writes them back, only those of `scope` unless it's 0.
///
/// # Panics
/// If there isn't a value for every setting.
#[allow(clippy::cast_possible_truncation)]
pub fn apply_igfx_params_scoped(words: &mut [u16; 64], values: &[f32], scope: u8) {
    assert_eq!(values.len(), PARAMS.len(), "a value for every setting");
    let mut fields = Fields::of(words);
    for (p, &value) in PARAMS.iter().zip(values) {
        if scope == 0 || p.scope == scope {
            let limit = |v: i32| v.clamp(i32::from(p.min), i32::from(p.max));
            let value = limit(value.round() as i32);
            // What didn't change stays as it was, also where the list can't express it.
            if limit(fields.get(p.at)) != value {
                fields.set(p.at, value);
            }
        }
    }
    *words = fields.pack();
}

/// Puts at rest what the last patch would otherwise add to a whole new sound: glide, velocity
/// modulation, clocked LFOs and, but for a bass or a lead, a key mode that plays one note at a time.
pub fn start_afresh(words: &mut [u16; 64], category: IgfxCategory) {
    let mut fields = Fields::of(words);
    fields.patch.glide_on = false;
    fields.patch.deep.lfo1_clk_sync = false;
    fields.patch.deep.lfo2_clk_sync = false;
    for slot in &mut fields.patch.deep.vel_matrix {
        slot.amount = 0;
    }
    if !matches!(category, IgfxCategory::Bass | IgfxCategory::Lead) {
        fields.patch.deep.key_mode = 0;
    }
    *words = fields.pack();
}

/// Whether a new sound of `scope` has a new filter.
#[must_use]
pub const fn scope_has_filter(scope: u8) -> bool {
    scope == 0 || scope == FILTER
}

/// `igfx/param_manifest.json`.
///
/// # Panics
/// Never: it is plain data.
#[must_use]
pub fn manifest_json() -> String {
    let params: Vec<_> = PARAMS
        .iter()
        .map(|p| {
            let kind = match p.kind {
                Kind::Enum => "enum",
                Kind::Integer => "integer",
                Kind::Switch => "switch",
            };
            serde_json::json!({"id": p.id, "name": p.id, "kind": kind, "min": p.min, "max": p.max,
                "default": p.default, "scope": IGFX_SCOPES[usize::from(p.scope)], "randomize": true})
        })
        .chain(LEFT_ALONE.iter().map(|id| {
            serde_json::json!({"id": id, "name": id, "kind": "continuous", "min": 0, "max": 1,
                "default": 0, "scope": "ALL", "randomize": false})
        }))
        .collect();
    serde_json::to_string_pretty(&serde_json::json!({"synth": "heliosyn",
        "plugin_crate": "heliosyn_plugin", "polyphony": 8, "sample_rate": 48_000,
        "requires_byo_firmware": true, "scopes": IGFX_SCOPES, "params": params}))
    .expect("plain data")
}

// ---- Printed by `randomizer install` ---------------------------------------------------------
// From `randomizer install`; the model and these belong together.
pub const IGFX_PARAM_COUNT: usize = 82;
pub const IGFX_SCHEMA_HASH: u64 = 0x031F_8B9A_B696_B7FE;
pub const IGFX_SCOPES: [&str; 6] = ["ALL", "VCO", "RCO", "FILTER", "ENV/LFO", "ROUTING"];
pub const IGFX_SLOTS: usize = 128;
pub const IGFX_RACKS: usize = 1;
pub const OCTAVE_PARAMS: &[OctaveParam] = &[
    OctaveParam {
        index: 2,
        center: 0.0,
        step: 12.0,
        categories: &[0, 1, 2, 3, 4, 6, 7],
    }, // vco2.tune
];
pub const NEUTRAL_PARAMS: &[NeutralParam] = &[
    NeutralParam {
        index: 3,
        value: 16.0,
        within: 16.0,
        categories: &[0, 1, 2, 3, 4, 6, 7],
    }, // vco2.detune
    NeutralParam {
        index: 19,
        value: 0.0,
        within: 2.0,
        categories: &[0, 1, 2, 3, 4, 6, 7],
    }, // rco1.fine
    NeutralParam {
        index: 20,
        value: 0.0,
        within: 2.0,
        categories: &[0, 1, 2, 3, 4, 6, 7],
    }, // rco2.fine
    NeutralParam {
        index: 65,
        value: 5.0,
        within: 2.0,
        categories: &[0, 1, 2, 3, 4, 6, 7],
    }, // route1.to
    NeutralParam {
        index: 70,
        value: 5.0,
        within: 2.0,
        categories: &[0, 1, 2, 3, 4, 6, 7],
    }, // route2.to
    NeutralParam {
        index: 75,
        value: 5.0,
        within: 2.0,
        categories: &[0, 1, 2, 3, 4, 6, 7],
    }, // route3.to
    NeutralParam {
        index: 81,
        value: 12.0,
        within: 12.0,
        categories: &[0, 1, 2, 3, 4, 6, 7],
    }, // route4.amount
    NeutralParam {
        index: 50,
        value: 71.0,
        within: 9.0,
        categories: &[2, 7],
    }, // env2.release
    NeutralParam {
        index: 62,
        value: 3.5,
        within: 3.5,
        categories: &[6],
    }, // route1.source1
    NeutralParam {
        index: 63,
        value: 3.5,
        within: 3.5,
        categories: &[6],
    }, // route1.source2
    NeutralParam {
        index: 67,
        value: 3.5,
        within: 3.5,
        categories: &[6],
    }, // route2.source1
    NeutralParam {
        index: 68,
        value: 3.5,
        within: 3.5,
        categories: &[6],
    }, // route2.source2
    NeutralParam {
        index: 72,
        value: 3.5,
        within: 3.5,
        categories: &[6],
    }, // route3.source1
    NeutralParam {
        index: 73,
        value: 3.5,
        within: 3.5,
        categories: &[6],
    }, // route3.source2
    NeutralParam {
        index: 77,
        value: 3.5,
        within: 3.5,
        categories: &[6],
    }, // route4.source1
    NeutralParam {
        index: 78,
        value: 3.5,
        within: 3.5,
        categories: &[6],
    }, // route4.source2
    NeutralParam {
        index: 64,
        value: 3.0,
        within: 3.0,
        categories: &[6],
    }, // route1.by
    NeutralParam {
        index: 69,
        value: 3.0,
        within: 3.0,
        categories: &[6],
    }, // route2.by
    NeutralParam {
        index: 74,
        value: 3.0,
        within: 3.0,
        categories: &[6],
    }, // route3.by
    NeutralParam {
        index: 79,
        value: 3.0,
        within: 3.0,
        categories: &[6],
    }, // route4.by
];
