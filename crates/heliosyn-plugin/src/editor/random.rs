//! RANDOM on HOME: makes a sound, plays it and takes it back.

use std::sync::PoisonError;

use nih_plug::prelude::ParamSetter;
use nih_plug_egui::egui::{Align2, Pos2, Rect, Ui, vec2};
use zerosize_randomize::ui::{IgfxActions, IgfxUiState, draw_igfx_controls};
use zerosize_ui::{Segment, Skin, Type, metrics, paint_tracked, text};

use super::{EditorUi, at};
use crate::engine::{Control, RestorePatchPayload, extract_ccs_from_words};
use crate::igfx_map::{
    IGFX_SCOPES, apply_igfx_params_scoped, extract_igfx_params, scope_has_filter, start_afresh,
};
use crate::params::{NUM_CC_PARAMS, PersistedPatch};
use crate::scenes::SavedScenes;

/// How many steps UNDO goes back.
const UNDO_STEPS: usize = 32;
/// Knobs that belong to the instrument and not to a sound: its volume and its external input.
const OF_THE_INSTRUMENT: [usize; 2] = [7, 13];

/// Between the two rows of controls.
const ROW_GAP: f32 = 16.0;
/// Where SCOPE starts, to the right of the TYPE box.
const SCOPE_X: f32 = 393.0;

/// A whole patch, with its knobs and the scenes of its filter.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Snapshot {
    patch: PersistedPatch,
    knobs: [i32; NUM_CC_PARAMS],
    extra: [i32; 5],
    scenes: Option<SavedScenes>,
}

/// What RANDOM makes of the patch `now`.
fn new_sound(igfx: &mut IgfxUiState, now: Snapshot) -> Snapshot {
    let (category, amount, scope) = (igfx.category, igfx.amount, igfx.scope as u8);
    let Snapshot {
        mut patch, scenes, ..
    } = now;
    // Scenes hold a filter each, so a new filter replaces them. It starts from what is heard.
    let knobs = patch.words_array();
    let (mut words, scenes) = if scope_has_filter(scope) {
        (SavedScenes::single(scenes, knobs).words, None)
    } else {
        (knobs, scenes)
    };
    let values = igfx.model.generate_blended_stratified(
        category,
        amount,
        scope,
        &extract_igfx_params(&words),
        &mut igfx.deck,
        &mut igfx.rng,
    );
    if scope == 0 && amount >= 0.999 {
        start_afresh(&mut words, category);
    }
    apply_igfx_params_scoped(&mut words, &values, scope);

    patch.unpack_from_words(&words);
    // A Multi plays stored Singles, not this one.
    patch.multi_mode = false;
    let (knobs, extra) = extract_ccs_from_words(&words);
    Snapshot {
        patch,
        knobs,
        extra,
        scenes,
    }
}

impl EditorUi {
    fn snapshot(&self) -> Snapshot {
        let mut patch = self
            .params
            .persisted_patch
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let _ = self.pack_current_single_words(&mut patch);
        Snapshot {
            patch,
            knobs: self.params.snapshot_cc_values(),
            extra: self.params.extra_cc_params().map(|(_, p)| p.value()),
            scenes: self.shared.playing_scenes(),
        }
    }

