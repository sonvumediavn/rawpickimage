// «Chỉnh ảnh»: retouching tab (skin, face, shape, colour, background). Uses app.js globals
// (st, invoke, $, esc, fileSrc, toast, ask, busy, meta).
"use strict";

// Make-up colours to pick from (the first is the one a new photo starts with); any other colour
// through the colour box.
const RT_LIPSTICKS = [["Đỏ hồng", "#b4344d"], ["Đỏ", "#b3262e"], ["Đỏ cam", "#d0473a"], ["Cam đất", "#b4553c"], ["Hồng đất", "#b0585e"], ["Hồng", "#d4617d"], ["Đỏ rượu", "#7f1f2e"], ["Nude", "#c48577"]];
const RT_BLUSHES = [["Hồng đào", "#e6877e"], ["Hồng", "#ec8ca0"], ["Cam", "#f0956b"], ["Hồng đất", "#c97b74"]];
const RT_SHADOWS = [["Nâu", "#8a5a44"], ["Nâu cam", "#b0704a"], ["Hồng đất", "#a8626a"], ["Đồng", "#9c6b3c"], ["Khói", "#5b5560"]];

// Sections (the icon rail on the right) → groups → one slider (or switch) per feature.
// Item: [key, label, kind] — kind "pm" = −100…100, "sw" = on/off switch, "col" = a colour (with
// its swatches as the 4th entry), "pair" = [label, leftKey, rightKey].
const RT_TABS = [
  { id: "beauty", icon: "☺", title: "Làm đẹp chân dung", groups: [
    { id: "skin", title: "Đẹp da thông minh", items: [
      ["skinAi", "AI làm đều da"],
      ["blemish", "Khử khuyết điểm (mặt)"],
      ["blemishBody", "Khử khuyết điểm thân hình"],
      ["smooth", "Làm mịn da bằng xám trung tính"],
      ["evenTone", "Đều màu da (mặt)"],
      ["wrinkleForehead", "Xoá nếp nhăn trán"],
      ["wrinkleEyes", "Xoá nếp nhăn quanh mắt"],
      ["darkCircles", "Xoá quầng thâm mắt"],
      ["wrinkleMouth", "Xoá nếp nhăn khoé miệng"],
      ["wrinkleNeck", "Xoá nếp nhăn cổ"],
      ["lips", "Môi căng bóng"],
      ["skinLight", "Làm trắng & sáng da"],
      ["bodyEven", "Đồng nhất màu da"],
      ["doubleChin", "Xoá cằm đôi", "sw"],
    ] },
    { id: "pro", title: "Da chuyên nghiệp (tách tần số, Dodge & Burn)", note: "Như dân retouch làm tay: tách da thành lớp vân (lỗ chân lông) và lớp sáng tối, chỉ làm đều lớp sáng tối, nên da mịn, đều mà vẫn còn lỗ chân lông. «Tạo khối» làm rõ khối sẵn có của mặt: sống mũi, gò má sáng lên, viền hàm tối nhẹ.", items: [
      ["dodgeBurn", "Dodge & Burn (làm đều mảng sáng tối)"],
      ["highlight", "Tạo khối (contour)"],
      ["glow", "Da căng bóng"],
      ["skinTexture", "Vân da (lỗ chân lông)", "pm"],
    ] },
    { id: "features", title: "Đẹp ngũ quan thông minh", note: "Khử lóa kính: app tự tìm gọng kính; vệt lóa sáng trên da trong tròng kính được AI vá như xoá mụn, ánh xanh, tím, trắng mờ của kính được bỏ. Chỗ lóa đè lên chính con mắt không vẽ lại. Mặt không đeo kính thì không đổi gì.", items: [
      ["teethYellow", "Khử vàng răng", "sw"],
      ["teeth", "Trắng răng"],
      ["eyes", "Làm đẹp ánh mắt"],
      ["redVeins", "Xoá tia máu mắt"],
      ["glassesGlare", "Khử lóa kính"],
      ["sharpen", "Tăng nét (mặt)"],
      ["oil", "Giảm bóng dầu"],
    ] },
    { id: "makeup", title: "Trang điểm", note: "Vẽ theo 478 điểm của khuôn mặt: son giữ vân môi và chừa răng, má hồng và phấn mắt mềm mép, không dính mắt, lông mày, tóc; lông mày được dày và đậm theo sợi thật. Muốn trang điểm mọi cô dâu, khách nữ trong album: gán họ vào nhóm Nữ rồi chỉnh ở «Nhóm Nữ».", items: [
      ["lipstick", "Son môi"],
      ["lipstickColor", "Màu son", "col", RT_LIPSTICKS],
      ["blush", "Má hồng"],
      ["blushColor", "Màu má hồng", "col", RT_BLUSHES],
      ["eyeshadow", "Phấn mắt"],
      ["eyeshadowColor", "Màu phấn mắt", "col", RT_SHADOWS],
      ["browFill", "Lông mày dày và đậm"],
    ] },
  ] },
  { id: "shape", icon: "⛹", title: "Dáng người, mặt & quần áo", groups: [
    { id: "body", title: "Mô hình toàn thân thông minh", seg: true, note: "AI tìm dáng người chính trong ảnh (vai, tay, hông, chân). «Tự nắn dáng» là một thanh làm thon mặt, cổ, tay, eo, chân; thấy cả bàn chân thì kéo dài chân, không bao giờ đẩy chân ra khỏi ảnh. «Giữ phông nền thẳng»: chỉ người được nắn, khung cửa, gạch, đường chân trời cạnh người không bị cong; chỗ eo, tay thon lại do AI vá phông nền (lần đầu mất vài giây).", items: [
      ["bodyAuto", "Tự nắn dáng (auto liquify)"],
      ["slimNeck", "Thon cổ"],
      ["slimArms", "Thon tay"],
      ["slimWaist", "Thon eo"],
      ["slimLegs", "Thon chân"],
      ["height", "Tăng chiều cao"],
      ["longLegs", "Chân dài"],
      ["keepBg", "Giữ phông nền thẳng khi nắn (AI vá phông)", "sw"],
    ] },
    { id: "hair", title: "Chỉnh tóc thông minh", seg: true, items: [
      ["hairSmooth", "Tóc mượt"],
      ["hairFlyaway", "Xoá tóc con"],
    ] },
    { id: "clothes", title: "Quần áo: xoá nếp nhăn (kiểu Retouch4me Fabric)", note: "AI tìm quần áo của người trong ảnh, là phẳng nếp nhăn và nếp gấp nhưng giữ vân vải, ren, đường may, cúc, hoạ tiết. Kéo mạnh để xoá cả nếp gấp to.", items: [
      ["fabric", "Xoá nếp nhăn quần áo (là phẳng)"],
    ] },
    { id: "face", title: "Tái tạo gương mặt", note: "Trái / phải theo ảnh. Bấm 🔗 để chỉnh hai bên cùng lúc.", items: [
      ["Thon mặt", "slimLeft", "slimRight", "pair"],
      ["Điểm thái dương", "templesLeft", "templesRight", "pair"],
      ["Gò má", "cheekLeft", "cheekRight", "pair"],
      ["Cằm", "chinLeft", "chinRight", "pair"],
      ["faceSmooth", "Làm mượt khuôn mặt thông minh"],
    ] },
  ] },
  { id: "color", icon: "◐", title: "Điều chỉnh màu sắc", groups: [
    { id: "color", title: "Màu sắc", looks: true, items: [
      ["autoTone", "Tự cân sáng", "sw"],
      ["exposure", "Độ sáng", "pm"], ["shadows", "Vùng tối", "pm"], ["contrast", "Tương phản", "pm"],
      ["warmth", "Ấm / lạnh", "pm"], ["saturation", "Độ rực màu", "pm"], ["greens", "Cây cỏ xanh tươi", "pm"],
    ] },
    { id: "noise", title: "Khử nhiễu (kiểu Neat Image)", note: "Cho ảnh ISO cao: đo nhiễu ở vùng phẳng của từng ảnh rồi khử đúng mức đó, giữ vân da và chi tiết vải.", items: [
      ["denoise", "Khử nhiễu hạt"],
      ["denoiseColor", "Khử nhiễu màu"],
    ] },
  ] },
  { id: "raw", icon: "◑", title: "Màu kiểu Camera Raw", groups: [
    { id: "match", title: "Bắt chước màu từ ảnh mẫu", custom: "match", items: [] },
    { id: "basic", title: "Cơ bản", custom: "basic", items: [] },
    { id: "presence", title: "Độ trong & độ rực", custom: "presence", items: [] },
    { id: "curve", title: "Đường cong (Tone curve)", custom: "curve", items: [] },
    { id: "hsl", title: "Pha trộn màu (HSL)", custom: "hsl", items: [] },
    { id: "grade", title: "Chỉnh màu 3 vùng (Color grading)", custom: "grade", items: [] },
    { id: "fx", title: "Chi tiết & hiệu ứng", custom: "fx", items: [] },
    { id: "export", title: "Xuất preset", custom: "export", items: [] },
  ] },
  { id: "bg", icon: "▣", title: "Nền", groups: [{ id: "bg", title: "Nền", items: [] }] },
];
// «Màu kiểu Camera Raw»: [key in settings.dev, label, min, max, step]; double-click resets.
const DEV_BASIC = [
  ["temp", "Nhiệt độ màu (lạnh ↔ ấm)", -100, 100, 1], ["tint", "Sắc thái (xanh lá ↔ hồng)", -100, 100, 1],
  ["exposure", "Phơi sáng (EV)", -4, 4, 0.05], ["contrast", "Tương phản", -100, 100, 1],
  ["highlights", "Vùng sáng", -100, 100, 1], ["shadows", "Vùng tối", -100, 100, 1],
  ["whites", "Trắng", -100, 100, 1], ["blacks", "Đen", -100, 100, 1],
];
const DEV_PRESENCE = [
  ["texture", "Kết cấu (Texture)", -100, 100, 1], ["clarity", "Độ trong (Clarity)", -100, 100, 1], ["dehaze", "Khử mù (Dehaze)", -100, 100, 1],
  ["vibrance", "Độ rực tự nhiên (Vibrance)", -100, 100, 1], ["saturation", "Bão hoà (Saturation)", -100, 100, 1],
];
const DEV_FX = [
  ["sharpen", "Làm nét toàn ảnh", 0, 150, 1], ["vignette", "Tối / sáng góc ảnh (Vignette)", -100, 100, 1], ["grain", "Hạt phim (Grain)", 0, 100, 1],
];
const DEV_BANDS = [["Đỏ", "#e5383b"], ["Cam", "#f28c28"], ["Vàng", "#f2d024"], ["Xanh lá", "#3cb44b"], ["Xanh ngọc", "#22b8cf"], ["Xanh dương", "#3b6fe0"], ["Tím", "#8b4fd8"], ["Hồng tím", "#d63fa6"]];
const DEV_ZONES = [["gradeShadows", "Vùng tối"], ["gradeMids", "Trung tính"], ["gradeHighs", "Vùng sáng"], ["gradeGlobal", "Toàn ảnh"]];
const DEV_GROUP_KEYS = {
  basic: DEV_BASIC.map((x) => x[0]), presence: DEV_PRESENCE.map((x) => x[0]), fx: DEV_FX.map((x) => x[0]),
  curve: ["curve", "curveR", "curveG", "curveB"], hsl: ["hue", "sat", "lum"],
  grade: ["gradeShadows", "gradeMids", "gradeHighs", "gradeGlobal", "gradeBlending", "gradeBalance"],
};
const RT_COLOR_KEYS = ["autoTone", "exposure", "shadows", "contrast", "warmth", "saturation", "greens"];
const RT_LOOKS = [
  ["Gốc", { autoTone: false, exposure: 0, shadows: 0, contrast: 0, warmth: 0, saturation: 0, greens: 0 }],
  ["Trong trẻo", { autoTone: true, exposure: 10, shadows: 15, contrast: 0, warmth: 0, saturation: 8, greens: 10 }],
  ["Cưới xanh tươi", { autoTone: true, exposure: 15, shadows: 20, contrast: 5, warmth: 0, saturation: 10, greens: 60 }],
  ["Trắng sáng", { autoTone: true, exposure: 20, shadows: 20, contrast: -5, warmth: -5, saturation: -5, greens: 0 }],
  ["Ấm áp", { autoTone: true, exposure: 8, shadows: 10, contrast: 5, warmth: 25, saturation: 8, greens: 0 }],
  ["Sự kiện trong nhà", { autoTone: true, exposure: 10, shadows: 25, contrast: 5, warmth: -5, saturation: 5, greens: 0 }],
  ["Điện ảnh", { autoTone: false, exposure: 0, shadows: -10, contrast: 20, warmth: 10, saturation: -12, greens: 0 }],
];
// Gentle starting points per audience: retouched, still the same person.
const RT_AUDIENCE = {
  chung: { skinAi: 70, blemish: 45, blemishBody: 30, smooth: 35, evenTone: 35, wrinkleForehead: 30, wrinkleEyes: 30, darkCircles: 40, wrinkleMouth: 25, wrinkleNeck: 30, lips: 0, skinLight: 12, bodyEven: 25, doubleChin: 0, teethYellow: true, teeth: 35, eyes: 30, highlight: 15, sharpen: 20, oil: 35, dodgeBurn: 35, glow: 15, fabric: 40 },
  nam: { skinAi: 60, blemish: 40, blemishBody: 20, smooth: 20, evenTone: 25, wrinkleForehead: 20, wrinkleEyes: 20, darkCircles: 35, wrinkleMouth: 15, wrinkleNeck: 15, lips: 0, skinLight: 0, bodyEven: 15, doubleChin: 0, teethYellow: true, teeth: 30, eyes: 25, highlight: 10, sharpen: 30, oil: 50, dodgeBurn: 25, fabric: 40 },
  nu: { skinAi: 80, blemish: 60, blemishBody: 40, smooth: 50, evenTone: 45, wrinkleForehead: 40, wrinkleEyes: 40, darkCircles: 50, wrinkleMouth: 35, wrinkleNeck: 40, lips: 25, skinLight: 30, bodyEven: 35, doubleChin: 60, teethYellow: true, teeth: 45, eyes: 35, highlight: 30, sharpen: 15, oil: 30, dodgeBurn: 50, glow: 30, bodyAuto: 50, fabric: 50 },
  // An event hall: many small faces, all of them brighter, pinker and smoother, as the «chuyên
  // nghiệp» mode of other apps does; no reshaping (strangers in the back rows).
  sukien: { skinAi: 75, blemish: 45, blemishBody: 25, smooth: 45, evenTone: 50, wrinkleForehead: 30, wrinkleEyes: 30, darkCircles: 45, wrinkleMouth: 25, wrinkleNeck: 25, lips: 10, skinLight: 35, bodyEven: 30, doubleChin: 0, teethYellow: true, teeth: 35, eyes: 25, highlight: 20, sharpen: 15, oil: 40, dodgeBurn: 30, glow: 25, fabric: 30 },
  tre: { skinAi: 40, blemish: 25, blemishBody: 15, smooth: 15, evenTone: 15, wrinkleForehead: 0, wrinkleEyes: 0, darkCircles: 15, wrinkleMouth: 0, wrinkleNeck: 0, lips: 0, skinLight: 5, bodyEven: 10, doubleChin: 0, teethYellow: false, teeth: 15, eyes: 15, highlight: 0, sharpen: 10, oil: 25, dodgeBurn: 15, fabric: 25 },
};

