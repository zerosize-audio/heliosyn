// The moving pictures of the guide. The filter curve is that of the FILTER page
// (crates/heliosyn-plugin/src/editor/pages_filter.rs), and the saturator's that of polysat.
"use strict";

const clamp = (v, lo = 0, hi = 1) => Math.min(hi, Math.max(lo, v));
const ratio = db => 10 ** (db / 20);
const decibel = (lo, hi) => ({
  v: n => lo + (hi - lo) * n,
  at: v => (v - lo) / (hi - lo),
  t(n) {
    const v = Math.round(this.v(n) * 10) / 10;
    return `${v > 0 ? "+" : ""}${(v || 0).toFixed(1)} dB`;
  },
});
const percent = (lo, hi, sign) => ({
  v: n => (lo + (hi - lo) * n) / 100,
  at: v => (100 * v - lo) / (hi - lo),
  t(n) { const v = Math.round(this.v(n) * 100); return `${sign && v > 0 ? "+" : ""}${v || 0} %`; },
});
const pick = (values, unit = "") => ({
  v: n => values[Math.round(n * (values.length - 1))],
  at: v => values.indexOf(v) / (values.length - 1),
  t(n) { return this.v(n) + unit; },
  step: 1 / (values.length - 1),
});

// Each of the two pictures is W wide and H high.
const W = 400, H = 300, TOP = 34, BASE = 268, LEFT = 20, RIGHT = 380;
const path = pts => "M" + pts.map(([x, y]) => `${x.toFixed(1)} ${y.toFixed(1)}`).join("L");
const text = (x, y, s, anchor = "start") => `<text x="${x}" y="${y}" text-anchor="${anchor}">${s}</text>`;
const line = (x1, y1, x2, y2, c = "g") => `<path class="${c}" d="M${x1} ${y1}L${x2} ${y2}"/>`;

/** The flat-top polynomial of order `n`: S(u) = T(u + bias) - T(bias). */
function flatTop(n, odd, bias) {
  const c = [];
  for (let k = 0, b = 1; k <= n; b *= (n - k) / (k + 1), k++) c.push((k % 2 ? -b : b) / (2 * k + 1));
  const whole = v => {
    const s = v * v;
    return v * (1 - odd + odd * c.reduceRight((sum, k) => sum * s + k, 0));
  };
  return u => whole(clamp(u + bias, -1, 1)) - whole(bias);
}

/** Where the leveller holds a sine with `peak`, both as parts of the curve's range. */
const MARGIN = 3;
const held = peak => peak * (1 + (1 + 10 ** (0.4 * MARGIN)) * peak ** 8) ** (-1 / 8);

/** The level of each of the first `count` bins of one period of `wave`. */
function bins(wave, count) {
  const n = wave.length, out = [];
  for (let k = 1; k <= count; k++) {
    let re = 0, im = 0;
    for (let i = 0; i < n; i++) {
      const a = (2 * Math.PI * ((i * k) % n)) / n;
      re += wave[i] * Math.cos(a);
      im += wave[i] * Math.sin(a);
    }
    out.push(Math.hypot(re, im));
  }
  return out;
}
const sampled = (n, f) => Array.from({ length: n }, (_, i) => f((2 * Math.PI * i) / n));

