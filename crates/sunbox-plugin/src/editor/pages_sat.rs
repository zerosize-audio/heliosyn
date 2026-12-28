//! The `SAT` page: a saturator behind the synth, with a curve, its harmonics and two meters.

#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

use std::f64::consts::TAU;

use nih_plug::prelude::{IntParam, Param, ParamSetter};
use nih_plug_egui::egui::{Rect, Ui, pos2, vec2};
use polysat::{Config, Curve, Params as Settings};
use zerosize_ui::{Bar, Capsule, DotGraph, Knob, KnobSize, Label, Segment, Type, metrics, rule};

use super::EditorUi;
use super::widgets::at;
use crate::saturation::{ChannelParams, Kind, Knee, Reading, SaturationMeters, SaturationParams};

const HARMONICS: usize = 12;
const GRAPH_H: f32 = 210.0;
const GRAPH_GAP: f32 = 48.0;
/// The bottom of the graph of harmonics, in dB below the fundamental.
const FLOOR_DB: f64 = 80.0;
/// The level that the harmonics are shown for while nothing plays: a single note.
const RESTING_INPUT: f64 = 0.27;
/// How fast the meters fall, in dB per second.
const FALL_DB: f32 = 24.0;

/// What the `SAT` page remembers between frames.
#[derive(Default)]
pub(super) struct SatView {
    /// Whether the knobs and graphs are those of the side.
    editing_side: bool,
    channels: [Reading; 2],
    no_side: bool,
}

impl SatView {
    /// Reads the meters. Peaks fall slowly, because a frame may come between two blocks.
    fn update(&mut self, meters: &SaturationMeters, dt: f32) {
        let fall = FALL_DB * dt;
        for (i, shown) in self.channels.iter_mut().enumerate() {
            let new = meters.take(i);
            *shown = Reading {
                input: new.input.max(shown.input * 10_f32.powf(-fall / 20.0)),
                levelling_db: new.levelling_db.max(shown.levelling_db - fall),
                make_up_db: new.make_up_db,
            };
        }
        // Between notes there is nothing to compare, so the answer stays.
        let [mid, side] = self.channels.map(|channel| channel.input);
        if mid.max(side) > 0.001 {
            self.no_side = side < 0.01 * mid;
        }
    }
}

/// The curve that the graphs show.
enum Shape {
    Polynomial(Curve),
    /// Each of three bands has the same one.
    Tanh,
}

impl Shape {
    fn new(params: &SaturationParams, settings: &Settings) -> Self {
        match params.kind.value() {
            Kind::Polysat => {
                let order = params.knee.value().order();
                Self::Polynomial(Curve::new(order, settings.odd, settings.even))
            }
            Kind::Tanh | Kind::TanhBands => Self::Tanh,
        }
    }

    /// What a driven input becomes. The polynomial is flat outside its range.
    fn eval(&self, x: f64) -> f64 {
        match self {
            Self::Polynomial(curve) => curve.eval(x.clamp(-curve.range(), curve.range())),
            Self::Tanh => x.tanh(),
        }
    }

    fn top(&self) -> f64 {
        self.eval(f64::MAX).max(-self.eval(f64::MIN))
    }

    /// The peak at which a steady sine, driven to `peak`, meets the curve: polysat's leveller
    /// holds a loud one its margin below the top of the range.
    fn held(&self, peak: f64) -> f64 {
        match self {
            Self::Polynomial(curve) => {
                let top = curve.range() * 10_f64.powf(-Config::new(48_000.0).margin_db / 20.0);
                peak * (1.0 + (peak / top).powi(8)).powf(-0.125)
            }
            Self::Tanh => peak,
        }
    }
}

/// The output for each input of -0.5 to 0.5, as part of the graph's width and height.
fn transfer(shape: &Shape, settings: &Settings) -> Vec<[f32; 2]> {
    let drive = 10_f64.powf(settings.drive_db / 20.0);
    let top = shape.top();
    (0..=200)
        .map(|i| {
            let x = f64::from(i) / 200.0 - 0.5;
            let wet = shape.eval(drive * x) / top;
            let y = 2.0 * x + settings.balance * (wet - 2.0 * x);
            [(x + 0.5) as f32, (0.5 + 0.46 * y) as f32]
        })
        .collect()
}

