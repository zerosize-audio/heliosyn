//! What has to hold for RANDOM. See `zerosize_randomize::checks`.
//!
//! The tests that listen need the synth's OS and pass without it.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::float_cmp // settings are whole numbers
)]

use std::path::Path;
use std::sync::OnceLock;

use heliosyn_core::{FirmwareImage, HeliosynEngine, discover_local_firmware};
use heliosyn_plugin::igfx::{MODEL_BYTES, load_model};
use heliosyn_plugin::igfx_map::{
    IGFX_PARAM_COUNT, IGFX_SCOPES, PARAMS, apply_igfx_params_scoped, extract_igfx_params,
    manifest_json,
};
use heliosyn_plugin::init_patch;
use zerosize_randomize::checks;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const RATE: f64 = 48_000.0;

/// What half of the kicks have to reach, in dBFS over 200 ms: about 2 dB under the bank's middle.
const KICK_LOUD: f32 = -25.5;

/// An engine that has just booted, if the OS is there.
fn booted() -> Option<&'static HeliosynEngine> {
    static BOOTED: OnceLock<Option<HeliosynEngine>> = OnceLock::new();
    BOOTED
        .get_or_init(|| {
            let Some(path) = discover_local_firmware() else {
                eprintln!("skipping what has to be heard: no local SUNOS_202.MID");
                return None;
            };
            let os = FirmwareImage::from_file(&path).expect("the OS file is valid");
            init_patch::remember(&os);
            let mut engine = HeliosynEngine::new(RATE);
            engine.load_firmware(&os).expect("the OS boots");
            engine.control_change(0, 7, 127);
            Some(engine)
        })
        .as_ref()
}

/// The settings of the initial patch.
fn initial() -> Vec<f32> {
    extract_igfx_params(&init_patch::single())
}

/// `seconds` of a held note on `engine`, mono.
fn play(engine: &HeliosynEngine, values: &[f32], note: u8, seconds: f32) -> Vec<f32> {
    let mut words = init_patch::single();
    apply_igfx_params_scoped(&mut words, values, 0);
    let mut engine = engine.clone();
    engine.send_sysex_single_patch_live(0, &words, None);
    let mut render = |seconds: f64| {
        let n = (seconds * RATE) as usize;
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        engine.render_stereo(&mut l, &mut r);
        let mono: Vec<f32> = l.iter().zip(&r).map(|(l, r)| 0.5 * (l + r)).collect();
        engine.note_on(0, note, 110);
        mono
    };
    render(0.05);
    render(f64::from(seconds))
}

#[test]
fn the_model_fits_the_plugin() {
    checks::fits_the_plugin(&load_model(), MODEL_BYTES, IGFX_PARAM_COUNT);
}

#[test]
fn the_manifest_is_the_one_in_the_code() {
    let file = std::fs::read_to_string(Path::new(ROOT).join("igfx/param_manifest.json")).unwrap();
    assert_eq!(
        file.trim(),
        manifest_json(),
        "write it anew with the harness, and train"
    );
}

#[test]
fn settings_are_read_as_they_were_written() {
    // With an OS, onto its initial patch, whichever test runs first.
    booted();
    let model = load_model();
    let mut rng = zerosize_randomize::IgfxRng::new(4);
    for category in zerosize_randomize::IgfxCategory::ALL {
        for _ in 0..16 {
            let values = model.generate(category, &mut rng);
            let mut words = init_patch::single();
            apply_igfx_params_scoped(&mut words, &values, 0);
            let written = |id: &str| {
                let at = PARAMS
                    .iter()
                    .position(|p| p.id == id)
                    .expect("it is listed");
                values[at].round()
            };
            // One bit turns a whole routing off: without a BY, a TO or a source, it has none.
            let is_off = |routing: &str| {
                let part = |name: &str| written(&format!("{routing}.{name}"));
                part("by") == 0.0
                    || part("to") == 0.0
                    || (part("source1") == 0.0 && [0.0, 7.0].contains(&part("source2")))
            };
            for ((p, wrote), read) in PARAMS.iter().zip(&values).zip(extract_igfx_params(&words)) {
                let wrote = wrote.round();
                let off = match p.id.split_once('.') {
                    // The external input is silent, so it is written as OFF.
                    Some((_, "source2")) => wrote == 7.0,
                    Some((routing, "by" | "to")) => is_off(routing),
                    _ => false,
                };
                let expected = if off { 0.0 } else { wrote };
                assert!(read == expected, "{}: {wrote} {read}", p.id);
            }
        }
    }
}

#[test]
fn a_scope_changes_nothing_outside_it() {
    checks::scopes_are_separate(&load_model(), &initial(), IGFX_SCOPES.len());
}

#[test]
fn amount_zero_changes_nothing() {
    checks::amount_zero_changes_nothing(&load_model(), &initial());
}

#[test]
fn pitched_sounds_play_the_note_that_was_pressed() {
    checks::pitched_sounds_are_in_tune(&load_model(), &initial());
}

#[test]
fn rust_and_python_agree() {
    let vectors = Path::new(ROOT).join(".igfx-factory/parity_vectors.json");
    checks::agrees_with_the_training(&load_model(), &vectors);
}

#[test]
fn every_category_makes_sound() {
    if let Some(engine) = booted() {
        checks::every_category_makes_sound(&load_model(), |v, n, s| play(engine, v, n, s));
    }
}

#[test]
fn nothing_sounds_on_under_a_held_kick() {
    if let Some(engine) = booted() {
        checks::nothing_sounds_on_under_a_kick(&load_model(), |v, n, s| play(engine, v, n, s));
    }
}

#[test]
fn kicks_hit_hard() {
    if let Some(engine) = booted() {
        checks::kicks_hit_hard(&load_model(), KICK_LOUD, |v, n, s| play(engine, v, n, s));
    }
}

#[test]
fn a_bass_is_still_a_bass_from_the_middle_of_the_keyboard() {
    if let Some(engine) = booted() {
        checks::basses_are_deep_on_c4(&load_model(), |v, n, s| play(engine, v, n, s));
    }
}
