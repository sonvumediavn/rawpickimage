// gpu.js: the live preview of «Chỉnh ảnh» on the graphics card (Phase 4). While a colour slider
// of «Màu kiểu Camera Raw» moves (white balance, exposure, tone, presence, curves, HSL, grading,
// effects), the card develops the photo again at 60 frames a second instead of waiting for the
// CPU. The shader below is the app's own colour maths (core/src/rawdev.rs and develop.rs),
// line for line, so the picture matches what gets saved. The skin work, made on the CPU, is
// kept by showing the last CPU picture multiplied by how much the colours changed:
//   shown = cpu(old) × develop(new) / develop(old)   (in linear light, a plain difference near black)
// When the CPU picture for the new settings arrives, it replaces this one. Without WebGPU (old
// graphics cards, the web version on a phone), or zoomed in, the app works as before.
"use strict";

const GPU_WGSL = /* wgsl */ `
struct U {
  size: vec4<u32>,   // w, h, kind (0 = 8-bit, 1 = RAW), flags
  misc: vec4<u32>,   // which develop (0 old, 1 new), haze sample step
  gains: vec4<f32>,  // RAW: camera white balance gains, w = 2^exposure; 8-bit: light gains
  clip: vec4<f32>,   // RAW: where each channel clipped (<= 0: none), w = 1 / scale
  m0: vec4<f32>, m1: vec4<f32>, m2: vec4<f32>,  // RAW: camera -> linear sRGB
  tone: vec4<f32>,   // contrast, highlights, shadows, whites (/100)
  tone2: vec4<f32>,  // blacks, clarity, texture, dehaze (/100)
  col: vec4<f32>,    // vibrance, saturation (/100), grading split, width
  fx: vec4<f32>,     // sharpen k, vignette k, grain k, grain cell
  zs: vec4<f32>, zm: vec4<f32>, zh: vec4<f32>, zg: vec4<f32>,  // grading pushes (a, b, L, on)
  hue: array<vec4<f32>, 2>, sat: array<vec4<f32>, 2>, lum: array<vec4<f32>, 2>,
};
struct BP { w: u32, h: u32, r: u32, src: u32, dst: u32, p0: u32, p1: u32, p2: u32 };

@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<storage, read> src: array<u32>;
@group(0) @binding(2) var<storage, read_write> lin: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> pl: array<f32>;
@group(0) @binding(4) var<storage, read_write> g: array<u32>;
@group(0) @binding(5) var<storage, read> curves: array<f32>;
@group(0) @binding(6) var<storage, read_write> air: array<atomic<u32>>;
@group(0) @binding(7) var<uniform> bp: BP;
@group(0) @binding(8) var baseTex: texture_2d<f32>;
@group(0) @binding(9) var outTex: texture_storage_2d<rgba8unorm, write>;

const F_IDENT: u32 = 1u; const F_DEHAZE: u32 = 2u; const F_TONE: u32 = 4u; const F_LOCAL: u32 = 8u;
const F_CLAR: u32 = 16u; const F_TEX: u32 = 32u; const F_LAB: u32 = 64u; const F_HSL: u32 = 128u;
const F_CM: u32 = 256u; const F_CR: u32 = 512u; const F_CG: u32 = 1024u; const F_CB: u32 = 2048u;
const F_SHARP: u32 = 4096u; const F_VIG: u32 = 8192u; const F_GRAIN: u32 = 16384u;
const LIFT: f32 = 1.4142135;
var<private> BH: array<f32, 8> = array<f32, 8>(29.0, 58.0, 105.0, 142.0, 195.0, 255.0, 295.0, 330.0);

fn npx() -> u32 { return u.size.x * u.size.y; }
fn has(f: u32) -> bool { return (u.size.w & f) != 0u; }
fn sstep(e0: f32, e1: f32, x: f32) -> f32 { let t = clamp((x - e0) / (e1 - e0), 0.0, 1.0); return t * t * (3.0 - 2.0 * t); }
fn pw(x: f32, y: f32) -> f32 { if (x <= 0.0) { return 0.0; } return pow(x, y); }
fn s2l(v: f32) -> f32 { if (v <= 0.04045) { return v / 12.92; } return pow((v + 0.055) / 1.055, 2.4); }
fn l2s(v: f32) -> f32 { if (v <= 0.0031308) { return v * 12.92; } return 1.055 * pow(v, 1.0 / 2.4) - 0.055; }
fn enc(v: f32) -> f32 { if (v <= 0.0) { return 0.0; } return l2s(v); }
fn lum(c: vec3<f32>) -> f32 { return 0.2126 * c.x + 0.7152 * c.y + 0.0722 * c.z; }
fn q8(s: vec3<f32>) -> vec3<f32> { return floor(clamp(s, vec3<f32>(0.0), vec3<f32>(1.0)) * 255.0 + 0.5) / 255.0; }

// ---------------------------------------------------------------- RAW (rawdev.rs)
fn tail(x0: f32) -> f32 {
  let x = max(x0, 0.0);
  var t = x;
  if (x > 0.8) { t = 0.8 + 0.2 * (1.0 - exp(-(x - 0.8) / 0.2 * 0.55)); }
  let s = l2s(min(t, 1.0));
  return s + 0.18 * s * (1.0 - s) * (2.0 * s - 1.0);
}

fn raw_px(i: u32) -> vec3<f32> {
  let a = src[2u * i];
  let b = src[2u * i + 1u];
  let raw = vec3<f32>(f32(a & 0xffffu), f32(a >> 16u), f32(b & 0xffffu)) * u.clip.w;
  var c = raw * u.gains.xyz;
  var s = vec3<f32>(0.0);
  for (var k = 0; k < 3; k++) {
    let cl = u.clip[k];
    if (cl > 0.0) { s[k] = sstep(cl * 0.92, cl * 0.995, raw[k]); }
  }
  if (s.x > 0.0 || s.y > 0.0 || s.z > 0.0) {
    let sum = c.x + c.y + c.z;
    var o = c;
    for (var k = 0; k < 3; k++) {
      let others = (sum - c[k]) * 0.5;
      o[k] = max(c[k], c[k] + (others - c[k]) * s[k]);
    }
    let allc = min(s.x, min(s.y, s.z));
    if (allc > 0.0) {
      let mx = max(o.x, max(o.y, o.z));
      o = o + (vec3<f32>(mx) - o) * allc;
    }
    c = o;
  }
  var rgb = vec3<f32>(dot(u.m0.xyz, c), dot(u.m1.xyz, c), dot(u.m2.xyz, c));
  rgb = max(rgb, vec3<f32>(0.0)) * u.gains.w;
  let m = max(rgb.x, max(rgb.y, rgb.z));
  if (m > 1.0) {
    let e = length(rgb) / sqrt(3.0);
    rgb = (rgb / m + vec3<f32>(e)) * 0.5;
  }
  rgb = rgb * LIFT;
  let m2 = max(rgb.x, max(rgb.y, rgb.z));
  if (m2 > LIFT) {
    let y = lum(rgb);
    let k = clamp((m2 - LIFT) / LIFT, 0.0, 1.0);
    rgb = rgb + (max(vec3<f32>(y), rgb) - rgb) * k;
  }
  return q8(vec3<f32>(tail(rgb.x), tail(rgb.y), tail(rgb.z)));
}

// ---------------------------------------------------------------- develop.rs: apply_colour
@compute @workgroup_size(256)
fn cs_start(@builtin(global_invocation_id) id: vec3<u32>) {
  let i = id.x;
  let n = npx();
  if (i >= n) { return; }
  var v: vec3<f32>;
  var jg = vec3<f32>(1.0);
  if (u.size.z == 1u) {
    v = raw_px(i);
  } else {
    let p = src[i];
    v = vec3<f32>(f32(p & 255u), f32((p >> 8u) & 255u), f32((p >> 16u) & 255u)) / 255.0;
    jg = u.gains.xyz;
  }
  let c = vec3<f32>(s2l(v.x), s2l(v.y), s2l(v.z)) * jg;
  lin[i] = vec4<f32>(c, 0.0);
  if (has(F_DEHAZE)) { pl[i] = min(c.x, min(c.y, c.z)); }
}

@compute @workgroup_size(256)
fn cs_air_clear(@builtin(global_invocation_id) id: vec3<u32>) {
  if (id.x < 4097u) { atomicStore(&air[id.x], 0u); }
}

@compute @workgroup_size(256)
fn cs_air_hist(@builtin(global_invocation_id) id: vec3<u32>) {
  let i = id.x;
  let n = npx();
  if (i >= n || i % u.misc.y != 0u) { return; }
  let hz = pl[n + i];
  let b = min(u32(max(hz, 0.0) * 4096.0), 4095u);
  atomicAdd(&air[b], 1u);
}

@compute @workgroup_size(1)
fn cs_air_pick() {
  var total = 0u;
  for (var b = 0u; b < 4096u; b++) { total += atomicLoad(&air[b]); }
  let want = u32(f32(total) * 0.98);
  var acc = 0u;
  var pick = 4095u;
  for (var b = 0u; b < 4096u; b++) {
    acc += atomicLoad(&air[b]);
    if (acc > want) { pick = b; break; }
  }
  atomicStore(&air[4096], bitcast<u32>(clamp((f32(pick) + 0.5) / 4096.0, 0.3, 1.0)));
}

@compute @workgroup_size(256)
fn cs_dehaze(@builtin(global_invocation_id) id: vec3<u32>) {
  let i = id.x;
  let n = npx();
  if (i >= n) { return; }
  let a = bitcast<f32>(atomicLoad(&air[4096]));
  let hz = pl[n + i];
  let k = u.tone2.w;
  var c = lin[i].xyz;
  if (k > 0.0) {
    let tr = max(1.0 - k * 0.8 * min(hz / a, 1.0), 0.2);
    c = max((c - vec3<f32>(a * (1.0 - tr))) / tr, vec3<f32>(0.0));
  } else {
    let f = -k * 0.45;
    c = c * (1.0 - f) + vec3<f32>(a * 0.85 * f);
  }
  lin[i] = vec4<f32>(c, 0.0);
}

fn tone_global(x: f32) -> f32 {
  let wh = u.tone.w;
  let bl = u.tone2.x;
  let c = u.tone.x;
  var y = x;
  if (wh != 0.0) { let t = clamp(y, 0.0, 1.0); y += wh * 0.22 * t * t * t * t; }
  if (bl != 0.0) { let t = 1.0 - clamp(y, 0.0, 1.0); y += bl * 0.12 * t * t * t * t; }
  if (c != 0.0) {
    let p = 0.46;
    let t = clamp(y, 0.0, 1.0);
    var s: f32;
    if (t < p) { s = p * pw(t / p, 1.0 + c * 0.55); } else { s = 1.0 - (1.0 - p) * pw((1.0 - t) / (1.0 - p), 1.0 + c * 0.55); }
    y = s + (y - t);
  }
  return y;
}

fn tone_local(b: f32) -> f32 {
  let hl = u.tone.y;
  let sh = u.tone.z;
  let t = clamp(b, 0.0, 1.0);
  var dl = 0.0;
  if (sh != 0.0) { dl += sh * 0.95 * t * (1.0 - t) * (1.0 - t); }
  if (hl != 0.0) {
    dl += hl * 0.95 * t * t * (1.0 - t);
    if (b > 1.0 && hl < 0.0) { dl += (b - 1.0) * hl * 0.6; }
  }
  return dl;
}

// Planes: 1 = lightness before the tone sliders, 2 = after, 3 = blur scratch, 4 = blurred.
@compute @workgroup_size(256)
fn cs_l0(@builtin(global_invocation_id) id: vec3<u32>) {
  let i = id.x;
  let n = npx();
  if (i >= n) { return; }
  let l0 = pw(max(lum(lin[i].xyz), 0.0), 1.0 / 2.2);
  pl[i] = l0;
  pl[n + i] = tone_global(l0);
}

@compute @workgroup_size(256)
fn cs_local(@builtin(global_invocation_id) id: vec3<u32>) {
  let i = id.x;
  let n = npx();
  if (i >= n) { return; }
  let x = pl[n + i];
  pl[n + i] = x + tone_local(pl[3u * n + i] * 0.65 + x * 0.35);
}

@compute @workgroup_size(256)
fn cs_clarity(@builtin(global_invocation_id) id: vec3<u32>) {
  let i = id.x;
  let n = npx();
  if (i >= n) { return; }
  let x = pl[n + i];
  let b = pl[3u * n + i];
  let k = u.tone2.y;
  let cb = clamp(b, 0.0, 1.0);
  let mid = pw(4.0 * cb * (1.0 - cb), 0.7);
  let det = clamp(x - b, -0.25, 0.25);
  pl[n + i] = x + det * k * select(0.8, 0.9, k > 0.0) * mid;
}

@compute @workgroup_size(256)
fn cs_texture(@builtin(global_invocation_id) id: vec3<u32>) {
  let i = id.x;
  let n = npx();
  if (i >= n) { return; }
  let x = pl[n + i];
  let k = u.tone2.z;
  let det = clamp(x - pl[3u * n + i], -0.15, 0.15);
  pl[n + i] = x + det * k * select(0.85, 1.1, k > 0.0);
}

@compute @workgroup_size(256)
fn cs_tone_apply(@builtin(global_invocation_id) id: vec3<u32>) {
  let i = id.x;
  let n = npx();
  if (i >= n) { return; }
  let a = pl[i];
  let b = pl[n + i];
  let y0 = pw(max(a, 1e-4), 2.2);
  let y1 = pw(max(b, 0.0), 2.2);
  var c = lin[i].xyz;
  if (a < 0.02) {
    let add = max(y1 - y0, 0.0);
    let r = min(y1 / y0, 4.0);
    let f = max(min(r, 1.0), select(1.0, r, y1 < y0));
    c = c * f + vec3<f32>(add);
  } else {
    c = c * (y1 / y0);
  }
  lin[i] = vec4<f32>(c, 0.0);
}

fn shoulder(v: f32) -> f32 {
  let k = 0.92;
  if (v <= k) { return v; }
  return k + (1.0 - k) * (1.0 - exp(-(v - k) / (1.0 - k)));
}

fn lookup(off: u32, v: f32) -> f32 {
  let f = clamp(v, 0.0, 1.0) * 1023.0;
  let i = u32(f);
  let a = f - f32(i);
  let j = min(i + 1u, 1023u);
  return curves[off + i] + (curves[off + j] - curves[off + i]) * a;
}

fn cube_root(x: f32) -> f32 { return pw(x, 1.0 / 3.0); }

fn oklab(c: vec3<f32>) -> vec3<f32> {
  let l = cube_root(max(0.4122214708 * c.x + 0.5363325363 * c.y + 0.0514459929 * c.z, 0.0));
  let m = cube_root(max(0.2119034982 * c.x + 0.6806995451 * c.y + 0.1073969566 * c.z, 0.0));
  let s = cube_root(max(0.0883024619 * c.x + 0.2817188376 * c.y + 0.6299787005 * c.z, 0.0));
  return vec3<f32>(
    0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s);
}

fn oklab_to_lin(c: vec3<f32>) -> vec3<f32> {
  let l0 = c.x + 0.3963377774 * c.y + 0.2158037573 * c.z;
  let m0 = c.x - 0.1055613458 * c.y - 0.0638541728 * c.z;
  let s0 = c.x - 0.0894841775 * c.y - 1.2914855480 * c.z;
  let l = l0 * l0 * l0;
  let m = m0 * m0 * m0;
  let s = s0 * s0 * s0;
  return vec3<f32>(
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s);
}

fn inside(t: vec3<f32>) -> bool { return all(t >= vec3<f32>(-0.0005)) && all(t <= vec3<f32>(1.0005)); }

fn oklab_fit(c: vec3<f32>) -> vec3<f32> {
  let o = oklab_to_lin(c);
  if (inside(o) || c.x >= 1.0 || c.x <= 0.0) { return o; }
  var lo = 0.0;
  var hi = 1.0;
  for (var k = 0; k < 6; k++) {
    let m = (lo + hi) * 0.5;
    if (inside(oklab_to_lin(vec3<f32>(c.x, c.y * m, c.z * m)))) { lo = m; } else { hi = m; }
  }
  return oklab_to_lin(vec3<f32>(c.x, c.y * lo, c.z * lo));
}

// Band of an OKLab hue: (first band, its weight, second band, its weight).
fn bands(h0: f32) -> vec4<f32> {
  let h = h0 - 360.0 * floor(h0 / 360.0);
  let hh = select(h, h + 360.0, h < BH[0]);
  for (var i = 0u; i < 8u; i++) {
    let a = BH[i];
    var b = BH[0] + 360.0;
    if (i < 7u) { b = BH[i + 1u]; }
    if (hh >= a && hh < b) {
      var t = (hh - a) / (b - a);
      t = t * t * (3.0 - 2.0 * t);
      return vec4<f32>(f32(i), 1.0 - t, f32((i + 1u) % 8u), t);
    }
  }
  return vec4<f32>(0.0, 1.0, 1.0, 0.0);
}

fn hsl_at(which: u32, j: u32) -> f32 {
  if (which == 0u) { return u.hue[j / 4u][j % 4u]; }
  if (which == 1u) { return u.sat[j / 4u][j % 4u]; }
  return u.lum[j / 4u][j % 4u];
}

fn band_of(which: u32, bw: vec4<f32>) -> f32 {
  return bw.y * hsl_at(which, u32(bw.x)) + bw.w * hsl_at(which, u32(bw.z));
}

fn zone(o: vec3<f32>, z: vec4<f32>, wgt: f32, lv: f32) -> vec3<f32> {
  if (wgt > 0.0 && z.w > 0.0) {
    let edge = sstep(0.0, 0.08, lv) * sstep(1.0, 0.92, lv);
    return vec3<f32>(o.x + z.z * wgt * max(lv, 0.05) * max(1.0 - lv, 0.05) * 4.0, o.y + z.x * wgt * edge, o.z + z.y * wgt * edge);
  }
  return o;
}

fn lab_step(s0: vec3<f32>) -> vec3<f32> {
  let li = vec3<f32>(s2l(clamp(s0.x, 0.0, 1.0)), s2l(clamp(s0.y, 0.0, 1.0)), s2l(clamp(s0.z, 0.0, 1.0)));
  var o = oklab(li);
  var chroma = sqrt(o.y * o.y + o.z * o.z);
  var hue = degrees(atan2(o.z, o.y));
  let skin = sstep(35.0, 15.0, abs(hue - 55.0)) * sstep(0.02, 0.05, chroma) * sstep(0.16, 0.10, chroma);
  if (has(F_HSL) && chroma > 1e-4) {
    let bw = bands(hue);
    let dh = band_of(0u, bw);
    let ds = band_of(1u, bw);
    let dl = band_of(2u, bw);
    let colour = sstep(0.0, 0.06, chroma);
    hue += dh / 100.0 * 28.0 * colour;
    chroma *= max(1.0 + ds / 100.0 * colour, 0.0);
    o.x += dl / 100.0 * 0.22 * sstep(0.0, 0.12, chroma) * clamp(o.x, 0.2, 1.0);
  }
  let vib = u.col.x;
  let sat = u.col.y;
  if (vib != 0.0) {
    let f = 1.0 + vib * 0.75 * (1.0 - sstep(0.02, 0.22, chroma)) * (1.0 - 0.6 * skin);
    chroma *= max(f, 0.0);
  }
  if (sat != 0.0) { chroma *= max(1.0 + sat, 0.0); }
  let hr = radians(hue);
  o.y = chroma * cos(hr);
  o.z = chroma * sin(hr);
  let lv = clamp(o.x, 0.0, 1.0);
  let tt = sstep(u.col.z - u.col.w, u.col.z + u.col.w, lv);
  o = zone(o, u.zs, (1.0 - tt) * (1.0 - tt), lv);
  o = zone(o, u.zm, 2.0 * tt * (1.0 - tt), lv);
  o = zone(o, u.zh, tt * tt, lv);
  o = zone(o, u.zg, 1.0, lv);
  let back = oklab_fit(o);
  return vec3<f32>(enc(max(back.x, 0.0)), enc(max(back.y, 0.0)), enc(max(back.z, 0.0)));
}

@compute @workgroup_size(256)
fn cs_colour(@builtin(global_invocation_id) id: vec3<u32>) {
  let i = id.x;
  let n = npx();
  if (i >= n) { return; }
  var c = lin[i].xyz;
  var s: vec3<f32>;
  if (has(F_IDENT)) {
    s = vec3<f32>(enc(c.x), enc(c.y), enc(c.z));
  } else {
    let m = max(c.x, max(c.y, c.z));
    if (m > 0.92) {
      let y = lum(c);
      let tgt = shoulder(m);
      if (y >= tgt) { c = vec3<f32>(tgt); } else {
        let k = clamp((m - tgt) / max(m - y, 1e-6), 0.0, 1.0);
        c = c + (vec3<f32>(y) - c) * k;
      }
    }
    s = vec3<f32>(enc(c.x), enc(c.y), enc(c.z));
    let cb = u.misc.x * 4096u;
    if (has(F_CM)) { s = vec3<f32>(lookup(cb, s.x), lookup(cb, s.y), lookup(cb, s.z)); }
    if (has(F_CR)) { s.x = lookup(cb + 1024u, s.x); }
    if (has(F_CG)) { s.y = lookup(cb + 2048u, s.y); }
    if (has(F_CB)) { s.z = lookup(cb + 3072u, s.z); }
    if (has(F_LAB)) { s = lab_step(s); }
  }
  s = q8(s);
  lin[i] = vec4<f32>(s, 0.0);
  if (has(F_SHARP)) { pl[i] = 0.299 * s.x + 0.587 * s.y + 0.114 * s.z; }
}

// ---------------------------------------------------------------- develop.rs: effects
fn hash(x: u32, y: u32) -> f32 {
  var h = (x * 374761393u) ^ (y * 668265263u);
  h = (h ^ (h >> 13u)) * 1274126177u;
  h = h ^ (h >> 16u);
  return f32(h & 0xffffu) / 65535.0;
}

@compute @workgroup_size(256)
fn cs_effects(@builtin(global_invocation_id) id: vec3<u32>) {
  let i = id.x;
  let n = npx();
  if (i >= n) { return; }
  let w = u.size.x;
  let x = i % w;
  let y = i / w;
  var s = lin[i].xyz;
  if (has(F_SHARP)) {
    let det = clamp(pl[i] - pl[n + i], -0.12, 0.12);
    let gate = sstep(0.004, 0.02, abs(det));
    s = q8(s + vec3<f32>(det * u.fx.x * gate));
  }
  if (has(F_VIG)) {
    let cx = f32(w) * 0.5;
    let cy = f32(u.size.y) * 0.5;
    let dx = (f32(x) - cx) / cx;
    let dy = (f32(y) - cy) / cy;
    let r = min(sqrt((dx * dx + dy * dy) * 0.5), 1.0);
    let f = sstep(0.35, 1.0, r);
    let k = u.fx.y;
    if (k < 0.0) { s = s * (1.0 + k * 0.75 * f); } else { s = s + (vec3<f32>(1.0) - s) * k * 0.75 * f; }
    s = q8(s);
  }
  if (has(F_GRAIN)) {
    let cell = u.fx.w;
    let nn = hash(u32(f32(x) / cell), u32(f32(y) / cell)) - 0.5;
    let v = 0.299 * s.x + 0.587 * s.y + 0.114 * s.z;
    let mid = 0.4 + 2.4 * v * (1.0 - v);
    s = q8(s + vec3<f32>(nn * u.fx.z * mid));
  }
  g[u.misc.x * n + i] = pack4x8unorm(vec4<f32>(s, 1.0));
}

// ---------------------------------------------------------------- blur (retouch.rs box_blur)
@compute @workgroup_size(64)
fn cs_blur_h(@builtin(global_invocation_id) id: vec3<u32>) {
  let y = id.x;
  if (y >= bp.h) { return; }
  let w = bp.w;
  let r = bp.r;
  let row = y * w;
  var acc = 0.0;
  for (var x = 0u; x < min(r + 1u, w); x++) { acc += pl[bp.src + row + x]; }
  for (var x = 0u; x < w; x++) {
    let lo = select(0u, x - r, x >= r);
    let hi = min(x + r + 1u, w);
    pl[bp.dst + row + x] = acc / f32(hi - lo);
    if (x + r + 1u < w) { acc += pl[bp.src + row + x + r + 1u]; }
    if (x >= r) { acc -= pl[bp.src + row + x - r]; }
  }
}

@compute @workgroup_size(64)
fn cs_blur_v(@builtin(global_invocation_id) id: vec3<u32>) {
  let x = id.x;
  let w = bp.w;
  let h = bp.h;
  if (x >= w) { return; }
  let r = bp.r;
  var acc = 0.0;
  for (var y = 0u; y < min(r + 1u, h); y++) { acc += pl[bp.src + y * w + x]; }
  for (var y = 0u; y < h; y++) {
    let lo = select(0u, y - r, y >= r);
    let hi = min(y + r + 1u, h);
    pl[bp.dst + y * w + x] = acc / f32(hi - lo);
    if (y + r + 1u < h) { acc += pl[bp.src + (y + r + 1u) * w + x]; }
    if (y >= r) { acc -= pl[bp.src + (y - r) * w + x]; }
  }
}

// ---------------------------------------------------------------- the picture on screen
// The CPU picture of the old settings, times the change (rawdev.rs rebase).
@compute @workgroup_size(256)
fn cs_composite(@builtin(global_invocation_id) id: vec3<u32>) {
  let i = id.x;
  let n = npx();
  if (i >= n) { return; }
  let w = u.size.x;
  let at = vec2<i32>(i32(i % w), i32(i / w));
  let base = textureLoad(baseTex, at, 0).xyz;
  let go = unpack4x8unorm(g[i]).xyz;
  let gn = unpack4x8unorm(g[n + i]).xyz;
  var o = base;
  if (any(go != gn)) {
    for (var k = 0; k < 3; k++) {
      let la = s2l(go[k]);
      let add = base[k] + gn[k] - go[k];
      let kk = sstep(0.01, 0.04, la);
      var v = add;
      if (kk > 0.0) {
        let mul = l2s(min(s2l(base[k]) * min(s2l(gn[k]) / max(la, 1e-6), 8.0), 1.0));
        v = add + (mul - add) * kk;
      }
      o[k] = clamp(v, 0.0, 1.0);
    }
  }
  textureStore(outTex, at, vec4<f32>(o, 1.0));
}
`;

