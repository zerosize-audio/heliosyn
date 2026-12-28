//! The scenes of Filter Morph next to a preset, which has no room for them.

use heliosyn_core::morph::{FilterState, Morph};
use serde::{Deserialize, Serialize};

/// A Single with the scenes recorded for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Single {
    pub words: [u16; 64],
    pub morph: Option<Morph>,
}

impl From<[u16; 64]> for Single {
    fn from(words: [u16; 64]) -> Self {
        Self { words, morph: None }
    }
}

/// The scenes in a DAW project, and the filter as it was between them: MORPH moves it without the
/// knobs of the filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedScenes {
    one: [u8; FilterState::BYTES],
    two: [u8; FilterState::BYTES],
    now: [u8; FilterState::BYTES],
}

impl SavedScenes {
    #[must_use]
    pub fn new(morph: Morph, now: FilterState) -> Self {
        Self {
            one: morph.one.to_bytes(),
            two: morph.two.to_bytes(),
            now: now.to_bytes(),
        }
    }

    #[must_use]
    pub fn morph(&self) -> Morph {
        Morph {
            one: FilterState::from_bytes(self.one),
            two: FilterState::from_bytes(self.two),
        }
    }

    /// The filter as it is heard.
    #[must_use]
    pub fn now(&self) -> FilterState {
        FilterState::from_bytes(self.now)
    }

    /// The Single whose knobs are at `words`, as it is heard.
    #[must_use]
    pub fn single(scenes: Option<Self>, mut words: [u16; 64]) -> Single {
        if let Some(scenes) = &scenes {
            scenes.now().put_into(&mut words);
        }
        Single {
            words,
            morph: scenes.map(|s| s.morph()),
        }
    }
}

/// Manufacturer ID for non-commercial use, then whose message it is and its version. The hardware
/// and other programs skip it.
const HEAD: [u8; 6] = [0xF0, 0x7D, b'S', b'B', b'M', 1];

/// The message that gives the Single in `slot` of the preset dump before it its scenes.
#[must_use]
pub fn to_sysex(slot: u8, morph: &Morph) -> Vec<u8> {
    let states = [morph.one, morph.two].map(|state| state.to_bytes());
    let bytes = [slot].into_iter().chain(states.into_iter().flatten());
    let payload = bytes.flat_map(|b| [b >> 7, b & 0x7F]);
    HEAD.into_iter().chain(payload).chain([0xF7]).collect()
}

/// Reads what [`to_sysex`] wrote.
#[must_use]
pub fn from_sysex(message: &[u8]) -> Option<(u8, Morph)> {
    let payload = message.strip_prefix(&HEAD)?.strip_suffix(&[0xF7])?;
    let mut bytes = payload
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[msb, low]| msb << 7 | low);
    if payload.len() != 2 * (1 + 2 * FilterState::BYTES) {
        return None;
    }
    let slot = bytes.next()?;
    let mut state = || {
        let bytes = std::array::from_fn(|_| bytes.next().unwrap_or_default());
        FilterState::from_bytes(bytes)
    };
    let (one, two) = (state(), state());
    Some((slot, Morph { one, two }))
}
