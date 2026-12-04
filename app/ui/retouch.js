// «Chỉnh ảnh»: retouching tab (skin, face, shape, colour, background). Uses app.js globals
// (st, invoke, $, esc, fileSrc, toast, ask, busy, meta).
"use strict";

// Sections (the icon rail on the right) → groups → one slider (or switch) per feature.
// Item: [key, label, kind] — kind "pm" = −100…100, "sw" = on/off switch, "pair" = [label, leftKey, rightKey].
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
    { id: "features", title: "Đẹp ngũ quan thông minh", items: [
      ["teethYellow", "Khử vàng răng", "sw"],
      ["teeth", "Trắng răng"],
      ["eyes", "Làm đẹp ánh mắt"],
      ["highlight", "Tạo khối sáng"],
      ["sharpen", "Tăng nét (mặt)"],
      ["oil", "Giảm bóng dầu"],
    ] },
    { id: "makeup", title: "Trang điểm (chỉ dành cho nữ)", note: "Mẫu trang điểm (lông mày, mắt, má hồng, son) sẽ có ở bản sau.", items: [] },
  ] },
  { id: "shape", icon: "⛹", title: "Dáng người & gương mặt", groups: [
    { id: "body", title: "Mô hình toàn thân thông minh", note: "AI tìm dáng người chính trong ảnh (vai, tay, hông, chân).", items: [
      ["bodyAuto", "Chỉnh dáng thông minh"],
      ["slimNeck", "Thon cổ"],
      ["slimArms", "Thon tay"],
      ["slimWaist", "Thon eo"],
      ["slimLegs", "Thon chân"],
      ["height", "Tăng chiều cao"],
      ["longLegs", "Chân dài"],
    ] },
    { id: "hair", title: "Chỉnh tóc thông minh", seg: true, items: [
      ["hairSmooth", "Tóc mượt"],
      ["hairFlyaway", "Xoá tóc con"],
    ] },
    { id: "clothes", title: "Quần áo (kiểu Retouch4me Fabric)", note: "AI tìm quần áo của người trong ảnh, giảm nếp nhăn và nếp gấp nhưng giữ vân vải, đường may, hoạ tiết.", items: [
      ["fabric", "Là phẳng quần áo"],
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
  { id: "bg", icon: "▣", title: "Nền", groups: [{ id: "bg", title: "Nền", items: [] }] },
];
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
  chung: { skinAi: 70, blemish: 45, blemishBody: 30, smooth: 35, evenTone: 35, wrinkleForehead: 30, wrinkleEyes: 30, darkCircles: 40, wrinkleMouth: 25, wrinkleNeck: 30, lips: 0, skinLight: 12, bodyEven: 25, doubleChin: 0, teethYellow: true, teeth: 35, eyes: 30, highlight: 0, sharpen: 20, oil: 40 },
  nam: { skinAi: 60, blemish: 40, blemishBody: 20, smooth: 20, evenTone: 25, wrinkleForehead: 20, wrinkleEyes: 20, darkCircles: 35, wrinkleMouth: 15, wrinkleNeck: 15, lips: 0, skinLight: 0, bodyEven: 15, doubleChin: 0, teethYellow: true, teeth: 30, eyes: 25, highlight: 0, sharpen: 30, oil: 50 },
  nu: { skinAi: 80, blemish: 60, blemishBody: 40, smooth: 50, evenTone: 45, wrinkleForehead: 40, wrinkleEyes: 40, darkCircles: 50, wrinkleMouth: 35, wrinkleNeck: 40, lips: 25, skinLight: 30, bodyEven: 35, doubleChin: 60, teethYellow: true, teeth: 45, eyes: 35, highlight: 20, sharpen: 15, oil: 45 },
  tre: { skinAi: 40, blemish: 25, blemishBody: 15, smooth: 15, evenTone: 15, wrinkleForehead: 0, wrinkleEyes: 0, darkCircles: 15, wrinkleMouth: 0, wrinkleNeck: 0, lips: 0, skinLight: 5, bodyEven: 10, doubleChin: 0, teethYellow: false, teeth: 15, eyes: 15, highlight: 0, sharpen: 10, oil: 25 },
};

const rt = {
  open: false, info: null, s: null, list: [], at: 0, pro: true, audience: "chung", tab: "beauty",
  linked: {}, look: "Gốc", closed: {},
  timer: null, busy: false, again: false, before: "", after: "", hold: false,
  // The next preview is a quick one (a slider is being dragged); the one shown is one.
  draft: false, shownDraft: false, waitTimer: null,
  // The settings the preview on screen was made with (JSON), and the photo's own size.
  shownKey: "", full: [0, 0],
  // Settings copied with Ctrl+C, to paste on other photos.
  clip: null,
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
  return Object.assign({}, rt.info.defaults);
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

async function openRetouch(list, at = 0) {
  if (!list.length) { toast("Chưa có ảnh nào để chỉnh. Tích ảnh hoặc chọn ảnh trước."); return; }
  try {
    rt.info = await invoke("retouch_info");
  } catch (e) { toast("Không mở được phần chỉnh ảnh: " + esc(e)); return; }
  if (!rt.info.faces_ok) toast("Thiếu mô hình nhận diện khuôn mặt: chỉ chỉnh được màu và nền.", 8000);
  rt.list = list; rt.at = Math.max(0, Math.min(at, list.length - 1));
  if (!rt.s) { rt.look = "Gốc"; rtApplyAudience(); }
  rt.open = true;
  rtZoomReset();
  $("retouch").hidden = false;
  renderRtPanel();
  renderRtStrip();
  rtLayout();
  rtRender(true);
}

function closeRetouch() {
  rt.open = false;
  $("retouch").hidden = true;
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

function slider(key, label, min = 0) {
  const val = rt.s[key] || 0;
  return `<label class="rtsl"><span>${esc(label)}</span><output>${Math.round(val)}</output>
    <input type="range" min="${min}" max="100" step="1" value="${val}" data-k="${key}"></label>`;
}
function rtSwitch(key, label) {
  const on = !!rt.s[key];
  return `<label class="rtsw"><span>${esc(label)}</span><input type="checkbox" role="switch" data-sw="${key}" ${on ? "checked" : ""}><i></i></label>`;
}
function rtPair(label, l, r) {
  const linked = rt.linked[l] !== false;
  return `<div class="rtpair"><span>${esc(label)}</span>
    <label>Trái <output>${rt.s[l] || 0}</output><input type="range" min="0" max="100" value="${rt.s[l] || 0}" data-k="${l}" data-pair="${r}"></label>
    <button class="btn sm rtlink" data-link="${l}" aria-pressed="${linked}" title="Chỉnh hai bên cùng lúc">🔗</button>
    <label>Phải <output>${rt.s[r] || 0}</output><input type="range" min="0" max="100" value="${rt.s[r] || 0}" data-k="${r}" data-pair="${l}"></label></div>`;
}

function renderRtPanel() {
  const s = rt.s;
  const presets = rt.info.presets || [];
  const tab = RT_TABS.find((t) => t.id === rt.tab) || RT_TABS[0];
  $("rtRail").innerHTML = RT_TABS.map((t) => `<button data-tab="${t.id}" aria-pressed="${t.id === rt.tab}" title="${esc(t.title)}"><b>${t.icon}</b><small>${esc(t.title)}</small></button>`).join("");
  let h = `<div class="rttop">
      <div class="seg" id="rtMode"><button data-m="0" aria-pressed="${!rt.pro}" title="Chọn đối tượng là app tự đặt mức gợi ý cho mọi thanh">Nhanh</button><button data-m="1" aria-pressed="${rt.pro}" title="Tự kéo từng thanh">Chuyên nghiệp</button></div>
      <div class="seg four" id="rtAud">${[["chung", "Chung"], ["nam", "Nam"], ["nu", "Nữ"], ["tre", "Trẻ em"]].map(([k, l]) => `<button data-a="${k}" aria-pressed="${rt.audience === k}">${l}</button>`).join("")}</div>
      ${presets.length ? `<div class="rtmine"><span class="note">Cài đặt của tôi:</span>${presets.map((p, i) => `<button class="chip" data-p="${i}" title="Bấm để dùng · chuột phải để xoá">${esc(p.name)}</button>`).join("")}</div>` : ""}
    </div>`;
  for (const g of tab.groups) {
    h += `<details class="rtg" ${rt.closed[g.id] ? "" : "open"} data-g="${g.id}"><summary>${esc(g.title)}<button class="rtreset" data-reset="${g.id}" title="Đặt lại nhóm này">↺</button></summary><div class="rtbody">`;
    if (g.note) h += `<p class="note">${esc(g.note)}</p>`;
    if (g.seg && !rt.info.seg_ready) h += `<p class="note">Cần mô hình tách người (${rt.info.seg_mb} MB, tải một lần).</p><button class="btn sm rtfetch">Tải mô hình tách nền</button>`;
    if (g.looks) {
      h += `<div class="rtlooks">${RT_LOOKS.map(([n]) => `<button class="chip" data-look="${esc(n)}" aria-pressed="${!s.look && rt.look === n}">${esc(n)}</button>`).join("")}</div>`;
      const mine = rt.info.looks || [];
      h += `<div class="rtlooks rtmylooks"><span class="note">Màu đã học:</span>${mine.length ? mine.map((n) => `<button class="chip learned" data-mylook="${esc(n)}" aria-pressed="${s.look === n}" title="Bấm để dùng · chuột phải để xoá">★ ${esc(n)}</button>`).join("") : `<span class="note">chưa có</span>`}</div>`;
      if (s.look) h += slider("lookAmount", "Độ đậm của màu đã học");
      h += `<div class="row2 rtlookbtns"><button class="btn sm" id="rtLearn" title="Học màu từ các cặp ảnh gốc và ảnh đã sửa bằng app khác">Học màu từ ảnh mẫu…</button><button class="btn sm" id="rtImport" title="Thêm màu từ file LUT .cube (Lightroom, Photoshop, Resolve…)">Nhập LUT (.cube)…</button></div>`;
    }
    for (const it of g.items) {
      if (it[3] === "pair") h += rtPair(it[0], it[1], it[2]);
      else if (it[2] === "sw") h += rtSwitch(it[0], it[1]);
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
}

function wireRtPanel() {
  const P = $("rtPanel");
  for (const b of $("rtRail").querySelectorAll("button")) b.onclick = () => { rt.tab = b.dataset.tab; renderRtPanel(); $("rtPanel").scrollTop = 0; };
  for (const d of P.querySelectorAll("details.rtg")) d.ontoggle = () => { rt.closed[d.dataset.g] = !d.open; };
  for (const inp of P.querySelectorAll("input[type=range]")) {
    inp.oninput = () => {
      const k = inp.dataset.k, v = +inp.value;
      inp.previousElementSibling.textContent = v;
      rt.s[k] = v;
      const o = inp.dataset.pair;
      const lk = o && (P.querySelector(`[data-link=${k}]`) || P.querySelector(`[data-link=${o}]`));
      if (o && lk && lk.getAttribute("aria-pressed") === "true") {
        rt.s[o] = v;
        const other = P.querySelector(`input[data-k=${o}]`);
        if (other) { other.value = v; other.previousElementSibling.textContent = v; }
      }
      if (RT_COLOR_KEYS.includes(k)) rt.look = "";
      // While dragging: a quick, smaller preview follows the slider; letting go makes the sharp one.
      rtRender(false, true);
    };
    inp.onchange = () => rtRender(true);
  }
  for (const c of P.querySelectorAll("input[data-sw]")) c.onchange = () => {
    const k = c.dataset.sw;
    // Switches that stand for an amount use a fixed natural strength.
    rt.s[k] = k === "doubleChin" ? (c.checked ? 60 : 0) : c.checked;
    if (RT_COLOR_KEYS.includes(k)) rt.look = "";
    rtRender();
  };
  for (const c of P.querySelectorAll("input[type=color][data-k]")) c.oninput = () => { rt.s[c.dataset.k] = c.value; rtRender(); };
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
    else {
      for (const t of RT_TABS) for (const g of t.groups) if (g.id === id) for (const k of rtGroupKeys(g)) rt.s[k] = d[k];
      if (id === "color") { rt.look = "Gốc"; rt.s.look = ""; rt.s.lookAmount = 100; }
    }
    renderRtPanel(); rtRender();
  };
  for (const b of P.querySelectorAll("[data-p]")) {
    const p = rt.info.presets[+b.dataset.p];
    b.onclick = () => { rt.s = Object.assign(rtDefaults(), p.settings); rt.pro = true; rt.look = ""; renderRtPanel(); rtRender(); toast(`Đang dùng cài đặt «${esc(p.name)}».`); };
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
    return `<button class="rtth${k === rt.at ? " on" : ""}" data-k="${k}" title="${esc(p.name)}">${p.thumb ? `<img src="${fileSrc(p.thumb)}" alt="">` : esc(p.name)}</button>`;
  }).join("");
  for (const b of $("rtStrip").children) b.onclick = () => rtGo(+b.dataset.k);
  const cur = $("rtStrip").children[rt.at];
  if (cur) cur.scrollIntoView({ block: "nearest", inline: "center" });
  $("rtName").textContent = `${P[rt.list[rt.at]].name} · ${rt.at + 1}/${rt.list.length}`;
}

/** Ask for a new preview; only one runs at a time, the newest settings win. `draft`: a quick,
 *  smaller one while a slider is dragged (the sharp one follows on release). */
function rtRender(now = false, draft = false) {
  clearTimeout(rt.timer);
  rt.draft = draft;
  rt.timer = setTimeout(rtRun, now ? 0 : draft ? 20 : 180);
}

async function rtRun() {
  if (!rt.open) return;
  if (rt.busy) { rt.again = true; return; }
  rt.busy = true;
  const draft = rt.draft;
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
      if (r.full && r.full[0] > 0 && r.full[1] > 0) rt.full = r.full;
      rtShow();
      $("rtFaces").textContent = (r.faces ? `${r.faces} khuôn mặt` : "Không thấy khuôn mặt: chỉ chỉnh màu và nền") + (r.body ? " · thấy dáng người" : "");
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
function rtGo(k) {
  if (k < 0 || k >= rt.list.length) return;
  rt.at = k;
  rtZoomReset();
  renderRtStrip();
  rtLayout();
  rtRender(true);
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
  if (!t || t.idx !== idx || (key != null && t.key !== key) || !rtCovers(t)) return false;
  const need = Math.max(t.crop[2] * rz.bw, t.crop[3] * rz.bh) * rz.z * (window.devicePixelRatio || 1);
  return t.sharpest || t.long >= need * 0.9;
}

/** Lay the sharp cuts that belong to what is on screen over the previews. */
function rtTiles() {
  const idx = rt.list[rt.at];
  const zoomed = rz.z > 1.001;
  const sua = rz.tile.sua, goc = rz.tile.goc;
  const suaOk = zoomed && sua && sua.idx === idx && sua.key === rt.shownKey ? sua : null;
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
  try {
    const settings = key ? JSON.parse(key) : rt.s;
    const r = await invoke("retouch_detail", { id: st.sid, idx, settings, crop: w.crop, longSide: w.long, before: side === "goc" });
    if (r.path && rt.open && rt.list[rt.at] === idx) {
      const src = fileSrc(r.path);
      await rtDecoded(src);
      rz.tile[side] = { idx, key, crop: r.crop, long: w.long, sharpest: r.sharpest, src, alpha: /\.png$/i.test(r.path) };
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
  else idxs = st.verdicts.map((v, i) => (v.decision.kind === "selected" ? i : -1)).filter((i) => i >= 0);
  if (!idxs.length) { toast("Không có ảnh nào."); return; }
  const m = meta();
  const ok = await ask(`Chỉnh ${idxs.length} ảnh với cài đặt đang dùng và lưu vào thư mục «${(m && m.name) || "…"} anh chinh» bên cạnh thư mục ảnh gốc. Ảnh gốc giữ nguyên.${rt.s.background === "transparent" ? " Ảnh tách nền lưu thành PNG." : " Lưu JPG chất lượng 95, đủ kích thước gốc."}`, { title: "Áp dụng chỉnh ảnh", ok: "Chỉnh và lưu" });
  if (!ok) return;
  void P;
  await rtSaveMany(idxs, rt.s);
}

/** Retouch photos `idxs` with `settings` into «… anh chinh». */
async function rtSaveMany(idxs, settings) {
  busy(true, `Đang chỉnh ${idxs.length} ảnh…`);
  try {
    const r = await invoke("retouch_save", { id: st.sid, idxs, settings, quality: 95 });
    busy(false);
    toast(`Đã lưu ${r.saved} ảnh đã chỉnh${r.errors.length ? `, <b>${r.errors.length} lỗi</b>: ${esc(r.errors[0])}` : ""} · <a id="openRt">Mở thư mục</a>`, 15000);
    const a = document.getElementById("openRt");
    if (a) a.onclick = () => T.opener.openPath(r.out_dir);
  } catch (e) {
    busy(false);
    toast("Lỗi: " + esc(e), 10000);
  }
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
  rt.clip = { settings: Object.assign({}, rt.s), look: rt.look, audience: rt.audience };
  try { localStorage.setItem(RT_CLIP, JSON.stringify(rt.clip)); } catch (_) { /* storage off */ }
  $("btnPasteRt").hidden = false;
  toast("Đã sao chép cài đặt chỉnh ảnh. Ở lưới ảnh, tích các ảnh khác rồi bấm <b>Ctrl+V</b> (hoặc nút «Dán chỉnh ảnh») để chỉnh và lưu các ảnh đó. Ở đây, Ctrl+V dùng lại cài đặt này.", 9000);
}

/** Ctrl+V in «Chỉnh ảnh»: the copied settings on the sliders. */
function rtPasteHere() {
  const c = rtClip();
  if (!c) { toast("Chưa sao chép cài đặt nào: bấm Ctrl+C (hoặc «Sao chép») ở ảnh đã chỉnh ưng ý trước."); return; }
  rt.s = Object.assign(rtDefaults(), c.settings);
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
  const ok = await ask(`Chỉnh ${idxs.length} ảnh đang tích bằng cài đặt đã sao chép${look} và lưu vào thư mục «${(m && m.name) || "…"} anh chinh» bên cạnh thư mục ảnh gốc. Ảnh gốc giữ nguyên.${c.settings.background === "transparent" ? " Ảnh tách nền lưu thành PNG." : " Lưu JPG chất lượng 95, đủ kích thước gốc."}`, { title: "Dán chỉnh ảnh", ok: "Chỉnh và lưu" });
  if (!ok) return;
  await rtSaveMany(idxs, c.settings);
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