/* ---------------------------------------------------------------- white balance (rawcolor.rs) */

const GPU_SRGB_TO_XYZ = [[0.4124564, 0.3575761, 0.1804375], [0.2126729, 0.7151522, 0.0721750], [0.0193339, 0.1191920, 0.9503041]];

function gpuPlanckXy(t) {
  t = Math.min(25000, Math.max(1667, t));
  const t2 = t * t, t3 = t2 * t;
  const x = t <= 4000 ? -0.2661239e9 / t3 - 0.2343589e6 / t2 + 0.8776956e3 / t + 0.179910 : -3.0258469e9 / t3 + 2.1070379e6 / t2 + 0.2226347e3 / t + 0.240390;
  const x2 = x * x, x3 = x2 * x;
  const y = t <= 2222 ? -1.1063814 * x3 - 1.34811020 * x2 + 2.18555832 * x - 0.20219683
    : t <= 4000 ? -0.9549476 * x3 - 1.37418593 * x2 + 2.09137015 * x - 0.16748867
    : 3.0817580 * x3 - 5.87338670 * x2 + 3.75112997 * x - 0.37001483;
  return [x, y];
}
const gpuXyToUv = (p) => { const d = -2 * p[0] + 12 * p[1] + 3; return [(4 * p[0]) / d, (6 * p[1]) / d]; };
const gpuUvToXy = (p) => { const d = 2 * p[0] - 8 * p[1] + 4; return [(3 * p[0]) / d, (2 * p[1]) / d]; };

