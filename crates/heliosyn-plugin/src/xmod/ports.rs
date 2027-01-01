//! Everything that the synth shares, and why it does not share the rest.
//!
//! Projects store the ids, so they never change. `ids.txt` lists them.

use nice_plug::prelude::Params;
use serde_json::Value;
use zerosize_xmod::{DestInfo, Fold, PortId, Rate, Scope, Share, SourceInfo, Unit, ports};

use crate::params::{HeliosynParams, PersistedPatch};
use crate::patch_model::Arpeggiator;

ports! {
    /// What the others hear. The page offers the first one first.
    pub enum Source {
        Lfo1, Lfo2, Env1, Env2, Key1, Key2,
        Vco1Saw, Vco1Pulse, Vco2Saw, Vco2Pulse, Rco1, Rco2, Noise,
    }
}

ports! {
    /// What the others can move: first what is shared, then what is not.
    pub enum Dest {
        Cutoff, Resonance, FilterIn, FilterEnvAmt, FilterKeytrack, Pole1, Pole2, Pole3, Pole4,
        Vco1Pitch, Vco2Pitch, Vco1Pw, Vco2Pw, Vco1Level, Vco2Level, Rco1Level, Rco2Level, NoiseLevel,
        Vca, VcaEnvAmt,
        Env1Attack, Env1Decay, Env1Sustain, Env1Release, Env2Attack, Env2Decay, Env2Sustain, Env2Release,
        Lfo1Speed, Lfo2Speed, Lfo1Delay, Lfo2Delay,
        R1Amt, R2Amt, R3Amt, R4Amt, ExtIn,
        Pan, MasterVol,

        Morph, GlideIntensity, PanLfoRate, Vco2Tune, Vco2Detune, Rco1Wave, Rco2Wave, ExtInLevel,
        Macro1, Macro2, Macro3, Macro4,
        SatOn, SatMidSide, SatType, SatKnee,
        SatDrive, SatOdd, SatEven, SatKeepLows, SatMix, SatOutput,
        SatSideDrive, SatSideOdd, SatSideEven, SatSideKeepLows, SatSideMix, SatSideOutput,

        Vco1SawOn, Vco1PulseOn, Vco2SawOn, Vco2PulseOn, Vco2Sync, Env1Invert, Vco1Restart, NoisePink,
        Vco1Octave, Vco2Octave, PoleLp, Filter4Pole, Lfo1Wave, Lfo2Wave, Lfo1Sync, Lfo2Sync,
        GlideOn, RoutingSlots, KeyMode, GlideMode, ClkDiv, ArpDiv,
        Lfo1Fast, Lfo1ClkSync, Lfo2Fast, Lfo2ClkSync, PanStereo, OutputNo, VelMatrix, CtrlMatrix,
        MultiMode, Multi,
        RcoBank, Rco1Fine, Rco2Fine, Rco1Octave, Rco2Octave, RcoLoopStart, RcoSampleStart, RcoFm,
        RcoFineLoop, Rco1LoopRange, Rco2LoopRange, Rco1WaveFull, Rco2WaveFull,
        ArpOn, ArpLatch, ArpChord, ArpOctaves, ArpLength, ArpDirection, ArpScheme,
    }
}

pub(super) fn source(source: Source) -> Share<SourceInfo> {
    let slow = |id, group, name, bipolar| SourceInfo {
        id: PortId(id),
        group,
        name,
        rate: Rate::Control,
        scope: Scope::Voice,
        fold: Fold::Newest,
        glide_ms: 0.0,
        bipolar,
    };
    let audio = |id, group, name| SourceInfo {
        rate: Rate::Audio,
        fold: Fold::Sum,
        ..slow(id, group, name, true)
    };
    Share::Shared(match source {
        Source::Lfo1 => slow("lfo1", "LFO", "LFO 1", true),
        Source::Lfo2 => slow("lfo2", "LFO", "LFO 2", true),
        Source::Env1 => slow("env1", "ENV", "ENV 1", false),
        Source::Env2 => slow("env2", "ENV", "ENV 2", false),
        Source::Key1 => slow("key1", "KEY", "VCO 1 KEY", false),
        Source::Key2 => slow("key2", "KEY", "VCO 2 KEY", false),
        Source::Vco1Saw => audio("vco1_saw", "VCO", "VCO 1 SAW"),
        Source::Vco1Pulse => audio("vco1_pulse", "VCO", "VCO 1 PULSE"),
        Source::Vco2Saw => audio("vco2_saw", "VCO", "VCO 2 SAW"),
        Source::Vco2Pulse => audio("vco2_pulse", "VCO", "VCO 2 PULSE"),
        Source::Rco1 => audio("rco1", "RCO", "RCO 1"),
        Source::Rco2 => audio("rco2", "RCO", "RCO 2"),
        Source::Noise => audio("noise", "NOISE", "NOISE"),
    })
}

