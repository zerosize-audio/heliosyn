//! Filter Morph: the two scenes that MORPH moves the filter between.
//!
//! On the hardware the buttons Scene 1 and Scene 2 (`0x4C34`, `0x4C65`) record the filter into the
//! RAM of the OS, and MORPH (`0x5050`) sets it to something between the two. Loading a Single
//! records its own filter as both, so MORPH does nothing until one is recorded anew, and no Single
//! holds them.

/// The levels that morph, as their word in a Single, which is also their CV channel, and their CC.
const LEVELS: [(usize, u8); 10] = [
    (0x13, 14), // cutoff
    (0x14, 55), // poles 1 to 4
    (0x15, 56),
    (0x16, 57),
    (0x17, 58),
    (0x18, 52), // envelope 1 to the cutoff
    (0x19, 15), // resonance
    (0x0B, 44), // envelope 1: attack, decay, sustain
    (0x0C, 45),
    (0x0D, 46),
];
/// The word whose high byte holds the filter's switches (latch `0x43`).
const SWITCHES_WORD: usize = 0x20;
/// Its bits for the filter: poles 1 to 4 are low-pass, and the output is behind pole 2.
const SWITCHES: u8 = 0x1F;
/// The word whose low byte holds the position of MORPH.
const POSITION_WORD: usize = 0x25;

/// Everything about the filter that MORPH changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FilterState {
    levels: [u8; LEVELS.len()],
    switches: u8,
}

impl FilterState {
    /// Length of [`Self::to_bytes`].
    pub const BYTES: usize = LEVELS.len() + 1;

    /// The filter of a Single.
    #[must_use]
    pub fn of(single: &[u16; 64]) -> Self {
        Self {
            levels: LEVELS.map(|(word, _)| single[word].to_le_bytes()[0]),
            switches: single[SWITCHES_WORD].to_le_bytes()[1] & SWITCHES,
        }
    }

    /// Puts this filter into a Single.
    pub fn put_into(&self, single: &mut [u16; 64]) {
        for ((word, _), level) in LEVELS.into_iter().zip(self.levels) {
            single[word] = single[word] & 0xFF00 | u16::from(level);
        }
        let [low, high] = single[SWITCHES_WORD].to_le_bytes();
        single[SWITCHES_WORD] = u16::from_le_bytes([low, high & !SWITCHES | self.switches]);
    }

    /// The levels in the order of the OS's registers, then the switches.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::BYTES] {
        let mut bytes = [self.switches; Self::BYTES];
        bytes[..LEVELS.len()].copy_from_slice(&self.levels);
        bytes
    }

    #[must_use]
    pub fn from_bytes(bytes: [u8; Self::BYTES]) -> Self {
        let [levels @ .., switches] = bytes;
        Self {
            levels,
            switches: switches & SWITCHES,
        }
    }

    #[must_use]
    pub const fn cutoff(&self) -> u8 {
        self.levels[0]
    }

    #[must_use]
    pub const fn resonance(&self) -> u8 {
        self.levels[6]
    }

    /// The cutoff offsets of the poles.
    #[must_use]
    pub fn poles(&self) -> [u8; 4] {
        std::array::from_fn(|p| self.levels[1 + p])
    }

    /// Which poles are low-pass; the others are high-pass.
    #[must_use]
    pub fn low_pass(&self) -> [bool; 4] {
        std::array::from_fn(|p| self.switches >> p & 1 == 1)
    }

    /// Whether the output is behind the fourth pole rather than the second.
    #[must_use]
    pub const fn is_four_pole(&self) -> bool {
        self.switches & 0x10 == 0
    }
}

/// One of the two scenes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scene {
    /// MORPH fully to the left.
    One,
    /// MORPH fully to the right.
    Two,
}

/// The two recorded scenes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Morph {
    pub one: FilterState,
    pub two: FilterState,
}

impl Morph {
    /// Whether MORPH changes anything.
    #[must_use]
    pub fn is_recorded(&self) -> bool {
        self.one != self.two
    }

    /// The filter at `position`, exactly as the OS computes it (`0x5066..=0x5117`). The switches
    /// change halfway.
    #[must_use]
    fn at(&self, position: u8) -> FilterState {
        let way = |a: u8, b: u8| {
            let part = |span: u8| u16::from(span) * u16::from(position) / 256;
            #[allow(clippy::cast_possible_truncation)] // less than the span
            if b > a {
                a + part(b - a) as u8
            } else {
                a - part(a - b) as u8
            }
        };
        FilterState {
            levels: std::array::from_fn(|i| way(self.one.levels[i], self.two.levels[i])),
            switches: if position & 0x80 == 0 {
                self.one.switches
            } else {
                self.two.switches
            },
        }
    }
}

/// What the filter of the current Single is set to, without what velocity adds, and what the OS
/// still has to hear of it.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Tracker {
    pub now: FilterState,
    pub morph: Morph,
    pub position: u8,
    pub due: Due,
}

/// What the OS has to take over, in this order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Due {
    pub scenes: bool,
    /// The filter has to move to the position between them.
    pub position: bool,
    /// The levels that were changed after MORPH was moved.
    pub levels: bool,
    pub switches: bool,
}