const rt = {
  open: false, info: null, s: null, list: [], at: 0, pro: true, audience: "chung", tab: "beauty",
  linked: {}, look: "Gốc", closed: {},
  // Camera Raw panels: which curve and which HSL part is shown.
  curveCh: "curve", hslPart: "hue",
  timer: null, busy: false, again: false, before: "", after: "", hold: false,
  // The next preview is a quick one (a slider is being dragged); the one shown is one.
  draft: false, shownDraft: false, waitTimer: null,
  // The settings the preview on screen was made with (JSON), and the photo's own size.
  shownKey: "", full: [0, 0],
  // Settings copied with Ctrl+C, to paste on other photos.
  clip: null,
  // Photos (session indexes) with an edit of their own; the settings the photo on screen came
  // with; a change waiting to be remembered (photo index) and its timer.
  own: new Set(), arrive: "", editIdx: null, keepTimer: null,
  // RAW white balance of the photo on screen, in Kelvin: { shot: [K, tint], now: [K, tint] }.
  wb: null,
  // Phase 5, people: the people marked in the album (retouch_people_view), who each face of the
  // photo on screen is (from its preview), the face picked in the panel, and where the sliders
  // write: "photo" (the photo's own), "group", "person" (album-wide) or "face" (this photo).
  album: null, faces: [], face: -1, scope: "photo",
  // Changes to the album go out in order, each before the next preview; the count of them, and
  // the count the preview on screen was made with.
  tuneQ: Promise.resolve(), peopleRev: 0, shownRev: 0,
  // The person picked on the last photo, picked again on the next one if they are in it.
  pickPerson: null, pickScope: "photo",
  // What the sliders show (the photo's settings, or a group's / person's / face's).
  view: null,
};

/* Zoom. Both panes (the edit, and the original beside it for «So sánh») show the same part of
 * the photo: zoom `z` (1 = the whole photo fits the pane) with the photo point (u, v), in
 * fractions, at the pane's centre. Zoomed in, the part on screen comes sharp from a full-size
 * render (retouch_detail) and lies over the preview, which has only ~1600 px. */
const rz = {
  z: 1, u: 0.5, v: 0.5,
  // The fitted photo (CSS px) and the pane.
  bw: 0, bh: 0, pw: 0, ph: 0,
  drag: null, timer: null,
  // Sharp cuts of the edit ("sua") and of the untouched photo ("goc"):
  // { idx, key, crop: [x, y, w, h], long, sharpest, src, alpha }.
  tile: { sua: null, goc: null },
  busy: { sua: false, goc: false },
  again: { sua: false, goc: false },
};

function rtDefaults() {
  return structuredClone(rt.info.defaults);
}

/** Every key a group controls (for its reset button). */
function rtGroupKeys(g) {
  const out = [];
  for (const it of g.items) {
    if (it[3] === "pair") out.push(it[1], it[2]);
    else out.push(it[0]);
  }
  return out;
}

function rtApplyAudience() {
  rt.s = Object.assign(rtDefaults(), RT_AUDIENCE[rt.audience], RT_LOOKS.find((l) => l[0] === rt.look)?.[1] || {});
}

/* ---------------------------------------------------------------- people (Phase 5)
 * Each person marked once in the album (Nữ, Nam, Trẻ em, Người lớn tuổi) gets the face sliders
 * of their group in every photo, the app finding them again by their face; a person's own
 * changes go over the group's, a face's in one photo over those. Faces nobody marked follow the
 * photo's sliders, as before. Colour, light, noise and background always belong to the photo. */

const RT_GROUPS = [["female", "Nữ"], ["male", "Nam"], ["child", "Trẻ em"], ["senior", "Người lớn tuổi"]];
const RT_GROUP_NAME = { general: "Theo ảnh", female: "Nữ", male: "Nam", child: "Trẻ em", senior: "Người lớn tuổi" };

/** A slider that belongs to a face (the others belong to the whole photo). */
function rtFaceKey(k) {
  return !!(rt.album && rt.album.face_keys.includes(k));
}

/** The face picked in the panel, and the person it is (or null). */
function rtPicked() {
  const f = rt.faces[rt.face];
  if (!f) return null;
  const p = f.person != null && rt.album ? rt.album.people.find((x) => x.id === f.person) || null : null;
  return { f, p };
}

function rtGroupValues(g) {
  const x = rt.album && rt.album.groups.find((y) => y.group === g);
  return (x && x.values) || null;
}

/** Where the sliders can write for the face picked: [key, label, what it reaches]. */
function rtScopes() {
  const pk = rtPicked();
  const out = [["photo", "Cả ảnh", "mặt chưa gán, màu, nền"]];
  if (!pk || pk.f.skip) return out;
  if (pk.p && pk.p.group !== "general") out.push(["group", `Nhóm ${RT_GROUP_NAME[pk.p.group]}`, "cả nhóm, mọi ảnh"]);
  if (pk.p) out.push(["person", `Riêng ${pk.p.name}`, "người này, mọi ảnh"]);
  out.push(["face", "Chỉ mặt này", "ở ảnh này"]);
  return out;
}

/** What the sliders show: the photo's settings, with the face sliders of the tier edited. */
function rtShown() {
  const pk = rtPicked();
  if (rt.scope === "photo" || !pk || !rt.album) return rt.s;
  const o = Object.assign({}, rt.s);
  if (pk.p) {
    const g = rtGroupValues(pk.p.group);
    if (g) Object.assign(o, g);
    if (rt.scope !== "group") Object.assign(o, pk.p.overrides);
  }
  if (rt.scope === "face") Object.assign(o, pk.f.overrides);
  return o;
}

/** The tier the sliders write to now (null: the photo's own). */
function rtTier() {
  const pk = rtPicked();
  if (!pk || rt.scope === "photo") return null;
  if (rt.scope === "group" && pk.p && pk.p.group !== "general") return { kind: "group", group: pk.p.group };
  if (rt.scope === "person" && pk.p) return { kind: "person", person: pk.p.id };
  if (rt.scope === "face") return { kind: "face", idx: rt.list[rt.at], face: rt.face };
  return null;
}

/** Set slider `k` to `v` where the panel writes now (`v` null: that tier's change taken away).
 *  `keep`: the slider was let go, the album is written too. */
function rtSet(k, v, keep = false) {
  const tier = rtTier();
  if (!tier || !rtFaceKey(k)) { if (v !== null) rt.s[k] = v; return; }
  // Shown on the panel at once; the album follows, in order, before the next preview.
  if (tier.kind === "group") {
    const g = rtGroupValues(tier.group);
    if (g && v !== null) g[k] = v;
  } else if (tier.kind === "person") {
    const p = rt.album.people.find((x) => x.id === tier.person);
    if (p) { if (v === null) delete p.overrides[k]; else p.overrides[k] = v; }
  } else {
    const f = rt.faces[tier.face];
    if (f) { if (v === null) delete f.overrides[k]; else f.overrides[k] = v; }
  }
  rt.peopleRev++;
  rtPeopleSend({ op: "tune", tier, key: k, value: v, keep });
  if (keep && tier.kind === "face") rt.tuneQ = rt.tuneQ.then(rtRefreshOwn);
}

/** Send a change of the people to the app, after the ones before it. */
function rtPeopleSend(op) {
  let ok = false;
  rt.tuneQ = rt.tuneQ.then(async () => {
    try {
      rt.album = await invoke("retouch_people", { id: st.sid, op });
      ok = true;
    } catch (e) { toast("Không lưu được phần người trong ảnh: " + esc(e), 8000); }
  });
  return rt.tuneQ.then(() => ok);
}

/** A change of who is who: sent, then `local` (with the album) fixes what the page shows until
 *  the next preview tells, and the panel and the photo follow. */
async function rtPeople(op, local) {
  const idx = rt.list[rt.at];
  const ok = await rtPeopleSend(op);
  if (!ok || rt.list[rt.at] !== idx) return;
  if (local) local(rt.album);
  rt.peopleRev++;
  if (!rtScopes().some(([k]) => k === rt.scope)) rt.scope = "photo";
  renderRtPanel();
  rtRender(true, false, true);
  rtRefreshOwn();
}

/** Photos with an edit of their own (a face changed or left alone counts) on the strip. */
async function rtRefreshOwn() {
  try {
    rt.own = new Set(await invoke("retouch_recipes", { id: st.sid }));
    for (const [k, i] of rt.list.entries()) {
      const b = $("rtStrip").children[k];
      if (b) b.classList.toggle("own", rt.own.has(i));
    }
  } catch (_) { /* shown next time */ }
}

/** Pick face `i` of the photo (-1: none). A marked face opens on its person's sliders. */
function rtPick(i) {
  rt.face = i;
  const pk = rtPicked();
  rt.scope = pk && pk.p && !pk.f.skip ? "person" : "photo";
  rtFaceBox();
  renderRtPanel();
}

/** Who each face is, from a preview. */
function rtWho(list) {
  return JSON.stringify(list.map((f) => [f.person, f.name, f.group, f.skip, f.nobody, f.byHand, f.print]));
}

function rtSetFaces(list) {
  const was = rtWho(rt.faces);
  const scope = rt.scope, face = rt.face;
  rt.faces = list;
  if (rt.face >= list.length) rt.face = -1;
  // The person picked on the photo before, when they are in this one.
  if (rt.face < 0 && rt.pickPerson != null) {
    const i = list.findIndex((f) => f.person === rt.pickPerson && !f.skip);
    rt.pickPerson = null;
    if (i >= 0) { rt.face = i; rt.scope = rt.pickScope === "face" ? "person" : rt.pickScope; }
  }
  if (!rtScopes().some(([k]) => k === rt.scope)) rt.scope = "photo";
  rtFaceBox();
  if (rtWho(list) === was && scope === rt.scope && face === rt.face) return;
  // The sliders only change with the tier (never while one is dragged: who is who changes
  // only when it is set, or on another photo).
  if (scope !== rt.scope || (rt.scope !== "photo" && face !== rt.face)) renderRtPanel();
  else rtPeopleBar();
}

/** The face picked, outlined on the photo. */
function rtFaceBox() {
  const b = $("rtFaceBox");
  if (!b) return;
  const f = rt.faces[rt.face];
  b.hidden = !f;
  if (!f) return;
  const [x, y, w, h] = f.rect;
  Object.assign(b.style, { left: `${x * 100}%`, top: `${y * 100}%`, width: `${w * 100}%`, height: `${h * 100}%` });
}

/** A face's thumbnail: the untouched photo, cut around the face. */
function rtFaceThumb(f) {
  const W = rt.full[0] || 3, H = rt.full[1] || 2;
  const [x, y, w, h] = f.rect;
  const side = Math.max(w * W, h * H) * 1.5;
  const rw = Math.min(1, side / W), rh = Math.min(1, side / H);
  const rx = Math.min(Math.max(x + w / 2 - rw / 2, 0), 1 - rw), ry = Math.min(Math.max(y + h / 2 - rh / 2, 0), 1 - rh);
  const pos = (r, sz) => (sz >= 1 ? 0 : (r / (1 - sz)) * 100);
  return `background-image:url('${String(rt.before).replace(/'/g, "%27")}');background-size:${100 / rw}% ${100 / rh}%;background-position:${pos(rx, rw)}% ${pos(ry, rh)}%`;
}

function rtScopeNote() {
  const pk = rtPicked();
  const photo = `<p class="note">Thanh mờ (màu, ánh sáng, nền, chiều cao) vẫn là của cả ảnh.</p>`;
  if (rt.scope === "group" && pk && pk.p) {
    const n = rt.album.people.filter((p) => p.group === pk.p.group).length;
    return `<p class="note">${n} người nhóm ${RT_GROUP_NAME[pk.p.group]} trong bộ ảnh dùng các thanh này.</p>${photo}<button class="btn sm" data-tierreset>↺ Về mặc định của nhóm</button>`;
  }
  if (rt.scope === "person" && pk && pk.p) return photo + (Object.keys(pk.p.overrides).length ? `<button class="btn sm" data-tierreset>↺ Bỏ phần chỉnh riêng người này</button>` : "");
  if (rt.scope === "face" && pk) return photo + (Object.keys(pk.f.overrides).length ? `<button class="btn sm" data-tierreset>↺ Bỏ phần chỉnh riêng mặt này</button>` : "");
  return "";
}

