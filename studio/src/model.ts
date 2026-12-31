// What a world looks like as a thing: a room, a wall, a lamp, a town. A program says which with
// `model room`. All of this is drawing. The regions, walls and colours come from the program;
// furniture, trees and houses are put in for scale and take no part in any result.

import type { Region, Shape, World } from "./engine.ts";

export type V3 = [number, number, number];
type V2 = [number, number];
/** Triangles from one place in the list to another. Those with a side are left out while the
    camera is on that side, so that one can look in. */
export type Part = { from: number; n: number; away?: V3 };
export type Model = {
  /** Puts the picture of the world (x, y, and z out of it) into the scene. */
  frame: Float32Array;
  lo: V3; hi: V3;
  /** Where one looks from first. */
  home: V2;
  solid: Float32Array; parts: Part[]; glass: Float32Array; panes: Part[];
  /** Whether the picture itself is drawn, whether as a block with sides, and how thick. */
  sheet: boolean; block: boolean; deep: number;
  /** How far values rise, and how round the picture is. */
  lift: number; bend: number;
  /** The height of the table it stands on, and where the light comes from. */
  floor: number; sun: V3;
  /** Regions that are drawn as things, so they need no outline. */
  drawn: Set<Region>;
  /** Whether outlines stand up, whether a curve is drawn over the picture, whether the picture tiles,
      and whether anything moves with the values. */
  posts: boolean; curve: boolean; tiles: boolean; moves: boolean;
};

const WHITE: V3 = [0.965, 0.975, 0.975], SLATE: V3 = [0.23, 0.34, 0.37], STEEL: V3 = [0.70, 0.76, 0.78], WOOD: V3 = [0.82, 0.68, 0.50], INK: V3 = [0.10, 0.22, 0.25];
const GRASS: V3 = [0.60, 0.72, 0.52], LEAF: V3 = [0.36, 0.54, 0.38], SAND: V3 = [0.90, 0.82, 0.64], BRICK: V3 = [0.76, 0.46, 0.35], STONE: V3 = [0.80, 0.83, 0.83], ROOF: V3 = [0.74, 0.42, 0.32], BLACK: V3 = [0.13, 0.15, 0.16];
/** Numbers for each corner: place, direction, colour and how much of the world's colour replaces it, where that is, and how it moves. */
export const CORNER = 13;
const PLAN = new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);
/** The picture stood upright: up is up, and what sticks out of it comes towards you. */
const upright = (z: number, x = 0) => new Float32Array([1, 0, 0, 0, 0, 0, 1, 0, 0, -1, 0, 0, x, 0, z, 1]);
const unit = (a: V3): V3 => { const l = Math.hypot(...a) || 1; return [a[0] / l, a[1] / l, a[2] / l]; };
const cross = (a: V3, b: V3): V3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const mix = (a: V3, b: V3, k: number): V3 => [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];

