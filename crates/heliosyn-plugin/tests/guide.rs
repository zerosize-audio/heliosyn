//! The user guide, `docs/index.html`, names what the editor shows, in the editor's colours.

use heliosyn_plugin::HELIOSYN_SKIN;
use heliosyn_plugin::editor::{
    GUIDE_CONTROLLERS, GUIDE_MULTI, GUIDE_SECTIONS, GUIDE_START, LFO_WAVE_LABELS, OCTAVE_LABELS,
    ROUTING_DEST_LABELS, ROUTING_MOD_LABELS, ROUTING_SRC1_LABELS, ROUTING_SRC2_LABELS, TAB_NAMES,
};
use heliosyn_plugin::igfx_map::IGFX_SCOPES;
use heliosyn_plugin::params::{HeliosynParams, NUM_CC_PARAMS, PARAM_CC};
use heliosyn_plugin::patch_model::{
    ARP_DIRECTION_LABELS, ARP_LENGTH_LABELS, CV_DEST_NAMES, GLIDE_MODE_LABELS, KEY_MODE_LABELS,
    MOD_CURVE_LABELS,
};
use nice_plug::prelude::Param;

const PAGE: &str = include_str!("../../../docs/index.html");
const STYLES: &str = include_str!("../../../docs/help/help.css");

/// The part of the page with this id.
fn section(id: &str) -> &'static str {
    let (_, rest) = PAGE
        .split_once(&format!("<section id=\"{id}\">"))
        .unwrap_or_else(|| panic!("the guide has no section {id}"));
    rest.split_once("</section>").map_or(rest, |(own, _)| own)
}

/// Asserts that the section `id` has all `parts`.
fn has(id: &str, parts: impl IntoIterator<Item = String>) {
    let text = section(id);
    let missing: Vec<_> = parts.into_iter().filter(|p| !text.contains(p)).collect();
    assert!(missing.is_empty(), "{id} lacks {missing:#?}");
}

/// The line of a table for a control with these `choices`.
fn choices(name: &str, choices: &[&str]) -> String {
    let choices = choices.join(", ").replace('&', "&amp;");
    format!("<tr><th>{name}</th><td>{choices}</td>")
}

#[test]
fn every_choice_of_the_editor_is_in_the_guide() {
    has("vco", [choices("OCTAVE", &OCTAVE_LABELS)]);
    has(
        "vco",
        KEY_MODE_LABELS.map(|mode| format!("<th>{mode}</th>")),
    );
    has(
        "vco",
        GLIDE_MODE_LABELS.map(|mode| format!("<b>{mode}</b>")),
    );
    has("lfos", [choices("SHAPE", &LFO_WAVE_LABELS)]);
    has(
        "arpeggiator",
        [
            choices("STEP", &ARP_LENGTH_LABELS),
            choices("DIRECTION", &ARP_DIRECTION_LABELS),
        ],
    );
    has("controllers", [choices("CURVE", &MOD_CURVE_LABELS)]);
    has("random", [choices("SCOPE", &IGFX_SCOPES)]);
    has(
        "routing",
        [
            ROUTING_SRC1_LABELS,
            ROUTING_SRC2_LABELS,
            ROUTING_MOD_LABELS,
            ROUTING_DEST_LABELS,
        ]
        .map(|labels| format!("<ul><li>{}</li></ul>", labels.join("</li><li>"))),
    );
    // Without their numbers.
    has(
        "controllers",
        CV_DEST_NAMES.map(|name| name[3..].to_owned()),
    );
    has("front", TAB_NAMES.map(|tab| format!(">{tab}</text>")));
}

#[test]
fn every_midi_controller_is_in_the_guide() {
    let params = HeliosynParams::default();
    let line = |cc: u8, name: &str| format!("<li><i>{cc}</i><span>{name}</span></li>");
    has(
        "midi",
        (0..NUM_CC_PARAMS).map(|i| line(PARAM_CC[i], params.cc_slot(i).name())),
    );
    has(
        "midi",
        params
            .extra_cc_params()
            .map(|(cc, param)| line(cc, param.name())),
    );
}

#[test]
fn every_link_within_the_guide_leads_somewhere() {
    for link in PAGE.split("href=\"#").skip(1) {
        let (id, _) = link.split_once('"').expect("a closed attribute");
        assert!(PAGE.contains(&format!("id=\"{id}\"")), "#{id}");
    }
}

#[test]
fn the_question_mark_leads_to_parts_of_the_guide() {
    for id in GUIDE_SECTIONS
        .into_iter()
        .chain([GUIDE_START, GUIDE_CONTROLLERS, GUIDE_MULTI])
    {
        assert!(PAGE.contains(&format!("id=\"{id}\"")), "#{id}");
    }
}

#[test]
fn the_guide_has_the_colours_of_the_editor() {
    let skin = HELIOSYN_SKIN;
    for (name, colour) in [
        ("ground", skin.ground),
        ("ink", skin.ink),
        ("accent", skin.accent),
    ] {
        let [r, g, b, _] = colour.to_array();
        let line = format!("--{name}: #{r:02x}{g:02x}{b:02x};");
        assert!(STYLES.contains(&line), "{line}");
    }
}
