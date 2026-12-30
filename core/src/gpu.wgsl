// The develop sliders of develop.rs (apply_colour, effects) on the graphics card, for gpu.rs.
// Line for line the CPU maths (app/ui/gpu.js is the same maths for the live preview), with the
// CPU's own tables for sRGB, so a photo saved on the card is the one the CPU would have made, to
// within rounding. The photo stays as the CPU has it: RGB bytes, four to a word.

struct U {
  size: vec4<u32>,   // w, h, flags, pixels
  misc: vec4<u32>,   // haze sample step, samples, quads
  gains: vec4<f32>,  // light gains (white balance and exposure), w = airlight
  tone: vec4<f32>,   // contrast, highlights, shadows, whites (/100)
  tone2: vec4<f32>,  // blacks, clarity, texture, dehaze (/100)
  col: vec4<f32>,    // vibrance, saturation (/100), grading split, width
  fx: vec4<f32>,     // sharpen k, vignette k, grain k, grain cell
  zs: vec4<f32>, zm: vec4<f32>, zh: vec4<f32>, zg: vec4<f32>,  // grading pushes (a, b, L, on)
  hue: array<vec4<f32>, 2>, sat: array<vec4<f32>, 2>, lum: array<vec4<f32>, 2>,
};
struct BP { w: u32, h: u32, r: u32, pad: u32 };

@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<storage, read_write> px: array<u32>;
// Planes: a = haze (then lightness for sharpening), c = a blurred plane, d = lightness after the
// tone sliders.
@group(0) @binding(2) var<storage, read_write> pa: array<f32>;
@group(0) @binding(3) var<storage, read_write> pc: array<f32>;
@group(0) @binding(4) var<storage, read_write> pd: array<f32>;
// Curves (4 × 1024), sRGB byte → linear (256), linear → sRGB (4097 steps): develop.rs tables.
@group(0) @binding(5) var<storage, read> tabs: array<f32>;
@group(0) @binding(6) var<storage, read_write> samp: array<f32>;

@group(0) @binding(7) var<uniform> bp: BP;
@group(0) @binding(8) var<storage, read> bin: array<f32>;
@group(0) @binding(9) var<storage, read_write> bout: array<f32>;

const F_DEHAZE: u32 = 2u; const F_TONE: u32 = 4u; const F_LOCAL: u32 = 8u;
const F_CLAR: u32 = 16u; const F_TEX: u32 = 32u; const F_LAB: u32 = 64u; const F_HSL: u32 = 128u;
const F_CM: u32 = 256u; const F_CR: u32 = 512u; const F_CG: u32 = 1024u; const F_CB: u32 = 2048u;
const F_SHARP: u32 = 4096u; const F_VIG: u32 = 8192u; const F_GRAIN: u32 = 16384u;
const TO_LIN: u32 = 4096u;
const TO_SRGB: u32 = 4352u;
// Work items: a 2D grid of workgroups GX wide (gpu.rs), as one dimension holds at most 65535.
const GX: u32 = 1024u;

fn item(wid: vec3<u32>, lid: u32) -> u32 { return (wid.y * GX + wid.x) * 256u + lid; }
fn has(f: u32) -> bool { return (u.size.z & f) != 0u; }
fn sstep(e0: f32, e1: f32, x: f32) -> f32 { let t = clamp((x - e0) / (e1 - e0), 0.0, 1.0); return t * t * (3.0 - 2.0 * t); }
fn pw(x: f32, y: f32) -> f32 { if (x <= 0.0) { return 0.0; } return pow(x, y); }
fn s2l(v: f32) -> f32 { if (v <= 0.04045) { return v / 12.92; } return pow((v + 0.055) / 1.055, 2.4); }
fn lum(c: vec3<f32>) -> f32 { return 0.2126 * c.x + 0.7152 * c.y + 0.0722 * c.z; }
// f32::round then clamp, for values the CPU rounds as bytes.
fn q(v: vec3<f32>) -> vec3<f32> { return clamp(floor(v + vec3<f32>(0.5)), vec3<f32>(0.0), vec3<f32>(255.0)); }