/** «Người trong ảnh»: the faces of the photo, who they are, and where the sliders write. */
function rtPeopleHtml() {
  if (!rt.album || !rt.info.faces_ok || !rt.faces.length) return "";
  const F = rt.faces;
  let h = `<div class="rtpplhead"><b>Người trong ảnh</b><span class="note">${F.length} khuôn mặt · bấm vào mặt (ở đây hoặc trên ảnh) để gán nhóm</span></div><div class="rtfaces">`;
  F.forEach((f, i) => {
    const name = f.skip ? "Để nguyên" : f.person != null ? f.name : `Mặt ${i + 1}`;
    const grp = f.skip ? "không chỉnh" : f.person != null ? RT_GROUP_NAME[f.group] : "chưa gán";
    h += `<button class="rtface${f.person != null ? " marked" : ""}${f.skip ? " skip" : ""}" data-face="${i}" aria-pressed="${i === rt.face}"><i style="${rtFaceThumb(f)}"></i><span>${esc(name)}</span><small>${esc(grp)}</small></button>`;
  });
  h += `</div>`;
  const pk = rtPicked();
  if (!pk) {
    if (!rt.album.people.length) h += `<p class="note">Gán nhóm Nữ, Nam, Trẻ em, Người lớn tuổi cho từng người một lần: app nhớ khuôn mặt, tự nhận ra họ ở các ảnh khác trong bộ, mỗi nhóm có thông số riêng.</p>`;
    return h;
  }
  const f = pk.f, n = rt.face + 1;
  h += `<div class="rtwho">`;
  if (f.skip) {
    h += `<p>Mặt ${n} đang <b>để nguyên</b>, không chỉnh gì.</p><div class="rtbtns"><button class="btn sm" data-pop="unskip">Chỉnh lại mặt này</button></div>`;
  } else if (!pk.p) {
    h += `<p>${f.nobody ? `Mặt ${n} không phải người nào đã gán, đang theo thanh trượt của cả ảnh.` : `Mặt ${n} chưa gán người, đang theo thanh trượt của cả ảnh.`} Gán nhóm cho người này:</p>
      <div class="seg four rtgrp">${RT_GROUPS.map(([g, l]) => `<button data-newg="${g}">${l}</button>`).join("")}</div>`;
    const others = rt.album.people.filter((p) => !F.some((x, j) => j !== rt.face && x.person === p.id));
    if (others.length) h += `<label class="field">Hoặc là người đã gán <select id="rtIsWho"><option value="">Chọn…</option>${others.map((p) => `<option value="${p.id}">${esc(p.name)} · ${RT_GROUP_NAME[p.group]}</option>`).join("")}</select></label>`;
    h += `<div class="rtbtns">${f.nobody ? `<button class="btn sm" data-pop="auto">Để app tự nhận</button>` : ""}<button class="btn sm" data-pop="skip" title="Không chỉnh gì trên mặt này (người đứng sau, người lạ…)">Để nguyên mặt này</button></div>`;
    if (!f.print) h += `<p class="note">Mặt này nhỏ quá để app nhận ra ở ảnh khác: gán ở đây chỉ dùng cho ảnh này.</p>`;
  } else {
    const how = f.byHand ? "gán ở ảnh này" : f.likeness != null ? `app tự nhận ra (giống ${Math.round(f.likeness * 100)}%)` : "";
    h += `<p><b>${esc(pk.p.name)}</b> · nhóm ${RT_GROUP_NAME[pk.p.group]}${how ? ` · ${how}` : ""}</p>
      <div class="seg five rtgrp">${[...RT_GROUPS, ["general", "Theo ảnh"]].map(([g, l]) => `<button data-setg="${g}" aria-pressed="${pk.p.group === g}" title="${g === "general" ? "Theo thanh trượt của từng ảnh, cộng phần chỉnh riêng của người này" : `Dùng thông số nhóm ${l}`}">${l}</button>`).join("")}</div>
      <div class="rtbtns"><button class="btn sm" data-pop="rename">Đổi tên</button><button class="btn sm" data-pop="nobody" title="App nhận nhầm: mặt này không phải ${esc(pk.p.name)}">Không phải người này</button><button class="btn sm" data-pop="skip" title="Không chỉnh gì trên mặt này">Để nguyên mặt này</button><button class="btn sm" data-pop="forget" title="Xoá người này khỏi bộ ảnh">Quên người này</button></div>`;
    if (!pk.p.prints) h += `<p class="note">Chưa có mặt đủ to của người này để app học, nên chưa tự nhận ra họ ở ảnh khác.</p>`;
  }
  h += `</div>`;
  const sc = rtScopes();
  if (sc.length > 1) h += `<div class="rtscope"><span class="note">Thanh trượt đang chỉnh cho:</span><div class="seg rtsc">${sc.map(([k, l, sub]) => `<button data-scope="${k}" aria-pressed="${rt.scope === k}"><b>${esc(l)}</b><small>${esc(sub)}</small></button>`).join("")}</div>${rtScopeNote()}</div>`;
  return h;
}

function rtPeopleBar() {
  const el = $("rtPeople");
  if (!el) return;
  el.innerHTML = rtPeopleHtml();
  el.hidden = !el.innerHTML;
  wireRtPeople();
}

function wireRtPeople() {
  const el = $("rtPeople");
  if (!el) return;
  const idx = rt.list[rt.at];
  const pk = rtPicked();
  for (const b of el.querySelectorAll("[data-face]")) b.onclick = () => rtPick(+b.dataset.face === rt.face ? -1 : +b.dataset.face);
  for (const b of el.querySelectorAll("[data-scope]")) b.onclick = () => { rt.scope = b.dataset.scope; renderRtPanel(); };
  if (!pk) return;
  const face = rt.face, f = pk.f;
  const set = (o) => () => Object.assign(f, o);
  for (const b of el.querySelectorAll("[data-newg]")) b.onclick = () => rtPeople({ op: "new", idx, face, group: b.dataset.newg }, (a) => {
    const p = a.people[a.people.length - 1];
    Object.assign(f, { person: p.id, name: p.name, group: p.group, byHand: true, nobody: false, likeness: null });
    rt.scope = "person";
  });
  const sel = el.querySelector("#rtIsWho");
  if (sel) sel.onchange = () => {
    const id = +sel.value;
    if (!sel.value) return;
    rtPeople({ op: "is", idx, face, person: id }, (a) => {
      const p = a.people.find((x) => x.id === id);
      if (p) Object.assign(f, { person: p.id, name: p.name, group: p.group, byHand: true, nobody: false, likeness: null });
      rt.scope = "person";
    });
  };
  for (const b of el.querySelectorAll("[data-setg]")) b.onclick = () => {
    if (!pk.p || pk.p.group === b.dataset.setg) return;
    const g = b.dataset.setg, id = pk.p.id;
    rtPeople({ op: "person", person: id, group: g }, () => {
      for (const x of rt.faces) if (x.person === id) x.group = g;
      if (rt.scope === "group" && g === "general") rt.scope = "person";
    });
  };
  for (const b of el.querySelectorAll("[data-pop]")) b.onclick = async () => {
    const w = b.dataset.pop;
    if (w === "skip") rtPeople({ op: "skip", idx, face, skip: true }, set({ skip: true }));
    else if (w === "unskip") rtPeople({ op: "skip", idx, face, skip: false }, set({ skip: false }));
    else if (w === "auto") rtPeople({ op: "auto", idx, face }, set({ nobody: false }));
    else if (w === "nobody") rtPeople({ op: "nobody", idx, face }, set({ person: null, name: "", group: "general", byHand: false, likeness: null, nobody: true }));
    else if (w === "rename" && pk.p) {
      const name = await ask("Tên người này (ví dụ: Cô dâu, Chú rể, Mẹ cô dâu):", { value: pk.p.name, title: "Đổi tên", ok: "Lưu" });
      if (name && name.trim()) rtPeople({ op: "person", person: pk.p.id, name: name.trim() }, () => { for (const x of rt.faces) if (x.person === pk.p.id) x.name = name.trim(); });
    } else if (w === "forget" && pk.p) {
      const id = pk.p.id;
      if (!(await ask(`Quên «${pk.p.name}»? Mặt của người này ở mọi ảnh sẽ quay về theo thanh trượt của từng ảnh.`, { title: "Quên người này", ok: "Quên" }))) return;
      rtPeople({ op: "forget", person: id }, () => {
        for (const x of rt.faces) if (x.person === id) Object.assign(x, { person: null, name: "", group: "general", byHand: false, likeness: null });
        rt.scope = "photo";
      });
    }
  };
  const r = el.querySelector("[data-tierreset]");
  if (r) r.onclick = () => {
    const tier = rtTier();
    if (tier) rtPeople({ op: "reset", tier }, () => { if (tier.kind === "face") f.overrides = {}; });
  };
}

async function openRetouch(list, at = 0) {
  if (!list.length) { toast("Chưa có ảnh nào để chỉnh. Tích ảnh hoặc chọn ảnh trước."); return; }
  try {
    rt.info = await invoke("retouch_info");
  } catch (e) { toast("Không mở được phần chỉnh ảnh: " + esc(e)); return; }
  if (!rt.info.faces_ok) toast("Thiếu mô hình nhận diện khuôn mặt: chỉ chỉnh được màu và nền.", 8000);
  rt.list = list; rt.at = Math.max(0, Math.min(at, list.length - 1));
  if (!rt.s) { rt.look = "Gốc"; rtApplyAudience(); }
  rt.own = new Set(await invoke("retouch_recipes", { id: st.sid }).catch(() => []));
  rt.album = await invoke("retouch_people_view", { id: st.sid }).catch(() => null);
  rt.faces = []; rt.face = -1; rt.scope = "photo"; rt.pickPerson = null;
  rt.wb = null;
  gpuHide();
  gpuReady();
  rt.open = true;
  rtZoomReset();
  $("retouch").hidden = false;
  await rtLoadOwn();
  renderRtPanel();
  renderRtStrip();
  rtLayout();
  rtRender(true, false, true);
}

function closeRetouch() {
  rtKeepNow();
  gpuHide();
  rt.open = false;
  $("retouch").hidden = true;
}

/* Each photo remembers its own edit (kept in the session, never in the photo): a photo edited
 * before opens with its edit; one not edited yet starts from the settings on screen, as always. */

/** The photo on screen: its own edit on the sliders, if it has one. */
async function rtLoadOwn() {
  const idx = rt.list[rt.at];
  if (rt.own.has(idx)) {
    try {
      const s = await invoke("retouch_recipe_get", { id: st.sid, idx });
      if (s && rt.list[rt.at] === idx) { rt.s = Object.assign(rtDefaults(), s); rt.look = ""; }
    } catch (e) { console.warn("retouch_recipe_get", e); }
  }
  if (rt.list[rt.at] === idx) rt.arrive = JSON.stringify(rt.s);
}

/** Something was changed on the photo on screen: remember it a moment after the last change. */
function rtMarkEdit() {
  const idx = rt.list[rt.at];
  if (rt.editIdx !== null && rt.editIdx !== idx) rtKeepNow();
  rt.editIdx = idx;
  clearTimeout(rt.keepTimer);
  rt.keepTimer = setTimeout(rtKeepNow, 800);
}

/** Remember the edit waiting (the settings on screen belong to that photo until it is left). */
function rtKeepNow() {
  clearTimeout(rt.keepTimer);
  const idx = rt.editIdx;
  if (idx === null || idx === undefined) return;
  rt.editIdx = null;
  const key = JSON.stringify(rt.s);
  // Looked at, nothing changed: it keeps following the settings on screen.
  if (!rt.own.has(idx) && key === rt.arrive) return;
  rt.own.add(idx);
  if (rt.list[rt.at] === idx) rt.arrive = key;
  const k = rt.list.indexOf(idx);
  const b = k >= 0 && $("rtStrip").children[k];
  if (b) b.classList.add("own");
  invoke("retouch_recipe_set", { id: st.sid, idx, settings: rt.s }).catch((e) => console.warn("retouch_recipe_set", e));
}

/** RAW white balance next to the temperature and tint sliders. */
function rtShowWb() {
  for (const el of $("rtPanel").querySelectorAll("[data-wb]")) {
    const w = rt.wb, i = +el.dataset.wb;
    if (!w) { el.textContent = ""; el.title = ""; continue; }
    const fmt = (v) => (i ? (v > 0 ? "+" : "") + v : `${v} K`);
    el.textContent = fmt(w.now[i]);
    el.title = `Ảnh RAW: ${i ? "sắc thái" : "nhiệt độ màu"} lúc chụp ${fmt(w.shot[i])}, bây giờ ${fmt(w.now[i])}`;
  }
}

function applyLook(name, go = true) {
  const look = RT_LOOKS.find((l) => l[0] === name);
  if (!look) return;
  rt.look = name;
  Object.assign(rt.s, look[1]);
  // A built-in look replaces a learned one.
  rt.s.look = "";
  if (go) { renderRtPanel(); rtRender(); }
}

/** Use a learned / imported look: it stands for the other app's whole colour work. */
function rtUseLook(name) {
  Object.assign(rt.s, RT_LOOKS[0][1]);
  rt.s.look = name;
  rt.s.lookAmount = 100;
  rt.look = "";
  renderRtPanel(); rtRender();
}

async function rtLearnLook() {
  if (!T.dialog || !T.dialog.open) { toast("Phần này chỉ làm được trên máy có cài app."); return; }
  const go = await ask("App sẽ học màu từ các cặp ảnh: ảnh gốc và chính ảnh đó đã sửa bằng app khác (MagiMir, Evoto, Lightroom…). Ảnh đã sửa cần giữ nguyên khung hình, không cắt, và cùng tên với ảnh gốc (ví dụ IMG_1234.CR3 và IMG_1234.jpg). Càng nhiều cặp càng giống, nên từ 20 cặp trở lên.", { title: "Học màu từ ảnh mẫu", ok: "Chọn thư mục" });
  if (!go) return;
  const src = await T.dialog.open({ directory: true, multiple: false, title: "Bước 1/2: chọn thư mục ẢNH GỐC" });
  if (!src) return;
  const dst = await T.dialog.open({ directory: true, multiple: false, title: "Bước 2/2: chọn thư mục ẢNH ĐÃ SỬA" });
  if (!dst) return;
  const name = await ask("Đặt tên cho màu này (ví dụ: MagiMir cưới, Evoto sự kiện):", { value: "", title: "Tên màu", ok: "Học màu" });
  if (!name || !name.trim()) return;
  busy(true, "Đang học màu từ ảnh mẫu…");
  try {
    const r = await invoke("retouch_learn_look", { source: src, dest: dst, name: name.trim() });
    busy(false);
    rt.info.looks = r.looks;
    rtUseLook(r.name);
    const sk = r.skipped.length ? ` Bỏ qua ${r.skipped.length} ảnh: ${esc(r.skipped.slice(0, 3).join("; "))}${r.skipped.length > 3 ? "…" : ""}` : "";
    const skin = r.skin ? " Màu da được học riêng, không bị ám theo màu nền." : "";
    toast(`Đã học màu «${esc(r.name)}» từ ${r.pairs} cặp ảnh.${skin}${sk}`, 14000);
  } catch (e) {
    busy(false);
    toast("Không học được màu: " + esc(e), 12000);
  }
}

/** «Bắt chước màu»: learn the colours of ONE sample photo (anyone's, no pair needed). */
async function rtLearnStyle() {
  if (!T.dialog || !T.dialog.open) { toast("Phần này chỉ làm được trên máy có cài app."); return; }
  const f = await T.dialog.open({ multiple: false, title: "Chọn 1 ảnh mẫu có màu anh muốn bắt chước", filters: [{ name: "Ảnh", extensions: ["jpg", "jpeg", "png", "webp", "tif", "tiff", "heic", "cr2", "cr3", "nef", "arw", "raf", "dng", "orf", "rw2", "JPG", "JPEG", "PNG"] }] });
  if (!f) return;
  const guess = String(f).split(/[\\/]/).pop().replace(/\.[^.]+$/, "");
  const name = await ask("Đặt tên cho màu này (ví dụ: Cưới xanh Hàn Quốc, Sự kiện trắng sáng):", { value: guess, title: "Tên màu", ok: "Bắt chước màu" });
  if (!name || !name.trim()) return;
  busy(true, "Đang phân tích màu của ảnh mẫu…");
  try {
    const r = await invoke("retouch_learn_style", { path: f, name: name.trim() });
    busy(false);
    rt.info.looks = r.looks;
    rt.info.styles = r.styles;
    rtUseLook(r.name);
    toast(`Đã học màu «${esc(r.name)}» từ ảnh mẫu.${r.skin ? " Da được chỉnh riêng theo da trong ảnh mẫu, nền theo nền." : ""} Mỗi ảnh được tính riêng cho giống mẫu, kể cả ảnh tối hay sáng hơn. Bấm «Chuyển thành thanh trượt» để chỉnh tiếp từng thông số.`, 14000);
  } catch (e) {
    busy(false);
    toast("Không học được màu: " + esc(e), 12000);
  }
}