impl Due {
    pub(crate) const fn any(self) -> bool {
        self.scenes || self.position || self.levels || self.switches
    }
}

impl Tracker {
    /// The OS loads `single`, for which `morph` was recorded.
    pub(crate) fn load(&mut self, single: &[u16; 64], morph: Option<Morph>) {
        let now = FilterState::of(single);
        *self = Self {
            now,
            morph: Morph { one: now, two: now },
            position: single[POSITION_WORD].to_le_bytes()[0],
            due: Due::default(),
        };
        if let Some(morph) = morph.filter(Morph::is_recorded) {
            self.morph = morph;
            self.tell_all();
        }
    }

    /// Records the filter as it is. MORPH stays where it is, and so does the sound.
    pub(crate) fn record(&mut self, scene: Scene) {
        match scene {
            Scene::One => self.morph.one = self.now,
            Scene::Two => self.morph.two = self.now,
        }
        self.due.scenes = true;
    }

    fn tell_all(&mut self) {
        self.due = Due {
            scenes: true,
            position: true,
            levels: true,
            switches: true,
        };
    }

    /// Follows a control change that the OS receives.
    pub(crate) fn control_change(&mut self, cc: u8, value: u8) {
        const MORPH: u8 = 61;
        const SWITCH: u8 = 88;
        let level = value << 1;
        match (cc, value) {
            (MORPH, _) => {
                self.position = level;
                self.now = self.morph.at(level);
                // The OS receives this before it is told of the new scenes.
                if self.due.scenes {
                    self.tell_all();
                }
            }
            // Low-pass is the even value for a pole, and the 4-pole output for the last switch.
            (SWITCH, 8..=17) => {
                let bit = (value - 8) / 2;
                self.switch(1 << bit, (value & 1 == 0) == (bit < 4));
            }
            _ => {
                if let Some(i) = LEVELS.iter().position(|(_, known)| *known == cc) {
                    self.now.levels[i] = level;
                }
            }
        }
    }

    /// Follows an edit that changes the bits `changed` of a Single to those of `single`.
    pub(crate) fn edit(&mut self, single: u16, changed: u16) {
        let [bits, changed] = [single, changed].map(|word| word.to_le_bytes()[1] & SWITCHES);
        for bit in (0..5).map(|b| 1 << b).filter(|bit| changed & bit != 0) {
            self.switch(bit, bits & bit != 0);
        }
    }

    fn switch(&mut self, bit: u8, on: bool) {
        self.now.switches = self.now.switches & !bit | if on { bit } else { 0 };
        // After a morph the latches of the OS may hold the other scene's switches.
        self.due.switches |= self.morph.is_recorded();
    }

    /// The levels, as (CV channel, value), that are not what MORPH gives.
    pub(crate) fn changed_levels(&self) -> impl Iterator<Item = (usize, u8)> {
        let given = self.morph.at(self.position).levels;
        let now = self.now.levels;
        (0..LEVELS.len())
            .filter(move |&i| now[i] != given[i])
            .map(move |i| (LEVELS[i].0, now[i]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(level: u8, switches: u8) -> FilterState {
        FilterState {
            levels: [level; 10],
            switches,
        }
    }

    #[test]
    fn a_state_survives_a_single_and_its_bytes() {
        let bytes = std::array::from_fn(|i| 10 + i as u8);
        let state = FilterState::from_bytes(bytes);
        assert_eq!(state.to_bytes(), bytes);
        let mut single = [0xA5C3; 64];
        state.put_into(&mut single);
        assert_eq!(FilterState::of(&single), state);
        assert_eq!(single[0x13], 0xA50A, "only the low byte is the level");
        assert_eq!(single[0x20], 0xB4C3, "only the filter's switches change");
    }

    #[test]
    fn morph_does_nothing_until_a_scene_is_recorded() {
        let mut t = Tracker::default();
        let mut single = [0; 64];
        state(100, 0x0F).put_into(&mut single);
        t.load(&single, None);
        t.control_change(61, 90);
        assert_eq!((t.now, t.due), (state(100, 0x0F), Due::default()));
        t.control_change(14, 20);
        t.record(Scene::Two);
        assert_eq!((t.now.cutoff(), t.position), (40, 180), "nothing moves");
        t.control_change(61, 0);
        assert_eq!(t.now.cutoff(), 100);
        t.control_change(61, 64);
        assert_eq!(t.now.cutoff(), 70);
    }

    #[test]
    fn switches_follow_their_cc_and_change_halfway() {
        let mut t = Tracker {
            morph: Morph {
                one: state(0, 0x0F),
                two: state(0, 0x10),
            },
            ..Tracker::default()
        };
        t.control_change(61, 63);
        assert!(t.now.is_four_pole() && t.now.low_pass() == [true; 4]);
        t.control_change(61, 64);
        assert!(!t.now.is_four_pole() && t.now.low_pass() == [false; 4]);
        t.control_change(88, 10); // pole 2 low-pass
        t.control_change(88, 16); // 4-pole
        assert!(t.now.is_four_pole());
        assert_eq!(t.now.low_pass(), [false, true, false, false]);
        assert!(t.due.switches);
    }
}