/** A curve from `-range` to `range`, lit as far as `used`, in the box from x0 to x1. */
function graph(curve, range, used, x0 = LEFT, x1 = RIGHT) {
  const mid = (x0 + x1) / 2, half = (x1 - x0) / 2, cy = (TOP + BASE) / 2, tall = (BASE - TOP) / 2;
  const top = Math.max(Math.abs(curve(range)), Math.abs(curve(-range)), 1e-9);
  const place = u => [mid + u * half, cy - (curve(u) / top) * tall];
  const between = (lo, hi) => path(Array.from({ length: 97 }, (_, i) => place(lo + ((hi - lo) * i) / 96)));
  const slope = (curve(1e-4) - curve(-1e-4)) / 2e-4, end = Math.min(top / Math.max(slope, 1e-6), 1);
  const u = Math.min(used, range), [ax, ay] = place(-u), [bx, by] = place(u);
  const lit = used <= 0 ? "" : `<rect class="area" x="${ax.toFixed(1)}" y="${TOP}" width="${(bx - ax).toFixed(1)}" height="${BASE - TOP}"/>`
    + `<path class="wave" d="${between(-u, u)}"/>`
    + [[ax, ay], [bx, by]].map(([x, y]) => `<circle class="end" cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="4"/>`).join("");
  return line(x0, cy, x1, cy) + line(mid, TOP, mid, BASE)
    + `<path class="dash" d="${path([-end, end].map(v => [mid + v * half, cy - ((v * slope) / top) * tall]))}"/>`
    + `<path class="thin" d="${between(-range, range)}"/>` + lit;
}

const FLOOR = -96;
const height = db => (clamp(1 - db / FLOOR)) * (BASE - TOP);
const scale = () => [-24, -48, -72].map(db => line(LEFT, BASE - height(db), RIGHT, BASE - height(db))
  + text(RIGHT, BASE - height(db) - 5, `${db}`, "end")).join("") + line(LEFT, BASE, RIGHT, BASE);
const bar = (x, w, db, c) => {
  const h = height(db);
  return h < 0.5 ? "" : `<rect class="${c}" x="${(x - w / 2).toFixed(1)}" y="${(BASE - h).toFixed(1)}" width="${w.toFixed(1)}" height="${h.toFixed(1)}" rx="1"/>`;
};

const midi = { v: n => Math.round(n * 127), at: v => v / 127, t(n) { return `${this.v(n)}`; }, step: 1 / 127 };
const curve = (pts, c) => `<path class="${c}" d="${path(pts)}"/>`;

// The filter, over 20 Hz to 20 kHz.
const hertz = x => 20 * 1000 ** x;
const gain = db => BASE - (clamp(db + 36, 0, 50) / 50) * (BASE - TOP);
const across = f => Array.from({ length: 145 }, (_, i) => [LEFT + ((RIGHT - LEFT) * i) / 144, gain(20 * Math.log10(Math.max(f(hertz(i / 144)), 1e-3)))]);
const grid = () => [20, 200, 2000, 20000].map((f, i) => {
  const x = LEFT + ((RIGHT - LEFT) * i) / 3;
  return line(x, TOP, x, BASE) + text(x, H - 14, f < 1000 ? `${f}` : `${f / 1000}k`, ["start", "middle", "middle", "end"][i]);
}).join("") + line(LEFT, gain(0), RIGHT, gain(0), "dash");

/** One pole at `f`, as a complex number. */
function pole(f, at, low) {
  const w = f / at, d = 1 + w * w;
  return low ? [1 / d, -w / d] : [(w * w) / d, w / d];
}
/** The four poles in a row, with the resonance fed back around them. */
function four(f, poles, resonance) {
  let re = 1, im = 0;
  for (const [at, low] of poles) {
    const [a, b] = pole(f, at, low);
    [re, im] = [re * a - im * b, re * b + im * a];
  }
  const high = poles.filter(([, low]) => !low).length, r = resonance * (0.3 + 0.7 * Math.sqrt(resonance));
  const k = r * (high % 2 ? 3.24 : 3.92) * (high % 4 ? -1 : 1);
  return (Math.hypot(re, im) * (k > 0 ? 1 + 0.36 * k : 1)) / Math.max(Math.hypot(1 + k * re, k * im), 0.245);
}