    /// Keeps the patch as it is for UNDO.
    pub(super) fn remember_for_undo(&mut self) {
        if self.undo_stack.len() == UNDO_STEPS {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
    }

    /// Draws the controls from `origin` and does what they say.
    pub(super) fn draw_random(&mut self, ui: &mut Ui, origin: Pos2, setter: &ParamSetter) {
        let can_undo = !self.undo_stack.is_empty();
        let mut clicked = IgfxActions::default();
        at(ui, Rect::from_min_size(origin, vec2(760.0, 88.0)), |ui| {
            ui.spacing_mut().item_spacing.y = ROW_GAP;
            // SCOPE has too many parts for the space that these controls have for it.
            clicked = draw_igfx_controls(ui, &mut self.igfx, &[], can_undo);
        });
        let y = origin.y + metrics::BUTTON_H + ROW_GAP + metrics::BUTTON_H / 2.0;
        let x = origin.x + SCOPE_X;
        paint_tracked(
            ui.painter(),
            Pos2::new(x, y),
            Align2::LEFT_CENTER,
            "SCOPE",
            Type::CAPTION,
            Skin::current(ui.ctx()).ink_2(),
        );
        // The segment puts its text under its middle. Here it stands beside text that is centred.
        let up = text::center_for_baseline(text::row_baseline(y), Type::SEGMENT) - y;
        let place = Rect::from_min_size(
            Pos2::new(x + 78.0, y - text::row_baseline(0.0) - 8.0 - up),
            vec2(520.0, metrics::BUTTON_H),
        );
        at(ui, place, |ui| {
            ui.add(Segment::new(&mut self.igfx.scope, &IGFX_SCOPES).gap(metrics::SPACE_6));
        });
        if clicked.generate {
            self.randomize(setter);
        }
        if clicked.undo {
            self.undo_randomize(setter);
        }
    }

    pub(super) fn randomize(&mut self, setter: &ParamSetter) {
        if self.igfx.amount <= 0.0 {
            return;
        }
        self.remember_for_undo();
        let now = self.snapshot();
        let sound = new_sound(&mut self.igfx, now);
        self.play(sound, setter);
    }

    pub(super) fn undo_randomize(&mut self, setter: &ParamSetter) {
        if let Some(before) = self.undo_stack.pop() {
            self.play(before, setter);
        }
    }

    /// Sets the host's parameters, saves the patch in the project and sends it to the engine whole.
    fn play(&mut self, sound: Snapshot, setter: &ParamSetter) {
        let Snapshot {
            patch,
            mut knobs,
            extra,
            scenes,
        } = sound;
        for index in OF_THE_INSTRUMENT {
            knobs[index] = self.params.cc_slot(index).value();
        }
        let set = |param, value: i32| {
            setter.begin_set_parameter(param);
            setter.set_parameter(param, value.clamp(0, 127));
            setter.end_set_parameter(param);
        };
        for (index, &value) in knobs.iter().enumerate() {
            set(self.params.cc_slot(index), value);
        }
        let extra_params = self.params.extra_cc_params();
        for ((_, param), &value) in extra_params.iter().zip(&extra) {
            set(param, value);
        }
        self.patch_name_buf.clone_from(&patch.name);
        self.params
            .persisted_patch
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone_from(&patch);
        let mut extra = extra.into_iter();
        self.shared
            .send(Control::RestorePatch(Box::new(RestorePatchPayload {
                patch,
                cc_values: knobs,
                extra_ccs: extra_params.map(|(cc, _)| (cc, extra.next().unwrap_or(0))),
                scenes,
                edited: true,
            })));
    }
}

#[cfg(test)]
mod tests {
    use heliosyn_core::morph::{FilterState, Morph};
    use zerosize_randomize::IgfxCategory;

    use super::*;
    use crate::editor::tests::{DummyGuiContext, test_editor};
    use crate::igfx_map::PARAMS;

    impl EditorUi {
        /// The patch that the engine was told to play.
        fn played(&self) -> Option<RestorePatchPayload> {
            let mut played = None;
            while let Some(control) = self.shared.controls.pop() {
                if let Control::RestorePatch(payload) = control {
                    played = Some(*payload);
                }
            }
            played
        }
    }

    fn words(sound: &Snapshot) -> [u16; 64] {
        sound.patch.clone().pack_words(&sound.knobs, &sound.extra)
    }

    /// The sound with what a test has changed in it, packed as the editor packs it.
    fn edited(mut sound: Snapshot) -> Snapshot {
        sound.patch.pack_words(&sound.knobs, &sound.extra);
        sound
    }

