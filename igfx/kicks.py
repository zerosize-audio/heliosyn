"""Breeds kicks by design, each from scratch, and adds them to the archive.

One search for all kicks ended with one way to build them: dark, with the same drop and drive. Run it
after `train.py breed kick`: kicks.py SECONDS SEED [DESIGN...]"""

from __future__ import annotations

import sys
from pathlib import Path

import numpy as np
import train  # noqa: F401, its measurements
from randomizer import breed
from randomizer.audio import CATEGORIES
from randomizer.profile import Profile

KICK = CATEGORIES.index("kick")
NEAR = 0.05  # CLAP distance under which two sounds are the same

# What each design starts from and has to reach, over the profile's own recipe and limits.
DESIGNS = {
    "punch": (  # a hard knock, then a short body
        {"noise\\.level": [40, 127], "env1\\.decay": [2, 16], "env2\\.decay": [46, 60], "filter\\.env": [80, 127], "route2\\.to": 0},
        {"click": (-9, 3), "drop_ms": (6, 40), "body_ms": (100, 230)},
    ),
    "warehouse": (  # a dull thud in a cloud of dark noise
        {"noise\\.level": [70, 127], "noise\\.pink": 1, "filter\\.cutoff": [40, 85], "filter\\.resonance": [0, 60], "route3\\.source1": 7, "route3\\.source2": 0},
        {"lowmid": (0.12, 1), "drive": (-16, 6), "drop": (1.5, 2.6)},
    ),
    "bite": (  # overdriven until the mids bark
        {"filter\\.cutoff": [70, 127], "filter\\.resonance": [60, 127], "vco[12]\\.level": [110, 127], "route[34]\\.amount": [100, 127], "noise\\.level": [0, 90]},
        {"drive": (-5, 6), "brightness": (260, 2000), "highmid+air": (0.03, 1)},
    ),
    "metal": (  # a clank from the RCOs over the body
        {"rco[12]\\.level": [80, 127], "rco\\.bank": [2, 7], "rco[12]\\.octave": [1, 2], "rco\\.fm": [60, 255], "filter\\.cutoff": [60, 127], "route2\\.to": 6},
        {"brightness": (200, 2000), "lowmid+highmid": (0.16, 1)},
    ),
    "zap": (  # a long fall from high up
        {"route[12]\\.amount": [110, 127], "env1\\.decay": [26, 48], "noise\\.level": 0, "filter\\.cutoff": [50, 127], "filter\\.resonance": [60, 127]},
        {"drop": (3.7, 9), "drop_ms": (55, 160)},
    ),
    "round": (  # almost only sub
        {"noise\\.level": 0, "rco[12]\\.level": 0, "filter\\.cutoff": [10, 50], "filter\\.resonance": [0, 50], "route[34]\\.to": 0, "env2\\.decay": [60, 78], "vco2\\.pulse": 1},
        {"drive": (-28, -15), "brightness": (40, 90), "body_ms": (240, 450), "click": (-38, -18)},
    ),
}


def breed_design(name: str, seconds: float, seed: int, workers: int = 4) -> None:
    p = Profile(Path("igfx/profile.toml"))
    recipe, limits = DESIGNS[name]
    p.recipes["kick"] = [*p.recipes["kick"], *((p._match(k), v) for k, v in recipe.items())]
    p.gates["kick"] = p.gates["kick"] | limits
    p.kinds = p.kinds | {"kick": p.kinds["kick"] | {"brightness": [80, 140, 260], "drop": [2.2, 3.2]}}
    home, p.work = p.work, p.work / f"kick-{name}"
    p.work.mkdir(exist_ok=True)
    (p.work / "archive.npz").unlink(missing_ok=True)
    breed.run(p, "kick", seconds, seed, 480, workers)
    if not (p.work / "archive.npz").exists():
        return
    new, old = dict(np.load(p.work / "archive.npz")), dict(np.load(home / "archive.npz"))
    have, add = old["clap"][old["Y"] == KICK], []
    for i, clap in enumerate(new["clap"]):
        if (have @ clap).max() < 1 - NEAR:
            have = np.vstack([have, clap])
            add.append(i)
    print(f"{name}: {len(add)} of {len(new['Y'])} are unlike the kicks there were", flush=True)
    np.savez(home / "archive.npz", schema=old["schema"], **{k: np.concatenate([old[k], v[add]]) for k, v in new.items() if k != "schema"})


if __name__ == "__main__":
    for n, design in enumerate(sys.argv[3:] or DESIGNS):
        print(f"== {design}", flush=True)
        breed_design(design, float(sys.argv[1]), int(sys.argv[2]) + n)