/// The harmonics that a sine of this peak gets, in dB relative to the fundamental.
fn harmonics(shape: &Shape, settings: &Settings, peak: f64, make_up_db: f64) -> [f64; HARMONICS] {
    // Enough for a square wave, which is what `tanh` makes of a loud sine.
    const STEPS: usize = 256;
    let gain = |db: f64| 10_f64.powf(db / 20.0);
    let drive = gain(settings.drive_db);
    let level = shape.held(drive * peak);
    let wet = settings.balance * gain(make_up_db) / drive;
    let phase = |i: usize| TAU * i as f64 / STEPS as f64;
    let wave: [f64; STEPS] = std::array::from_fn(|i| {
        let sine = phase(i).sin();
        wet * shape.eval(level * sine) + (1.0 - settings.balance) * peak * sine
    });
    let size = |harmonic: usize| {
        let (sin, cos) = wave.iter().enumerate().fold((0.0, 0.0), |(s, c), (i, y)| {
            let angle = phase(harmonic * i % STEPS);
            (s + y * angle.sin(), c + y * angle.cos())
        });
        f64::hypot(sin, cos)
    };
    let fundamental = size(1);
    std::array::from_fn(|i| 20.0 * (size(i + 1) / fundamental).max(1e-9).log10())
}

/// Thin vertical bars, drawn as one line for a [`DotGraph`].
fn comb(levels_db: &[f64; HARMONICS]) -> Vec<[f32; 2]> {
    let mut points = vec![[0.0, 0.0]];
    for (i, db) in levels_db.iter().enumerate() {
        let x = (i as f32 + 0.5) / HARMONICS as f32;
        let y = 0.96 * (1.0 + db / FLOOR_DB).clamp(0.0, 1.0) as f32;
        points.extend([
            [x - 0.0005, 0.0],
            [x - 0.0005, y],
            [x + 0.0005, y],
            [x + 0.0005, 0.0],
        ]);
    }
    points.push([1.0, 0.0]);
    points
}

fn set<P: Param>(setter: &ParamSetter, param: &P, value: P::Plain) {
    setter.begin_set_parameter(param);
    setter.set_parameter(param, value);
    setter.end_set_parameter(param);
}

fn param_knob(ui: &mut Ui, setter: &ParamSetter, param: &IntParam, label: &str, salt: bool) {
    let range = param.preview_plain(0.0)..=param.preview_plain(1.0);
    let signed = *range.start() < 0;
    let off = label == "KEEP LOWS";
    let format = move |value: i32| {
        if off && value == 0 {
            "OFF".to_owned()
        } else {
            param.normalized_value_to_string(param.preview_normalized(value), true)
        }
    };
    let mut value = param.value();
    let response = ui.add(
        Knob::new(&mut value, range)
            .label(label)
            .size(KnobSize::Medium)
            .stored(param.default_plain_value())
            .signed(signed)
            .format(&format)
            .id_salt((label, salt)),
    );
    if response.drag_started() {
        setter.begin_set_parameter(param);
    }
    if response.changed() {
        if response.dragged() {
            setter.set_parameter(param, value);
        } else {
            set(setter, param, value);
        }
    }
    if response.drag_stopped() {
        setter.end_set_parameter(param);
    }
}

/// A bar with its value in dB, above a graph that ends at `right`.
fn meter(ui: &mut Ui, right: f32, label: &str, part: f32, accent: bool, db: f32) {
    let size = vec2(270.0, 24.0);
    at(
        ui,
        Rect::from_min_size(pos2(right - size.x, 170.0), size),
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                ui.add(Label::caption(label));
                ui.add(
                    Bar::new(part.clamp(0.0, 1.0))
                        .size(100.0, 4.0)
                        .accent(accent),
                );
                // Without a sign for what rounds to zero.
                let db = (db * 10.0).round() / 10.0 + 0.0;
                ui.add(Label::caption(&format!("{db:+.1} DB")));
            });
        },
    );
}

