"""The training of RANDOM with what this synth needs heard besides. Takes the arguments of `randomizer`.

Found by ear on the first model: crackle, cymbals and hats that whistle on and never fall, snares
without a body, and basses an octave too high. The limits are in profile.toml, under [gates]."""

from __future__ import annotations

import sys

import numpy as np
import torch
from randomizer import audio, breed, gates
from randomizer.__main__ import main

RATE = audio.RATE


def _mono(x: np.ndarray) -> np.ndarray:
    return x.mean(1).astype(np.float64)


def crackle(x: np.ndarray) -> float:
    """How raggedly the highs come, in dB from one 20 ms to the next. Noise, saws and tremolo are
    even; crackle isn't. Counts only while the highs are loud enough to be heard."""
    x = _mono(x)
    hop, size = RATE // 50, RATE // 25
    frames = np.lib.stride_tricks.sliding_window_view(x, size)[::hop] * np.hanning(size)
    power = np.abs(np.fft.rfft(frames, axis=1)) ** 2
    f = np.fft.rfftfreq(size, 1 / RATE)
    high, all_ = power[:, f > 3000].sum(1) + 1e-12, power.sum(1) + 1e-12
    db = 10 * np.log10(high)
    heard = 10 * np.log10(high / all_.max()) > -42
    ragged = np.abs(db[2:] - 2 * db[1:-1] + db[:-2]) / 2
    use = (heard[2:] & heard[1:-1] & heard[:-2])[2:]  # not the hit itself
    return float(ragged[2:][use].mean()) if use.sum() >= 4 else 0.0


def whistle(x: np.ndarray) -> float:
    """The share that one narrow band has of everything above 1 kHz."""
    power = np.abs(np.fft.rfft(_mono(x) * np.hanning(len(x)))) ** 2
    f = np.fft.rfftfreq(len(x), 1 / RATE)
    bands = np.geomspace(1000, 20000, 175)  # a third of a semitone each
    each = np.add.reduceat(power, np.searchsorted(f, bands))[:-1]
    return float((each[:-1] + each[1:]).max() / (each.sum() + 1e-18))


def share(x: np.ndarray, lo: float, hi: float) -> float:
    power = np.abs(np.fft.rfft(_mono(x))) ** 2
    f = np.fft.rfftfreq(len(x), 1 / RATE)
    return float(power[(f >= lo) & (f < hi)].sum() / (power[f > 20].sum() + 1e-18))


def level(x: np.ndarray, start: float, end: float) -> float:
    """dB in a stretch of time, against the loudest 20 ms."""
    p = (x[: len(x) // 960 * 960].astype(np.float64) ** 2).mean(1).reshape(-1, 960).mean(1)
    return float(10 * np.log10(p[round(start * 50) : round(end * 50)].mean() / (p.max() + 1e-15) + 1e-12))


_facts = audio.facts


def facts(c: int, sound: dict) -> dict[str, float]:
    m = _facts(c, sound)
    name, x = audio.CATEGORIES[c], sound[audio.PROBES[audio.PRIMARY[c]]]
    m["crackle"] = max(crackle(x), crackle(sound["mid_hold"]))
    if name in ("snare", "hat", "cymbal"):
        m["whistle"] = whistle(x)
        m["fall"] = level(x, 0.4, 0.5)  # after a tap
        m["held_fall"] = level(sound["mid_hold"], 0.8, 1.0)  # and while the key is held
    if name == "snare":
        m["shell"] = share(x, 130, 330)
    if name == "bass":
        m["deep_mid_key"] = share(sound["mid_hold"], 45, 105)  # C4 has to sound two octaves lower
    return m


audio.facts = breed.facts = facts

# CLAP in bf16: twice as fast on a CPU, and the same to 0.9999.
_embed = audio.Listener._embed


def _embed_fast(self, mel):
    with torch.autocast("cpu", torch.bfloat16, enabled=not torch.cuda.is_available()):
        return np.concatenate([_plain(self, mel[i : i + 32]) for i in range(0, len(mel), 32)])


def _plain(self, mel):
    with torch.no_grad():
        x = torch.from_numpy(mel.astype("float32"))
        e = self.scorer.model.get_audio_features(input_features=x, is_longer=torch.zeros(len(x), 1, dtype=torch.bool))
        e = (e if isinstance(e, torch.Tensor) else e.pooler_output).float()
        return (e / e.norm(dim=-1, keepdim=True).clamp(min=1e-6)).numpy()


if not torch.cuda.is_available():
    audio.Listener._embed = _embed_fast

if __name__ == "__main__":
    sys.exit(main())