/** The photo on screen becomes the reference: its colours are applied to the rest of the set. */
async function rtStyleHere() {
  const P = st.session.photos, idx = rt.list[rt.at];
  const guess = "Tham chiếu " + String(P[idx].name).replace(/\.[^.]+$/, "");
  const name = await ask("Đặt tên cho màu tham chiếu này:", { value: guess, title: "Dựng màu theo ảnh tham chiếu", ok: "Dùng làm tham chiếu" });
  if (!name || !name.trim()) return;
  busy(true, "Đang đo màu của ảnh tham chiếu…");
  try {
    const r = await invoke("retouch_learn_style_from", { id: st.sid, idx, name: name.trim() });
    busy(false);
    rt.info.looks = r.looks;
    rt.info.styles = r.styles;
    rtUseLook(r.name);
    toast(`Đã lấy «${esc(P[idx].name)}» làm ảnh tham chiếu. Chuyển sang ảnh khác để xem màu được dựng theo nó, rồi bấm «Áp cho cả bộ ảnh».`, 12000);
  } catch (e) { busy(false); toast("Không dùng được ảnh này: " + esc(e), 10000); }
}

/** How close the photo came to the reference, and the suggested tweaks. */
function rtShowMatch() {
  const box = document.getElementById("rtMatchInfo");
  if (!box) return;
  const c = rt.close;
  if (!c) { box.innerHTML = `<p class="note">Đang đo độ lệch màu so với ảnh tham chiếu…</p>`; return; }
  const off = String(c.off.toFixed(2)).replace(".", ",");
  let h = `<p class="${c.matched ? "ok" : "warn"}">Lệch màu trung bình <b>${off}/255</b> · ${c.matched ? "đã khớp" : "còn lệch"}${c.hints.length ? (c.matched ? ", vẫn có gợi ý cho sát hơn:" : ". Gợi ý:") : "."}</p>`;
  if (c.hints.length) {
    h += `<ul>${c.hints.map((x, i) => `<li><span>${esc(x.text)}</span><button class="btn sm" data-hint="${i}">Áp dụng</button></li>`).join("")}</ul>`;
    if (c.hints.length > 1) h += `<button class="btn sm" data-hint="all">Áp tất cả gợi ý</button>`;
  }
  box.innerHTML = h;
  for (const b of box.querySelectorAll("[data-hint]")) b.onclick = () => {
    const list = b.dataset.hint === "all" ? c.hints : [c.hints[+b.dataset.hint]];
    for (const x of list) {
      for (const [k, v] of Object.entries(x.dev || {})) {
        const lim = k === "exposure" ? 4 : 100;
        rt.s.dev[k] = Math.max(-lim, Math.min(lim, Math.round(((rt.s.dev[k] || 0) + v) * 100) / 100));
      }
      for (const [k, v] of Object.entries(x.beauty || {})) rt.s[k] = Math.min(100, (rt.s[k] || 0) + v);
    }
    renderRtPanel(); rtRender(true);
    toast("Đã áp gợi ý. Các thanh Camera Raw / Làm đẹp đã đổi theo, độ lệch được đo lại.", 6000);
  };
}

/** Read the next photos of the strip ahead, so going on is instant (RAW takes ~1 s to develop). */
function rtPrefetch() {
  const next = [rt.at + 1, rt.at + 2].filter((k) => k < rt.list.length).map((k) => rt.list[k]);
  if (next.length) invoke("retouch_prefetch", { id: st.sid, idxs: next }).catch(() => {});
}

function rtIsStyle(name) {
  return !!(rt.info.styles || []).find((x) => x.name === name);
}

/** The colour match worked out for this photo, onto the Camera Raw sliders (the match is then off). */
async function rtStyleToSliders() {
  try {
    const d = await invoke("retouch_style_sliders", { id: st.sid, idx: rt.list[rt.at], settings: rt.s });
    rt.s.dev = devPlus(d, rt.s.dev);
    rt.s.look = ""; rt.s.lookAmount = 100; rt.look = "Gốc";
    rt.tab = "raw";
    renderRtPanel(); rtRender(true);
    toast("Màu bắt chước đã thành các thanh trượt Camera Raw (đường cong, HSL, chỉnh màu 3 vùng…). Phần chỉnh riêng cho da không chuyển được thành thanh trượt.", 10000);
  } catch (e) { toast("Không chuyển được: " + esc(e), 8000); }
}

/** a + b, like the app does it: sliders add, b's curve after a's. */
function devPlus(a, b) {
  const o = structuredClone(a);
  const isFlat = (c) => !c || c.every((p) => Math.abs(p[0] - p[1]) < 1e-4);
  const clamp = (v, lo = -100, hi = 100) => Math.max(lo, Math.min(hi, v));
  for (const k of ["temp", "tint", "contrast", "highlights", "shadows", "whites", "blacks", "texture", "clarity", "dehaze", "vibrance", "saturation", "vignette", "gradeBalance"]) o[k] = clamp((a[k] || 0) + (b[k] || 0));
  o.exposure = clamp((a.exposure || 0) + (b.exposure || 0), -4, 4);
  o.sharpen = clamp((a.sharpen || 0) + (b.sharpen || 0), 0, 150);
  o.grain = clamp((a.grain || 0) + (b.grain || 0), 0, 100);
  for (const k of ["hue", "sat", "lum"]) o[k] = a[k].map((v, i) => clamp(v + b[k][i]));
  for (const k of ["curve", "curveR", "curveG", "curveB"]) if (!isFlat(b[k])) o[k] = isFlat(a[k]) ? b[k] : b[k];
  for (const [k] of DEV_ZONES) {
    const [ha, sa, la] = a[k], [hb, sb, lb] = b[k];
    const x = sa * Math.cos(ha * Math.PI / 180) + sb * Math.cos(hb * Math.PI / 180), y = sa * Math.sin(ha * Math.PI / 180) + sb * Math.sin(hb * Math.PI / 180);
    o[k] = [(x || y) ? ((Math.atan2(y, x) * 180 / Math.PI) + 360) % 360 : ha, Math.min(100, Math.hypot(x, y)), clamp(la + lb)];
  }
  if (b.gradeBlending !== 50) o.gradeBlending = b.gradeBlending;
  return o;
}

async function rtAuto() {
  try {
    const d = await invoke("retouch_auto", { id: st.sid, idx: rt.list[rt.at] });
    for (const k of ["exposure", "contrast", "highlights", "shadows", "whites", "blacks", "vibrance"]) rt.s.dev[k] = Math.round(d[k] * (k === "exposure" ? 100 : 1)) / (k === "exposure" ? 100 : 1);
    renderRtPanel(); rtRender(true);
  } catch (e) { toast("Không tự cân được: " + esc(e)); }
}

async function rtExport(kind) {
  if (!T.dialog || !T.dialog.save) { toast("Phần này chỉ làm được trên máy có cài app."); return; }
  const name = await ask(kind === "xmp" ? "Tên preset (hiện trong Lightroom / Camera Raw):" : "Tên màu LUT:", { value: rt.s.look || "SonVu", title: kind === "xmp" ? "Xuất preset Lightroom" : "Xuất LUT", ok: "Tiếp" });
  if (!name || !name.trim()) return;
  const path = await T.dialog.save({ title: kind === "xmp" ? "Lưu preset Lightroom (.xmp)" : "Lưu LUT (.cube)", defaultPath: `${name.trim()}.${kind}`, filters: [kind === "xmp" ? { name: "Preset Lightroom / Camera Raw", extensions: ["xmp"] } : { name: "LUT 3D", extensions: ["cube"] }] });
  if (!path) return;
  try {
    const out = await invoke("retouch_export_preset", { id: st.sid, idx: rt.list[rt.at], settings: rt.s, path, name: name.trim() });
    toast(kind === "xmp"
      ? `Đã lưu ${esc(out)}. Trong Lightroom: bảng Presets → dấu + → Import Presets. Camera Raw: Presets → ⋯ → Import Profiles & Presets. Thông số gần giống, không khớp tuyệt đối vì cách tính của hai app khác nhau.`
      : `Đã lưu ${esc(out)}. Dùng được trong Photoshop (Color Lookup), Premiere, Resolve, CapCut… (LUT chỉ chứa phần màu, không có texture/clarity/dehaze).`, 14000);
  } catch (e) { toast("Không xuất được: " + esc(e), 10000); }
}

async function rtImportLook() {
  if (!T.dialog || !T.dialog.open) { toast("Phần này chỉ làm được trên máy có cài app."); return; }
  const f = await T.dialog.open({ multiple: false, title: "Chọn file màu LUT (.cube)", filters: [{ name: "LUT 3D", extensions: ["cube", "CUBE"] }] });
  if (!f) return;
  try {
    rt.info.looks = await invoke("retouch_import_look", { path: f });
    const n = String(f).split(/[\\/]/).pop().replace(/\.cube$/i, "").trim().toLowerCase();
    rtUseLook(rt.info.looks.find((x) => x.toLowerCase() === n) || rt.info.looks[rt.info.looks.length - 1]);
    toast("Đã thêm màu từ file LUT.");
  } catch (e) { toast("Không đọc được file LUT: " + esc(e), 10000); }
}

/** Marks a slider of the whole photo while the panel writes to a person or a face. */
function rtPhotoCls(key) {
  return rt.scope !== "photo" && rt.album && !rtFaceKey(key) ? " rtphoto" : "";
}
function rtTip(key) {
  return rtPhotoCls(key) ? ` title="Thanh này áp cho cả ảnh"` : "";
}

function slider(key, label, min = 0) {
  const val = (rt.view || rt.s)[key] || 0;
  return `<label class="rtsl${rtPhotoCls(key)}"${rtTip(key)}><span>${esc(label)}</span><output>${Math.round(val)}</output>
    <input type="range" min="${min}" max="100" step="1" value="${val}" data-k="${key}"></label>`;
}
function rtSwitch(key, label) {
  const on = !!(rt.view || rt.s)[key];
  return `<label class="rtsw${rtPhotoCls(key)}"${rtTip(key)}><span>${esc(label)}</span><input type="checkbox" role="switch" data-sw="${key}" ${on ? "checked" : ""}><i></i></label>`;
}
function rtColour(key, label, swatches) {
  const val = String((rt.view || rt.s)[key] || swatches[0][1]).toLowerCase();
  return `<div class="rtcol${rtPhotoCls(key)}"${rtTip(key)}><span>${esc(label)}</span><span class="rtsws">${swatches.map(([n, c]) =>
    `<button class="rtswatch" data-col="${key}" data-c="${c}" title="${esc(n)}" aria-label="${esc(n)}" aria-pressed="${val === c}" style="background:${c}"></button>`).join("")}<input type="color" data-k="${key}" value="${esc(val)}" title="Màu khác"></span></div>`;
}
function rtPair(label, l, r) {
  const linked = rt.linked[l] !== false;
  const v = rt.view || rt.s;
  return `<div class="rtpair${rtPhotoCls(l)}"><span>${esc(label)}</span>
    <label>Trái <output>${v[l] || 0}</output><input type="range" min="0" max="100" value="${v[l] || 0}" data-k="${l}" data-pair="${r}"></label>
    <button class="btn sm rtlink" data-link="${l}" aria-pressed="${linked}" title="Chỉnh hai bên cùng lúc">🔗</button>
    <label>Phải <output>${v[r] || 0}</output><input type="range" min="0" max="100" value="${v[r] || 0}" data-k="${r}" data-pair="${l}"></label></div>`;
}

function rtMyLooks() {
  const mine = rt.info.looks || [];
  const s = rt.s;
  return `<div class="rtlooks rtmylooks"><span class="note">Màu đã học:</span>${mine.length ? mine.map((n) => {
    const sty = (rt.info.styles || []).find((x) => x.name === n);
    const img = sty && sty.thumb ? `<img src="${fileSrc(sty.thumb)}" alt="">` : "";
    return `<button class="chip learned${sty ? " style" : ""}" data-mylook="${esc(n)}" aria-pressed="${s.look === n}" title="${sty ? "Bắt chước từ 1 ảnh mẫu" : "Học từ cặp ảnh / LUT"} · bấm để dùng · chuột phải để xoá">${img}★ ${esc(n)}</button>`;
  }).join("") : `<span class="note">chưa có</span>`}</div>`;
}

const devGet = (path) => path.split(".").reduce((o, k) => (o == null ? o : o[k]), rt.s);
function devSet(path, v) {
  const ks = path.split("."), last = ks.pop();
  ks.reduce((o, k) => o[k], rt.s)[last] = v;
}
function devFmt(v, step) { return step < 1 ? (v > 0 ? "+" : "") + Number(v).toFixed(2) : Math.round(v); }

/** A Camera Raw slider bound to a path in the settings ("dev.temp", "dev.hue.3"). */
function devSlider(path, label, min, max, step = 1, cls = "", style = "") {
  const v = devGet(path) || 0;
  const wb = path === "dev.temp" ? `<em class="rtk" data-wb="0"></em>` : path === "dev.tint" ? `<em class="rtk" data-wb="1"></em>` : "";
  return `<label class="rtsl ${cls}"><span>${esc(label)}${wb}</span><output>${devFmt(v, step)}</output>
    <input type="range" min="${min}" max="${max}" step="${step}" value="${v}" data-k="${path}" data-step="${step}" data-zero="${min < 0 ? 0 : (path.endsWith("gradeBlending") ? 50 : 0)}" style="${style}"></label>`;
}