/** The same every time, so that a town does not move house. */
function dice(seed: number) {
  return () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** Makes things out of triangles. */
class Shop {
  out: number[] = [];
  parts: Part[] = [];
  frame: Float32Array | null = null;
  colour: V3 = WHITE;
  /** How much of the world's own colour a corner takes, and from where. */
  tint: number | ((p: V3) => number) = 0;
  spot: (p: V3) => V2 = () => [0, 0];
  /** 1: rides on the surface. 2: as tall as the first quantity there. */
  move = 0;

  private put(p: V3, n: V3) {
    const f = this.frame, t = typeof this.tint === "number" ? this.tint : this.tint(p), s = t || this.move ? this.spot(p) : [0, 0];
    const q = f ? [0, 1, 2].map((i) => f[i] * p[0] + f[4 + i] * p[1] + f[8 + i] * p[2] + f[12 + i]) : p, m = f ? [0, 1, 2].map((i) => f[i] * n[0] + f[4 + i] * n[1] + f[8 + i] * n[2]) : n;
    this.out.push(q[0], q[1], q[2], m[0], m[1], m[2], this.colour[0], this.colour[1], this.colour[2], t, s[0], s[1], this.move);
  }
  tri(a: V3, b: V3, c: V3, n?: V3) {
    const m = n ?? unit(cross([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]));
    this.put(a, m); this.put(b, m); this.put(c, m);
  }
  quad(a: V3, b: V3, c: V3, d: V3, n?: V3) { this.tri(a, b, c, n); this.tri(a, c, d, n); }
  /** A flat piece cut into many, so that colours can change along it. */
  sheet(a: V3, b: V3, d: V3, m: number, k: number, n: V3) {
    const at = (u: number, v: number): V3 => [0, 1, 2].map((i) => a[i] + (b[i] - a[i]) * u + (d[i] - a[i]) * v) as V3;
    for (let j = 0; j < k; j++) for (let i = 0; i < m; i++) this.quad(at(i / m, j / k), at((i + 1) / m, j / k), at((i + 1) / m, (j + 1) / k), at(i / m, (j + 1) / k), n);
  }
  box(p: V3, q: V3, top?: V3) {
    const [x0, y0, z0] = [0, 1, 2].map((i) => Math.min(p[i], q[i])), [x1, y1, z1] = [0, 1, 2].map((i) => Math.max(p[i], q[i])), was = this.colour;
    if (top) this.colour = top;
    this.quad([x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1], [0, 0, 1]);
    this.colour = was;
    this.quad([x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0], [0, 0, -1]);
    this.quad([x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1], [0, -1, 0]);
    this.quad([x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1], [0, 1, 0]);
    this.quad([x0, y0, z0], [x0, y1, z0], [x0, y1, z1], [x0, y0, z1], [-1, 0, 0]);
    this.quad([x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1], [1, 0, 0]);
  }
  prism(ring: V2[], z0: number, z1: number, top?: V3) {
    const n = ring.length, c: V2 = [ring.reduce((s, p) => s + p[0], 0) / n, ring.reduce((s, p) => s + p[1], 0) / n], was = this.colour;
    ring.forEach((p, i) => {
      const q = ring[(i + 1) % n];
      let m = unit([q[1] - p[1], p[0] - q[0], 0]);
      if (m[0] * (p[0] - c[0]) + m[1] * (p[1] - c[1]) < 0) m = [-m[0], -m[1], 0];
      this.quad([...p, z0], [...q, z0], [...q, z1], [...p, z1], m);
      if (top) this.colour = top;
      this.tri([...c, z1], [...p, z1], [...q, z1], [0, 0, 1]);
      this.colour = was;
    });
  }
  /** A round bar, or a cone. */
  tube(a: V3, b: V3, ra: number, rb = ra, n = 14, caps = true) {
    const d = unit([b[0] - a[0], b[1] - a[1], b[2] - a[2]]), u = unit(cross(Math.abs(d[2]) > 0.9 ? [1, 0, 0] : [0, 0, 1], d)), v = cross(d, u);
    const at = (c: V3, r: number, k: number): [V3, V3] => { const t = (k / n) * 2 * Math.PI, m: V3 = [0, 1, 2].map((i) => u[i] * Math.cos(t) + v[i] * Math.sin(t)) as V3; return [[c[0] + m[0] * r, c[1] + m[1] * r, c[2] + m[2] * r], m]; };
    for (let k = 0; k < n; k++) {
      const [p, m] = at(a, ra, k), [q, l] = at(a, ra, k + 1), [r] = at(b, rb, k + 1), [s] = at(b, rb, k);
      this.put(p, m); this.put(q, l); this.put(r, l); this.put(p, m); this.put(r, l); this.put(s, m);
      if (caps) { if (ra > 0) this.tri(a, p, q, [-d[0], -d[1], -d[2]]); if (rb > 0) this.tri(b, s, r, d); }
    }
  }
  ball(c: V3, r: V3, n = 18) {
    const m = n >> 1, at = (i: number, j: number): [V3, V3] => {
      const a = (i / n) * 2 * Math.PI, b = (j / m - 0.5) * Math.PI, e: V3 = [Math.cos(a) * Math.cos(b), Math.sin(a) * Math.cos(b), Math.sin(b)];
      return [[c[0] + e[0] * r[0], c[1] + e[1] * r[1], c[2] + e[2] * r[2]], unit([e[0] / r[0], e[1] / r[1], e[2] / r[2]])];
    };
    for (let j = 0; j < m; j++) for (let i = 0; i < n; i++) for (const [p, q] of [[0, 0], [1, 0], [1, 1], [0, 0], [1, 1], [0, 1]]) this.put(...at(i + p, j + q));
  }
  /** Turned on a lathe: a list of radius and height. */
  lathe(x: number, y: number, line: V2[], n = 44) {
    const slope = line.slice(1).map(([r1, z1], k): V2 => { const [r0, z0] = line[k], l = Math.hypot(r1 - r0, z1 - z0) || 1; return [(z1 - z0) / l, (r0 - r1) / l]; });
    // Gentle bends are round, sharp ones are edges.
    const bend = (k: number, other: number): V2 => { const a = slope[k], b = slope[other]; if (!b || a[0] * b[0] + a[1] * b[1] < 0.6) return a; const l = Math.hypot(a[0] + b[0], a[1] + b[1]); return [(a[0] + b[0]) / l, (a[1] + b[1]) / l]; };
    slope.forEach((_, k) => {
      const [r0, z0] = line[k], [r1, z1] = line[k + 1], lo = bend(k, k - 1), hi = bend(k, k + 1);
      const at = (i: number, r: number, z: number, [m, h]: V2): [V3, V3] => { const a = (i / n) * 2 * Math.PI; return [[x + r * Math.cos(a), y + r * Math.sin(a), z], [m * Math.cos(a), m * Math.sin(a), h]]; };
      for (let i = 0; i < n; i++) for (const [o, r, z, q] of [[0, r0, z0, lo], [1, r0, z0, lo], [1, r1, z1, hi], [0, r0, z0, lo], [1, r1, z1, hi], [0, r1, z1, hi]] as [number, number, number, V2][]) this.put(...at(i + o, r, z, q));
    });
  }
  /** Everything made in here belongs to one side. */
  side(away: V3 | undefined, make: () => void) {
    const from = this.out.length / CORNER;
    make();
    this.parts.push({ from, n: this.out.length / CORNER - from, away });
  }
  done() {
    // What was not given a side is drawn whatever the camera does.
    const all = this.out.length / CORNER, gaps: Part[] = [];
    let at = 0;
    for (const p of this.parts) { if (p.from > at) gaps.push({ from: at, n: p.from - at }); at = p.from + p.n; }
    if (all > at) gaps.push({ from: at, n: all - at });
    return { list: Float32Array.from(this.out), parts: [...gaps, ...this.parts] };
  }
}

// ---- things ----------------------------------------------------------------------------------------

/** A house with a pitched roof, turned by an angle. */
function house(s: Shop, x: number, y: number, z: number, w: number, d: number, h: number, turn: number, roof = ROOF, tints: [number, number] = [0, 0]) {
  const [c, k] = [Math.cos(turn), Math.sin(turn)], at = (a: number, b: number, e: number): V3 => [x + a * c - b * k, y + a * k + b * c, z + e], [p, q] = [w / 2, d / 2], was = s.colour;
  s.tint = tints[0];
  for (const [a, b, e, f] of [[-p, -q, p, -q], [p, -q, p, q], [p, q, -p, q], [-p, q, -p, -q]]) s.quad(at(a, b, 0), at(e, f, 0), at(e, f, h), at(a, b, h));
  s.tri(at(-p, -q, h), at(-p, q, h), at(-p, 0, h * 1.65));
  s.tri(at(p, -q, h), at(p, q, h), at(p, 0, h * 1.65));
  s.colour = roof;
  s.tint = tints[1];
  const [o, e] = [p * 1.12, q * 1.18];
  s.quad(at(-o, -e, h * 0.9), at(o, -e, h * 0.9), at(o, 0, h * 1.7), at(-o, 0, h * 1.7));
  s.quad(at(-o, e, h * 0.9), at(o, e, h * 0.9), at(o, 0, h * 1.7), at(-o, 0, h * 1.7));
  s.colour = was;
  s.tint = 0;
}
function tree(s: Shop, x: number, y: number, z: number, h: number, leaf = LEAF, tint = 0, n = 7) {
  const was = s.colour;
  s.colour = [0.50, 0.40, 0.31];
  s.tint = tint * 0.6;
  s.tube([x, y, z], [x, y, z + h * 0.35], h * 0.05, h * 0.04, 5, false);
  s.colour = leaf;
  s.tint = tint;
  s.tube([x, y, z + h * 0.24], [x, y, z + h * 0.72], h * 0.24, h * 0.05, n);
  s.tube([x, y, z + h * 0.54], [x, y, z + h], h * 0.18, 0, n);
  s.colour = was;
  s.tint = 0;
}
/** A tree with a round crown. */
function shade(s: Shop, x: number, y: number, z: number, h: number) {
  const was = s.colour;
  s.colour = [0.50, 0.40, 0.31];
  s.tube([x, y, z], [x, y, z + h * 0.6], h * 0.035, h * 0.022, 8, false);
  for (const [a, b, c, r, k] of [[0, 0, 0.72, 0.24, 0], [0.13, 0.05, 0.6, 0.17, 0.3], [-0.14, -0.03, 0.62, 0.18, 0.15], [0.02, -0.12, 0.57, 0.15, 0.4]]) { s.colour = mix(LEAF, GRASS, k); s.ball([x + a * h, y + b * h, z + c * h], [r * h, r * h, r * h * 0.82], 16); }
  s.colour = was;
}
function radiator(s: Shop, a: V3, b: V3, tint: number) {
  const long = b[1] - a[1] > b[0] - a[0] ? 1 : 0, l = b[long] - a[long], n = Math.max(3, Math.round(l / 0.026)), w = l / n;
  s.tint = tint;
  for (let k = 0; k < n; k++) {
    const p: V3 = [...a], q: V3 = [...b];
    p[long] = a[long] + (k + 0.14) * w;
    q[long] = a[long] + (k + 0.86) * w;
    s.box(p, q);
  }
  const m = 1 - long, c = (a[m] + b[m]) / 2, r = (b[m] - a[m]) * 0.2;
  for (const z of [a[2] + (b[2] - a[2]) * 0.14, a[2] + (b[2] - a[2]) * 0.86]) { const p: V3 = [0, 0, z - r], q: V3 = [0, 0, z + r]; p[m] = c - r; q[m] = c + r; p[long] = a[long]; q[long] = b[long]; s.box(p, q); }
  s.tint = 0;
}
function desk(s: Shop, x: number, y: number, w: number, h: number) {
  const d = w * 0.52, t = h * 0.09, leg = w * 0.035;
  s.colour = WOOD;
  s.box([x - w / 2, y - d / 2, h - t], [x + w / 2, y + d / 2, h]);
  s.colour = WHITE;
  for (const a of [-1, 1]) for (const b of [-1, 1]) s.box([x + a * (w / 2 - leg * 2) - leg / 2, y + b * (d / 2 - leg * 2) - leg / 2, 0], [x + a * (w / 2 - leg * 2) + leg / 2, y + b * (d / 2 - leg * 2) + leg / 2, h - t]);
  s.colour = SLATE;
  s.box([x - w * 0.17, y + d * 0.1, h + h * 0.08], [x + w * 0.17, y + d * 0.14, h + h * 0.48]);
  s.box([x - w * 0.02, y + d * 0.1, h], [x + w * 0.02, y + d * 0.14, h + h * 0.1]);
  s.colour = WHITE;
  // A chair on the near side.
  const [cy, c, seat] = [y - d * 0.95, w * 0.16, h * 0.62];
  s.box([x - c, cy - c, seat - t], [x + c, cy + c, seat]);
  s.box([x - c, cy - c, seat], [x + c, cy - c * 0.75, seat + h * 0.62]);
  for (const a of [-1, 1]) for (const b of [-1, 1]) s.box([x + a * c * 0.85 - leg / 3, cy + b * c * 0.85 - leg / 3, 0], [x + a * c * 0.85 + leg / 3, cy + b * c * 0.85 + leg / 3, seat - t]);
}
function sofa(s: Shop, x: number, y: number, w: number, d: number, h: number, faces: -1 | 1) {
  // Its back is away from where it faces, along x.
  const b = x - (faces * d) / 2, f = x + (faces * d) / 2, arm = w * 0.09;
  s.colour = [0.55, 0.70, 0.72];
  s.box([b, y - w / 2, h * 0.12], [f, y + w / 2, h * 0.46]);
  s.box([b, y - w / 2, h * 0.12], [b + faces * d * 0.26, y + w / 2, h]);
  for (const k of [-1, 1]) s.box([b, y + k * (w / 2), h * 0.12], [f, y + k * (w / 2 - arm), h * 0.66]);
  s.colour = [0.66, 0.79, 0.80];
  for (const k of [-1, 0]) s.box([b + faces * d * 0.27, y + (k * (w - 2 * arm)) / 2 + 0.003, h * 0.46], [f + faces * 0.004, y + ((k + 1) * (w - 2 * arm)) / 2 - 0.003, h * 0.56]);
  s.colour = WHITE;
}
function boat(s: Shop, x: number, y: number, l: number, turn: number, sail: boolean) {
  const [c, k] = [Math.cos(turn), Math.sin(turn)], at = (a: number, b: number, z: number): V3 => [x + a * c - b * k, y + a * k + b * c, z], h = l * 0.24, w = l * 0.2;
  const deck: V2[] = [[-l / 2, -w], [l * 0.2, -w], [l / 2, 0], [l * 0.2, w], [-l / 2, w]];
  s.colour = WHITE;
  deck.forEach((p, i) => { const q = deck[(i + 1) % 5]; s.quad(at(p[0] * 0.82, p[1] * 0.6, -h * 0.5), at(q[0] * 0.82, q[1] * 0.6, -h * 0.5), at(...q, h), at(...p, h)); s.colour = WOOD; s.tri(at(0, 0, h * 0.8), at(...p, h * 0.8), at(...q, h * 0.8), [0, 0, 1]); s.colour = WHITE; });
  if (sail) { s.tube(at(0, 0, h), at(0, 0, l * 1.15), l * 0.02, l * 0.012, 5); s.tri(at(-l * 0.42, 0, h * 1.6), at(-l * 0.02, 0, h * 1.6), at(-l * 0.02, 0, l * 1.1)); s.tri(at(l * 0.42, 0, h * 1.4), at(l * 0.02, 0, h * 1.4), at(l * 0.02, 0, l * 0.95)); }
  else { s.box(at(-l * 0.3, -w * 0.5, h), at(l * 0.02, w * 0.5, h * 2.2)); s.colour = SLATE; s.box(at(-l * 0.2, -w * 0.2, h * 2.2), at(-l * 0.1, w * 0.2, h * 3)); s.colour = WHITE; }
}

// ---- where things are ------------------------------------------------------------------------------

const names = {
  heater: /heat|radiat|stove|boiler|fire|oven/i, window: /window|glass|pane/i, door: /door/i, desk: /desk|table|work/i, sofa: /sofa|couch|bed|seat/i,
  shore: /shore|beach|bank/i, paddle: /paddle|wave_?maker/i, building: /school|hospital|station|market|office/i, houses: /village|town|harbour|harbor|camp|farm/i,
};

class Site {
  s = new Shop();
  g = new Shop();
  drawn = new Set<Region>();
  sx: number; sy: number; sz: number;
  constructor(public w: World, public regions: Region[], public wall: Uint8Array, size: V3, public k: number) { [this.sx, this.sy, this.sz] = size; }
  /** The rectangle around a region, in the units of the model. */
  span(r: Region): [number, number, number, number] | null {
    let q: Shape = r.shape;
    while ("a" in q) q = q.a;
    const v = q.v, k = this.k, cx = (x: number) => Math.min(this.sx, Math.max(0, x * k)), cy = (y: number) => Math.min(this.sy, Math.max(0, y * k));
    if (q.k === "rect" && v.length === 4) return [cx(Math.min(v[0], v[2])), cy(Math.min(v[1], v[3])), cx(Math.max(v[0], v[2])), cy(Math.max(v[1], v[3]))];
    if (q.k === "circle") return [cx(v[0] - v[2]), cy(v[1] - v[2]), cx(v[0] + v[2]), cy(v[1] + v[2])];
    if (q.k === "point") return [cx(v[0]), cy(v[1]), cx(v[0]), cy(v[1])];
    return null;
  }
  find(what: RegExp) { return this.regions.filter((r) => r.role !== "wall" && what.test(r.name)); }
  uv = (p: V3): V2 => [Math.min(1, Math.max(0, p[0] / this.sx)), Math.min(1, Math.max(0, p[1] / this.sy))];
  /** Walls as blocks. Plain shapes are drawn as they are, anything else cell by cell. */
  blocks(z0: number, z1: number, colour: V3, top: V3) {
    const { s, w, k } = this, shapes = this.regions.filter((r) => r.role === "wall");
    s.colour = colour;
    if (shapes.every((r) => ["rect", "circle", "line"].includes(r.shape.k))) for (const r of shapes) { const e = ring(r.shape, k, this.sx, this.sy); if (e) s.prism(e, z0, z1, top); }
    else {
      const [nx, ny] = w.n, d = w.h * k;
      for (let y = 0; y < ny; y++) for (let x = 0; x < nx; x++) {
        if (!this.wall[x + nx * y]) continue;
        const from = x;
        while (x + 1 < nx && this.wall[x + 1 + nx * y]) x++;
        s.box([from * d, y * d, z0], [(x + 1) * d, (y + 1) * d, z1], top);
      }
    }
    s.colour = WHITE;
  }
  /** How far each wall cell is from open ground, in the units of the model. */
  inland(): Float32Array {
    const [nx, ny] = this.w.n, d = this.w.h * this.k, f = new Float32Array(nx * ny).map((_, i) => (this.wall[i] ? 1e3 : 0));
    const go = (i: number, x: number, y: number, dx: number, dy: number) => { const [a, b] = [x + dx, y + dy]; if (a >= 0 && b >= 0 && a < nx && b < ny) f[i] = Math.min(f[i], f[a + nx * b] + d * Math.hypot(dx, dy)); };
    for (let y = 0; y < ny; y++) for (let x = 0; x < nx; x++) for (const [a, b] of [[-1, 0], [0, -1], [-1, -1], [1, -1]]) go(x + nx * y, x, y, a, b);
    for (let y = ny - 1; y >= 0; y--) for (let x = nx - 1; x >= 0; x--) for (const [a, b] of [[1, 0], [0, 1], [1, 1], [-1, 1]]) go(x + nx * y, x, y, a, b);
    // Stairs made of cells become a coast.
    for (let pass = 0; pass < 3; pass++) {
      const was = f.slice(), v = (x: number, y: number) => was[Math.max(0, Math.min(nx - 1, x)) + nx * Math.max(0, Math.min(ny - 1, y))];
      for (let y = 0; y < ny; y++) for (let x = 0; x < nx; x++) f[x + nx * y] = (4 * v(x, y) + 2 * (v(x - 1, y) + v(x + 1, y) + v(x, y - 1) + v(x, y + 1)) + v(x - 1, y - 1) + v(x + 1, y - 1) + v(x - 1, y + 1) + v(x + 1, y + 1)) / 16;
    }
    return f;
  }
  /** Walls as land: a shore, then hills. Gives back how high the land is at a place. */
  land(tall: number, sea: number, steep: number) {
    const { s, w } = this, [nx, ny] = w.n, f = this.inland(), d = w.h * this.k;
    const cell = (x: number, y: number) => f[Math.max(0, Math.min(nx - 1, x)) + nx * Math.max(0, Math.min(ny - 1, y))];
    const far = (x: number, y: number) => { const [p, q] = [x / d - 0.5, y / d - 0.5], [i, j] = [Math.floor(p), Math.floor(q)], [a, b] = [p - i, q - j]; return (cell(i, j) * (1 - a) + cell(i + 1, j) * a) * (1 - b) + (cell(i, j + 1) * (1 - a) + cell(i + 1, j + 1) * a) * b; };
    const wave = (x: number, y: number) => Math.sin(x * 31 + 1.3) * Math.sin(y * 27 + 0.4) * 0.5 + Math.sin(x * 67 + y * 43) * 0.25;
    const high = (x: number, y: number) => { const e = far(x, y); return e < d * 0.12 ? -0.012 : -0.012 + (sea + 0.018) * Math.min(1, (e - d * 0.12) / (d * 1.1)) + tall * (1 - Math.exp(-e / steep)) * (1 + 0.45 * wave(x, y)) * Math.min(1, e / (3 * d)); };
    const m = 2, tone = (z: number): V3 => { const t = (z - sea) / tall; return t < 0.16 ? SAND : mix(GRASS, [0.45, 0.56, 0.42], Math.min(1, t)); };
    for (let j = 0; j < ny * m; j++) for (let i = 0; i < nx * m; i++) {
      const p = ([[0, 0], [1, 0], [1, 1], [0, 1]] as V2[]).map(([a, b]): V3 => { const x = ((i + a) / m) * d, y = ((j + b) / m) * d; return [x, y, high(x, y)]; });
      if (p.every((q) => q[2] < -0.0119)) continue;
      s.colour = tone(p.reduce((a, q) => a + q[2], 0) / 4);
      s.quad(p[0], p[1], p[2], p[3]);
      // Where the land ends at the edge of the world, it is cut straight down.
      s.colour = mix(SAND, STONE, 0.4);
      const cut = (a: V3, b: V3) => { if (Math.max(a[2], b[2]) > 0) { const o: V2 = a[0] === b[0] ? [a[0] ? 0.0015 : -0.0015, 0] : [0, a[1] ? 0.0015 : -0.0015], c = (q: V3, z: number): V3 => [q[0] + o[0], q[1] + o[1], z]; s.quad(c(a, -0.045), c(b, -0.045), c(b, b[2]), c(a, a[2])); } };
      if (i === 0) cut(p[0], p[3]);
      if (i === nx * m - 1) cut(p[1], p[2]);
      if (j === 0) cut(p[0], p[1]);
      if (j === ny * m - 1) cut(p[3], p[2]);
    }
    s.colour = WHITE;
    return { high, far };
  }
}

/** Whether a place is in a flat shape. */
function within(q: Shape, x: number, y: number): boolean {
  if (q.k === "both") return within(q.a, x, y) && within(q.b, x, y);
  if (q.k === "any") return within(q.a, x, y) || within(q.b, x, y);
  if (q.k === "outside") return !within(q.a, x, y);
  if (!("v" in q)) return false;
  const v = q.v;
  if (q.k === "rect") return x >= v[0] && x <= v[2] && y >= v[1] && y <= v[3];
  if (q.k === "circle") return Math.hypot(x - v[0], y - v[1]) <= v[2];
  return false;
}
function ring(q: Shape, k: number, sx: number, sy: number): V2[] | null {
  if (!("v" in q)) return null;
  const v = q.v.map((x) => x * k), clip = (x: number, y: number): V2 => [Math.min(sx, Math.max(0, x)), Math.min(sy, Math.max(0, y))];
  if (q.k === "rect") return [clip(v[0], v[1]), clip(v[2], v[1]), clip(v[2], v[3]), clip(v[0], v[3])];
  if (q.k === "circle") return Array.from({ length: 48 }, (_, i) => clip(v[0] + v[2] * Math.cos((i / 24) * Math.PI), v[1] + v[2] * Math.sin((i / 24) * Math.PI)));
  if (q.k === "line") { const [a, b, c, d, t] = v, l = Math.hypot(c - a, d - b) || 1, [p, r] = [(-(d - b) / l) * t / 2, ((c - a) / l) * t / 2]; return [clip(a - p, b - r), clip(c - p, d - r), clip(c + p, d + r), clip(a + p, b + r)]; }
  return null;
}

// ---- the models --------------------------------------------------------------------------------------

type Made = Partial<Model> & Pick<Model, "lo" | "hi" | "home">;
const FRONT: V3 = unit([-0.46, -0.62, 0.72]);

const KINDS: Record<string, (t: Site) => Made> = {
  room(t) {
    if (t.w.dims === 3) return tall(t);
    const { s, g, sx, sy } = t, H = 0.30, T = 0.022, cell = t.w.h * t.k;
    s.box([-T, -T, -0.03], [sx + T, sy + T, -0.002]);
    // A flat world is the same at every height, so the walls take the colour of what is at their feet.
    const foot = (p: V3): V2 => t.uv([Math.min(sx - cell, Math.max(cell, p[0])), Math.min(sy - cell, Math.max(cell, p[1])), 0]), glow = (p: V3) => 0.7 * (1 - 0.8 * Math.min(1, p[2] / H));
    s.spot = foot;
    const holes = [...t.find(names.window).map((r) => ({ r, door: false })), ...t.find(names.door).map((r) => ({ r, door: true }))];
    for (const [axis, edge, out] of [[0, 0, -1], [0, sx, 1], [1, 0, -1], [1, sy, 1]] as [0 | 1, number, number][]) {
      const L = axis ? sx : sy, away: V3 = axis ? [0, out, 0] : [out, 0, 0];
      const at = (a: number, d: number, z: number): V3 => (axis ? [a, edge + out * d, z] : [edge + out * d, a, z]);
      const gaps = holes.flatMap(({ r, door }) => { const b = t.span(r); if (!b) return []; const near = axis ? (out < 0 ? b[1] : sy - b[3]) : out < 0 ? b[0] : sx - b[2]; if (near > 0.04) return []; t.drawn.add(r); return [{ a: b[1 - axis], b: b[3 - axis], door }]; }).sort((p, q) => p.a - q.a);
      s.box(at(0, 0.002, 0), at(L, T, 0.014));
      s.side(away, () => {
        const piece = (a: number, b: number, z0: number, z1: number) => {
          if (b - a < 1e-4) return;
          s.box(at(a, 0.003, z0), at(b, T, z1));
          s.tint = glow;
          s.sheet(at(a, 0, z0), at(b, 0, z0), at(a, 0, z1), Math.max(1, Math.round((b - a) / 0.025)), 6, axis ? [0, -out, 0] : [-out, 0, 0]);
          s.tint = 0;
        };
        let from = -0;
        for (const { a, b, door } of gaps) {
          const [low, top] = door ? [0, 0.22] : [0.10, 0.24];
          piece(from, a, 0, H);
          if (!door) piece(a, b, 0, low);
          piece(a, b, top, H);
          const e = 0.008;
          for (const x of door ? [a, b - e] : [a, (a + b - e) / 2, b - e]) s.box(at(x, -0.004, low), at(x + e, T + 0.004, top));
          for (const z of door ? [top - e] : [low, top - e]) s.box(at(a, -0.006, z), at(b, T + 0.004, z + e));
          from = b;
        }
        piece(from, L, 0, H);
      });
      g.side(away, () => gaps.forEach((q) => { g.colour = [0.72, 0.90, 0.95]; g.quad(at(q.a, T / 2, q.door ? 0 : 0.10), at(q.b, T / 2, q.door ? 0 : 0.10), at(q.b, T / 2, q.door ? 0.22 : 0.24), at(q.a, T / 2, q.door ? 0.22 : 0.24), away); }));
    }
    for (const [x, y] of [[-T, -T], [sx, -T], [-T, sy], [sx, sy]]) s.side([x < 0 ? -0.71 : 0.71, y < 0 ? -0.71 : 0.71, 0], () => s.box([x, y, 0], [x + T, y + T, H]));
    t.blocks(0, H * 0.62, WHITE, SLATE);
    for (const r of t.find(names.heater)) {
      const b = t.span(r);
      if (!b || !["rect", "circle"].includes(r.shape.k)) continue;
      radiator(s, [b[0], b[1], 0.02], [b[2], b[3], 0.15], 0.45);
      t.drawn.add(r);
    }
    for (const r of t.find(names.desk)) { const b = t.span(r); if (b) desk(s, (b[0] + b[2]) / 2, (b[1] + b[3]) / 2, Math.max(0.15, (b[2] - b[0]) * 1.25), 0.095); }
    for (const r of t.find(names.sofa)) { const b = t.span(r); if (b) sofa(s, (b[0] + b[2]) / 2, (b[1] + b[3]) / 2, 0.24, 0.11, 0.1, -1); }
    return { lo: [-T, -T, -0.03], hi: [sx + T, sy + T, H], home: [-0.42, 0.72], block: false };
  },

  wall(t) {
    const { s, sx, sy, w } = t, H = 0.62, D = 0.36, runs: { a: number; b: number; of: string }[] = [], n = 200;
    const of = (x: number) => { let m = w.base ?? ""; for (const r of t.regions) if (r.role === "fill" && "v" in r.shape) { const [a, b] = [r.shape.v[0] * t.k, r.shape.v[r.shape.v.length === 4 ? 2 : 1] * t.k]; if (x >= Math.min(a, b) && x < Math.max(a, b)) m = r.name; } return m; };
    for (let i = 0; i < n; i++) { const m = of(((i + 0.5) / n) * sx), l = runs.at(-1); if (l && l.of === m) l.b = ((i + 1) / n) * sx; else runs.push({ a: (i / n) * sx, b: ((i + 1) / n) * sx, of: m }); }
    const throw_ = dice(3);
    for (const { a, b, of: m } of runs) {
      const brick = /brick/.test(m), soft = /wool|cork|insul|foam|straw|down/.test(m), wood = /wood|timber|oak|pine|ply/.test(m), metal = /steel|copper|alumin|iron|brass/.test(m);
      s.colour = brick ? [0.86, 0.80, 0.74] : soft ? [0.93, 0.83, 0.52] : wood ? WOOD : metal ? STEEL : /glass/.test(m) ? [0.78, 0.89, 0.91] : /gyps|plast/.test(m) ? WHITE : STONE;
      s.box([a, 0.003, 0], [b, D, H - (brick || soft ? 0.006 : 0)]);
      if (brick) {
        // Real bricks on the faces that can be seen: the top, and the two outer sides.
        const course = 0.062, long = 0.12, gap = 0.006, leaves = Math.max(1, Math.round((b - a) / 0.13)), wide = (b - a) / leaves;
        for (let k = 0; k < leaves; k++) for (let y = -(k % 2) * long / 2; y < D; y += long) { s.colour = mix(BRICK, [0.62, 0.36, 0.28], throw_()); s.box([a + k * wide + gap / 2, Math.max(0.004, y + gap / 2), H - 0.02], [a + (k + 1) * wide - gap / 2, Math.min(D, y + long - gap / 2), H]); }
        for (const x of [0, sx]) if (Math.abs((x ? b : a) - x) < 1e-6 && x) for (let z = 0, k = 0; z < H - 0.03; z += course, k++) for (let y = -(k % 2) * long / 2; y < D; y += long) { s.colour = mix(BRICK, [0.62, 0.36, 0.28], throw_()); s.box([x - 0.01, Math.max(0.004, y + gap / 2), z + gap / 2], [x + 0.004, Math.min(D, y + long - gap / 2), Math.min(H - 0.02, z + course - gap / 2)]); }
      }
      if (soft) { s.colour = [0.96, 0.87, 0.58]; const r = 0.03, m = Math.max(1, Math.round((b - a) / (r * 1.5))); for (let y = r; y < D; y += r * 1.5) for (let k = 0; k < m; k++) s.ball([a + ((k + 0.5) / m) * (b - a), y, H - 0.012], [((b - a) / m) * 0.62, r, 0.022 + 0.008 * throw_()], 10); }
    }
    // Indoors on the left, with a floor and a skirting board. Outdoors on the right.
    s.colour = WHITE;
    s.box([-0.012, 0.003, 0], [0, D, H]);
    s.box([-0.024, 0.003, 0], [-0.012, D, 0.05]);
    for (let y = 0; y < 5; y++) { s.colour = mix(WOOD, WHITE, 0.12 * (y % 2)); s.box([-0.34, 0.003 + (y * D) / 5, -0.03], [0, 0.003 + ((y + 1) * D) / 5 - 0.003, 0]); }
    s.colour = GRASS;
    s.box([sx, 0.003, -0.03], [sx + 0.34, D, 0]);
    shade(s, sx + 0.2, D * 0.6, 0, 0.42);
    s.colour = [0.66, 0.77, 0.57];
    for (let k = 0; k < 14; k++) s.ball([sx + 0.05 + throw_() * 0.27, 0.04 + throw_() * 0.3, 0.0], [0.016, 0.016, 0.014], 8);
    s.colour = STONE;
    s.box([0, 0.003, -0.03], [sx, D, 0]);
    return { frame: new Float32Array([1, 0, 0, 0, 0, 0, H / sy, 0, 0, -1, 0, 0, 0, 0, 0, 1]), lo: [-0.34, 0, -0.03], hi: [sx + 0.34, D, H], home: [-0.38, 0.30], block: false, curve: true, floor: -0.031, sun: FRONT, posts: false };
  },

  roof(t) {
    const { s, g, sx, sy } = t, W = 1, D = 0.62, H = 0.44, T = 0.17, e = 0.035;
    s.colour = [0.80, 0.76, 0.66];
    s.box([-0.28, -0.22, -0.03], [W + 0.28, D + 0.12, -0.002]);
    s.colour = STONE;
    s.box([0, 0, -0.002], [W, D, 0.012]);
    s.colour = [0.96, 0.93, 0.87];
    s.box([0, 0.002, 0], [e, D, H]);
    s.box([W - e, 0.002, 0], [W, D, H]);
    // A window and a door at the back.
    for (const [a, b, z0, z1] of [[0, 0.12, 0, H], [0.27, 0.62, 0, H], [0.86, 1, 0, H], [0.12, 0.27, 0.33, H], [0.62, 0.86, 0, 0.16], [0.62, 0.86, 0.33, H]]) s.box([a, D - e, z0], [b, D, z1]);
    s.colour = [0.42, 0.62, 0.62];
    s.box([0.12, D - e * 0.7, 0], [0.27, D - e * 0.4, 0.33]);
    g.colour = [0.72, 0.90, 0.95];
    g.quad([0.62, D - e / 2, 0.16], [0.86, D - e / 2, 0.16], [0.86, D - e / 2, 0.33], [0.62, D - e / 2, 0.33], [0, -1, 0]);
    s.colour = WOOD;
    for (const x of [0.62, 0.735, 0.85]) s.box([x, D - e, 0.16], [x + 0.01, D - e * 0.3, 0.33]);
    // The slab wears its temperature on every side: the world runs from its top to its underside.
    s.spot = (p) => [Math.min(1, Math.max(0, (H + T - p[2]) / T)), 0.5];
    s.tint = 1;
    const z = H + T;
    s.quad([0, 0.002, z], [W, 0.002, z], [W, D, z], [0, D, z], [0, 0, 1]);
    s.quad([0, 0.002, H], [W, 0.002, H], [W, D, H], [0, D, H], [0, 0, -1]);
    s.sheet([0, 0.002, H], [0, D, H], [0, 0.002, z], 1, 12, [-1, 0, 0]);
    s.sheet([W, 0.002, H], [W, D, H], [W, 0.002, z], 1, 12, [1, 0, 0]);
    s.sheet([0, D, H], [W, D, H], [0, D, z], 1, 12, [0, 1, 0]);
    s.tint = 0;
    // On the roof a water tank, under it a rope bed, a stool and a fan.
    s.colour = BLACK;
    s.lathe(0.80, 0.42, [[0, z], [0.075, z], [0.078, z + 0.03], [0.075, z + 0.035], [0.078, z + 0.07], [0.075, z + 0.075], [0.078, z + 0.11], [0.03, z + 0.135], [0.03, z + 0.15], [0, z + 0.15]], 28);
    s.colour = STEEL;
    s.tube([0.72, 0.42, z + 0.015], [0.55, 0.42, z + 0.015], 0.006);
    s.tube([0.5, 0.3, H], [0.5, 0.3, H - 0.09], 0.006);
    s.ball([0.5, 0.3, H - 0.1], [0.026, 0.026, 0.014]);
    for (let k = 0; k < 3; k++) { const a = 0.4 + (k * 2 * Math.PI) / 3, [c, d] = [Math.cos(a), Math.sin(a)]; s.quad([0.5 + c * 0.02 - d * 0.014, 0.3 + d * 0.02 + c * 0.014, H - 0.1], [0.5 + c * 0.02 + d * 0.014, 0.3 + d * 0.02 - c * 0.014, H - 0.1], [0.5 + c * 0.14 + d * 0.02, 0.3 + d * 0.14 - c * 0.02, H - 0.1], [0.5 + c * 0.14 - d * 0.02, 0.3 + d * 0.14 + c * 0.02, H - 0.1], [0, 0, 1]); }
    s.colour = WOOD;
    for (const x of [0.42, 0.79]) for (const y of [0.16, 0.36]) s.box([x, y, 0.012], [x + 0.018, y + 0.018, 0.115]);
    s.box([0.42, 0.16, 0.085], [0.808, 0.378, 0.1]);
    s.colour = [0.93, 0.90, 0.80];
    s.box([0.43, 0.17, 0.1], [0.798, 0.368, 0.108]);
    s.colour = [0.56, 0.72, 0.74];
    s.box([0.74, 0.19, 0.108], [0.79, 0.35, 0.128]);
    s.colour = WOOD;
    s.lathe(0.24, 0.24, [[0, 0.09], [0.045, 0.09], [0.045, 0.075], [0.02, 0.07], [0.035, 0.012]], 18);
    s.colour = WHITE;
    shade(s, W + 0.16, 0.42, -0.002, 0.5);
    shade(s, -0.17, 0.5, -0.002, 0.36);
    return { frame: new Float32Array([0, 0, -T / sx, 0, W / sy, 0, 0, 0, 0, -1, 0, 0, 0, 0, z, 1]), lo: [-0.2, -0.12, -0.03], hi: [W + 0.2, D, z + 0.1], home: [-0.44, 0.24], block: false, floor: -0.031, sun: FRONT, posts: false };
  },

  plate(t) {
    const { s, sx, sy } = t, z = 0.13;
    s.colour = STEEL;
    s.box([-0.05, -0.075, 0], [sx + 0.05, 0.12, z - 0.012]);
    s.colour = [0.55, 0.70, 0.76];
    s.box([-0.02, -0.02, z - 0.012], [sx + 0.02, 0.065, z]);
    // Cold water goes through the foot.
    for (const x of [-0.05, sx + 0.05]) { const o = x < 0 ? -1 : 1; s.colour = SLATE; s.tube([x, 0.022, z * 0.45], [x + o * 0.03, 0.022, z * 0.45], 0.04, 0.04, 20); s.colour = [0.36, 0.60, 0.72]; s.tube([x + o * 0.03, 0.022, z * 0.45], [x + o * 0.17, 0.022, z * 0.45], 0.026, 0.026, 18); }
    s.colour = STEEL;
    s.box([0, 0.046, z], [sx, 0.052, z + sy]);
    s.colour = SLATE;
    for (const x of [0.12, sx - 0.12]) s.tube([x, 0.052, z + sy * 0.9], [x, 0.10, 0.1], 0.008);
    s.colour = WHITE;
    return { frame: upright(z), lo: [-0.2, -0.09, 0], hi: [sx + 0.2, 0.14, z + sy], home: [-0.46, 0.2], deep: -0.045, floor: 0, sun: FRONT, posts: false };
  },

  cup(t) {
    const { s } = t, R = 0.385, top = 0.50;
    s.lathe(0, 0, [[0, 0.03], [0.23, 0.03], [0.25, 0.05], [0.33, 0.16], [0.385, 0.32], [0.405, 0.58], [0.412, 0.595], [0.40, 0.605], [0.388, 0.59], [0.375, 0.40]], 64);
    s.lathe(0, 0, [[0, 0.012], [0.32, 0.012], [0.56, 0.05], [0.66, 0.085], [0.67, 0.095], [0.655, 0.097], [0.55, 0.065], [0.34, 0.03], [0, 0.03]], 64);
    let p: V3 | null = null;
    for (let k = 0; k <= 22; k++) { const a = -1.25 + (k / 22) * 2.6, q: V3 = [0.40 + 0.17 * Math.cos(a), 0, 0.34 + 0.165 * Math.sin(a)]; if (p) s.tube(p, q, 0.032, 0.032, 12, false); p = q; }
    s.tint = 1;
    s.spot = (q) => [0.5 + (q[0] / R) * 0.498, 0.5 + (q[1] / R) * 0.498];
    for (let j = 0; j < 12; j++) for (let i = 0; i < 48; i++) { const at = (a: number, b: number): V3 => [((R * b) / 12) * Math.cos((a / 24) * Math.PI), ((R * b) / 12) * Math.sin((a / 24) * Math.PI), top]; s.quad(at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1), [0, 0, 1]); }
    s.tint = 0;
    s.colour = STEEL;
    s.ball([-0.30, -0.46, 0.062], [0.075, 0.045, 0.012]);
    s.tube([-0.24, -0.47, 0.066], [0.12, -0.545, 0.095], 0.010, 0.014, 10);
    s.colour = WHITE;
    return { lo: [-0.68, -0.68, 0], hi: [0.68, 0.68, 0.6], home: [-0.5, 0.66], sheet: false, floor: 0, sun: unit([-0.5, -0.2, 0.8]) };
  },

  lamp(t) {
    const { s, g, sx, sy } = t, r = sx / 2, z = 0.30, m = z + sy, o = r * 1.06;
    s.colour = SLATE;
    s.lathe(r, 0, [[0, 0], [r * 1.3, 0], [r * 1.3, 0.018], [r * 1.18, 0.03], [r * 0.72, 0.15], [r * 0.74, 0.17], [o * 1.02, z - 0.012], [o * 1.02, z], [0, z]], 56);
    s.lathe(r, 0, [[0, m], [o * 1.02, m], [o * 1.02, m + 0.014], [r * 0.62, m + 0.15], [r * 0.56, m + 0.165], [0, m + 0.17]], 56);
    s.colour = STEEL;
    s.lathe(r, 0, [[o * 1.035, z - 0.004], [o * 1.035, z + 0.008]], 56);
    g.colour = [0.86, 0.95, 0.97];
    g.lathe(r, 0, [[o, z], [o, m]], 56);
    s.colour = WHITE;
    return { frame: upright(z), lo: [r - 0.3, -0.3, 0], hi: [r + 0.3, 0.3, m + 0.17], home: [-0.3, 0.13], block: false, bend: r, floor: 0, sun: FRONT, posts: false };
  },

  tunnel(t) {
    const { s, g, sx, sy } = t, z = 0.24, d = 0.17, e = 0.018;
    s.frame = upright(z);
    // In these coordinates the last number comes towards you.
    s.box([0, 0, -0.03], [sx, sy, -0.003]);
    s.box([0, -e, -0.03], [sx, 0, d]);
    s.box([0, sy, -0.03], [sx, sy + e, d]);
    t.blocks(-0.002, d - 0.004, WHITE, SLATE);
    s.colour = SLATE;
    for (const x of [0, sx * 0.5, sx - 0.01]) { s.box([x, -e, d - 0.004], [x + 0.01, sy + e, d + 0.006]); }
    s.box([0, -e, d - 0.004], [sx, -e + 0.012, d + 0.006]);
    s.box([0, sy + e - 0.012, d - 0.004], [sx, sy + e, d + 0.006]);
    s.colour = WHITE;
    // Air comes in through a widening mouth with a honeycomb, and is pulled out by a fan.
    const flare = (x0: number, x1: number, by: number) => {
      const c = (x: number, k: number): V3[] => [[x, -k, -0.03 - k * 0.6], [x, sy + k, -0.03 - k * 0.6], [x, sy + k, d + k * 0.6], [x, -k, d + k * 0.6]], [p, q] = [c(x0, e), c(x1, by)];
      for (let i = 0; i < 4; i++) s.quad(p[i], p[(i + 1) % 4], q[(i + 1) % 4], q[i]);
      return q;
    };
    const m = flare(0, -0.2, 0.10);
    s.colour = STEEL;
    for (let k = 0; k <= 12; k++) { const y = m[0][1] + ((m[1][1] - m[0][1]) * k) / 12; s.box([-0.2, y - 0.002, m[0][2]], [-0.19, y + 0.002, m[2][2]]); }
    for (let k = 0; k <= 6; k++) { const q = m[0][2] + ((m[2][2] - m[0][2]) * k) / 6; s.box([-0.2, m[0][1], q - 0.002], [-0.19, m[1][1], q + 0.002]); }
    s.colour = WHITE;
    flare(sx, sx + 0.16, 0.0);
    s.frame = null;
    const [cy, cz, R] = [0.03 - d / 2 + 0.03, z + sy / 2, sy * 0.56];
    s.tube([sx + 0.161, cy, cz], [sx + 0.27, cy, cz], R, R, 48, false);
    s.colour = SLATE;
    s.tube([sx + 0.18, cy, cz], [sx + 0.28, cy, cz], 0.045, 0.03, 20);
    for (let k = 0; k < 6; k++) { const a = (k * Math.PI) / 3, [c, q] = [Math.cos(a), Math.sin(a)]; s.quad([sx + 0.21, cy + c * 0.03, cz + q * 0.03], [sx + 0.21, cy + c * R * 0.94 - q * 0.03, cz + q * R * 0.94 + c * 0.03], [sx + 0.24, cy + c * R * 0.94 + q * 0.03, cz + q * R * 0.94 - c * 0.03], [sx + 0.24, cy + c * 0.03, cz + q * 0.03]); }
    s.colour = STEEL;
    for (const x of [0.06, sx - 0.06]) { s.box([x - 0.014, -d + 0.01, 0], [x + 0.014, -d + 0.035, z - e]); s.box([x - 0.014, 0, 0], [x + 0.014, 0.025, z - e]); s.box([x - 0.014, -d + 0.01, 0.03], [x + 0.014, 0.025, 0.05]); }
    s.box([sx + 0.19, cy - 0.02, 0], [sx + 0.23, cy + 0.02, cz - R]);
    s.colour = WHITE;
    g.frame = upright(z);
    g.colour = [0.80, 0.93, 0.96];
    g.quad([0, 0, d], [sx, 0, d], [sx, sy, d], [0, sy, d], [0, 0, 1]);
    return { frame: upright(z), lo: [-0.2, -d - 0.06, 0], hi: [sx + 0.27, 0.09, z + sy + 0.1], home: [-0.36, 0.14], block: false, floor: 0, sun: FRONT, posts: false };
  },

  sea(t) {
    const { s, sx, sy } = t, lift = 0.075, { high, far } = t.land(0.13, lift * 0.55, 0.05), roll = dice(11);
    const towns = t.find(names.houses), near = towns.map((r) => t.span(r)).filter((b) => !!b);
    let placed = 0;
    for (let k = 0; k < 6000 && placed < 34; k++) {
      const [x, y] = [roll() * sx, roll() * sy], d = far(x, y);
      if (d < 0.010 || d > 0.075) continue;
      const close = Math.min(...near.map((b) => Math.hypot(Math.max(b[0] - x, 0, x - b[2]), Math.max(b[1] - y, 0, y - b[3]))), 9);
      if (close > 0.13) continue;
      house(s, x, y, high(x, y) - 0.004, 0.020, 0.014, 0.012, roll() * 3, mix(ROOF, WOOD, roll()));
      placed++;
    }
    for (let k = 0, n = 0; k < 6000 && n < 130; k++) { const [x, y] = [roll() * sx, roll() * sy]; if (far(x, y) > 0.022) { tree(s, x, y, high(x, y) - 0.003, 0.022 + 0.014 * roll(), LEAF, 0, 5); n++; } }
    // A lighthouse on the first island.
    const island = t.regions.find((r) => r.role === "wall" && r.shape.k === "circle"), b = island && t.span(island);
    if (b) {
      const [x, y] = [(b[0] + b[2]) / 2, (b[1] + b[3]) / 2], z = high(x, y) - 0.005;
      for (let k = 0; k < 4; k++) { s.colour = k % 2 ? [0.80, 0.36, 0.28] : WHITE; s.tube([x, y, z + k * 0.02], [x, y, z + (k + 1) * 0.02], 0.0115 - k * 0.0012, 0.0103 - k * 0.0012, 14); }
      s.colour = [0.99, 0.90, 0.55];
      s.tube([x, y, z + 0.08], [x, y, z + 0.092], 0.006, 0.006, 10);
      s.colour = SLATE;
      s.tube([x, y, z + 0.092], [x, y, z + 0.104], 0.009, 0, 10);
    }
    s.move = 1;
    for (const [x, y, l, a, sail] of [[0.38, 0.22, 0.045, 0.5, 1], [0.66, 0.17, 0.05, 2.6, 0], [0.74, 0.40, 0.034, -0.4, 1], [0.80, 0.27, 0.030, 1.2, 1], [0.47, 0.50, 0.040, 3.6, 1]] as [number, number, number, number, number][]) {
      const [p, q] = [x * sx, (y / 0.625) * sy];
      if (far(p, q) > 0 || t.wall[Math.floor(p / t.k / t.w.h) + t.w.n[0] * Math.floor(q / t.k / t.w.h)]) continue;
      s.spot = () => [p / sx, q / sy];
      boat(s, p, q, l, a, !!sail);
    }
    s.move = 0;
    s.colour = WHITE;
    s.colour = SAND;
    s.box([-0.004, -0.004, -0.062], [sx + 0.004, sy + 0.004, -0.0452]);
    s.colour = WHITE;
    return { lo: [0, 0, -0.06], hi: [sx, sy, 0.16], home: [-0.5, 0.52], lift, moves: true, posts: false };
  },

  tank(t) {
    const { s, g, sx, sy } = t, top = 0.115, low = -0.3, e = 0.014;
    t.blocks(-0.044, 0.12, STONE, WHITE);
    s.box([-e, -e, -0.075], [sx + e, sy + e, -0.046]);
    s.colour = STEEL;
    for (const [x, y] of [[-e, -e], [sx, -e], [-e, sy], [sx, sy]]) { s.box([x, y, low], [x + e, y + e, top]); }
    for (const z of [top - 0.006]) { s.box([-e, -e, z], [sx + e, 0, z + 0.012]); s.box([-e, sy, z], [sx + e, sy + e, z + 0.012]); s.box([-e, 0, z], [0, sy, z + 0.012]); s.box([sx, 0, z], [sx + e, sy, z + 0.012]); }
    g.colour = [0.78, 0.92, 0.95];
    for (const [a, b, n] of [[[0, -e / 2], [sx, -e / 2], [0, -1, 0]], [[0, sy + e / 2], [sx, sy + e / 2], [0, 1, 0]], [[-e / 2, 0], [-e / 2, sy], [-1, 0, 0]], [[sx + e / 2, 0], [sx + e / 2, sy], [1, 0, 0]]] as [V2, V2, V3][]) g.quad([...a, -0.045], [...b, -0.045], [...b, top], [...a, top], n);
    for (const r of t.find(names.paddle)) {
      const b = t.span(r);
      if (!b) continue;
      t.drawn.add(r);
      s.colour = WHITE;
      s.box([b[0], b[1], 0.012], [b[2], b[3], 0.10]);
      s.colour = STEEL;
      const c = (b[0] + b[2]) / 2;
      for (const k of [0.2, 0.8]) { const y = b[1] + (b[3] - b[1]) * k; s.box([c - 0.005, y - 0.005, 0.10], [c + 0.005, y + 0.005, 0.17]); }
      s.box([c - 0.008, -e, 0.165], [c + 0.008, sy + e, 0.181]);
      for (const y of [-e, sy]) s.box([c - 0.008, y, top], [c + 0.008, y + e, 0.181]);
      s.colour = SLATE;
      s.tube([c - 0.03, sy * 0.5, 0.20], [c + 0.05, sy * 0.5, 0.20], 0.024, 0.024, 20);
    }
    for (const r of t.find(names.shore)) {
      const b = t.span(r);
      if (!b || sx - b[2] > 0.03) continue;
      t.drawn.add(r);
      s.colour = SAND;
      const [x, y0, y1, z] = [b[0], b[1], Math.min(sy, b[3]), 0.10];
      s.quad([x, y0, 0.012], [sx, y0, z], [sx, y1, z], [x, y1, 0.012]);
      s.tri([x, y0, 0.012], [sx, y0, -0.04], [sx, y0, z]);
      s.tri([x, y1, 0.012], [sx, y1, -0.04], [sx, y1, z]);
    }
    s.colour = WHITE;
    return { lo: [-e, -e, low], hi: [sx + e, sy + e, 0.2], home: [-0.46, 0.5], lift: 0.05, floor: low, posts: false };
  },

  river(t) {
    const { s, sx, sy } = t, B = 0.19, roll = dice(5), bank = 0.045;
    t.land(0.03, 0.012, 0.02);
    const edge = (x: number, o: number) => 0.012 * Math.sin(x * 9 + o) + 0.006 * Math.sin(x * 23 + o * 2), n = 60;
    for (const o of [-1, 1]) {
      const y0 = o < 0 ? 0 : sy;
      for (let k = 0; k < n; k++) {
        const [a, b] = [(k / n) * sx, ((k + 1) / n) * sx], p = (x: number, d: number, z: number): V3 => [x, y0 + o * d, z], [u, v] = [0.03 + edge(a, o), 0.03 + edge(b, o)];
        s.colour = SAND;
        s.quad(p(a, 0, -0.004), p(b, 0, -0.004), p(b, v, bank), p(a, u, bank));
        s.colour = GRASS;
        s.quad(p(a, u, bank), p(b, v, bank), p(b, B, bank * 1.15), p(a, B, bank * 1.15));
        s.colour = mix(SAND, STONE, 0.4);
        s.quad(p(a, B, bank * 1.15), p(b, B, bank * 1.15), p(b, B, -0.05), p(a, B, -0.05));
      }
      for (const x of [0, sx]) s.quad([x, y0, -0.05], [x, y0 + o * B, -0.05], [x, y0 + o * B, bank * 1.15], [x, y0 + o * 0.03, bank]);
    }
    // Pipes let the waste in, each from a works on the nearer bank.
    const works = t.regions.filter((r) => r.role === "let" && r.shape.k === "circle"), taken: V2[] = [];
    for (const r of works) {
      const b = t.span(r)!, [x, y] = [(b[0] + b[2]) / 2, (b[1] + b[3]) / 2], o = y > sy / 2 ? 1 : -1, y1 = (o < 0 ? 0 : sy) + o * 0.055;
      t.drawn.add(r);
      s.colour = [0.50, 0.55, 0.55];
      s.tube([x, y1, 0.075], [x, y, 0.075], 0.009, 0.009, 12);
      s.tube([x, y, 0.082], [x, y, 0.004], 0.0115, 0.0115, 12);
      s.colour = STONE;
      const z = bank;
      s.box([x - 0.045, y1, z], [x + 0.03, y1 + o * 0.075, z + 0.05]);
      for (let k = 0; k < 3; k++) { const a = x - 0.045 + k * 0.025; s.colour = SLATE; s.quad([a, y1, z + 0.05], [a, y1 + o * 0.075, z + 0.05], [a + 0.025, y1 + o * 0.075, z + 0.066], [a + 0.025, y1, z + 0.066]); s.colour = STONE; s.quad([a + 0.025, y1, z + 0.05], [a + 0.025, y1 + o * 0.075, z + 0.05], [a + 0.025, y1 + o * 0.075, z + 0.066], [a + 0.025, y1, z + 0.066]); }
      s.colour = BRICK;
      s.tube([x + 0.045, y1 + o * 0.05, z], [x + 0.045, y1 + o * 0.05, z + 0.135], 0.0105, 0.007, 14);
      taken.push([x, o]);
    }
    for (const r of t.find(names.shore)) {
      const b = t.span(r);
      if (!b) continue;
      const o = (b[1] + b[3]) / 2 > sy / 2 ? 1 : -1, y0 = o < 0 ? 0 : sy;
      s.colour = SAND;
      s.quad([b[0], y0 + o * 0.035, bank + 0.002], [b[2], y0 + o * 0.035, bank + 0.002], [b[2], y0 + o * 0.12, bank * 1.1 + 0.002], [b[0], y0 + o * 0.12, bank * 1.1 + 0.002]);
      for (let k = 0; k < 4; k++) { const x = b[0] + ((k + 0.5) / 4) * (b[2] - b[0]), y = y0 + o * (0.06 + 0.03 * (k % 2)), z = bank; s.colour = STEEL; s.tube([x, y, z], [x, y, z + 0.04], 0.0015, 0.0015, 5); s.colour = k % 2 ? [0.85, 0.40, 0.30] : [0.22, 0.58, 0.64]; s.tube([x, y, z + 0.034], [x, y, z + 0.047], 0.022, 0, 12, false); }
      s.colour = [0.88, 0.42, 0.28];
      for (let k = 0; k < 18; k++) { const u = (k / 18) * 2 * (b[2] - b[0] + b[3] - b[1]), [w, h] = [b[2] - b[0], b[3] - b[1]]; const q: V2 = u < w ? [b[0] + u, b[1]] : u < w + h ? [b[2], b[1] + u - w] : u < 2 * w + h ? [b[2] - (u - w - h), b[3]] : [b[0], b[3] - (u - 2 * w - h)]; s.ball([...q, 0.003], [0.005, 0.005, 0.005], 8); }
      taken.push([(b[0] + b[2]) / 2, o]);
    }
    for (let k = 0; k < 150; k++) {
      const o = roll() < 0.5 ? -1 : 1, x = 0.02 + roll() * (sx - 0.04), d = 0.065 + roll() * (B - 0.085);
      if (taken.some((q) => q[1] === o && Math.abs(q[0] - x) < 0.105)) continue;
      if (k % 13 === 0) house(s, x, (o < 0 ? 0 : sy) + o * d, bank, 0.036, 0.024, 0.02, roll() * 3); else tree(s, x, (o < 0 ? 0 : sy) + o * d, bank, 0.035 + 0.03 * roll(), mix(LEAF, GRASS, roll() * 0.5), 0, 6);
    }
    s.colour = WHITE;
    return { lo: [0, -B, -0.05], hi: [sx, sy + B, 0.14], home: [-0.42, 0.62], posts: false };
  },

  bench(t) {
    const { s, sx, sy } = t, h = 0.24;
    for (const r of t.find(/barrier|slit|screen/i)) if (r.role !== "watch") t.drawn.add(r);
    s.colour = SLATE;
    s.box([-0.24, -0.07, -0.09], [sx + 0.12, sy + 0.07, -0.046]);
    s.colour = BLACK;
    for (let x = -0.22; x < 0; x += 0.04) for (let y = -0.04; y < sy + 0.05; y += 0.04) s.box([x, y, -0.046], [x + 0.006, y + 0.006, -0.0455]);
    t.blocks(-0.04, h, STEEL, WHITE);
    // The thrower on the left, the screen on the right. The screen shows what reaches the far edge.
    s.colour = WHITE;
    const y = sy / 2, lenses = t.find(/glass|lens|prism/i).filter((r) => r.role !== "watch");
    for (const r of lenses) {
      // The glass, row by row from its lowest point to its highest.
      const left: V2[] = [], right: V2[] = [], m = 120, k = 400;
      for (let j = 0; j <= m; j++) { let [a, b] = [Infinity, -Infinity]; for (let i = 0; i <= k; i++) if (within(r.shape, ((i / k) * sx) / t.k, ((j / m) * sy) / t.k)) { a = Math.min(a, i / k); b = Math.max(b, i / k); } if (b > a) { left.push([a * sx, (j / m) * sy]); right.push([b * sx, (j / m) * sy]); } }
      const e = [...right, ...left.reverse()];
      if (e.length < 6) continue;
      t.drawn.add(r);
      t.g.colour = [0.72, 0.88, 0.92];
      t.g.prism(e, 0, h * 0.8);
      const [lo, hi] = [Math.min(...e.map((p) => p[1])), Math.max(...e.map((p) => p[1]))], c = (left[0][0] + right[0][0]) / 2;
      s.colour = SLATE;
      for (const q of [lo, hi]) { s.box([c - 0.03, q - 0.012, -0.05], [c + 0.03, q + 0.012, h * 0.86]); }
      s.colour = WHITE;
    }
    const lit = lenses.length ? t.find(/lamp|light|source/i).map((r) => { const b = t.span(r); if (b) t.drawn.add(r); return b; }).find((b) => !!b) : null;
    if (lit) {
      // A lit panel, as wide as where the waves are made.
      s.box([lit[0] - 0.05, lit[1] - 0.01, -0.046], [lit[0] - 0.012, lit[3] + 0.01, h]);
      s.colour = [0.98, 0.90, 0.55];
      s.box([lit[0] - 0.013, lit[1], 0], [lit[0] - 0.006, lit[3], h - 0.012]);
      s.colour = WHITE;
      return { lo: [-0.1, -0.07, -0.09], hi: [sx + 0.12, sy + 0.07, h], home: [-0.52, 0.62], lift: 0.05, floor: -0.091, posts: false };
    }
    s.tube([-0.20, y, 0.06], [-0.05, y, 0.06], 0.045, 0.045, 28);
    s.colour = [0.55, 0.62, 0.64];
    s.tube([-0.05, y, 0.06], [-0.012, y, 0.06], 0.045, 0.018, 28);
    s.tube([-0.17, y, 0.02], [-0.17, y, -0.05], 0.012);
    s.tube([-0.08, y, 0.02], [-0.08, y, -0.05], 0.012);
    s.colour = WHITE;
    s.box([sx + 0.018, 0, -0.046], [sx + 0.03, sy, h + 0.02]);
    s.tint = 1;
    s.spot = (p) => [1 - 1.5 / t.w.n[0], Math.min(1, Math.max(0, p[1] / sy))];
    s.sheet([sx + 0.016, 0, 0], [sx + 0.016, sy, 0], [sx + 0.016, 0, h], 90, 1, [-1, 0, 0]);
    s.tint = 0;
    s.colour = WHITE;
    return { lo: [-0.24, -0.07, -0.09], hi: [sx + 0.12, sy + 0.07, h + 0.02], home: [-0.62, 0.52], lift: 0.09, floor: -0.091, posts: false };
  },

  town(t) {
    const { s, w } = t, roll = dice(7), big = t.find(names.building).map((r) => ({ r, b: t.span(r)! })).filter((q) => q.b);
    const road = (v: number) => Math.abs(((v / 0.125) % 1) - 0.5) < 0.09;
    const spots: V3[] = w.cells ? w.cells.map((p) => { let [a, x, y] = [0, 0, 0]; p.forEach((q, i) => { const r = p[(i + 1) % p.length], c = q[0] * r[1] - r[0] * q[1]; a += c; x += (q[0] + r[0]) * c; y += (q[1] + r[1]) * c; }); return [(x / (3 * a)) * t.k, (y / (3 * a)) * t.k, Math.sqrt(Math.abs(a) / 2) * t.k]; })
      : Array.from({ length: w.n[0] * w.n[1] }, (_, i) => [((i % w.n[0]) + 0.5) * w.h * t.k, (Math.floor(i / w.n[0]) + 0.5) * w.h * t.k, w.h * t.k]);
    spots.forEach(([x, y, d], i) => {
      const r = roll(), a = roll();
      if (t.wall[i] || road(x) || road(y) || big.some(({ b }) => Math.hypot(x - (b[0] + b[2]) / 2, y - (b[1] + b[3]) / 2) < (b[2] - b[0]) * 0.36)) return;
      s.spot = () => (w.cells ? [i, 0] : [x / t.sx, y / t.sy]);
      const mid = Math.hypot(x - 0.5, y - 0.5);
      if (r < 0.10) { tree(s, x, y, 0, d * (1.1 + a), LEAF, 0.15, 5); return; }
      // Taller towards the middle of the town.
      if (mid < 0.2 && r < 0.55) { s.colour = WHITE; s.tint = 0.75; const k = d * 0.36, h = d * (1.2 + 3.2 * a * (1 - mid / 0.2)); s.box([x - k, y - k, 0], [x + k, y + k, h]); s.tint = 0; return; }
      s.colour = WHITE;
      house(s, x, y, 0, d * 0.78, d * 0.58, d * (0.42 + 0.25 * a), a < 0.5 ? 0 : Math.PI / 2, WHITE, [0.45, 0.92]);
    });
    for (const { r, b } of big) {
      const [x, y, k] = [(b[0] + b[2]) / 2, (b[1] + b[3]) / 2, (b[2] - b[0]) * 0.27], i = spots.reduce((m, q, j) => (Math.hypot(q[0] - x, q[1] - y) < Math.hypot(spots[m][0] - x, spots[m][1] - y) ? j : m), 0);
      s.spot = () => (w.cells ? [i, 0] : [x / t.sx, y / t.sy]);
      s.colour = WHITE;
      s.tint = 0.6;
      s.box([x - k, y - k * 0.9, 0], [x + k, y - k * 0.35, 0.034]);
      s.box([x - k, y - k * 0.35, 0], [x - k * 0.45, y + k * 0.9, 0.034]);
      s.box([x + k * 0.45, y - k * 0.35, 0], [x + k, y + k * 0.9, 0.034]);
      s.box([x - k * 0.14, y - k * 0.95, 0], [x + k * 0.14, y - k * 0.66, 0.062]);
      s.tint = 0;
      s.colour = SLATE;
      s.tube([x, y - k * 0.8, 0.062], [x, y - k * 0.8, 0.084], k * 0.2, 0, 4);
      void r;
    }
    s.colour = WHITE;
    return { lo: [0, 0, -0.045], hi: [t.sx, t.sy, 0.07], home: [-0.5, 0.62], posts: false };
  },

  forest(t) {
    const { s, sx, sy } = t, roll = dice(9), homes = t.find(names.houses).map((r) => t.span(r)).filter((b) => !!b), step = 0.030;
    for (let y = step / 2; y < sy; y += step) for (let x = step / 2; x < sx; x += step) {
      const [p, q, r] = [x + (roll() - 0.5) * step * 0.9, y + (roll() - 0.5) * step * 0.9, roll()];
      if (p < 0.008 || q < 0.008 || p > sx - 0.008 || q > sy - 0.008 || r < 0.12) continue;
      if (homes.some((b) => Math.hypot(p - (b[0] + b[2]) / 2, q - (b[1] + b[3]) / 2) < (b[2] - b[0]) * 0.62)) continue;
      s.move = 2;
      s.spot = () => [p / sx, q / sy];
      tree(s, p, q, 0, 0.040 + 0.030 * roll(), LEAF, 0.9, 6);
      s.move = 0;
    }
    for (const b of homes) {
      const [x, y, r] = [(b[0] + b[2]) / 2, (b[1] + b[3]) / 2, (b[2] - b[0]) / 2];
      s.spot = () => [x / sx, y / sy];
      s.colour = WHITE;
      for (let k = 0; k < 9; k++) { const a = (k / 9) * 2 * Math.PI + 0.3, d = r * (k % 2 ? 0.92 : 0.62); house(s, x + d * Math.cos(a), y + d * Math.sin(a), 0, 0.032, 0.022, 0.018, a + 1.3, ROOF, [0, 0]); }
      // A church in the middle.
      house(s, x, y, 0, 0.044, 0.022, 0.024, 0.4, SLATE);
      s.box([x - 0.026, y - 0.016, 0], [x - 0.012, y - 0.002, 0.05]);
      s.colour = SLATE;
      s.tube([x - 0.019, y - 0.009, 0.05], [x - 0.019, y - 0.009, 0.085], 0.011, 0, 4);
    }
    s.colour = WHITE;
    return { lo: [0, 0, -0.045], hi: [sx, sy, 0.08], home: [-0.44, 0.56], moves: true, posts: false };
  },

  ground(t) {
    const { s, sx, sy } = t, D = 0.34, z = 0.02, top = z + sy, roll = dice(5), EARTH: V3 = [0.52, 0.42, 0.33];
    // Earth behind the cut, with turf on it. Snow lies where the picture is cold, and melts where it isn't.
    s.colour = EARTH;
    s.box([0, 0.003, z - 0.02], [sx, D, top]);
    s.colour = [0.62, 0.70, 0.55];
    s.box([-0.004, -0.004, top], [sx + 0.004, D + 0.004, top + 0.012]);
    s.colour = WHITE;
    for (let k = 0; k < 26; k++) { const x = 0.03 + roll() * (sx - 0.06), y = 0.02 + roll() * (D - 0.05); if (x < sx * 0.42 && y > 0.07) continue; s.ball([x, y, top + 0.010], [0.035 + 0.03 * roll(), 0.020 + 0.014 * roll(), 0.008], 12); }
    // A house, whose cellar would be out of sight, and a garden.
    house(s, sx * 0.21, D * 0.58, top + 0.012, sx * 0.30, D * 0.52, 0.13, 0, SLATE);
    const front = D * 0.58 - D * 0.26 - 0.002;
    s.colour = [0.36, 0.50, 0.53];
    s.box([sx * 0.19, front - 0.003, top + 0.012], [sx * 0.23, front, top + 0.095]);
    s.colour = [0.99, 0.87, 0.55];
    for (const x of [0.10, 0.28]) s.box([sx * x, front - 0.003, top + 0.055], [sx * (x + 0.045), front, top + 0.100]);
    s.colour = BRICK;
    s.box([sx * 0.29, D * 0.66, top + 0.16], [sx * 0.32, D * 0.76, top + 0.27]);
    s.colour = WHITE;
    shade(s, sx * 0.83, D * 0.62, top + 0.01, 0.27);
    tree(s, sx * 0.64, D * 0.72, top + 0.01, 0.17, LEAF, 0, 9);
    for (let x = sx * 0.46; x < sx - 0.01; x += 0.028) s.box([x, D - 0.016, top + 0.01], [x + 0.012, D - 0.010, top + 0.062]);
    s.box([sx * 0.45, D - 0.012, top + 0.034], [sx, D - 0.007, top + 0.042]);
    // What is buried comes out of the cut a little, with what is in it at its end.
    for (const r of t.find(/pipe|cable|main|duct/i)) {
      const b = t.span(r);
      if (!b) continue;
      const [x, y, q] = [(b[0] + b[2]) / 2, z + (b[1] + b[3]) / 2, (b[2] - b[0]) / 2], out = -0.10;
      s.colour = STEEL;
      s.tube([x, 0, y], [x, out, y], q * 1.12, q * 1.12, 36, false);
      s.tube([x, out + 0.03, y], [x, out + 0.004, y], q * 1.28, q * 1.28, 36);
      s.spot = () => [x / sx, (y - z) / sy];
      s.tint = 1;
      s.tube([x, out + 0.01, y], [x, out - 0.001, y], q, q, 36);
      s.tint = 0;
      s.colour = WHITE;
      t.drawn.add(r);
    }
    s.box([-0.012, -0.012, z - 0.034], [sx + 0.012, D + 0.012, z - 0.018]);
    return { frame: upright(z), lo: [0, -0.10, z - 0.034], hi: [sx, D, top + 0.29], home: [-0.40, 0.22], block: false, floor: z - 0.035, sun: FRONT, posts: false };
  },
  animal(t) {
    const { s } = t;
    s.colour = STONE;
    s.box([-0.50, -0.17, 0], [0.62, 0.17, 0.035]);
    s.colour = WHITE;
    // The world is wrapped around it from both sides, and starts in the middle of its flank.
    s.tint = 1;
    s.spot = (p) => [0.5 + p[0] * 1.9, 0.5 + (p[2] - 0.44) * 1.9 - Math.max(0, 0.11 - Math.abs(p[1])) * 1.1];
    s.ball([0, 0, 0.45], [0.31, 0.105, 0.115], 40);
    s.ball([0.20, 0, 0.45], [0.145, 0.112, 0.142], 32);
    s.ball([-0.225, 0, 0.445], [0.145, 0.108, 0.138], 32);
    s.tube([0.24, 0, 0.485], [0.43, 0, 0.60], 0.105, 0.068, 24, false);
    s.ball([0.46, 0, 0.62], [0.088, 0.07, 0.072], 28);
    for (const k of [-1, 1]) {
      const leg = (at: V3[], r: number[]) => { for (let i = 0; i + 1 < at.length; i++) { s.tube(at[i], at[i + 1], r[i], r[i + 1], 16, false); s.ball(at[i + 1], [r[i + 1], r[i + 1], r[i + 1]], 14); } s.ball([at.at(-1)![0] + 0.018, at.at(-1)![1], 0.053], [0.045, 0.031, 0.02], 14); };
      // The two sides are in different steps of a walk.
      const w = k * 0.045;
      leg([[0.235, k * 0.058, 0.42], [0.225 + w, k * 0.066, 0.24], [0.245 + w * 1.7, k * 0.066, 0.065]], [0.066, 0.036, 0.026]);
      leg([[-0.245, k * 0.056, 0.42], [-0.195 - w, k * 0.066, 0.27], [-0.285 - w, k * 0.066, 0.165], [-0.255 - w * 1.4, k * 0.066, 0.065]], [0.090, 0.046, 0.028, 0.026]);
      s.tube([0.445, k * 0.045, 0.67], [0.432, k * 0.056, 0.715], 0.026, 0.008, 12);
    }
    let p: V3 = [-0.35, 0, 0.47];
    for (let k = 1; k <= 14; k++) { const u = k / 14, q: V3 = [-0.35 - 0.20 * Math.sin(u * 2.2), 0.05 * Math.sin(u * 3), 0.47 - 0.24 * Math.sin(u * 2.4) + 0.27 * u * u * u]; s.tube(p, q, 0.027 - 0.010 * u, 0.026 - 0.010 * u, 12, k === 14); p = q; }
    s.tint = 0.4;
    s.colour = [0.97, 0.94, 0.88];
    s.ball([0.528, 0, 0.598], [0.050, 0.043, 0.036], 20);
    s.tint = 0;
    s.colour = INK;
    s.ball([0.572, 0, 0.612], [0.012, 0.016, 0.010], 12);
    for (const k of [-1, 1]) { s.colour = [0.86, 0.72, 0.30]; s.ball([0.522, k * 0.043, 0.640], [0.013, 0.010, 0.012], 12); s.colour = INK; s.ball([0.532, k * 0.046, 0.640], [0.006, 0.007, 0.008], 10); }
    s.colour = WHITE;
    return { lo: [-0.56, -0.17, 0], hi: [0.62, 0.17, 0.73], home: [-0.42, 0.16], sheet: false, tiles: true, floor: 0, sun: FRONT };
  },
};

