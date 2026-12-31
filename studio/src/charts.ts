// The charts: one strip per watched number under the world, and curves inside answers.

import type { Part, Watch } from "./engine.ts";
import { h, num, say, shown, svg } from "./text.ts";

const LINES = ["#008a9e", "#d8371a", "#2b55d9", "#b07a00"];

export type Track = { times: number[]; readings: Float64Array[] };

/** A strip chart: time runs along all of them together, and dragging moves the playhead. */
export class Strips {
  private rows: { watch: Watch; index: number; canvas: HTMLCanvasElement; now: HTMLElement; data: [number, number][] }[] = [];
  private now: Track = { times: [], readings: [] };
  private before: Track | null = null;
  private end = 1;
  private at = 0;
  private over: number | null = null;
  onScrub: (t: number) => void = () => {};

  constructor(private root: HTMLElement) {
    let down = false;
    const t = (e: PointerEvent) => {
      const c = this.rows[0]?.canvas.getBoundingClientRect();
      return c ? Math.max(0, Math.min(1, (e.clientX - c.left - 7) / (c.width - 14))) * this.end : 0;
    };
    root.addEventListener("pointerdown", (e) => {
      if (!(e.target as HTMLElement).closest("canvas")) return;
      down = true;
      root.setPointerCapture(e.pointerId);
      this.onScrub(t(e));
    });
    root.addEventListener("pointermove", (e) => {
      if (down) this.onScrub(t(e));
      this.over = (e.target as HTMLElement).closest("canvas") || down ? t(e) : null;
      this.draw();
    });
    const stop = () => { down = false; };
    root.addEventListener("pointerup", stop);
    root.addEventListener("pointercancel", stop);
    root.addEventListener("pointerleave", () => { this.over = null; this.draw(); });
    new ResizeObserver(() => this.draw()).observe(root);
  }

  open(watches: Watch[], data: { watch: string; points: [number, number][] }[], end: number) {
    this.end = end;
    this.before = null;
    this.now = { times: [], readings: [] };
    this.root.replaceChildren();
    this.rows = watches.map((w, index) => {
      const canvas = h("canvas", { role: "img", "aria-label": `${w.name} over time` }), now = h("span", { class: "reading" });
      this.root.append(h("div", { class: "strip" }, h("div", { class: "strip-name" }, h("span", {}, w.name), now), canvas));
      return { watch: w, index, canvas, now, data: data.find((d) => d.watch === w.name)?.points ?? [] };
    });
  }
  update(now: Track, before: Track | null, end: number, at: number) {
    [this.now, this.before, this.end, this.at] = [now, before, end || 1, at];
    this.draw();
  }

  private read(tr: Track, i: number, t: number): number | null {
    const n = tr.times.length;
    if (!n || t > tr.times[n - 1] * 1.0001 + 1e-12) return null;
    let k = 0;
    while (k + 1 < n && tr.times[k + 1] <= t) k++;
    if (k + 1 >= n) return tr.readings[k][i];
    const f = (t - tr.times[k]) / (tr.times[k + 1] - tr.times[k] || 1);
    return tr.readings[k][i] * (1 - f) + tr.readings[k + 1][i] * f;
  }

  draw() {
    const dpr = Math.min(2, devicePixelRatio || 1);
    for (const r of this.rows) {
      const c = r.canvas, w = c.clientWidth, hh = c.clientHeight;
      if (!w || !hh) continue;
      if (c.width !== Math.round(w * dpr) || c.height !== Math.round(hh * dpr)) [c.width, c.height] = [Math.round(w * dpr), Math.round(hh * dpr)];
      const g = c.getContext("2d")!, u = r.watch.unit;
      g.setTransform(dpr, 0, 0, dpr, 0, 0);
      g.clearRect(0, 0, w, hh);
      const all = [...this.now.readings.map((v) => v[r.index]), ...(this.before?.readings.map((v) => v[r.index]) ?? []), ...r.data.map((d) => d[1])].filter(Number.isFinite);
      let [lo, hi] = [Math.min(...all), Math.max(...all)];
      if (!(hi - lo > 1e-9 * Math.max(Math.abs(hi), Math.abs(lo), 1e-30))) [lo, hi] = [lo - 0.5, hi + 0.5];
      const x = (t: number) => 7 + (t / this.end) * (w - 14), y = (v: number) => hh - 6 - ((v - lo) / (hi - lo)) * (hh - 12);
      g.strokeStyle = "#e3e8e9";
      g.lineWidth = 1;
      g.beginPath();
      g.moveTo(0, hh - 0.5);
      g.lineTo(w, hh - 0.5);
      g.stroke();
      const line = (t: Track, colour: string, width: number) => {
        g.strokeStyle = colour;
        g.lineWidth = width;
        g.lineJoin = "round";
        g.beginPath();
        t.times.forEach((s, k) => g[k ? "lineTo" : "moveTo"](x(s), y(t.readings[k][r.index])));
        g.stroke();
      };
      if (this.before) line(this.before, "#b9c5c8", 1.5);
      line(this.now, LINES[0], 2);
      for (const [t, v] of r.data) {
        g.fillStyle = "#fff";
        g.beginPath();
        g.arc(x(t), y(v), 5, 0, 7);
        g.fill();
        g.fillStyle = "#10343a";
        g.beginPath();
        g.arc(x(t), y(v), 3, 0, 7);
        g.fill();
      }
      const at = this.over ?? this.at, v = this.read(this.now, r.index, at);
      g.strokeStyle = "#10343a";
      g.lineWidth = 1;
      g.beginPath();
      g.moveTo(Math.round(x(at)) + 0.5, 0);
      g.lineTo(Math.round(x(at)) + 0.5, hh);
      g.stroke();
      if (v !== null) {
        g.fillStyle = "#fff";
        g.beginPath();
        g.arc(x(at), y(v), 6, 0, 7);
        g.fill();
        g.fillStyle = LINES[0];
        g.beginPath();
        g.arc(x(at), y(v), 4, 0, 7);
        g.fill();
      }
      r.now.textContent = v === null ? "" : say(v, u);
    }
  }
  csv(time: { label: string; factor: number; offset: number }): string {
    const head = [`time${time.label ? ` (${time.label})` : ""}`, ...this.rows.map((r) => r.watch.name + (r.watch.unit.label ? ` (${r.watch.unit.label})` : ""))];
    return [head.join(","), ...this.now.times.map((t, k) => [shown(t, time), ...this.rows.map((r) => shown(this.now.readings[k][r.index], r.watch.unit))].join(","))].join("\n") + "\n";
  }
}