function rtCustom(kind) {
  const d = rt.s.dev;
  let h = "";
  if (kind === "match") {
    h += `<p class="note">Chọn 1 ảnh mẫu bất kỳ (ảnh của người khác, ảnh trên mạng, ảnh RAW…): app đo tông sáng tối, màu nền, màu da của ảnh đó rồi tính riêng cho từng ảnh của anh để ra màu giống mẫu. Da và nền được chỉnh riêng.</p>`;
    h += rtMyLooks();
    if (rt.s.look) h += slider("lookAmount", "Độ đậm");
    h += `<div class="row2 rtlookbtns"><button class="btn sm primary rtstylehere" title="Dùng chính ảnh đang xem (ảnh anh đã chỉnh ưng ý nhất) làm ảnh tham chiếu">Lấy ảnh đang xem làm tham chiếu</button><button class="btn sm rtlearnstyle">Chọn ảnh mẫu từ máy…</button></div>`;
    if (rt.s.look && rtIsStyle(rt.s.look)) h += `<div id="rtMatchInfo" class="rtmatch"></div><div class="row2 rtlookbtns"><button class="btn sm rtapplyall" title="Mỗi ảnh được tính riêng cho giống ảnh tham chiếu">Áp cho cả bộ ảnh…</button><button class="btn sm rttosliders" title="Đưa màu bắt chước vào các thanh bên dưới để chỉnh tiếp">Chuyển thành thanh trượt</button></div>`;
  } else if (kind === "basic") {
    h += `<div class="row2 rtlookbtns"><button class="btn sm" id="rtAuto" title="Tự cân phơi sáng, tương phản, vùng sáng/tối, trắng/đen cho ảnh này">Tự động</button></div>`;
    h += DEV_BASIC.map(([k, l, a, b, st]) => devSlider("dev." + k, l, a, b, st, k === "temp" ? "trk-temp" : k === "tint" ? "trk-tint" : "")).join("");
  } else if (kind === "presence") {
    h += DEV_PRESENCE.map(([k, l, a, b, st]) => devSlider("dev." + k, l, a, b, st)).join("");
  } else if (kind === "fx") {
    h += DEV_FX.map(([k, l, a, b, st]) => devSlider("dev." + k, l, a, b, st)).join("");
  } else if (kind === "curve") {
    h += `<div class="seg four" id="rtCurveCh">${[["curve", "RGB"], ["curveR", "Đỏ"], ["curveG", "Xanh lá"], ["curveB", "Xanh dương"]].map(([k, l]) => `<button data-ch="${k}" aria-pressed="${rt.curveCh === k}">${l}</button>`).join("")}</div>
      <canvas id="rtCurve" width="480" height="480" title="Bấm để thêm điểm, kéo để chỉnh, nhấp đúp vào điểm để xoá"></canvas>
      <p class="note">Bấm lên đường để thêm điểm, kéo điểm để chỉnh, nhấp đúp vào điểm để xoá.</p>`;
  } else if (kind === "hsl") {
    h += `<div class="seg" id="rtHslPart">${[["hue", "Sắc độ"], ["sat", "Bão hoà"], ["lum", "Độ sáng"]].map(([k, l]) => `<button data-part="${k}" aria-pressed="${rt.hslPart === k}">${l}</button>`).join("")}</div>`;
    h += DEV_BANDS.map(([l, c], i) => devSlider(`dev.${rt.hslPart}.${i}`, l, -100, 100, 1, "trk-band", `--band:${c}`)).join("");
  } else if (kind === "grade") {
    for (const [k, l] of DEV_ZONES) {
      const g = d[k];
      h += `<div class="rtzone"><b><i style="background:hsl(${g[0]} ${Math.min(100, g[1] * 2)}% 50%)"></i>${esc(l)}</b>
        ${devSlider(`dev.${k}.0`, "Sắc màu", 0, 360, 1, "trk-hue")}
        ${devSlider(`dev.${k}.1`, "Độ đậm", 0, 100, 1)}
        ${devSlider(`dev.${k}.2`, "Độ sáng", -100, 100, 1)}</div>`;
    }
    h += devSlider("dev.gradeBlending", "Hoà trộn", 0, 100, 1) + devSlider("dev.gradeBalance", "Cân bằng (tối ↔ sáng)", -100, 100, 1);
  } else if (kind === "export") {
    h += `<p class="note">Lưu toàn bộ thông số màu (cả màu bắt chước, tính cho ảnh đang xem) để dùng ở app khác. Muốn dùng lại trong app này, bấm «Lưu cài đặt» ở dưới.</p>
      <div class="row2 rtlookbtns"><button class="btn sm" data-export="xmp">Preset Lightroom / Camera Raw (.xmp)</button><button class="btn sm" data-export="cube">LUT (.cube)</button></div>`;
  }
  return h;
}

/* Tone curve editor: points in 0–1, drawn with the same monotone spline the app uses. */
function rtSpline(pts) {
  let p = (pts || []).map((q) => [Math.min(1, Math.max(0, q[0])), Math.min(1, Math.max(0, q[1]))]).sort((a, b) => a[0] - b[0]);
  if (!p.length || p[0][0] > 0) p.unshift([0, p.length ? Math.min(p[0][1], p[0][0]) : 0]);
  if (p[p.length - 1][0] < 1) { const l = p[p.length - 1]; p.push([1, p.length === 1 ? 1 : Math.max(l[1], l[0])]); }
  const n = p.length, x = p.map((q) => q[0]), y = p.map((q) => q[1]);
  const d = []; for (let i = 0; i < n - 1; i++) d.push((y[i + 1] - y[i]) / Math.max(1e-6, x[i + 1] - x[i]));
  const m = new Array(n).fill(0); m[0] = d[0]; m[n - 1] = d[n - 2];
  for (let i = 1; i < n - 1; i++) m[i] = d[i - 1] * d[i] <= 0 ? 0 : (d[i - 1] + d[i]) / 2;
  for (let i = 0; i < n - 1; i++) {
    if (d[i] === 0) { m[i] = 0; m[i + 1] = 0; continue; }
    const a = m[i] / d[i], b = m[i + 1] / d[i], s2 = a * a + b * b;
    if (s2 > 9) { const t = 3 / Math.sqrt(s2); m[i] = t * a * d[i]; m[i + 1] = t * b * d[i]; }
  }
  return (v) => {
    if (v <= x[0]) return y[0];
    if (v >= x[n - 1]) return y[n - 1];
    let i = 0; while (i < n - 2 && x[i + 1] <= v) i++;
    const hh = x[i + 1] - x[i], t = (v - x[i]) / hh, t2 = t * t, t3 = t2 * t;
    return (2 * t3 - 3 * t2 + 1) * y[i] + (t3 - 2 * t2 + t) * hh * m[i] + (-2 * t3 + 3 * t2) * y[i + 1] + (t3 - t2) * hh * m[i + 1];
  };
}

function rtCurvePts() {
  const c = rt.s.dev[rt.curveCh];
  return c && c.length ? c : [[0, 0], [1, 1]];
}

function rtDrawCurve() {
  const cv = $("rtCurve");
  if (!cv) return;
  const g = cv.getContext("2d"), W = cv.width, H = cv.height;
  g.clearRect(0, 0, W, H);
  g.fillStyle = "rgba(127,127,127,.08)"; g.fillRect(0, 0, W, H);
  g.strokeStyle = "rgba(127,127,127,.35)"; g.lineWidth = 1;
  for (let i = 1; i < 4; i++) { g.beginPath(); g.moveTo(W * i / 4, 0); g.lineTo(W * i / 4, H); g.moveTo(0, H * i / 4); g.lineTo(W, H * i / 4); g.stroke(); }
  g.beginPath(); g.moveTo(0, H); g.lineTo(W, 0); g.setLineDash([6, 6]); g.stroke(); g.setLineDash([]);
  const col = { curve: "#ddd", curveR: "#e5383b", curveG: "#3cb44b", curveB: "#3b6fe0" }[rt.curveCh];
  const pts = rtCurvePts(), f = rtSpline(pts);
  g.strokeStyle = col; g.lineWidth = 3; g.beginPath();
  for (let i = 0; i <= 200; i++) { const x = i / 200, y = f(x); i ? g.lineTo(x * W, (1 - y) * H) : g.moveTo(x * W, (1 - y) * H); }
  g.stroke();
  g.fillStyle = col;
  for (const p of pts) { g.beginPath(); g.arc(p[0] * W, (1 - p[1]) * H, 9, 0, Math.PI * 2); g.fill(); }
}

function wireCurve() {
  const cv = $("rtCurve");
  if (!cv) return;
  rtDrawCurve();
  const at = (e) => { const r = cv.getBoundingClientRect(); return [Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)), Math.min(1, Math.max(0, 1 - (e.clientY - r.top) / r.height))]; };
  const near = (q, pts) => { let best = -1, bd = 0.045; pts.forEach((p, i) => { const dd = Math.hypot(p[0] - q[0], p[1] - q[1]); if (dd < bd) { bd = dd; best = i; } }); return best; };
  let drag = -1;
  cv.onpointerdown = (e) => {
    const q = at(e), pts = rtCurvePts().map((p) => p.slice());
    drag = near(q, pts);
    if (drag < 0) { pts.push(q); pts.sort((a, b) => a[0] - b[0]); drag = pts.findIndex((p) => p === pts.find((z) => z[0] === q[0] && z[1] === q[1])); }
    rt.s.dev[rt.curveCh] = pts;
    cv.setPointerCapture(e.pointerId);
    rtDrawCurve(); rtRender(false, true);
  };
  cv.onpointermove = (e) => {
    if (drag < 0) return;
    const pts = rtCurvePts().map((p) => p.slice()), q = at(e);
    const lo = drag > 0 ? pts[drag - 1][0] + 0.01 : 0, hi = drag < pts.length - 1 ? pts[drag + 1][0] - 0.01 : 1;
    // The end points stay at the edges (they set the black and white point).
    pts[drag] = [drag === 0 ? 0 : drag === pts.length - 1 ? 1 : Math.min(hi, Math.max(lo, q[0])), q[1]];
    rt.s.dev[rt.curveCh] = pts;
    rtDrawCurve(); rtRender(false, true);
  };
  cv.onpointerup = () => { if (drag >= 0) { drag = -1; rtRender(true); } };
  cv.ondblclick = (e) => {
    const pts = rtCurvePts().map((p) => p.slice()), i = near(at(e), pts);
    if (i > 0 && i < pts.length - 1) { pts.splice(i, 1); rt.s.dev[rt.curveCh] = pts; rtDrawCurve(); rtRender(true); }
  };
}

function renderRtPanel() {
  const s = rt.s;
  const presets = rt.info.presets || [];
  const tab = RT_TABS.find((t) => t.id === rt.tab) || RT_TABS[0];
  if (!rtScopes().some(([k]) => k === rt.scope)) rt.scope = "photo";
  rt.view = rtShown();
  $("rtRail").innerHTML = RT_TABS.map((t) => `<button data-tab="${t.id}" aria-pressed="${t.id === rt.tab}" title="${esc(t.title)}"><b>${t.icon}</b><small>${esc(t.title)}</small></button>`).join("");
  // Who is in the photo goes with the face tabs.
  const ppl = tab.id === "beauty" || tab.id === "shape" ? rtPeopleHtml() : "";
  let h = `<div id="rtPeople" class="rtpeople" ${ppl ? "" : "hidden"}>${ppl}</div>`;
  h += rt.scope !== "photo" ? "" : `<div class="rttop">
      <div class="seg" id="rtMode"><button data-m="0" aria-pressed="${!rt.pro}" title="Chọn đối tượng là app tự đặt mức gợi ý cho mọi thanh">Nhanh</button><button data-m="1" aria-pressed="${rt.pro}" title="Tự kéo từng thanh">Chuyên nghiệp</button></div>
      <div class="seg five" id="rtAud">${[["chung", "Chung"], ["nam", "Nam"], ["nu", "Nữ"], ["tre", "Trẻ em"], ["sukien", "Sự kiện"]].map(([k, l]) => `<button data-a="${k}" aria-pressed="${rt.audience === k}">${l}</button>`).join("")}</div>
      ${presets.length ? `<div class="rtmine"><span class="note">Cài đặt của tôi:</span>${presets.map((p, i) => `<button class="chip" data-p="${i}" title="Bấm để dùng · chuột phải để xoá">${esc(p.name)}</button>`).join("")}</div>` : ""}
    </div>`;
  for (const g of tab.groups) {
    h += `<details class="rtg" ${rt.closed[g.id] ? "" : "open"} data-g="${g.id}"><summary>${esc(g.title)}<button class="rtreset" data-reset="${g.id}" title="Đặt lại nhóm này">↺</button></summary><div class="rtbody">`;
    if (g.note) h += `<p class="note">${esc(g.note)}</p>`;
    if (g.seg && !rt.info.seg_ready) h += `<p class="note">Cần mô hình tách người (${rt.info.seg_mb} MB, tải một lần).</p><button class="btn sm rtfetch">Tải mô hình tách nền</button>`;
    if (g.looks) {
      h += `<div class="rtlooks">${RT_LOOKS.map(([n]) => `<button class="chip" data-look="${esc(n)}" aria-pressed="${!s.look && rt.look === n}">${esc(n)}</button>`).join("")}</div>`;
      const mine = rt.info.looks || [];
      h += rtMyLooks();
      if (s.look) h += slider("lookAmount", "Độ đậm của màu đã học");
      if (s.look && rtIsStyle(s.look)) h += `<div id="rtMatchInfo" class="rtmatch"></div><button class="btn sm rttosliders">Chuyển thành thanh trượt Camera Raw</button>`;
      h += `<div class="row2 rtlookbtns"><button class="btn sm rtlearnstyle" title="Chọn 1 ảnh mẫu bất kỳ, app bắt chước màu của ảnh đó">Bắt chước màu từ 1 ảnh…</button><button class="btn sm" id="rtLearn" title="Học màu từ các cặp ảnh gốc và ảnh đã sửa bằng app khác">Học màu từ cặp ảnh…</button><button class="btn sm" id="rtImport" title="Thêm màu từ file LUT .cube (Lightroom, Photoshop, Resolve…)">Nhập LUT (.cube)…</button></div>`;
    }
    if (g.custom) h += rtCustom(g.custom);
    for (const it of g.items) {
      if (it[3] === "pair") h += rtPair(it[0], it[1], it[2]);
      else if (it[2] === "sw") h += rtSwitch(it[0], it[1]);
      else if (it[2] === "col") h += rtColour(it[0], it[1], it[3]);
      else h += slider(it[0], it[1], it[2] === "pm" ? -100 : 0);
    }
    if (g.id === "bg") {
      h += `<div class="seg" id="rtBg">${[["keep", "Giữ nguyên"], ["blur", "Làm mờ"], ["color", "Đổi màu"], ["transparent", "Tách nền (PNG)"]].map(([k, l]) => `<button data-bg="${k}" aria-pressed="${s.background === k}">${l}</button>`).join("")}</div>`;
      if (s.background === "blur") h += slider("bgBlur", "Độ mờ nền");
      if (s.background === "color") h += `<label class="field">Màu nền <input type="color" data-k="bgColor" value="${esc(s.bgColor)}"></label>`;
      h += `<p class="note">${rt.info.seg_ready ? "AI tách người khỏi nền, cả tóc." : `Lần đầu dùng cần tải mô hình tách nền (${rt.info.seg_mb} MB, chỉ một lần). Có mô hình này thì «Làm trắng da», «Đồng nhất màu da» làm cả cổ, vai, tay.`}</p>`;
      if (!rt.info.seg_ready) h += `<button class="btn sm rtfetch">Tải mô hình tách nền</button>`;
    }
    h += `</div></details>`;
  }
  $("rtPanel").innerHTML = h;
  wireRtPanel();
  wireRtPeople();
  rtShowWb();
}

