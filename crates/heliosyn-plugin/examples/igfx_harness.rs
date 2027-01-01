//! Plays patches for the training of RANDOM. See `zerosize_randomize::harness`.
//!
//! It needs the synth's OS, from `private-os/SUNOS_202.MID` or the path in `SYNTH_FW_PATH`.

#![allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]

use std::sync::OnceLock;

use heliosyn_core::{FirmwareImage, HeliosynEngine, discover_local_firmware};
use heliosyn_plugin::igfx_map::{apply_igfx_params_scoped, manifest_json};
use heliosyn_plugin::init_patch;
use heliosyn_plugin::resampler::{CubicHermiteResampler, NATIVE_SAMPLE_RATE};
use zerosize_randomize::harness::{Player, run};

/// An engine that has just booted. A copy of it takes a fraction of the time that booting takes, and
/// remembers nothing of the sounds before.
fn booted() -> &'static HeliosynEngine {
    static BOOTED: OnceLock<HeliosynEngine> = OnceLock::new();
    BOOTED.get_or_init(|| {
        let path = discover_local_firmware().expect("private-os/SUNOS_202.MID is there");
        let os = FirmwareImage::from_file(&path).expect("the OS file is valid");
        init_patch::remember(&os);
        let mut engine = HeliosynEngine::new(NATIVE_SAMPLE_RATE);
        engine.load_firmware(&os).expect("the OS boots");
        engine.control_change(0, 7, 127); // the plugin's volume
        settle(&mut engine, 0.1);
        engine
    })
}

fn settle(engine: &mut HeliosynEngine, seconds: f64) {
    let mut unheard = [[0.0; 64]; 2];
    let [left, right] = &mut unheard;
    for _ in 0..(seconds * NATIVE_SAMPLE_RATE / 64.0) as usize {
        engine.render_stereo(left, right);
    }
}

/// The checks of the training expect about -12 dBFS from a single note. This synth keeps more room
/// for chords, so the training hears it 6 dB up.
const GAIN: f32 = 2.0;

struct Engine {
    engine: HeliosynEngine,
    resampler: CubicHermiteResampler,
}

impl Player for Engine {
    fn new(sample_rate: u32) -> Self {
        Self {
            engine: booted().clone(),
            resampler: CubicHermiteResampler::new(f64::from(sample_rate)),
        }
    }

    fn load(&mut self, values: &[f32]) {
        self.engine.clone_from(booted());
        self.resampler.reset();
        let mut words = init_patch::single();
        apply_igfx_params_scoped(&mut words, values, 0);
        self.engine.send_sysex_single_patch_live(0, &words, None);
        settle(&mut self.engine, 0.05);
    }

    fn note_on(&mut self, note: u8, velocity: u8) {
        self.engine.note_on(0, note, velocity);
    }

    fn note_off(&mut self, note: u8) {
        self.engine.note_off(0, note, 0);
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (left, right) in left.iter_mut().zip(right) {
            let frame = self.resampler.next_frame(|| {
                let (mut l, mut r) = ([0.0], [0.0]);
                self.engine.render_stereo(&mut l, &mut r);
                Some((l[0], r[0]))
            });
            (*left, *right) = (GAIN * frame.0.0, GAIN * frame.0.1);
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    run::<Engine>(&manifest_json(), Vec::new)
}