function ticks(lo: number, hi: number, n: number): number[] {
  const raw = (hi - lo) / n, p = 10 ** Math.floor(Math.log10(raw)), s = [1, 2, 5, 10].map((k) => k * p).find((k) => k >= raw)!;
  const out = [];
  for (let v = Math.ceil(lo / s) * s; v <= hi + s * 1e-6; v += s) out.push(Math.abs(v) < s * 1e-6 ? 0 : v);
  return out;
}

export function curve(p: Extract<Part, { kind: "curve" }>): HTMLElement {
  const [W, H, L, R, T, B] = [340, 176, 44, 12, 10, 34];
  const pts = p.series.flatMap((s) => s.points).filter((q) => Number.isFinite(q[1]));
  let [x0, x1] = [Math.min(...pts.map((q) => q[0])), Math.max(...pts.map((q) => q[0]))];
  let [y0, y1] = [Math.min(...pts.map((q) => q[1]), p.limit ?? Infinity), Math.max(...pts.map((q) => q[1]), p.limit ?? -Infinity)];
  if (x1 <= x0) x1 = x0 + 1;
  if (!(y1 - y0 > 1e-9 * Math.abs(y1))) [y0, y1] = [y0 - 0.5, y1 + 0.5];
  const m = (y1 - y0) * 0.06;
  [y0, y1] = [y0 - m, y1 + m];
  const x = (v: number) => L + ((v - x0) / (x1 - x0)) * (W - L - R), y = (v: number) => T + (1 - (v - y0) / (y1 - y0)) * (H - T - B);
  const s = svg("svg", { viewBox: `0 0 ${W} ${H}`, role: "img", "aria-label": p.title });
  for (const v of ticks(y0, y1, 4)) s.append(svg("line", { x1: L, x2: W - R, y1: y(v), y2: y(v), class: "grid" }), svg("text", { x: L - 6, y: y(v) + 4, class: "tick", "text-anchor": "end" }, num(v)));
  for (const v of ticks(x0, x1, 5)) s.append(svg("text", { x: x(v), y: H - B + 15, class: "tick", "text-anchor": "middle" }, num(v)));
  s.append(svg("text", { x: (L + W - R) / 2, y: H - 3, class: "axis", "text-anchor": "middle" }, p.x));
  if (p.limit !== null) s.append(svg("line", { x1: L, x2: W - R, y1: y(p.limit), y2: y(p.limit), class: "limit" }));
  p.series.forEach((q, i) => {
    const c = LINES[i % LINES.length], ok = q.points.filter((v) => Number.isFinite(v[1]));
    if (q.dots) for (const v of ok) s.append(svg("circle", { cx: x(v[0]), cy: y(v[1]), r: 3.5, fill: p.series.length > 1 ? "#10343a" : c, stroke: "#fff", "stroke-width": 2 }));
    else s.append(svg("polyline", { points: ok.map((v) => `${x(v[0]).toFixed(1)},${y(v[1]).toFixed(1)}`).join(" "), fill: "none", stroke: c, "stroke-width": 2, "stroke-linejoin": "round" }));
  });
  const cross = svg("line", { y1: T, y2: H - B, class: "cross", visibility: "hidden" }), tip = h("div", { class: "tip", hidden: true });
  s.append(cross);
  const box = h("figure", { class: "curve" }, h("figcaption", {}, p.title));
  const plot = h("div", { class: "plot" });
  plot.append(s, tip);
  plot.addEventListener("pointermove", (e) => {
    const b = s.getBoundingClientRect(), v = x0 + (((e.clientX - b.left) / b.width) * W - L) / (W - L - R) * (x1 - x0);
    const near = p.series.map((q) => q.points.reduce((a, c) => (Math.abs(c[0] - v) < Math.abs(a[0] - v) ? c : a), q.points[0]));
    if (!near[0]) return;
    cross.setAttribute("x1", String(x(near[0][0])));
    cross.setAttribute("x2", String(x(near[0][0])));
    cross.setAttribute("visibility", "visible");
    tip.hidden = false;
    tip.replaceChildren(h("b", {}, num(near[0][0])), ...near.map((n, i) => h("span", {}, (p.series.length > 1 ? p.series[i].name + " " : "") + num(n[1]))));
    const px = (x(near[0][0]) / W) * b.width;
    tip.style.left = `${Math.min(b.width - tip.offsetWidth, Math.max(0, px + (px > b.width / 2 ? -tip.offsetWidth - 8 : 8)))}px`;
  });
  plot.addEventListener("pointerleave", () => { tip.hidden = true; cross.setAttribute("visibility", "hidden"); });
  box.append(plot);
  if (p.series.length > 1) box.append(h("ul", { class: "key" }, ...p.series.map((q, i) => h("li", {}, h("i", { style: `background:${q.dots ? "#10343a" : LINES[i % LINES.length]}`, class: q.dots ? "dot" : "" }), q.name))));
  return box;
}