function wireRtPanel() {
  const P = $("rtPanel");
  for (const b of $("rtRail").querySelectorAll("button")) b.onclick = () => { rt.tab = b.dataset.tab; renderRtPanel(); $("rtPanel").scrollTop = 0; };
  for (const d of P.querySelectorAll("details.rtg")) d.ontoggle = () => { rt.closed[d.dataset.g] = !d.open; };
  for (const inp of P.querySelectorAll("input[type=range]")) {
    inp.oninput = () => {
      const k = inp.dataset.k, v = +inp.value;
      inp.previousElementSibling.textContent = inp.dataset.step ? devFmt(v, +inp.dataset.step) : v;
      if (k.includes(".")) { devSet(k, v); if (k.startsWith("dev.grade")) rtZoneDot(inp); }
      else rtSet(k, v);
      const o = inp.dataset.pair;
      const lk = o && (P.querySelector(`[data-link=${k}]`) || P.querySelector(`[data-link=${o}]`));
      const both = !!(o && lk && lk.getAttribute("aria-pressed") === "true");
      if (both) {
        rtSet(o, v);
        const other = P.querySelector(`input[data-k=${o}]`);
        if (other) { other.value = v; other.previousElementSibling.textContent = v; }
      }
      if (RT_COLOR_KEYS.includes(k)) rt.look = "";
      // While dragging: a quick, smaller preview follows the slider; letting go makes the sharp one.
      rtRender(false, true);
    };
    inp.onchange = () => {
      const k = inp.dataset.k, o = inp.dataset.pair;
      // A person's or a face's slider: the album is written once it is let go.
      if (!k.includes(".") && rtTier() && rtFaceKey(k)) {
        rtSet(k, +inp.value, true);
        const lk = o && (P.querySelector(`[data-link=${k}]`) || P.querySelector(`[data-link=${o}]`));
        if (o && lk && lk.getAttribute("aria-pressed") === "true") rtSet(o, +inp.value, true);
      }
      rtRender(true);
    };
    // Double-click a Camera Raw slider: back to its middle, like Lightroom.
    if (inp.dataset.k.includes(".")) inp.ondblclick = () => {
      const z = +inp.dataset.zero;
      inp.value = z; devSet(inp.dataset.k, z);
      inp.previousElementSibling.textContent = devFmt(z, +inp.dataset.step);
      rtRender(true);
    };
  }
  for (const b of P.querySelectorAll(".rtlearnstyle")) b.onclick = rtLearnStyle;
  for (const b of P.querySelectorAll(".rtstylehere")) b.onclick = rtStyleHere;
  for (const b of P.querySelectorAll(".rtapplyall")) b.onclick = () => rtApply("all");
  rtShowMatch();
  for (const b of P.querySelectorAll(".rttosliders")) b.onclick = rtStyleToSliders;
  if ($("rtAuto")) $("rtAuto").onclick = rtAuto;
  for (const b of P.querySelectorAll("[data-export]")) b.onclick = () => rtExport(b.dataset.export);
  for (const b of P.querySelectorAll("#rtCurveCh button")) b.onclick = () => { rt.curveCh = b.dataset.ch; renderRtPanel(); };
  for (const b of P.querySelectorAll("#rtHslPart button")) b.onclick = () => { rt.hslPart = b.dataset.part; renderRtPanel(); };
  wireCurve();
  for (const c of P.querySelectorAll("input[data-sw]")) c.onchange = () => {
    const k = c.dataset.sw;
    // Switches that stand for an amount use a fixed natural strength.
    rtSet(k, k === "doubleChin" ? (c.checked ? 60 : 0) : c.checked, true);
    if (RT_COLOR_KEYS.includes(k)) rt.look = "";
    rtRender();
  };
  for (const c of P.querySelectorAll("input[type=color][data-k]")) {
    // Like a slider: what is picked shows at once; a person's or a face's colour is written
    // to the album when the box closes.
    c.oninput = () => { rtSet(c.dataset.k, c.value); rtRender(false, true); };
    c.onchange = () => {
      const k = c.dataset.k;
      if (rtTier() && rtFaceKey(k)) rtSet(k, c.value, true);
      renderRtPanel(); rtRender(true);
    };
  }
  for (const b of P.querySelectorAll("[data-col]")) b.onclick = () => {
    rtSet(b.dataset.col, b.dataset.c, true);
    renderRtPanel(); rtRender(true);
  };
  for (const b of P.querySelectorAll("#rtMode button")) b.onclick = () => { rt.pro = b.dataset.m === "1"; if (!rt.pro) rtApplyAudience(); renderRtPanel(); rtRender(); };
  for (const b of P.querySelectorAll("#rtAud button")) b.onclick = () => { rt.audience = b.dataset.a; rtApplyAudience(); renderRtPanel(); rtRender(); };
  for (const b of P.querySelectorAll("[data-look]")) b.onclick = () => applyLook(b.dataset.look);
  for (const b of P.querySelectorAll("[data-mylook]")) {
    const n = b.dataset.mylook;
    b.onclick = () => rtUseLook(n);
    b.oncontextmenu = async (e) => {
      e.preventDefault();
      if (!(await ask(`Xoá màu đã học «${n}»?`, { ok: "Xoá" }))) return;
      try {
        rt.info.looks = await invoke("retouch_delete_look", { name: n });
        if (rt.s.look === n) { rt.s.look = ""; rtRender(); }
        renderRtPanel();
      } catch (err) { toast("Không xoá được: " + esc(err)); }
    };
  }
  if ($("rtLearn")) $("rtLearn").onclick = rtLearnLook;
  if ($("rtImport")) $("rtImport").onclick = rtImportLook;
  for (const b of P.querySelectorAll("#rtBg button")) b.onclick = async () => {
    const v = b.dataset.bg;
    if (v !== "keep" && !rt.info.seg_ready && !(await rtFetch())) return;
    rt.s.background = v; renderRtPanel(); rtRender();
  };
  for (const b of P.querySelectorAll("[data-link]")) b.onclick = () => {
    const on = b.getAttribute("aria-pressed") !== "true";
    rt.linked[b.dataset.link] = on;
    b.setAttribute("aria-pressed", String(on));
  };
  for (const f of P.querySelectorAll(".rtfetch")) f.onclick = async () => { if (await rtFetch()) { renderRtPanel(); rtRender(true); } };
  for (const b of P.querySelectorAll("[data-reset]")) b.onclick = (e) => {
    e.preventDefault(); e.stopPropagation();
    const id = b.dataset.reset, d = rtDefaults();
    if (id === "bg") { rt.s.background = "keep"; rt.s.bgBlur = d.bgBlur; rt.s.bgColor = d.bgColor; }
    else if (DEV_GROUP_KEYS[id]) { for (const k of DEV_GROUP_KEYS[id]) rt.s.dev[k] = structuredClone(d.dev[k]); }
    else if (id === "match") { rt.s.look = ""; rt.s.lookAmount = 100; }
    else if (id === "export") { /* nothing to reset */ }
    else if (rtTier()) {
      // A person's or a face's sliders: their own changes go (a group's back to its start).
      for (const t of RT_TABS) for (const g of t.groups) if (g.id === id) for (const k of rtGroupKeys(g)) rtSet(k, rtFaceKey(k) ? null : d[k], true);
      rt.tuneQ.then(() => { renderRtPanel(); rtRender(true); });
      return;
    } else {
      for (const t of RT_TABS) for (const g of t.groups) if (g.id === id) for (const k of rtGroupKeys(g)) rt.s[k] = d[k];
      if (id === "color") { rt.look = "Gốc"; rt.s.look = ""; rt.s.lookAmount = 100; }
    }
    renderRtPanel(); rtRender();
  };
  for (const b of P.querySelectorAll("[data-p]")) {
    const p = rt.info.presets[+b.dataset.p];
    b.onclick = () => { rt.s = Object.assign(rtDefaults(), structuredClone(p.settings)); rt.pro = true; rt.look = ""; renderRtPanel(); rtRender(); toast(`Đang dùng cài đặt «${esc(p.name)}».`); };
    b.oncontextmenu = async (e) => {
      e.preventDefault();
      if (!(await ask(`Xoá cài đặt «${p.name}»?`, { ok: "Xoá" }))) return;
      rt.info.presets = await invoke("retouch_presets", { presets: rt.info.presets.filter((x) => x !== p) });
      renderRtPanel();
    };
  }
}

async function rtFetch() {
  const ok = await ask(`Tải mô hình AI tách người khỏi nền (${rt.info.seg_mb} MB, chỉ tải một lần, cần mạng Internet)?`, { title: "Tách nền", ok: "Tải về" });
  if (!ok) return false;
  busy(true, "Đang tải mô hình tách nền…");
  try {
    await invoke("retouch_fetch");
    rt.info.seg_ready = true;
    busy(false);
    toast("Đã tải xong mô hình tách nền.");
    return true;
  } catch (e) {
    busy(false);
    toast("Không tải được: " + esc(e), 10000);
    return false;
  }
}

function renderRtStrip() {
  const P = st.session.photos;
  $("rtStrip").innerHTML = rt.list.map((i, k) => {
    const p = P[i];
    const own = rt.own.has(i);
    return `<button class="rtth${k === rt.at ? " on" : ""}${own ? " own" : ""}" data-k="${k}" title="${esc(p.name)}${own ? " · đã chỉnh riêng" : ""}">${p.thumb ? `<img src="${fileSrc(p.thumb)}" alt="">` : esc(p.name)}</button>`;
  }).join("");
  for (const b of $("rtStrip").children) b.onclick = () => rtGo(+b.dataset.k);
  const cur = $("rtStrip").children[rt.at];
  if (cur) cur.scrollIntoView({ block: "nearest", inline: "center" });
  $("rtName").textContent = `${P[rt.list[rt.at]].name} · ${rt.at + 1}/${rt.list.length}`;
}

/** Ask for a new preview; only one runs at a time, the newest settings win. `draft`: a quick,
 *  smaller one while a slider is dragged (the sharp one follows on release). */
function rtRender(now = false, draft = false, nav = false) {
  if (!nav) rtMarkEdit();
  // A colour slider: the graphics card shows it at once; while dragging, the CPU waits for
  // the slider to be let go.
  if (!nav && rtGpuDraw() && draft) { clearTimeout(rt.timer); return; }
  clearTimeout(rt.timer);
  rt.draft = draft;
  rt.timer = setTimeout(rtRun, now ? 0 : draft ? 20 : 180);
}

async function rtRun() {
  if (!rt.open) return;
  if (rt.busy) { rt.again = true; return; }
  rt.busy = true;
  // Changes to the people go in first.
  await rt.tuneQ;
  const draft = rt.draft;
  const rev = rt.peopleRev;
  // Quick previews come and go too fast for the badge: only when one takes a while.
  clearTimeout(rt.waitTimer);
  rt.waitTimer = setTimeout(() => { $("rtWait").hidden = false; }, draft ? 400 : 0);
  const idx = rt.list[rt.at];
  const key = JSON.stringify(rt.s);
  try {
    const r = await invoke("retouch_preview", { id: st.sid, idx, settings: rt.s, draft });
    if (r.path && rt.list[rt.at] === idx) {
      const after = fileSrc(r.path);
      // Swapped in once decoded: no blank flash, and a new photo's shape and picture change together.
      await rtDecoded(after);
    }
    if (r.path && rt.list[rt.at] === idx) {
      rt.before = fileSrc(r.before);
      rt.after = fileSrc(r.path);
      rt.shownDraft = draft;
      rt.shownKey = key;
      rt.shownRev = rev;
      if (r.full && r.full[0] > 0 && r.full[1] > 0) rt.full = r.full;
      rt.wb = r.raw || null;
      rtShowWb();
      rtShow();
      rtGpuAfter(idx, r.path, key, draft);
      rtSetFaces(r.people || []);
      $("rtFaces").textContent = (r.faces ? `${r.faces} khuôn mặt` : "Không thấy khuôn mặt: chỉ chỉnh màu và nền") + (r.body ? " · thấy dáng người" : "");
      if (!draft) { rt.close = r.closeness || null; rtShowMatch(); rtPrefetch(); }
    }
  } catch (e) {
    toast("Lỗi khi chỉnh ảnh: " + esc(e), 8000);
  }
  rt.busy = false;
  clearTimeout(rt.waitTimer);
  $("rtWait").hidden = true;
  if (rt.again) { rt.again = false; rtRun(); }
  else rtTileSoon(120);
}

/** Show the settings on screen with the graphics card, if it can (false: the CPU must). */
function rtGpuDraw() {
  const idx = rt.list[rt.at];
  // A person's sliders change faces, which only the CPU retouches.
  if (rt.peopleRev !== rt.shownRev) return false;
  if (rz.z > 1.001 || rt.hold || !gpuCan(idx, rt.s)) return false;
  gpuDraw(structuredClone(rt.s));
  return true;
}

/** A sharp CPU picture arrived: it becomes the GPU preview's start, and replaces the GPU
 *  picture when it shows the newest settings. */
function rtGpuAfter(idx, path, key, draft) {
  if (key === JSON.stringify(rt.s) || !gpuCan(idx, rt.s)) gpuHide();
  if (draft || !path || /\.png$/i.test(path) || GPU.state === "failed") return;
  gpuSetBase(st.sid, idx, path, key, () => rt.shownKey === key && rt.list[rt.at] === idx).then((ok) => {
    if (ok && GPU.showing && rt.list[rt.at] === idx && !rtGpuDraw()) gpuHide();
  });
}

/** Wait until the picture at `src` is loaded and decoded (never fails: shown when it loads). */
async function rtDecoded(src) {
  try {
    const im = new Image();
    im.src = src;
    await im.decode();
  } catch (_) { /* the <img> loads it itself */ }
}

function rtSplitOn() {
  return $("rtSplit").getAttribute("aria-pressed") === "true";
}

function rtShow() {
  const split = rtSplitOn();
  // Both pictures fill a stage the photo's shape, so a quick (smaller) preview shows at the
  // same size as the sharp one.
  const src = rt.hold ? rt.before : rt.after;
  if (src && $("rtA").getAttribute("src") !== src) $("rtA").src = src;
  if (rt.before && $("rtB").getAttribute("src") !== rt.before) $("rtB").src = rt.before;
  $("rtGpu").style.visibility = rt.hold ? "hidden" : "";
  $("rtPaneB").hidden = !split;
  $("rtView").classList.toggle("split", split);
  $("rtView").classList.toggle("transparent", rt.s.background === "transparent");
  rtLayout();
}

/* ---------------------------------------------------------------- zoom */

function rtZoomReset() {
  rz.z = 1; rz.u = rz.v = 0.5; rz.bw = 0;
  rz.drag = null;
  $("rtView").classList.remove("dragging");
}

/** Show photo `k` of the strip, at fit. */
async function rtGo(k) {
  if (k < 0 || k >= rt.list.length) return;
  rtKeepNow();
  gpuHide();
  // The person picked is picked again on the next photo when they are in it.
  const pk = rtPicked();
  rt.pickPerson = pk && pk.p ? pk.p.id : null;
  rt.pickScope = rt.scope;
  const scoped = rt.scope !== "photo";
  rt.faces = []; rt.face = -1; rt.scope = "photo";
  rtFaceBox();
  if (scoped) renderRtPanel(); else rtPeopleBar();
  rt.at = k;
  rtZoomReset();
  renderRtStrip();
  rtLayout();
  const idx = rt.list[k];
  const was = JSON.stringify(rt.s);
  await rtLoadOwn();
  if (rt.list[rt.at] !== idx) return;
  if (JSON.stringify(rt.s) !== was) renderRtPanel();
  rtRender(true, false, true);
}

/** The photo's shape (width / height). */
function rtAspect() {
  if (rt.full[0] > 0 && rt.full[1] > 0) return rt.full[0] / rt.full[1];
  const a = $("rtA");
  return a.naturalWidth && a.naturalHeight ? a.naturalWidth / a.naturalHeight : 0;
}

/** The zoom at which one pixel of the photo is one pixel of the screen. */
function rtScale100() {
  if (!rz.bw || !rt.full[0]) return 1;
  return Math.max(1, rt.full[0] / rz.bw / (window.devicePixelRatio || 1));
}

