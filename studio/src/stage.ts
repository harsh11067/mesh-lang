// The world viewer. Every world is drawn as a white architectural model, cut open so that
// you can see what is going on inside it.

import type { Region, Shape, World } from "./engine.ts";

type M4 = Float32Array;
type V3 = [number, number, number];

const mul = (a: M4, b: M4): M4 => {
  const o = new Float32Array(16);
  for (let c = 0; c < 4; c++) for (let r = 0; r < 4; r++) for (let k = 0; k < 4; k++) o[c * 4 + r] += a[k * 4 + r] * b[c * 4 + k];
  return o;
};
/** By elimination, in double precision. */
const invert = (m: M4): M4 => {
  const a = Array.from({ length: 4 }, (_, r) => [m[r], m[4 + r], m[8 + r], m[12 + r], ...[0, 1, 2, 3].map((c) => +(c === r))]);
  for (let c = 0; c < 4; c++) {
    let p = c;
    for (let r = c + 1; r < 4; r++) if (Math.abs(a[r][c]) > Math.abs(a[p][c])) p = r;
    [a[c], a[p]] = [a[p], a[c]];
    const d = a[c][c] || 1e-30;
    a[c] = a[c].map((v) => v / d);
    for (let r = 0; r < 4; r++) if (r !== c) { const k = a[r][c]; a[r] = a[r].map((v, i) => v - k * a[c][i]); }
  }
  return new Float32Array([0, 1, 2, 3].flatMap((c) => a.map((r) => r[4 + c])));
};
const sub = (a: V3, b: V3): V3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const cross = (a: V3, b: V3): V3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const dot = (a: V3, b: V3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const unit = (a: V3): V3 => { const l = Math.hypot(...a) || 1; return [a[0] / l, a[1] / l, a[2] / l]; };

const SURFACE_VS = `#version 300 es
in vec3 pos; in vec2 uv; in vec4 cell;
uniform mat4 view; out vec2 at; out vec4 here;
void main() { at = uv; here = cell; gl_Position = view * vec4(pos, 1.0); }`;
const COLOUR = `
uniform sampler2D palettes; uniform int layers; uniform vec4 bg;
vec3 paint(vec4 v) {
  vec3 c = bg.rgb;
  for (int k = 0; k < layers; k++) {
    vec4 p = texture(palettes, vec2(clamp(v[k], 0.0, 1.0) * 255.0 / 256.0 + 0.5 / 256.0, (float(k) + 0.5) / 4.0));
    c = mix(c, p.rgb, p.a);
  }
  return c;
}`;
const SURFACE_FS = `#version 300 es
precision highp float; precision highp sampler2D;
in vec2 at; in vec4 here; out vec4 o;
uniform sampler2D field, marks; uniform bool irregular, fading; uniform float relief;
${COLOUR}
uniform bool smoothly;
// Between cells, but never across a wall.
vec4 between(vec2 p) {
  ivec2 n = textureSize(field, 0);
  vec2 q = p * vec2(n) - 0.5, f = fract(q);
  ivec2 b = ivec2(floor(q));
  vec4 sum = vec4(0.0); float all = 0.0;
  for (int i = 0; i < 4; i++) {
    ivec2 d = ivec2(i & 1, i >> 1), c = clamp(b + d, ivec2(0), n - 1);
    float w = (d.x == 1 ? f.x : 1.0 - f.x) * (d.y == 1 ? f.y : 1.0 - f.y) * (texelFetch(marks, c, 0).b > 0.5 ? 0.0 : 1.0);
    sum += w * texelFetch(field, c, 0); all += w;
  }
  return all > 1e-4 ? sum / all : texture(field, p);
}
void main() {
  vec4 v = irregular ? here : (smoothly ? between(at) : texture(field, at));
  vec4 m = irregular ? vec4(0.0) : texture(marks, at);
  vec3 c = paint(v);
  if (relief > 0.0 && !irregular) {
    // Waves are lit from the side, as water is.
    vec2 e = 1.0 / vec2(textureSize(field, 0));
    vec2 g = vec2(texture(field, at + vec2(e.x, 0)).x - texture(field, at - vec2(e.x, 0)).x, texture(field, at + vec2(0, e.y)).x - texture(field, at - vec2(0, e.y)).x) * relief;
    vec3 n = normalize(vec3(-g, 1.0));
    c *= 0.72 + 0.42 * dot(n, normalize(vec3(-0.5, 0.45, 0.75)));
    c += 0.5 * pow(max(dot(n, normalize(vec3(-0.42, 0.5, 0.95))), 0.0), 60.0) * min(1.0, length(g) * 3.0);
  }
  // What didn't matter goes back to being bare white model.
  if (fading) c = mix(vec3(0.955, 0.965, 0.965), c, smoothstep(0.02, 0.62, m.g));
  if (m.r > 0.5) {
    float s = fract((gl_FragCoord.x + gl_FragCoord.y) / 9.0);
    c = mix(c, vec3(1.0), smoothstep(0.62, 0.68, s) * 0.9);
  }
  o = vec4(c, 1.0);
}`;
const SOLID_VS = `#version 300 es
in vec3 pos; in vec3 normal; uniform mat4 view; out vec3 n;
void main() { n = normal; gl_Position = view * vec4(pos, 1.0); }`;
const SOLID_FS = `#version 300 es
precision highp float; in vec3 n; out vec4 o;
void main() {
  float up = max(n.z, 0.0), side = abs(n.x) * 0.55 + abs(n.y) * 0.95;
  o = vec4(vec3(1.0) * (up > 0.5 ? 1.0 : 0.9 - 0.12 * side + 0.05 * max(-n.y, 0.0)), 1.0);
}`;
// Lines keep the same width on screen whatever the camera does.
const LINE_VS = `#version 300 es
in vec2 corner; in vec3 a; in vec3 b; in vec4 ink;
uniform mat4 view; uniform vec2 screen; uniform float width; out vec4 c;
void main() {
  vec4 p = view * vec4(a, 1.0), q = view * vec4(b, 1.0);
  vec2 s = p.xy / p.w * screen, t = q.xy / q.w * screen, d = t - s;
  d = length(d) > 1e-4 ? normalize(d) : vec2(1.0, 0.0);
  vec4 r = corner.x < 0.5 ? p : q;
  r.xy += (vec2(-d.y, d.x) * corner.y + d * (corner.x - 0.5) * 0.5) * width / screen * r.w;
  c = ink; gl_Position = r;
}`;
const LINE_FS = `#version 300 es
precision mediump float; in vec4 c; out vec4 o; void main() { o = vec4(c.rgb * c.a, c.a); }`;
// The inside of a three-dimensional world: floor and far walls are painted with what is
// there, and what differs from still air is drawn as a cloud in between.
const VOLUME_FS = `#version 300 es
precision highp float; precision highp sampler3D; precision highp sampler2D;
in vec2 at; in vec4 here; out vec4 o;
uniform sampler3D field; uniform sampler3D solid; uniform mat4 inverse; uniform mat4 view; uniform vec3 size; uniform vec4 still;
uniform vec3 lo, hi; uniform vec2 screen; uniform bool fading;
${COLOUR}
void main() {
  vec2 s = gl_FragCoord.xy / screen * 2.0 - 1.0;
  vec4 a = inverse * vec4(s, -1.0, 1.0), b = inverse * vec4(s, 1.0, 1.0);
  vec3 from = a.xyz / a.w, dir = normalize(b.xyz / b.w - from);
  vec3 t0 = (lo - from) / dir, t1 = (hi - from) / dir;
  vec3 near3 = min(t0, t1), far3 = max(t0, t1);
  float n = max(max(near3.x, near3.y), near3.z), f = min(min(far3.x, far3.y), far3.z);
  if (n >= f) discard;
  vec3 col = vec3(0.0); float left = 1.0;
  const int STEPS = 112;
  float dt = (f - n) / float(STEPS);
  float jit = fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453);
  // A cut face is painted solid.
  vec3 e = (from + dir * (n + 1e-4)) / size;
  vec3 inside = step(vec3(1e-3), lo / size) + step(hi / size, vec3(1.0 - 1e-3));
  vec3 facing = vec3(near3.x >= n - 1e-5, near3.y >= n - 1e-5, near3.z >= n - 1e-5);
  vec3 cutFace = facing * vec3(dir.x > 0.0 ? step(1e-3, lo.x / size.x) : step(hi.x / size.x, 1.0 - 1e-3), dir.y > 0.0 ? step(1e-3, lo.y / size.y) : step(hi.y / size.y, 1.0 - 1e-3), dir.z > 0.0 ? step(1e-3, lo.z / size.z) : step(hi.z / size.z, 1.0 - 1e-3));
  if (dot(cutFace, vec3(1.0)) > 0.5) {
    o = vec4(texture(solid, e).r > 0.5 ? vec3(0.9) : paint(texture(field, e)), 1.0);
    return;
  }
  bool was = false; vec3 p;
  for (int i = 0; i < STEPS; i++) {
    p = (from + dir * (n + (float(i) + jit) * dt)) / size;
    vec4 mark = texture(solid, p);
    if (mark.r > 0.5) {
      if (!was) { vec3 q = abs(fract(p * vec3(textureSize(solid, 0))) - 0.5); float g = q.z > max(q.x, q.y) ? 0.98 : (q.x > q.y ? 0.86 : 0.92); col += left * 0.72 * vec3(g); left *= 0.28; }
      was = true;
      continue;
    }
    was = false;
    vec4 v = texture(field, p);
    float away = abs(v.x - still.x) * 1.35;
    float d = fading ? smoothstep(0.03, 0.5, mark.g) * 9.0 : smoothstep(0.12, 0.75, away) * 7.0;
    float k = 1.0 - exp(-d * dt);
    col += left * k * paint(v); left *= 1.0 - k;
    if (left < 0.02) break;
  }
  vec3 x = (from + dir * (f - 1e-4)) / size;
  vec3 wall = paint(texture(field, x));
  if (fading) wall = mix(vec3(0.955, 0.965, 0.965), wall, smoothstep(0.03, 0.5, texture(solid, x).g));
  vec3 face = vec3(far3.x <= f + 1e-5, far3.y <= f + 1e-5, far3.z <= f + 1e-5);
  wall *= face.z > 0.5 ? 1.0 : (face.x > 0.5 ? 0.94 : 0.97);
  if (texture(solid, x).r > 0.5) wall = vec3(0.93);
  o = vec4(col + left * wall, 1.0);
}`;

export type Layer = { values: Float32Array; lo: number; hi: number; palette: Uint8Array; waves?: boolean };
export type Spot = { cell: number; at: V3 };
export type Look = { layers: Layer[]; flow: Float32Array | null; fastest: number; influence: Float32Array | null };

const INK: [number, number, number, number] = [1, 1, 1, 0.95];

export class Stage {
  private gl: WebGL2RenderingContext;
  private programs: Record<string, WebGLProgram> = {};
  private places = new Map<WebGLProgram, Map<string, WebGLUniformLocation | null>>();
  private world: World | null = null;
  private size: V3 = [1, 1, 1];
  private scale = 1;
  private tex: Record<string, WebGLTexture> = {};
  private surface: { vao: WebGLVertexArrayObject; n: number; cellBuf?: WebGLBuffer; owner?: Uint32Array } | null = null;
  private solids: { vao: WebGLVertexArrayObject; buf: WebGLBuffer; n: number } | null = null;
  private lines: { vao: WebGLVertexArrayObject; buf: WebGLBuffer; n: number } | null = null;
  private tracer: { vao: WebGLVertexArrayObject; buf: WebGLBuffer; n: number } | null = null;
  private bodies: number[] = [];
  private segments: number[] = [];
  private wall: Uint8Array = new Uint8Array();
  private around: Int32Array[] = [];
  private marked: Uint8Array | null = null;
  private look: Look | null = null;
  private still = [0, 0, 0, 0];
  private particles: Float32Array = new Float32Array();
  private smooth = true;
  private dirty = true;
  private last = 0;
  private yaw = -0.32;
  private pitch = 0.92;
  private zoom = 1;
  private view: M4 = new Float32Array(16);
  private inverse: M4 = new Float32Array(16);
  private eye: V3 = [0, 0, 1];
  /** For three dimensions: which side is cut away, and how far in. */
  private cut: { axis: number; at: number } = { axis: 1, at: 0 };
  onDraw: () => void = () => {};
  onPick: (s: Spot | null) => void = () => {};
  onHover: (s: Spot | null) => void = () => {};
  private calm = matchMedia("(prefers-reduced-motion: reduce)").matches;

  constructor(private canvas: HTMLCanvasElement) {
    const gl = canvas.getContext("webgl2", { antialias: true, alpha: false, preserveDrawingBuffer: false });
    if (!gl) throw new Error("This browser has no WebGL 2, which the world viewer needs.");
    this.gl = gl;
    const make = (name: string, vs: string, fs: string) => {
      const p = gl.createProgram()!;
      for (const [t, s] of [[gl.VERTEX_SHADER, vs], [gl.FRAGMENT_SHADER, fs]] as const) {
        const h = gl.createShader(t)!;
        gl.shaderSource(h, s);
        gl.compileShader(h);
        if (!gl.getShaderParameter(h, gl.COMPILE_STATUS)) throw new Error(name + ": " + gl.getShaderInfoLog(h));
        gl.attachShader(p, h);
      }
      ["pos", "uv", "cell", "normal", "corner", "a", "b", "ink"].forEach((n, i) => gl.bindAttribLocation(p, i, n));
      gl.linkProgram(p);
      if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(name + ": " + gl.getProgramInfoLog(p));
      this.programs[name] = p;
      this.places.set(p, new Map());
    };
    make("surface", SURFACE_VS, SURFACE_FS);
    make("volume", SURFACE_VS, VOLUME_FS);
    make("solid", SOLID_VS, SOLID_FS);
    make("line", LINE_VS, LINE_FS);
    gl.enable(gl.DEPTH_TEST);
    gl.enable(gl.POLYGON_OFFSET_FILL);
    this.solids = this.mesh(24, [[0, 3, 0], [3, 3, 12]]);
    this.lines = this.strokes();
    this.tracer = this.strokes();
    this.control();
    new ResizeObserver(() => this.redraw()).observe(canvas);
    const tick = (t: number) => {
      const dt = Math.min(0.05, (t - this.last) / 1000);
      this.last = t;
      if (this.look?.flow && !this.calm && document.visibilityState === "visible") {
        this.drift(dt);
        this.dirty = true;
      }
      if (this.dirty) this.draw();
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  }

  redraw() { this.dirty = true; }

  // ---- buffers -------------------------------------------------------------------------

  private mesh(stride: number, attrs: [number, number, number][]) {
    const gl = this.gl, vao = gl.createVertexArray()!, buf = gl.createBuffer()!;
    gl.bindVertexArray(vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    for (const [loc, n, off] of attrs) {
      gl.enableVertexAttribArray(loc);
      gl.vertexAttribPointer(loc, n, gl.FLOAT, false, stride, off);
    }
    gl.bindVertexArray(null);
    return { vao, buf, n: 0 };
  }
  private strokes() {
    const gl = this.gl, vao = gl.createVertexArray()!, quad = gl.createBuffer()!, buf = gl.createBuffer()!;
    gl.bindVertexArray(vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, quad);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([0, -1, 1, -1, 0, 1, 1, 1]), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(4);
    gl.vertexAttribPointer(4, 2, gl.FLOAT, false, 0, 0);
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    for (const [loc, n, off] of [[5, 3, 0], [6, 3, 12], [7, 4, 24]]) {
      gl.enableVertexAttribArray(loc);
      gl.vertexAttribPointer(loc, n, gl.FLOAT, false, 40, off);
      gl.vertexAttribDivisor(loc, 1);
    }
    gl.bindVertexArray(null);
    return { vao, buf, n: 0 };
  }
  private fill(b: { buf: WebGLBuffer; n: number }, v: number[] | Float32Array, each: number) {
    const gl = this.gl;
    gl.bindBuffer(gl.ARRAY_BUFFER, b.buf);
    gl.bufferData(gl.ARRAY_BUFFER, v instanceof Float32Array ? v : new Float32Array(v), gl.DYNAMIC_DRAW);
    b.n = v.length / each;
  }

  private box(a: V3, b: V3) {
    const [x0, y0, z0] = a, [x1, y1, z1] = b;
    const face = (n: V3, p: V3[]) => [0, 1, 2, 0, 2, 3].forEach((i) => this.bodies.push(...p[i], ...n));
    face([0, 0, 1], [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]]);
    face([0, 0, -1], [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]]);
    face([0, -1, 0], [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]]);
    face([0, 1, 0], [[x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]]);
    face([-1, 0, 0], [[x0, y0, z0], [x0, y1, z0], [x0, y1, z1], [x0, y0, z1]]);
    face([1, 0, 0], [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]]);
  }
  private prism(ring: [number, number][], h: number) {
    const n = ring.length, c: [number, number] = [ring.reduce((s, p) => s + p[0], 0) / n, ring.reduce((s, p) => s + p[1], 0) / n];
    for (let i = 0; i < n; i++) {
      const p = ring[i], q = ring[(i + 1) % n], m = unit([q[1] - p[1], p[0] - q[0], 0]);
      this.bodies.push(...c, h, 0, 0, 1, ...p, h, 0, 0, 1, ...q, h, 0, 0, 1);
      for (const [u, z] of [[p, 0], [q, 0], [q, h], [p, 0], [q, h], [p, h]] as [[number, number], number][]) this.bodies.push(...u, z, ...m);
    }
  }
  private stroke(a: V3, b: V3, ink = INK) { this.segments.push(...a, ...b, ...ink); }

  // ---- the world -------------------------------------------------------------------------

  open(w: World) {
    const same = this.world && this.world.dims === w.dims && this.world.size.every((s, i) => s === w.size[i]);
    const gl = this.gl;
    this.world = w;
    this.look = null;
    this.marked = null;
    const real: V3 = [w.size[0], w.dims > 1 ? w.size[1] : w.size[0] / 5, w.dims > 2 ? w.size[2] : 0];
    this.scale = 1 / Math.max(...real);
    this.size = real.map((s) => s * this.scale) as V3;
    if (!same) {
      this.zoom = 1;
      this.cut = { axis: 1, at: 0 };
      [this.yaw, this.pitch] = w.dims === 3 ? [-0.42, 0.5] : [-0.22, 0.98];
    }
    const [sx, sy, sz] = this.size;
    if (this.surface) gl.deleteVertexArray(this.surface.vao);
    if (w.cells) {
      const v: number[] = [], owner: number[] = [];
      w.cells.forEach((poly, i) => {
        for (let k = 1; k + 1 < poly.length; k++) for (const p of [poly[0], poly[k], poly[k + 1]]) {
          v.push(p[0] * this.scale, p[1] * this.scale, 0, 0, 0);
          owner.push(i);
        }
      });
      const m = this.mesh(20, [[0, 3, 0], [1, 2, 12]]);
      this.fill(m, v, 5);
      const cellBuf = gl.createBuffer()!;
      gl.bindVertexArray(m.vao);
      gl.bindBuffer(gl.ARRAY_BUFFER, cellBuf);
      gl.enableVertexAttribArray(2);
      gl.vertexAttribPointer(2, 4, gl.FLOAT, false, 0, 0);
      gl.bindVertexArray(null);
      this.surface = { vao: m.vao, n: owner.length, cellBuf, owner: new Uint32Array(owner) };
    } else if (w.dims < 3) {
      const m = this.mesh(20, [[0, 3, 0], [1, 2, 12]]);
      this.fill(m, [0, 0, 0, 0, 0, sx, 0, 0, 1, 0, sx, sy, 0, 1, 1, 0, 0, 0, 0, 0, sx, sy, 0, 1, 1, 0, sy, 0, 0, 1], 5);
      this.surface = m;
    } else {
      const m = this.mesh(20, [[0, 3, 0], [1, 2, 12]]);
      const v: number[] = [];
      const c = (i: number): number[] => [i & 1 ? sx : 0, i & 2 ? sy : 0, i & 4 ? sz : 0, 0, 0];
      for (const q of [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]]) for (const i of [0, 1, 2, 0, 2, 3]) v.push(...c(q[i]));
      this.fill(m, v, 5);
      this.surface = m;
    }
    // A thin film of tracers: enough to see the flow, not so many that they hide it.
    const flows = w.fields.some((f) => f.vector);
    this.particles = new Float32Array(flows ? (w.dims === 3 ? 900 : 480) * 16 : 0);
    for (let i = 0; i < this.particles.length / 16; i++) this.sow(i);
    this.build(w.regions, w.walls);
  }

  /** Walls, outlines and marks, which can move when a parameter does. */
  build(regions: Region[], walls: number[]) {
    const w = this.world!;
    const [sx, sy, sz] = this.size, s = this.scale;
    this.bodies = [];
    this.segments = [];
    this.wall = new Uint8Array(w.count);
    walls.forEach((i) => (this.wall[i] = 1));
    // For each wall cell, open cells beside it, whose colour it borrows at the edges.
    this.around = [];
    const [nx, ny, nz] = [w.n[0], w.n[1] ?? 1, w.n[2] ?? 1];
    if (!w.cells) for (const i of walls) {
      const x = i % nx, y = Math.floor(i / nx) % ny, z = Math.floor(i / nx / ny), out: number[] = [i];
      for (const [a, b, c] of [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]]) {
        const [p, q, r] = [x + a, y + b, z + c];
        if (p < 0 || q < 0 || r < 0 || p >= nx || q >= ny || r >= nz) continue;
        const j = p + nx * (q + ny * r);
        if (!this.wall[j]) out.push(j);
      }
      if (out.length > 1) this.around.push(Int32Array.from(out));
    }
    const t = 0.022, high = w.dims < 3 ? 0.085 : sz;
    const closed = (dim: number, hi: number) => !w.wrap[dim] && !w.open.some((o) => o[0] === dim && o[1] === hi);
    if (w.dims < 3) {
      this.box([-t, -t, -0.03], [sx + t, sy + t, -0.001]);
      const rim = (dim: number, hi: number) => (closed(dim, hi) ? high : 0.012);
      this.box([-t, -t, -0.03], [0, sy + t, rim(0, 0)]);
      this.box([sx, -t, -0.03], [sx + t, sy + t, rim(0, 1)]);
      if (w.dims === 2) {
        this.box([0, sy, -0.03], [sx, sy + t, rim(1, 1)]);
        this.box([0, -t, -0.03], [sx, 0, rim(1, 0)]);
      } else {
        this.box([0, sy, -0.03], [sx, sy + t, high]);
        this.box([0, -t, -0.03], [sx, 0, 0.012]);
      }
      const shapes = regions.filter((r) => r.role === "wall");
      const plain = shapes.every((r) => ["rect", "circle", "line"].includes(r.shape.k));
      if (plain && w.dims === 2) for (const r of shapes) {
        const ring = this.ring(r.shape);
        if (ring) this.prism(ring, high);
      } else for (let y = 0; y < ny; y++) for (let x = 0; x < nx; x++) {
        if (!this.wall[x + nx * y]) continue;
        const from = x;
        while (x + 1 < nx && this.wall[x + 1 + nx * y]) x++;
        this.box([from * w.h * s, y * w.h * s, 0], [(x + 1) * w.h * s, w.dims === 1 ? sy : (y + 1) * w.h * s, high]);
      }
      for (const r of regions) if (r.role !== "wall") this.outline(r, w.dims);
    } else {
      // A tiled floor gives the eye something to measure with.
      const step = [0.1, 0.2, 0.25, 0.5, 1, 2, 5, 10, 25, 50, 100, 1000].find((g) => g * s >= 0.06) ?? 1 / s / 10;
      const faint: typeof INK = [1, 1, 1, 0.45];
      for (let x = step * s; x < sx - 1e-6; x += step * s) this.stroke([x, 0, 0.001], [x, sy, 0.001], faint);
      for (let y = step * s; y < sy - 1e-6; y += step * s) this.stroke([0, y, 0.001], [sx, y, 0.001], faint);
      for (const r of regions) if (r.role !== "wall") this.outline(r, 3);
    }
    this.fill(this.solids!, this.bodies, 6);
    this.fill(this.lines!, this.segments, 10);
    this.marks();
    this.dirty = true;
  }

  private ring(shape: Shape): [number, number][] | null {
    const s = this.scale;
    const [w, h] = [this.world!.size[0], this.world!.size[1] ?? 1];
    const clip = (x: number, y: number): [number, number] => [Math.min(w, Math.max(0, x)) * s, Math.min(h, Math.max(0, y)) * s];
    if (shape.k === "rect") {
      const [a, b, c, d] = shape.v;
      return [clip(Math.min(a, c), Math.min(b, d)), clip(Math.max(a, c), Math.min(b, d)), clip(Math.max(a, c), Math.max(b, d)), clip(Math.min(a, c), Math.max(b, d))];
    }
    if (shape.k === "circle") {
      const [x, y, r] = shape.v;
      return Array.from({ length: 48 }, (_, i) => clip(x + r * Math.cos((i / 24) * Math.PI), y + r * Math.sin((i / 24) * Math.PI)));
    }
    if (shape.k === "line") {
      const [a, b, c, d, t] = shape.v, l = Math.hypot(c - a, d - b) || 1, [px, py] = [(-(d - b) / l) * t / 2, ((c - a) / l) * t / 2];
      return [clip(a - px, b - py), clip(c - px, d - py), clip(c + px, d + py), clip(a + px, b + py)];
    }
    return null;
  }

  /** A region as a white line drawing, standing on the floor. */
  private outline(r: Region, dims: number) {
    const go = (shape: Shape): void => {
      if ("b" in shape) { go(shape.a); go(shape.b); return; }
      if (shape.k === "outside") return go(shape.a);
      if (shape.k === "point") return;
      const watched = r.role === "watch", s = this.scale;
      if (dims === 3) {
        if (shape.k === "box") {
          const a = shape.v.slice(0, 3).map((x, i) => Math.max(0, x) * s || 0), b = shape.v.slice(3).map((x, i) => Math.min(this.size[i], x * s));
          const c = (i: number): V3 => [i & 1 ? b[0] : a[0], i & 2 ? b[1] : a[1], i & 4 ? b[2] : a[2]];
          for (const [i, j] of [[0, 1], [1, 3], [3, 2], [2, 0], [4, 5], [5, 7], [7, 6], [6, 4], [0, 4], [1, 5], [2, 6], [3, 7]]) this.stroke(c(i), c(j));
        } else if (shape.k === "sphere") {
          const [x, y, z, rad] = shape.v.map((v) => v * s);
          for (let ax = 0; ax < 3; ax++) for (let i = 0; i < 40; i++) {
            const q = (k: number): V3 => { const c = Math.cos(k / 20 * Math.PI) * rad, d = Math.sin(k / 20 * Math.PI) * rad; return ax === 0 ? [x, y + c, z + d] : ax === 1 ? [x + c, y, z + d] : [x + c, y + d, z]; };
            this.stroke(q(i), q(i + 1));
          }
        }
        return;
      }
      if (dims === 1) {
        const v = shape.v, [a, b] = shape.k === "rect" ? [v[0], v[v.length === 4 ? 2 : 1]] : [v[0] - v[v.length - 1], v[0] + v[v.length - 1]];
        for (const x of [a, b]) if (x > 0 && x < this.world!.size[0]) this.stroke([x * s, 0, 0.002], [x * s, this.size[1], 0.002]);
        return;
      }
      const ring = this.ring(shape);
      if (!ring) return;
      const h = watched ? 0 : r.role === "fill" ? 0.004 : 0.05;
      const n = ring.length, every = n > 8 ? 12 : 1;
      ring.forEach((p, i) => {
        const q = ring[(i + 1) % n];
        this.stroke([...p, 0.002], [...q, 0.002]);
        if (h > 0.01) {
          this.stroke([...p, h], [...q, h]);
          if (i % every === 0) this.stroke([...p, 0.002], [...p, h]);
        }
      });
    };
    go(r.shape);
  }

  /** Cells to hatch, such as where a design puts its copper. */
  mark(cells: number[] | null) {
    this.marked = cells && this.world ? new Uint8Array(this.world.count) : null;
    cells?.forEach((i) => (this.marked![i] = 1));
    this.marks();
    this.dirty = true;
  }

  private texture(name: string, unitNo: number, three: boolean) {
    const gl = this.gl, target = three ? gl.TEXTURE_3D : gl.TEXTURE_2D;
    const key = name + (three ? 3 : 2);
    gl.activeTexture(gl.TEXTURE0 + unitNo);
    if (!this.tex[key]) {
      this.tex[key] = gl.createTexture()!;
      gl.bindTexture(target, this.tex[key]);
      for (const p of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T, gl.TEXTURE_WRAP_R]) if (three || p !== gl.TEXTURE_WRAP_R) gl.texParameteri(target, p, gl.CLAMP_TO_EDGE);
    }
    gl.bindTexture(target, this.tex[key]);
    return target;
  }

  private marks() {
    const w = this.world!, gl = this.gl, three = w.dims === 3;
    if (w.cells) return;
    const inf = this.look?.influence ?? null;
    let top = 0;
    if (inf) for (const v of inf) top = Math.max(top, v);
    const d = new Uint8Array(w.count * 4);
    for (let i = 0; i < w.count; i++) {
      d[i * 4] = (three ? this.wall[i] : this.marked?.[i]) ? 255 : 0;
      d[i * 4 + 2] = this.wall[i] ? 255 : 0;
      d[i * 4 + 1] = inf && top > 0 ? 255 * Math.pow(inf[i] / top, 0.45) : 0;
    }
    const [nx, ny, nz] = [w.n[0], w.n[1] ?? 1, w.n[2] ?? 1];
    const t = this.texture("marks", 1, three);
    gl.texParameteri(t, gl.TEXTURE_MIN_FILTER, three || inf ? gl.LINEAR : gl.NEAREST);
    gl.texParameteri(t, gl.TEXTURE_MAG_FILTER, inf ? gl.LINEAR : gl.NEAREST);
    if (three) gl.texImage3D(t, 0, gl.RGBA8, nx, ny, nz, 0, gl.RGBA, gl.UNSIGNED_BYTE, d);
    else gl.texImage2D(t, 0, gl.RGBA8, nx, ny, 0, gl.RGBA, gl.UNSIGNED_BYTE, d);
  }

  /** What to show at this moment. */
  show(look: Look) {
    const w = this.world!, gl = this.gl, three = w.dims === 3;
    const before = this.look?.influence;
    this.look = look;
    const n = w.count, v = new Float32Array(n * 4);
    look.layers.slice(0, 4).forEach((l, k) => {
      const f = 1 / (l.hi - l.lo || 1);
      for (let i = 0; i < n; i++) v[i * 4 + k] = (l.values[i] - l.lo) * f;
      for (const a of this.around) {
        let s = 0;
        for (let j = 1; j < a.length; j++) s += v[a[j] * 4 + k];
        v[a[0] * 4 + k] = s / (a.length - 1);
      }
      if (three && k === 0) {
        const bins = new Uint32Array(64);
        for (let i = 0; i < n; i++) if (!this.wall[i]) bins[Math.max(0, Math.min(63, Math.floor(v[i * 4] * 64)))]++;
        let at = 0, half = 0;
        const all = bins.reduce((a, b) => a + b, 0);
        while (at < 63 && (half += bins[at]) < all / 2) at++;
        this.still[0] = (at + 0.5) / 64;
      }
    });
    if (w.cells) {
      const s = this.surface!, d = new Float32Array(s.n * 4);
      for (let i = 0; i < s.n; i++) for (let k = 0; k < 4; k++) d[i * 4 + k] = v[s.owner![i] * 4 + k];
      gl.bindBuffer(gl.ARRAY_BUFFER, s.cellBuf!);
      gl.bufferData(gl.ARRAY_BUFFER, d, gl.DYNAMIC_DRAW);
    } else {
      const t = this.texture("field", 0, three), [nx, ny, nz] = [w.n[0], w.n[1] ?? 1, w.n[2] ?? 1];
      const f = this.smooth ? gl.LINEAR : gl.NEAREST;
      gl.texParameteri(t, gl.TEXTURE_MIN_FILTER, f);
      gl.texParameteri(t, gl.TEXTURE_MAG_FILTER, f);
      if (three) gl.texImage3D(t, 0, gl.RGBA16F, nx, ny, nz, 0, gl.RGBA, gl.FLOAT, v);
      else gl.texImage2D(t, 0, gl.RGBA16F, nx, ny, 0, gl.RGBA, gl.FLOAT, v);
    }
    if (w.dims === 1 && n > 3) {
      // One dimension leaves room to draw the values as a curve as well.
      const [sx, sy] = this.size, y = (i: number) => sy * (0.08 + 0.84 * Math.min(1, Math.max(0, v[i * 4]))), out: number[] = [];
      for (let i = 0; i + 1 < n; i++) out.push(((i + 0.5) / n) * sx, y(i), 0.004, ((i + 1.5) / n) * sx, y(i + 1), 0.004, 0.06, 0.2, 0.23, 1);
      this.fill(this.tracer!, out, 10);
    }
    const p = new Uint8Array(4 * 1024);
    look.layers.slice(0, 4).forEach((l, k) => p.set(l.palette, k * 1024));
    const t = this.texture("palettes", 2, false);
    gl.texParameteri(t, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(t, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.texImage2D(t, 0, gl.RGBA8, 256, 4, 0, gl.RGBA, gl.UNSIGNED_BYTE, p);
    if (look.influence || before) this.marks();
    this.dirty = true;
  }

  // ---- tracers ------------------------------------------------------------------------------

  private sow(i: number) {
    const p = this.particles, o = i * 16, w = this.world!;
    for (let tries = 0; tries < 8; tries++) {
      for (let d = 0; d < 3; d++) p[o + d] = d < w.dims ? Math.random() * w.size[d] : 0;
      if (!this.wall[this.cellAt([p[o], p[o + 1], p[o + 2]])]) break;
    }
    for (let k = 1; k < 5; k++) p.copyWithin(o + k * 3, o, o + 3);
    p[o + 15] = Math.random() * 2.5;
  }
  private cellAt(q: V3): number {
    const w = this.world!, c = (d: number) => Math.max(0, Math.min((w.n[d] ?? 1) - 1, Math.floor(q[d] / w.h)));
    return c(0) + w.n[0] * ((w.dims > 1 ? c(1) : 0) + (w.n[1] ?? 1) * (w.dims > 2 ? c(2) : 0));
  }
  private drift(dt: number) {
    const w = this.world!, flow = this.look!.flow!, n = w.count, p = this.particles;
    if (!(this.look!.fastest > 0)) return;
    const gain = Math.max(...w.size) / this.look!.fastest / 4;
    const out: number[] = [];
    for (let i = 0; i < p.length / 16; i++) {
      const o = i * 16;
      p[o + 15] -= dt;
      const c = this.cellAt([p[o], p[o + 1], p[o + 2]]);
      let gone = p[o + 15] < 0 || !!this.wall[c], v = 0;
      p.copyWithin(o + 3, o, o + 12);
      for (let d = 0; d < w.dims; d++) {
        const u = flow[c + d * n];
        v += u * u;
        p[o + d] += u * gain * dt;
        gone ||= p[o + d] < 0 || p[o + d] > w.size[d];
      }
      if (gone) { this.sow(i); continue; }
      const strength = Math.min(1, Math.sqrt(v) / this.look!.fastest * 2.2) * Math.min(1, p[o + 15] * 2) * 0.9;
      if (strength < 0.04) continue;
      const lift = w.dims < 3 ? 0.006 : 0, s = this.scale;
      for (let k = 0; k < 4; k++) {
        const a = o + k * 3;
        out.push(p[a] * s, p[a + 1] * s, p[a + 2] * s + lift, p[a + 3] * s, p[a + 4] * s, p[a + 5] * s + lift, 1, 1, 1, strength * (1 - k / 4));
      }
    }
    this.fill(this.tracer!, out, 10);
  }

  // ---- drawing ------------------------------------------------------------------------------

  private aim() {
    const c = this.canvas, dpr = Math.min(2, devicePixelRatio || 1);
    const [w, h] = [Math.max(1, Math.round(c.clientWidth * dpr)), Math.max(1, Math.round(c.clientHeight * dpr))];
    if (c.width !== w || c.height !== h) [c.width, c.height] = [w, h];
    const [sx, sy, sz] = this.size, mid: V3 = [sx / 2, sy / 2, sz / 2];
    const dir: V3 = [Math.sin(this.yaw) * Math.cos(this.pitch), -Math.cos(this.yaw) * Math.cos(this.pitch), Math.sin(this.pitch)];
    const f = 1 / Math.tan(0.24), asp = w / h;
    let [ox, oy] = [0, 0];
    const build = (dist: number) => {
      const eye: V3 = [mid[0] + dir[0] * dist, mid[1] + dir[1] * dist, mid[2] + dir[2] * dist];
      const z = dir, x = unit(cross(Math.abs(dir[2]) > 0.9995 ? [Math.sin(-this.yaw), Math.cos(this.yaw), 0] : [0, 0, 1], z)), y = cross(z, x);
      const v = new Float32Array([x[0], y[0], z[0], 0, x[1], y[1], z[1], 0, x[2], y[2], z[2], 0, -dot(x, eye), -dot(y, eye), -dot(z, eye), 1]);
      const [n, r] = [0.1, 30];
      return { eye, view: mul(new Float32Array([f / asp, 0, 0, 0, 0, f, 0, 0, ox, oy, (n + r) / (n - r), -1, 0, 0, (2 * n * r) / (n - r), 0]), v) };
    };
    // Far enough back that every corner fits, and shifted so that they sit in the middle.
    // The top of the stage is kept free for the scale and the buttons.
    let dist = 3;
    const pad = 0.03, top = Math.max(sz, 0.085), room = [0.93, Math.max(0.5, 0.95 - 44 / Math.max(120, c.clientHeight))], down = (0.95 - room[1]);
    for (let k = 0; k < 16; k++) {
      const m = build(dist).view, lo = [1e9, 1e9], hi = [-1e9, -1e9];
      for (let i = 0; i < 8; i++) {
        const p = [i & 1 ? sx + pad : -pad, i & 2 ? sy + pad : -pad, i & 4 ? top : -0.03];
        const q = [0, 1, 3].map((r) => m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r]);
        for (const d of [0, 1]) [lo[d], hi[d]] = [Math.min(lo[d], q[d] / q[2]), Math.max(hi[d], q[d] / q[2])];
      }
      const worst = Math.max((hi[0] - lo[0]) / 2 / room[0], (hi[1] - lo[1]) / 2 / room[1]);
      ox += (hi[0] + lo[0]) / 2;
      oy += (hi[1] + lo[1]) / 2 + down;
      dist *= worst;
      if (Math.abs(worst - 1) < 1e-3 && k > 2) break;
    }
    const b = build(dist / this.zoom);
    this.view = b.view;
    this.eye = b.eye;
    this.inverse = invert(b.view);
  }

  private use(name: string) {
    const p = this.programs[name];
    this.gl.useProgram(p);
    return (u: string) => {
      const m = this.places.get(p)!;
      if (!m.has(u)) m.set(u, this.gl.getUniformLocation(p, u));
      return m.get(u)!;
    };
  }

  private bounds(): [V3, V3] {
    const lo: V3 = [0, 0, 0], hi: V3 = [...this.size];
    const { axis, at } = this.cut;
    if (at > 0) {
      // Cut from whichever side faces the camera.
      if (this.eye[axis] > this.size[axis] / 2) hi[axis] = this.size[axis] * (1 - at);
      else lo[axis] = this.size[axis] * at;
    }
    return [lo, hi];
  }

  draw() {
    const gl = this.gl, w = this.world;
    this.dirty = false;
    this.aim();
    gl.viewport(0, 0, this.canvas.width, this.canvas.height);
    gl.clearColor(0.93, 0.945, 0.945, 1);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    if (!w) return;
    const three = w.dims === 3, look = this.look;
    gl.polygonOffset(1, 1);
    if (three) this.shell();
    if (look) {
      const u = this.use(three ? "volume" : "surface");
      gl.uniformMatrix4fv(u("view"), false, this.view);
      gl.uniform1i(u("layers"), Math.min(4, look.layers.length));
      gl.uniform4f(u("bg"), 0.86, 0.9, 0.9, 1);
      gl.uniform1i(u("field"), 0);
      gl.uniform1i(u("palettes"), 2);
      gl.uniform1i(u("fading"), look.influence ? 1 : 0);
      this.texture("palettes", 2, false);
      if (three) {
        const [lo, hi] = this.bounds();
        gl.uniform1i(u("solid"), 1);
        gl.uniformMatrix4fv(u("inverse"), false, this.inverse);
        gl.uniform3fv(u("size"), this.size);
        gl.uniform3fv(u("lo"), lo);
        gl.uniform3fv(u("hi"), hi);
        gl.uniform4fv(u("still"), this.still);
        gl.uniform2f(u("screen"), this.canvas.width, this.canvas.height);
        this.texture("marks", 1, true);
        this.texture("field", 0, true);
      } else {
        gl.uniform1i(u("marks"), 1);
        gl.uniform1i(u("smoothly"), this.smooth ? 1 : 0);
        gl.uniform1f(u("relief"), look.layers[0].waves ? 9 : 0);
        gl.uniform1i(u("irregular"), w.cells ? 1 : 0);
        if (!w.cells) {
          this.texture("marks", 1, false);
          this.texture("field", 0, false);
        }
      }
      gl.bindVertexArray(this.surface!.vao);
      if (three) {
        gl.depthMask(false);
        gl.depthFunc(gl.ALWAYS);
      }
      gl.drawArrays(gl.TRIANGLES, 0, this.surface!.n);
      gl.depthMask(true);
      gl.depthFunc(gl.LEQUAL);
    }
    if (!three) this.solid();
    const l = this.use("line");
    gl.uniformMatrix4fv(l("view"), false, this.view);
    gl.uniform2f(l("screen"), this.canvas.width / 2, this.canvas.height / 2);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    gl.depthMask(false);
    const dpr = this.canvas.width / Math.max(1, this.canvas.clientWidth);
    for (const [b, width] of [[this.lines!, 0.8], [this.tracer!, 0.75]] as const) {
      if (!b.n || (b === this.tracer && !look?.flow && w.dims > 1)) continue;
      gl.uniform1f(l("width"), (b === this.tracer && w.dims === 1 ? 1.3 : width) * dpr);
      gl.bindVertexArray(b.vao);
      gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, b.n);
    }
    gl.depthMask(true);
    gl.disable(gl.BLEND);
    if (three) this.edges();
    gl.bindVertexArray(null);
    this.onDraw();
  }

  private solid() {
    const u = this.use("solid");
    this.gl.uniformMatrix4fv(u("view"), false, this.view);
    this.gl.bindVertexArray(this.solids!.vao);
    this.gl.drawArrays(this.gl.TRIANGLES, 0, this.solids!.n);
  }

  /** The far walls of a room, seen from inside; near ones are left out so you can look in. */
  private shell() {
    const [sx, sy, sz] = this.size, t = 0.03, e = this.eye;
    this.bodies = [];
    this.box([-t, -t, -t], [sx + t, sy + t, 0]);
    if (e[0] < sx) this.box([sx, -t, 0], [sx + t, sy + t, sz]); 
    if (e[0] > 0) this.box([-t, -t, 0], [0, sy + t, sz]);
    if (e[1] < sy) this.box([-t, sy, 0], [sx + t, sy + t, sz]);
    if (e[1] > 0 && e[1] >= sy) this.box([-t, -t, 0], [sx + t, 0, sz]);
    this.fill(this.solids!, this.bodies, 6);
    this.gl.depthMask(true);
    this.gl.depthFunc(this.gl.LEQUAL);
    this.solid();
  }
  private edges() {
    const [sx, sy, sz] = this.size, gl = this.gl;
    const c = (i: number): V3 => [i & 1 ? sx : 0, i & 2 ? sy : 0, i & 4 ? sz : 0], out: number[] = [];
    for (const [i, j] of [[0, 1], [1, 3], [3, 2], [2, 0], [4, 5], [5, 7], [7, 6], [6, 4], [0, 4], [1, 5], [2, 6], [3, 7]]) out.push(...c(i), ...c(j), 0.93, 0.945, 0.945, 1);
    const l = this.use("line");
    gl.uniform1f(l("width"), 2.2 * (this.canvas.width / Math.max(1, this.canvas.clientWidth)));
    const keep = this.lines!.n;
    this.fill(this.lines!, out, 10);
    gl.bindVertexArray(this.lines!.vao);
    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, 12);
    this.fill(this.lines!, this.segments, 10);
    this.lines!.n = keep;
  }

  // ---- looking around ----------------------------------------------------------------------------

  /** Where a point of the world is on the page, relative to the canvas. */
  project(p: number[], lift = 0): [number, number] {
    const s = this.scale, q = [p[0] * s, (p[1] ?? this.size[1] / 2 / s) * s, (p[2] ?? 0) * s + lift], m = this.view;
    const r = [0, 1, 3].map((k) => m[k] * q[0] + m[4 + k] * q[1] + m[8 + k] * q[2] + m[12 + k]);
    return [((r[0] / r[2] + 1) / 2) * this.canvas.clientWidth, ((1 - r[1] / r[2]) / 2) * this.canvas.clientHeight];
  }

  /** What is under a point of the page. */
  pick(x: number, y: number): Spot | null {
    const w = this.world;
    if (!w) return null;
    const s = [(x / this.canvas.clientWidth) * 2 - 1, 1 - (y / this.canvas.clientHeight) * 2];
    const at = (z: number): V3 => {
      const m = this.inverse, v = [s[0], s[1], z, 1], r = [0, 1, 2, 3].map((k) => m[k] * v[0] + m[4 + k] * v[1] + m[8 + k] * v[2] + m[12 + k]);
      return [r[0] / r[3], r[1] / r[3], r[2] / r[3]];
    };
    const a = at(-1), d = unit(sub(at(1), a));
    let q: V3;
    if (w.dims < 3) {
      const t = -a[2] / d[2];
      q = [a[0] + d[0] * t, a[1] + d[1] * t, 0];
      if (q[0] < 0 || q[1] < 0 || q[0] >= this.size[0] || q[1] >= this.size[1]) return null;
    } else {
      const [lo, hi] = this.bounds();
      let [n, f] = [-1e9, 1e9];
      for (let k = 0; k < 3; k++) {
        const [t0, t1] = [(lo[k] - a[k]) / d[k], (hi[k] - a[k]) / d[k]];
        n = Math.max(n, Math.min(t0, t1));
        f = Math.min(f, Math.max(t0, t1));
      }
      if (n >= f) return null;
      const t = this.cut.at > 0 ? n + 1e-4 : f - 1e-4;
      q = [a[0] + d[0] * t, a[1] + d[1] * t, a[2] + d[2] * t];
    }
    const real = q.map((v) => v / this.scale) as V3;
    if (w.cells) {
      const i = w.cells.findIndex((poly) => {
        let hit = false;
        for (let a = 0, b = poly.length - 1; a < poly.length; b = a++) {
          const [p, r] = [poly[a], poly[b]];
          if (p[1] > real[1] !== r[1] > real[1] && real[0] < ((r[0] - p[0]) * (real[1] - p[1])) / (r[1] - p[1]) + p[0]) hit = !hit;
        }
        return hit;
      });
      return i < 0 ? null : { cell: i, at: real };
    }
    return { cell: this.cellAt(real), at: real };
  }

  private control() {
    const c = this.canvas, down = new Map<number, [number, number]>();
    let moved = 0, spread = 0;
    c.addEventListener("pointerdown", (e) => {
      c.setPointerCapture(e.pointerId);
      down.set(e.pointerId, [e.offsetX, e.offsetY]);
      if (down.size === 1) moved = 0;
      spread = 0;
    });
    c.addEventListener("pointermove", (e) => {
      const was = down.get(e.pointerId);
      if (!was) { this.onHover(this.pick(e.offsetX, e.offsetY)); return; }
      const [dx, dy] = [e.offsetX - was[0], e.offsetY - was[1]];
      moved += Math.abs(dx) + Math.abs(dy);
      down.set(e.pointerId, [e.offsetX, e.offsetY]);
      if (down.size === 2) {
        const [a, b] = [...down.values()], d = Math.hypot(a[0] - b[0], a[1] - b[1]);
        if (spread) this.zoom = Math.min(8, Math.max(0.5, this.zoom * (d / spread)));
        spread = d;
      } else if (moved > 4) {
        this.yaw -= dx * 0.006;
        this.pitch = Math.min(Math.PI / 2, Math.max(0.08, this.pitch + dy * 0.006));
      }
      this.dirty = true;
    });
    const up = (e: PointerEvent) => {
      const had = down.delete(e.pointerId);
      if (had && moved <= 4 && e.type === "pointerup") this.onPick(this.pick(e.offsetX, e.offsetY));
    };
    c.addEventListener("pointerup", up);
    c.addEventListener("pointercancel", up);
    c.addEventListener("pointerleave", () => this.onHover(null));
    c.addEventListener("wheel", (e) => {
      if (!e.ctrlKey && !e.metaKey && document.activeElement !== c) return;
      e.preventDefault();
      this.zoom = Math.min(8, Math.max(0.5, this.zoom * Math.exp(-e.deltaY * 0.0015)));
      this.dirty = true;
    }, { passive: false });
    c.addEventListener("keydown", (e) => {
      const k: Record<string, () => void> = {
        ArrowLeft: () => (this.yaw += 0.1), ArrowRight: () => (this.yaw -= 0.1),
        ArrowUp: () => (this.pitch = Math.min(Math.PI / 2, this.pitch + 0.1)), ArrowDown: () => (this.pitch = Math.max(0.08, this.pitch - 0.1)),
        "+": () => (this.zoom = Math.min(8, this.zoom * 1.15)), "-": () => (this.zoom = Math.max(0.5, this.zoom / 1.15)),
      };
      if (k[e.key]) { e.preventDefault(); k[e.key](); this.dirty = true; }
    });
  }

  get flat() { return this.pitch > Math.PI / 2 - 0.01 && Math.abs(this.yaw) < 0.01; }
  turn(flat: boolean) {
    const to = flat ? [0, Math.PI / 2] : this.world?.dims === 3 ? [-0.42, 0.5] : [-0.22, 0.98];
    const from = [this.yaw, this.pitch, this.zoom], t0 = performance.now(), long = this.calm ? 1 : 420;
    const go = (t: number) => {
      const k = Math.min(1, Math.max(0, (t - t0) / long)), s = 1 - (1 - k) ** 3;
      this.yaw = from[0] + (to[0] - from[0]) * s;
      this.pitch = from[1] + (to[1] - from[1]) * s;
      this.zoom = from[2] + (1 - from[2]) * s;
      this.dirty = true;
      if (k < 1) requestAnimationFrame(go);
    };
    requestAnimationFrame(go);
  }
  setSmooth(on: boolean) { this.smooth = on; if (this.look) this.show(this.look); }
  setCut(axis: number, at: number) { this.cut = { axis, at }; this.dirty = true; }

  picture(): Promise<Blob> {
    this.draw();
    return new Promise((ok, no) => this.canvas.toBlob((b) => (b ? ok(b) : no(new Error("no picture"))), "image/png"));
  }
}
