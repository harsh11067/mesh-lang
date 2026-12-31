import { answer, type Drawn } from "./answers.ts";
import { Strips, type Track } from "./charts.ts";
import { Job, offsets } from "./client.ts";
import { Editor } from "./editor.ts";
import type { Answer, Bar, Param, Placed, Problem, Region, World } from "./engine.ts";
import { about, LIBRARY } from "./library.ts";
import { Picture, type Viewer } from "./flat.ts";
import { Stage, type Spot } from "./stage.ts";
import { h, inside, num, say, shown } from "./text.ts";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;

type Frame = { layers: Float32Array[]; flow: Float32Array | null };
type Film = { id: number; frames: Frame[]; track: Track; end: number; done: boolean; ranges: [number, number][]; peaks: number[][]; fastest: number };

const reader = new Job();
let runner = new Job();
let world: World | null = null;
let source = "";
let values: number[] = [];
let place: Placed | null = null;
let film: Film | null = null;
let coming: Film | null = null;
let before: Track | null = null;
let head = 0;
let playing = false;
let regions: Region[] = [];
let runs = 0;
let palettes = new Map<string, Uint8Array>();
let influence: { trail: Float32Array; of: Frame[] } | null = null;
let here: Spot | null = null;

/** Draws the world in three dimensions where the browser can, and as a flat picture where it can't. */
let stage: Viewer = view();
function view(plain = new URLSearchParams(location.search).has("flat")): Viewer {
  const fresh = () => { const old = $<HTMLCanvasElement>("stage"), c = old.cloneNode() as HTMLCanvasElement; old.replaceWith(c); return c; };
  if (!plain) try {
    const c = fresh(), s = new Stage(c);
    c.addEventListener("webglcontextlost", (e) => { e.preventDefault(); if (stage === s) { s.end(); again(); } });
    return s;
  } catch (e) { console.warn(e); }
  const s = new Picture(fresh());
  document.body.classList.add("plain-view");
  note("This is a flat picture, because this browser can't draw in 3D right now (it needs WebGL 2). Everything else works: the numbers, the questions and the checks are the same.", true);
  return s;
}
/** The graphics card can take its picture away. Try once more, and then do without. */
let losses = 0;
function again() {
  const s = view(++losses > 2);
  Object.assign(s, { onDraw: stage.onDraw, onPick: stage.onPick, onHover: stage.onHover });
  stage = s;
  if (!world) return;
  stage.open(world);
  if (place) stage.mark(place.cells);
  seeAs(chosen === "model" && !world.model ? "land" : chosen, true);
  refresh();
}
/** Words in the middle of an empty stage, or above a picture that needs explaining. */
function note(text: string, above = false) {
  const n = $("note");
  n.hidden = !text;
  n.className = above ? "above" : "";
  n.replaceChildren(h("p", {}, text), ...(above ? [h("button", { class: "plain", onclick: () => { note(""); stage.redraw(); } }, "Close")] : []));
}
const strips = new Strips($("strips"));

// ---- the program -----------------------------------------------------------------------------

const saved = (() => { try { return localStorage.getItem("mesh.program"); } catch { return null; } })();
const editor = new Editor($("editor"), "", {
  changed: (t) => changed(t),
  hover: async (t, at) => { const o = offsets(t), r = await reader.request<{ from: number; to: number; title: string; about: string } | null>({ do: "hover", text: t, at: o.toBytes(at) }); return r && { ...r, from: o.toPage(r.from), to: o.toPage(r.to) }; },
  complete: (t, at) => reader.request({ do: "complete", text: t, at: offsets(t).toBytes(at) }),
  run: () => { play(true); },
});

let typing = 0, version = 0;
function changed(text: string, now = false) {
  source = text;
  version++;
  try { localStorage.setItem("mesh.program", text); } catch { /* private window */ }
  clearTimeout(typing);
  typing = window.setTimeout(() => compile(version), now ? 0 : 350);
  for (const a of asked) a.stale();
}

async function compile(v: number) {
  const text = source, o = offsets(text);
  let l;
  try { l = await reader.request<{ problems: Problem[] }>({ do: "lint", text }); } catch (e) { return lost(e as Error); }
  if (v !== version) return;
  editor.problems(l.problems, o.toPage);
  const bad = l.problems.filter((p) => p.severity === "error");
  if (bad.length) return status(bad[0], o.toPage);
  runner.end();
  runner = new Job();
  runner.on = heard;
  let w;
  try { w = await runner.open(text); } catch (e) { if (v === version) lost(e as Error); return; }
  if (v !== version) return;
  if (!w.ok) { editor.problems(w.problems, o.toPage); return status(w.problems[0], o.toPage); }
  status(l.problems[0] ?? null, o.toPage);
  await show(w);
}

/** The compiler itself did not arrive. */
function lost(e: Error) {
  if (e.message === "stopped") return;
  note(`The compiler could not be loaded, so there is nothing to show yet. Check the connection and load the page again. If that doesn't help, this browser may not allow WebAssembly. (${e.message || "no reason given"})`);
}

