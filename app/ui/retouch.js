// «Chỉnh ảnh»: retouching tab (skin, face, shape, colour, background). Uses app.js globals
// (st, invoke, $, esc, fileSrc, toast, ask, busy, meta).
"use strict";

const RT_GROUPS = [
  { id: "skin", title: "Làm đẹp da thông minh", items: [
    ["blemish", "Khử khuyết điểm (mụn, nốt ruồi, vết thâm)"],
    ["smooth", "Làm mịn da"],
    ["evenTone", "Đều màu da"],
    ["wrinkleForehead", "Xoá nếp nhăn trán"],
    ["wrinkleEyes", "Xoá nếp nhăn quanh mắt"],
    ["darkCircles", "Xoá quầng thâm mắt"],
    ["wrinkleMouth", "Xoá nếp nhăn khoé miệng"],
    ["wrinkleNeck", "Xoá nếp nhăn cổ"],
    ["skinLight", "Làm trắng & sáng da"],
    ["oil", "Giảm bóng dầu"],
  ] },
  { id: "features", title: "Làm đẹp ngũ quan", items: [
    ["teeth", "Trắng răng, khử vàng răng"],
    ["eyes", "Làm đẹp ánh mắt"],
    ["lips", "Môi hồng căng bóng"],
    ["sharpen", "Tăng nét (mặt)"],
  ] },
  { id: "shape", title: "Tái tạo gương mặt", items: [] },
  { id: "color", title: "Điều chỉnh màu sắc", items: [
    ["exposure", "Độ sáng", -100], ["shadows", "Vùng tối", -100], ["contrast", "Tương phản", -100],
    ["warmth", "Ấm / lạnh", -100], ["saturation", "Độ rực màu", -100], ["greens", "Cây cỏ xanh tươi", -100],
  ] },
  { id: "bg", title: "Nền", items: [] },
];
const RT_COLOR_KEYS = ["autoTone", "exposure", "shadows", "contrast", "warmth", "saturation", "greens"];
const RT_LOOKS = [
  ["Gốc", { autoTone: false, exposure: 0, shadows: 0, contrast: 0, warmth: 0, saturation: 0, greens: 0 }],
  ["Trong trẻo", { autoTone: true, exposure: 15, shadows: 20, contrast: -5, warmth: -5, saturation: 10, greens: 10 }],
  ["Cưới xanh tươi", { autoTone: true, exposure: 20, shadows: 25, contrast: 5, warmth: 0, saturation: 10, greens: 60 }],
  ["Trắng sáng", { autoTone: true, exposure: 25, shadows: 30, contrast: -10, warmth: -10, saturation: -10, greens: 0 }],
  ["Ấm áp", { autoTone: true, exposure: 10, shadows: 10, contrast: 5, warmth: 30, saturation: 10, greens: 0 }],
  ["Sự kiện trong nhà", { autoTone: true, exposure: 15, shadows: 35, contrast: 0, warmth: -10, saturation: 5, greens: 0 }],
  ["Điện ảnh", { autoTone: false, exposure: 0, shadows: -10, contrast: 25, warmth: 10, saturation: -15, greens: 0 }],
];
// Starting points per audience; the "Nhanh" master sliders scale these.
const RT_AUDIENCE = {
  chung: { blemish: 60, smooth: 45, evenTone: 45, wrinkleForehead: 35, wrinkleEyes: 35, darkCircles: 50, wrinkleMouth: 30, wrinkleNeck: 35, skinLight: 30, oil: 50, teeth: 50, eyes: 35, lips: 20, sharpen: 25, slimLeft: 20, slimRight: 20 },
  nam: { blemish: 55, smooth: 30, evenTone: 35, wrinkleForehead: 25, wrinkleEyes: 25, darkCircles: 45, wrinkleMouth: 20, wrinkleNeck: 20, skinLight: 10, oil: 60, teeth: 45, eyes: 30, lips: 0, sharpen: 35, slimLeft: 10, slimRight: 10 },
  nu: { blemish: 70, smooth: 55, evenTone: 55, wrinkleForehead: 45, wrinkleEyes: 45, darkCircles: 60, wrinkleMouth: 40, wrinkleNeck: 45, skinLight: 45, oil: 55, teeth: 55, eyes: 40, lips: 30, sharpen: 20, slimLeft: 30, slimRight: 30 },
  tre: { blemish: 30, smooth: 20, evenTone: 20, wrinkleForehead: 0, wrinkleEyes: 0, darkCircles: 20, wrinkleMouth: 0, wrinkleNeck: 0, skinLight: 10, oil: 30, teeth: 20, eyes: 20, lips: 0, sharpen: 15, slimLeft: 0, slimRight: 0 },
};
const RT_GROUP_KEYS = {
  skin: RT_GROUPS[0].items.map((x) => x[0]),
  features: RT_GROUPS[1].items.map((x) => x[0]),
  shape: ["slimLeft", "slimRight"],
};

const rt = {
  open: false, info: null, s: null, list: [], at: 0, pro: false, audience: "chung",
  master: { skin: 50, features: 50, shape: 50 }, linked: true, look: "Gốc",
  timer: null, busy: false, again: false, before: "", after: "", hold: false,
};