// The CPU's lin → sRGB: a table of 4096 steps, the formula past white.
fn enc(v: f32) -> f32 {
  if (v <= 0.0) { return 0.0; }
  if (v >= 1.0) { return 1.055 * pow(v, 1.0 / 2.4) - 0.055; }
  let f = v * 4096.0;
  let i = u32(f);
  let a = f - f32(i);
  let t0 = tabs[TO_SRGB + i];
  return t0 + (tabs[TO_SRGB + min(i + 1u, 4096u)] - t0) * a;
}

fn byte(b: u32) -> u32 { return (px[b >> 2u] >> ((b & 3u) * 8u)) & 255u; }
fn rgb8(i: u32) -> vec3<u32> { let b = 3u * i; return vec3<u32>(byte(b), byte(b + 1u), byte(b + 2u)); }

// ---------------------------------------------------------------- apply_colour

// Linear light with white balance and exposure.
fn start(p: vec3<u32>) -> vec3<f32> {
  return vec3<f32>(tabs[TO_LIN + p.x], tabs[TO_LIN + p.y], tabs[TO_LIN + p.z]) * u.gains.xyz;
}

fn dehaze(c0: vec3<f32>, hz: f32) -> vec3<f32> {
  let air = u.gains.w;
  let k = u.tone2.w;
  if (k > 0.0) {
    let tr = max(1.0 - k * 0.8 * min(hz / air, 1.0), 0.2);
    return max((c0 - vec3<f32>(air * (1.0 - tr))) / tr, vec3<f32>(0.0));
  }
  let f = -k * 0.45;
  return c0 * (1.0 - f) + vec3<f32>(air * 0.85 * f);
}

fn lin_at(i: u32, p: vec3<u32>) -> vec3<f32> {
  let c = start(p);
  if (has(F_DEHAZE)) { return dehaze(c, pa[i]); }
  return c;
}

// The darkest channel, which the haze is made from.
@compute @workgroup_size(256)
fn cs_dark(@builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
  let i = item(wid, lid);
  if (i >= u.size.w) { return; }
  let c = start(rgb8(i));
  pa[i] = min(c.x, min(c.y, c.z));
}