function status(p: Problem | null, toPage: (b: number) => number) {
  const s = $("status");
  s.className = p ? p.severity : "";
  if (!p) { s.replaceChildren(); return; }
  const at = p.file === 0 && p.from !== null ? Math.min(toPage(p.from), source.length) : null;
  const line = at !== null ? source.slice(0, at).split("\n").length : 0;
  s.replaceChildren(
    ...(line ? [h("button", { class: "plain", onclick: () => { editor.view.dispatch({ selection: { anchor: at! }, scrollIntoView: true }); editor.view.focus(); } }, `Line ${line}`)] : []),
    h("span", {}, p.message), ...(p.hint ? [h("small", {}, p.hint)] : []));
}

let naming = "";
async function show(w: World) {
  const alike = world && world.name === w.name && world.dims === w.dims && world.count === w.count && world.shows.length === w.shows.length && world.watches.length === w.watches.length;
  world = w;
  regions = w.regions;
  // Parameters turned by hand stay where they are unless the program changed them itself.
  values = [...w.values];
  for (const s of w.shows) if (!palettes.has(s.palette)) palettes.set(s.palette, await reader.request<Uint8Array>({ do: "palette", name: s.palette }));
  $("world-name").textContent = w.name;
  document.title = `${w.name} in MESH Studio`;
  place = null;
  influence = null;
  before = null;
  look(null);
  if (!$("note").className) note("");
  stage.open(w);
  strips.open(w.watches, w.data, w.duration);
  controls();
  questions();
  $("cut").hidden = w.dims !== 3;
  ($("cut").querySelector("input") as HTMLInputElement).value = "0";
  if (!alike) film = null;
  $("land").hidden = w.dims === 3;
  $("model").hidden = !w.model;
  // A world opens as what it is, unless someone chose another view.
  seeAs(!w.model && chosen === "model" ? "land" : w.dims === 3 && chosen === "land" ? "model" : chosen, true);
  if (naming !== w.name) { playing = !calm; naming = w.name; head = 0; }
  start();
}

// ---- running ------------------------------------------------------------------------------------

function start() {
  if (!world) return;
  const id = ++runs;
  coming = { id, frames: [], track: { times: [], readings: [] }, end: world.duration, done: false, ranges: world.shows.map(() => [Infinity, -Infinity]), peaks: world.shows.map(() => []), fastest: 0 };
  $("trouble").hidden = true;
  void runner.run(id, values, place);
}

function heard(e: Parameters<Job["on"]>[0]) {
  if (e.on === "progress") return;
  if (e.on === "failed" && (e.run === -1 || e.run === runs)) {
    const o = offsets(source), p = e.problems[0], at = p.file === 0 && p.from !== null ? source.slice(0, o.toPage(p.from)).split("\n").length : 0;
    const t = $("trouble");
    t.hidden = false;
    t.replaceChildren(h("b", {}, p.message), ...(p.hint ? [h("span", {}, p.hint)] : []), ...(at ? [h("span", {}, `Line ${at}`)] : []));
    editor.problems(e.problems, o.toPage);
    playing = false;
    if (coming?.frames.length) film = coming;
    if (film) film.done = true;
    return refresh();
  }
  if (!coming || !("run" in e) || e.run !== coming.id) return;
  if (e.on === "shape") {
    regions = e.regions;
    if (world) stage.build(regions, e.walls);
  } else if (e.on === "frame") {
    coming.end = e.end;
    coming.frames.push({ layers: e.layers, flow: e.flow });
    coming.track.times.push(e.t);
    coming.track.readings.push(e.readings);
    e.layers.forEach((l, k) => {
      const r = coming!.ranges[k];
      let [a, b] = [Infinity, -Infinity];
      for (let i = 0; i < l.length; i++) { const v = l[i]; if (v < a) a = v; if (v > b) b = v; }
      [r[0], r[1]] = [Math.min(r[0], a), Math.max(r[1], b)];
      coming!.peaks[k].push(Math.max(-a, b));
    });
    if (e.flow && world) {
      const n = world.count;
      for (let i = 0; i < n; i++) { let s = 0; for (let d = 0; d < world.dims; d++) s += e.flow[i + d * n] ** 2; if (s > coming.fastest) coming.fastest = s; }
    }
    // The new run takes over once it has reached the moment being looked at.
    if (!film || coming === film || coming.frames.length > Math.ceil(head)) {
      if (film !== coming) film = coming;
      waitingToDraw = true;
    }
  } else if (e.on === "done") {
    coming.done = true;
    film = coming;
    head = Math.min(head, film.frames.length - 1);
    if (calm && head === 0) head = film.frames.length - 1;
    const m = [e.now.implicit ? "implicit" : e.now.precise ? "error-controlled" : "", `${e.now.steps.toLocaleString("en")} steps in ${e.took < 1000 ? Math.round(e.took) + " ms" : (e.took / 1000).toFixed(1) + " s"}`].filter(Boolean).join(", ");
    $("how").textContent = e.now.steady ? `Settled. ${m}` : m;
    refresh();
  }
}

/** Reruns with the parameters as they now stand, keeping the last result as a grey line. */
function rerun(keep: Element | null = null) {
  influence = null;
  for (const a of asked) if (a.el !== keep) a.stale();
  start();
}

const palette = (w: World, k: number) => palettes.get(w.shows[k].palette)!;
/** What the colours span. Waves are centred on zero, and on how big they usually are: one splash
    at the start would otherwise make all that follows invisible. */
