//! Heliosyn VST3 / CLAP instrument plugin built on `zerosize-ui` and `heliosyn-core`.

#![allow(clippy::doc_markdown)]

pub mod analyzer;
pub mod banks;
pub mod bg3d;
pub mod clock;
pub mod editor;
pub mod engine;
pub mod igfx;
pub mod igfx_map;
pub mod init_patch;
pub mod os_files;
pub mod params;
pub mod patch_model;
pub mod resampler;
pub mod saturation;
pub mod scale;
pub mod scenes;
pub mod settings;
pub mod value_entry;
pub mod wav_rom;
pub mod xmod;

use std::num::NonZeroU32;
use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError};

use nice_plug::midi::{Channel, Key};
use nice_plug::plugin::ParamValue;
use nice_plug::prelude::*;
use zerosize_ui::Skin;
use zerosize_xmod::Wait;

use crate::clock::HostClock;
use crate::engine::{Control, EngineWorker, RestorePatchPayload, Shared, WORKER_CHUNK_FRAMES};
use crate::params::{HeliosynParams, NUM_CC_PARAMS, PARAM_CC, PersistedPatch};
use crate::resampler::{CubicHermiteResampler, NATIVE_SAMPLE_RATE};
use crate::saturation::Saturation;
use crate::scenes::SavedScenes;

/// Light-orange colorway for Heliosyn:
/// - Warm light-orange faceplate (`#F5C28A`), inspired by the light-orange accents on the hardware
/// - Deep warm charcoal ink (`#16110C`)
/// - Hardware LED vermilion-red accent (`#A82012`)
#[allow(clippy::unreadable_literal)]
pub const HELIOSYN_SKIN: Skin = Skin::from_hex(0xF5C28A, 0x16110C, 0xA82012);

pub struct HeliosynPlugin {
    params: Arc<HeliosynParams>,
    worker: EngineWorker,
    resampler: CubicHermiteResampler,
    saturation: Saturation,
    /// The delay of the synth itself, without the saturator, in host samples.
    synth_latency: u32,
    host_rate: f64,
    last_cc_values: [i32; NUM_CC_PARAMS],
    last_extra_cc: [i32; 5],
    host_state: HostState,
    clock: HostClock,
    /// While a route moves the synth, it plays this much later, so that the route arrives on time.
    wait: Wait,
}

/// The patch and knobs that the synth last took over from the plugin's saved state.
#[derive(Default)]
struct HostState(Option<(PersistedPatch, [i32; NUM_CC_PARAMS], [i32; 5])>);

impl HostState {
    /// What the synth has to load, if the saved state is not the one it took over last.
    ///
    /// Settings that came over MIDI are not in the saved state, so an unchanged one must not be
    /// loaded over them when the host only changes its sample rate or buffer size. The scenes in it
    /// follow the synth, which has those `playing`.
    fn newly_loaded(
        &mut self,
        params: &HeliosynParams,
        playing: Option<SavedScenes>,
    ) -> Option<RestorePatchPayload> {
        let patch = {
            let mut patch = params
                .persisted_patch
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            patch.adopt_init_patch();
            patch.upgrade();
            patch.clone()
        };
        let cc_values = params.snapshot_cc_values();
        let extra_ccs = params.extra_cc_params().map(|(cc, p)| (cc, p.value()));
        let state = (patch.clone(), cc_values, extra_ccs.map(|(_, v)| v));
        let scenes = *params.scenes.lock().unwrap_or_else(PoisonError::into_inner);
        if self.0.as_ref() == Some(&state) && scenes == playing {
            return None;
        }
        self.0 = Some(state);
        Some(RestorePatchPayload {
            patch,
            cc_values,
            extra_ccs,
            scenes,
            edited: false,
        })
    }
}

impl Default for HeliosynPlugin {
    fn default() -> Self {
        let loaded_settings = settings::load();
        init_patch::load(&loaded_settings);
        let library = banks::Place::of_user(&loaded_settings);
        let worker = EngineWorker::spawn(loaded_settings, library);
        let params = Arc::new(HeliosynParams {
            scenes: Arc::clone(&worker.shared.scenes),
            xmod: worker.shared.xmod.clone(),
            ..HeliosynParams::default()
        });
        let last_cc_values = params.snapshot_cc_values();
        let last_extra_cc = params.extra_cc_params().map(|(_, p)| p.value());
        Self {
            params,
            worker,
            resampler: CubicHermiteResampler::new(44_100.0),
            saturation: Saturation::new(44_100.0),
            synth_latency: 0,
            host_rate: 44_100.0,
            last_cc_values,
            last_extra_cc,
            host_state: HostState::default(),
            clock: HostClock::default(),
            wait: Wait::default(),
        }
    }
}