function rtDefaults() {
  return Object.assign({}, rt.info.defaults);
}

/** Values from the audience preset and the Nhanh master sliders. */
function rtFromMasters() {
  const base = RT_AUDIENCE[rt.audience];
  for (const [g, keys] of Object.entries(RT_GROUP_KEYS)) {
    const f = rt.master[g] / 50;
    for (const k of keys) rt.s[k] = Math.round(Math.min(100, (base[k] || 0) * f));
  }
}

async function openRetouch(list, at = 0) {
  if (!list.length) { toast("Chưa có ảnh nào để chỉnh. Tích ảnh hoặc chọn ảnh trước."); return; }
  try {
    rt.info = await invoke("retouch_info");
  } catch (e) { toast("Không mở được phần chỉnh ảnh: " + esc(e)); return; }
  if (!rt.info.faces_ok) toast("Thiếu mô hình nhận diện khuôn mặt: chỉ chỉnh được màu và nền.", 8000);
  rt.list = list; rt.at = Math.max(0, Math.min(at, list.length - 1));
  if (!rt.s) { rt.s = rtDefaults(); rtFromMasters(); applyLook("Trong trẻo", false); }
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
  if (go) { renderRtPanel(); rtRender(); }
}

function slider(key, label, min = 0, val = rt.s[key]) {
  return `<label class="rtsl"><span>${esc(label)}</span><output>${Math.round(val)}</output>
    <input type="range" min="${min}" max="100" step="1" value="${val}" data-k="${key}"></label>`;
}

function renderRtPanel() {
  const s = rt.s;
  const presets = (rt.info.presets || []);
  let h = `<div class="rttop">
      <div class="seg" id="rtMode"><button data-m="0" aria-pressed="${!rt.pro}">Nhanh</button><button data-m="1" aria-pressed="${rt.pro}">Chuyên nghiệp</button></div>
      <div class="seg" id="rtAud">${[["chung", "Chung"], ["nam", "Nam"], ["nu", "Nữ"], ["tre", "Trẻ em"]].map(([k, l]) => `<button data-a="${k}" aria-pressed="${rt.audience === k}">${l}</button>`).join("")}</div>
      ${presets.length ? `<div class="rtmine"><span class="note">Cài đặt của tôi:</span>${presets.map((p, i) => `<button class="chip" data-p="${i}" title="Bấm để dùng · chuột phải để xoá">${esc(p.name)}</button>`).join("")}</div>` : ""}
    </div>`;
  for (const g of RT_GROUPS) {
    h += `<details class="rtg" open data-g="${g.id}"><summary>${esc(g.title)}<button class="rtreset" data-reset="${g.id}" title="Đặt lại nhóm này">↺</button></summary><div class="rtbody">`;
    if (g.id === "skin" || g.id === "features") {
      if (!rt.pro) h += slider("@" + g.id, "Mức làm đẹp", 0, rt.master[g.id]) + `<p class="note">${g.items.map((x) => x[1]).join(", ")}. Chuyển sang «Chuyên nghiệp» để chỉnh từng mục.</p>`;
      else h += g.items.map(([k, l, min]) => slider(k, l, min || 0)).join("");
    } else if (g.id === "shape") {
      if (!rt.pro) h += slider("@shape", "Thon mặt", 0, rt.master.shape);
      else h += `<div class="rtpair"><span>Thon mặt</span>
          <label>Trái <output>${s.slimLeft}</output><input type="range" min="0" max="100" value="${s.slimLeft}" data-k="slimLeft"></label>
          <button class="btn sm rtlink" aria-pressed="${rt.linked}" title="Chỉnh hai bên cùng lúc">🔗</button>
          <label>Phải <output>${s.slimRight}</output><input type="range" min="0" max="100" value="${s.slimRight}" data-k="slimRight"></label></div>`;
      h += `<p class="note">Trái/phải theo phía của người trong ảnh. Chỉnh dáng người, tóc, trang điểm sẽ có ở đợt sau.</p>`;
    } else if (g.id === "color") {
      h += `<div class="rtlooks">${RT_LOOKS.map(([n]) => `<button class="chip" data-look="${esc(n)}" aria-pressed="${rt.look === n}">${esc(n)}</button>`).join("")}</div>
        <label class="chk"><input type="checkbox" data-k="autoTone" ${s.autoTone ? "checked" : ""}> Tự cân sáng</label>`;
      h += g.items.map(([k, l, min]) => slider(k, l, min)).join("");
    } else if (g.id === "bg") {
      h += `<div class="seg" id="rtBg">${[["keep", "Giữ nguyên"], ["blur", "Làm mờ"], ["color", "Đổi màu"], ["transparent", "Tách nền (PNG)"]].map(([k, l]) => `<button data-bg="${k}" aria-pressed="${s.background === k}">${l}</button>`).join("")}</div>`;
      if (s.background === "blur") h += slider("bgBlur", "Độ mờ nền");
      if (s.background === "color") h += `<label class="field">Màu nền <input type="color" data-k="bgColor" value="${esc(s.bgColor)}"></label>`;
      h += `<p class="note">${rt.info.seg_ready ? "AI tách người khỏi nền, cả tóc." : `Lần đầu dùng cần tải mô hình tách nền (${rt.info.seg_mb} MB, chỉ một lần). Có mô hình này thì «Làm trắng da» làm cả cổ, vai, tay.`}</p>`;
      if (!rt.info.seg_ready) h += `<button class="btn sm" id="rtFetch">Tải mô hình tách nền</button>`;
    }
    h += `</div></details>`;
  }
  $("rtPanel").innerHTML = h;
  wireRtPanel();
}