function range(w: World, k: number, f: Film): [number, number] {
  let [lo, hi] = f.ranges[k];
  if (w.shows[k].palette === "wave" && lo < 0 && hi > 0) {
    const p = [...f.peaks[k]].sort((a, b) => a - b);
    hi = Math.min(Math.max(-lo, hi), p[p.length >> 1] * 1.25);
    lo = -hi;
  }
  else {
    const p = [...f.peaks[k]].sort((a, b) => a - b), usual = p[p.length >> 1];
    if (Math.abs(lo) < 0.02 * hi && usual > 0 && hi > 3 * usual) hi = usual * 1.25;
  }
  return hi - lo <= 1e-9 * Math.max(Math.abs(lo), Math.abs(hi), 1e-30) ? (lo === 0 ? [0, 1] : [lo - 0.5, hi + 0.5]) : [lo, hi];
}

let drawn = "";
function refresh() {
  if (!film || !world || !film.frames.length) return;
  const f = film, w = world, k = Math.max(0, Math.min(f.frames.length - 1, Math.round(head)));
  const fr = f.frames[k];
  const inf = influence ? influence.trail.subarray(k * w.count, (k + 1) * w.count) : null;
  if (fr.layers[0].length === w.count) stage.show({
    layers: fr.layers.map((v, i) => { const [lo, hi] = range(w, i, f); return { values: v, lo, hi, palette: palette(w, i), waves: w.shows[i].palette === "wave", even: f.ranges[i][1] - f.ranges[i][0] <= 1e-9 * Math.max(Math.abs(f.ranges[i][0]), Math.abs(f.ranges[i][1]), 1e-30) }; }),
    flow: influence ? null : fr.flow, fastest: Math.sqrt(f.fastest), influence: inf && inf.length === w.count ? inf : null,
  });
  strips.update(f.track, before, f.end, f.track.times[k]);
  const t = f.track.times[k];
  $("clock").textContent = `${num(shown(t, w.time))} of ${say(f.end, w.time)}`;
  const key = f.ranges.map((_, i) => range(w, i, f).map((v) => num(shown(v, w.shows[i].unit)))).join() + w.shows.map((s) => s.text + s.palette).join();
  if (key !== drawn) { drawn = key; legend(); }
  if (here) inspect(here);
  const b = $("play");
  b.textContent = playing ? "Pause" : "Run";
  labels();
}

function legend() {
  const w = world!, box = $("legend");
  box.replaceChildren(...w.shows.map((s, k) => {
    const c = h("canvas", { width: 256, height: 1 }), g = c.getContext("2d")!, d = g.createImageData(256, 1);
    d.data.set(palette(w, k));
    g.putImageData(d, 0, 0);
    const [lo, hi] = range(w, k, film!), u = s.unit?.label ?? "";
    return h("div", { class: "scale" }, h("span", {}, s.text.length > 28 ? "shown" : s.text, u ? ` (${u})` : ""), h("div", {}, h("span", {}, num(shown(lo, s.unit))), c, h("span", {}, num(shown(hi, s.unit)))));
  }));
}

let lastTick = 0, waitingToDraw = false;
function tick(t: number) {
  const dt = Math.min(0.1, (t - lastTick) / 1000);
  lastTick = t;
  if (playing && film) {
    const was = Math.round(head), top = film.frames.length - 1;
    head = Math.min(top, head + dt * 30);
    if (film.done && head >= top) playing = false;
    if (Math.round(head) !== was || !playing) waitingToDraw = true;
  }
  if (waitingToDraw) { waitingToDraw = false; refresh(); }
  requestAnimationFrame(tick);
}
requestAnimationFrame(tick);

function play(on = !playing) {
  if (on && film && head >= film.frames.length - 1 && film.done) head = 0;
  playing = on;
  refresh();
}
$("play").onclick = () => play();
$("step").onclick = () => { playing = false; if (film) head = Math.min(film.frames.length - 1, Math.round(head) + 1); refresh(); };
$("reset").onclick = () => { playing = false; head = 0; refresh(); };
strips.onScrub = (t) => {
  if (!film) return;
  playing = false;
  const s = film.track.times;
  let k = 0;
  while (k + 1 < s.length && Math.abs(s[k + 1] - t) <= Math.abs(s[k] - t)) k++;
  head = k;
  refresh();
};
$("csv").onclick = () => world && download(new Blob([strips.csv(world.time)], { type: "text/csv" }), `${world.name.toLowerCase()}.csv`);

// ---- looking at the world ---------------------------------------------------------------------------

const toggle = (id: string, f: (on: boolean) => void) => { $(id).onclick = () => { const on = $(id).getAttribute("aria-pressed") !== "true"; $(id).setAttribute("aria-pressed", String(on)); $(id).dataset.on = on ? "1" : ""; f(on); }; };
type View = "model" | "land" | "flat";
let chosen: View = "model";
function seeAs(v: View, at_once = false) {
  for (const k of ["model", "land", "flat"]) $(k).setAttribute("aria-pressed", String(k === v));
  stage.seeAs(v, at_once);
}
for (const k of ["model", "land", "flat"] as View[]) $(k).onclick = () => { chosen = k; seeAs(k); };
toggle("orbit", (on) => stage.setOrbit(on));
toggle("cells", (on) => stage.setSmooth(!on));
toggle("names", () => labels());
$("picture").onclick = async () => world && download(await stage.picture(), `${world.name.toLowerCase()}.png`);
$("cut").oninput = () => stage.setCut(+($("cut").querySelector("select") as HTMLSelectElement).value, +($("cut").querySelector("input") as HTMLInputElement).value);