function rtMaxZoom() {
  return Math.max(8, rtScale100() * 4);
}

/** Keep the photo over the whole pane when zoomed in (centred along a side where it is smaller). */
function rtClamp() {
  rz.z = Math.min(Math.max(rz.z, 1), rtMaxZoom());
  const keep = (c, size, box) => {
    const w = rz.z * size;
    if (w <= box + 0.5) return 0.5;
    const m = box / (2 * w);
    return Math.min(Math.max(c, m), 1 - m);
  };
  rz.u = keep(rz.u, rz.bw, rz.pw);
  rz.v = keep(rz.v, rz.bh, rz.ph);
}

/** Place both stages for the current zoom, and the sharp cuts on them. */
function rtLayout() {
  const pane = $("rtPaneA");
  const pw = pane.clientWidth, ph = pane.clientHeight, ar = rtAspect();
  if (!pw || !ph || !ar) return;
  const was = rz.bw;
  rz.pw = pw; rz.ph = ph;
  rz.bw = Math.min(pw, ph * ar);
  rz.bh = rz.bw / ar;
  // Zoomed in, the pane changing size («So sánh», the window) keeps the magnification (100%
  // stays 100%), not the share of the pane.
  if (was > 0 && rz.z > 1.001 && Math.abs(was - rz.bw) > 0.5) rz.z = Math.max(1, (rz.z * was) / rz.bw);
  rtClamp();
  const tx = pw / 2 - rz.z * rz.u * rz.bw, ty = ph / 2 - rz.z * rz.v * rz.bh;
  for (const id of ["rtStageA", "rtStageB"]) {
    const s = $(id).style;
    s.width = `${rz.bw}px`;
    s.height = `${rz.bh}px`;
    s.transform = `translate(${tx}px, ${ty}px) scale(${rz.z})`;
  }
  const zoomed = rz.z > 1.001;
  if (zoomed) gpuHide();
  $("rtView").classList.toggle("zoomed", zoomed);
  $("rtView").style.setProperty("--rtz", String(rz.z));
  $("rtZPct").textContent = zoomed ? `${Math.round((rz.z / rtScale100()) * 100)}%` : "Vừa khung";
  rtTiles();
}

/** The part of the photo on screen, [x, y, w, h] in fractions. */
function rtVisible() {
  const w = rz.pw / (rz.z * rz.bw), h = rz.ph / (rz.z * rz.bh);
  const x0 = Math.max(0, rz.u - w / 2), y0 = Math.max(0, rz.v - h / 2);
  const x1 = Math.min(1, rz.u + w / 2), y1 = Math.min(1, rz.v + h / 2);
  return [x0, y0, x1 - x0, y1 - y0];
}

/** Zoom to `z`, keeping the photo point under `at` (pane pixels; the centre when null) still. */
function rtZoomTo(z, at) {
  if (!rz.bw) return;
  const mx = at ? at[0] : rz.pw / 2, my = at ? at[1] : rz.ph / 2;
  const tx = rz.pw / 2 - rz.z * rz.u * rz.bw, ty = rz.ph / 2 - rz.z * rz.v * rz.bh;
  const px = (mx - tx) / (rz.z * rz.bw), py = (my - ty) / (rz.z * rz.bh);
  rz.z = Math.min(Math.max(z, 1), rtMaxZoom());
  rz.u = px + (rz.pw / 2 - mx) / (rz.z * rz.bw);
  rz.v = py + (rz.ph / 2 - my) / (rz.z * rz.bh);
  rtLayout();
  rtTileSoon();
}

/** 100% at `at`, or back to the whole photo when already there. */
function rtZoom100(at) {
  const s = rtScale100();
  if (rz.z > 1.001 && Math.abs(rz.z - s) / s < 0.05) rtZoomTo(1, null);
  else rtZoomTo(s, at);
}

/** Move the photo by (dx, dy) screen pixels. */
function rtPan(dx, dy) {
  if (rz.z <= 1.001 || !rz.bw) return;
  rz.u -= dx / (rz.z * rz.bw);
  rz.v -= dy / (rz.z * rz.bh);
  rtLayout();
  rtTileSoon();
}

/** A pointer event's place in the pane it is over (the original is the left pane in «So sánh»). */
function rtAt(e) {
  let r = $("rtPaneA").getBoundingClientRect();
  if (!$("rtPaneB").hidden) {
    const b = $("rtPaneB").getBoundingClientRect();
    if (e.clientX < b.right + 3) r = b;
  }
  return [e.clientX - r.left, e.clientY - r.top];
}

/** The sharp cut the view needs: what is on screen plus a margin (a small pan needs nothing
 *  new), at the screen's pixels. */
function rtTileWanted() {
  if (!rt.open || rz.z <= 1.001 || !rz.bw || !rt.full[0]) return null;
  const vis = rtVisible();
  const mx = vis[2] * 0.25, my = vis[3] * 0.25;
  const x0 = Math.max(0, vis[0] - mx), y0 = Math.max(0, vis[1] - my);
  const x1 = Math.min(1, vis[0] + vis[2] + mx), y1 = Math.min(1, vis[1] + vis[3] + my);
  const crop = [x0, y0, x1 - x0, y1 - y0];
  const long = Math.ceil(Math.max(crop[2] * rz.bw, crop[3] * rz.bh) * rz.z * (window.devicePixelRatio || 1));
  return { crop, long };
}

/** `t` covers what is on screen. */
function rtCovers(t) {
  if (!t) return false;
  const v = rtVisible(), c = t.crop, e = 1e-4;
  return v[0] >= c[0] - e && v[1] >= c[1] - e && v[0] + v[2] <= c[0] + c[2] + e && v[1] + v[3] <= c[1] + c[3] + e;
}

/** `t` is of this photo (and these settings when `key` is given), covers the screen and is
 *  sharp enough for this zoom. */
function rtTileFits(t, idx, key) {
  if (!t || t.idx !== idx || (key != null && (t.key !== key || t.rev !== rt.shownRev)) || !rtCovers(t)) return false;
  const need = Math.max(t.crop[2] * rz.bw, t.crop[3] * rz.bh) * rz.z * (window.devicePixelRatio || 1);
  return t.sharpest || t.long >= need * 0.9;
}

/** Lay the sharp cuts that belong to what is on screen over the previews. */
function rtTiles() {
  const idx = rt.list[rt.at];
  const zoomed = rz.z > 1.001;
  const sua = rz.tile.sua, goc = rz.tile.goc;
  const suaOk = zoomed && sua && sua.idx === idx && sua.key === rt.shownKey && sua.rev === rt.shownRev ? sua : null;
  const gocOk = zoomed && goc && goc.idx === idx ? goc : null;
  const put = (img, t) => {
    img.hidden = !t;
    if (!t) return;
    if (img.getAttribute("src") !== t.src) img.src = t.src;
    const s = img.style;
    s.left = `${t.crop[0] * 100}%`;
    s.top = `${t.crop[1] * 100}%`;
    s.width = `${t.crop[2] * 100}%`;
    s.height = `${t.crop[3] * 100}%`;
  };
  // Held down, the original takes the edit's place.
  const a = rt.hold ? gocOk : suaOk;
  put($("rtZA"), a);
  put($("rtZB"), gocOk);
  // A see-through cut must not show the blurry preview through it.
  $("rtA").classList.toggle("under", !!(a && a.alpha && rtCovers(a)));
}

function rtTileSoon(ms = 200) {
  clearTimeout(rz.timer);
  rz.timer = setTimeout(rtTileFetch, ms);
}

/** Ask for the sharp cuts the view lacks: the edit's (only for a sharp preview, so both agree),
 *  and the original's when it is on screen. */
function rtTileFetch() {
  const w = rtTileWanted();
  if (!w) return;
  const idx = rt.list[rt.at];
  if (!rt.shownDraft && !rt.busy && rt.shownKey && !rtTileFits(rz.tile.sua, idx, rt.shownKey)) rtTileGet("sua", idx, rt.shownKey, w);
  if ((rtSplitOn() || rt.hold) && !rtTileFits(rz.tile.goc, idx, null)) rtTileGet("goc", idx, null, w);
}

async function rtTileGet(side, idx, key, w) {
  if (rz.busy[side]) { rz.again[side] = true; return; }
  rz.busy[side] = true;
  const rev = rt.shownRev;
  try {
    await rt.tuneQ;
    const settings = key ? JSON.parse(key) : rt.s;
    const r = await invoke("retouch_detail", { id: st.sid, idx, settings, crop: w.crop, longSide: w.long, before: side === "goc" });
    if (r.path && rt.open && rt.list[rt.at] === idx) {
      const src = fileSrc(r.path);
      await rtDecoded(src);
      rz.tile[side] = { idx, key, rev, crop: r.crop, long: w.long, sharpest: r.sharpest, src, alpha: /\.png$/i.test(r.path) };
      rtTiles();
    }
  } catch (e) {
    // The preview is still there; the sharp cut is extra.
    console.warn("retouch_detail", e);
  }
  rz.busy[side] = false;
  if (rz.again[side]) { rz.again[side] = false; rtTileFetch(); }
}

async function rtApply(which) {
  const P = st.session.photos;
  let idxs;
  if (which === "one") idxs = [rt.list[rt.at]];
  else if (which === "list") idxs = rt.list.slice();
  else if (which === "all") idxs = P.map((_, i) => i);
  else idxs = st.verdicts.map((v, i) => (v.decision.kind === "selected" ? i : -1)).filter((i) => i >= 0);
  if (!idxs.length) { toast("Không có ảnh nào."); return; }
  rtKeepNow();
  const m = meta();
  // The photo on screen shows its own edit already: only the others can differ.
  const cur = rt.list[rt.at];
  const ownCount = which === "one" ? 0 : idxs.filter((i) => i !== cur && rt.own.has(i)).length;
  const ppl = rt.album && rt.album.people.length ? ` ${rt.album.people.length} người đã gán nhóm được chỉnh theo nhóm của họ ở mọi ảnh.` : "";
  const how = await rtAskSave(`Chỉnh ${idxs.length} ảnh và lưu bản đã chỉnh. Ảnh gốc giữ nguyên.${ppl}`, { title: "Áp dụng chỉnh ảnh", ownCount, folder: (m && m.name) || "…", alpha: rt.s.background === "transparent" });
  if (!how) return;
  void P;
  await rtSaveMany(idxs, rt.s, how);
}

/** How photos are saved (format, JPG quality, size, folder, EXIF), as chosen last time. */
const RT_SAVE_AS = "rtSaveAs";
const RT_LONGS = [[0, "Đủ kích thước gốc"], [6000, "Cạnh dài 6000 px"], [4096, "Cạnh dài 4096 px"], [3000, "Cạnh dài 3000 px"], [2048, "Cạnh dài 2048 px (Facebook)"], [1600, "Cạnh dài 1600 px"]];

function rtSaveAs() {
  let o = {};
  try { o = JSON.parse(localStorage.getItem(RT_SAVE_AS) || "{}") || {}; } catch (_) { o = {}; }
  return {
    format: ["jpeg", "tiff", "png"].includes(o.format) ? o.format : "jpeg",
    quality: [100, 95, 90, 85, 80].includes(o.quality) ? o.quality : 95,
    longSide: RT_LONGS.some(([v]) => v === o.longSide) ? o.longSide : 0,
    dest: typeof o.dest === "string" && !T.web ? o.dest : "",
    exif: o.exif !== false,
  };
}

/** The save dialog: what to save each photo with, how (format, size, folder, EXIF), and the
 *  .xmp for Lightroom. Resolves to { own, xmp, saveAs } or null. `ownCount`: photos among them
 *  edited on their own; `folder`: the show's folder name; `alpha`: a transparent background. */
function rtAskSave(text, { title, ok = "Chỉnh và lưu", ownCount = 0, folder = "…", alpha = false }) {
  return new Promise((resolve) => {
    let xmp = true;
    try { xmp = localStorage.getItem("rtXmp") !== "0"; } catch (_) { /* storage off */ }
    const so = rtSaveAs();
    const opt = (v, label, cur) => `<option value="${v}" ${v === cur ? "selected" : ""}>${esc(label)}</option>`;
    const wrap = document.createElement("div");
    wrap.className = "modal ask";
    wrap.innerHTML = `<form class="box">
      <h3>${esc(title)}</h3>
      <p class="asktext">${esc(text)}</p>
      ${ownCount ? `<fieldset class="rtown"><legend>${ownCount} ảnh trong số này đã được chỉnh riêng</legend>
        <label><input type="radio" name="rtown" value="1" checked> Ảnh đã chỉnh riêng giữ cách chỉnh của nó, ảnh còn lại dùng cài đặt đang xem</label>
        <label><input type="radio" name="rtown" value="0"> Dùng cài đặt đang xem cho tất cả (bỏ cách chỉnh riêng)</label></fieldset>` : ""}
      <fieldset class="rtown rtsaveas"><legend>Lưu thành</legend>
        <div class="rtsa">
          <label>Định dạng <select id="rtFmt">${opt("jpeg", "JPG", so.format)}${opt("tiff", "TIFF (không nén, để chỉnh tiếp)", so.format)}${opt("png", "PNG", so.format)}</select></label>
          <label id="rtQWrap">Chất lượng <select id="rtQ">${[100, 95, 90, 85, 80].map((q) => opt(q, String(q), so.quality)).join("")}</select></label>
          <label>Cỡ ảnh <select id="rtLong">${RT_LONGS.map(([v, l]) => opt(v, l, so.longSide)).join("")}</select></label>
        </div>
        <div class="rtsa"><span id="rtDestTxt"></span>${T.web ? "" : `<span><button type="button" class="btn sm" id="rtDestPick">Chọn thư mục khác…</button> <button type="button" class="btn sm" id="rtDestReset">Thư mục mặc định</button></span>`}</div>
        <p class="hint" id="rtAlphaNote" hidden>Ảnh tách nền giữ nền trong suốt: chọn JPG thì lưu thành PNG.</p>
        <label class="check"><input type="checkbox" id="rtExif" ${so.exif ? "checked" : ""}> Giữ thông tin chụp của ảnh gốc (EXIF: ngày giờ chụp, máy, ống kính, thông số, GPS, tác giả). Ảnh luôn nhúng hồ sơ màu sRGB để máy khác hiện đúng màu.</label>
      </fieldset>
      <label class="check"><input type="checkbox" id="rtXmpOn" ${xmp ? "checked" : ""}> Ghi thông số màu vào file .xmp cạnh ảnh RAW, để mở bằng Lightroom / Camera Raw thấy đúng màu đã chỉnh (ảnh đã chỉnh trong Lightroom thì giữ nguyên)</label>
      <div class="row2 end"><button type="button" class="btn" data-no>Huỷ</button><button type="submit" class="btn primary">${esc(ok)}</button></div>
    </form>`;
    let dest = so.dest;
    const q = (sel) => wrap.querySelector(sel);
    const sync = () => {
      const fmt = q("#rtFmt").value;
      q("#rtQWrap").hidden = fmt !== "jpeg";
      q("#rtAlphaNote").hidden = !(alpha && fmt === "jpeg");
      q("#rtDestTxt").innerHTML = dest ? `Thư mục: <b>${esc(dest)}</b> (file trùng tên đã có thì lưu thêm _2, không ghi đè)` : `Thư mục: «<b>${esc(folder)} anh chinh</b>» bên cạnh thư mục ảnh gốc`;
      const reset = q("#rtDestReset");
      if (reset) reset.hidden = !dest;
    };
    q("#rtFmt").onchange = sync;
    const pick = q("#rtDestPick");
    if (pick) pick.onclick = async () => {
      const d = await pickFolder("Chọn thư mục để lưu ảnh đã chỉnh");
      if (d) { dest = String(d); sync(); }
    };
    const reset = q("#rtDestReset");
    if (reset) reset.onclick = () => { dest = ""; sync(); };
    sync();
    const done = (v) => { wrap.remove(); document.removeEventListener("keydown", onKey, true); resolve(v); };
    const onKey = (e) => { if (e.key === "Escape") { e.stopPropagation(); done(null); } };
    wrap.querySelector("form").onsubmit = (e) => {
      e.preventDefault();
      const x = q("#rtXmpOn").checked;
      const saveAs = { format: q("#rtFmt").value, quality: Number(q("#rtQ").value), longSide: Number(q("#rtLong").value), dest, exif: q("#rtExif").checked };
      try {
        localStorage.setItem("rtXmp", x ? "1" : "0");
        localStorage.setItem(RT_SAVE_AS, JSON.stringify(saveAs));
      } catch (_) { /* storage off */ }
      const o = wrap.querySelector("input[name=rtown]:checked");
      done({ own: !!o && o.value === "1", xmp: x, saveAs });
    };
    wrap.querySelector("[data-no]").onclick = () => done(null);
    wrap.onclick = (e) => { if (e.target === wrap) done(null); };
    document.addEventListener("keydown", onKey, true);
    document.body.append(wrap);
    wrap.querySelector("[type=submit]").focus();
  });
}