const OS: &str = "the OS works it out for each voice; every voltage that it moves is a port";
const SWITCH: &str = "a setting of the OS, which has no voltage to add to";
const WAVES: &str = "the OS and the wavetable processor's own code keep it";
const SATURATOR: &str =
    "the saturator runs behind the synth, on the host's thread, where no routes arrive";

#[allow(clippy::too_many_lines)]
pub(super) fn dest(dest: Dest) -> Share<DestInfo> {
    let knob = |id, group, name| {
        Share::Shared(DestInfo {
            id: PortId(id),
            group,
            name,
            rate: Rate::Audio,
            scope: Scope::Voice,
            unit: Unit::Normalized,
            max_depth: 1.0,
        })
    };
    let unit = |unit, max_depth, port: Share<DestInfo>| match port {
        Share::Shared(info) => Share::Shared(DestInfo {
            unit,
            max_depth,
            ..info
        }),
        other @ Share::NotShared { .. } => other,
    };
    let kept = |id, why| Share::NotShared {
        id: PortId(id),
        why,
    };
    let (octaves, semitones) = (Unit::Octaves, Unit::Semitones);
    match dest {
        Dest::Cutoff => unit(octaves, 10.0, knob("cutoff", "FILTER", "CUTOFF")),
        Dest::Resonance => knob("resonance", "FILTER", "RESONANCE"),
        Dest::FilterIn => unit(Unit::Sample, 4.0, knob("filter_in", "FILTER", "AUDIO IN")),
        Dest::FilterEnvAmt => knob("filter_env_amt", "FILTER", "ENV 1 AMOUNT"),
        Dest::FilterKeytrack => knob("filter_keytrack", "FILTER", "KEY TRACK"),
        Dest::Pole1 => knob("pole1", "FILTER", "POLE 1"),
        Dest::Pole2 => knob("pole2", "FILTER", "POLE 2"),
        Dest::Pole3 => knob("pole3", "FILTER", "POLE 3"),
        Dest::Pole4 => knob("pole4", "FILTER", "POLE 4"),
        Dest::Vco1Pitch => unit(semitones, 60.0, knob("vco1_pitch", "VCO", "VCO 1 PITCH")),
        Dest::Vco2Pitch => unit(semitones, 60.0, knob("vco2_pitch", "VCO", "VCO 2 PITCH")),
        Dest::Vco1Pw => knob("vco1_pw", "VCO", "VCO 1 WIDTH"),
        Dest::Vco2Pw => knob("vco2_pw", "VCO", "VCO 2 WIDTH"),
        Dest::Vco1Level => knob("vco1_level", "MIXER", "VCO 1"),
        Dest::Vco2Level => knob("vco2_level", "MIXER", "VCO 2"),
        Dest::Rco1Level => knob("rco1_level", "MIXER", "RCO 1"),
        Dest::Rco2Level => knob("rco2_level", "MIXER", "RCO 2"),
        Dest::NoiseLevel => knob("noise_level", "MIXER", "NOISE"),
        Dest::Vca => unit(Unit::Gain, 1.0, knob("vca", "VCA", "GAIN")),
        Dest::VcaEnvAmt => knob("vca_env_amt", "VCA", "ENV 2 AMOUNT"),
        Dest::Env1Attack => knob("env1_attack", "ENV 1", "ATTACK"),
        Dest::Env1Decay => knob("env1_decay", "ENV 1", "DECAY"),
        Dest::Env1Sustain => knob("env1_sustain", "ENV 1", "SUSTAIN"),
        Dest::Env1Release => knob("env1_release", "ENV 1", "RELEASE"),
        Dest::Env2Attack => knob("env2_attack", "ENV 2", "ATTACK"),
        Dest::Env2Decay => knob("env2_decay", "ENV 2", "DECAY"),
        Dest::Env2Sustain => knob("env2_sustain", "ENV 2", "SUSTAIN"),
        Dest::Env2Release => knob("env2_release", "ENV 2", "RELEASE"),
        Dest::Lfo1Speed => unit(octaves, 7.0, knob("lfo1_speed", "LFO", "LFO 1 SPEED")),
        Dest::Lfo2Speed => unit(octaves, 7.0, knob("lfo2_speed", "LFO", "LFO 2 SPEED")),
        // The ids are those of the host's parameters, which predate the discovery that these are delays.
        Dest::Lfo1Delay => knob("lfo1_depth", "LFO", "LFO 1 DELAY"),
        Dest::Lfo2Delay => knob("lfo2_depth", "LFO", "LFO 2 DELAY"),
        Dest::R1Amt => knob("r1_amt", "ROUTING", "AMOUNT 1"),
        Dest::R2Amt => knob("r2_amt", "ROUTING", "AMOUNT 2"),
        Dest::R3Amt => knob("r3_amt", "ROUTING", "AMOUNT 3"),
        Dest::R4Amt => knob("r4_amt", "ROUTING", "AMOUNT 4"),
        Dest::ExtIn => unit(Unit::Sample, 2.0, knob("ext_in", "ROUTING", "EXT IN")),
        Dest::Pan => knob("pan", "OUT", "PAN"),
        Dest::MasterVol => unit(Unit::Gain, 1.0, knob("master_vol", "OUT", "VOLUME")),

        Dest::Morph => kept("morph", OS),
        Dest::GlideIntensity => kept("glide_intensity", OS),
        Dest::PanLfoRate => kept("pan_lfo_rate", OS),
        Dest::Vco2Tune => kept("vco2_tune", OS),
        Dest::Vco2Detune => kept("vco2_detune", OS),
        Dest::Rco1Wave => kept("rco1_wave", WAVES),
        Dest::Rco2Wave => kept("rco2_wave", WAVES),
        Dest::ExtInLevel => kept(
            "ext_in_level",
            "it changes nothing: EXT IN is as loud as its route is deep",
        ),
        Dest::Macro1 => kept("macro1", MACRO),
        Dest::Macro2 => kept("macro2", MACRO),
        Dest::Macro3 => kept("macro3", MACRO),
        Dest::Macro4 => kept("macro4", MACRO),
        Dest::SatOn => kept("sat_on", SATURATOR),
        Dest::SatMidSide => kept("sat_mid_side", SATURATOR),
        Dest::SatType => kept("sat_type", SATURATOR),
        Dest::SatKnee => kept("sat_knee", SATURATOR),
        Dest::SatDrive => kept("sat_drive", SATURATOR),
        Dest::SatOdd => kept("sat_odd", SATURATOR),
        Dest::SatEven => kept("sat_even", SATURATOR),
        Dest::SatKeepLows => kept("sat_keep_lows", SATURATOR),
        Dest::SatMix => kept("sat_mix", SATURATOR),
        Dest::SatOutput => kept("sat_output", SATURATOR),
        Dest::SatSideDrive => kept("sat_side_drive", SATURATOR),
        Dest::SatSideOdd => kept("sat_side_odd", SATURATOR),
        Dest::SatSideEven => kept("sat_side_even", SATURATOR),
        Dest::SatSideKeepLows => kept("sat_side_keep_lows", SATURATOR),
        Dest::SatSideMix => kept("sat_side_mix", SATURATOR),
        Dest::SatSideOutput => kept("sat_side_output", SATURATOR),

        Dest::Vco1SawOn => kept("patch.vco1_saw", SWITCH),
        Dest::Vco1PulseOn => kept("patch.vco1_pulse", SWITCH),
        Dest::Vco2SawOn => kept("patch.vco2_saw", SWITCH),
        Dest::Vco2PulseOn => kept("patch.vco2_pulse", SWITCH),
        Dest::Vco2Sync => kept("patch.vco2_sync", SWITCH),
        Dest::Env1Invert => kept("patch.env1_invert", SWITCH),
        Dest::Vco1Restart => kept("patch.vco1_restart", SWITCH),
        Dest::NoisePink => kept("patch.noise_pink", SWITCH),
        Dest::Vco1Octave => kept("patch.vco1_octave", OS),
        Dest::Vco2Octave => kept("patch.vco2_octave", OS),
        Dest::PoleLp => kept("patch.pole_lp", SWITCH),
        Dest::Filter4Pole => kept("patch.filter_4pole", SWITCH),
        Dest::Lfo1Wave => kept("patch.lfo1_wave", SWITCH),
        Dest::Lfo2Wave => kept("patch.lfo2_wave", SWITCH),
        Dest::Lfo1Sync => kept("patch.lfo1_sync", SWITCH),
        Dest::Lfo2Sync => kept("patch.lfo2_sync", SWITCH),
        Dest::GlideOn => kept("patch.glide_on", SWITCH),
        Dest::RoutingSlots => kept("patch.routing_slots", SWITCH),
        Dest::KeyMode => kept("patch.deep.key_mode", SWITCH),
        Dest::GlideMode => kept("patch.deep.glide_mode", SWITCH),
        Dest::ClkDiv => kept("patch.deep.clk_div", SWITCH),
        Dest::ArpDiv => kept("patch.deep.arp_div", SWITCH),
        Dest::Lfo1Fast => kept("patch.deep.lfo1_fast", SWITCH),
        Dest::Lfo1ClkSync => kept("patch.deep.lfo1_clk_sync", SWITCH),
        Dest::Lfo2Fast => kept("patch.deep.lfo2_fast", SWITCH),
        Dest::Lfo2ClkSync => kept("patch.deep.lfo2_clk_sync", SWITCH),
        Dest::PanStereo => kept("patch.deep.pan_stereo", OS),
        Dest::OutputNo => kept("patch.deep.output_no", SWITCH),
        Dest::VelMatrix => kept("patch.deep.vel_matrix", OS),
        Dest::CtrlMatrix => kept("patch.deep.ctrl_matrix", OS),
        Dest::MultiMode => kept("patch.multi_mode", SWITCH),
        Dest::Multi => kept("patch.multi", SWITCH),
        Dest::RcoBank => kept("patch.rco_bank", WAVES),
        Dest::Rco1Fine => kept("patch.deep.rco1_fine", WAVES),
        Dest::Rco2Fine => kept("patch.deep.rco2_fine", WAVES),
        Dest::Rco1Octave => kept("patch.deep.rco1_octave", WAVES),
        Dest::Rco2Octave => kept("patch.deep.rco2_octave", WAVES),
        Dest::RcoLoopStart => kept("patch.deep.rco_loop_start", WAVES),
        Dest::RcoSampleStart => kept("patch.deep.rco_sample_start", WAVES),
        Dest::RcoFm => kept("patch.deep.rco_fm", WAVES),
        Dest::RcoFineLoop => kept("patch.deep.rco_fine_loop", WAVES),
        Dest::Rco1LoopRange => kept("patch.deep.rco1_loop_range", WAVES),
        Dest::Rco2LoopRange => kept("patch.deep.rco2_loop_range", WAVES),
        Dest::Rco1WaveFull => kept("patch.deep.rco1_wave_full", WAVES),
        Dest::Rco2WaveFull => kept("patch.deep.rco2_wave_full", WAVES),
        Dest::ArpOn => kept("arp.on", SWITCH),
        Dest::ArpLatch => kept("arp.latch", SWITCH),
        Dest::ArpChord => kept("arp.chord", SWITCH),
        Dest::ArpOctaves => kept("arp.octaves", SWITCH),
        Dest::ArpLength => kept("arp.length", SWITCH),
        Dest::ArpDirection => kept("arp.direction", SWITCH),
        Dest::ArpScheme => kept("arp.scheme", SWITCH),
    }
}

const MACRO: &str = "a macro moves other things, and every synth's macros are sources already";

/// Every parameter that exists: those of the host, and the settings that only the project has.
pub(super) fn inventory() -> Vec<String> {
    let host = HeliosynParams::default().param_map();
    let mut ids: Vec<String> = host.into_iter().map(|(id, ..)| id).collect();
    let mut add = |prefix: &str, settings: Value| {
        if let Value::Object(settings) = settings {
            ids.extend(
                settings
                    .into_iter()
                    .map(|(name, _)| format!("{prefix}.{name}")),
            );
        }
    };
    let as_json = |x: serde_json::Result<Value>| x.unwrap_or_default();
    let mut patch = as_json(serde_json::to_value(PersistedPatch::default()));
    let deep = patch.as_object_mut().and_then(|patch| {
        // Which patch it is, and how it is stored.
        for no_parameter in ["bank", "program", "name", "words", "switch_rev"] {
            patch.remove(no_parameter);
        }
        patch.remove("deep")
    });
    add("patch", patch);
    add("patch.deep", deep.unwrap_or_default());
    add("arp", as_json(serde_json::to_value(Arpeggiator::default())));
    ids
}