function anchor(r: Region): number[] | null {
  let s = r.shape;
  while ("a" in s) s = s.a;
  const v = s.v;
  switch (s.k) {
    case "circle": return [v[0], (v[1] ?? 0) + (v[2] ?? 0)];
    case "rect": return v.length < 4 ? [(v[0] + v[1]) / 2] : [(v[0] + v[2]) / 2, Math.max(v[1], v[3])];
    case "line": return [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2];
    case "box": return [(v[0] + v[3]) / 2, (v[1] + v[4]) / 2, Math.max(v[2], v[5])];
    case "sphere": return [v[0], v[1], v[2] + v[3]];
    default: return v;
  }
}
/** One reading out of many, where what is only rounding next to the rest is nothing. */
const clean = (all: ArrayLike<number>, k: number) => {
  let top = 0;
  for (let i = 0; i < all.length; i++) top = Math.max(top, Math.abs(all[i]));
  return Math.abs(all[k]) < 1e-9 * top ? 0 : all[k];
};
function labels() {
  const box = $("labels");
  if (!world || $("names").getAttribute("aria-pressed") !== "true") { box.replaceChildren(); return; }
  const w = world, k = film ? Math.max(0, Math.min(film.frames.length - 1, Math.round(head))) : 0, seen = new Set<string>(), used: DOMRect[] = [];
  const out: HTMLElement[] = [];
  const width = box.clientWidth, high = box.clientHeight;
  // Readings matter most, so they get their places first.
  const few = width < 500;
  for (const r of [...regions].filter((r) => !few || r.role === "watch").sort((a, b) => +(b.role === "watch") - +(a.role === "watch"))) {
    if (!r.name || r.role === "wall" || r.role === "hold" || seen.has(r.name)) continue;
    const a = anchor(r);
    if (!a) continue;
    const i = w.watches.findIndex((x) => x.name === r.name && r.role === "watch"), v = i >= 0 && film?.track.readings[k] ? say(clean(film.track.readings.map((q) => q[i]), k), w.watches[i].unit) : "";
    const [x, y] = stage.project(a.map((q, d) => Math.max(0, Math.min(w.size[d], q))), r.role === "watch" ? 0 : 0.05);
    const est = new DOMRect(x - (r.name.length + v.length + 1) * 3.8, y - 26, (r.name.length + v.length + 1) * 7.6 + 12, 22);
    let ok = x > 0 && y > 10 && x < width && y < high;
    const roof = width < 500 ? 62 : width < 660 ? 82 : 44;
    for (let tries = 0; ok && tries < 5 && used.some((b) => est.left < b.right && est.right > b.left && est.top < b.bottom && est.bottom > b.top); tries++) est.y -= 22;
    if (est.y < roof && (est.right > width - 260 || est.x < 220)) est.y = roof;
    if (used.some((b) => est.left < b.right && est.right > b.left && est.top < b.bottom && est.bottom > b.top)) ok = false;
    if (!ok) continue;
    est.x = Math.max(4, Math.min(width - est.width - 4, est.x));
    seen.add(r.name);
    used.push(est);
    out.push(h("span", { class: r.role, style: `left:${est.x + est.width / 2}px;top:${est.y}px` }, r.name.replaceAll("_", " "), v ? h("b", {}, v) : null));
  }
  box.replaceChildren(...out);
}
stage.onDraw = labels;

