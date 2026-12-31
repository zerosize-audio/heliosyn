use std::sync::Arc;
use std::time::{Duration, Instant};

use nih_plug_egui::egui;
use zerosize_ui::metrics;
use zerosize_xmod::conformance::{Conformance, id_list};
use zerosize_xmod::{Address, RouteState};

use super::*;
use crate::engine::{Control, EngineWorker};
use crate::settings::Settings;

const FORMAT: Format = Format {
    host_rate: 48_000.0,
    engine_rate: NATIVE_SAMPLE_RATE,
    host_buffer: 512,
    engine_buffer: BLOCK,
};
const BLOCK: usize = 64;

/// The voice card of a key in the test patch.
fn card(key: u8) -> u16 {
    u16::from(key) % 8
}

/// Writes registers 0 and 1 of a card: a voltage, and the latches that share the write.
fn set_cv(synth: &mut HeliosynEngine, card: u16, channel: usize, dac: u16) {
    let word = (dac & 0x1F) >> 2 << 13 | u16::try_from(channel).unwrap() << 8 | dac >> 5;
    synth.bus.write_word(0x8040 + card * 8, word);
    // Both VCOs play their pulses; the first route takes LFO 1 and 2. Bit 5 stores the voltage.
    synth.bus.write_word(0x8041 + card * 8, 0xFF2F);
}

/// A synth without an OS, with a patch that uses every port.
fn synth() -> Patched {
    let mut synth = HeliosynEngine::new(NATIVE_SAMPLE_RATE);
    synth.start_without_os();
    synth.bus.master_vol = 180;
    synth.bus.dsp.dac_out.fill(0.3);
    synth.bus.dsp.dac_prev.fill(0.3);
    let half = 4080;
    for v in 0..8 {
        for channel in cv::VC1PW..=cv::R4AMT {
            set_cv(&mut synth, v, channel, half);
        }
        for channel in [cv::E1ATT, cv::E2ATT] {
            set_cv(&mut synth, v, channel, 2000);
        }
        // Routes: LFO 1 and 2 to the cutoff, ENV 1 and Ext In to VCO 1, VCO 1 to VCO 2, VCO 2 to the filter.
        for (register, word) in [(2, 0x3300), (3, 0x0018), (4, 0x0E23), (5, 0xF060)] {
            synth.bus.write_word(0x8040 + v * 8 + register, word);
        }
    }
    synth.into()
}

fn play(synth: &mut Patched, key: u8, on: bool) {
    let v = card(key);
    if on {
        for channel in [cv::VC1PI, cv::VC2PI] {
            set_cv(synth, v, channel, u16::from(key) * 64);
        }
    }
    let gates = if on { 0xC000 } else { 0 };
    synth.bus.write_word(0x8042 + v * 8, 0x3300 | gates);
}

#[test]
fn conforms() {
    const TRIGGER: &str =
        "only the OS triggers LFOs, and this runs without it: see the test in lfo.rs";
    Conformance::new(synth, play)
        .ids(include_str!("ids.txt"))
        .exempt("lfo1_depth", TRIGGER)
        .exempt("lfo2_depth", TRIGGER)
        .length(16_384, BLOCK)
        .check()
        .unwrap_or_else(|problems| panic!("\n{problems}\nThe ids now:\n{}", id_list::<Patched>()));
}

/// A synth with its place in the studio, as the worker runs it.
struct Slot {
    seat: Seat,
    synth: Patched,
    renderer: Renderer,
    out: Vec<f32>,
}

impl Slot {
    fn new(studio: &Studio, saved: Option<String>) -> Self {
        let mut slot = Self {
            seat: Seat::default(),
            synth: synth(),
            renderer: Renderer::default(),
            out: Vec::new(),
        };
        if let Some(saved) = saved {
            slot.seat.set(saved);
        }
        slot.prepare(studio);
        play(&mut slot.synth, 48, true);
        slot
    }

    fn prepare(&mut self, studio: &Studio) {
        self.seat.prepare(|| studio.clone(), FORMAT);
        self.renderer.follow(&self.seat);
    }

    fn save(&self) -> String {
        self.seat.map(String::clone)
    }

    fn port(&self, port: &str) -> Address {
        let instance = self.panel().id();
        let port = port.to_owned();
        Address { instance, port }
    }

    fn panel(&self) -> Panel {
        self.seat.panel().unwrap()
    }
}

fn pair(studio: &Studio) -> Vec<Slot> {
    (0..2).map(|_| Slot::new(studio, None)).collect()
}

fn save(slots: &[Slot]) -> Vec<String> {
    slots.iter().map(Slot::save).collect()
}