/** Retouch photos `idxs` with `settings` and save them (`own`: photos edited on their own keep
 *  their edit; `xmp`: RAW colour settings into .xmp for Lightroom; `saveAs`: format, quality,
 *  size, folder and EXIF, as the dialog gave them). */
async function rtSaveMany(idxs, settings, { own = false, xmp = false, saveAs = rtSaveAs() } = {}) {
  busy(true, `Đang chỉnh ${idxs.length} ảnh…`);
  try {
    const r = await invoke("retouch_save", { id: st.sid, idxs, settings, own, xmp, format: saveAs.format, quality: saveAs.quality, longSide: saveAs.longSide, dest: saveAs.dest || null, exif: saveAs.exif });
    busy(false);
    const lr = r.xmp || r.xmp_lightroom ? ` · .xmp cho Lightroom: ${r.xmp} ảnh RAW${r.xmp_lightroom ? `, ${r.xmp_lightroom} ảnh đã chỉnh trong Lightroom nên giữ nguyên` : ""}` : "";
    const png = r.png_for_alpha ? ` · ${r.png_for_alpha} ảnh tách nền lưu thành PNG để giữ nền trong suốt` : "";
    toast(`Đã lưu ${r.saved} ảnh đã chỉnh${lr}${png}${r.errors.length ? `, <b>${r.errors.length} lỗi</b>: ${esc(r.errors[0])}` : ""} · <a id="openRt">Mở thư mục</a>`, 15000);
    const a = document.getElementById("openRt");
    if (a) a.onclick = () => T.opener.openPath(r.out_dir);
  } catch (e) {
    busy(false);
    toast("Lỗi: " + esc(e), 10000);
  }
  // Each saved photo keeps the edit it was saved with.
  try {
    rt.own = new Set(await invoke("retouch_recipes", { id: st.sid }));
    if (rt.open) renderRtStrip();
  } catch (_) { /* shown next time */ }
}

/* ---------------------------------------------------------------- copy and paste settings */

const RT_CLIP = "retouchClip";

/** The settings copied last (kept across restarts). */
function rtClip() {
  if (!rt.clip) {
    try {
      const j = localStorage.getItem(RT_CLIP);
      if (j) rt.clip = JSON.parse(j);
    } catch (_) { /* storage off */ }
  }
  return rt.clip && rt.clip.settings ? rt.clip : null;
}

function rtCopy() {
  rt.clip = { settings: structuredClone(rt.s), look: rt.look, audience: rt.audience };
  try { localStorage.setItem(RT_CLIP, JSON.stringify(rt.clip)); } catch (_) { /* storage off */ }
  $("btnPasteRt").hidden = false;
  toast("Đã sao chép cài đặt chỉnh ảnh. Ở lưới ảnh, tích các ảnh khác rồi bấm <b>Ctrl+V</b> (hoặc nút «Dán chỉnh ảnh») để chỉnh và lưu các ảnh đó. Ở đây, Ctrl+V dùng lại cài đặt này.", 9000);
}

/** Ctrl+V in «Chỉnh ảnh»: the copied settings on the sliders. */
function rtPasteHere() {
  const c = rtClip();
  if (!c) { toast("Chưa sao chép cài đặt nào: bấm Ctrl+C (hoặc «Sao chép») ở ảnh đã chỉnh ưng ý trước."); return; }
  rt.s = Object.assign(rtDefaults(), structuredClone(c.settings));
  rt.look = c.look || "Gốc";
  if (c.audience && RT_AUDIENCE[c.audience]) rt.audience = c.audience;
  renderRtPanel();
  rtRender(true);
  toast("Đã dán cài đặt chỉnh ảnh đã sao chép.");
}

/** Ctrl+V in the grid: the ticked photos retouched with the copied settings and saved. */
async function rtPasteSel() {
  const c = rtClip();
  if (!c) { toast("Chưa sao chép cài đặt chỉnh ảnh nào: mở «Chỉnh ảnh», chỉnh một ảnh ưng ý rồi bấm Ctrl+C."); return; }
  const idxs = st.view.filter((i) => st.sel.has(i));
  if (!idxs.length) { toast("Tích các ảnh cần chỉnh trước (Ctrl+bấm từng ảnh, Shift+bấm cả dải), rồi bấm Ctrl+V."); return; }
  const m = meta();
  const look = c.look && c.look !== "Gốc" ? ` (màu «${c.look}»)` : "";
  const how = await rtAskSave(`Chỉnh ${idxs.length} ảnh đang tích bằng cài đặt đã sao chép${look} và lưu bản đã chỉnh. Ảnh gốc giữ nguyên.`, { title: "Dán chỉnh ảnh", folder: (m && m.name) || "…", alpha: c.settings.background === "transparent" });
  if (!how) return;
  await rtSaveMany(idxs, c.settings, how);
}

async function rtSavePreset() {
  const name = await ask("Đặt tên cho cài đặt này (ví dụ: Cô dâu, Hội nghị trong nhà):", { value: "", title: "Lưu cài đặt mới", ok: "Lưu" });
  if (!name || !name.trim()) return;
  const list = (rt.info.presets || []).filter((p) => p.name !== name.trim());
  list.push({ name: name.trim(), settings: Object.assign({}, rt.s) });
  try {
    rt.info.presets = await invoke("retouch_presets", { presets: list });
    renderRtPanel();
    toast(`Đã lưu cài đặt «${esc(name.trim())}».`);
  } catch (e) { toast("Không lưu được: " + esc(e)); }
}

/** Photos to work on: the ticked ones, else the picked ones, else what the grid shows. */
function retouchList() {
  if (st.sel.size) return st.view.filter((i) => st.sel.has(i));
  const picked = st.view.filter((i) => st.verdicts[i].decision.kind === "selected");
  return picked.length ? picked : st.view.slice();
}

function wireRetouch() {
  $("btnRetouch").onclick = () => openRetouch(retouchList());
  $("dRetouch").onclick = () => {
    const i = st.cur;
    const list = retouchList();
    $("detail").hidden = true;
    openRetouch(list.includes(i) ? list : [i], Math.max(0, list.indexOf(i)));
  };
  $("rtClose").onclick = closeRetouch;
  $("rtSave").onclick = rtSavePreset;
  $("rtResetAll").onclick = () => { rt.s = rtDefaults(); rt.look = "Gốc"; renderRtPanel(); rtRender(); };
  $("rtQuick").onclick = () => { rt.look = "Gốc"; rtApplyAudience(); renderRtPanel(); rtRender(); };
  $("rtApplyBtn").onclick = (e) => { e.stopPropagation(); $("rtApplyMenu").hidden = !$("rtApplyMenu").hidden; };
  for (const b of $("rtApplyMenu").querySelectorAll("button")) b.onclick = () => { $("rtApplyMenu").hidden = true; rtApply(b.dataset.w); };
  document.addEventListener("click", () => { $("rtApplyMenu").hidden = true; });
  $("rtSplit").onclick = () => { $("rtSplit").setAttribute("aria-pressed", String(!rtSplitOn())); rtShow(); rtTileSoon(0); };
  const hold = (on) => { if (rt.hold === on) return; rt.hold = on; rtShow(); if (on) rtTileSoon(0); };
  $("rtHold").onpointerdown = () => hold(true);
  $("rtHold").onpointerup = $("rtHold").onpointerleave = () => hold(false);
  $("rtCopy").onclick = rtCopy;
  $("btnPasteRt").onclick = rtPasteSel;
  $("btnPasteRt").hidden = !rtClip();
  wireRtZoom();
  document.addEventListener("keydown", (e) => {
    if (!rt.open || document.querySelector(".modal.ask") || !$("busy").hidden) return;
    // The grid's shortcuts (P, X, arrows…) are not for this screen.
    e.stopPropagation();
    const t = e.target;
    // Typing stays typing; on a slider the arrows move the slider.
    if (t && t.matches && t.matches("textarea, select, input:not([type=range]):not([type=checkbox]):not([type=radio])")) return;
    const onSlider = !!(t && t.matches && t.matches("input[type=range]"));
    const k = e.key;
    if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey) {
      const c = e.code === "KeyC" ? "c" : e.code === "KeyV" ? "v" : k.toLowerCase();
      if (c === "c" && !String(window.getSelection() || "")) { rtCopy(); e.preventDefault(); }
      else if (c === "v") { rtPasteHere(); e.preventDefault(); }
      return;
    }
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (k === "Escape") closeRetouch();
    else if (!onSlider && k === "ArrowRight") { rtGo(rt.at + 1); e.preventDefault(); }
    else if (!onSlider && k === "ArrowLeft") { rtGo(rt.at - 1); e.preventDefault(); }
    else if (k === "\\" && !e.repeat) hold(true);
    else if (k === "+" || k === "=") { rtZoomTo(rz.z * 1.5, null); e.preventDefault(); }
    else if (k === "-" || k === "_") { rtZoomTo(rz.z / 1.5, null); e.preventDefault(); }
    else if (k === "0") { rtZoomTo(1, null); e.preventDefault(); }
    else if (k === "1" || k === "z") { rtZoom100(null); e.preventDefault(); }
  }, true);
  document.addEventListener("keyup", (e) => { if (rt.open && e.key === "\\") hold(false); });
}

/** Wheel to zoom where the pointer is, drag to move, double-click for 100% or the whole photo. */
function wireRtZoom() {
  const view = $("rtView");
  view.addEventListener("wheel", (e) => {
    if (e.target.closest(".zoombar")) return;
    e.preventDefault();
    if (!e.ctrlKey && Math.abs(e.deltaX) > Math.abs(e.deltaY) * 0.5 && rz.z > 1.001) {
      // Two-finger sideways or diagonal swipe on a trackpad: move.
      rtPan(-e.deltaX, -e.deltaY);
      return;
    }
    rtZoomTo(rz.z * Math.exp(-e.deltaY * (e.ctrlKey ? 0.01 : 0.002)), rtAt(e));
  }, { passive: false });
  view.addEventListener("pointerdown", (e) => {
    if (rz.z <= 1.001 || e.button !== 0 || e.target.closest(".zoombar")) return;
    rz.drag = { x: e.clientX, y: e.clientY };
    view.setPointerCapture(e.pointerId);
    view.classList.add("dragging");
  });
  view.addEventListener("pointermove", (e) => {
    if (!rz.drag) return;
    const dx = e.clientX - rz.drag.x, dy = e.clientY - rz.drag.y;
    rz.drag.x = e.clientX;
    rz.drag.y = e.clientY;
    rtPan(dx, dy);
  });
  const end = () => {
    if (!rz.drag) return;
    rz.drag = null;
    view.classList.remove("dragging");
    rtTileSoon(0);
  };
  view.addEventListener("pointerup", end);
  view.addEventListener("pointercancel", end);
  view.addEventListener("dblclick", (e) => { if (!e.target.closest(".zoombar")) rtZoom100(rtAt(e)); });
  // At fit, a click on a face picks it in «Người trong ảnh».
  view.addEventListener("click", (e) => {
    if (rz.z > 1.001 || e.target.closest(".zoombar") || !rt.faces.length || !(rt.tab === "beauty" || rt.tab === "shape")) return;
    const pane = !$("rtPaneB").hidden && e.clientX < $("rtPaneB").getBoundingClientRect().right + 3 ? "rtStageB" : "rtStageA";
    const r = $(pane).getBoundingClientRect();
    if (!r.width || !r.height) return;
    const u = (e.clientX - r.left) / r.width, v = (e.clientY - r.top) / r.height;
    let best = -1, bd = Infinity;
    rt.faces.forEach((f, i) => {
      const [x, y, w, h] = f.rect;
      const m = 0.25;
      if (u < x - w * m || u > x + w * (1 + m) || v < y - h * m || v > y + h * (1 + m)) return;
      const d = Math.hypot(u - (x + w / 2), v - (y + h / 2));
      if (d < bd) { bd = d; best = i; }
    });
    if (best >= 0 && best !== rt.face) rtPick(best);
  });
  $("rtZIn").onclick = () => rtZoomTo(rz.z * 1.5, null);
  $("rtZOut").onclick = () => rtZoomTo(rz.z / 1.5, null);
  $("rtZFit").onclick = () => rtZoomTo(1, null);
  $("rtZ100").onclick = () => rtZoom100(null);
  // A new photo's shape before its size is known, and the window or «So sánh» resizing the pane.
  $("rtA").addEventListener("load", () => { if (rt.open && !rt.full[0]) rtLayout(); });
  const relayout = () => { if (rt.open) { rtLayout(); rtTileSoon(); } };
  if (window.ResizeObserver) new ResizeObserver(relayout).observe($("rtPaneA"));
  else window.addEventListener("resize", relayout);
}
wireRetouch();

/** Keep a colour-grading zone's swatch in step with its sliders. */
function rtZoneDot(inp) {
  const z = inp.closest(".rtzone");
  if (!z) return;
  const k = inp.dataset.k.split(".")[1], g = rt.s.dev[k];
  z.querySelector("i").style.background = `hsl(${g[0]} ${Math.min(100, g[1] * 2)}% 50%)`;
}
