// The world as a plain picture, for browsers that can't draw it in three dimensions. It shows
// the same values in the same colours, and places can be picked in it just the same.

import type { Region, Shape, World } from "./engine.ts";
import type { Look, Spot, Stage } from "./stage.ts";

/** What the page needs from whatever draws the world. */
export type Viewer = Pick<Stage, "open" | "build" | "mark" | "show" | "seeAs" | "setOrbit" | "setSmooth" | "setCut" | "redraw" | "project" | "picture" | "onDraw" | "onPick" | "onHover">;

export class Picture implements Viewer {
  onDraw: () => void = () => {};
  onPick: (s: Spot | null) => void = () => {};
  onHover: (s: Spot | null) => void = () => {};
  private world: World | null = null;
  private regions: Region[] = [];
  private wall = new Uint8Array();
  private marked: Set<number> | null = null;
  private look: Look | null = null;
  private smooth = true;
  private deep = 0;
  private box = { x: 0, y: 0, w: 1, h: 1 };
  private waiting = false;

  constructor(private canvas: HTMLCanvasElement) {
    new ResizeObserver(() => this.redraw()).observe(canvas);
    canvas.addEventListener("pointerup", (e) => this.onPick(this.pick(e.offsetX, e.offsetY)));
    canvas.addEventListener("pointermove", (e) => this.onHover(this.pick(e.offsetX, e.offsetY)));
    canvas.addEventListener("pointerleave", () => this.onHover(null));
  }
  open(w: World) { this.world = w; this.look = null; this.marked = null; this.deep = 0; this.build(w.regions, w.walls); }
  build(regions: Region[], walls: number[]) { this.regions = regions; this.wall = new Uint8Array(this.world!.count); walls.forEach((i) => (this.wall[i] = 1)); this.redraw(); }
  mark(cells: number[] | null) { this.marked = cells && new Set(cells); this.redraw(); }
  show(look: Look) { this.look = look; this.redraw(); }
  seeAs() { this.redraw(); }
  setOrbit() { /* Nothing turns in a flat picture. */ }
  setSmooth(on: boolean) { this.smooth = on; this.redraw(); }
  setCut(_: number, at: number) { this.deep = at; this.redraw(); }
  redraw() {
    if (this.waiting) return;
    this.waiting = true;
    requestAnimationFrame(() => { this.waiting = false; this.draw(); });
  }