/** The light a white balance of `temp` kelvin and `tint` corrects for (rawcolor::white_xy). */
function gpuWhiteXy(temp, tint) {
  const p = gpuXyToUv(gpuPlanckXy(temp));
  const a = gpuXyToUv(gpuPlanckXy(temp * 0.995)), b = gpuXyToUv(gpuPlanckXy(temp * 1.005));
  const tu = b[0] - a[0], tv = b[1] - a[1];
  const len = Math.max(Math.hypot(tu, tv), 1e-12);
  let n = [-tv / len, tu / len];
  if (n[1] < 0) n = [-n[0], -n[1]];
  return gpuUvToXy([p[0] + (n[0] * tint) / 3000, p[1] + (n[1] * tint) / 3000]);
}

/** Camera gains (green = 1) for the white balance sliders on a RAW photo (CameraColor::look). */
function gpuRawGains(S, temp, tint) {
  if (temp === 0 && tint === 0) return S.asShot;
  if (S.d65 && S.k) {
    const mired = Math.min(1e6 / 1800, Math.max(1e6 / 50000, 1e6 / S.k[0] - temp * 1.5));
    const T = 1e6 / mired, ti = Math.min(150, Math.max(-150, S.k[1] + tint * 1.5));
    let m = S.d65;
    if (S.a) {
      const gg = Math.min(1, Math.max(0, (1 / T - 1 / 6504) / (1 / 2856 - 1 / 6504)));
      m = S.d65.map((r, i) => r.map((v, j) => gg * S.a[i][j] + (1 - gg) * v));
    }
    const xy = gpuWhiteXy(T, ti);
    const xyz = [xy[0] / xy[1], 1, (1 - xy[0] - xy[1]) / xy[1]];
    const nn = m.map((r) => r[0] * xyz[0] + r[1] * xyz[1] + r[2] * xyz[2]);
    const g1 = Math.abs(nn[1]) > 1e-9 ? nn[1] : 1;
    const gains = [g1 / Math.max(nn[0], 1e-9), 1, g1 / Math.max(nn[2], 1e-9)];
    if (gains.every((v) => Number.isFinite(v) && v > 0)) return gains;
  }
  const tk = temp / 100, tn = tint / 100;
  const g = [Math.exp(tk * 0.3 + tn * 0.1), Math.exp(-tn * 0.22), Math.exp(-tk * 0.4 + tn * 0.1)];
  return [(S.asShot[0] * g[0]) / g[1], S.asShot[1], (S.asShot[2] * g[2]) / g[1]];
}

