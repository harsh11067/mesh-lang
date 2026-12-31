// The world viewer. Every world is drawn as a white architectural model, cut open so that
// you can see what is going on inside it.

import type { Region, Shape, World } from "./engine.ts";
import { CORNER, make, type Model, type Part } from "./model.ts";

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

/** How far the highest value rises, and how high walls stand, when the longest side is 1. */
const LIFT = 0.13, HIGH = 0.15, BASE = -0.045;
const SUN = `const vec3 SUN = vec3(-0.5402, 0.4322, 0.7220);`;
// Values are heights: the surface is a model of the numbers, not only a picture of them.
const HEIGHT = `
uniform highp sampler2D field, marks; uniform float lift, raise; uniform highp int top; uniform vec2 plan;
float level(vec2 p) {
  float z = lift > 0.0 ? lift * clamp(textureLod(field, p, 0.0)[top], 0.0, 1.0) : 0.0;
  if (raise > 0.0) { vec4 m = textureLod(marks, p, 0.0); z += raise * max(m.r - m.b, 0.0); }
  return z;
}`;
// How much sun gets past the things that stand around.
const SHADOW = `
uniform highp sampler2DShadow dusk; uniform float shady;
float shadow(vec4 l, float wide) {
  vec3 q = l.xyz * 0.5 + 0.5;
  if (shady <= 0.0 || any(lessThan(q, vec3(0.0))) || any(greaterThan(q, vec3(1.0)))) return 1.0;
  float turn = fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453) * 6.2832, s = 0.0;
  for (int i = 0; i < 14; i++) {
    float a = float(i) * 2.399963 + turn, r = sqrt((float(i) + 0.5) / 14.0) * wide;
    s += texture(dusk, vec3(q.xy + vec2(cos(a), sin(a)) * r, q.z - 0.0022 - wide * 0.25));
  }
  return 1.0 - shady * (1.0 - s / 14.0);
}`;
const SURFACE_VS = `#version 300 es
in vec3 pos; in vec2 uv; in vec3 normal; in float id;
uniform mat4 view, light; uniform bool irregular; uniform float base, bend; ${HEIGHT}
out vec4 lit; out vec2 at; out vec4 here; out vec4 told; out vec3 face; out float z; out float peak;
void main() {
  at = uv; face = normal; here = told = vec4(0.0);
  peak = irregular ? 0.0 : level(uv);
  if (irregular) {
    ivec2 c = ivec2(int(id) % 1024, int(id) / 1024);
    here = texelFetch(field, c, 0); told = texelFetch(marks, c, 0);
    peak = lift * clamp(here[top], 0.0, 1.0) + raise * max(told.r - told.b, 0.0);
  }
  z = pos.z < 0.0 ? base : peak;
  float across = 2.0 * uv.x - 1.0;
  vec4 p = vec4(pos.xy, z + bend * sqrt(max(0.0, 1.0 - across * across)), 1.0);
  lit = light * p;
  gl_Position = view * p;
}`;
const VOLUME_VS = `#version 300 es
in vec3 pos; uniform mat4 view; void main() { gl_Position = view * vec4(pos, 1.0); }`;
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
in vec2 at; in vec4 here; in vec4 told; in vec3 face; in float z; in float peak; out vec4 o;
uniform bool irregular, fading, bare; uniform float gloss, high, base, bend; uniform vec2 bands; in vec4 lit; uniform bool made;
${HEIGHT}
${COLOUR}
${SHADOW}
${SUN}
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
// The surface with the walls on it, as the sun sees it.
float roof(vec2 p) { return max(level(p), textureLod(marks, p, 0.0).b > 0.5 ? high : 0.0); }
void main() {
  vec4 v = irregular ? here : (smoothly ? between(at) : texture(field, at));
  vec4 m = irregular ? told : texture(marks, at);
  vec3 c = paint(v);
  if (fading) c = mix(vec3(0.955, 0.965, 0.965), c, smoothstep(0.02, 0.62, m.g));
  float f = v[top] * bands.y + bands.x, wide = fwidth(f);
  if (dot(face, face) > 0.5) {
    // A side of the block, cut straight through.
    if (m.b > 0.5) {
      o = vec4(vec3(0.985, 0.995, 1.0) * (0.80 + 0.17 * clamp(dot(face, SUN) / SUN.z, 0.0, 1.15) + 0.05 * max(-face.y, 0.0)), 1.0);
      return;
    }
    float deep = clamp((z - base) / max(peak - base, 1e-4), 0.0, 1.0);
    float lit = 0.80 + 0.16 * dot(face, SUN) + 0.05 * abs(face.y);
    if (!made) c = mix(vec3(0.93, 0.945, 0.945), c, smoothstep(0.0, 0.5, deep + (irregular ? 0.35 : 0.0)));
    o = vec4(c * lit * mix(0.86, 1.0, deep), 1.0);
    return;
  }
  vec3 n = vec3(0.0, 0.0, 1.0);
  float shade = 1.0, open = 1.0;
  if (!irregular) {
    vec2 e = 1.0 / vec2(textureSize(field, 0));
    vec2 g = vec2(level(at + vec2(e.x, 0)) - level(at - vec2(e.x, 0)), level(at + vec2(0, e.y)) - level(at - vec2(0, e.y))) / (2.0 * e * plan);
    n = normalize(vec3(-g, 1.0));
    vec2 way = SUN.xy / SUN.z / plan;
    float jit = fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453), all = max(high, lift);
    for (int i = 0; i < 20; i++) {
      float up = (float(i) + jit) / 20.0; up = up * up * all;
      vec2 q = at + way * up;
      if (q.x < 0.0 || q.y < 0.0 || q.x > 1.0 || q.y > 1.0) break;
      shade = min(shade, 1.0 - clamp((roof(q) - z - up - 0.001) / (0.02 + 0.35 * up), 0.0, 1.0));
    }
    // Hollows and the feet of walls see less of the sky.
    float less = 0.0;
    for (int i = 0; i < 12; i++) {
      float a = (float(i) + jit) * 2.399963, far = 0.012 + 0.05 * float(i) / 12.0;
      vec2 q = at + vec2(cos(a), sin(a)) * far / plan;
      if (q == clamp(q, 0.0, 1.0)) less += clamp((roof(q) - z) / far, 0.0, 1.0);
    }
    open = 1.0 - 0.5 * less / 12.0;
  }
  shade = min(shade, shadow(lit, 0.004));
  // Seen flat from above, shadows would only hide values.
  if (bare) shade = open = 1.0;
  // Flat ground in the sun has exactly the colour of the scale.
  float sun = clamp(dot(n, SUN) / SUN.z, 0.0, 1.32) * shade;
  c *= open * (0.56 + 0.44 * sun);
  if (bend != 0.0) { float across = 2.0 * at.x - 1.0; c *= 0.70 + 0.30 * sqrt(max(0.0, 1.0 - across * across)); }
  if (gloss > 0.0) c += gloss * pow(max(dot(n, normalize(SUN + vec3(0.12, -0.72, 0.8))), 0.0), 50.0) * shade * min(1.0, length(n.xy) * 5.0);
  if (bands.y > 0.0 && !irregular && !fading) {
    float line = 1.0 - smoothstep(0.7, 1.5, abs(fract(f + 0.5) - 0.5) / max(wide, 1e-5));
    c *= 1.0 - 0.2 * line * smoothstep(0.002, 0.008, wide) * (1.0 - smoothstep(0.2, 0.45, wide)) * smoothstep(0.45, 0.7, n.z);
  }
  if (m.r > 0.5 && raise <= 0.0) {
    float s = fract((gl_FragCoord.x + gl_FragCoord.y) / 9.0);
    c = mix(c, vec3(1.0), smoothstep(0.62, 0.68, s) * 0.3);
  }
  if (!irregular) {
    // A crisp edge around what a design has placed.
    vec2 w = 1.1 * fwidth(at);
    float round = texture(marks, at + vec2(w.x, 0)).r + texture(marks, at - vec2(w.x, 0)).r + texture(marks, at + vec2(0, w.y)).r + texture(marks, at - vec2(0, w.y)).r;
    if (round > 0.5 && round < 3.5) c = mix(c, vec3(0.063, 0.204, 0.227), 0.8);
  }
  o = vec4(c, 1.0);
}`;
const SOLID_VS = `#version 300 es
in vec3 pos; in vec3 normal; uniform mat4 view; out vec3 n; out float z;
void main() { n = normal; z = pos.z; gl_Position = view * vec4(pos, 1.0); }`;
const SOLID_FS = `#version 300 es
precision highp float; in vec3 n; in float z; out vec4 o; ${SUN}
void main() {
  float sun = clamp(dot(n, SUN) / SUN.z, 0.0, 1.15);
  float foot = n.z > 0.5 ? 1.0 : mix(0.9, 1.0, smoothstep(0.0, 0.06, z));
  o = vec4(vec3(0.985, 0.995, 1.0) * (n.z > 0.5 ? 1.0 : 0.80 + 0.17 * sun + 0.05 * max(-n.y, 0.0)) * foot, 1.0);
}`;
// The table the model stands on, with the shadow it throws.
const GROUND_VS = `#version 300 es
in vec3 pos; uniform mat4 view, light; uniform float base; out vec2 p; out vec4 lit;
void main() { p = pos.xy; lit = light * vec4(pos.xy, base, 1.0); gl_Position = view * vec4(pos.xy, base, 1.0); }`;
const GROUND_FS = `#version 300 es
precision highp float; in vec2 p; out vec4 o; uniform vec2 plan; uniform float tall; uniform vec3 bg; uniform bool made; in vec4 lit; ${SUN}
${SHADOW}
float away(vec2 q) { vec2 d = abs(q - plan * 0.5) - plan * 0.5; return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0); }
void main() {
  if (made) {
    float d = 0.5 * (1.0 - shadow(lit, 0.012)) + 0.5 * (1.0 - shadow(lit, 0.045));
    o = vec4(bg * (1.0 - 0.24 * d), 1.0);
    return;
  }
  float s = 0.0;
  for (int i = 0; i < 12; i++) {
    float up = (float(i) + 0.5) / 12.0 * tall;
    s = max(s, (1.0 - smoothstep(-0.01 - 0.12 * up, 0.012 + 0.3 * up, away(p + SUN.xy / SUN.z * up))) * (1.0 - 0.45 * up / tall));
  }
  float touch = exp(-max(away(p), 0.0) * 22.0);
  o = vec4(bg * (1.0 - 0.17 * s - 0.13 * touch * (1.0 - 0.5 * s)), 1.0);
}`;
// What a world is a model of: made of plain stuff, or wearing the world's own colours.
const THING_VS = `#version 300 es
in vec3 pos; in vec3 normal; in vec4 ink; in vec3 spot;
uniform mat4 view, light; uniform bool irregular; ${HEIGHT}
out vec3 n; out vec3 p; out vec4 c; out vec2 at; out vec4 here; out vec4 lit;
void main() {
  p = pos; n = normal; c = ink; at = spot.xy; here = vec4(0.0);
  if (irregular) here = texelFetch(field, ivec2(int(spot.x) % 1024, int(spot.x) / 1024), 0);
  if (spot.z > 1.5) {
    // As tall as the first quantity there.
    float s = mix(0.14, 1.0, clamp(textureLod(field, spot.xy, 0.0).x, 0.0, 1.0));
    vec2 o = spot.xy * plan;
    p = vec3(o + (pos.xy - o) * mix(0.5, 1.0, s), pos.z * s);
  } else if (spot.z > 0.5) p.z += lift * clamp(textureLod(field, spot.xy, 0.0)[top], 0.0, 1.0);
  lit = light * vec4(p, 1.0);
  gl_Position = view * vec4(p, 1.0);
}`;
const THING_FS = `#version 300 es
precision highp float; precision highp sampler2D;
in vec3 n; in vec3 p; in vec4 c; in vec2 at; in vec4 here; in vec4 lit; out vec4 o;
uniform sampler2D field; uniform vec3 sun, eye; uniform bool irregular, tiles, glass;
${COLOUR}
${SHADOW}
void main() {
  vec3 m = normalize(n), to = normalize(eye - p);
  if (dot(m, to) < 0.0) m = -m;
  if (glass) {
    float edge = pow(1.0 - abs(dot(m, to)), 3.0), shine = pow(max(dot(reflect(-to, m), sun), 0.0), 40.0);
    float a = 0.07 + 0.42 * edge + 0.55 * shine;
    o = vec4(mix(c.rgb, vec3(1.0), min(1.0, shine + 0.3)) * a, a);
    return;
  }
  vec3 b = c.rgb;
  if (c.a > 0.0) b = mix(b, paint(irregular ? here : texture(field, tiles ? fract(at) : at)), c.a);
  float key = max(dot(m, sun), 0.0) / max(sun.z, 0.4), s = key > 0.0 ? shadow(lit, 0.004) : 1.0;
  o = vec4(b * (0.70 + 0.07 * m.z + 0.03 * m.x + 0.25 * min(key, 1.2) * s), 1.0);
}`;
const NOTHING_FS = `#version 300 es
precision mediump float; void main() {}`;
// Lines keep the same width on screen whatever the camera does.
const LINE_VS = `#version 300 es
in vec2 corner; in vec3 a; in vec3 b; in vec4 ink;
uniform mat4 view; uniform vec2 screen; uniform float width, over; out vec4 c; ${HEIGHT}
void main() {
  vec4 p = view * vec4(a + vec3(0.0, 0.0, over + level(a.xy / plan)), 1.0), q = view * vec4(b + vec3(0.0, 0.0, over + level(b.xy / plan)), 1.0);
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
out vec4 o;
uniform sampler3D field; uniform sampler3D solid; uniform mat4 inverse; uniform mat4 view; uniform vec3 size; uniform vec4 still;
uniform vec3 lo, hi; uniform vec2 screen; uniform bool fading;
${COLOUR}
${SUN}
float away(vec3 p) { return abs(texture(field, p).x - still.x) * 1.35; }
void main() {
  vec2 s = gl_FragCoord.xy / screen * 2.0 - 1.0;
  vec4 a = inverse * vec4(s, -1.0, 1.0), b = inverse * vec4(s, 1.0, 1.0);
  vec3 from = a.xyz / a.w, dir = normalize(b.xyz / b.w - from);
  vec3 t0 = (lo - from) / dir, t1 = (hi - from) / dir;
  vec3 near3 = min(t0, t1), far3 = max(t0, t1);
  float n = max(max(near3.x, near3.y), near3.z), f = min(min(far3.x, far3.y), far3.z);
  if (n >= f) discard;
  vec3 col = vec3(0.0); float left = 1.0;
  const int STEPS = 96;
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
  bool was = false; vec3 p, before = vec3(0.0); float last = -1.0;
  for (int i = 0; i < STEPS; i++) {
    p = (from + dir * (n + (float(i) + jit) * dt)) / size;
    vec4 mark = texture(solid, p);
    if (mark.r > 0.5) {
      last = -1.0;
      if (!was) { vec3 q = abs(fract(p * vec3(textureSize(solid, 0))) - 0.5); float g = q.z > max(q.x, q.y) ? 0.98 : (q.x > q.y ? 0.86 : 0.92); col += left * 0.72 * vec3(g); left *= 0.28; }
      was = true;
      continue;
    }
    was = false;
    vec4 v = texture(field, p);
    float far = abs(v.x - still.x) * 1.35;
    // Shells of equal value, lit like glass, so that the shape of what is warm can be seen.
    float band = clamp(floor((far - 0.16) / 0.17), -1.0, 3.0), prior = clamp(floor((last - 0.16) / 0.17), -1.0, 3.0);
    if (!fading && last >= 0.0 && band != prior) {
      float k = max(band, prior), at = 0.16 + 0.17 * k;
      vec3 q = mix(before, p, (at - last) / (far - last)), e = 1.2 / vec3(textureSize(field, 0));
      vec3 g = vec3(away(q + vec3(e.x, 0, 0)) - away(q - vec3(e.x, 0, 0)), away(q + vec3(0, e.y, 0)) - away(q - vec3(0, e.y, 0)), away(q + vec3(0, 0, e.z)) - away(q - vec3(0, 0, e.z))) / size;
      vec3 n = length(g) > 1e-6 ? -normalize(g) : -dir;
      if (dot(n, dir) > 0.0) n = -n;
      float edge = 1.0 - abs(dot(n, dir)), sun = max(dot(n, SUN), 0.0);
      float a = 0.13 + 0.05 * k + 0.42 * edge * edge * edge;
      vec3 lit = paint(texture(field, q)) * (0.66 + 0.46 * sun) + 0.35 * pow(max(dot(reflect(dir, n), SUN), 0.0), 24.0);
      col += left * a * lit; left *= 1.0 - a;
    }
    last = far; before = p;
    float d = fading ? smoothstep(0.03, 0.5, mark.g) * 9.0 : smoothstep(0.12, 0.8, far) * 3.2;
    float k = 1.0 - exp(-d * dt);
    col += left * k * paint(v); left *= 1.0 - k;
    if (left < 0.02) break;
  }
  vec3 x = (from + dir * (f - 1e-4)) / size;
  vec3 wall = paint(texture(field, x));
  if (fading) wall = mix(vec3(0.955, 0.965, 0.965), wall, smoothstep(0.03, 0.5, texture(solid, x).g));
  vec3 face = vec3(far3.x <= f + 1e-5, far3.y <= f + 1e-5, far3.z <= f + 1e-5);
  // Corners are darker, as in any room.
  vec3 rim = min(x, 1.0 - x) * size;
  float corner = 1.0;
  if (face.x < 0.5) corner *= 1.0 - 0.16 * exp(-rim.x * 26.0);
  if (face.y < 0.5) corner *= 1.0 - 0.16 * exp(-rim.y * 26.0);
  if (face.z < 0.5) corner *= 1.0 - 0.16 * exp(-rim.z * 26.0);
  wall *= corner * (face.z > 0.5 ? 1.0 : (face.x > 0.5 ? 0.93 : 0.97));
  if (texture(solid, x).r > 0.5) wall = vec3(0.93);
  o = vec4(col + left * wall, 1.0);
}`;

export type Layer = { values: Float32Array; lo: number; hi: number; palette: Uint8Array; waves?: boolean; /** Never changes, so it is no use as a height. */ even?: boolean };
export type Spot = { cell: number; at: V3 };
export type Look = { layers: Layer[]; flow: Float32Array | null; fastest: number; influence: Float32Array | null };

/** How many steps back a tracer's tail goes, and how many numbers that takes. */
const TAIL = 9, SPAN = (TAIL + 1) * 3 + 1;
const INK: [number, number, number, number] = [1, 1, 1, 0.95];

export class Stage {
  private gl: WebGL2RenderingContext;
  private programs: Record<string, WebGLProgram> = {};
  private places = new Map<WebGLProgram, Map<string, WebGLUniformLocation | null>>();
  private world: World | null = null;
  private size: V3 = [1, 1, 1];
  private scale = 1;
  private tex: Record<string, WebGLTexture> = {};
  private surface: { vao: WebGLVertexArrayObject; n: number; bufs: WebGLBuffer[] } | null = null;
  private table!: { vao: WebGLVertexArrayObject; buf: WebGLBuffer; n: number };
  /** The quantity that sets the heights, from 0 to 1 in each cell, and where its contours are. */
  private tall = new Float32Array();
  private top = 0;
  private bands: [number, number] = [0, 0];
  /** How far the landscape has risen: 0 is a plain picture. */
  private risen = 0;
  private relief = true;
  /** What the world is a model of, whether to draw it as that, and its light. */
  private model: Model | null = null;
  private kind: string | null = null;
  private mode: "model" | "land" | "flat" = "model";
  private built = "";
  private things: { vao: WebGLVertexArrayObject; buf: WebGLBuffer; n: number } | null = null;
  private panes: { vao: WebGLVertexArrayObject; buf: WebGLBuffer; n: number } | null = null;
  private dusk: { tex: WebGLTexture; frame: WebGLFramebuffer; stale: boolean } | null = null;
  private light: M4 = new Float32Array(16);
  private camera: M4 = new Float32Array(16);
  private seen: V3 = [0, -1, 0];
  private sheetN = 0;
  private orbit = false;
  /** How far placed material has grown out of the ground, and how high it stands. */
  private grown = 0;
  /** Pixels per screen pixel while things move: less on slow machines. */
  private crisp = 1;
  private slow = 0.016;
  private drew = false;
  private solids: { vao: WebGLVertexArrayObject; buf: WebGLBuffer; n: number } | null = null;
  private lines: { vao: WebGLVertexArrayObject; buf: WebGLBuffer; n: number } | null = null;
  private tracer: { vao: WebGLVertexArrayObject; buf: WebGLBuffer; n: number } | null = null;
  private bodies: number[] = [];
  private segments: number[] = [];
  private wall: Uint8Array = new Uint8Array();
  private around: Int32Array[] = [];
  private regions: Region[] = [];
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
    const program = (name: string, vs: string, fs: string) => {
      const p = gl.createProgram()!;
      for (const [t, s] of [[gl.VERTEX_SHADER, vs], [gl.FRAGMENT_SHADER, fs]] as const) {
        const h = gl.createShader(t)!;
        gl.shaderSource(h, s);
        gl.compileShader(h);
        if (!gl.getShaderParameter(h, gl.COMPILE_STATUS)) throw new Error(name + ": " + gl.getShaderInfoLog(h));
        gl.attachShader(p, h);
      }
      ["pos", "uv", "cell", "normal", "corner", "a", "b", "ink", "id", "spot"].forEach((n, i) => gl.bindAttribLocation(p, i, n));
      gl.linkProgram(p);
      if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(name + ": " + gl.getProgramInfoLog(p));
      this.programs[name] = p;
      this.places.set(p, new Map());
    };
    program("surface", SURFACE_VS, SURFACE_FS);
    program("volume", VOLUME_VS, VOLUME_FS);
    program("ground", GROUND_VS, GROUND_FS);
    program("solid", SOLID_VS, SOLID_FS);
    program("line", LINE_VS, LINE_FS);
    program("thing", THING_VS, THING_FS);
    program("dusk", THING_VS, NOTHING_FS);
    gl.enable(gl.DEPTH_TEST);
    gl.enable(gl.POLYGON_OFFSET_FILL);
    this.solids = this.mesh(24, [[0, 3, 0], [3, 3, 12]]);
    const corners: [number, number, number][] = [[0, 3, 0], [3, 3, 12], [7, 4, 24], [9, 3, 40]];
    this.things = this.mesh(CORNER * 4, corners);
    this.panes = this.mesh(CORNER * 4, corners);
    this.dim();
    this.lines = this.strokes();
    this.tracer = this.strokes();
    this.table = this.mesh(12, [[0, 3, 0]]);
    this.fill(this.table, [-8, -8, 0, 9, -8, 0, 9, 9, 0, -8, -8, 0, 9, 9, 0, -8, 9, 0], 3);
    this.control();
    new ResizeObserver(() => this.redraw()).observe(canvas);
    const tick = (t: number) => {
      if (this.over) return;
      const real = (t - this.last) / 1000, dt = Math.min(0.05, real);
      this.last = t;
      // A slow machine gets fewer pixels while things move, and a sharp picture once they stop.
      if (this.drew && real < 1.5) this.slow += (real - this.slow) * 0.15;
      if (this.slow > 0.045 && this.crisp > 0.45) { this.crisp *= 0.8; this.slow = 0.025; }
      if (this.marked && this.world && this.world.dims < 3 && this.grown < 1) {
        this.grown = this.calm ? 1 : Math.min(1, this.grown + dt / 0.9);
        this.dirty = true;
      }
      if (this.look?.flow && !this.calm && document.visibilityState === "visible") {
        this.drift(dt);
        this.dirty = true;
      }
      if (this.orbit) {
        this.yaw += dt * 0.16;
        this.dirty = true;
      }
      const to = this.relief ? 1 : 0;
      if (this.look && this.risen !== to) {
        this.risen = this.calm ? to : this.risen + Math.sign(to - this.risen) * Math.min(Math.abs(to - this.risen), dt / 1.1);
        this.dirty = true;
      }
      const was = this.drew;
      this.drew = this.dirty;
      if (this.dirty) this.draw();
      else if (was && this.crisp < 1) this.draw(true);
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  }

  redraw() { this.dirty = true; }
  private over = false;
  /** Stops drawing for good. */
  end() { this.over = true; }

  /** A picture of the scene from the sun, which tells what lies in shadow. */
  private dim() {
    const gl = this.gl, tex = gl.createTexture()!, frame = gl.createFramebuffer()!;
    gl.activeTexture(gl.TEXTURE3);
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.DEPTH_COMPONENT24, 2048, 2048, 0, gl.DEPTH_COMPONENT, gl.UNSIGNED_INT, null);
    for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE], [gl.TEXTURE_COMPARE_MODE, gl.COMPARE_REF_TO_TEXTURE], [gl.TEXTURE_COMPARE_FUNC, gl.LEQUAL]]) gl.texParameteri(gl.TEXTURE_2D, k, v);
    gl.bindFramebuffer(gl.FRAMEBUFFER, frame);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.TEXTURE_2D, tex, 0);
    gl.drawBuffers([gl.NONE]);
    gl.readBuffer(gl.NONE);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    this.dusk = { tex, frame, stale: true };
  }
  private darken() {
    const m = this.model, gl = this.gl, d = this.dusk!;
    if (!m || !this.look || !(d.stale || m.moves)) return;
    d.stale = false;
    const c = [0, 1, 2].map((i) => (m.lo[i] + m.hi[i]) / 2) as V3, r = Math.hypot(...sub(m.hi, m.lo)) / 2 * 1.12, z = m.sun, x = unit(cross([0, 1, 0], z)), y = cross(z, x);
    this.light = new Float32Array([x[0] / r, y[0] / r, -z[0] / r, 0, x[1] / r, y[1] / r, -z[1] / r, 0, x[2] / r, y[2] / r, -z[2] / r, 0, -dot(x, c) / r, -dot(y, c) / r, dot(z, c) / r, 1]);
    gl.bindFramebuffer(gl.FRAMEBUFFER, d.frame);
    gl.viewport(0, 0, 2048, 2048);
    gl.clear(gl.DEPTH_BUFFER_BIT);
    const u = this.use("dusk");
    gl.uniformMatrix4fv(u("view"), false, this.light);
    gl.uniform1i(u("irregular"), this.world!.cells ? 1 : 0);
    this.heights(u);
    // Walls that are taken away to look in throw no shadow.
    this.parts(this.things!, m.parts, true);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  }
  private parts(b: { vao: WebGLVertexArrayObject }, list: Part[], shut = false) {
    const gl = this.gl;
    gl.bindVertexArray(b.vao);
    for (const p of list) if (!p.away || (!shut && dot(p.away, this.seen) <= 0.02)) gl.drawArrays(gl.TRIANGLES, p.from, p.n);
  }
  private shadows(u: (n: string) => WebGLUniformLocation | null, much: number, frame?: M4) {
    const gl = this.gl;
    gl.uniform1i(u("dusk"), 3);
    gl.uniform1f(u("shady"), this.model && this.world!.dims < 3 ? much : 0);
    gl.uniformMatrix4fv(u("light"), false, frame ? mul(this.light, frame) : this.light);
    gl.activeTexture(gl.TEXTURE3);
    gl.bindTexture(gl.TEXTURE_2D, this.dusk!.tex);
  }
  private dress(glass: boolean) {
    const gl = this.gl, m = this.model!, u = this.use("thing"), three = this.world!.dims === 3;
    gl.uniformMatrix4fv(u("view"), false, this.camera);
    gl.uniform3fv(u("sun"), m.sun);
    gl.uniform3fv(u("eye"), this.eye);
    gl.uniform1i(u("glass"), glass ? 1 : 0);
    gl.uniform1i(u("tiles"), m.tiles ? 1 : 0);
    gl.uniform1i(u("irregular"), this.world!.cells ? 1 : 0);
    gl.uniform1i(u("layers"), three ? 0 : Math.min(4, this.look!.layers.length));
    gl.uniform4f(u("bg"), 0.86, 0.9, 0.9, 1);
    gl.uniform1i(u("palettes"), 2);
    this.shadows(u, 0.8);
    this.heights(u);
    this.texture("palettes", 2, false);
    if (!three) { this.texture("marks", 1, false); this.texture("field", 0, false); }
    this.parts(glass ? this.panes! : this.things!, glass ? m.panes : m.parts);
  }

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
  /** A line. On a landscape it is cut into short pieces, which the shader lays on the ground. */
  private stroke(a: V3, b: V3, ink = INK) {
    const n = this.world!.dims < 3 ? Math.max(1, Math.ceil(Math.hypot(b[0] - a[0], b[1] - a[1]) / 0.02)) : 1;
    const at = (k: number) => a.map((v, i) => v + ((b[i] - v) * k) / n);
    for (let k = 0; k < n; k++) this.segments.push(...at(k), ...at(k + 1), ...ink);
  }
  private get lift() {
    const s = this.risen * this.risen * (3 - 2 * this.risen);
    return this.world && this.world.dims < 3 ? (this.model ? this.model.lift : LIFT) * s : 0;
  }
  private get raise() { return this.marked && this.world!.dims < 3 && this.relief ? 0.045 * (1 - (1 - this.grown) ** 3) : 0; }
  /** The height of the landscape at a place, in the units of the model. */
  private height(real: number[]) {
    const w = this.world, bend = this.model?.bend ?? 0;
    if (bend) return bend * Math.sqrt(Math.max(0, 1 - ((2 * real[0]) / w!.size[0] - 1) ** 2));
    if (!w || w.dims > 2 || !this.tall.length) return 0;
    if (w.cells) return this.lift * 1.03;
    const [nx, ny] = [w.n[0], w.n[1] ?? 1], x = real[0] / w.h - 0.5, y = w.dims > 1 ? real[1] / w.h - 0.5 : 0;
    const c = (v: number, n: number) => Math.max(0, Math.min(n - 1, v)), [i, j] = [Math.floor(x), Math.floor(y)], [f, g] = [x - i, y - j];
    const v = (a: number, b: number) => this.tall[c(a, nx) + nx * c(b, ny)];
    return this.lift * Math.max(0, Math.min(1, (v(i, j) * (1 - f) + v(i + 1, j) * f) * (1 - g) + (v(i, j + 1) * (1 - f) + v(i + 1, j + 1) * f) * g));
  }

  // ---- the world -------------------------------------------------------------------------

  open(w: World) {
    this.kind = w.model;
    this.built = "";
    const same = this.world && this.world.dims === w.dims && this.world.size.every((s, i) => s === w.size[i]);
    const gl = this.gl;
    this.world = w;
    this.look = null;
    this.marked = null;
    const real: V3 = [w.size[0], w.dims > 1 ? w.size[1] : w.size[0] / 5, w.dims > 2 ? w.size[2] : 0];
    this.scale = 1 / Math.max(...real);
    this.size = real.map((s) => s * this.scale) as V3;
    this.tall = new Float32Array();
    if (!same) {
      this.zoom = 1;
      this.risen = 0;
      this.cut = { axis: 1, at: 0 };
    }
    const [sx, sy, sz] = this.size;
    if (this.surface) { gl.deleteVertexArray(this.surface.vao); this.surface.bufs.forEach((b) => gl.deleteBuffer(b)); }
    const v: number[] = [], order: number[] = [];
    if (w.cells) {
      // Each cell is a prism as tall as its value.
      w.cells.forEach((poly, i) => {
        const q = poly.map((p) => [p[0] * this.scale, p[1] * this.scale]);
        const add = (p: number[], z: number, n: number[]) => { v.push(p[0], p[1], z, 0, 0, ...n, i); order.push(v.length / 9 - 1); };
        for (let k = 1; k + 1 < q.length; k++) for (const p of [q[0], q[k], q[k + 1]]) add(p, 0, [0, 0, 0]);
        const mid = [0, 1].map((d) => q.reduce((a, p) => a + p[d], 0) / q.length);
        q.forEach((a, k) => {
          const b = q[(k + 1) % q.length];
          let n = unit([b[1] - a[1], a[0] - b[0], 0]);
          if (n[0] * (a[0] - mid[0]) + n[1] * (a[1] - mid[1]) < 0) n = [-n[0], -n[1], 0];
          for (const [p, z] of [[a, -1], [b, -1], [b, 0], [a, -1], [b, 0], [a, 0]] as [number[], number][]) add(p, z, n);
        });
      });
    } else if (w.dims < 3) {
      // A sheet fine enough to bend at every cell, and four sides to make a block of it.
      const [cx, cy] = [w.n[0], w.n[1] ?? 1], much = Math.max(cx, cy), k = much <= 130 ? 2 : much <= 260 ? 1 : 260 / much;
      const [mx, my] = [Math.max(1, Math.round(cx * k)), w.dims === 1 ? 1 : Math.max(1, Math.round(cy * k))];
      const put = (x: number, y: number, z: number, n: number[]) => { v.push(x * sx, y * sy, z, x, y, ...n, 0); return v.length / 9 - 1; };
      for (let j = 0; j <= my; j++) for (let i = 0; i <= mx; i++) put(i / mx, j / my, 0, [0, 0, 0]);
      for (let j = 0; j < my; j++) for (let i = 0; i < mx; i++) { const a = i + j * (mx + 1), c = a + mx + 1; order.push(a, a + 1, c + 1, a, c + 1, c); }
      this.sheetN = order.length;
      const side = (n: number, at: (t: number) => [number, number], out: number[]) => {
        for (let i = 0; i < n; i++) {
          const [a, b] = [at(i / n), at((i + 1) / n)], q = [put(...a, -1, out), put(...b, -1, out), put(...b, 0, out), put(...a, 0, out)];
          order.push(q[0], q[1], q[2], q[0], q[2], q[3]);
        }
      };
      side(mx, (t) => [t, 0], [0, -1, 0]);
      side(mx, (t) => [t, 1], [0, 1, 0]);
      side(my, (t) => [0, t], [-1, 0, 0]);
      side(my, (t) => [1, t], [1, 0, 0]);
    } else {
      const c = (i: number): number[] => [i & 1 ? sx : 0, i & 2 ? sy : 0, i & 4 ? sz : 0, 0, 0, 0, 0, 0, 0];
      for (let i = 0; i < 8; i++) v.push(...c(i));
      for (const q of [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]]) for (const i of [0, 1, 2, 0, 2, 3]) order.push(q[i]);
    }
    const m = this.mesh(36, [[0, 3, 0], [1, 2, 12], [3, 3, 20], [8, 1, 32]]), index = gl.createBuffer()!;
    this.fill(m, Float32Array.from(v), 9);
    gl.bindVertexArray(m.vao);
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, index);
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, Uint32Array.from(order), gl.STATIC_DRAW);
    gl.bindVertexArray(null);
    this.surface = { vao: m.vao, n: order.length, bufs: [m.buf, index] };
    // A thin film of tracers: enough to see the flow, not so many that they hide it.
    const flows = w.fields.some((f) => f.vector);
    this.particles = new Float32Array(flows ? (w.dims === 3 ? 900 : 620) * SPAN : 0);
    for (let i = 0; i < this.particles.length / SPAN; i++) this.sow(i);
    this.build(w.regions, w.walls);
    if (!same) [this.yaw, this.pitch] = this.home;
  }

  /** Walls, outlines and marks, which can move when a parameter does. */
  build(regions: Region[], walls: number[]) {
    const w = this.world!;
    const [sx, sy, sz] = this.size, s = this.scale;
    this.bodies = [];
    this.segments = [];
    this.wall = new Uint8Array(w.count);
    walls.forEach((i) => (this.wall[i] = 1));
    this.regions = regions;
    const key = this.mode + JSON.stringify([regions.map((r) => [r.role, r.name, r.shape]), walls.length, walls[0], walls.at(-1)]);
    if (key !== this.built) {
      this.built = key;
      this.model = this.mode === "model" ? make(this.kind, w, regions, this.wall, this.size, s) : null;
      if (this.model) {
        this.fill(this.things!, this.model.solid, CORNER);
        this.fill(this.panes!, this.model.glass, CORNER);
      }
    } else if (this.model) for (const r of regions) if ([...this.model.drawn].some((q) => q.role === r.role && q.name === r.name)) this.model.drawn.add(r);
    this.dusk!.stale = true;
    const made = this.model;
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
    const high = HIGH;
    if (made && w.dims < 3) {
      for (const r of regions) if (r.role !== "wall" && !made.drawn.has(r)) this.outline(r, w.dims);
    } else if (w.dims < 3) {
      const e = 0.012;
      this.box([-e, -e, BASE - 0.001], [sx + e, sy + e, BASE + 0.012]);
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
      for (const r of regions) if (r.role !== "wall" && !made?.drawn.has(r)) this.outline(r, 3);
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
      const h = watched || r.role === "fill" || (this.model && !this.model.posts) ? 0 : 0.035;
      const n = ring.length, every = n > 8 ? 12 : 1;
      ring.forEach((p, i) => {
        const q = ring[(i + 1) % n];
        this.stroke([...p, 0.002], [...q, 0.002]);
        if (h > 0) {
          this.stroke([...p, h], [...q, h]);
          if (i % every === 0) this.stroke([...p, 0.002], [...p, h]);
        }
      });
    };
    go(r.shape);
  }

  /** Cells to hatch, such as where a design puts its copper. */
  mark(cells: number[] | null) {
    if (!this.marked) this.grown = 0;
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

  /** One value per cell, for cells that are not on a grid. */
  private listed(name: string, unitNo: number, inside: number, type: number, d: Float32Array | Uint8Array) {
    const gl = this.gl, rows = Math.ceil(d.length / 4 / 1024), all = d instanceof Uint8Array ? new Uint8Array(rows * 4096) : new Float32Array(rows * 4096);
    all.set(d);
    const t = this.texture(name, unitNo, false);
    gl.texParameteri(t, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(t, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.texImage2D(t, 0, inside, 1024, rows, 0, gl.RGBA, type, all);
  }
  private marks() {
    const w = this.world!, gl = this.gl, three = w.dims === 3;
    const inf = this.look?.influence ?? null;
    let top = 0;
    if (inf) for (const v of inf) top = Math.max(top, v);
    const d = new Uint8Array(w.count * 4);
    for (let i = 0; i < w.count; i++) {
      d[i * 4] = (three ? this.wall[i] : this.marked?.[i]) ? 255 : 0;
      d[i * 4 + 2] = this.wall[i] ? 255 : 0;
      d[i * 4 + 1] = inf && top > 0 ? 255 * Math.pow(inf[i] / top, 0.45) : 0;
    }
    if (w.cells) return this.listed("marks", 1, gl.RGBA8, gl.UNSIGNED_BYTE, d);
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
    // What was named last lies on top, and its values set the heights.
    const layers = look.layers.slice(0, 4);
    this.top = Math.max(0, layers.findLastIndex((l) => !l.even));
    if (!three) {
      if (this.tall.length !== n) this.tall = new Float32Array(n);
      for (let i = 0; i < n; i++) this.tall[i] = v[i * 4 + this.top];
      const { lo, hi } = look.layers[this.top], raw = (hi - lo) / 9, ten = 10 ** Math.floor(Math.log10(raw)), step = ([1, 2, 2.5, 5].find((k) => k * ten >= raw) ?? 10) * ten;
      this.bands = Number.isFinite(step) && step > 0 ? [lo / step, (hi - lo) / step] : [0, 0];
    }
    if (w.cells) {
      this.listed("field", 0, gl.RGBA16F, gl.FLOAT, v);
    } else {
      const t = this.texture("field", 0, three), [nx, ny, nz] = [w.n[0], w.n[1] ?? 1, w.n[2] ?? 1];
      const f = this.smooth ? gl.LINEAR : gl.NEAREST;
      gl.texParameteri(t, gl.TEXTURE_MIN_FILTER, f);
      gl.texParameteri(t, gl.TEXTURE_MAG_FILTER, f);
      if (three) gl.texImage3D(t, 0, gl.RGBA16F, nx, ny, nz, 0, gl.RGBA, gl.FLOAT, v);
      else gl.texImage2D(t, 0, gl.RGBA16F, nx, ny, 0, gl.RGBA, gl.FLOAT, v);
    }
    if (w.dims === 1 && n > 3) {
      // Along a line the crest itself is the curve, so it is inked in. Seen from above, the
      // curve is drawn on the strip.
      const [sx, sy] = this.size, flat = !this.relief || this.pitch > 1.45 || !!this.model?.curve, out: number[] = [];
      const y = (i: number) => (flat ? sy * (0.08 + 0.84 * Math.min(1, Math.max(0, v[i * 4]))) : 0.001);
      if (!this.model || this.model.curve) for (let i = 0; i + 1 < n; i++) out.push(((i + 0.5) / n) * sx, y(i), 0.003, ((i + 1.5) / n) * sx, y(i + 1), 0.003, 0.06, 0.2, 0.23, 1);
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
    const p = this.particles, o = i * SPAN, w = this.world!;
    for (let tries = 0; tries < 8; tries++) {
      for (let d = 0; d < 3; d++) p[o + d] = d < w.dims ? Math.random() * w.size[d] : 0;
      if (!this.wall[this.cellAt([p[o], p[o + 1], p[o + 2]])]) break;
    }
    for (let k = 1; k <= TAIL; k++) p.copyWithin(o + k * 3, o, o + 3);
    p[o + SPAN - 1] = Math.random() * 2.5;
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
    for (let i = 0; i < p.length / SPAN; i++) {
      const o = i * SPAN;
      p[o + SPAN - 1] -= dt;
      const c = this.cellAt([p[o], p[o + 1], p[o + 2]]);
      let gone = p[o + SPAN - 1] < 0 || !!this.wall[c], v = 0;
      p.copyWithin(o + 3, o, o + TAIL * 3);
      for (let d = 0; d < w.dims; d++) {
        const u = flow[c + d * n];
        v += u * u;
        p[o + d] += u * gain * dt;
        gone ||= p[o + d] < 0 || p[o + d] > w.size[d];
      }
      if (gone) { this.sow(i); continue; }
      const strength = Math.min(1, Math.sqrt(v) / this.look!.fastest * 2.2) * Math.min(1, p[o + SPAN - 1] * 2) * 0.9;
      if (strength < 0.04) continue;
      const lift = w.dims < 3 ? 0.006 : 0, s = this.scale;
      for (let k = 0; k < TAIL; k++) {
        const a = o + k * 3;
        out.push(p[a] * s, p[a + 1] * s, p[a + 2] * s + lift, p[a + 3] * s, p[a + 4] * s, p[a + 5] * s + lift, 1, 1, 1, strength * (1 - k / TAIL) ** 1.5);
      }
    }
    this.fill(this.tracer!, out, 10);
  }

  // ---- drawing ------------------------------------------------------------------------------

  private aim(crisp: number) {
    const c = this.canvas, dpr = Math.min(2, devicePixelRatio || 1) * crisp;
    const [w, h] = [Math.max(1, Math.round(c.clientWidth * dpr)), Math.max(1, Math.round(c.clientHeight * dpr))];
    if (c.width !== w || c.height !== h) [c.width, c.height] = [w, h];
    const [sx, sy, sz] = this.size, made = this.model, w3 = this.world?.dims === 3, pad = 0.03;
    const lo3: V3 = made ? made.lo : [-pad, -pad, BASE], hi3: V3 = made ? made.hi : [sx + pad, sy + pad, w3 ? sz : HIGH], mid = [0, 1, 2].map((i) => (lo3[i] + hi3[i]) / 2) as V3;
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
    const room = [0.93, Math.max(0.5, 0.95 - (made && !w3 ? 60 + 34 * Math.min(2, this.look?.layers.length ?? 1) : 44) / Math.max(120, c.clientHeight))], down = (0.95 - room[1]);
    for (let k = 0; k < 16; k++) {
      const m = build(dist).view, lo = [1e9, 1e9], hi = [-1e9, -1e9];
      for (let i = 0; i < 8; i++) {
        const p = [i & 1 ? hi3[0] : lo3[0], i & 2 ? hi3[1] : lo3[1], i & 4 ? hi3[2] : lo3[2]];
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
    this.camera = b.view;
    this.view = made ? mul(b.view, made.frame) : b.view;
    this.eye = b.eye;
    this.seen = dir;
    this.inverse = invert(this.view);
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

  draw(sharp = false) {
    const gl = this.gl, w = this.world;
    this.dirty = false;
    this.aim(sharp ? 1 : this.crisp);
    this.darken();
    gl.viewport(0, 0, this.canvas.width, this.canvas.height);
    gl.clearColor(0.93, 0.945, 0.945, 1);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    if (!w) return;
    const three = w.dims === 3, look = this.look;
    gl.polygonOffset(1.5, 8);
    this.ground();
    if (three) this.shell();
    if (look && this.model?.sheet !== false) {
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
        gl.uniform1i(u("smoothly"), this.smooth ? 1 : 0);
        gl.uniform1f(u("gloss"), look.layers[this.top].waves ? 0.4 : 0.05);
        gl.uniform1i(u("irregular"), w.cells ? 1 : 0);
        gl.uniform1f(u("high"), HIGH);
        gl.uniform1f(u("base"), this.model?.deep ?? BASE);
        gl.uniform1f(u("bend"), this.model?.bend ?? 0);
        gl.uniform1i(u("made"), this.model ? 1 : 0);
        gl.uniform1i(u("bare"), this.mode === "flat" ? 1 : 0);
        gl.uniform2fv(u("bands"), look.influence || this.model?.bend ? [0, 0] : this.bands);
        this.shadows(u, this.model?.sun[1]! < -0.4 ? 0.22 : 0.6, this.model?.frame);
        this.heights(u);
        this.texture("marks", 1, false);
        this.texture("field", 0, false);
      }
      gl.bindVertexArray(this.surface!.vao);
      if (three) {
        gl.depthMask(false);
        gl.depthFunc(gl.ALWAYS);
      }
      const count = this.model && !this.model.block && !three && !w.cells ? this.sheetN : this.surface!.n;
      gl.drawElements(gl.TRIANGLES, count, gl.UNSIGNED_INT, 0);
      // Something round has a back as well.
      if (this.model?.bend) { gl.uniform1f(u("bend"), -this.model.bend); gl.drawElements(gl.TRIANGLES, count, gl.UNSIGNED_INT, 0); }
      gl.depthMask(true);
      gl.depthFunc(gl.LEQUAL);
    }
    if (this.model && look) this.dress(false);
    if (!three && !this.model) this.solid();
    const l = this.use("line");
    gl.uniformMatrix4fv(l("view"), false, this.view);
    gl.uniform2f(l("screen"), this.canvas.width / 2, this.canvas.height / 2);
    this.heights(l);
    if (w.cells) { gl.uniform1f(l("lift"), 0); gl.uniform1f(l("raise"), 0); }
    gl.uniform1f(l("over"), w.cells ? this.lift * 1.03 : 0);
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
    if (this.model && look && this.model.panes.length) this.dress(true);
    gl.depthMask(true);
    gl.disable(gl.BLEND);
    if (three) this.edges();
    gl.bindVertexArray(null);
    this.onDraw();
  }

  private heights(u: (n: string) => WebGLUniformLocation | null) {
    const gl = this.gl;
    gl.uniform1f(u("lift"), this.look ? this.lift : 0);
    gl.uniform1f(u("raise"), this.raise);
    gl.uniform1i(u("top"), this.top);
    gl.uniform1i(u("field"), 0);
    gl.uniform1i(u("marks"), 1);
    gl.uniform2f(u("plan"), this.size[0], this.size[1]);
  }
  private ground() {
    const gl = this.gl, u = this.use("ground"), three = this.world!.dims === 3, made = !!this.model && !three;
    gl.uniformMatrix4fv(u("view"), false, this.camera);
    this.shadows(u, made ? 1 : 0);
    gl.uniform1i(u("made"), made ? 1 : 0);
    gl.uniform1f(u("base"), made ? this.model!.floor : three ? -0.031 : BASE - 0.002);
    gl.uniform1f(u("tall"), three ? this.size[2] : -BASE + 0.35 * this.lift);
    gl.uniform2f(u("plan"), this.size[0], this.size[1]);
    gl.uniform3f(u("bg"), 0.93, 0.945, 0.945);
    gl.bindVertexArray(this.table.vao);
    gl.depthMask(false);
    gl.drawArrays(gl.TRIANGLES, 0, 6);
    gl.depthMask(true);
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
    gl.uniform1f(l("lift"), 0);
    gl.uniform1f(l("raise"), 0);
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
    const s = this.scale, q = [p[0] * s, (p[1] ?? this.size[1] / 2 / s) * s, (p[2] ?? 0) * s + lift + this.height(p)], m = this.view;
    const r = [0, 1, 3].map((k) => m[k] * q[0] + m[4 + k] * q[1] + m[8 + k] * q[2] + m[12 + k]);
    return [((r[0] / r[2] + 1) / 2) * this.canvas.clientWidth, ((1 - r[1] / r[2]) / 2) * this.canvas.clientHeight];
  }

  /** What is under a point of the page. */
  pick(x: number, y: number): Spot | null {
    const w = this.world;
    if (!w || this.model?.sheet === false) return null;
    const s = [(x / this.canvas.clientWidth) * 2 - 1, 1 - (y / this.canvas.clientHeight) * 2];
    const at = (z: number): V3 => {
      const m = this.inverse, v = [s[0], s[1], z, 1], r = [0, 1, 2, 3].map((k) => m[k] * v[0] + m[4 + k] * v[1] + m[8 + k] * v[2] + m[12 + k]);
      return [r[0] / r[3], r[1] / r[3], r[2] / r[3]];
    };
    const a = at(-1), d = unit(sub(at(1), a));
    let q: V3;
    if (w.dims < 3) {
      // Walk down the ray until it is under the landscape.
      let t = (Math.max(LIFT, this.model?.bend ?? 0) - a[2]) / d[2];
      const end = -a[2] / d[2], step = (end - t) / 80;
      for (; t < end; t += step) if (a[2] + d[2] * t <= this.height([(a[0] + d[0] * t) / this.scale, (a[1] + d[1] * t) / this.scale])) break;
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

  private get home(): [number, number] { return this.model ? this.model.home : this.world?.dims === 3 ? [-0.42, 0.42] : this.world?.dims === 1 ? [-0.3, 0.6] : [-0.38, 0.76]; }
  /** As the thing it is a model of, as a landscape of its values, or as a plain picture from above. */
  seeAs(mode: "model" | "land" | "flat", at_once = false) {
    this.mode = mode;
    this.relief = mode !== "flat";
    if (!this.world) return;
    const was = this.model;
    this.build(this.regions, Array.from(this.wall).flatMap((v, i) => (v ? [i] : [])));
    if (this.look) this.show(this.look);
    // Seen from a new side at once when the thing itself changes shape.
    if (at_once || was !== this.model) [this.yaw, this.pitch, this.zoom] = mode === "flat" ? [0, Math.PI / 2, 1] : [...this.home, 1];
    else this.turn(mode === "flat");
  }
  get models() { return !!this.kind; }
  setOrbit(on: boolean) { this.orbit = on; this.dirty = true; }
  get flat() { return this.pitch > Math.PI / 2 - 0.01 && Math.abs(this.yaw) < 0.01; }
  turn(flat: boolean) {
    const to = flat ? [0, Math.PI / 2] : this.home;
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
    this.draw(true);
    return new Promise((ok, no) => this.canvas.toBlob((b) => (b ? ok(b) : no(new Error("no picture"))), "image/png"));
  }
}