impl HeliosynPlugin {
    fn shared(&self) -> Arc<Shared> {
        Arc::clone(&self.worker.shared)
    }

    /// Takes over how long the synth has to wait for what modulates it, and returns the latency.
    fn follow_wait(&mut self) -> u32 {
        let wait = self.wait.frames();
        let native = f64::from(wait) * NATIVE_SAMPLE_RATE / self.host_rate;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        self.worker.set_wait(native.round() as u64);
        self.synth_latency + self.saturation.latency() + wait
    }

    /// Forwards any DAW-automated `IntParam` changes to the PIC17C44 USART via real MIDI CCs
    /// (zero heap allocations in `process()`).
    #[inline]
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn sync_host_automation(&mut self) {
        let mut any = false;
        for (i, &cc) in PARAM_CC.iter().enumerate() {
            let v = self.params.cc_slot(i).value().clamp(0, 127);
            if v != self.last_cc_values[i] {
                self.last_cc_values[i] = v;
                self.worker.send_cc(cc, v as u8);
                any = true;
            }
        }
        let extras = self.params.extra_cc_params();
        for (i, &(cc, param)) in extras.iter().enumerate() {
            let v = param.value().clamp(0, 127);
            if v != self.last_extra_cc[i] {
                self.last_extra_cc[i] = v;
                self.worker.send_cc(cc, v as u8);
                any = true;
            }
        }
        if any {
            self.worker.wake_rt();
        }
    }
}

impl Plugin for HeliosynPlugin {
    const NAME: &'static str = "Heliosyn";
    const VENDOR: &'static str = "Zerosize Audio";
    const URL: &'static str = "https://github.com/zerosize-audio";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: None,
        main_output_channels: NonZeroU32::new(2),
        aux_input_ports: &[],
        aux_output_ports: &[],
        names: PortNames::const_default(),
    }];

    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    const MIDI_OUTPUT: MidiConfig = MidiConfig::None;
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;

    type Editor = editor::EditorWindow;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn filter_state(state: &mut PluginState) {
        // States saved without scenes have none, not those that are there.
        let none = || "null".to_owned();
        state.fields.entry("scenes".to_owned()).or_insert_with(none);
        // Those saved when polysat was the only saturator mean that one.
        let polysat = || ParamValue::String("polysat".to_owned());
        let kind = state.params.entry("sat_type".to_owned());
        kind.or_insert_with(polysat);
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        Some(editor::create(self.params.clone(), self.shared()))
    }

    fn activate(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl ActivateContext<Self>,
    ) -> bool {
        let sr = f64::from(buffer_config.sample_rate);
        self.host_rate = sr;
        self.resampler.set_host_rate(sr);
        self.worker
            .shared
            .analyzer
            .set_sample_rate(buffer_config.sample_rate);
        self.worker
            .shared
            .configure_host_buffer(buffer_config.max_buffer_size, sr);
        let format = zerosize_xmod::Format {
            host_rate: sr,
            engine_rate: NATIVE_SAMPLE_RATE,
            host_buffer: buffer_config.max_buffer_size.max(1) as usize,
            engine_buffer: WORKER_CHUNK_FRAMES,
        };
        self.wait = self.params.xmod.prepare(zerosize_xmod_link::studio, format);
        let lead = self.resampler.host_samples(self.worker.lead_frames());
        self.synth_latency = self.resampler.latency_samples() + lead;
        self.saturation.set_sample_rate(sr);
        self.saturation.reset(&self.params.saturation);
        context.set_latency_samples(self.follow_wait());

        // Pre-fill ring buffer briefly if already booted so block 0 has zero underruns.
        if self.worker.shared.status() == crate::engine::EngineStatus::Running {
            let target = self
                .worker
                .shared
                .target_fill_frames
                .load(Ordering::Acquire);
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(40);
            while self.worker.buffered_frames() < target && std::time::Instant::now() < deadline {
                self.worker.wake_rt();
                std::thread::yield_now();
            }
        }

        // Hosts may hand over a saved state only after the first `activate`, which then runs again.
        let playing = self.worker.shared.playing_scenes();
        if let Some(state) = self.host_state.newly_loaded(&self.params, playing) {
            self.last_cc_values = state.cc_values;
            self.last_extra_cc = state.extra_ccs.map(|(_, v)| v);
            self.worker
                .shared
                .send(Control::RestorePatch(Box::new(state)));
        }
        let arpeggiator = *self
            .params
            .arpeggiator
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.worker
            .shared
            .send(Control::SetArpeggiator(arpeggiator));
        true
    }

    fn reset(&mut self) {
        self.resampler.reset();
        self.saturation.reset(&self.params.saturation);
        self.worker.send_timed(Control::Panic);
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        self.saturation.follow(&self.params.saturation);
        // The host hears of it only when it changes.
        context.set_latency_samples(self.follow_wait());
        self.sync_host_automation();
        let is_offline = context.process_mode() == ProcessMode::Offline;
        self.clock.follow(context.transport());
        self.worker
            .send_moment(context.transport(), self.params.macros(), is_offline);

        let mut next_event = context.next_event();
        let mut had_underrun = false;

        for (sample_idx, mut channel_samples) in buffer.iter_samples().enumerate() {
            while let Some(ev) = next_event {
                if ev.timing() > sample_idx as u32 {
                    break;
                }
                if let Some((bytes, len)) = midi_message(&ev) {
                    self.worker.send_timed(Control::Midi(bytes, len));
                }
                next_event = context.next_event();
            }
            if let Some(tick) = self.clock.tick() {
                self.worker.send_timed(Control::Clock(tick));
            }

            let ((out_l, out_r), underran) = self.resampler.next_frame(|| {
                if let Some(pair) = self.worker.pop_stereo() {
                    return Some(pair);
                }
                if is_offline {
                    for _ in 0..4_000 {
                        self.worker.wake_rt();
                        std::thread::yield_now();
                        if let Some(pair) = self.worker.pop_stereo() {
                            return Some(pair);
                        }
                    }
                }
                None
            });
            if underran {
                had_underrun = true;
            }
            let (out_l, out_r) = self.saturation.process(out_l, out_r);
            self.worker.shared.analyzer.push(out_l, out_r);

            let mut ch_iter = channel_samples.iter_mut();
            if let Some(l) = ch_iter.next() {
                *l = out_l;
            }
            if let Some(r) = ch_iter.next() {
                *r = out_r;
            }
        }

        self.saturation.write_meters(&self.worker.shared.saturation);
        if had_underrun {
            self.worker.shared.underruns.fetch_add(1, Ordering::Relaxed);
        }
        // Always wake the silicon worker after consuming a block so the ring refills immediately
        // in parallel with the DAW's audio graph (lock-free, zero-allocation `Thread::unpark`).
        self.worker.wake_rt();

        ProcessStatus::Normal
    }
}