const where = (s: Spot) => s.at.slice(0, Math.max(1, world!.dims)).map((v) => num(v));
/** A point reading in the program's own words. */
function pointExpression(s: Spot, k: number): string {
  const w = world!, sh = w.shows[k], p = where(s);
  const r = +(Math.max(w.h * 1.5, Math.max(...w.size) * 0.03)).toPrecision(2);
  if (w.dims === 1) return `${sh.text} at (${p[0]})`;
  return `average ${sh.text} in ${w.dims === 3 ? "sphere" : "circle"}(${p.join(", ")}, ${num(r)})`;
}
function look(s: Spot | null) {
  here = s;
  $("spot").hidden = !s;
  if (s) inspect(s);
}
function inspect(s: Spot) {
  const w = world!, box = $("spot");
  if (!film) return;
  const k = Math.max(0, Math.min(film.frames.length - 1, Math.round(head))), f = film.frames[k];
  if (box.dataset.cell !== String(s.cell) || !box.childElementCount) {
    box.dataset.cell = String(s.cell);
    const watch = (then?: (n: string) => void) => {
      const taken = new Set(source.match(/[\p{L}_][\p{L}\p{N}_]*/gu) ?? []);
      let n = "here", i = 2;
      while (taken.has(n)) n = `here_${i++}`;
      const line = `watch ${n} = ${pointExpression(s, 0)}`, lines = source.split("\n");
      let at = lines.findLastIndex((l) => /^(watch|tally)\b/.test(l));
      // Past the statement's own continuation lines.
      if (at >= 0) while (at + 1 < lines.length && /^\s+\S/.test(lines[at + 1])) at++;
      else at = lines.findIndex((l) => /^(show|run|why|find)\b/.test(l)) - 1;
      const pos = at < 0 ? source.length : lines.slice(0, at + 1).join("\n").length;
      editor.replace(pos, pos, "\n" + line);
      look(null);
      toast(`Added "${line}" to the program.`);
      then?.(n);
    };
    box.replaceChildren(
      h("header", {}, h("b", {}, `At ${where(s).join(", ")}`), h("button", { class: "plain", "aria-label": "Close", onclick: () => look(null) }, "Close")),
      h("dl", {}), h("canvas", { width: 440, height: 96, role: "img", "aria-label": "How it went here" }),
      h("div", { class: "acts" }, h("button", { class: "small main", onclick: () => watch() }, "Watch this place"), h("button", { class: "small", onclick: () => watch((n) => { pendingAsk = `why ${n}`; }) }, "Why is it like this here?")));
  }
  const dl = box.querySelector("dl")!;
  const rows = w.shows.map((sh, i) => [sh.text, say(f.layers[i][s.cell], sh.unit)]);
  if (f.flow) {
    let v = 0;
    for (let d = 0; d < w.dims; d++) v += f.flow[s.cell + d * w.count] ** 2;
    const fl = w.fields.find((x) => x.vector)!;
    rows.push([`speed of ${fl.name}`, say(Math.sqrt(v), fl.unit)]);
  }
  dl.replaceChildren(...rows.flatMap(([a, b]) => [h("dt", {}, a), h("dd", {}, b)]));
  const c = box.querySelector("canvas")!, g = c.getContext("2d")!, line = film.frames.map((x) => x.layers[0][s.cell]);
  const [lo, hi] = [Math.min(...line), Math.max(...line)], y = (v: number) => 86 - ((v - lo) / (hi - lo || 1)) * 74, x = (i: number) => (film!.track.times[i] / film!.end) * 440;
  g.clearRect(0, 0, 440, 96);
  g.strokeStyle = "#008a9e";
  g.lineWidth = 4;
  g.lineJoin = "round";
  g.beginPath();
  line.forEach((v, i) => g[i ? "lineTo" : "moveTo"](x(i), y(v)));
  g.stroke();
  g.fillStyle = "#10343a";
  g.fillRect(x(k) - 1, 0, 2, 96);
}
stage.onPick = (s) => look(s && here?.cell === s.cell ? null : s);

// ---- parameters ------------------------------------------------------------------------------------------

let waiting = 0;
function turned() {
  const w = world!, moved = w.params.some((p, i) => Math.abs(values[i] - w.values[i]) > 1e-12 * Math.max(1, Math.abs(values[i])));
  $("keep").hidden = !moved;
  $("back").hidden = !moved;
}
function set(i: number, v: number, from?: HTMLElement) {
  const p = world!.params[i];
  values[i] = Math.max(p.lo, Math.min(p.hi, v));
  const row = $("params").children[i] as HTMLElement, [box, range] = row.querySelectorAll("input");
  if (from !== range) range.value = String(shown(values[i], p.unit));
  if (from !== box) box.value = num(shown(values[i], p.unit));
  range.setAttribute("aria-valuetext", say(values[i], p.unit));
  row.classList.toggle("moved", Math.abs(values[i] - world!.values[i]) > 1e-9 * Math.max(1e-9, Math.abs(p.hi - p.lo)));
  turned();
}
function soon() {
  // Rerun as fast as the world allows, but never queue up more than one run.
  if (waiting) return;
  waiting = window.setTimeout(() => { waiting = 0; rerun(); }, coming && !coming.done ? 60 : 8);
}
function controls() {
  const w = world!;
  $("scenarios").replaceChildren(...(w.scenarios.length ? ["As written", ...w.scenarios] : []).map((s, i) => h("button", { class: "small", onclick: async () => {
    const v = i ? await runner.request<number[]>({ do: "scenario", name: s }) : w.values;
    before = film?.done ? film.track : before;
    v.forEach((x, k) => set(k, x));
    rerun();
  } }, s.replaceAll("_", " "))));
  $("params").replaceChildren(...w.params.map((p: Param, i) => {
    const [lo, hi] = [shown(p.lo, p.unit), shown(p.hi, p.unit)], id = `p-${p.name}`;
    const range = h("input", { type: "range", min: lo, max: hi, step: "any", value: shown(p.value, p.unit), id, style: `--home:${((shown(p.value, p.unit) - lo) / (hi - lo || 1)) * 100}%` });
    const box = h("input", { type: "text", inputmode: "decimal", value: num(shown(p.value, p.unit)), "aria-label": `${p.name}, exact value` });
    range.addEventListener("pointerdown", () => { if (film?.done) before = film.track; });
    range.addEventListener("keydown", (e) => {
      const d = ({ ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1 } as Record<string, number>)[e.key];
      if (d) { e.preventDefault(); set(i, values[i] + ((p.hi - p.lo) / 100) * d); soon(); }
    });
    range.addEventListener("input", () => { set(i, inside(+range.value, p.unit), range); soon(); });
    box.addEventListener("change", () => { const v = parseFloat(box.value); if (Number.isFinite(v)) { before = film?.done ? film.track : before; set(i, inside(v, p.unit)); rerun(); } else set(i, values[i]); });
    const u = p.unit.label;
    return h("div", { class: "param" }, h("label", { for: id }, p.name.replaceAll("_", " ")), h("span", { class: "value" }, box, h("span", {}, u.startsWith("1/") ? `per ${u.slice(2)}` : u)), range);
  }));
  if (!w.params.length) $("params").append(h("p", { class: "empty" }, "Nothing to turn yet. Add a line such as \"param heater = 6 from 0 to 60\"."));
  turned();
}
$("back").onclick = () => { before = film?.done ? film.track : before; world!.values.forEach((v, i) => set(i, v)); rerun(); };
$("keep").onclick = () => writeIn(world!.params.map((p, i) => [p.name, values[i]] as const).filter(([, v], i) => Math.abs(v - world!.values[i]) > 1e-12 * Math.max(1, Math.abs(v))));
/** Changes the numbers in the program text. */
function writeIn(list: (readonly [string, number])[]) {
  for (const [n, v] of list) {
    const p = world!.params.find((x) => x.name === n)!;
    const m = new RegExp(`(^|\\n)([ \\t]*param[ \\t]+${n}\\b[^\\n=]*=[ \\t]*)(-?[\\d.]+(?:e[+-]?\\d+)?)`).exec(source);
    if (!m || p.file !== 0) { toast(`${n} is not set in this file, so I left it alone.`); continue; }
    const from = m.index + m[1].length + m[2].length;
    // A unit written after the number stays, and the number is given in it.
    editor.replace(from, from + m[3].length, String(+shown(v, p.unit).toPrecision(5)));
  }
}