/// Renders `blocks` blocks of all synths, and returns the output of the last one.
fn run(slots: &mut [Slot], blocks: u64) -> Vec<f32> {
    for block in 0..blocks {
        for slot in &*slots {
            slot.panel().tick();
        }
        for slot in &mut *slots {
            let (mut left, mut right) = ([0.0; BLOCK], [0.0; BLOCK]);
            slot.renderer.render(
                &mut slot.synth,
                block * BLOCK as u64,
                [&mut left, &mut right],
            );
            slot.out.extend(left);
        }
    }
    slots.last_mut().unwrap().out.split_off(0)
}

#[test]
fn an_lfo_moves_the_filter_of_another_synth_and_the_project_remembers_it() {
    let studio = Studio::loopback();
    let mut slots = pair(&studio);
    let plain = run(&mut slots, 400);

    let studio = Studio::loopback();
    let mut slots = pair(&studio);
    let (from, to) = (slots[0].port("lfo1"), slots[1].port("cutoff"));
    slots[1].panel().tick();
    slots[1].panel().connect(from, to, 4.0).unwrap();
    let swept = run(&mut slots, 400);
    assert_ne!(swept, plain);
    let saved = save(&slots);

    let studio = Studio::loopback();
    let open = |saved: &String| Slot::new(&studio, Some(saved.clone()));
    let mut slots: Vec<Slot> = saved.iter().map(open).collect();
    assert_ne!(run(&mut slots, 400), plain);
    assert_eq!(save(&slots), saved);
}

/// Everything that can be connected in a circle: a synth and itself, and two that modulate each other.
#[test]
fn synths_in_a_loop_stay_within_limits_and_recover() {
    const LOOPS: [(&str, &str, f32); 8] = [
        ("vco1_saw", "filter_in", 4.0),
        ("xmod.audio", "filter_in", 4.0),
        ("xmod.audio", "cutoff", 10.0),
        ("vco2_pulse", "vco1_pitch", 60.0),
        ("xmod.audio", "vca", 1.0),
        ("env1", "env1_attack", 1.0),
        ("lfo1", "lfo1_speed", 7.0),
        ("xmod.audio", "ext_in", 2.0),
    ];
    let loudest = |out: &[f32]| out.iter().fold(0.0f32, |peak, x| peak.max(x.abs()));
    for with_itself in [true, false] {
        let play = || {
            let studio = Studio::loopback();
            let mut slots = pair(&studio);
            slots[0].panel().tick();
            for (from, to, depth) in LOOPS {
                for i in 0..2 {
                    let source = if with_itself { i } else { 1 - i };
                    let route = (slots[source].port(from), slots[i].port(to));
                    slots[i].panel().connect(route.0, route.1, depth).unwrap();
                }
            }
            let looped = run(&mut slots, 1000);
            let status = slots[0].panel().status();
            assert_eq!(status.len(), 2 * LOOPS.len());
            assert!(status.iter().all(|route| route.state == RouteState::Live));
            slots[0].panel().mute_all(true);
            slots[1].panel().mute_all(true);
            (looped, run(&mut slots, 1000))
        };
        let (looped, after) = play();
        assert!(looped.iter().chain(&after).all(|x| x.is_finite()));
        assert!(loudest(&looped) < 4.0, "{}", loudest(&looped));
        // The key is still held, and the synth plays it.
        let end = loudest(&after[after.len() / 2..]);
        assert!(end > 0.001 && end < 1.0, "{end}");
        assert_eq!(play(), (looped, after), "the same every time");
    }
}

#[test]
fn undo_in_the_host_goes_back_and_a_new_audio_format_keeps_the_place() {
    let studio = Studio::loopback();
    let mut slot = Slot::new(&studio, None);
    let bare = slot.save();
    let (id, route) = (slot.panel().id(), (slot.port("env2"), slot.port("pan")));
    slot.panel().connect(route.0, route.1, 0.5).unwrap();
    let routed = slot.save();

    slot.prepare(&studio);
    assert_eq!((slot.panel().id(), slot.save()), (id, routed.clone()));
    slot.seat.set(bare.clone());
    assert_eq!(
        slot.save(),
        bare,
        "the host may save before it prepares again"
    );
    slot.prepare(&studio);
    assert_eq!((slot.panel().id(), slot.save()), (id, bare));

    // Another project's synth: the engine is a new one too.
    let other = Slot::new(&Studio::loopback(), None).save();
    slot.seat.set(other.clone());
    slot.prepare(&studio);
    assert_eq!(slot.save(), other);
    assert_ne!(slot.panel().id(), id);
    // A project from before XMOD, or a damaged one, still opens.
    slot.seat.set("nonsense".to_owned());
    slot.prepare(&studio);
    assert_eq!(slot.panel().routes().len(), 0);
}