/* ---------------------------------------------------------------- develop sliders (develop.rs) */

/** Monotone cubic through the curve's points (develop.rs Spline), as a function. */
function gpuSpline(pts) {
  let p = (pts || []).map((q) => [Math.min(1, Math.max(0, q[0])), Math.min(1, Math.max(0, q[1]))]).sort((a, b) => a[0] - b[0]);
  p = p.filter((q, i) => i === 0 || Math.abs(q[0] - p[i - 1][0]) >= 1e-4);
  if (!p.length || p[0][0] > 0) p.unshift([0, p.length ? Math.min(p[0][1], p[0][0]) : 0]);
  if (p[p.length - 1][0] < 1) { const l = p[p.length - 1]; p.push([1, p.length === 1 ? 1 : Math.max(l[1], l[0])]); }
  const n = p.length, x = p.map((q) => q[0]), y = p.map((q) => q[1]);
  const d = [];
  for (let i = 0; i < n - 1; i++) d.push((y[i + 1] - y[i]) / Math.max(x[i + 1] - x[i], 1e-6));
  const m = new Array(n).fill(0);
  m[0] = d[0]; m[n - 1] = d[n - 2];
  for (let i = 1; i < n - 1; i++) m[i] = d[i - 1] * d[i] <= 0 ? 0 : (d[i - 1] + d[i]) * 0.5;
  for (let i = 0; i < n - 1; i++) {
    if (d[i] === 0) { m[i] = 0; m[i + 1] = 0; continue; }
    const a = m[i] / d[i], b = m[i + 1] / d[i], s = a * a + b * b;
    if (s > 9) { const t = 3 / Math.sqrt(s); m[i] = t * a * d[i]; m[i + 1] = t * b * d[i]; }
  }
  return (v) => {
    if (v <= x[0]) return y[0];
    if (v >= x[n - 1]) return y[n - 1];
    let i = 0;
    while (i < n - 2 && x[i + 1] <= v) i++;
    const h = x[i + 1] - x[i], t = (v - x[i]) / h, t2 = t * t, t3 = t2 * t;
    return (2 * t3 - 3 * t2 + 1) * y[i] + (t3 - 2 * t2 + t) * h * m[i] + (-2 * t3 + 3 * t2) * y[i + 1] + (t3 - t2) * h * m[i + 1];
  };
}