  /** Across and up. A world with depth is shown upright, as deep in as it is cut. */
  private get plan(): [number, number] { const s = this.world!.size, d = this.world!.dims; return d === 1 ? [s[0], s[0] / 5] : d === 3 ? [s[0], s[2]] : [s[0], s[1]]; }
  private get row() { const n = this.world!.n[1]; return Math.min(n - 1, Math.floor((this.deep || 0.5) * n)); }
  private colour(i: number): [number, number, number] {
    let c: [number, number, number] = [220, 230, 230];
    if (this.wall[i]) return [250, 253, 255];
    for (const l of this.look!.layers) {
      const k = Math.max(0, Math.min(255, Math.floor(((l.values[i] - l.lo) / (l.hi - l.lo || 1)) * 255))) * 4, a = l.palette[k + 3] / 255;
      c = [0, 1, 2].map((j) => c[j] + (l.palette[k + j] - c[j]) * a) as typeof c;
    }
    if (this.look!.influence) { let top = 1e-300; for (const v of this.look!.influence) top = Math.max(top, v); const a = Math.pow(this.look!.influence[i] / top, 0.45); c = c.map((v) => 244 + (v - 244) * a) as typeof c; }
    return this.marked?.has(i) ? [c[0] * 0.6 + 100, c[1] * 0.6 + 100, c[2] * 0.6 + 100] : c;
  }
  private draw() {
    const c = this.canvas, dpr = Math.min(2, devicePixelRatio || 1), [W, H] = [c.clientWidth, c.clientHeight], g = c.getContext("2d");
    if (!g || !W || !H) return;
    [c.width, c.height] = [W * dpr, H * dpr];
    g.scale(dpr, dpr);
    g.fillStyle = "#edf1f1";
    g.fillRect(0, 0, W, H);
    const w = this.world;
    if (!w || !this.look) return;
    // Room for the note that says why the picture is flat.
    const said = document.getElementById("note"), foot = said && !said.hidden ? said.offsetHeight + 24 : 20;
    const [sx, sy] = this.plan, k = Math.min((W - 32) / sx, (H - 116 - foot) / sy), b = (this.box = { x: (W - sx * k) / 2, y: 100 + (H - 112 - foot - sy * k) / 2, w: sx * k, h: sy * k });
    if (w.cells) w.cells.forEach((poly, i) => {
      g.fillStyle = `rgb(${this.colour(i).map(Math.round)})`;
      g.strokeStyle = g.fillStyle;
      g.beginPath();
      poly.forEach(([x, y], j) => { const p = [b.x + x * k, b.y + b.h - y * k] as const; if (j) g.lineTo(...p); else g.moveTo(...p); });
      g.closePath(); g.fill(); g.stroke();
    });
    else {
      const [nx, ny] = [w.n[0], w.dims === 1 ? 1 : w.dims === 3 ? w.n[2] : w.n[1]], small = document.createElement("canvas"), d = new ImageData(nx, ny);
      [small.width, small.height] = [nx, ny];
      for (let y = 0; y < ny; y++) for (let x = 0; x < nx; x++) d.data.set([...this.colour(w.dims === 3 ? x + nx * (this.row + w.n[1] * y) : x + nx * y), 255], (x + nx * (ny - 1 - y)) * 4);
      small.getContext("2d")!.putImageData(d, 0, 0);
      g.imageSmoothingEnabled = this.smooth;
      g.drawImage(small, b.x, b.y, b.w, b.h);
    }
    g.lineWidth = 1.5;
    for (const r of this.regions) { g.strokeStyle = r.role === "wall" ? "#10343a" : "#ffffff"; this.trace(g, r.shape, k); }
    if (w.dims === 1) {
      const l = this.look.layers[0], n = l.values.length;
      g.strokeStyle = "#10343a"; g.lineWidth = 2; g.beginPath();
      for (let i = 0; i < n; i++) g.lineTo(b.x + ((i + 0.5) / n) * b.w, b.y + b.h * (0.92 - (0.84 * (l.values[i] - l.lo)) / (l.hi - l.lo || 1)));
      g.stroke();
    }
    g.strokeStyle = "#10343a"; g.lineWidth = 1; g.strokeRect(b.x, b.y, b.w, b.h);
    this.onDraw();
  }
  private trace(g: CanvasRenderingContext2D, s: Shape, k: number) {
    if ("a" in s) { this.trace(g, s.a, k); if ("b" in s) this.trace(g, s.b, k); return; }
    const v = s.v, d = this.world!.dims, b = this.box, X = (x: number) => b.x + x * k, Y = (y: number) => b.y + b.h - y * k;
    g.save();
    g.beginPath(); g.rect(b.x, b.y, b.w, b.h); g.clip();
    g.beginPath();
    if (d === 1) { for (const x of s.k === "rect" ? [v[0], v[v.length === 4 ? 2 : 1]] : []) { g.moveTo(X(x), b.y); g.lineTo(X(x), b.y + b.h); } }
    else if (s.k === "rect") g.rect(X(v[0]), Y(v[3]), (v[2] - v[0]) * k, (v[3] - v[1]) * k);
    else if (s.k === "box") g.rect(X(v[0]), Y(v[5]), (v[3] - v[0]) * k, (v[5] - v[2]) * k);
    else if (s.k === "circle") g.arc(X(v[0]), Y(v[1]), v[2] * k, 0, 7);
    else if (s.k === "sphere") g.arc(X(v[0]), Y(v[2]), v[3] * k, 0, 7);
    else if (s.k === "line") { g.moveTo(X(v[0]), Y(v[1])); g.lineTo(X(v[2]), Y(v[3])); }
    g.stroke();
    g.restore();
  }
  project(p: number[]): [number, number] {
    const [sx, sy] = this.plan, b = this.box, up = this.world!.dims === 3 ? (p[2] ?? 0) : (p[1] ?? sy / 2);
    return [b.x + (p[0] / sx) * b.w, b.y + b.h - (up / sy) * b.h];
  }
  private pick(x: number, y: number): Spot | null {
    const w = this.world, b = this.box;
    if (!w || !this.look || x < b.x || y < b.y || x >= b.x + b.w || y >= b.y + b.h) return null;
    const [sx, sy] = this.plan, p = ((x - b.x) / b.w) * sx, q = (1 - (y - b.y) / b.h) * sy;
    if (w.cells) {
      const g = this.canvas.getContext("2d")!, i = w.cells.findIndex((poly) => { const t = new Path2D(); poly.forEach(([a, c]) => t.lineTo(a, c)); t.closePath(); g.save(); g.resetTransform(); const hit = g.isPointInPath(t, p, q); g.restore(); return hit; });
      return i < 0 ? null : { cell: i, at: [p, q, 0] };
    }
    const c = (v: number, d: number) => Math.max(0, Math.min((w.n[d] ?? 1) - 1, Math.floor(v / w.h)));
    if (w.dims === 3) return { cell: c(p, 0) + w.n[0] * (this.row + w.n[1] * c(q, 2)), at: [p, (this.row + 0.5) * w.h, q] };
    return { cell: c(p, 0) + (w.dims > 1 ? w.n[0] * c(q, 1) : 0), at: [p, w.dims > 1 ? q : 0, 0] };
  }
  picture(): Promise<Blob> {
    this.draw();
    return new Promise((ok, no) => this.canvas.toBlob((b) => (b ? ok(b) : no(new Error("no picture"))), "image/png"));
  }
}