#[test]
fn a_seat_that_was_never_prepared_saves_nothing_and_has_no_page() {
    let seat = Seat::default();
    assert_eq!(seat.map(String::clone), "");
    assert!(seat.panel().is_none());
}

#[test]
fn the_song_runs_on_between_two_messages_from_the_host() {
    let moment = Moment {
        frame: 1000,
        song: 48_000.0,
        playing: true,
        ..Moment::default()
    };
    let at = |moment: &Moment, frame| moment.clock(frame, 48_000.0).song;
    assert!((at(&moment, 1441) - 48_480.0).abs() < 1e-6);
    assert!((at(&moment, 559) - 47_520.0).abs() < 1e-6);
    let stopped = Moment {
        playing: false,
        ..moment
    };
    assert!((at(&stopped, 1441) - 48_000.0).abs() < 1e-6);
}

#[test]
fn the_others_follow_the_newest_voice_that_sounds() {
    let mut voices = [Signals {
        sounds: false,
        triggers: 0,
        vco_saw: [0.0; 2],
        vco_pulse: [0.0; 2],
        rco: [0.0; 2],
        noise: 0.0,
        env: [0.0; 2],
        lfo: [0.0; 2],
        key: [0.0; 2],
    }; NUM_VOICES];
    let mut newest = Newest::default();
    let mut strike = |voice: usize, voices: &mut [Signals; NUM_VOICES]| {
        voices[voice].sounds = true;
        voices[voice].triggers += 1;
        newest.follow(voices)
    };
    assert_eq!(strike(3, &mut voices), 3);
    assert_eq!(strike(1, &mut voices), 1);
    assert_eq!(strike(5, &mut voices), 5);
    voices[5].sounds = false;
    assert_eq!(newest.follow(&voices), 1);
    for v in &mut voices {
        v.sounds = false;
    }
    assert_eq!(
        newest.follow(&voices),
        1,
        "the last one stays when all is quiet"
    );
}

#[test]
fn the_page_draws_in_the_skin_of_the_synth() {
    let studio = Studio::loopback();
    let mut slots = pair(&studio);
    let (from, to) = (slots[0].port("lfo1"), slots[1].port("cutoff"));
    slots[1].panel().tick();
    slots[1].panel().connect(from, to, 4.0).unwrap();
    let ctx = egui::Context::default();
    zerosize_ui::install(&ctx, crate::HELIOSYN_SKIN);
    let canvas = Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(metrics::CANVAS_W, metrics::CANVAS_H),
    );
    let input = || egui::RawInput {
        screen_rect: Some(canvas),
        ..egui::RawInput::default()
    };
    let mut shown = false;
    for _ in 0..3 {
        let mut output = ctx.run_ui(input(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                slots[1].seat.readouts(ui);
                slots[1].seat.tools(ui);
                shown = slots[1].seat.show(ui, metrics::content_rect(canvas));
            });
        });
        let texts = output.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(text) => Some(text.galley.text()),
            _ => None,
        });
        let texts: Vec<_> = texts.collect();
        for text in ["2 SYNTHS", "THIS SYNTH", "LFO 1", "MUTE ALL ROUTES"] {
            assert!(shown && texts.contains(&text), "{text}: {texts:?}");
        }
        // egui wants to see that they were taken.
        output.textures_delta.clear();
    }
    // Dropping the page and the panel is what takes a synth out of the studio.
    let first = slots.swap_remove(0);
    drop(slots);
    first.panel().tick();
    assert_eq!(first.panel().instances().len(), 1);
    assert_eq!(Arc::strong_count(&first.seat.0), 1);
}

#[test]
fn the_worker_takes_its_place_and_follows_the_song() {
    let place = crate::banks::Place {
        data: std::env::temp_dir().join("heliosyn-no-library"),
        old_bank: None,
    };
    let mut worker = EngineWorker::spawn(Settings::default(), place);
    let seat = worker.shared.xmod.clone();
    seat.prepare(Studio::loopback, FORMAT);
    worker.send_timed(Control::Moment(Moment {
        playing: true,
        tempo: 97.0,
        ..Moment::default()
    }));
    let panel = seat.panel().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while panel.clock() != Some((97.0, true)) {
        assert!(Instant::now() < deadline, "{:?}", panel.clock());
        while worker.pop_stereo().is_some() {}
        worker.shared.wake();
        std::thread::sleep(Duration::from_millis(1));
    }
}