const gpuCurveFlat = (c) => (c || []).every((p) => Math.abs(p[0] - p[1]) < 1e-4);
const GPU_WHEEL = [[0, 29], [60, 110], [120, 142], [180, 195], [240, 264], [300, 328], [360, 389]];
function gpuWheelToOk(h) {
  h = ((h % 360) + 360) % 360;
  for (let i = 0; i < GPU_WHEEL.length - 1; i++) {
    const [a, b] = [GPU_WHEEL[i], GPU_WHEEL[i + 1]];
    if (h <= b[0]) return ((a[1] + ((b[1] - a[1]) * (h - a[0])) / (b[0] - a[0])) % 360 + 360) % 360;
  }
  return 29;
}

/** The uniform of one develop: the photo, the settings, and which of the two (0 old, 1 new). */
function gpuUniform(P, s, which) {
  const d = Object.assign({}, s.dev);
  const raw = P.kind === 1;
  const buf = new ArrayBuffer(512), f = new Float32Array(buf), ui = new Uint32Array(buf);
  let gains, ev = 1;
  if (raw) {
    gains = gpuRawGains(P, d.temp || 0, d.tint || 0);
    ev = Math.pow(2, d.exposure || 0);
    // The RAW develop takes these three; the colour panels then run without them.
    d.temp = 0; d.tint = 0; d.exposure = 0;
  } else {
    const tk = (d.temp || 0) / 100, tn = (d.tint || 0) / 100;
    const g = [Math.exp(tk * 0.3 + tn * 0.1), Math.exp(-tn * 0.22), Math.exp(-tk * 0.4 + tn * 0.1)];
    const y = 0.2126 * g[0] + 0.7152 * g[1] + 0.0722 * g[2], e = Math.pow(2, d.exposure || 0);
    gains = g.map((v) => (v / y) * e);
  }
  const z0 = (a) => (a || []).every((v) => !v);
  const zones = [d.gradeShadows, d.gradeMids, d.gradeHighs, d.gradeGlobal];
  const hsl = [d.hue, d.sat, d.lum];
  const anyHsl = hsl.some((a) => !z0(a));
  const curves = [d.curve, d.curveR, d.curveG, d.curveB];
  const flat = curves.map(gpuCurveFlat);
  const local = !!(d.highlights || d.shadows);
  const ident = !d.temp && !d.tint && !d.exposure && !d.contrast && !d.highlights && !d.shadows && !d.whites && !d.blacks
    && !d.texture && !d.clarity && !d.dehaze && !d.vibrance && !d.saturation && !anyHsl && zones.every(z0) && !d.gradeBalance && flat.every(Boolean);
  const tone = !!(d.contrast || d.whites || d.blacks || local || d.clarity || d.texture);
  const lab = anyHsl || zones.some((z) => (z && (z[1] || z[2]))) || !!d.vibrance || !!d.saturation;
  let flags = 0;
  if (ident) flags |= 1;
  else {
    if (d.dehaze) flags |= 2;
    if (tone) flags |= 4;
    if (local) flags |= 8;
    if (d.clarity) flags |= 16;
    if (d.texture) flags |= 32;
    if (lab) flags |= 64;
    if (anyHsl) flags |= 128;
    flat.forEach((fl, k) => { if (!fl) flags |= 256 << k; });
  }
  if (d.sharpen > 0) flags |= 4096;
  if (d.vignette) flags |= 8192;
  if (d.grain > 0) flags |= 16384;
  const long = Math.max(P.w, P.h);
  ui.set([P.w, P.h, P.kind, flags, which, Math.max(1, Math.floor((P.w * P.h) / 50000)), 0, 0], 0);
  f.set([gains[0], gains[1], gains[2], ev], 8);
  if (raw) {
    f.set([...P.clip, 1 / P.scale], 12);
    f.set([...P.m[0], 0, ...P.m[1], 0, ...P.m[2], 0], 16);
  }
  f.set([(d.contrast || 0) / 100, (d.highlights || 0) / 100, (d.shadows || 0) / 100, (d.whites || 0) / 100], 28);
  f.set([(d.blacks || 0) / 100, (d.clarity || 0) / 100, (d.texture || 0) / 100, (d.dehaze || 0) / 100], 32);
  f.set([(d.vibrance || 0) / 100, (d.saturation || 0) / 100, 0.5 + ((d.gradeBalance || 0) / 100) * 0.22, 0.12 + ((d.gradeBlending ?? 50) / 100) * 0.3], 36);
  f.set([((d.sharpen || 0) / 100) * 1.2, (d.vignette || 0) / 100, ((d.grain || 0) / 100) * 0.07, Math.max(long / 1500, 1)], 40);
  zones.forEach((z, k) => {
    z = z || [0, 0, 0];
    const a = (gpuWheelToOk(z[0]) * Math.PI) / 180, sat = (z[1] / 100) * 0.07;
    const v = [sat * Math.cos(a), sat * Math.sin(a), (z[2] / 100) * 0.12];
    f.set([...v, v.some((x) => x !== 0) ? 1 : 0], 44 + k * 4);
  });
  hsl.forEach((a, k) => f.set((a || []).concat([0, 0, 0, 0, 0, 0, 0, 0]).slice(0, 8), 60 + k * 8));
  // Curve tables (1024 steps each) for this develop.
  const tables = new Float32Array(4096);
  curves.forEach((c, k) => {
    if (flat[k]) return;
    const sp = gpuSpline(c);
    for (let i = 0; i < 1024; i++) tables[k * 1024 + i] = sp(i / 1023);
  });
  return { u: buf, curves: tables, flags };
}

