# Heliosyn

[![CI](https://github.com/zerosize-audio/heliosyn/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/zerosize-audio/heliosyn/actions/workflows/ci.yml)

![The HOME page](docs/media/home.png)

Heliosyn is a VST3 and CLAP plugin, and an Audio Unit on macOS, that emulates the JoMoX SunSyn. It recreates the synth's two processors (the PIC17C44 that runs the OS and the TMS320C25 that plays the wavetables), so JoMoX's own OS boots inside it and runs the voices. The analog parts, from the VCOs to the filter and VCA, are modelled. The plugin ships none of JoMoX's code: you give it the OS update from JoMoX's website, and it runs that.

It isn't finished. The digital side runs the original code, but some analog settings, such as modulation strength and filter drive, are still estimates. Expect patches to come close to the hardware rather than match it.

## Why I made it

I always wanted to own a SunSyn, but financially it was never an option for me. The synth has a lot of analog components, and I had no unit to measure, so I scaled the controls by ear rather than against a physical device.

## Install

The easiest way is the [Zerosize Audio manager](https://github.com/zerosize-audio/manager), which installs and updates Heliosyn on macOS, Windows and Linux:

1. Download the manager from its [latest release](https://github.com/zerosize-audio/manager/releases/latest) and open it. It isn't signed, so your system warns you the first time; the manager's [README](https://github.com/zerosize-audio/manager#install) explains how to get past that.
2. Find Heliosyn in the list and press **INSTALL**.

The plugins go to your own plugin folders, so you don't need administrator rights, and the manager shows when an update is out.

### By hand

The [latest release](https://github.com/zerosize-audio/heliosyn/releases/latest) has a zip for each system, with the VST3, the CLAP and an `INSTALL.txt`. The one for macOS also has an Audio Unit (`heliosyn.component`) for Logic Pro and GarageBand. You need only the format your DAW uses.

| System | File | Put the plugins in |
| --- | --- | --- |
| macOS 11 or newer, Apple silicon or Intel | `Heliosyn-…-macos-universal.zip` | `Components` (Audio Unit), `VST3` and `CLAP` in `~/Library/Audio/Plug-Ins` |
| Windows, 64-bit | `Heliosyn-…-windows-x86_64.zip` | `C:\Program Files\Common Files\VST3` and `C:\Program Files\Common Files\CLAP` |
| Linux, x86-64 | `Heliosyn-…-linux-x86_64.zip` | `~/.vst3` and `~/.clap` |

Heliosyn was called Sunbox up to version 0.1.12, and those releases still carry that name. When you update by hand, delete the old `sunbox` plugins from the same folders; the manager does that for you. Your projects, presets and OS file carry over.

You can also [build the plugins yourself](#building).

The macOS build isn't notarized. If your DAW refuses to load it, clear the download flag of the format you use:

```sh
xattr -dr com.apple.quarantine ~/Library/Audio/Plug-Ins/Components/heliosyn.component
xattr -dr com.apple.quarantine ~/Library/Audio/Plug-Ins/VST3/heliosyn.vst3
xattr -dr com.apple.quarantine ~/Library/Audio/Plug-Ins/CLAP/heliosyn.clap
```

## Get the OS

1. Open JoMoX's [product page](https://www.jomox.de/product_details.php?lang=2&category=2&product_id=14) and look under Downloads.
2. Download OS 2.02. The file you need is `SUNOS_202.MID`; the plugin also reads it from inside a ZIP.
3. In the plugin, click **CHOOSE SUNOS_202.MID / .ZIP** on the first screen, or on the SETUP page later on. The choice is remembered for new plugin instances too.

The OS starts in well under a second. The plugin keeps its own copy, and **OPEN DATA FOLDER** on the SETUP page shows where.

## Presets and waves

The synth starts with a set of free (CC0) waves made for this project, and no factory presets. JoMoX offers both the factory presets and the factory waveset on the same page as the OS:

- **Presets:** click **IMPORT** on the PATCHES page and pick `Sun20FactPresets.mid`. It becomes a bank of 256 single and 128 multi presets.
- **Waves:** click **LOAD WAVESET .MID / .BIN** and pick `SunSyn20WaveSet.mid`. It fills banks 1 to 7 and leaves bank 8 alone. **USE CC0 DEFAULT** brings the free waves back.

Load both: many factory presets are built on the factory waves and sound wrong without them.

The ROM page also puts your own WAV files into any wave slot, and **EXPORT .BIN ROM** saves the result.

### Banks

You can keep as many banks as you like, and an import never replaces one you have. Pick several files at once if you want to. Files with a single patch are collected in a bank called SINGLES.

![The PATCHES page](docs/media/patches.png)

Click a patch to select it, and double-click it or press **LOAD** to play it. **STORE** keeps the current sound: it asks whether to replace the selected patch or add a new one to SINGLES. The arrows on HOME step through all banks in order.

**MANAGE** lists the banks, where you can open, rename, reorder, export and remove them. The banks stay on your computer and are there in every project. A project saves its sound, but a multi plays the presets of its bank, so keep the bank if you use one.

## RANDOM

RANDOM on HOME makes a new sound with a small neural network that runs on your computer. It was trained on this synth: the sounds it learned from were found by playing patches on the emulated hardware and measuring what came out. No factory presets were used.

- **TYPE** is what it makes: a bass, pad, lead, kick, hat and so on. Picking a type makes a sound of it at once. SEQUENCE makes short, steady sounds to play sequences with.
- **AMOUNT** is how far the patch moves towards the new sound. At 100% it is a whole new sound, at 20% a variation of yours.
- **SCOPE** changes only one part of the patch: OSC (the VCOs, RCOs and noise), FILTER, or MOD (the envelopes, LFOs and routings).
- **UNDO** goes back up to 32 steps, to the exact patch.

It leaves the volume, saturator, arpeggiator, MIDI controllers and pan as they are. A whole new sound also switches off glide and velocity modulation, which were set for the old one. It was trained with the built-in waves, so with [waves of your own](#presets-and-waves) its sounds come out different.

## The editor

Each part of the synth has its own page: VCO, RCO, FILTER, ENV/LFO and ROUTING. HOME has the signal path, eight main knobs and [RANDOM](#random), which makes new sounds. ANALYZER shows the spectrum, levels and waveform.

![The ROUTING page](docs/media/routing.png)

ROUTING is where most of the synth's character comes from. Four routing elements each add two sources, multiply them by a modifier and send the result to a destination, and all of them run at audio rate. Velocity and MIDI controllers have pages of their own next to them.

The filter's four poles each switch between low-pass and high-pass and have a cutoff offset of their own.

MORPH moves the filter between two settings that you record. Set the filter and press **REC SCENE 1**, change it and press **REC SCENE 2**, then turn MORPH: fully left is Scene 1, fully right is Scene 2. A scene holds the cutoff, the resonance, the pole offsets and switches, ENV 1 AMT and the attack, decay and sustain of envelope 1. A pole that is low-pass in one scene and high-pass in the other switches halfway. Scenes work in Single mode only.

The hardware forgets both scenes when you load a preset. Here **STORE** keeps them with the patch, and so do banks, exported files and projects. An exported file still starts with the standard preset dump, and the scenes follow in a message of their own. This hasn't been tried on a real SunSyn yet.

![The FILTER page](docs/media/filter.png)

ENV/LFO also has the arpeggiator, which steps in time with your DAW's tempo. An LFO with **CLK** on starts a new cycle on every note length you choose, such as each quarter note; between those points it runs at its own speed, as on the hardware.

### XMOD

The XMOD page connects Heliosyn to every other synth with [XMOD](https://github.com/zerosize-audio/mod) that runs on the same computer, also in another DAW, and to other instances of Heliosyn. The page shows them all, with everything that each one sends and takes.

Press **+ ROUTE** to connect a source to a destination. Any LFO, envelope or oscillator can move any filter, pitch, level or envelope time, up to audio rate, and what arrives is added to the knob without moving it. Heliosyn also takes audio: **AUDIO IN** goes into its filter, and **EXT IN** feeds the routing source of that name. Envelopes and LFOs are those of the voice that was played last.

Routes are saved with the project. Four macros, which your DAW can automate, are sources for all synths.

While a route moves Heliosyn, it adds a little latency, a host buffer and 4 ms, and reports it to your DAW, so notes and modulation are both on time when the song plays. Played live, it answers that much later. Without such a route nothing changes. Routes in a loop, such as two synths that move each other, stay about a buffer late, and the page shows it. Logic Pro and GarageBand may need the plugin reloaded after the first route is added or the last one removed.

### Saturation

The SAT page has a saturator behind the synth's output. The hardware has nothing like it, so it is off by default, and then the sound passes through untouched.

![The SAT page](docs/media/sat.png)

**TYPE** chooses the saturator:

- **POLYSAT**, the default, keeps its aliasing far below hearing at any DRIVE. ODD and EVEN set which harmonics it adds, KNEE how sharply it bends, and KEEP LOWS leaves everything below a frequency clean.
- **TANH** is the classic soft curve. It distorts more the harder you drive it, and at high DRIVE it aliases more too.
- **TANH 3-BAND** saturates lows, mids and highs separately, split at 300 Hz and 2.5 kHz, so a loud bass doesn't smear the treble.

DRIVE, MIX and OUTPUT work with all three; the knobs that a type doesn't use are dimmed. The loudness stays about the same however far you turn DRIVE: the plugin measures what the curve takes and gives it back.

**MID/SIDE** gives the middle and the sides of the stereo image a set of knobs each. The side's OUTPUT then works as a width control. Many patches are mono, and the page says so when there is no side to work on.

The settings are saved with the project and stay the same when you change the preset. While it's on, the saturator adds 1 to 3 ms of delay, which it reports to your DAW. Switching it on or off or changing TYPE or KNEE changes that delay, and some DAWs interrupt the sound briefly when that happens.

### Knobs and settings

Drag a knob to turn it, and hold Shift for fine steps. Double-click to type a value, or Alt-click to go back to the loaded preset's value.

**FAST MODULATION** on the SETUP page computes routings from the oscillators and noise four times per sample. That makes strong audio-rate modulation more accurate, but such patches take up to twice the CPU. It is off by default, and the setting is kept for all projects.

Behind the pages a dim 3D model of the synth turns to frame each one. The SETUP page can turn it off.

## Good to know

- An LFO sent to the VCA without an envelope as its modifier is heard even when no key is held. The manual says the hardware does this too. In the factory bank it happens with Star Time (035) and Voxy Lady (156).
- LFO DELAY only works with KEY on, because the delay starts with the note.
- The plugin is an instrument with a stereo output. The hardware's external audio input isn't there yet, so EXT IN as a routing source is silent unless a route from the XMOD page feeds it.
- On an Apple M4 Max it plays four notes at about 11 times real time and all eight voices at about 6 times. Intel and AMD processors haven't been measured, and an older machine may struggle.
- macOS on Apple silicon is where this gets played and tested. The Windows, Linux and Intel Mac builds pass the automatic tests and load, but nobody has played them yet, so bug reports are welcome.
- The plugin makes no network requests.

## Building

You need Rust 1.97 or newer.

```sh
git clone https://github.com/zerosize-audio/heliosyn.git
cd heliosyn
cargo xtask bundle heliosyn-plugin --release    # target/bundled/heliosyn.{vst3,clap}, plus .component on macOS
```

The build needs libclang. Apple's command line tools have it; on Windows install [LLVM](https://releases.llvm.org). On Linux you also need the usual X11, Wayland and OpenGL headers:

```sh
sudo apt install libgl-dev libx11-xcb-dev libxcb1-dev libxcb-dri2-0-dev libxcb-icccm4-dev libxcb-shape0-dev libxcb-xfixes0-dev libxcursor-dev libxkbcommon-x11-dev libwayland-dev libclang-dev
```

On macOS, `cargo xtask bundle-universal heliosyn-plugin --release` builds for both kinds of Mac, and `scripts/verify_gate.sh --install` runs the tests, then builds, signs and installs all three formats for the Mac you're on.

To run the tests and measure the speed without a DAW:

```sh
cargo test --workspace --release
cargo run --release -p heliosyn-core -- --bench    # needs the OS file
```

Tests that need JoMoX's files look for them in `private-os/`, which git ignores, and are skipped without them:

- `private-os/SUNOS_202.MID`
- `private-os/presets/Sun20FactPresets.mid`
- `private-os/waves/SunSyn20WaveSet.mid`

CI doesn't have those files, so run the tests with them before you change the emulation.

To release, set the version in `crates/heliosyn-plugin/Cargo.toml` and push notes for it in `docs/releases/<version>.md` to `main`. GitHub then builds all three systems, tags the commit and publishes the release. A version with a suffix, such as `0.2.0-beta.1`, becomes a pre-release.

## License and credits

The code is [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), whichever you prefer, and the built-in waves are CC0. The libraries in `vendor/` keep their own licenses (ISC and MIT). The plugins link [vst3-sys](https://github.com/RustAudio/vst3-sys), which is GPL-3.0, and all formats come from the same binary, so the built plugins are under the GPL-3.0 as a whole. The VCOs use [cb-spmp](https://github.com/zerosize-audio/cb-spmp), the filter and VCA [exco](https://github.com/zerosize-audio/exco), the saturator [polysat](https://github.com/zerosize-audio/polysat), RANDOM [zerosize-randomize](https://github.com/zerosize-audio/randomize) (MIT or Apache-2.0), modulation between synths [zerosize-xmod](https://github.com/zerosize-audio/mod), and the editor [zerosize-ui](https://github.com/zerosize-audio/ui). Plugin framework: [nih-plug](https://github.com/robbert-vdh/nih-plug). Audio Unit: [clap-wrapper](https://github.com/free-audio/clap-wrapper), with Apple's AudioUnitSDK.

Heliosyn is an independent project. It isn't made, endorsed or supported by JoMoX, so please don't ask them for help with it. It isn't connected to UVI or its PX SunBox instrument either. JoMoX and SunSyn are names of JoMoX El. Musikinstrumente GmbH, used here only to say what the plugin emulates. The OS, presets and waves are JoMoX's copyright: get them from JoMoX's website and don't redistribute them, with this plugin or without it. VST is a trademark of Steinberg Media Technologies GmbH.