// ---- questions --------------------------------------------------------------------------------------------------

type Asked = { el: HTMLElement; stale: () => void };
let asked: Asked[] = [];
let pendingAsk = "";

function questions() {
  const w = world!, box = $("answers");
  // Keep answers to the same world; start afresh for another.
  if (box.dataset.world !== w.name) { box.replaceChildren(); asked = []; box.dataset.world = w.name; }
  const have = new Set([...box.children].map((c) => (c as HTMLElement).dataset.q));
  box.querySelectorAll(".offer").forEach((o) => o.remove());
  for (const q of w.questions) if (!have.has(q.text) || !asked.some((a) => a.el.dataset.q === q.text)) box.append(offer(q.text));
  const first = w.watches[0]?.name;
  $<HTMLInputElement>("question").placeholder = first ? `why ${first}` : "Watch something first";
  if (pendingAsk) { const q = pendingAsk; pendingAsk = ""; ask(q); }
}
const offer = (q: string) => h("div", { class: "offer", "data-q": q }, h("code", {}, q), h("button", { class: "small", onclick: (e: Event) => { const el = (e.target as HTMLElement).closest<HTMLElement>(".offer")!; ask(q, el); } }, "Ask"));

let busy = 0;
const queue: (() => void)[] = [];
function ask(q: string, instead?: HTMLElement) {
  const w = world!, box = $("answers"), at = source, was = [...values];
  const bar = h("progress", { max: 1, value: 0, "aria-label": "Working on it" }), note = h("span", { class: "note" }, "Waiting"), stop = h("button", { class: "small" }, "Stop");
  const body = h("div", { class: "working" }, bar, note, stop);
  const el = h("article", { class: "asked", "data-q": q }, h("h3", {}, h("code", {}, q)), body);
  if (instead) instead.replaceWith(el);
  else {
    [...box.children].find((c) => (c as HTMLElement).dataset.q === q)?.remove();
    box.prepend(el);
  }
  asked = asked.filter((a) => a.el.isConnected);
  document.querySelector<HTMLElement>("main")!.dataset.asked = "1";
  let job: Job | null = null, ended = false;
  let drawn: Drawn | null = null;
  const again = () => { body.replaceChildren(h("button", { class: "small", onclick: () => ask(q, el) }, "Ask again")); };
  const finish = () => { if (!ended) { ended = true; busy--; job?.end(); queue.shift()?.(); } };
  stop.onclick = () => { if (!job) { queue.splice(queue.indexOf(go), 1); return again(); } finish(); again(); };
  const go = async () => {
    busy++;
    job = new Job();
    const from = performance.now();
    job.on = (e) => { if (e.on === "progress") { if (drawn) return drawn.trying(e.note, e.done); bar.value = e.done; const t = (performance.now() - from) / 1000; note.textContent = e.note + (t > 5 && e.done > 0.15 ? `, about ${Math.max(1, Math.round((t / e.done) * (1 - e.done)))} s left` : ""); } };
    try {
      const r = await job.ask(at, was, q);
      if ("error" in r) body.replaceChildren(h("p", { class: "warning" }, r.error.message), ...(r.error.hint ? [h("p", {}, r.error.hint)] : []));
      else {
        // The answer first, then the attempt to break it.
        drawn = settle(el, body, r.answer, r.trail, w, at, was, () => harder());
        drawn.trying("", 0);
        drawn.tried(await job.challenge(false));
      }
    } catch (e) {
      if (drawn) (drawn as Drawn).tried(null);
      else if (!ended) body.replaceChildren(h("p", { class: "warning" }, `MESH itself broke on this question. ${(e as Error).message.slice(0, 200)}`));
    }
    finish();
  };
  const harder = async () => {
    const hard = new Job(), d = drawn!;
    hard.on = (e) => { if (e.on === "progress") d.trying(e.note, e.done); };
    d.trying("Asking again", 0);
    try {
      const r = await hard.ask(at, was, q);
      d.tried("error" in r ? null : await hard.challenge(true));
    } catch { d.tried(null); }
    hard.end();
  };
  if (busy < Math.max(1, Math.min(3, (navigator.hardwareConcurrency || 2) - 1))) void go();
  else queue.push(go);
}