/* ---------------------------------------------------------------- the card */

const GPU = {
  // "off" (not tried), "starting", "ready", "failed" (the app keeps its CPU preview).
  state: "off",
  why: "",
  device: null, pipes: null, layout: null, canvas: null, ctx: null,
  // The photo whose data is on the card: { key, w, h, n, kind, ..., buffers }.
  photo: null,
  // The CPU picture the preview starts from, and its settings (JSON, and without the colour panels).
  baseKey: null, baseRest: null,
  showing: false, frame: 0, inFlight: false, loading: null,
  // How long the last frames took (ms): a card that keeps taking longer than SLOW_MS a frame
  // is no faster than the CPU preview, so the app goes back to that one.
  times: [], SLOW_MS: 120,
  // Tests on a machine without a graphics card use a software one (see gpuReady).
  allowSoft: false,
};

/** Start WebGPU once (true when it can be used). */
async function gpuReady() {
  if (GPU.state === "ready") return true;
  if (GPU.state === "failed") return false;
  if (GPU.state === "starting") return (await GPU.starting) === true;
  GPU.state = "starting";
  GPU.starting = (async () => {
    try {
      if (!navigator.gpu) throw new Error("WebGPU không có trên máy này");
      const adapter = await navigator.gpu.requestAdapter({ powerPreference: "high-performance" });
      if (!adapter) throw new Error("không có card đồ hoạ dùng được");
      // A graphics card the computer imitates on its CPU (no driver, remote desktop) is slower
      // than the app's own CPU preview.
      if ((adapter.isFallbackAdapter || (adapter.info && adapter.info.isFallbackAdapter)) && !GPU.allowSoft) throw new Error("chỉ có card đồ hoạ giả lập bằng CPU");
      const device = await adapter.requestDevice();
      const module = device.createShaderModule({ code: GPU_WGSL });
      const info = await module.getCompilationInfo();
      const errs = info.messages.filter((m) => m.type === "error");
      if (errs.length) throw new Error("shader: " + errs.map((m) => `${m.lineNum}:${m.linePos} ${m.message}`).join("; "));
      const B = GPUShaderStage.COMPUTE;
      const layout = device.createBindGroupLayout({ entries: [
        { binding: 0, visibility: B, buffer: { type: "uniform", hasDynamicOffset: true } },
        { binding: 1, visibility: B, buffer: { type: "read-only-storage" } },
        { binding: 2, visibility: B, buffer: { type: "storage" } },
        { binding: 3, visibility: B, buffer: { type: "storage" } },
        { binding: 4, visibility: B, buffer: { type: "storage" } },
        { binding: 5, visibility: B, buffer: { type: "read-only-storage" } },
        { binding: 6, visibility: B, buffer: { type: "storage" } },
        { binding: 7, visibility: B, buffer: { type: "uniform", hasDynamicOffset: true } },
        { binding: 8, visibility: B, texture: { sampleType: "float" } },
        { binding: 9, visibility: B, storageTexture: { access: "write-only", format: "rgba8unorm" } },
      ] });
      const pl = device.createPipelineLayout({ bindGroupLayouts: [layout] });
      const names = ["cs_start", "cs_air_clear", "cs_air_hist", "cs_air_pick", "cs_dehaze", "cs_l0", "cs_local", "cs_clarity", "cs_texture", "cs_tone_apply", "cs_colour", "cs_effects", "cs_blur_h", "cs_blur_v", "cs_composite"];
      const pipes = {};
      await Promise.all(names.map(async (n) => { pipes[n] = await device.createComputePipelineAsync({ layout: pl, compute: { module, entryPoint: n } }); }));
      device.lost.then((i) => { GPU.state = "failed"; GPU.why = "mất card đồ hoạ: " + i.message; console.warn("GPU:", GPU.why); gpuHide(); });
      device.addEventListener("uncapturederror", (e) => { console.warn("GPU:", e.error.message); GPU.state = "failed"; GPU.why = e.error.message; gpuHide(); });
      Object.assign(GPU, { device, pipes, layout, state: "ready" });
      return true;
    } catch (e) {
      GPU.state = "failed";
      GPU.why = String(e && e.message ? e.message : e);
      console.warn("Xem trước bằng GPU không dùng được:", GPU.why);
      return false;
    }
  })();
  return (await GPU.starting) === true;
}