/** A room with height. The volume is painted by the stage; only what stands in it is made here. */
function tall(t: Site): Made {
  const { s, g, sx, sy, sz, k } = t;
  for (const r of t.regions) {
    if (r.role === "wall" || !("v" in r.shape)) continue;
    const v = r.shape.v.map((x) => x * k);
    if (r.shape.k === "box") {
      const a: V3 = [Math.min(v[0], v[3]), Math.min(v[1], v[4]), Math.min(v[2], v[5])], b: V3 = [Math.max(v[0], v[3]), Math.max(v[1], v[4]), Math.max(v[2], v[5])];
      if (names.heater.test(r.name)) { radiator(s, a, b, 0); t.drawn.add(r); }
      else if (names.window.test(r.name)) {
        // A frame in the wall it is next to.
        const thin = b[0] - a[0] < b[1] - a[1] ? 0 : 1, long = 1 - thin, e = 0.012, end = thin ? sy : sx, x = end - b[thin] < a[thin] ? end - 0.001 : 0.001, o = x > 0.01 ? -1 : 1;
        const at = (u: number, d: number, z: number): V3 => { const p: V3 = [0, 0, z]; p[thin] = x + o * d; p[long] = u; return p; };
        for (const u of [a[long], (a[long] + b[long] - e) / 2, b[long] - e]) s.box(at(u, 0, a[2]), at(u + e, 0.018, b[2]));
        for (const z of [a[2], b[2] - e]) s.box(at(a[long], 0, z), at(b[long], 0.022, z + e));
        g.colour = [0.80, 0.94, 0.98];
        g.quad(at(a[long], 0.004, a[2]), at(b[long], 0.004, a[2]), at(b[long], 0.004, b[2]), at(a[long], 0.004, b[2]));
        t.drawn.add(r);
      }
    } else if (r.shape.k === "sphere" && names.sofa.test(r.name)) sofa(s, v[0] + 0.02, v[1], 1.9 * k, 0.9 * k, 0.86 * k, -1);
    else if (r.shape.k === "sphere" && names.desk.test(r.name)) desk(s, v[0], v[1], 1.4 * k, 0.74 * k);
  }
  s.colour = WHITE;
  return { lo: [-0.03, -0.03, -0.045], hi: [sx + 0.03, sy + 0.03, sz], home: [-0.42, 0.42] };
}

/** Builds the model a program asks for, or nothing if it asks for none. */
export function make(kind: string | null, w: World, regions: Region[], wall: Uint8Array, size: V3, scale: number): Model | null {
  if (!kind || !KINDS[kind]) return null;
  const t = new Site(w, regions, wall, size, scale);
  t.s.spot = t.uv;
  const m = KINDS[kind](t), a = t.s.done(), b = t.g.done();
  return {
    frame: PLAN, solid: a.list, parts: a.parts, glass: b.list, panes: b.parts, sheet: true, block: true, deep: -0.045, lift: 0, bend: 0,
    floor: m.lo[2] - 0.001, sun: unit([-0.5402, -0.12, 0.7220]), drawn: t.drawn, posts: true, curve: false, tiles: false, moves: false, ...m,
  };
}