function settle(el: HTMLElement, body: HTMLElement, a: Answer, trail: Float32Array | null, w: World, at: string, was: number[], harder: () => void): Drawn {
  const o = offsets(at), fresh = () => source === at;
  const causes = a.parts.find((p) => p.kind === "bars");
  const onLines = () => {
    if (causes?.kind === "bars" && fresh()) editor.causes(causes.bars.filter((b) => b.file === 0 && b.from !== null).map((b) => ({ from: o.toPage(b.from!), to: o.toPage(b.to!), share: b.share, note: `without it ${b.text}${causes.unit ? " " + causes.unit : ""}` })));
  };
  const drawn = answer(a, {
    challenge: harder,
    line: (b: Bar | null) => fresh() && editor.glow(b && b.from !== null ? [o.toPage(b.from), o.toPage(b.to!)] : null),
    use: (x) => { before = film?.done ? film.track : before; for (const c of x.changes) { const i = world!.params.findIndex((p) => p.name === c.name); if (i >= 0) set(i, c.value); } head = 1e9; rerun(el); },
    write: (x) => writeIn(x.changes.map((c) => [c.name, c.value] as const)),
    place: (x) => { before = film?.done ? film.track : before; place = x.place; head = 1e9; rerun(el); stage.mark(x.place!.cells); toast(`This is the world with ${x.place!.field} where it was found to help most. Undo takes it away.`); $("back").hidden = false; },
    influence: trail && w.dims > 1 ? (on) => {
      influence = on && world?.count === w.count ? { trail, of: [] } : null;
      if (on) { playing = false; head = Math.max(0, (film?.frames.length ?? 1) - 1); toast("Where the colour is gone, nothing that happened there mattered. Drag back through time to see where the rest came from."); }
      refresh();
    } : null,
  });
  body.replaceWith(drawn.el);
  void was;
  onLines();
  el.addEventListener("focusin", onLines);
  el.addEventListener("click", onLines);
  asked.push({ el, stale: () => {
    if (el.querySelector(".stale")) return;
    el.classList.add("old");
    el.querySelector("h3")!.append(h("button", { class: "small stale", onclick: () => { el.classList.remove("old"); ask(el.dataset.q!, el); } }, "Ask again"));
  } });
  return drawn;
}
$("ask").onsubmit = (e) => {
  e.preventDefault();
  const i = $<HTMLInputElement>("question"), q = i.value.trim() || (world?.watches.length ? i.placeholder : "");
  if (!q || !world) return;
  ask(q);
  i.value = "";
};
const undo = $("back").onclick!;
$("back").onclick = (e) => { place = null; stage.mark(null); (undo as (e: Event) => void).call($("back"), e); };

// ---- files and sharing ------------------------------------------------------------------------------------------------

function download(b: Blob, name: string) {
  const a = h("a", { href: URL.createObjectURL(b), download: name });
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 5000);
}
let bye = 0;
function toast(s: string) {
  const t = $("toast");
  t.textContent = s;
  t.classList.add("on");
  clearTimeout(bye);
  bye = window.setTimeout(() => t.classList.remove("on"), 5500);
}
const b64 = (b: Uint8Array) => btoa(Array.from(b, (c) => String.fromCharCode(c)).join("")).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
const squeeze = async (s: string) => b64(new Uint8Array(await new Response(new Blob([s]).stream().pipeThrough(new CompressionStream("deflate-raw"))).arrayBuffer()));
const unsqueeze = async (s: string) => {
  const b = Uint8Array.from(atob(s.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0));
  return new Response(new Blob([b]).stream().pipeThrough(new DecompressionStream("deflate-raw"))).text();
};
$("share").onclick = async () => {
  const known = LIBRARY.flatMap((g) => g.worlds).find((x) => x[2] === source);
  const url = new URL(location.href);
  url.hash = known ? known[0] : "p=" + (await squeeze(source));
  history.replaceState(null, "", url);
  try { await navigator.clipboard.writeText(url.href); toast("Copied a link to this world. The whole program is in the link; nothing was uploaded."); }
  catch { toast("The link to this world is in the address bar."); }
};
$("save").onclick = () => download(new Blob([source], { type: "text/plain" }), `${(world?.name ?? "world").toLowerCase()}.mesh`);
$("open").onclick = () => {
  const i = h("input", { type: "file", accept: ".mesh,.world,.txt,.md" });
  i.onchange = async () => { const f = i.files?.[0]; if (f) load(await f.text()); };
  i.click();
};
function load(text: string) {
  world = null;
  naming = "";
  editor.set(text.replace(/\r\n/g, "\n"));
  changed(editor.text, true);
}

// ---- dialogs ----------------------------------------------------------------------------------------------------------------