/** The photo's data from the app: header, then pixels (see op_gpu_source). */
function gpuReadSource(buf) {
  const v = new DataView(buf);
  if (v.getUint32(0, true) !== 0x474d5653) throw new Error("dữ liệu ảnh không đúng"); // "SVMG"
  const kind = v.getUint32(8, true), w = v.getUint32(12, true), h = v.getUint32(16, true);
  const fl = (at) => v.getFloat32(at, true);
  const m3 = (at) => [0, 1, 2].map((i) => [0, 1, 2].map((j) => fl(at + (i * 3 + j) * 4)));
  const S = { kind, w, h, n: w * h, pixels: new Uint8Array(buf, 256) };
  if (kind === 1) {
    S.scale = fl(20);
    S.asShot = [fl(24), fl(28), fl(32)];
    S.clip = [fl(36), fl(40), fl(44)];
    S.m = m3(48);
    S.d65 = v.getUint32(84, true) ? m3(88) : null;
    S.a = v.getUint32(124, true) ? m3(128) : null;
    S.k = v.getUint32(172, true) ? [fl(164), fl(168)] : null;
  }
  return S;
}

/** Blur radii of the photo's size (develop.rs px, retouch.rs soft_blur), in box blur passes. */
function gpuBlurs(w, h) {
  const long = Math.max(w, h);
  const px = (frac) => Math.max(1, Math.round(long * frac));
  const r3 = (r) => Math.max(1, Math.round(r / 1.6));
  return { dehaze: r3(px(0.02)), local: r3(px(0.025)), clarity: r3(px(0.012)), texture: r3(px(0.0025)), sharp: r3(Math.max(1, Math.round(long / 6000))) };
}

/** Put photo `idx` of session `sid` on the card (once per photo; asks made meanwhile for the
 *  same photo wait for the same load). */
async function gpuLoadPhoto(sid, idx) {
  const key = `${sid}:${idx}`;
  if (GPU.photo && GPU.photo.key === key) return GPU.photo;
  if (GPU.pending && GPU.pending.key === key) return GPU.pending.p;
  const p = gpuLoadPhotoNow(sid, idx, key);
  GPU.pending = { key, p };
  try {
    return await p;
  } finally {
    if (GPU.pending && GPU.pending.p === p) GPU.pending = null;
  }
}

async function gpuLoadPhotoNow(sid, idx, key) {
  const buf = await T.core.invoke("bin", { cmd: "retouch_gpu_source", args: { id: sid, idx } });
  // Another photo was asked for meanwhile: this one is not put on the card.
  if (GPU.pending && GPU.pending.key !== key) throw new Error("đã sang ảnh khác");
  const S = gpuReadSource(buf instanceof ArrayBuffer ? buf : new Uint8Array(buf).buffer);
  const dev = GPU.device;
  const old = GPU.photo;
  GPU.photo = null;
  GPU.baseKey = null;
  GPU.canvasFor = null;
  if (old) for (const b of old.destroy) b.destroy();
  const U = GPUBufferUsage;
  const n = S.n;
  const mk = (size, usage) => dev.createBuffer({ size: Math.max(16, Math.ceil(size / 4) * 4), usage });
  const P = Object.assign(S, { key });
  P.src = mk(S.pixels.byteLength, U.STORAGE | U.COPY_DST);
  dev.queue.writeBuffer(P.src, 0, S.pixels);
  delete P.pixels;
  P.lin = mk(n * 16, U.STORAGE);
  P.planes = mk(n * 16, U.STORAGE);
  P.g = mk(n * 8, U.STORAGE | U.COPY_SRC);
  P.curves = mk(2 * 4096 * 4, U.STORAGE | U.COPY_DST);
  P.air = mk(4097 * 4, U.STORAGE);
  P.uni = mk(1024, U.UNIFORM | U.COPY_DST);
  // Blur passes: for each kind, three box blurs, each across then down (plane offsets in floats).
  const R = gpuBlurs(S.w, S.h);
  const kinds = { dehaze: [0, 1], local: [1, 3], clarity: [1, 3], texture: [1, 3], sharp: [0, 1] };
  P.blurSlot = {};
  const bpData = new Uint32Array(Object.keys(kinds).length * 6 * 64);
  Object.keys(kinds).forEach((k, ki) => {
    const [from, to] = kinds[k];
    P.blurSlot[k] = ki * 6;
    const steps = [[from, 2], [2, to], [to, 2], [2, to], [to, 2], [2, to]];
    steps.forEach(([a, b], si) => bpData.set([S.w, S.h, R[k], a * n, b * n, 0, 0, 0], (ki * 6 + si) * 64));
  });
  P.bp = mk(bpData.byteLength, U.UNIFORM | U.COPY_DST);
  dev.queue.writeBuffer(P.bp, 0, bpData);
  P.out = dev.createTexture({ size: [S.w, S.h], format: "rgba8unorm", usage: GPUTextureUsage.STORAGE_BINDING | GPUTextureUsage.COPY_SRC });
  P.base = dev.createTexture({ size: [S.w, S.h], format: "rgba8unorm", usage: GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST | GPUTextureUsage.RENDER_ATTACHMENT });
  P.destroy = [P.src, P.lin, P.planes, P.g, P.curves, P.air, P.uni, P.bp, P.out, P.base];
  P.group = dev.createBindGroup({ layout: GPU.layout, entries: [
    { binding: 0, resource: { buffer: P.uni, size: 512 } },
    { binding: 1, resource: { buffer: P.src } },
    { binding: 2, resource: { buffer: P.lin } },
    { binding: 3, resource: { buffer: P.planes } },
    { binding: 4, resource: { buffer: P.g } },
    { binding: 5, resource: { buffer: P.curves } },
    { binding: 6, resource: { buffer: P.air } },
    { binding: 7, resource: { buffer: P.bp, size: 32 } },
    { binding: 8, resource: P.base.createView() },
    { binding: 9, resource: P.out.createView() },
  ] });
  GPU.photo = P;
  return P;
}

/** Record one develop of the photo (uniform slot `which`) into `pass`. */
function gpuEncodeDevelop(pass, P, flags, which) {
  const uo = which * 512;
  const per = (name) => {
    pass.setPipeline(GPU.pipes[name]);
    pass.setBindGroup(0, P.group, [uo, 0]);
    pass.dispatchWorkgroups(Math.ceil(P.n / 256));
  };
  const one = (name, groups) => {
    pass.setPipeline(GPU.pipes[name]);
    pass.setBindGroup(0, P.group, [uo, 0]);
    pass.dispatchWorkgroups(groups);
  };
  const blur = (kind) => {
    for (let k = 0; k < 6; k++) {
      pass.setPipeline(GPU.pipes[k % 2 ? "cs_blur_v" : "cs_blur_h"]);
      pass.setBindGroup(0, P.group, [uo, (P.blurSlot[kind] + k) * 256]);
      pass.dispatchWorkgroups(Math.ceil((k % 2 ? P.w : P.h) / 64));
    }
  };
  per("cs_start");
  if (flags & 2) { blur("dehaze"); one("cs_air_clear", 17); per("cs_air_hist"); one("cs_air_pick", 1); per("cs_dehaze"); }
  if (flags & 4) {
    per("cs_l0");
    if (flags & 8) { blur("local"); per("cs_local"); }
    if (flags & 16) { blur("clarity"); per("cs_clarity"); }
    if (flags & 32) { blur("texture"); per("cs_texture"); }
    per("cs_tone_apply");
  }
  per("cs_colour");
  if (flags & 4096) blur("sharp");
  per("cs_effects");
}