impl EditorUi {
    pub(super) fn draw_sat(&mut self, ui: &mut Ui, plate: Rect, setter: &ParamSetter) {
        self.sat
            .update(&self.shared.saturation, ui.input(|i| i.stable_dt));
        let params = &self.params.saturation;
        let x0 = plate.left() + metrics::SPACE_10;
        let x1 = plate.right() - metrics::SPACE_10;
        let span = x1 - x0;

        at(
            ui,
            Rect::from_min_size(pos2(x0, 88.0), vec2(span, 60.0)),
            |ui| {
                ui.add(Label::title("SATURATION").style(Type::TITLE.sized(36.0)));
                ui.add(Label::sub(
                    "SATURATOR AFTER THE SYNTH'S OUTPUT · NOT PART OF THE HARDWARE",
                ));
            },
        );
        let mut on = params.on.value();
        at(
            ui,
            Rect::from_min_size(pos2(x1 - 172.0, 94.0), vec2(172.0, 40.0)),
            |ui| {
                if ui.add(Capsule::new(&mut on, "SATURATION")).changed() {
                    set(setter, &params.on, on);
                }
            },
        );

        let mid_side = params.mid_side.value();
        let channel = usize::from(mid_side && self.sat.editing_side);
        let knobs: &ChannelParams = [&params.main, &params.side][channel];
        let reading = self.sat.channels[channel];
        let settings = knobs.settings();
        let polysat = params.kind.value() == Kind::Polysat;
        let shape = Shape::new(params, &settings);

        ui.scope(|ui| {
            if !on {
                ui.disable();
                ui.set_opacity(0.35);
            }
            at(
                ui,
                Rect::from_min_size(pos2(x1 - 470.0, 100.0), vec2(290.0, 30.0)),
                |ui| {
                    let mut mode = usize::from(mid_side);
                    if ui
                        .add(Segment::new(&mut mode, &["STEREO", "MID/SIDE"]))
                        .changed()
                    {
                        set(setter, &params.mid_side, mode == 1);
                    }
                },
            );

            let input = f64::from(reading.input);
            let playing = input > 0.001;
            let width = (span - GRAPH_GAP) / 2.0;
            let harmonics_x = x0 + width + GRAPH_GAP;
            let curve_title = match params.kind.value() {
                Kind::TanhBands => "CURVE OF EACH BAND",
                Kind::Polysat | Kind::Tanh => "CURVE",
            };
            for (x, title) in [(x0, curve_title), (harmonics_x, "HARMONICS")] {
                at(
                    ui,
                    Rect::from_min_size(pos2(x, 172.0), vec2(width, 20.0)),
                    |ui| {
                        ui.add(Label::section(title));
                    },
                );
            }
            at(
                ui,
                Rect::from_min_size(pos2(x0, 202.0), vec2(width, 250.0)),
                |ui| {
                    let points = transfer(&shape, &settings);
                    let mut graph = DotGraph::new(&points).size(width, GRAPH_H).rows(5).axis(&[
                        (0.0, "-0.5"),
                        (0.5, "INPUT"),
                        (1.0, "+0.5"),
                    ]);
                    if playing {
                        graph = graph.marker((0.5 + reading.input).min(1.0));
                    }
                    ui.add(graph);
                },
            );
            at(
                ui,
                Rect::from_min_size(pos2(harmonics_x, 202.0), vec2(width, 250.0)),
                |ui| {
                    let peak = if playing { input } else { RESTING_INPUT };
                    let levels = harmonics(&shape, &settings, peak, f64::from(reading.make_up_db));
                    let names: [String; HARMONICS] = std::array::from_fn(|i| (i + 1).to_string());
                    let axis: [(f32, &str); HARMONICS] = std::array::from_fn(|i| {
                        ((i as f32 + 0.5) / HARMONICS as f32, names[i].as_str())
                    });
                    ui.add(
                        DotGraph::new(&comb(&levels))
                            .size(width, GRAPH_H)
                            .rows(5)
                            .axis(&axis),
                    );
                },
            );

            at(
                ui,
                Rect::from_min_size(pos2(x0, 466.0), vec2(span, 40.0)),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        let mut kind = params.kind.value() as usize;
                        if ui
                            .add(
                                Segment::new(&mut kind, &["POLYSAT", "TANH", "TANH 3-BAND"])
                                    .caption("TYPE"),
                            )
                            .changed()
                        {
                            set(setter, &params.kind, Kind::ALL[kind]);
                        }
                        ui.add_space(14.0);
                        if mid_side {
                            let mut edit = channel;
                            ui.add(Segment::new(&mut edit, &["MID", "SIDE"]).caption("EDIT"));
                            self.sat.editing_side = edit == 1;
                            ui.add_space(14.0);
                        }
                        if polysat {
                            let mut knee = params.knee.value() as usize;
                            if ui
                                .add(
                                    Segment::new(&mut knee, &["SOFT", "MEDIUM", "HARD"])
                                        .caption("KNEE"),
                                )
                                .changed()
                            {
                                set(setter, &params.knee, Knee::ALL[knee]);
                            }
                        }
                    });
                },
            );
            let make_up = reading.make_up_db;
            meter(ui, x1, "MAKE-UP", make_up / 36.0, false, make_up);
            if polysat {
                let taken = reading.levelling_db;
                meter(ui, x0 + width, "LEVELLER", taken / 20.0, true, -taken);
            }
            if mid_side && self.sat.no_side {
                at(
                    ui,
                    Rect::from_min_size(pos2(x1 - 470.0, 136.0), vec2(290.0, 18.0)),
                    |ui| {
                        ui.add(Label::caption("NO SIDE SIGNAL"));
                    },
                );
            }