const dialog = (id: string, title: string, ...kids: (Node | string)[]) => {
  const d = $<HTMLDialogElement>(id);
  d.replaceChildren(h("header", {}, h("h2", {}, title), h("button", { class: "small", onclick: () => d.close() }, "Close")), ...kids);
  d.onclick = (e) => { if (e.target === d) d.close(); };
  d.showModal();
  return d;
};
$("worlds").onclick = () => {
  const d = dialog("pick", "Worlds", ...LIBRARY.map((g) => h("section", {}, h("h3", {}, g.group), h("ul", {}, ...g.worlds.map(([id, name, text]) => h("li", {}, h("button", { onclick: () => { d.close(); history.replaceState(null, "", "#" + id); load(text); } }, h("b", {}, name), h("span", {}, about(text)))))))),
    h("section", {}, h("h3", {}, "Your own"), h("ul", {}, h("li", {}, h("button", { onclick: () => { d.close(); history.replaceState(null, "", location.pathname); load(BLANK); } }, h("b", {}, "A new world"), h("span", {}, "Ten lines to start from."))))));
};
const BLANK = `# Say what this world is.
world Mine
space grid 64 x 48

field heat = 10
param power = 20 from 0 to 60

heat' = 0.02 * lap(heat) + power * circle(0.2, 0.4, 0.08) - 0.2 * (heat - 10)

watch far = average heat in circle(0.85, 0.4, 0.06)
show heat as warmth
run 30

why far
`;
$("guide").onclick = async () => {
  const w = await reader.request<{ version: string; help: { name: string; about: string; example: string }[]; functions: string[]; library: { name: string; text: string }[] }>({ do: "words" });
  const row = (a: string, b: string, c?: string) => h("div", { class: "entry" }, h("code", {}, a), h("p", {}, b), ...(c ? [h("code", { class: "example" }, c)] : []));
  dialog("book", "The language",
    h("p", { class: "lead" }, "A program lists what a world contains, one statement to a line. A rule such as heat' = 0.1 * lap(heat) says how fast a field changes. ", h("a", { href: "https://github.com/harsh11067/mesh-lang/blob/main/docs/guide.md" }, "Read the guide")),
    h("h3", {}, "Statements and questions"), ...w.help.map((x) => row(x.name, x.about, x.example)),
    h("h3", {}, "Functions"), ...w.functions.map((f) => { const [a, b] = f.split(/: |, (?=the )/); return row(a, b ? b[0].toUpperCase() + b.slice(1) + "." : ""); }),
    h("h3", {}, "Libraries"), ...w.library.map((l) => h("details", {}, h("summary", {}, `use ${l.name}`), h("pre", {}, l.text))));
};
$("under").onclick = async () => {
  if (!world) return;
  const kinds: ["ir" | "adjoint" | "llvm" | "wasm", string, string][] = [
    ["ir", "Kernels", "Your rules, as the small loops MESH compiles. Each is one pass over the cells."],
    ["adjoint", "Backwards", "The same loops, differentiated: they carry influence back through time, which is how questions are answered."],
    ["llvm", "LLVM", "What \"mesh run --backend llvm\" gives to LLVM to optimise for your processor."],
    ["wasm", "WebAssembly", "What is running in this page right now."],
  ];
  const pre = h("pre", { tabindex: "0" }), note = h("p", { class: "lead" });
  const nav = h("div", { class: "choices" }, ...kinds.map(([k, name, text]) => h("button", { class: "small", "data-k": k, onclick: () => show(k, text) }, name)));
  const show = async (k: "ir" | "adjoint" | "llvm" | "wasm", text: string) => {
    nav.querySelectorAll("button").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.k === k)));
    note.textContent = text;
    const b = await runner.request<Uint8Array>({ do: "code", kind: k });
    if (k === "wasm") {
      const hex = Array.from(b.subarray(0, 1600), (x) => x.toString(16).padStart(2, "0"));
      pre.textContent = hex.reduce((s, x, i) => s + x + (i % 32 === 31 ? "\n" : " "), "") + `\n\n${b.length.toLocaleString("en")} bytes in all.`;
      note.append(" ", h("button", { class: "small", onclick: () => download(new Blob([b as BlobPart], { type: "application/wasm" }), `${world!.name.toLowerCase()}.wasm`) }, "Save it"));
    } else pre.textContent = new TextDecoder().decode(b);
  };
  dialog("made", "What the compiler made", nav, note, pre);
  void show("ir", kinds[0][2]);
};

for (const b of document.querySelectorAll<HTMLElement>(".tabs button")) b.onclick = () => {
  document.querySelectorAll(".tabs button").forEach((x) => x.setAttribute("aria-selected", String(x === b)));
  document.querySelector<HTMLElement>("main")!.dataset.tab = b.dataset.tab!;
};
document.addEventListener("keydown", (e) => {
  const t = e.target as HTMLElement;
  if (e.key === " " && (t === document.body || t.id === "stage")) { e.preventDefault(); play(); }
  if (e.key === "Escape" && here) look(null);
});

// ---- beginning ------------------------------------------------------------------------------------------------------------------

async function begin() {
  const all = LIBRARY.flatMap((g) => g.worlds), hash = decodeURIComponent(location.hash.slice(1));
  const known = all.find((w) => w[0] === hash);
  let text = known?.[2] ?? (hash ? null : saved) ?? all[0][2];
  if (hash.startsWith("p=")) try { text = await unsqueeze(hash.slice(2)); } catch { toast("That link is damaged, so here is the room instead."); }
  load(text);
}
addEventListener("hashchange", () => void begin());
void begin();
// For tests, which need to know when the world has arrived.
Object.assign(window, { mesh: { state: () => ({ frames: film?.frames.length ?? 0, done: !!film?.done && film === coming, head, name: world?.name, problems: !$("trouble").hidden, readings: film?.track.readings.at(-1) ? [...film.track.readings.at(-1)!] : [] }), stage } });