/** Settings without the colour panels (what the CPU picture must share with the preview). */
const gpuRest = (s) => JSON.stringify(s, (k, v) => (k === "dev" ? undefined : v));

/** The CPU picture now on screen (a sharp preview made with `key` settings) becomes the start
 *  of the GPU preview of photo `idx`. */
async function gpuSetBase(sid, idx, path, key, alive = () => true) {
  if (!(await gpuReady())) return false;
  // Only the newest ask changes the card (an older one may still be loading).
  const job = (GPU.loading = Symbol("base"));
  const latest = () => GPU.loading === job;
  try {
    const P = await gpuLoadPhoto(sid, idx);
    // A newer picture replaced this one on screen meanwhile (its file may be gone already).
    if (!latest() || !alive()) return false;
    const bytes = await T.core.invoke("bin", { cmd: "file_bytes", args: { path } });
    if (!latest() || GPU.photo !== P) return false;
    // An ArrayBuffer from the app (a plain list of numbers on an IPC that can't send bytes).
    const blob = new Blob([bytes instanceof ArrayBuffer ? bytes : new Uint8Array(bytes)], { type: path.toLowerCase().endsWith(".png") ? "image/png" : "image/jpeg" });
    const bmp = await createImageBitmap(blob, { colorSpaceConversion: "none", premultiplyAlpha: "none" });
    if (!latest() || GPU.photo !== P) { bmp.close(); return false; }
    if (bmp.width !== P.w || bmp.height !== P.h) { bmp.close(); GPU.baseKey = null; return false; }
    const dev = GPU.device;
    dev.queue.copyExternalImageToTexture({ source: bmp }, { texture: P.base }, [P.w, P.h]);
    bmp.close();
    const s = JSON.parse(key);
    const U0 = gpuUniform(P, s, 0);
    dev.queue.writeBuffer(P.uni, 0, U0.u);
    dev.queue.writeBuffer(P.curves, 0, U0.curves);
    const enc = dev.createCommandEncoder();
    const pass = enc.beginComputePass();
    gpuEncodeDevelop(pass, P, U0.flags, 0);
    pass.end();
    dev.queue.submit([enc.finish()]);
    GPU.baseKey = key;
    GPU.baseRest = gpuRest(s);
    return true;
  } catch (e) {
    // A preview replaced by a newer one meanwhile, or another photo: the newer ask follows.
    if (latest() && alive()) console.warn("GPU: không nạp được ảnh", e);
    return false;
  } finally {
    if (latest()) GPU.loading = null;
  }
}

/** Can the card show settings `s` on photo `idx` now? Not with a cut-out or plain colour
 *  background: the CPU puts those in after the colours, so they must not change with them. */
function gpuCan(idx, s) {
  return GPU.state === "ready" && GPU.photo && GPU.photo.key === `${st.sid}:${idx}` && GPU.baseKey !== null
    && GPU.baseRest === gpuRest(s) && s.background !== "transparent" && s.background !== "color";
}

/** Draw settings `s` (on the next frame: many slider moves, one picture each frame; while
 *  the card is still busy with a frame, it draws the newest settings once that one is done, so
 *  a slow card never falls behind the slider). */
function gpuDraw(s) {
  GPU.want = s;
  if (GPU.frame || GPU.inFlight) return;
  GPU.frame = requestAnimationFrame(gpuFrame);
}

function gpuFrame() {
  GPU.frame = 0;
  const P = GPU.photo;
  const want = GPU.want;
  if (!P || GPU.state !== "ready" || !want) return;
  const dev = GPU.device;
  const canvas = document.getElementById("rtGpu");
  if (!canvas) return;
  if (GPU.canvasFor !== P) {
    canvas.width = P.w;
    canvas.height = P.h;
    GPU.ctx = canvas.getContext("webgpu");
    GPU.ctx.configure({ device: dev, format: "rgba8unorm", usage: GPUTextureUsage.COPY_DST | GPUTextureUsage.RENDER_ATTACHMENT, alphaMode: "opaque" });
    GPU.canvasFor = P;
  }
  const U1 = gpuUniform(P, want, 1);
  dev.queue.writeBuffer(P.uni, 512, U1.u);
  dev.queue.writeBuffer(P.curves, 4096 * 4, U1.curves);
  const enc = dev.createCommandEncoder();
  const pass = enc.beginComputePass();
  gpuEncodeDevelop(pass, P, U1.flags, 1);
  pass.setPipeline(GPU.pipes.cs_composite);
  pass.setBindGroup(0, P.group, [512, 0]);
  pass.dispatchWorkgroups(Math.ceil(P.n / 256));
  pass.end();
  enc.copyTextureToTexture({ texture: P.out }, { texture: GPU.ctx.getCurrentTexture() }, [P.w, P.h]);
  dev.queue.submit([enc.finish()]);
  GPU.drawnKey = JSON.stringify(want);
  gpuShow(true);
  GPU.inFlight = true;
  const t0 = performance.now();
  const next = () => {
    GPU.inFlight = false;
    gpuTimed(performance.now() - t0);
    if (GPU.want && GPU.want !== want && GPU.state === "ready") gpuDraw(GPU.want);
  };
  dev.queue.onSubmittedWorkDone().then(next, next);
}

/** Note how long a frame took; three slow frames out of the last five turn the card off. */
function gpuTimed(ms) {
  GPU.times.push(ms);
  if (GPU.times.length > 5) GPU.times.shift();
  if (GPU.allowSoft || GPU.times.filter((t) => t > GPU.SLOW_MS).length < 3) return;
  GPU.state = "failed";
  GPU.why = `card đồ hoạ chậm (${GPU.times.map((t) => Math.round(t)).join(", ")} ms một khung)`;
  console.warn("GPU:", GPU.why);
  gpuHide();
}

function gpuShow(on) {
  GPU.showing = on;
  const c = document.getElementById("rtGpu");
  if (c) c.hidden = !on;
}

function gpuHide() {
  if (GPU.frame) { cancelAnimationFrame(GPU.frame); GPU.frame = 0; }
  GPU.want = null;
  gpuShow(false);
}

/** The developed preview as RGBA bytes (tests, and a later histogram). */
async function gpuReadPixels() {
  const P = GPU.photo;
  if (!P) return null;
  const dev = GPU.device;
  const row = Math.ceil((P.w * 4) / 256) * 256;
  const buf = dev.createBuffer({ size: row * P.h, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ });
  const enc = dev.createCommandEncoder();
  enc.copyTextureToBuffer({ texture: P.out }, { buffer: buf, bytesPerRow: row }, [P.w, P.h]);
  dev.queue.submit([enc.finish()]);
  await buf.mapAsync(GPUMapMode.READ);
  const src = new Uint8Array(buf.getMappedRange());
  const px = new Uint8Array(P.w * P.h * 4);
  for (let y = 0; y < P.h; y++) px.set(src.subarray(y * row, y * row + P.w * 4), y * P.w * 4);
  buf.unmap();
  buf.destroy();
  return { w: P.w, h: P.h, px };
}
