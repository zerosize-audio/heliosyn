//! `FILTER` tab: 4-Pole Morphable X-Pole Analog Filter (`CUTOF`, `RESON`, `MORPH` and its scenes,
//! `FEAMT`, `KYTRC`, `POLE 1..4` cutoff offsets, `POLE 1..4 LP/HP` switches, `2/4-POLE` slope,
//! and an accurate cascaded 4-pole transfer-function magnitude `DotGraph` with cutoff marker).

use std::sync::PoisonError;

use heliosyn_core::morph::Scene;
use nih_plug::prelude::{IntParam, ParamSetter};
use nih_plug_egui::egui::{Pos2, Rect, Ui, pos2, vec2};
use zerosize_ui::{Button, Capsule, DotGraph, KnobSize, Label, Segment, Type, metrics, rule};

use crate::editor::EditorUi;
use crate::editor::widgets::at;
use crate::engine::Control;
use crate::params::PARAM_CC;

type FmtFn<'a> = Option<&'a dyn Fn(i32) -> String>;

impl EditorUi {
    pub(super) fn draw_filter(&mut self, ui: &mut Ui, plate: Rect, setter: &ParamSetter) {
        let x0 = plate.left() + metrics::SPACE_10;
        let x1 = plate.right() - metrics::SPACE_10;
        let span = x1 - x0;
        let stored_cc = *self
            .shared
            .stored_cc
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut patch = self
            .params
            .persisted_patch
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let mut patch_changed = false;
        let is_multi = patch.multi_mode;
        // Between two scenes the filter is not where its knobs are.
        let scenes = self.shared.playing_scenes().filter(|_| !is_multi);
        if let Some(scenes) = &scenes {
            patch.pole_lp = scenes.now().low_pass();
            patch.filter_4pole = scenes.now().is_four_pole();
        }

        at(
            ui,
            Rect::from_min_size(pos2(x0, 88.0), vec2(span, 60.0)),
            |ui| {
                ui.add(Label::title("4-POLE MORPHABLE X-POLE VCF").style(Type::TITLE.sized(36.0)));
                ui.add(Label::sub(
                    "DISCRETE ANALOG 4-POLE LP/HP MORPHING FILTER · INDEPENDENT POLE OFFSETS",
                ));
            },
        );

        // Compute true cascaded 4-pole (or 2-pole) LP/HP frequency-response magnitude curve
        let knob = |param: &IntParam| param.value() as f32 / 127.0;
        let (cut_norm, res_norm, pole_offs) = scenes.map_or_else(
            || {
                let p = &self.params;
                let poles = [&p.pole1, &p.pole2, &p.pole3, &p.pole4].map(knob);
                (knob(&p.cutoff), knob(&p.resonance), poles)
            },
            |scenes| {
                let now = scenes.now();
                let level = |level: u8| f32::from(level) / 255.0;
                (
                    level(now.cutoff()),
                    level(now.resonance()),
                    now.poles().map(level),
                )
            },
        );
        let pole_lp = patch.pole_lp;
        let four_pole = patch.filter_4pole;
        let active_poles = if four_pole { 4 } else { 2 };

        // Log-frequency axis: 20 Hz .. 20 kHz (3 decades)
        let fc_master_hz = 20.0_f32 * 1000.0_f32.powf(0.06 + cut_norm * 0.88);
        let cutoff_x = (fc_master_hz / 20.0).log10() / 3.0;

        let r_curve = res_norm * (0.30 + 0.70 * res_norm.sqrt());
        let n_hp_4p = pole_lp.iter().filter(|&&lp| !lp).count();

        let curve: Vec<[f32; 2]> = (0..144)
            .map(|i| {
                let x = i as f32 / 143.0;
                let f_hz = 20.0_f32 * 1000.0_f32.powf(x);
                // Complex cascade H(jw) = prod_{p=0..active_poles} H_p(jw)
                let mut re = 1.0_f32;
                let mut im = 0.0_f32;
                let mut y0_re = 0.0_f32;
                let mut y0_im = 0.0_f32;
                for p in 0..active_poles {
                    let off_oct = (pole_offs[p] - 0.5) * 1.2;
                    let fp = (fc_master_hz * 2.0_f32.powf(off_oct)).clamp(18.0, 22_000.0);
                    let w = f_hz / fp;
                    let denom = 1.0 + w * w;
                    let (hr, hi) = if pole_lp[p] {
                        // 1 / (1 + jw)
                        (1.0 / denom, -w / denom)
                    } else {
                        // jw / (1 + jw)
                        ((w * w) / denom, w / denom)
                    };
                    let nr = re * hr - im * hi;
                    let ni = re * hi + im * hr;
                    re = nr;
                    im = ni;
                    if p == 0 {
                        y0_re = re;
                        y0_im = im;
                    }
                }
                // Match exact X-Pole ZDF resonance feedback topology for 2-pole & all 16 4-pole modes
                let (fb_re, fb_im, comp) = if four_pole {
                    match n_hp_4p {
                        0 | 4 => {
                            let k = r_curve * 3.92;
                            (1.0 + k * re, k * im, 1.0 + 0.36 * k)
                        }
                        2 => {
                            let k = r_curve * 3.92;
                            (1.0 - k * re, -k * im, 1.0)
                        }
                        _ => {
                            let k = r_curve * 3.24;
                            (1.0 - k * re, -k * im, 1.0)
                        }
                    }
                } else {
                    let k = r_curve * 1.92;
                    let (b_re, b_im) = if pole_lp[0] == pole_lp[1] {
                        (y0_re - re, y0_im - im)
                    } else {
                        (re, im)
                    };
                    (1.0 - k * b_re, -k * b_im, 1.0)
                };
                let num_mag = (re * re + im * im).sqrt() * comp;
                let den_mag = (fb_re * fb_re + fb_im * fb_im).sqrt().max(0.06);
                let mag = num_mag / den_mag;
                let db = 20.0 * mag.max(1e-3).log10();
                // Map -36 dB .. +14 dB into 0.04 .. 0.96
                let y = ((db + 36.0) / 50.0).clamp(0.04, 0.96);
                [x, y]
            })
            .collect();

        let axis = [
            (0.0, "20 HZ"),
            (0.333, "200 HZ"),
            (0.667, "2 KHZ"),
            (1.0, "20 KHZ"),
        ];
        at(
            ui,
            Rect::from_min_size(pos2(x0, 158.0), vec2(span, 218.0)),
            |ui| {
                ui.add(
                    DotGraph::new(&curve)
                        .size(span, 186.0)
                        .marker(cutoff_x.clamp(0.02, 0.98))
                        .axis(&axis),
                );
            },
        );

        // Pole 1..4 LP/HP switches + 2-Pole/4-Pole slope (CC 88)
        at(
            ui,
            Rect::from_min_size(pos2(x0, 392.0), vec2(span, 44.0)),
            |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    for i in 0..4 {
                        let lbl = if patch.pole_lp[i] {
                            format!("POLE {} LP", i + 1)
                        } else {
                            format!("POLE {} HP", i + 1)
                        };
                        if ui.add(Capsule::new(&mut patch.pole_lp[i], &lbl)).changed() {
                            let base = (8 + i * 2) as u8;
                            self.shared.send(Control::ControlChange {
                                cc: 88,
                                value: if patch.pole_lp[i] { base } else { base + 1 },
                            });
                            patch_changed = true;
                        }
                    }
                    ui.add_space(12.0);
                    let mut slope_idx = usize::from(patch.filter_4pole);
                    if ui
                        .add(
                            Segment::new(&mut slope_idx, &["2-POLE (12DB)", "4-POLE (24DB)"])
                                .caption("MODE"),
                        )
                        .changed()
                    {
                        // Hardware 0x43<4>: 0 = 4-Pole (CC 88 = 16), 1 = 2-Pole (CC 88 = 17).
                        patch.filter_4pole = slope_idx == 1;
                        self.shared.send(Control::ControlChange {
                            cc: 88,
                            value: if patch.filter_4pole { 16 } else { 17 },
                        });
                        patch_changed = true;
                    }
                });
            },
        );

        if patch_changed {
            self.persist_patch_only(patch);
        }

        // Row 1: Main X-Pole Filter Controls (5 Medium knobs)
        let fmt_morph = |v: i32| match v {
            0 => "SCENE 1".to_owned(),
            127 => "SCENE 2".to_owned(),
            _ => format!("{}%", v * 100 / 127),
        };
        let row1: [(&str, usize, FmtFn<'_>); 5] = [
            ("CUTOFF", 0, None),
            ("RESONANCE", 1, None),
            ("MORPH", 2, Some(&fmt_morph)),
            ("ENV 1 AMT", 3, None),
            ("KEY TRACK", 25, None),
        ];
        for (i, (lbl, idx, fmt)) in row1.into_iter().enumerate() {
            let cx = x0 + span * (i as f32 + 0.5) / 5.0;
            at(
                ui,
                Rect::from_center_size(pos2(cx, 540.0), vec2(178.0, 152.0)),
                |ui| {
                    ui.vertical_centered(|ui| {
                        self.set_param_knob_fmt(
                            ui,
                            setter,
                            self.params.cc_slot(idx),
                            PARAM_CC[idx],
                            lbl,
                            "",
                            stored_cc[idx],
                            KnobSize::Medium,
                            false,
                            fmt,
                        );
                    });
                },
            );
        }

        self.draw_scene_buttons(ui, pos2(x0 + span * 0.5, 610.0), x1, is_multi);

        at(
            ui,
            Rect::from_min_max(pos2(x0, 640.0), pos2(x1, 642.0)),
            rule,
        );
        at(
            ui,
            Rect::from_min_size(pos2(x0, 654.0), vec2(440.0, 22.0)),
            |ui| {
                ui.add(Label::section("INDEPENDENT POLE CUTOFF OFFSETS"));
            },
        );

        // Row 2: Pole 1..4 Offsets (4 Medium knobs)
        let row2: [(&str, usize); 4] = [
            ("POLE 1", 21),
            ("POLE 2", 22),
            ("POLE 3", 23),
            ("POLE 4", 24),
        ];
        for (i, (lbl, idx)) in row2.into_iter().enumerate() {
            let cx = x0 + span * (i as f32 + 0.5) / 4.0;
            at(
                ui,
                Rect::from_center_size(pos2(cx, 756.0), vec2(178.0, 148.0)),
                |ui| {
                    ui.vertical_centered(|ui| {
                        self.set_param_knob(
                            ui,
                            setter,
                            self.params.cc_slot(idx),
                            PARAM_CC[idx],
                            lbl,
                            "",
                            stored_cc[idx],
                            KnobSize::Medium,
                        );
                    });
                },
            );
        }
    }

    /// The Scene buttons of the panel, under the MORPH knob, and what they are for up to `right`.
    fn draw_scene_buttons(&mut self, ui: &mut Ui, center: Pos2, right: f32, is_multi: bool) {
        const SIZE: [f32; 2] = [164.0, 34.0];
        const GAP: f32 = 12.0;

        let [width, height] = SIZE;
        let buttons = Rect::from_center_size(center, vec2(2.0 * width + GAP, height));
        at(ui, buttons, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for (scene, name) in [(Scene::One, "SCENE 1"), (Scene::Two, "SCENE 2")] {
                    let label = format!("REC {name}");
                    let button = Button::new(&label).width(width).height(height);
                    if ui.add(button).clicked() {
                        self.notice = Some(if is_multi {
                            ("SCENES ARE FOR SINGLE MODE".to_owned(), true)
                        } else {
                            self.shared.send(Control::RecordScene(scene));
                            (format!("FILTER RECORDED AS {name}"), false)
                        });
                    }
                }
            });
        });

        let hint = if is_multi {
            "SCENES ARE FOR SINGLE MODE"
        } else if self.shared.playing_scenes().is_some() {
            "STORE SAVES BOTH SCENES WITH THE PATCH"
        } else {
            "SET THE FILTER, RECORD A SCENE, TURN MORPH"
        };
        let left = buttons.right() + 24.0;
        let area = Rect::from_min_max(pos2(left, center.y - 8.0), pos2(right, center.y + 12.0));
        at(ui, area, |ui| {
            ui.add(Label::sub(hint));
        });
    }
}