impl ClapPlugin for HeliosynPlugin {
    /// From when the plugin was called Sunbox, like the VST3 and Audio Unit IDs: projects find
    /// the plugin by them.
    const CLAP_ID: &'static str = "audio.zerosize.sunbox";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Heliosyn — 8-voice hybrid analog/wavetable synthesizer emulator");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::Instrument,
        ClapFeature::Synthesizer,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for HeliosynPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"ZeroSizeSunbox01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[
        Vst3SubCategory::Instrument,
        Vst3SubCategory::Synth,
        Vst3SubCategory::Stereo,
    ];
}

nice_export_clap!(HeliosynPlugin);
nice_export_vst3!(HeliosynPlugin);
#[cfg(target_os = "macos")]
clap_wrapper::export_auv2!();

/// The MIDI bytes the synth expects for a host event, and how many of the three are used.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn midi_message<S>(event: &NoteEvent<S>) -> Option<([u8; 3], u8)> {
    let to_7_bit = |value: f32| (value.clamp(0.0, 1.0) * 127.0).round() as u8;
    // A note for any channel goes to the first.
    let on = |status: u8, channel: Channel| status | (channel.number().unwrap_or(0) & 0x0F);
    Some(match *event {
        NoteEvent::NoteOn {
            channel,
            key: Key::Number(key),
            velocity,
            ..
        } => (
            [on(0x90, channel), key & 0x7F, to_7_bit(velocity).max(1)],
            3,
        ),
        NoteEvent::NoteOff {
            channel,
            key: Key::Number(key),
            velocity,
            ..
        } => ([on(0x80, channel), key & 0x7F, to_7_bit(velocity)], 3),
        NoteEvent::MidiCC {
            channel, cc, value, ..
        } => ([0xB0 | (channel & 0x0F), cc & 0x7F, to_7_bit(value)], 3),
        NoteEvent::MidiPitchBend { channel, value, .. } => {
            let raw = (value.clamp(0.0, 1.0) * 16_383.0).round() as u16;
            (
                [
                    0xE0 | (channel & 0x0F),
                    (raw & 0x7F) as u8,
                    (raw >> 7) as u8,
                ],
                3,
            )
        }
        NoteEvent::MidiChannelPressure {
            channel, pressure, ..
        } => ([0xD0 | (channel & 0x0F), to_7_bit(pressure), 0], 2),
        NoteEvent::MidiProgramChange {
            channel, program, ..
        } => ([0xC0 | (channel & 0x0F), program & 0x7F, 0], 2),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use heliosyn_core::morph::{FilterState, Morph};
    use nice_plug::midi::VoiceID;

    use super::*;

    #[test]
    fn host_events_become_midi_bytes() {
        let bytes = |event: NoteEvent<()>| midi_message(&event);
        let note = |velocity| NoteEvent::NoteOn {
            timing: 0,
            voice_id: VoiceID::Wildcard,
            channel: Channel::Number(1),
            key: Key::Number(60),
            velocity,
        };
        assert_eq!(bytes(note(1.0)), Some(([0x91, 60, 127], 3)));
        assert_eq!(
            bytes(note(0.0)),
            Some(([0x91, 60, 1], 3)),
            "velocity 0 would mean note off"
        );
        let bend = |value| NoteEvent::MidiPitchBend {
            timing: 0,
            channel: 0,
            value,
        };
        assert_eq!(bytes(bend(0.5)), Some(([0xE0, 0, 0x40], 3)));
        assert_eq!(bytes(bend(1.0)), Some(([0xE0, 0x7F, 0x7F], 3)));
        let program = NoteEvent::MidiProgramChange {
            timing: 0,
            channel: 2,
            program: 5,
        };
        assert_eq!(bytes(program), Some(([0xC2, 5, 0], 2)));
        assert_eq!(
            bytes(NoteEvent::Choke {
                timing: 0,
                voice_id: VoiceID::Wildcard,
                channel: Channel::Number(0),
                key: Key::Number(60)
            }),
            None
        );
    }

    #[test]
    fn a_state_loaded_after_the_first_activate_reaches_the_synth() {
        let params = HeliosynParams::default();
        let mut host_state = HostState::default();
        assert!(
            host_state.newly_loaded(&params, None).is_some(),
            "a new instance"
        );
        assert!(
            host_state.newly_loaded(&params, None).is_none(),
            "unchanged"
        );
        params.persisted_patch.lock().unwrap().routing_slots[0] = [4, 0, 1, 1];
        let loaded = host_state
            .newly_loaded(&params, None)
            .expect("a saved state");
        assert_eq!(loaded.patch.routing_slots[0], [4, 0, 1, 1]);
        assert!(
            host_state.newly_loaded(&params, None).is_none(),
            "only once"
        );

        // Scenes in the state are new unless the synth plays them.
        let state = FilterState::from_bytes([9; 11]);
        let scenes = Some(SavedScenes::new(Morph::default(), state));
        *params.scenes.lock().unwrap() = scenes;
        let loaded = host_state.newly_loaded(&params, None).expect("scenes");
        assert_eq!(loaded.scenes, scenes);
        assert!(host_state.newly_loaded(&params, scenes).is_none());
    }

    #[test]
    fn a_state_from_before_the_scenes_and_saturator_types_has_none_of_them() {
        let mut state = PluginState {
            version: "0.1.10".to_owned(),
            params: std::collections::BTreeMap::new(),
            fields: std::collections::BTreeMap::new(),
        };
        HeliosynPlugin::filter_state(&mut state);
        let kind = state.params.get("sat_type");
        assert!(matches!(kind, Some(ParamValue::String(id)) if id == "polysat"));
        let params = HeliosynParams::default();
        let filter = FilterState::from_bytes([9; 11]);
        let scenes = SavedScenes::new(Morph::default(), filter);
        *params.scenes.lock().unwrap() = Some(scenes);
        let saved = params.serialize_fields();
        params.deserialize_fields(&state.fields);
        assert_eq!(*params.scenes.lock().unwrap(), None);
        params.deserialize_fields(&saved);
        assert_eq!(*params.scenes.lock().unwrap(), Some(scenes));
    }

    #[test]
    fn heliosyn_skin_passes_wcag_contrast() {
        let c_ink = Skin::contrast(HELIOSYN_SKIN.ground, HELIOSYN_SKIN.ink);
        let c_ink3 = Skin::contrast(HELIOSYN_SKIN.ground, HELIOSYN_SKIN.ink_3());
        let c_line = Skin::contrast(HELIOSYN_SKIN.ground, HELIOSYN_SKIN.line_hi());
        let c_acc = Skin::contrast(HELIOSYN_SKIN.ground, HELIOSYN_SKIN.accent);

        assert!(c_ink >= 7.0, "ground<->ink contrast {c_ink:.2} < 7.0");
        assert!(c_ink3 >= 4.5, "ground<->ink_3 contrast {c_ink3:.2} < 4.5");
        assert!(c_line >= 3.0, "ground<->line_hi contrast {c_line:.2} < 3.0");
        assert!(c_acc >= 3.0, "ground<->accent contrast {c_acc:.2} < 3.0");
    }
}
