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
  draft: false, shownDraft: false, splitShown: false, waitTimer: null,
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
  $("retouch").hidden = false;
  renderRtPanel();
  renderRtStrip();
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
  for (const b of $("rtStrip").children) b.onclick = () => { rt.at = +b.dataset.k; renderRtStrip(); rtRender(true); };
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
  try {
    const r = await invoke("retouch_preview", { id: st.sid, idx, settings: rt.s, draft });
    if (r.path && rt.list[rt.at] === idx) {
      rt.before = fileSrc(r.before);
      rt.after = fileSrc(r.path);
      rt.shownDraft = draft;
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
}

function rtShow() {
  const split = $("rtSplit").getAttribute("aria-pressed") === "true";
  const a = $("rtA");
  // A quick preview is smaller: it takes the sharp one's place at the same size on screen.
  if (!rt.shownDraft || rt.hold || split !== rt.splitShown) a.style.width = a.style.height = "";
  else if (!a.style.width) {
    const b = a.getBoundingClientRect();
    if (b.width > 0) { a.style.width = `${b.width}px`; a.style.height = `${b.height}px`; }
  }
  rt.splitShown = split;
  a.src = rt.hold ? rt.before : rt.after;
  $("rtB").src = rt.before;
  $("rtB").hidden = !split;
  $("rtView").classList.toggle("split", split);
  $("rtView").classList.toggle("transparent", rt.s.background === "transparent");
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
  busy(true, `Đang chỉnh ${idxs.length} ảnh…`);
  try {
    const r = await invoke("retouch_save", { id: st.sid, idxs, settings: rt.s, quality: 95 });
    busy(false);
    toast(`Đã lưu ${r.saved} ảnh đã chỉnh${r.errors.length ? `, <b>${r.errors.length} lỗi</b>: ${esc(r.errors[0])}` : ""} · <a id="openRt">Mở thư mục</a>`, 15000);
    const a = document.getElementById("openRt");
    if (a) a.onclick = () => T.opener.openPath(r.out_dir);
    void P;
  } catch (e) {
    busy(false);
    toast("Lỗi: " + esc(e), 10000);
  }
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
  $("rtSplit").onclick = () => { const on = $("rtSplit").getAttribute("aria-pressed") !== "true"; $("rtSplit").setAttribute("aria-pressed", String(on)); rtShow(); };
  const hold = (on) => { rt.hold = on; rtShow(); };
  $("rtHold").onpointerdown = () => hold(true);
  $("rtHold").onpointerup = $("rtHold").onpointerleave = () => hold(false);
  document.addEventListener("keydown", (e) => {
    if (!rt.open || document.querySelector(".modal.ask") || !$("busy").hidden) return;
    // The grid's shortcuts (P, X, arrows…) are not for this screen.
    e.stopPropagation();
    if (e.target && /INPUT|TEXTAREA|SELECT/.test(e.target.tagName)) return;
    if (e.key === "Escape") closeRetouch();
    else if (e.key === "ArrowRight" && rt.at < rt.list.length - 1) { rt.at++; renderRtStrip(); rtRender(true); e.preventDefault(); }
    else if (e.key === "ArrowLeft" && rt.at > 0) { rt.at--; renderRtStrip(); rtRender(true); e.preventDefault(); }
    else if (e.key === "\\" && !e.repeat) hold(true);
  }, true);
  document.addEventListener("keyup", (e) => { if (rt.open && e.key === "\\") hold(false); });
}
wireRetouch();