// Every step-th value of the haze, for the airlight (picked on the CPU, as develop.rs does).
@compute @workgroup_size(256)
fn cs_gather(@builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
  let k = item(wid, lid);
  if (k >= u.misc.y) { return; }
  samp[k] = pa[k * u.misc.x];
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

fn l0_at(c: vec3<f32>) -> f32 { return pw(max(lum(c), 0.0), 1.0 / 2.2); }

@compute @workgroup_size(256)
fn cs_l0(@builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
  let i = item(wid, lid);
  if (i >= u.size.w) { return; }
  pd[i] = tone_global(l0_at(lin_at(i, rgb8(i))));
}

@compute @workgroup_size(256)
fn cs_local(@builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
  let i = item(wid, lid);
  if (i >= u.size.w) { return; }
  let x = pd[i];
  pd[i] = x + tone_local(pc[i] * 0.65 + x * 0.35);
}

@compute @workgroup_size(256)
fn cs_clarity(@builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
  let i = item(wid, lid);
  if (i >= u.size.w) { return; }
  let x = pd[i];
  let b = pc[i];
  let k = u.tone2.y;
  let cb = clamp(b, 0.0, 1.0);
  let mid = pw(4.0 * cb * (1.0 - cb), 0.7);
  let det = clamp(x - b, -0.25, 0.25);
  pd[i] = x + det * k * select(0.8, 0.9, k > 0.0) * mid;
}

@compute @workgroup_size(256)
fn cs_texture(@builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
  let i = item(wid, lid);
  if (i >= u.size.w) { return; }
  let x = pd[i];
  let k = u.tone2.z;
  let det = clamp(x - pc[i], -0.15, 0.15);
  pd[i] = x + det * k * select(0.85, 1.1, k > 0.0);
}

fn tone_apply(c: vec3<f32>, a: f32, b: f32) -> vec3<f32> {
  let y0 = pw(max(a, 1e-4), 2.2);
  let y1 = pw(max(b, 0.0), 2.2);
  // Near black the ratio is unreliable: lift toward grey instead of amplifying noise.
  if (a < 0.02) {
    let add = max(y1 - y0, 0.0);
    let r = min(y1 / y0, 4.0);
    let f = max(min(r, 1.0), select(1.0, r, y1 < y0));
    return c * f + vec3<f32>(add);
  }
  return c * (y1 / y0);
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
  return tabs[off + i] + (tabs[off + j] - tabs[off + i]) * a;
}

// The cube root, one Newton step past the card's pow (as exact as the CPU's cbrt).
fn cbrt(x: f32) -> f32 {
  if (x <= 0.0) { return 0.0; }
  let y = exp2(log2(x) / 3.0);
  return y - (y * y * y - x) / (3.0 * y * y);
}

fn oklab(c: vec3<f32>) -> vec3<f32> {
  let l = cbrt(max(0.4122214708 * c.x + 0.5363325363 * c.y + 0.0514459929 * c.z, 0.0));
  let m = cbrt(max(0.2119034982 * c.x + 0.6806995451 * c.y + 0.1073969566 * c.z, 0.0));
  let s = cbrt(max(0.0883024619 * c.x + 0.2817188376 * c.y + 0.6299787005 * c.z, 0.0));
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

// OKLab back to linear sRGB, pulling the chroma in (same hue, same lightness) until it fits.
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
  var bh = array<f32, 8>(29.0, 58.0, 105.0, 142.0, 195.0, 255.0, 295.0, 330.0);
  let h = h0 - 360.0 * floor(h0 / 360.0);
  let hh = select(h, h + 360.0, h < bh[0]);
  for (var i = 0u; i < 8u; i++) {
    let a = bh[i];
    var b = bh[0] + 360.0;
    if (i < 7u) { b = bh[i + 1u]; }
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
    // Pure white and black stay neutral.
    let edge = sstep(0.0, 0.08, lv) * sstep(1.0, 0.92, lv);
    return vec3<f32>(o.x + z.z * wgt * max(lv, 0.05) * max(1.0 - lv, 0.05) * 4.0, o.y + z.x * wgt * edge, o.z + z.y * wgt * edge);
  }
  return o;
}

// HSL, vibrance, saturation and colour grading in OKLab. The hue turns by a rotation of (a, b),
// so a colour whose hue is not moved keeps its (a, b) exactly, as on the CPU.
fn lab_step(s0: vec3<f32>) -> vec3<f32> {
  let li = vec3<f32>(s2l(clamp(s0.x, 0.0, 1.0)), s2l(clamp(s0.y, 0.0, 1.0)), s2l(clamp(s0.z, 0.0, 1.0)));
  var o = oklab(li);
  let chroma0 = sqrt(o.y * o.y + o.z * o.z);
  var chroma = chroma0;
  let hue = degrees(atan2(o.z, o.y));
  var turn = 0.0;
  // Skin hues (orange, mid lightness) are held back from vibrance, like Lightroom.
  let skin = sstep(35.0, 15.0, abs(hue - 55.0)) * sstep(0.02, 0.05, chroma) * sstep(0.16, 0.10, chroma);
  if (has(F_HSL) && chroma > 1e-4) {
    let bw = bands(hue);
    let dh = band_of(0u, bw);
    let ds = band_of(1u, bw);
    let dl = band_of(2u, bw);
    // Weak colours move less: greys never pick up a band's change.
    let colour = sstep(0.0, 0.06, chroma);
    turn = dh / 100.0 * 28.0 * colour;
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
  if (chroma0 > 0.0) {
    let k = chroma / chroma0;
    let a = o.y;
    let b = o.z;
    if (turn != 0.0) {
      let r = radians(turn);
      let cs = cos(r);
      let sn = sin(r);
      o.y = k * (a * cs - b * sn);
      o.z = k * (a * sn + b * cs);
    } else {
      o.y = a * k;
      o.z = b * k;
    }
  } else {
    o.y = 0.0;
    o.z = 0.0;
  }
  let lv = clamp(o.x, 0.0, 1.0);
  let tt = sstep(u.col.z - u.col.w, u.col.z + u.col.w, lv);
  o = zone(o, u.zs, (1.0 - tt) * (1.0 - tt), lv);
  o = zone(o, u.zm, 2.0 * tt * (1.0 - tt), lv);
  o = zone(o, u.zh, tt * tt, lv);
  o = zone(o, u.zg, 1.0, lv);
  let back = oklab_fit(o);
  return vec3<f32>(enc(max(back.x, 0.0)), enc(max(back.y, 0.0)), enc(max(back.z, 0.0)));
}

// One pixel through every colour step: bytes in, bytes out (0–255 as floats).
fn colour(i: u32, p: vec3<u32>) -> vec3<f32> {
  var c = lin_at(i, p);
  if (has(F_TONE)) { c = tone_apply(c, l0_at(c), pd[i]); }
  // Over white: keep the hue, give up saturation (instead of turning yellow / cyan).
  let m = max(c.x, max(c.y, c.z));
  if (m > 0.92) {
    let y = lum(c);
    let tgt = shoulder(m);
    if (y >= tgt) { c = vec3<f32>(tgt); } else {
      let k = clamp((m - tgt) / max(m - y, 1e-6), 0.0, 1.0);
      c = c + (vec3<f32>(y) - c) * k;
    }
  }
  var s = vec3<f32>(enc(c.x), enc(c.y), enc(c.z));
  if (has(F_CM)) { s = vec3<f32>(lookup(0u, s.x), lookup(0u, s.y), lookup(0u, s.z)); }
  if (has(F_CR)) { s.x = lookup(1024u, s.x); }
  if (has(F_CG)) { s.y = lookup(2048u, s.y); }
  if (has(F_CB)) { s.z = lookup(3072u, s.z); }
  if (has(F_LAB)) { s = lab_step(s); }
  return floor(clamp(s * 255.0 + vec3<f32>(0.5), vec3<f32>(0.0), vec3<f32>(255.0)));
}

fn luma8(p: vec3<f32>) -> f32 { return (0.299 * p.x + 0.587 * p.y + 0.114 * p.z) / 255.0; }

// ---------------------------------------------------------------- effects

fn hash(x: u32, y: u32) -> f32 {
  var h = (x * 374761393u) ^ (y * 668265263u);
  h = (h ^ (h >> 13u)) * 1274126177u;
  h = h ^ (h >> 16u);
  return f32(h & 0xffffu) / 65535.0;
}

// Sharpening, vignette, grain on one finished pixel (bytes as floats).
fn effects(i: u32, p0: vec3<f32>) -> vec3<f32> {
  var p = p0;
  let w = u.size.x;
  let x = i % w;
  let y = i / w;
  if (has(F_SHARP)) {
    let det = clamp(pa[i] - pc[i], -0.12, 0.12);
    // Flat areas (noise) less.
    let gate = sstep(0.004, 0.02, abs(det));
    p = q(p + vec3<f32>(det * u.fx.x * gate * 255.0));
  }
  if (has(F_VIG)) {
    let cx = f32(w) * 0.5;
    let cy = f32(u.size.y) * 0.5;
    let dx = (f32(x) - cx) / cx;
    let dy = (f32(y) - cy) / cy;
    let rmax = sqrt(cx * cx + cy * cy);
    let r = min(sqrt((dx * dx + dy * dy) * 0.5), 1.0) * sqrt(cx * cx + cy * cy) / rmax;
    let f = sstep(0.35, 1.0, r);
    let k = u.fx.y;
    let v = p / 255.0;
    var o: vec3<f32>;
    if (k < 0.0) { o = v * (1.0 + k * 0.75 * f); } else { o = v + (vec3<f32>(1.0) - v) * k * 0.75 * f; }
    p = floor(clamp(o * 255.0 + vec3<f32>(0.5), vec3<f32>(0.0), vec3<f32>(255.0)));
  }
  if (has(F_GRAIN)) {
    // Grain size follows the picture: one grain ≈ 1/1500 of the long side.
    let cell = u.fx.w;
    let n = hash(u32(f32(x) / cell), u32(f32(y) / cell)) - 0.5;
    let v = luma8(p);
    let mid = 0.4 + 2.4 * v * (1.0 - v);
    p = q(p + vec3<f32>(n * u.fx.z * mid * 255.0));
  }
  return p;
}

// ---------------------------------------------------------------- four pixels to three words

fn unpack4(j: u32) -> array<vec3<u32>, 4> {
  let w0 = px[3u * j];
  let w1 = px[3u * j + 1u];
  let w2 = px[3u * j + 2u];
  return array<vec3<u32>, 4>(
    vec3<u32>(w0 & 255u, (w0 >> 8u) & 255u, (w0 >> 16u) & 255u),
    vec3<u32>(w0 >> 24u, w1 & 255u, (w1 >> 8u) & 255u),
    vec3<u32>((w1 >> 16u) & 255u, w1 >> 24u, w2 & 255u),
    vec3<u32>((w2 >> 8u) & 255u, (w2 >> 16u) & 255u, w2 >> 24u));
}

fn pack4(j: u32, o: array<vec3<u32>, 4>) {
  px[3u * j] = o[0].x | (o[0].y << 8u) | (o[0].z << 16u) | (o[1].x << 24u);
  px[3u * j + 1u] = o[1].y | (o[1].z << 8u) | (o[2].x << 16u) | (o[2].y << 24u);
  px[3u * j + 2u] = o[2].z | (o[3].x << 8u) | (o[3].y << 16u) | (o[3].z << 24u);
}

// The colour steps (and the effects when they follow in the same job, which need the lightness of
// every finished pixel first: then only that is kept here, in plane a).
@compute @workgroup_size(256)
fn cs_colour(@builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
  let j = item(wid, lid);
  if (j >= u.misc.z) { return; }
  var p = unpack4(j);
  for (var k = 0u; k < 4u; k++) {
    let i = 4u * j + k;
    if (i < u.size.w) {
      let o = colour(i, p[k]);
      if (has(F_SHARP)) { pa[i] = luma8(o); }
      p[k] = vec3<u32>(o);
    }
  }
  pack4(j, p);
}

// Lightness of the photo as it is, for sharpening when the colour steps ran earlier.
@compute @workgroup_size(256)
fn cs_luma(@builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
  let i = item(wid, lid);
  if (i >= u.size.w) { return; }
  pa[i] = luma8(vec3<f32>(rgb8(i)));
}

@compute @workgroup_size(256)
fn cs_effects(@builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
  let j = item(wid, lid);
  if (j >= u.misc.z) { return; }
  var p = unpack4(j);
  for (var k = 0u; k < 4u; k++) {
    let i = 4u * j + k;
    if (i < u.size.w) { p[k] = vec3<u32>(effects(i, vec3<f32>(p[k]))); }
  }
  pack4(j, p);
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
  for (var x = 0u; x < min(r + 1u, w); x++) { acc += bin[row + x]; }
  for (var x = 0u; x < w; x++) {
    let lo = select(0u, x - r, x >= r);
    let hi = min(x + r + 1u, w);
    bout[row + x] = acc / f32(hi - lo);
    if (x + r + 1u < w) { acc += bin[row + x + r + 1u]; }
    if (x >= r) { acc -= bin[row + x - r]; }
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
  for (var y = 0u; y < min(r + 1u, h); y++) { acc += bin[y * w + x]; }
  for (var y = 0u; y < h; y++) {
    let lo = select(0u, y - r, y >= r);
    let hi = min(y + r + 1u, h);
    bout[y * w + x] = acc / f32(hi - lo);
    if (y + r + 1u < h) { acc += bin[(y + r + 1u) * w + x]; }
    if (y >= r) { acc -= bin[(y - r) * w + x]; }
  }
}