// The shapes of an LFO, over one cycle.
const SHAPES = {
  "SAW DN": p => 1 - 2 * p,
  "SAW UP": p => 2 * p - 1,
  TRI: p => 1 - 4 * Math.abs(p - 0.5),
  SQR: p => (p < 0.5 ? 1 : -1),
  "S&H": (p, n) => 2 * ((Math.sin(n * 91.7 + 2) * 437.5) % 1 + 1) % 2 - 1,
};
const MIDDLE = (TOP + BASE) / 2;
const wave = f => Array.from({ length: 721 }, (_, i) => [LEFT + ((RIGHT - LEFT) * i) / 720, MIDDLE - clamp(f(i / 720), -1, 1) * 100]);
const beats = () => [0, 1, 2, 3, 4].map(k => {
  const x = LEFT + ((RIGHT - LEFT) * k) / 4;
  return line(x, TOP, x, BASE) + (k < 4 ? text(x + 4, H - 14, k + 1) : "");
}).join("") + line(LEFT, MIDDLE, RIGHT, MIDDLE);

const TOYS = {
  filter: {
    knobs: [["CUTOFF", midi, 72], ["RESONANCE", midi, 60], ["HIGH-PASS POLES", pick([0, 1, 2, 3, 4]), 0], ["SPREAD", percent(0, 100), 0]],
    names: ["Each pole alone", "All four together, in Hz"],
    draw([cutoff, resonance, high, spread]) {
      const f = hertz(0.06 + (0.88 * cutoff) / 127);
      const poles = [0, 1, 2, 3].map(i => [f * 2 ** ((i / 3) * spread * 1.2), i >= high]);
      return [
        grid() + poles.map(([at, low]) => curve(across(x => Math.hypot(...pole(x, at, low))), low ? "thin" : "wave")).join(""),
        grid() + curve(across(x => four(x, poles, resonance / 127)), "wave"),
      ];
    },
  },
  lfo: {
    knobs: [["SHAPE", pick(Object.keys(SHAPES)), "SAW DN"], ["SPEED", { v: n => 0.25 * 64 ** n, at: v => Math.log(v / 0.25) / Math.log(64), t(n) { return `${this.v(n).toFixed(2)} Hz`; } }, 1.3], ["RESTART EVERY", pick(["1/16", "1/8", "1/4", "1/2", "1/1"]), "1/4"]],
    names: ["CLK off: it runs free", "CLK on: it starts again on the beat"],
    draw([shape, speed, every]) {
      // One bar at 120 BPM lasts 2 seconds.
      const at = s => SHAPES[shape]((s * speed) % 1, Math.floor(s * speed)), part = 2 / +every.slice(2);
      const marks = Array.from({ length: 2 / part }, (_, i) => LEFT + ((RIGHT - LEFT) * i * part) / 2);
      return [
        beats() + curve(wave(x => at(2 * x + 0.3)), "wave"),
        beats() + marks.map(x => line(x, TOP, x, BASE, "dash")).join("") + curve(wave(x => at((2 * x) % part)), "wave"),
      ];
    },
  },
  routing: {
    knobs: [["SOURCE 1", pick(["LFO1", "VCO1 SAW", "ENV1"]), "VCO1 SAW"], ["SOURCE 2", pick(["OFF", "LFO2"]), "OFF"], ["MODIFIER", pick(["CONST", "ENV1", "LFO1"]), "ENV1"], ["AMOUNT", midi, 110]],
    names: ["The sources (red) and the modifier", "What arrives at the destination"],
    draw([one, two, by, amount]) {
      const env = x => (x < 0.06 ? x / 0.06 : Math.exp((0.06 - x) * 4));
      const signals = {
        OFF: () => 0, CONST: () => 1, ENV1: env,
        LFO1: x => Math.sin(4 * Math.PI * x), LFO2: x => 0.5 * Math.sin(2 * Math.PI * x),
        "VCO1 SAW": x => 0.5 * (1 - 2 * ((x * 24) % 1)),
      };
      const sum = x => signals[one](x) + signals[two](x), zero = line(LEFT, MIDDLE, RIGHT, MIDDLE);
      return [
        zero + curve(wave(sum), "wave") + curve(wave(signals[by]), "thin"),
        zero + curve(wave(x => (sum(x) * signals[by](x) * amount) / 127), "wave"),
      ];
    },
  },
  sat: {
    knobs: [["DRIVE", decibel(0, 36), 12], ["ODD", percent(0, 100), 1], ["EVEN", percent(-100, 100, true), 0], ["KNEE", pick(["SOFT", "MEDIUM", "HARD"]), "MEDIUM"]],
    names: ["The curve, and what the sound uses", "The harmonics of a sine"],
    draw([drive, odd, even, knee]) {
      const n = { SOFT: 3, MEDIUM: 7, HARD: 15 }[knee], bias = even / 2;
      const shape = flatTop(n, odd, bias), range = 1 - Math.abs(bias), used = held(ratio(drive - 12) / range) * range;
      const count = 2 * n + 1, levels = bins(sampled(512, a => shape(used * Math.sin(a))), count);
      const step = (RIGHT - LEFT - 26) / count;
      const bars = levels.map((v, i) => {
        const x = LEFT + step * (i + 0.5), k = i + 1, name = count < 16 ? k % 2 : k % 4 === 1 || k === count;
        return bar(x, clamp(step * 0.5, 3, 20), 20 * Math.log10(v / levels[0] + 1e-9), i ? "made" : "own")
          + (name ? text(x, H - 14, k, "middle") : "");
      });
      return [graph(shape, range, used), scale() + bars.join("")];
    },
  },
};