function wireRtPanel() {
  const P = $("rtPanel");
  for (const inp of P.querySelectorAll("input[type=range]")) {
    inp.oninput = () => {
      const k = inp.dataset.k, v = +inp.value;
      inp.previousElementSibling.textContent = v;
      if (k.startsWith("@")) { rt.master[k.slice(1)] = v; rtFromMasters(); }
      else {
        rt.s[k] = v;
        if (rt.linked && (k === "slimLeft" || k === "slimRight")) {
          const o = k === "slimLeft" ? "slimRight" : "slimLeft";
          rt.s[o] = v;
          const other = P.querySelector(`input[data-k=${o}]`);
          if (other) { other.value = v; other.previousElementSibling.textContent = v; }
        }
        if (RT_COLOR_KEYS.includes(k)) rt.look = "";
      }
      rtRender();
    };
  }
  for (const c of P.querySelectorAll("input[type=checkbox][data-k]")) c.onchange = () => { rt.s[c.dataset.k] = c.checked; rt.look = ""; rtRender(); };
  for (const c of P.querySelectorAll("input[type=color][data-k]")) c.oninput = () => { rt.s[c.dataset.k] = c.value; rtRender(); };
  for (const b of P.querySelectorAll("#rtMode button")) b.onclick = () => { rt.pro = b.dataset.m === "1"; renderRtPanel(); };
  for (const b of P.querySelectorAll("#rtAud button")) b.onclick = () => { rt.audience = b.dataset.a; rtFromMasters(); renderRtPanel(); rtRender(); };
  for (const b of P.querySelectorAll("[data-look]")) b.onclick = () => applyLook(b.dataset.look);
  for (const b of P.querySelectorAll("#rtBg button")) b.onclick = async () => {
    const v = b.dataset.bg;
    if (v !== "keep" && !rt.info.seg_ready && !(await rtFetch())) return;
    rt.s.background = v; renderRtPanel(); rtRender();
  };
  const link = P.querySelector(".rtlink");
  if (link) link.onclick = () => { rt.linked = !rt.linked; link.setAttribute("aria-pressed", String(rt.linked)); };
  const f = $("rtFetch");
  if (f) f.onclick = async () => { if (await rtFetch()) { renderRtPanel(); rtRender(true); } };
  for (const b of P.querySelectorAll("[data-reset]")) b.onclick = (e) => {
    e.preventDefault(); e.stopPropagation();
    const g = b.dataset.reset, d = rtDefaults();
    if (RT_GROUP_KEYS[g]) { for (const k of RT_GROUP_KEYS[g]) rt.s[k] = d[k]; rt.master[g] = 0; }
    if (g === "color") { for (const k of RT_COLOR_KEYS) rt.s[k] = d[k]; rt.look = "Gốc"; }
    if (g === "bg") { rt.s.background = "keep"; rt.s.bgBlur = d.bgBlur; rt.s.bgColor = d.bgColor; }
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

/** Ask for a new preview; only one runs at a time, the newest settings win. */
function rtRender(now = false) {
  clearTimeout(rt.timer);
  rt.timer = setTimeout(rtRun, now ? 0 : 180);
}

async function rtRun() {
  if (!rt.open) return;
  if (rt.busy) { rt.again = true; return; }
  rt.busy = true;
  $("rtWait").hidden = false;
  const idx = rt.list[rt.at];
  try {
    const r = await invoke("retouch_preview", { id: st.sid, idx, settings: rt.s });
    if (r.path && rt.list[rt.at] === idx) {
      rt.before = fileSrc(r.before);
      rt.after = fileSrc(r.path);
      rtShow();
      $("rtFaces").textContent = r.faces ? `${r.faces} khuôn mặt` : "Không thấy khuôn mặt: chỉ chỉnh màu và nền";
    }
  } catch (e) {
    toast("Lỗi khi chỉnh ảnh: " + esc(e), 8000);
  }
  rt.busy = false;
  $("rtWait").hidden = true;
  if (rt.again) { rt.again = false; rtRun(); }
}

function rtShow() {
  const split = $("rtSplit").getAttribute("aria-pressed") === "true";
  $("rtA").src = rt.hold ? rt.before : rt.after;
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
  $("rtResetAll").onclick = () => { rt.s = rtDefaults(); rt.master = { skin: 0, features: 0, shape: 0 }; rt.look = "Gốc"; renderRtPanel(); rtRender(); };
  $("rtQuick").onclick = () => { rt.s = rtDefaults(); rt.master = { skin: 50, features: 50, shape: 50 }; rtFromMasters(); applyLook("Trong trẻo"); };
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