    #[test]
    fn undo_brings_back_the_whole_patch() {
        let (mut ui, _) = test_editor("undo");
        let dummy = DummyGuiContext;
        let setter = ParamSetter::new(&dummy);
        {
            let mut patch = ui.params.persisted_patch.lock().unwrap();
            patch.multi_mode = true;
            patch.routing_slots[2] = [2, 7, 1, 8];
            patch.deep.rco1_loop_range = 0x5A;
            patch.glide_on = true;
        }
        let before = ui.snapshot();
        for _ in 0..UNDO_STEPS + 3 {
            ui.randomize(&setter);
            let played = ui.played().expect("a sound");
            assert!(played.edited && !played.patch.multi_mode);
            assert_eq!(
                ui.snapshot().patch.routing_slots,
                played.patch.routing_slots
            );
        }
        assert_eq!(ui.undo_stack.len(), UNDO_STEPS);

        ui.undo_stack = vec![before.clone()];
        ui.undo_randomize(&setter);
        let played = ui.played().expect("the patch from before");
        assert_eq!(played.patch, before.patch);
        assert_eq!(played.cc_values, before.knobs);
        assert_eq!(played.extra_ccs.map(|(_, v)| v), before.extra);
        assert_eq!(ui.snapshot(), before);
        ui.undo_randomize(&setter);
        assert!(ui.played().is_none(), "nothing to undo");
    }

    #[test]
    fn amount_zero_does_nothing() {
        let (mut ui, _) = test_editor("zero");
        let dummy = DummyGuiContext;
        ui.igfx.amount = 0.0;
        ui.randomize(&ParamSetter::new(&dummy));
        assert!(ui.played().is_none() && ui.undo_stack.is_empty());
    }

    #[test]
    fn a_scope_leaves_the_rest_of_the_patch() {
        let (mut ui, _) = test_editor("scope");
        let mut now = ui.snapshot();
        now.patch.deep.rco2_loop_range = 0x5A;
        now.patch.routing_slots[1] = [1, 7, 1, 8];
        now.patch.deep.key_mode = 2;
        now.scenes = Some(SavedScenes::new(
            Morph::default(),
            FilterState::from_bytes([9; 11]),
        ));
        let now = edited(now);
        let old = words(&now);
        for scope in 1..IGFX_SCOPES.len() {
            ui.igfx.scope = scope;
            let new = new_sound(&mut ui.igfx, now.clone());
            let has_filter = scope_has_filter(scope as u8);
            assert_eq!(new.scenes.is_none(), has_filter, "{scope}");
            let from = if has_filter {
                SavedScenes::single(now.scenes, old).words
            } else {
                old
            };
            let (from, to) = (
                extract_igfx_params(&from),
                extract_igfx_params(&words(&new)),
            );
            let changed = |other: bool| {
                (PARAMS.iter().zip(from.iter().zip(&to)))
                    .filter(|(p, (a, b))| {
                        (usize::from(p.scope) != scope) == other && a.to_bits() != b.to_bits()
                    })
                    .map(|(p, _)| p.id)
                    .collect::<Vec<_>>()
            };
            assert_eq!(changed(true), Vec::<&str>::new(), "{scope}");
            assert!(!changed(false).is_empty(), "{scope}");
            assert_eq!(new.patch.deep.key_mode, 2);
            if scope != 2 {
                assert_eq!(new.patch.deep.rco2_loop_range, 0x5A);
            }
            if scope != 5 {
                assert_eq!(new.patch.routing_slots[1], [1, 7, 1, 8]);
            }
        }
    }

    #[test]
    fn a_whole_new_sound_starts_afresh_and_a_variation_does_not() {
        let (mut ui, _) = test_editor("afresh");
        let mut now = ui.snapshot();
        now.patch.glide_on = true;
        now.patch.deep.vel_matrix[0].amount = 40;
        now.patch.deep.key_mode = 2;
        let now = edited(now);
        ui.igfx.category = IgfxCategory::Pad;
        let pad = new_sound(&mut ui.igfx, now.clone()).patch;
        assert!(!pad.glide_on);
        assert_eq!((pad.deep.vel_matrix[0].amount, pad.deep.key_mode), (0, 0));
        ui.igfx.category = IgfxCategory::Bass;
        assert_eq!(new_sound(&mut ui.igfx, now.clone()).patch.deep.key_mode, 2);
        ui.igfx.amount = 0.3;
        let variation = new_sound(&mut ui.igfx, now).patch;
        assert!(variation.glide_on);
        assert_eq!(variation.deep.vel_matrix[0].amount, 40);
    }
}