function toy(root, { knobs, names, draw }) {
  const at = knobs.map(([, map, start]) => map.at(start));
  root.innerHTML = `<div class="views">${names.map(name => `<div class="view"><svg viewBox="0 0 ${W} ${H}" role="img" aria-label="${name}">${text(LEFT, 20, name)}<g></g></svg></div>`).join("")}</div>
    <div class="read">${knobs.map(([name, map], k) => `<label><span>${name}</span><output></output><input type="range" min="0" max="1" step="${map.step ?? 0.001}" value="${at[k]}" aria-label="${name}"></label>`).join("")}</div>`;
  const pictures = root.querySelectorAll("g"), outputs = root.querySelectorAll("output"), inputs = root.querySelectorAll("input");
  const show = () => {
    knobs.forEach(([, map], k) => {
      outputs[k].textContent = map.t(at[k]);
      inputs[k].setAttribute("aria-valuetext", map.t(at[k]));
    });
    draw(knobs.map(([, map], k) => map.v(at[k]))).forEach((svg, i) => { pictures[i].innerHTML = svg; });
  };
  inputs.forEach((input, k) => input.addEventListener("input", () => { at[k] = +input.value; show(); }));
  show();
}
for (const root of document.querySelectorAll(".toy")) toy(root, TOYS[root.dataset.type]);

// A number on the drawing and its line in the legend light up together.
for (const a of document.querySelectorAll(".front a")) {
  const own = document.querySelector(a.getAttribute("href"));
  for (const el of [a, own]) {
    el.addEventListener("pointerenter", () => [a, own].forEach(x => x.classList.add("hot")));
    el.addEventListener("pointerleave", () => [a, own].forEach(x => x.classList.remove("hot")));
  }
}

// The index follows the page.
const links = new Map([...document.querySelectorAll(".index a")].map(a => [a.getAttribute("href").slice(1), a]));
const parts = [...links.keys()].map(id => document.getElementById(id));
let here = null;
const follow = () => {
  const end = innerHeight + scrollY >= document.documentElement.scrollHeight - 4;
  const now = end ? parts.at(-1) : parts.findLast(p => p.getBoundingClientRect().top < 160);
  const a = now ? links.get(now.id) : null;
  if (a === here) return;
  here?.classList.remove("here");
  here = a;
  if (!a) return;
  a.classList.add("here");
  const list = a.parentElement;
  if (list.scrollWidth > list.clientWidth) list.scrollLeft = a.offsetLeft - 20;
};
addEventListener("scroll", follow, { passive: true });
follow();