            at(
                ui,
                Rect::from_min_max(pos2(x0, 682.0), pos2(x1, 684.0)),
                rule,
            );
            // ODD, EVEN and KEEP LOWS are the polynomial's alone.
            let rows = [
                (
                    598.0,
                    [
                        ("DRIVE", &knobs.drive, true),
                        ("ODD", &knobs.odd, polysat),
                        ("EVEN", &knobs.even, polysat),
                    ],
                ),
                (
                    778.0,
                    [
                        ("KEEP LOWS", &knobs.keep_lows, polysat),
                        ("MIX", &knobs.mix, true),
                        ("OUTPUT", &knobs.output, true),
                    ],
                ),
            ];
            for (y, row) in rows {
                for (i, &(label, param, works)) in row.iter().enumerate() {
                    let x = x0 + span * (i as f32 + 0.5) / row.len() as f32;
                    at(
                        ui,
                        Rect::from_center_size(pos2(x, y), vec2(178.0, 152.0)),
                        |ui| {
                            if !works {
                                ui.disable();
                                ui.set_opacity(0.25);
                            }
                            ui.vertical_centered(|ui| {
                                param_knob(ui, setter, param, label, channel == 1);
                            });
                        },
                    );
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use polysat::Order;

    #[test]
    fn the_graph_shows_the_harmonics_of_the_curve() {
        let settings = Settings {
            drive_db: 24.0,
            ..Settings::default()
        };
        // For quiet sounds the softest curve is x - x^3, so the third harmonic is a^2 / 4.
        let soft = Shape::Polynomial(Curve::new(Order::Three, 1.0, 0.0));
        let levels = harmonics(&soft, &settings, 0.005, 5.0);
        let a = 0.005 * 10_f64.powf(24.0 / 20.0);
        let third = 20.0 * (a.powi(2) / 4.0).log10();
        assert!(levels[0].abs() < 1e-9);
        assert!((levels[2] - third).abs() < 0.1, "{} {third}", levels[2]);
        assert!(levels[1] < -100.0, "no even harmonics without EVEN");

        let shifted = Shape::Polynomial(Curve::new(Order::Fifteen, 1.0, 0.3));
        assert!(harmonics(&shifted, &settings, 0.3, 0.0)[1] > -40.0);
        let dry = Settings {
            balance: 0.0,
            ..settings
        };
        assert!(harmonics(&shifted, &dry, 0.3, 0.0)[1] < -100.0);
    }

    #[test]
    fn tanh_turns_a_loud_sine_into_a_square() {
        let settings = Settings {
            drive_db: 36.0,
            ..Settings::default()
        };
        let levels = harmonics(&Shape::Tanh, &settings, 1.0, 30.0);
        for (i, level) in levels.iter().enumerate().step_by(2) {
            let square = -20.0 * (i as f64 + 1.0).log10();
            assert!((level - square).abs() < 0.5, "{}: {level}", i + 1);
        }
        assert!(levels[1] < -100.0);
        // Quiet, it is x - x^3 / 3: a third harmonic of a^2 / 12.
        let a = 0.001 * 10_f64.powf(36.0 / 20.0);
        let third = harmonics(&Shape::Tanh, &settings, 0.001, 0.0)[2];
        assert!((third - 20.0 * (a * a / 12.0).log10()).abs() < 0.1);
    }

    #[test]
    fn a_missing_side_is_noticed_while_something_plays() {
        let reading = |input| Reading {
            input,
            ..Reading::default()
        };
        let silence = SaturationMeters::default();
        let mut view = SatView {
            channels: [reading(0.5), reading(0.001)],
            ..SatView::default()
        };
        view.update(&silence, 0.01);
        assert!(view.no_side);
        view.update(&silence, 60.0);
        assert!(view.no_side, "it stays between notes");
        view.channels = [reading(0.5), reading(0.1)];
        view.update(&silence, 0.01);
        assert!(!view.no_side);
    }
}
