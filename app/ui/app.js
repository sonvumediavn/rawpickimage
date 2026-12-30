// Son Vu Media UI. Talks to the Rust side through Tauri commands; all heavy work happens there.
"use strict";

const T = window.__TAURI__;
// One command on the Rust side, shared by the window and the web version.
const invoke = (cmd, args) => T.core.invoke("call", { cmd, args: args || {} });
const fileSrc = (p) => (p ? T.core.convertFileSrc(p) : "");
const $ = (id) => document.getElementById(id);

const CRIT_LABEL = { exposure: "Phơi sáng", sharp: "Độ nét", comp: "Bố cục", color: "Màu sắc", noise: "Nhiễu", people: "Người" };
const PRESETS = {
  balanced: [20, 25, 15, 10, 10, 20],
  event: [20, 25, 10, 10, 5, 30],
  landscape: [25, 15, 30, 20, 10, 5],
  portrait: [20, 20, 10, 10, 5, 35],
};
const REASONS = {
  "closed-eyes": "Nhắm mắt", blurry: "Mờ, rung, trượt nét", overexposed: "Cháy sáng / thừa sáng", underexposed: "Thiếu sáng",
  tilted: "Nghiêng", composition: "Sai bố cục", noise: "Nhiễu hạt nặng", duplicate: "Trùng lặp", broken: "File hỏng", "low-score": "Điểm thấp",
  "not-starred": "Không gắn sao trên máy", enough: "Đã đủ ảnh chủ thể này",
};
const CORE_OPTS = [
  ["reject_closed_eyes", "Loại ảnh có người nhắm mắt"],
  ["review_open_mouth", "Ảnh nhân vật chính đang há miệng đưa vào «Cần xem lại»"],
  ["dedupe", "Lọc ảnh trùng, giữ ảnh đẹp nhất mỗi loạt"],
  ["keep_each_shot", "Cảnh chụp nhiều tấm (nhóm nhận giải…) giữ ít nhất 1 tấm đẹp nhất"],
  ["speaker_head_up", "Nhân vật chính (một hoặc hai người trong ảnh) cúi đầu hoặc nhìn xuống: đưa vào «Cần xem lại»"],
  ["mouth_mid_word", "Nhân vật chính đang nói dở hoặc miệng méo: đưa vào «Cần xem lại»"],
  ["centre_facing", "Hàng người đứng chụp (nhóm lên sân khấu…): người đứng giữa quay mặt đi hoặc nhắm mắt thì đưa vào «Cần xem lại»"],
  ["story", "Đủ loại ảnh kể câu chuyện (toàn cảnh, phát biểu, chi tiết, tập thể…)"],
  ["for_post", "Chọn để đăng fanpage, website: mỗi cảnh 1 ảnh đẹp nhất, cả show tối đa 80 ảnh (một bài Facebook), hoặc theo «Giới hạn số ảnh chọn»"],
  ["cover_everyone", "Mỗi người xuất hiện rõ từ 2 ảnh trở lên có ít nhất 1 ảnh được chọn (khách mời, đại biểu không bị sót)"],
  ["show_relative", "Tính mờ, tối theo chính show đó: hội trường tối thì chỉ loại ảnh tệ hơn hẳn các ảnh khác"],
  ["per_subject", "Khi không chọn để đăng: người phát biểu 3–5 tấm, mỗi nhóm và mỗi nhân vật quan trọng khoảng 3 tấm đẹp nhất"],
  ["use_learned", "Dùng điều AI đã học từ lựa chọn của bạn"],
  ["self_tune", "AI tự kiểm tra trên các show bạn đã dạy và tự chỉnh cài đặt cho khớp bạn nhất"],
];

const st = {
  info: null, prefs: null, profile: null,
  // Sessions: one folder each. `views` caches the full data of analysed sessions.
  sid: null, metas: [], views: {}, progress: {},
  session: null, verdicts: [], summary: null,
  tab: "all", reason: "", sort: "time", view: [], cur: -1, starMin: 1,
  // Side panel filters (combined with the tab).
  scene: "", grade: "", person: null, people: [],
  // Photos ticked in the grid (indexes), and where a Shift+click range starts.
  sel: new Set(), anchor: null,
};

const SCENES = [
  ["overview", "Toàn cảnh", "Quy mô sự kiện"],
  ["speaker", "Phát biểu", "Người một mình ở micro, trên sân khấu"],
  ["portrait", "Nhân vật", "Gương mặt, cảm xúc, chân dung"],
  ["interaction", "Tương tác", "Bắt tay, trao đổi, trao quà"],
  ["group", "Tập thể", "Nhóm người cùng nhìn máy"],
  ["activity", "Hoạt động", "Mọi người đang tham gia chương trình"],
  ["detail", "Chi tiết", "Bục, biểu trưng, tài liệu, trang trí"],
  ["moment", "Khoảnh khắc", "Cười, cổ vũ, cảm xúc tự nhiên"],
];
const sceneLabel = (k) => (SCENES.find((x) => x[0] === k) || [k, "Khác"])[1];
// Score out of 10 (the 100-point scale ÷ 10).
const GRADES = [
  ["top", "Ưu tiên chọn", (v) => v >= 9, "9–10 điểm"],
  ["good", "Ảnh tốt", (v) => v >= 8 && v < 9, "8–8,9 điểm"],
  ["ok", "Dùng được", (v) => v >= 6.5 && v < 8, "6,5–7,9 điểm"],
  ["weak", "Cân nhắc loại", (v) => v < 6.5, "dưới 6,5 điểm"],
];
const gradeOf = (score) => GRADES.find((g) => g[2](score));
const personName = (id) => (st.people.find((p) => p.id === id) || {}).name || "Nhân vật";
const meta = (id = st.sid) => st.metas.find((m) => m.id === id);

// ---------------------------------------------------------------- helpers

function toast(html, ms = 5000) {
  const t = $("toast");
  t.innerHTML = html;
  t.hidden = false;
  clearTimeout(toast.h);
  toast.h = setTimeout(() => (t.hidden = true), ms);
}
function esc(s) {
  return String(s ?? "").replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]));
}

/**
 * In-page question box. The app's webview (macOS above all) silently refuses the browser's own
 * confirm() and prompt(), so every question goes through this.
 * With `value` it asks for text and resolves to the text (or null); otherwise to true/false.
 */
function ask(text, { value = null, ok = "Đồng ý", title = "", cancel = "Huỷ" } = {}) {
  return new Promise((resolve) => {
    const wrap = document.createElement("div");
    wrap.className = "modal ask";
    const withInput = value !== null;
    wrap.innerHTML = `<form class="box">
      ${title ? `<h3>${esc(title)}</h3>` : ""}
      <p class="asktext">${esc(text)}</p>
      ${withInput ? `<input class="askin" spellcheck="false" aria-label="${esc(title || text)}">` : ""}
      <div class="row2 end"><button type="button" class="btn" data-no>${esc(cancel)}</button><button type="submit" class="btn primary">${esc(ok)}</button></div>
    </form>`;
    const input = wrap.querySelector(".askin");
    if (input) input.value = value;
    const done = (v) => { wrap.remove(); document.removeEventListener("keydown", onKey, true); resolve(v); };
    const onKey = (e) => { if (e.key === "Escape") { e.stopPropagation(); done(withInput ? null : false); } };
    wrap.querySelector("form").onsubmit = (e) => { e.preventDefault(); done(withInput ? input.value : true); };
    wrap.querySelector("[data-no]").onclick = () => done(withInput ? null : false);
    wrap.onclick = (e) => { if (e.target === wrap) done(withInput ? null : false); };
    document.addEventListener("keydown", onKey, true);
    document.body.append(wrap);
    (input || wrap.querySelector("[type=submit]")).focus();
    if (input) input.select();
  });
}
/** Like ask(), with several answers: resolves to the chosen key, or null when dismissed. */
function choose(text, options, title = "") {
  return new Promise((resolve) => {
    const wrap = document.createElement("div");
    wrap.className = "modal ask";
    wrap.innerHTML = `<form class="box">
      ${title ? `<h3>${esc(title)}</h3>` : ""}
      <p class="asktext">${esc(text)}</p>
      <div class="row2 end"><button type="button" class="btn" data-no>Huỷ</button>${options.map(([k, label], i) => `<button type="button" class="btn ${i ? "" : "primary"}" data-k="${esc(k)}">${esc(label)}</button>`).join("")}</div>
    </form>`;
    const done = (v) => { wrap.remove(); document.removeEventListener("keydown", onKey, true); resolve(v); };
    const onKey = (e) => { if (e.key === "Escape") { e.stopPropagation(); done(null); } };
    for (const b of wrap.querySelectorAll("[data-k]")) b.onclick = () => done(b.dataset.k);
    wrap.querySelector("form").onsubmit = (e) => { e.preventDefault(); done(options[0][0]); };
    wrap.querySelector("[data-no]").onclick = () => done(null);
    wrap.onclick = (e) => { if (e.target === wrap) done(null); };
    document.addEventListener("keydown", onKey, true);
    document.body.append(wrap);
    wrap.querySelector("[data-k]").focus();
  });
}
function cls(v) { return v >= 7.5 ? "hi" : v >= 5 ? "mid" : "lo"; }
function decKind(d) { return d.kind; }
/** AI picking switched off: nothing is chosen until Sơn chooses. */
const aiOff = () => st.prefs && st.prefs.settings.options.ai_pick === false;

function decLabel(d) {
  if (d.kind === "selected") return "Đã chọn";
  if (d.kind === "review") return aiOff() ? "Chưa chọn" : "Cần xem lại";
  return "Bị loại: " + (REASONS[d.reason] || d.reason);
}
function fmtTime(t) {
  if (t == null) return "";
  const d = new Date((t + 946684800) * 1000);
  return d.toISOString().slice(11, 19);
}

// Modal progress, only for the memory-card copy; sessions show progress in their own tab.
let busyOn = false;
function busy(on, text) {
  busyOn = on;
  $("busy").hidden = !on;
  if (text) $("busyText").textContent = text;
  $("busyBar").style.width = "0%";
  $("busyCount").textContent = "";
}
T.event.listen("progress", (e) => {
  const { session, done, total, stage } = e.payload;
  if (session == null) {
    if (!busyOn) return;
    $("busyText").textContent = stage + "…";
    $("busyBar").style.width = total ? (100 * done) / total + "%" : "0%";
    $("busyCount").textContent = `${done} / ${total}`;
    return;
  }
  st.progress[session] = { done, total, stage };
  renderTabs();
  if (session === st.sid) { renderProgress(); renderLive(); }
});
// Live mode analysed new photos (or sent them): show them without losing the place in the grid.
T.event.listen("session-updated", async (e) => {
  const id = e.payload;
  const v = await invoke("get_session", { id }).catch(() => null);
  if (!v) return;
  // Not under the open viewer: its photo numbers would move. Shown when the viewer closes.
  if (id === st.sid && !$("detail").hidden) { st.pendingLive = v; return; }
  applyLiveView(v);
});
function applyLiveView(v) {
  const id = v.meta.id;
  const main = document.querySelector("main");
  const top = main.scrollTop;
  st.views[id] = v;
  Object.assign(meta(id) || {}, v.meta);
  if (st.sid === id) { renderMain(); main.scrollTop = top; }
  renderTabs();
}
T.event.listen("sessions-changed", async () => {
  st.metas = await invoke("list_sessions");
  renderTabs();
  renderMain();
});
$("btnCancel").onclick = () => {
  invoke("cancel", { id: null });
  // Past the point where the work can stop, don't keep the window locked.
  setTimeout(() => { if (busyOn) { busy(false); toast("Đã dừng chờ. Phần đang làm dở sẽ tự xong ở nền."); } }, 2500);
};

// ---------------------------------------------------------------- settings rail

function renderMeta() {
  const i = st.info;
  $("meta").textContent = `v${i.version} · ${i.threads} luồng CPU · AI khuôn mặt: ${i.face_ok ? "bật" : "chưa có"}`;
  if (i.face_warning) {
    $("faceWarn").hidden = false;
    $("faceWarn").textContent = i.face_warning;
  }
}

function renderPresets() {
  for (const b of $("presets").children) b.setAttribute("aria-pressed", String(b.dataset.p === st.prefs.preset));
}

function renderWeights() {
  const w = st.prefs.settings.weights;
  $("weights").innerHTML = st.info.criteria
    .map((k, i) => `<div class="wrow"><span>${CRIT_LABEL[k]}</span><input type="range" min="0" max="50" step="5" value="${w[i]}" data-i="${i}" aria-label="Trọng số ${CRIT_LABEL[k]}"><output>${w[i]}</output></div>`)
    .join("");
  for (const r of $("weights").querySelectorAll("input")) {
    r.oninput = () => {
      r.nextElementSibling.textContent = r.value;
    };
    r.onchange = () => {
      st.prefs.settings.weights[+r.dataset.i] = +r.value;
      st.prefs.preset = "custom";
      renderPresets();
      savePrefs();
    };
  }
}

function renderRules() {
  const s = st.prefs.settings;
  $("thr").value = s.threshold;
  $("thrOut").textContent = s.threshold.toFixed(1);
  $("mar").value = s.review_margin;
  $("marOut").textContent = s.review_margin.toFixed(1);
  $("maxSel").value = s.max_selected ?? "";
  $("dupSec").value = s.dedupe_seconds;
  $("keepSeries").value = s.keep_per_series;
  $("optRecursive").checked = st.prefs.recursive;
  $("optAuto").checked = s.options.auto_apply;
  $("expRawCrop").value = st.prefs.export.raw_crop || "both";
  $("expByScene").checked = !!st.prefs.export.by_scene;
  $("expXmp").checked = st.prefs.export.xmp !== false;
  renderShootMode();
  renderExpMode();
}

function suggestionFor(key) {
  return (st.session?.suggestions || []).find((s) => s.key === key);
}

function renderOptions() {
  const o = st.prefs.settings.options;
  $("coreOpts").innerHTML = CORE_OPTS.map(([k, t]) => `<label class="chk"><input type="checkbox" data-k="${k}" ${o[k] ? "checked" : ""}> ${t}</label>`).join("");
  $("featOpts").innerHTML = st.info.catalog
    .map((f) => {
      const soon = f.phase > 1;
      const sug = suggestionFor(f.key);
      return `<div class="feat ${soon ? "soon" : ""}">
        <label class="chk t"><span><input type="checkbox" data-k="${f.key}" ${o[f.key] ? "checked" : ""}> ${esc(f.title)}</span>${soon ? `<span class="badge">giai đoạn ${f.phase}</span>` : ""}</label>
        <p class="d">${esc(f.desc)}</p>
        ${sug && sug.on ? `<p class="sug">AI gợi ý bật: ${esc(sug.reason)}</p>` : ""}
      </div>`;
    })
    .join("");
  for (const c of document.querySelectorAll("#coreOpts input, #featOpts input")) {
    c.onchange = () => {
      o[c.dataset.k] = c.checked;
      const f = st.info.catalog.find((x) => x.key === c.dataset.k);
      if (f && f.phase > 1 && c.checked) toast(`«${esc(f.title)}» sẽ có ở giai đoạn ${f.phase}. Lựa chọn của bạn được lưu lại.`);
      if (c.dataset.k === "safe_copy" && c.checked) toast("Dùng nút «Chép từ thẻ nhớ…» để chép an toàn trước khi lọc.");
      renderCams();
      savePrefs();
    };
  }
  renderCams();
}

function renderCams() {
  const box = $("cams");
  const o = st.prefs.settings.options;
  if (!o.multi_camera || !st.session) {
    box.innerHTML = "";
    return;
  }
  const cams = [...new Set(st.session.photos.map((p) => p.camera).filter((c) => c && c !== "Không rõ máy"))];
  if (cams.length < 2) {
    box.innerHTML = `<p class="note">Chỉ thấy một máy ảnh trong thư mục này.</p>`;
    return;
  }
  const off = st.prefs.settings.camera_offsets;
  box.innerHTML =
    `<p class="note">Lệch giờ từng máy (giây, cộng vào giờ của máy đó):</p>` +
    cams.map((c) => `<div class="cam"><span>${esc(c)}</span><input type="number" step="1" data-c="${esc(c)}" value="${off[c] ?? 0}"></div>`).join("");
  for (const i of box.querySelectorAll("input")) {
    i.onchange = () => {
      off[i.dataset.c] = +i.value || 0;
      savePrefs();
    };
  }
}

function renderProfile(p) {
  if (p) st.profile = p;
  p = st.profile;
  if (!p) return;
  const sel = $("profileSel");
  if (!st.info.profiles.includes(st.prefs.profile)) st.info.profiles.unshift(st.prefs.profile);
  sel.innerHTML = st.info.profiles.map((n) => `<option ${n === st.prefs.profile ? "selected" : ""}>${esc(n)}</option>`).join("");
  const pct = (v) => (v == null ? "—" : Math.round(v * 100) + "%");
  $("profileBox").innerHTML = p.ready
    ? `Đã học từ <b>${p.samples}</b> ảnh (<b>${p.manual || 0}</b> ảnh bạn tự chọn${p.seen ? `, nhìn hình <b>${p.seen}</b> ảnh` : ""}) · tái hiện đúng <b>${pct(p.accuracy)}</b> lựa chọn của bạn · gu của bạn chiếm <b>${pct(p.trust)}</b> điểm${p.shared ? " · học chung với máy khác" : ""}<ul>${p.explain.map((e) => `<li>${esc(e)}</li>`).join("")}</ul>
       <p class="note">Thấy AI chọn sai thì bấm Chọn (P) hoặc Loại (X): AI học ngay từng lần bấm.</p>`
    : `Đang học gu của bạn: <b>${p.samples}</b> / ${p.min_samples} lựa chọn (cần cả ảnh giữ lẫn ảnh bỏ).
       <p class="note">Mở ảnh AI chọn sai, bấm Chọn (P) hoặc Loại (X). Mỗi lần bấm AI học ngay, đủ ${p.min_samples} lần là bắt đầu chấm theo gu bạn.</p>`;
  if (p.locked_by) {
    $("profileBox").insertAdjacentHTML("beforeend", `<p class="note live">🔒 Gu này do máy <b>${esc(p.locked_by)}</b> khoá: máy này dùng gu đó để chọn ảnh nhưng không dạy thêm. Muốn dạy theo gu riêng, tạo loại sự kiện mới (nút +).</p>`);
  } else if (p.shared) {
    $("profileBox").insertAdjacentHTML("beforeend", `<label class="chk" title="Máy khác dùng chung thư mục học vẫn chọn ảnh theo gu này, nhưng lựa chọn của họ không dạy thêm vào gu này"><input type="checkbox" id="lockTaste" ${p.locked ? "checked" : ""}> 🔒 Khoá gu này: máy khác chỉ dùng, không dạy thêm</label>`);
    $("lockTaste").onchange = async (e) => {
      renderProfile(await invoke("lock_profile", { name: st.prefs.profile, yes: e.target.checked }));
      toast(e.target.checked ? "Đã khoá gu. Máy khác chọn loại sự kiện này sẽ chọn ảnh theo gu bạn, không làm thay đổi gu." : "Đã mở khoá: máy khác dạy thêm được vào gu này.", 7000);
    };
  }
  $("btnTrain").disabled = !(st.session && meta()?.phase === "ready");
}

function renderExpMode() {
  const fmt = st.prefs.export.format || "keep";
  $("expFormat").value = fmt;
  $("expQuality").value = st.prefs.export.quality || 92;
  $("expQualityVal").textContent = $("expQuality").value;
  $("expQualityRow").hidden = fmt !== "jpeg";
  const mv = !!st.prefs.export.move_files && fmt === "keep";
  for (const b of $("expMode").children) b.setAttribute("aria-checked", String((b.dataset.m === "move") === mv)), b.setAttribute("aria-pressed", String((b.dataset.m === "move") === mv));
  $("expNote").textContent = fmt !== "keep"
    ? `Mỗi ảnh xuất ra một file ${FORMAT_NAMES[fmt]} (ảnh RAW lấy từ ảnh xem trước cỡ lớn trong file, ảnh đã crop thì cắt sẵn). Ảnh gốc luôn giữ nguyên, kể cả khi chọn «Chuyển».`
    : mv
    ? "Ảnh được chuyển sang thư mục bạn chọn khi bấm Xuất. Bản gốc chỉ bị xoá sau khi bản mới đã kiểm tra khớp từng byte; cùng ổ đĩa thì chỉ đổi chỗ, không ghi lại file."
    : "Ảnh gốc giữ nguyên. File RAW và JPEG được chép nguyên bản, kiểm tra checksum từng file.";
}

let saveTimer = 0;
function savePrefs() {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(async () => {
    const v = await invoke("save_prefs", { id: st.sid, prefs: st.prefs });
    const m = meta();
    if (m) m.prefs = JSON.parse(JSON.stringify(st.prefs));
    if (v && st.session) applyVerdicts(v);
  }, 120);
}

function wireRail() {
  for (const b of $("presets").children) {
    b.onclick = () => {
      st.prefs.preset = b.dataset.p;
      st.prefs.settings.weights = [...PRESETS[b.dataset.p]];
      renderPresets();
      renderWeights();
      savePrefs();
    };
  }
  $("thr").oninput = () => ($("thrOut").textContent = (+$("thr").value).toFixed(1));
  $("thr").onchange = () => { st.prefs.settings.threshold = +$("thr").value; savePrefs(); };
  $("mar").oninput = () => ($("marOut").textContent = (+$("mar").value).toFixed(1));
  $("mar").onchange = () => { st.prefs.settings.review_margin = +$("mar").value; savePrefs(); };
  $("maxSel").onchange = () => { const v = parseInt($("maxSel").value, 10); st.prefs.settings.max_selected = v > 0 ? v : null; savePrefs(); };
  $("dupSec").onchange = () => { st.prefs.settings.dedupe_seconds = Math.max(0, +$("dupSec").value || 0); savePrefs(); };
  $("keepSeries").onchange = () => { st.prefs.settings.keep_per_series = Math.max(1, parseInt($("keepSeries").value, 10) || 1); savePrefs(); };
  $("optRecursive").onchange = () => { st.prefs.recursive = $("optRecursive").checked; savePrefs(); };
  $("optAuto").onchange = () => { st.prefs.settings.options.auto_apply = $("optAuto").checked; savePrefs(); };
  $("expRawCrop").onchange = () => { st.prefs.export.raw_crop = $("expRawCrop").value; savePrefs(); };
  $("expByScene").onchange = () => { st.prefs.export.by_scene = $("expByScene").checked; savePrefs(); };
  $("expXmp").onchange = () => { st.prefs.export.xmp = $("expXmp").checked; savePrefs(); };
  $("btnWriteXmp").onclick = doWriteXmp;
  for (const b of $("shootMode").children) {
    b.onclick = () => {
      const m = b.dataset.m;
      st.prefs.settings.options.mode = m;
      // The weights that suit the kind of shoot (product ignores people in the rules anyway).
      const preset = m === "studio" ? "portrait" : m === "product" ? "balanced" : "event";
      st.prefs.preset = preset;
      st.prefs.settings.weights = [...PRESETS[preset]];
      renderPresets();
      renderWeights();
      renderShootMode();
      savePrefs();
    };
  }
  $("expFormat").onchange = () => { st.prefs.export.format = $("expFormat").value; renderExpMode(); savePrefs(); };
  $("expQuality").oninput = () => { $("expQualityVal").textContent = $("expQuality").value; };
  $("expQuality").onchange = () => { st.prefs.export.quality = +$("expQuality").value; savePrefs(); };
  for (const b of $("expMode").children) {
    b.onclick = () => { st.prefs.export.move_files = b.dataset.m === "move"; renderExpMode(); savePrefs(); };
  }
  $("profileSel").onchange = async () => {
    st.prefs.profile = $("profileSel").value;
    renderProfile(await invoke("profile_info", { name: st.prefs.profile }));
    savePrefs();
  };
  $("btnNewProfile").onclick = async () => {
    const n = await ask("Ví dụ: Cưới, Hội nghị, Sân khấu. AI học riêng cho từng loại sự kiện.", { value: "", title: "Thêm loại sự kiện", ok: "Thêm" });
    if (!n || !n.trim()) return;
    st.prefs.profile = n.trim();
    st.info.profiles.unshift(st.prefs.profile);
    invoke("profile_info", { name: st.prefs.profile }).then(renderProfile);
    savePrefs();
  };
  $("btnTrain").onclick = async () => {
    try {
      const p = await invoke("train", { id: st.sid });
      renderProfile(p);
      toast(p.ready ? `AI đã học xong, tái hiện đúng ${Math.round(p.accuracy * 100)}% lựa chọn của bạn.` : `Đã lưu ${p.samples} lựa chọn. Cần ${p.min_samples} ảnh có cả giữ và bỏ để AI bắt đầu học.`);
    } catch (e) { toast(esc(e)); }
  };
}

// ---------------------------------------------------------------- folder in

// ---------------------------------------------------------------- sessions

function sessionLabel(m) {
  const pr = st.progress[m.id];
  if (m.phase === "waiting") return "đang chờ";
  if (m.phase === "analyzing" || m.phase === "exporting") return pr && pr.total ? Math.round((100 * pr.done) / pr.total) + "%" : "…";
  if (m.phase === "failed") return "lỗi";
  if (m.summary) return `${m.summary.selected}/${m.summary.total}`;
  return "trống";
}

function renderTabs() {
  const box = $("stabs");
  box.innerHTML =
    st.metas
      .map((m) => `<div class="stab ${m.id === st.sid ? "on" : ""} ph-${m.phase}" data-id="${m.id}" title="${esc(sourcesTip(m))}">
        <span class="nm">${esc(m.source ? m.name : "Phiên mới")}</span><span class="st">${sessionLabel(m)}</span>
        <button class="x" data-close="${m.id}" aria-label="Đóng phiên">×</button></div>`)
      .join("") + `<button class="btn sm" id="btnNewSession" title="Mở thêm một phiên khác (thư mục hoặc ảnh lẻ)">+ Phiên mới</button>`;
  for (const t of box.querySelectorAll(".stab")) t.onclick = (e) => { if (!e.target.dataset.close) selectSession(+t.dataset.id); };
  for (const x of box.querySelectorAll("[data-close]")) x.onclick = () => closeSession(+x.dataset.close);
  $("btnNewSession").onclick = async () => selectSession((await newSession()).id);
}

async function newSession() {
  const m = await invoke("new_session");
  if (!st.metas.find((x) => x.id === m.id)) st.metas.push(m);
  renderTabs();
  return m;
}

async function closeSession(id) {
  const m = meta(id);
  if (m && m.source && !(await ask(`Ảnh và kết quả đã xuất không bị ảnh hưởng.`, { title: `Đóng phiên «${m.name}»?`, ok: "Đóng phiên" }))) return;
  await invoke("close_session", { id });
  st.metas = st.metas.filter((x) => x.id !== id);
  delete st.views[id];
  if (!st.metas.length) await newSession();
  if (st.sid === id || !meta()) selectSession(st.metas[st.metas.length - 1].id);
  else renderTabs();
}

async function selectSession(id) {
  st.sid = id;
  st.cur = -1;
  $("detail").hidden = true;
  const m = meta(id);
  st.prefs = JSON.parse(JSON.stringify(m ? m.prefs : st.info.defaults));
  if (m && m.phase === "ready" && !st.views[id]) {
    try { st.views[id] = await invoke("get_session", { id }); } catch (e) { /* closed meanwhile */ }
  }
  renderTabs();
  renderPresets();
  renderWeights();
  renderRules();
  renderOptions();
  invoke("profile_info", { name: st.prefs.profile }).then(renderProfile);
  renderMain();
}

/** Show the right panel for the current session's phase. */
function renderMain() {
  const m = meta();
  if (!m) return;
  const view = st.views[m.id];
  // Live mode keeps the photos on screen while it analyses the new ones.
  const liveRun = m.live && view && view.photos.length && ["waiting", "analyzing"].includes(m.phase);
  const ready = ((m.phase === "ready" || m.phase === "exporting") && view) || liveRun;
  $("empty").hidden = !!ready || !(m.phase === "empty" || (m.phase === "failed" && !view));
  $("emptyErr").hidden = m.phase !== "failed" || m.live;
  $("emptyErr").textContent = m.error || "";
  $("emptyLive").hidden = !m.live;
  $("emptyLive").innerHTML = m.live ? `● Đang theo dõi <b>${esc(m.source || "")}</b>. Ảnh chép vào đây sẽ được lọc ngay, không cần bấm gì.` : "";
  $("results").hidden = !ready;
  renderProgress();
  if (ready) {
    if (st.session !== view) {
      st.session = view;
      st.verdicts = view.verdicts;
      st.summary = view.summary;
      st.reason = "";
      renderSummary();
      renderGrid();
    }
  } else {
    st.session = null;
  }
  $("btnExport").disabled = m.phase !== "ready";
  $("btnExportOther").disabled = m.phase !== "ready";
  $("btnTrain").disabled = m.phase !== "ready";
  renderAiSwitch();
  renderLive();
}

function clock(s) {
  return new Date(s * 1000).toLocaleTimeString("vi-VN", { hour: "2-digit", minute: "2-digit" });
}

function renderLive() {
  const m = meta();
  if (!m || !st.info) return;
  const on = !!m.live;
  $("optLive").checked = on;
  $("liveBar").classList.toggle("on", on);
  const pr = st.progress[m.id];
  const count = pr && pr.total ? ` ${pr.done}/${pr.total}` : "";
  let note;
  if (m.posting) note = "Đang gửi ảnh đăng nhanh…" + (pr && /gửi/.test(pr.stage) ? count : "");
  else if (on && ["waiting", "analyzing"].includes(m.phase)) note = "Đang lọc ảnh mới…" + count;
  else if (on) note = (m.live_note || "Đang theo dõi thư mục") + (m.live_at ? ` · ${clock(m.live_at)}` : "");
  else note = "Bật khi sự kiện đang diễn ra: ảnh mới chép vào thư mục được tự lọc ngay";
  if (m.sent) note += ` · đã gửi ${m.sent} ảnh`;
  $("liveNote").textContent = note;
  $("optAutoPost").checked = !!(st.info.post && st.info.post.auto);
  $("optAutoPost").parentElement.hidden = !on;
  $("btnPost").textContent = m.unsent ? `Đăng nhanh (${m.unsent} ảnh mới)` : "Đăng nhanh";
  $("btnPost").disabled = (!m.unsent && !(st.sel && st.sel.size)) || m.posting;
}

function postDir() {
  return (st.info.post && st.info.post.dir) || st.info.drive_dir || null;
}

async function pickPostDir() {
  const def = postDir() || (st.info.drive_roots || [])[0];
  const d = await T.dialog.open({ directory: true, multiple: false, title: "Chọn thư mục trên Google Drive để gửi ảnh đăng nhanh (mở được trên điện thoại)", defaultPath: def || undefined });
  if (!d) return false;
  st.info = Object.assign(st.info, await invoke("set_post", { path: d }));
  renderPostBox();
  return true;
}

function renderPostBox() {
  const p = st.info.post || {};
  const d = postDir();
  const size = p.opts ? p.opts.long_side : 2048;
  $("postBox").innerHTML = `<span><b>Đăng nhanh</b> gửi ảnh chọn (JPG gọn) vào:</span>
    <span class="path">${d ? esc(d) : "chưa chọn, app hỏi khi bấm lần đầu"}${d && !p.dir ? " (thư mục Drive ở trên)" : ""}</span>
    <span class="row"><button class="btn sm" id="postChange">${d ? "Đổi thư mục" : "Chọn thư mục…"}</button>
    <select id="postSize" aria-label="Cỡ ảnh đăng nhanh">
      <option value="2048">2048px (Facebook nét nhất)</option>
      <option value="1080">1080px (Instagram, gửi Zalo nhanh)</option>
      <option value="0">Giữ cỡ gốc</option>
    </select></span>`;
  $("postSize").value = String(size);
  $("postChange").onclick = pickPostDir;
  $("postSize").onchange = async (e) => { st.info = Object.assign(st.info, await invoke("set_post", { longSide: +e.target.value })); };
}

async function doPost() {
  const m = meta();
  if (!m) return;
  await chooseTickedFirst("gửi");
  if (!postDir() && !(await pickPostDir())) return;
  try {
    const r = await invoke("post_new", { id: m.id });
    const n = r.report.done.length;
    const mb = (r.report.bytes / 1e6).toFixed(1);
    toast(
      (n ? `Đã gửi ${n} ảnh (${mb} MB) vào <span class="path">${esc(r.report.dir)}</span>. Mở Google Drive trên điện thoại để đăng.` : "Không có ảnh chọn mới để gửi.") +
        (r.report.errors.length ? `<br>${r.report.errors.length} ảnh lỗi: ${esc(r.report.errors[0])}` : "") +
        (r.link ? ` · <a id="postLink">Mở trên Drive</a>` : ` · <a id="postOpen">Mở thư mục</a>`),
      12000,
    );
    const a = document.getElementById("postLink");
    if (a) a.onclick = () => T.opener.openUrl(r.link);
    const o = document.getElementById("postOpen");
    if (o) o.onclick = () => T.opener.openPath(r.report.dir);
  } catch (e) {
    toast(esc(e));
  }
}

async function setLive(on, path) {
  const m = meta();
  if (!m) return;
  try {
    const mm = await invoke("set_live", { id: m.id, yesLive: on, path: path || null });
    Object.assign(m, mm);
    renderTabs();
    renderMain();
    if (on) toast(`Đang theo dõi thư mục. Chép ảnh vào đó (thẻ nhớ, Wi-Fi máy ảnh): vài giây sau app tự lọc${st.info.post && st.info.post.auto ? " và tự gửi ảnh chọn vào thư mục đăng nhanh" : ""}.`, 9000);
  } catch (e) {
    $("optLive").checked = !on;
    toast(esc(e));
  }
}

function renderAiSwitch() {
  $("optAiPick").checked = !aiOff();
  // Stars: offered once the folder has starred (or camera-locked) photos, or the mode is on.
  const o = st.prefs ? st.prefs.settings.options : {};
  const photos = (st.session && st.session.photos) || [];
  const n = photos.filter((p) => p.stars > 0 || p.protected).length;
  const mode = o.stars || "off";
  $("starWrap").hidden = !n && mode === "off";
  $("optStars").value = mode;
  $("optStars").options[0].textContent = n ? `Bỏ qua sao trên máy (${n} ảnh có sao)` : "Bỏ qua sao trên máy";
  const t = [...$("tabs").children].find((b) => b.dataset.t === "review");
  if (t) t.textContent = aiOff() ? "Chưa chọn" : "Cần xem lại";
}

function renderProgress() {
  const m = meta();
  const liveRun = m && m.live && st.views[m.id] && st.views[m.id].photos.length;
  const run = m && ["waiting", "analyzing", "exporting"].includes(m.phase) && !(liveRun && m.phase !== "exporting");
  $("sprog").hidden = !run;
  if (!run) return;
  const pr = st.progress[m.id] || { done: 0, total: 0, stage: "" };
  $("sprogText").textContent = m.phase === "waiting" ? "Đang chờ phiên khác phân tích xong (máy chạy từng thư mục một để không bị chậm)…" : (pr.stage || "Đang đọc thư mục") + "…";
  $("sprogBar").style.width = pr.total ? (100 * pr.done) / pr.total + "%" : "0%";
  $("sprogCount").textContent = pr.total ? `${pr.done} / ${pr.total} · ${m.name || m.source || ""}` : m.name || m.source || "";
}

const baseName = (p) => String(p).split(/[\\/]/).filter(Boolean).pop() || p;
const PHOTO_EXTS = ["jpg", "jpeg", "jfif", "jpe", "png", "tif", "tiff", "webp", "heic", "heif", "hif", "bmp", "gif", "tga",
  "cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "dng", "raf", "orf", "rw2", "pef", "srw", "3fr", "iiq", "erf", "kdc", "mrw", "x3f", "rwl"];

/** Everything a session holds, for its tab's tooltip. */
function sourcesTip(m) {
  const list = m.sources && m.sources.length ? m.sources : m.source ? [{ path: m.source, photo: false, missing: false }] : [];
  if (!list.length) return "Chưa có thư mục";
  const dirs = list.filter((x) => !x.photo), photos = list.filter((x) => x.photo);
  const lines = dirs.map((x) => "📁 " + x.path + (x.missing ? " (không thấy)" : ""));
  for (const x of photos.slice(0, 12)) lines.push("🖼 " + x.path + (x.missing ? " (không thấy)" : ""));
  if (photos.length > 12) lines.push(`… và ${photos.length - 12} ảnh lẻ khác`);
  return lines.join("\n");
}

/** Analyse `path` in session `id` (a new session if omitted and the current one is busy). */
async function openFolder(path, id) {
  if (path) return openSources([path], id);
}

/** Open folders and single photos in session `id` (a new session if omitted and the current one
 * holds photos already); `add` puts them with what the session holds. */
async function openSources(paths, id, add = false) {
  paths = (paths || []).filter(Boolean);
  if (!paths.length) return;
  if (id == null) {
    const cur = meta();
    id = cur && cur.phase === "empty" ? cur.id : (await newSession()).id;
  }
  if (st.sid !== id) await selectSession(id);
  const m = meta(id);
  if (m) {
    m.phase = "waiting";
    if (!add || !m.source) { m.source = paths[0]; m.name = baseName(paths[0]) + (paths.length > 1 ? ` + ${paths.length - 1}` : ""); }
  }
  renderTabs();
  renderMain();
  try {
    const v = await invoke("analyze", { id, sources: paths, add });
    st.views[id] = v;
    Object.assign(meta(id) || {}, v.meta);
    if (st.sid === id) {
      st.prefs = JSON.parse(JSON.stringify(v.meta.prefs));
      renderRules();
      renderOptions();
      renderProfile(v.profile);
      renderMain();
      if (v.applied.length) toast("AI đã tự bật: " + v.applied.map(esc).join(", "));
    }
    renderTabs();
  } catch (e) {
    if (String(e) !== "Đã dừng") toast(esc(e));
    st.metas = await invoke("list_sessions");
    renderTabs();
    renderMain();
  }
}

/** Reopen saved sessions after a restart (from the cache, one after another). */
async function restoreSessions() {
  for (const m of st.metas.filter((x) => x.source)) {
    try {
      const v = await invoke("analyze", { id: m.id, source: null });
      st.views[m.id] = v;
      Object.assign(meta(m.id) || {}, v.meta);
      if (st.sid === m.id) renderMain();
      renderTabs();
    } catch (e) { /* folder moved or deleted: the tab shows the error */ }
  }
}

async function pickFolder(title) {
  return await T.dialog.open({ directory: true, multiple: false, title });
}

/** Several folders at once (Ctrl/Shift in the dialog). */
async function pickFolders(title) {
  const r = await T.dialog.open({ directory: true, multiple: true, title });
  return r ? [].concat(r) : [];
}

/** Single photos, picked one by one (Ctrl/Shift for several). */
async function pickPhotos(title) {
  const r = await T.dialog.open({ multiple: true, title, filters: [{ name: "Ảnh (RAW, JPEG, HEIC, PNG…)", extensions: PHOTO_EXTS.concat(PHOTO_EXTS.map((x) => x.toUpperCase())) }] });
  return r ? [].concat(r) : [];
}

/** Dropped or picked while the session shows photos: add them to it, or start a new session. */
async function addOrNew(paths) {
  const m = meta();
  if (!m || m.phase === "empty" || (m.phase === "failed" && !st.views[m.id])) return openSources(paths, m ? m.id : null);
  if (!["ready", "failed"].includes(m.phase)) return openSources(paths, (await newSession()).id);
  const what = paths.length === 1 ? `«${baseName(paths[0])}»` : `${paths.length} mục (thư mục hoặc ảnh)`;
  const c = await choose(`Thêm ${what} vào phiên «${m.name}» để lọc chung, hay mở một phiên mới?`, [["add", "Thêm vào phiên này"], ["new", "Mở phiên mới"]], "Thêm ảnh");
  if (c === "add") return openSources(paths, m.id, true);
  if (c === "new") return openSources(paths, (await newSession()).id);
}

function wireIn() {
  const drop = $("drop");
  drop.onclick = async () => openSources(await pickFolders("Chọn thư mục ảnh (giữ Ctrl để chọn nhiều thư mục cho một phiên)"));
  $("btnPickPhotos").onclick = async () => { const p = await pickPhotos("Chọn ảnh lẻ (giữ Ctrl hoặc Shift để chọn nhiều ảnh)"); if (p.length) addOrNew(p); };
  $("btnPickMain").onclick = async () => openSources(await pickFolders("Chọn thư mục ảnh cho phiên này (giữ Ctrl để chọn nhiều thư mục)"), st.sid);
  $("btnPickMainPhotos").onclick = async () => openSources(await pickPhotos("Chọn ảnh lẻ cho phiên này (giữ Ctrl hoặc Shift để chọn nhiều ảnh)"), st.sid);
  $("sprogStop").onclick = () => invoke("cancel", { id: st.sid });
  $("btnLiveMain").onclick = async () => {
    const p = await pickFolder("Chọn thư mục bạn chép ảnh sự kiện vào (trống cũng được)");
    if (!p) return;
    if (!postDir()) await pickPostDir();
    setLive(true, p);
  };
  $("optLive").onchange = (e) => setLive(e.target.checked);
  $("optAutoPost").onchange = async (e) => {
    st.info = Object.assign(st.info, await invoke("set_post", { auto: e.target.checked }));
    if (e.target.checked && !postDir()) await pickPostDir();
    renderLive();
  };
  $("btnPost").onclick = doPost;
  drop.onkeydown = (e) => { if (e.key === "Enter" || e.key === " ") drop.click(); };
  T.webview.getCurrentWebview().onDragDropEvent((e) => {
    const t = e.payload.type;
    if (t === "over" || t === "enter") drop.classList.add("over");
    else drop.classList.remove("over");
    // Everything dropped at once (folders and photos) goes into one session.
    if (t === "drop" && e.payload.paths?.length) addOrNew(e.payload.paths);
  });

  $("btnCard").onclick = () => { $("cardDlg").hidden = false; };
  $("btnStarCopy").onclick = () => { $("starDlg").hidden = false; };
  $("starCancel").onclick = () => { $("starDlg").hidden = true; };
  $("starGo").onclick = () => {
    const src = $("starSrc").value, dest = $("starDst").value;
    if (!src || !dest) return toast("Chọn nơi lấy ảnh và thư mục đích trước đã.");
    $("starDlg").hidden = true;
    copyStarred(src, dest, +$("starDlgMin").value, $("starThen").checked);
  };
  $("cardCancel").onclick = () => { $("cardDlg").hidden = true; };
  for (const b of document.querySelectorAll("[data-pick]")) {
    b.onclick = async () => {
      const p = await pickFolder(b.previousElementSibling.parentElement.parentElement.firstChild.textContent.trim());
      if (p) $(b.dataset.pick).value = p;
    };
  }
  $("cardGo").onclick = async () => {
    const card = $("cardSrc").value, dest = $("cardDst").value, backup = $("cardBak").value || null;
    if (!card || !dest) return toast("Chọn thẻ nhớ và thư mục đích trước đã.");
    $("cardDlg").hidden = true;
    busy(true, "Đang chép thẻ…");
    try {
      const r = await invoke("copy_card", { card, dest, backup });
      busy(false);
      const gb = (r.bytes / 1e9).toFixed(2);
      toast(`Đã chép ${r.copied} file (${gb} GB), bỏ qua ${r.skipped_same} file đã có` + (r.errors.length ? `, <b>${r.errors.length} lỗi</b>: ${esc(r.errors[0])}` : ""), 9000);
      if (!r.errors.length && $("cardThen").checked) openFolder(dest);
    } catch (e) {
      busy(false);
      toast(esc(e));
    }
  };
}

/** Copy the photos starred on the camera, straight from the card or a folder (no AI needed). */
async function copyStarred(source, dest, min, thenCull, id = null) {
  busy(true, "Đang đọc số sao trên ảnh…");
  try {
    const r = await invoke("copy_starred", { id, source, dest, minStars: min });
    busy(false);
    if (!r.starred) return toast(`Không thấy ảnh nào gắn ${min > 1 ? `từ ${min}★` : "sao"} trong ${r.photos} ảnh.`, 8000);
    toast(
      `Đã chép ${r.starred} ảnh gắn sao (${r.files} file, ${(r.bytes / 1e9).toFixed(2)} GB) vào <a id="openStar">${esc(r.out_dir)}</a>` +
        (r.skipped_same ? `, bỏ qua ${r.skipped_same} file đã có` : "") +
        (r.errors.length ? `, <b>${r.errors.length} lỗi</b>: ${esc(r.errors[0])}` : "") + ".",
      15000
    );
    const a = document.getElementById("openStar");
    if (a) a.onclick = () => T.opener.openPath(r.out_dir);
    if (thenCull && !r.errors.length) openFolder(r.out_dir);
  } catch (e) {
    busy(false);
    toast(esc(e));
  }
}

// ---------------------------------------------------------------- results

function applyVerdicts(v) {
  if (v.profile) renderProfile(v.profile);
  st.verdicts = v.verdicts;
  st.summary = v.summary;
  if (st.session) { st.session.verdicts = v.verdicts; st.session.summary = v.summary; }
  const m = meta();
  if (m) { m.summary = v.summary; renderTabs(); }
  renderSummary();
  renderGrid();
  if (st.cur >= 0) renderDetail();
}

function renderSummary() {
  const s = st.summary, t = st.session.timing || { seconds: 0, per_photo_ms: 0, from_cache: 0 };
  // Every chosen photo (ticked) goes out: say how many on the button.
  for (const b of ["btnExport", "btnExportSide"]) $(b).textContent = s.selected ? `Xuất ${s.selected} ảnh chọn` : "Xuất ảnh chọn";
  const secs = t.seconds < 60 ? `${t.seconds.toFixed(1)} giây` : `${(t.seconds / 60).toFixed(1)} phút`;
  $("summary").innerHTML = `
    <div class="stat pick"><b>${s.selected}</b><span>đã chọn</span></div>
    <div class="stat"><b>${s.review}</b><span>${aiOff() ? "chưa chọn" : "cần xem lại"}</span></div>
    <div class="stat"><b>${s.rejected}</b><span>bị loại</span></div>
    <div class="stat"><b>${s.total}</b><span>ảnh${s.moments > 1 ? ` · ${s.moments} khoảnh khắc` : ""}</span></div>
    <p class="meta"><span title="${esc(sourcesTip(st.session.meta))}">${esc(sourcesLine(st.session.meta))}</span> · phân tích trong ${secs} (${Math.round(t.per_photo_ms)} ms/ảnh${t.from_cache ? `, ${t.from_cache} ảnh lấy lại từ lần trước` : ""})
      <span class="addsrc">Thêm vào phiên: <button class="btn sm" id="btnAddDirs" title="Thêm thư mục ảnh khác (máy 2, máy 3…) để lọc chung trong phiên này">+ Thư mục…</button>
      <button class="btn sm" id="btnAddPhotos" title="Thêm vài ảnh lẻ vào phiên này" ${T.web ? "hidden" : ""}>+ Ảnh lẻ…</button></span></p>`;
  const addTo = async (paths) => { if (paths.length && meta()) openSources(paths, st.sid, true); };
  $("btnAddDirs").onclick = async () => addTo(await pickFolders("Thêm thư mục vào phiên này (giữ Ctrl để chọn nhiều)"));
  $("btnAddPhotos").onclick = async () => addTo(await pickPhotos("Thêm ảnh lẻ vào phiên này (giữ Ctrl hoặc Shift để chọn nhiều)"));
  const sel = $("reasonSel");
  const cur = sel.value;
  sel.innerHTML = `<option value="">Mọi lý do</option>` + s.by_reason.map(([r, n]) => `<option value="${esc(r)}">${esc(r)} (${n})</option>`).join("");
  sel.value = cur;
  const sug = (st.session.suggestions || []).filter((x) => x.on && !st.prefs.settings.options[x.key] && x.key !== "report");
  $("suggest").hidden = !sug.length;
  $("suggest").innerHTML = `<b>AI gợi ý cho thư mục này</b> (bật ở mục Tuỳ chọn bên trái):<ul>${sug
    .map((x) => `<li>${esc(st.info.catalog.find((f) => f.key === x.key)?.title || x.key)}: ${esc(x.reason)}</li>`)
    .join("")}</ul>`;
}

/** Where a session's photos come from, in one line: «D:/Show/Cam1 + 1 thư mục, 3 ảnh lẻ». */
function sourcesLine(m) {
  const list = m.sources && m.sources.length ? m.sources : [];
  const dirs = list.filter((x) => !x.photo), photos = list.filter((x) => x.photo);
  const lost = list.filter((x) => x.missing).length;
  const head = dirs.length ? dirs[0].path : photos.length === 1 ? photos[0].path : m.source || "";
  const more = [dirs.length > 1 ? `${dirs.length - 1} thư mục` : "", photos.length && (dirs.length || photos.length > 1) ? `${photos.length} ảnh lẻ` : ""].filter(Boolean).join(", ");
  return head + (more ? (dirs.length ? " + " : " · ") + more : "") + (lost ? ` (không thấy ${lost} mục)` : "");
}

function topWhy(p, v) {
  if (p.error) return p.error;
  if (v.decision.kind === "rejected") return v.notes.find((n) => !n.startsWith("Điểm bị giới hạn")) || REASONS[v.decision.reason];
  if (v.fixes.length) return "Sửa: " + v.fixes[0];
  if (v.decision.kind === "review" && aiOff() && !v.overridden) return v.ai_decision.kind === "selected" ? "AI gợi ý: chọn" : v.ai_decision.kind === "rejected" ? "AI gợi ý: loại · " + (REASONS[v.ai_decision.reason] || "") : "AI gợi ý: xem lại";
  if (v.decision.kind === "review") return v.notes[0] || "Gần ngưỡng chọn";
  return v.notes[0] || (p.camera ? p.camera : "");
}

function computeView() {
  const P = st.session.photos;
  let idx = st.verdicts.map((v) => v.idx);
  if (st.tab === "stars") idx = idx.filter((i) => isStarred(P[i]));
  else if (st.tab === "moment") idx = idx.filter((i) => st.verdicts[i].maybe_moment);
  else if (st.tab !== "all") idx = idx.filter((i) => st.verdicts[i].decision.kind === st.tab);
  if (st.reason) idx = idx.filter((i) => decLabel(st.verdicts[i].decision).endsWith(st.reason));
  if (st.scene) idx = idx.filter((i) => st.verdicts[i].scene === st.scene);
  if (st.grade) { const g = GRADES.find((x) => x[0] === st.grade); idx = idx.filter((i) => g[2](st.verdicts[i].score)); }
  if (st.person != null) idx = idx.filter((i) => (st.verdicts[i].key_people || []).includes(st.person));
  if (st.sort === "score") idx.sort((a, b) => st.verdicts[b].score - st.verdicts[a].score);
  else if (st.sort === "name") idx.sort((a, b) => P[a].name.localeCompare(P[b].name));
  else idx.sort((a, b) => (st.verdicts[a].time ?? 1e12) - (st.verdicts[b].time ?? 1e12) || a - b);
  st.view = idx;
}

/** Starred on the camera with at least the chosen number of stars (or locked with protect). */
function isStarred(p) {
  return p.stars >= st.starMin || p.protected;
}

function renderStarBar() {
  const on = st.tab === "stars";
  $("starBar").hidden = !on;
  const P = (st.session && st.session.photos) || [];
  const n = P.filter((p) => p.stars > 0 || p.protected).length;
  const t = [...$("tabs").children].find((b) => b.dataset.t === "stars");
  if (t) t.textContent = n ? `★ Gắn sao (${n})` : "★ Gắn sao";
  if (!on) return;
  for (const b of $("starMin").children) b.setAttribute("aria-pressed", String(+b.dataset.n === st.starMin));
  const k = P.filter(isStarred).length;
  $("starInfo").textContent = n ? `${k} ảnh ${st.starMin > 1 ? `từ ${st.starMin}★` : "có sao"} trên máy ảnh` : "Thư mục này chưa có ảnh nào gắn sao trên máy ảnh";
  $("btnStarLearn").disabled = !k;
  $("btnStarExport").disabled = !k;
}

function renderGrid() {
  computeView();
  renderStarBar();
  renderSide();
  const P = st.session.photos;
  $("grid").innerHTML = st.view
    .map((i) => {
      const p = P[i], v = st.verdicts[i], k = decKind(v.decision);
      const g = gradeOf(v.score);
      const tip = `${g[1]} · ${sceneLabel(v.scene)}${(v.key_people || []).length ? " · " + v.key_people.map(personName).join(", ") : ""}`;
      const mk = markOf(i);
      return `<div class="card ${k}${st.sel.has(i) ? " ticked" : ""}" data-i="${i}" tabindex="0" title="${esc(tip)}"${mk && mk.label ? ` data-label="${esc(mk.label)}"` : ""}>
        <div class="th"><span class="tick" role="checkbox" aria-checked="${k === "selected"}" aria-label="Chọn ảnh này để xuất" title="${k === "selected" ? "Đã chọn, sẽ được xuất. Bấm để bỏ chọn" : "Bấm để chọn ảnh này (sẽ được xuất)"}"></span>${p.thumb ? `<img loading="lazy" src="${fileSrc(p.thumb)}" alt="">` : ""}
          <span class="sc ${cls(v.score)}">${v.score.toFixed(1)}</span>${v.overridden ? `<span class="man">sửa tay</span>` : ""}${mk && mk.stars ? `<span class="mystar" title="Sao bạn gắn trong app">${"★".repeat(mk.stars)}</span>` : ""}${p.stars > 0 ? `<span class="star">${"★".repeat(p.stars)}</span>` : p.protected ? `<span class="star" title="Khóa bảo vệ trên máy">🔒</span>` : ""}${p.crop ? CROP_BADGE : ""}${(v.key_people || []).length ? `<span class="kp" title="Có nhân vật quan trọng">♛</span>` : ""}</div>
        <div class="cap"><div class="nm">${esc(p.name)}${v.time != null ? " · " + fmtTime(v.time) : ""}</div><div class="why">${esc(topWhy(p, v))}</div></div>
      </div>`;
    })
    .join("") || `<p class="note">Không có ảnh nào trong mục này.</p>`;
  for (const c of $("grid").children) {
    if (c.dataset.i != null) c.onclick = (e) => cardClick(+c.dataset.i, e);
  }
  // Ticks only make sense for photos on screen.
  for (const i of [...st.sel]) if (!st.view.includes(i)) st.sel.delete(i);
  renderSel();
}

function cardClick(i, e) {
  if (e.shiftKey && st.anchor != null && st.view.includes(st.anchor)) {
    const a = st.view.indexOf(st.anchor), b = st.view.indexOf(i);
    for (const j of st.view.slice(Math.min(a, b), Math.max(a, b) + 1)) st.sel.add(j);
    window.getSelection()?.removeAllRanges();
  } else if (e.ctrlKey || e.metaKey) {
    if (st.sel.has(i)) st.sel.delete(i); else st.sel.add(i);
    st.anchor = i;
  } else if (e.target.closest(".tick")) {
    // The round tick is the choice itself: ticked = chosen = exported.
    st.anchor = i;
    toggleChosen(i);
    return;
  } else {
    openDetail(i);
    return;
  }
  renderSel();
}

/** Show the ticks without redrawing the grid. */
function renderSel() {
  for (const c of $("grid").children) {
    if (c.dataset.i == null) continue;
    const on = st.sel.has(+c.dataset.i);
    c.classList.toggle("ticked", on);
  }
  const n = st.sel.size, all = st.view.length;
  $("grid").classList.toggle("ticking", n > 0);
  $("selAll").checked = n > 0 && n === all;
  $("selAll").indeterminate = n > 0 && n < all;
  $("selBar").hidden = !n;
  $("selCount").textContent = `Đã tích ${n} ảnh`;
  // retouch.js loads after this file.
  $("btnPasteRt").hidden = !(typeof rtClip === "function" && rtClip());
  renderLive();
}

function tickAll(on) {
  st.sel = on ? new Set(st.view) : new Set();
  renderSel();
}

/** The tick on a photo: choose it, or take the choice back (to the AI's own call, or to
 *  «Cần xem lại» when the AI had picked it). */
async function toggleChosen(i) {
  const v = st.verdicts[i];
  if (!v) return;
  let decision = { kind: "selected" };
  if (v.decision.kind === "selected") decision = v.ai_decision.kind === "selected" ? { kind: "review" } : null;
  try {
    applyVerdicts(await invoke("set_decision", { id: st.sid, idx: i, decision }));
  } catch (e) {
    toast(esc(String(e)));
  }
}

/** Ticked photos not chosen yet when an export starts: ticking looks like choosing, so offer
 *  to choose them first. False when Sơn cancels. */
async function chooseTickedFirst(what) {
  const idxs = [...st.sel].filter((i) => st.verdicts[i] && st.verdicts[i].decision.kind !== "selected");
  if (!idxs.length) return true;
  const ok = await ask(`Bạn đang tích ${st.sel.size} ảnh nhưng ${idxs.length} ảnh trong đó chưa được chọn.\n\nChọn ${idxs.length === st.sel.size ? "tất cả ảnh đang tích" : "các ảnh đó"} rồi ${what}?`, { title: "Chọn ảnh đang tích", ok: `Chọn rồi ${what}`, cancel: "Không" });
  if (!ok) return true;
  await bulkDecide("selected");
  return true;
}

/** Sơn's choice for every ticked photo at once. */
async function bulkDecide(kind) {
  const idxs = [...st.sel];
  if (!idxs.length) return;
  // A rejected photo keeps the AI's reason when it had one (export sorts by reason).
  const groups = new Map();
  for (const i of idxs) {
    let d = null;
    if (kind === "selected" || kind === "review") d = { kind };
    else if (kind === "rejected") {
      const ai = st.verdicts[i].ai_decision;
      d = { kind: "rejected", reason: ai.kind === "rejected" ? ai.reason : "low-score" };
    }
    const key = JSON.stringify(d);
    if (!groups.has(key)) groups.set(key, { d, idxs: [] });
    groups.get(key).idxs.push(i);
  }
  busy(true, `Đang cập nhật ${idxs.length} ảnh…`);
  try {
    let r;
    for (const g of groups.values()) r = await invoke("set_decisions", { id: st.sid, idxs: g.idxs, decision: g.d });
    st.sel = new Set();
    applyVerdicts(r);
    const what = { selected: "chọn", review: "đưa vào «Cần xem lại»", rejected: "loại", ai: "trả về quyết định của AI cho" }[kind || "ai"];
    toast(`Đã ${what} ${idxs.length} ảnh.${kind && kind !== "review" ? " AI học luôn từ lựa chọn này." : ""}`, 4000);
  } catch (e) {
    toast(esc(String(e)));
  } finally {
    busy(false);
  }
}

/** Right-hand panel: quick filters with counts, grades, kinds of photo, key people. */
function renderSide() {
  if (!st.session) return;
  const V = st.verdicts, P = st.session.photos;
  const count = (f) => V.filter(f).length;
  const row = (attrs, label, n, on, title = "") => `<button class="frow${on ? " on" : ""}" ${attrs}${title ? ` title="${esc(title)}"` : ""}><span>${label}</span><b>${n}</b></button>`;
  const quick = [
    ["all", "Tất cả", V.length],
    ["selected", "Đã chọn", count((v) => v.decision.kind === "selected")],
    ["review", aiOff() ? "Chưa chọn" : "Cần xem lại", count((v) => v.decision.kind === "review")],
    ["rejected", "Bị loại", count((v) => v.decision.kind === "rejected")],
    ["stars", "★ Gắn sao", P.filter((p) => p.stars > 0 || p.protected).length],
    ["moment", "Có thể là khoảnh khắc", count((v) => v.maybe_moment)],
  ];
  $("fQuick").innerHTML = quick.map(([t, l, n]) => row(`data-tab="${t}"`, `<i class="dot ${t}"></i>${l}`, n, st.tab === t)).join("");
  $("fGrade").innerHTML = GRADES.map(([k, l, f, hint]) => row(`data-grade="${k}"`, l, count((v) => f(v.score)), st.grade === k, hint)).join("");
  const scenes = SCENES.map(([k, l, hint]) => [k, l, hint, count((v) => v.scene === k)]).filter((x) => x[3] || st.scene === x[0]);
  $("fScene").innerHTML = scenes.length
    ? scenes.map(([k, l, hint, n]) => row(`data-scene="${k}"`, `${l} <small>${count((v) => v.scene === k && v.decision.kind === "selected")} chọn</small>`, n, st.scene === k, hint)).join("")
    : `<p class="note">Mở lại thư mục để AI phân loại ảnh.</p>`;
  const people = st.people.map((p) => [p, count((v) => (v.key_people || []).includes(p.id))]);
  $("fPeople").innerHTML = people.length
    ? people.map(([p, n]) => `<button class="kface${st.person === p.id ? " on" : ""}" data-person="${p.id}" title="${esc(p.name)}: ${n} ảnh. Chuột phải để đổi tên hoặc bỏ">
        <canvas class="fc" data-face="${p.id}" width="160" height="160"></canvas><span class="nm">${esc(p.name)}</span><b>${n}</b></button>`).join("")
    : `<p class="note">Mở ảnh, bấm <b>♛ Nhân vật quan trọng</b> cạnh khuôn mặt. App tự tìm người đó trong mọi ảnh và không loại ảnh của họ vì lỗi nhẹ.</p>`;
  drawKeyFaces();
  const reasons = (st.summary.by_reason || []);
  $("fReasonBox").hidden = !reasons.length;
  $("fReason").innerHTML = reasons.map(([r, n]) => row(`data-reason="${esc(r)}"`, esc(r), n, st.reason === r)).join("");
  // Active filters, so a filtered grid is never a mystery.
  const act = [];
  if (st.grade) act.push(["grade", GRADES.find((g) => g[0] === st.grade)[1]]);
  if (st.scene) act.push(["scene", sceneLabel(st.scene)]);
  if (st.person != null) act.push(["person", personName(st.person)]);
  if (st.reason) act.push(["reason", st.reason]);
  $("filterBar").hidden = !act.length;
  $("filterBar").innerHTML = act.length ? `<span class="note">Đang lọc (${st.view.length} ảnh):</span>` + act.map(([k, l]) => `<button class="chip" data-clear="${k}">${esc(l)} ✕</button>`).join("") + `<button class="btn sm" data-clear="all">Bỏ lọc</button>` : "";
}

/** Draw each key person's face, cut from the photo where it was marked. */
function drawKeyFaces() {
  for (const c of $("fPeople").querySelectorAll("canvas[data-face]")) {
    const p = st.people.find((x) => x.id === +c.dataset.face);
    if (!p || !p.thumb) continue;
    const img = new Image();
    img.onload = () => {
      const [x, y, w, h] = p.bbox, W = img.naturalWidth, H = img.naturalHeight;
      const side = Math.min(Math.max(w * W, h * H) * 1.6, W, H), cx = (x + w / 2) * W, cy = (y + h / 2) * H;
      const sx = clamp(cx - side / 2, 0, W - side), sy = clamp(cy - side / 2, 0, H - side);
      c.getContext("2d").drawImage(img, sx, sy, side, side, 0, 0, c.width, c.height);
    };
    img.src = fileSrc(p.thumb);
  }
}

function setTab(t) {
  st.tab = t;
  for (const x of $("tabs").children) x.setAttribute("aria-pressed", String(x.dataset.t === t));
}

function wireSide() {
  $("side").onclick = (e) => {
    const b = e.target.closest("button");
    if (!b) return;
    if (b.dataset.tab) setTab(b.dataset.tab);
    else if (b.dataset.grade) st.grade = st.grade === b.dataset.grade ? "" : b.dataset.grade;
    else if (b.dataset.scene) st.scene = st.scene === b.dataset.scene ? "" : b.dataset.scene;
    else if (b.dataset.person != null) { const id = +b.dataset.person; st.person = st.person === id ? null : id; }
    else if (b.dataset.reason != null) { st.reason = st.reason === b.dataset.reason ? "" : b.dataset.reason; $("reasonSel").value = st.reason; if (st.reason) setTab("all"); }
    else return;
    renderGrid();
  };
  $("fPeople").oncontextmenu = async (e) => {
    const b = e.target.closest("button[data-person]");
    if (!b) return;
    e.preventDefault();
    editKeyPerson(+b.dataset.person);
  };
  $("filterBar").onclick = (e) => {
    const k = e.target.closest("button")?.dataset.clear;
    if (!k) return;
    if (k === "grade" || k === "all") st.grade = "";
    if (k === "scene" || k === "all") st.scene = "";
    if (k === "person" || k === "all") st.person = null;
    if (k === "reason" || k === "all") { st.reason = ""; $("reasonSel").value = ""; }
    renderGrid();
  };
  $("btnExportSide").onclick = () => $("btnExport").click();
  let size = 190;
  try { size = +localStorage.getItem("thumbSize") || 190; } catch {}
  const apply = (v) => document.documentElement.style.setProperty("--thumb", v + "px");
  $("thumbSize").value = size;
  apply(size);
  $("thumbSize").oninput = () => { apply($("thumbSize").value); try { localStorage.setItem("thumbSize", $("thumbSize").value); } catch {} };
}

async function loadKeyPeople() {
  try { st.people = (await invoke("key_people")).people || []; } catch { st.people = []; }
}

async function editKeyPerson(id) {
  const p = st.people.find((x) => x.id === id);
  if (!p) return;
  const name = await ask(`Đổi tên nhân vật, hoặc xoá tên rồi bấm «Bỏ đánh dấu» để không coi là nhân vật quan trọng nữa.`, { value: p.name, title: "Nhân vật quan trọng", ok: "Lưu tên", cancel: "Huỷ" });
  if (name == null) return;
  try {
    const r = name.trim() ? await invoke("rename_key_person", { person: id, name: name.trim() }) : await invoke("remove_key_person", { person: id });
    keyChanged(r, name.trim() ? `Đã đổi tên thành «${esc(name.trim())}».` : `Đã bỏ đánh dấu «${esc(p.name)}».`);
    if (!name.trim() && st.person === id) st.person = null;
  } catch (e) {
    toast(esc(String(e)));
  }
}

/** After the key people list changed: every session was judged again. */
async function keyChanged(r, what) {
  st.people = r.people || [];
  if (r.photo && st.session) st.session.photos[r.photo.idx] = r.photo;
  const v = await invoke("get_session", { id: st.sid }).catch(() => null);
  for (const k of Object.keys(st.views)) if (+k !== st.sid) delete st.views[k];
  if (v && st.session) {
    st.session.photos = v.photos;
    st.views[st.sid] = v;
    applyVerdicts({ verdicts: v.verdicts, summary: v.summary });
  } else renderGrid();
  if (what) toast(what, 4500);
}

async function markKeyPerson(i, face) {
  const f = st.session.photos[i].faces[face];
  if (f.person != null) return editKeyPerson(f.person);
  const choices = st.people.map((p) => p.name).join(", ");
  const name = await ask(`Đặt tên cho người này (không bắt buộc), ví dụ «Thầy Hiệu trưởng». App chỉ nhận ra người bạn đánh dấu, không tự đoán là ai.${choices ? `\n\nĐã có: ${choices}. Gõ đúng tên đó để thêm ảnh mặt cho người ấy.` : ""}`, { value: "", title: "Nhân vật quan trọng", ok: "Đánh dấu" });
  if (name == null) return;
  const same = st.people.find((p) => p.name.toLowerCase() === name.trim().toLowerCase());
  try {
    const r = await invoke("add_key_person", { id: st.sid, idx: i, face, name: name.trim(), person: same ? same.id : null });
    if (!st.prefs.settings.options.key_people) { st.prefs.settings.options.key_people = true; savePrefs(); renderOptions(); }
    const n = r.verdicts.filter((v) => (v.key_people || []).includes(r.person)).length;
    const nm = (r.people.find((p) => p.id === r.person) || {}).name || "nhân vật";
    keyChanged(r, `Đã đánh dấu «${esc(nm)}»: tìm thấy trong ${n} ảnh của thư mục này. Ảnh của họ không bị loại vì lỗi nhẹ, mỗi khoảnh khắc giữ ảnh đẹp nhất của họ.`);
  } catch (e) {
    toast(esc(String(e)));
  }
}

function wireResults() {
  wireSide();
  $("selAll").onchange = () => tickAll($("selAll").checked);
  $("selBar").onclick = (e) => {
    const k = e.target.closest("button")?.dataset.bulk;
    if (!k) return;
    if (k === "clear") tickAll(false);
    else bulkDecide(k === "ai" ? null : k);
  };
  // Grid keys: Ctrl+A ticks every photo on screen (not the page text), P/X/U act on the ticked ones.
  document.addEventListener("keydown", (e) => {
    if (!$("detail").hidden || !$("compare").hidden || !$("groupRev").hidden || $("results").hidden || e.target.matches("input,select,textarea") || document.querySelector(".modal:not([hidden]), .busy:not([hidden])")) return;
    if (!$("chat").hidden && $("chat").contains(e.target)) return;
    const k = e.key.toLowerCase();
    if ((e.ctrlKey || e.metaKey) && k === "a") { e.preventDefault(); tickAll(true); return; }
    // Ctrl+V: the retouch settings copied in «Chỉnh ảnh» on the ticked photos.
    if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && (e.code === "KeyV" || k === "v") && typeof rtClip === "function" && rtClip()) { e.preventDefault(); rtPasteSel(); return; }
    if (!st.sel.size || e.ctrlKey || e.metaKey || e.altKey) return;
    if (k === "escape") tickAll(false);
    else if (k === "p") bulkDecide("selected");
    else if (k === "x") bulkDecide("rejected");
    else if (k === "u") bulkDecide(null);
    else if (k === "c") openCompare([...st.sel]);
    else if (markKey(e, [...st.sel], false)) { /* stars / label */ }
    else return;
    e.preventDefault();
  });
  for (const b of $("tabs").children) {
    b.setAttribute("aria-pressed", String(b.dataset.t === st.tab));
    b.onclick = () => {
      st.tab = b.dataset.t;
      for (const x of $("tabs").children) x.setAttribute("aria-pressed", String(x === b));
      renderGrid();
    };
  }
  $("reasonSel").onchange = () => { st.reason = $("reasonSel").value; if (st.reason) { st.tab = "all"; for (const x of $("tabs").children) x.setAttribute("aria-pressed", String(x.dataset.t === "all")); } renderGrid(); };
  $("sortSel").onchange = () => { st.sort = $("sortSel").value; renderGrid(); };
  for (const b of $("starMin").children) b.onclick = () => { st.starMin = +b.dataset.n; renderGrid(); };
  $("btnStarExport").onclick = async () => {
    const m = meta();
    if (!m || !m.source) return;
    const dest = await T.dialog.open({ directory: true, multiple: false, title: "Chọn thư mục để chép ảnh gắn sao" });
    if (dest) copyStarred(m.source, dest, st.starMin, false, m.id);
  };
  $("btnStarLearn").onclick = async () => {
    const k = st.session.photos.filter(isStarred).length, all = st.session.photos.length;
    if (!(await ask(`AI sẽ học: ${k} ảnh gắn sao là ảnh bạn chọn, ${all - k} ảnh còn lại là ảnh bạn bỏ.\n\nChỉ nên dùng khi bạn đã gắn sao đủ cho cả show.`, { title: "Dạy AI theo ảnh gắn sao", ok: "Dạy AI" }))) return;
    try {
      const r = await invoke("learn_stars", { id: st.sid, minStars: st.starMin });
      renderProfile(r.profile);
      toast(`AI đã học ${r.kept} ảnh bạn gắn sao (giữ) và ${r.dropped} ảnh không sao (bỏ), áp dụng ngay cho loại sự kiện «${esc(st.prefs.profile)}».`, 9000);
      const v = await invoke("get_session", { id: st.sid }).catch(() => null);
      if (v) { st.views[st.sid] = v; st.session = null; renderMain(); }
    } catch (e) {
      toast(esc(e));
    }
  };
  $("btnExport").onclick = doExportShow;
  $("btnLearnShow").onclick = doLearnShow;
  $("btnLearnPair").onclick = doLearnPair;
  $("btnSelfTune").onclick = doSelfTune;
  $("btnLearnPublished").onclick = doLearnPublished;
  $("btnConvertFolder").onclick = doConvertFolder;
  $("btnConvertTop").onclick = doConvertFolder;
  $("btnExportOther").onclick = doExport;
  $("optStars").onchange = () => {
    const v = $("optStars").value;
    st.prefs.settings.options.stars = v;
    renderAiSwitch();
    savePrefs();
    const n = st.session.photos.filter((p) => p.stars > 0 || p.protected).length;
    toast(v === "pick" ? `Lấy đúng ${n} ảnh bạn gắn sao trên máy ảnh, các ảnh khác vào «Bị loại».`
      : v === "filter" ? `Chỉ giữ ${n} ảnh có sao, AI lọc tiếp trong số đó (mắt nhắm, mờ, trùng…).`
      : "Không dùng sao trên máy ảnh nữa.", 7000);
  };
  $("optAiPick").onchange = () => {
    st.prefs.settings.options.ai_pick = $("optAiPick").checked;
    renderAiSwitch();
    savePrefs();
    toast($("optAiPick").checked ? "AI tự chọn lại ảnh. Ảnh bạn đã chọn tay giữ nguyên." : "AI vẫn chấm điểm từng ảnh nhưng không chọn sẵn. Bạn tự chọn bằng phím P (chọn) và X (loại).", 7000);
  };
}

/** One click (Sơn's flow): archive into «<source>_anh chon» inside the show, then copy to his Google Drive folder. */
async function doExportShow() {
  const id = st.sid, m = meta(id);
  if (!m || m.phase !== "ready") return;
  await chooseTickedFirst("xuất");
  if (!(await safetyCheck())) return;
  if (!st.summary.selected) return toast("Chưa có ảnh nào được chọn. Tích ảnh rồi bấm «Chọn» (phím P), hoặc bật «AI tự chọn».");
  let skipDrive = false;
  try { skipDrive = localStorage.getItem("noDrive") === "1"; } catch (e) { /* storage off */ }
  if (!st.info.drive_dir && !skipDrive) {
    const ok = await ask("Chọn thư mục trên Google Drive để gửi ảnh cho khách. App sẽ nhớ thư mục này, lần sau xuất thẳng không hỏi lại.\n\nBấm «Chỉ lưu trong máy» nếu không dùng Drive: app nhớ và không hỏi lại (đổi ý thì chọn Drive ở mục «Khi xuất»).", { title: "Thư mục Google Drive", ok: "Chọn thư mục Drive", cancel: "Chỉ lưu trong máy" });
    if (ok) await pickDriveDir();
    else try { localStorage.setItem("noDrive", "1"); } catch (e) { /* storage off */ }
  }
  m.phase = "exporting";
  st.progress[id] = { done: 0, total: 0, stage: "Đang lưu ảnh chọn vào thư mục gốc" };
  renderTabs();
  renderMain();
  try {
    const r = await invoke("export_show", { id });
    m.phase = "ready";
    renderProfile(r.profile);
    const rep = r.report;
    let msg = `Đã lưu ${rep.copied + rep.moved + rep.skipped_same + (rep.converted || 0)} file vào <a id="openArc">${esc(rep.out_dir)}</a>` + (rep.cropped ? `, ${rep.cropped} ảnh đã crop` : "") + (rep.errors.length ? `, <b>${rep.errors.length} lỗi</b>: ${esc(rep.errors[0])}` : "") + "." + cropNotes(rep);
    if (r.drive) {
      msg += `<br>Đã chép lên Google Drive, app Drive đang tải lên. `;
      msg += r.drive.link
        ? `Link: <a id="copyLink">${esc(r.drive.link)}</a> (đã chép, dán gửi khách được ngay).`
        : `<a id="openDrive">Mở thư mục trên máy</a>, chuột phải vào thư mục → Google Drive → «Sao chép đường liên kết» để gửi khách.`;
    } else if (r.drive_error) {
      msg += `<br><b>Chưa lên Drive:</b> ${esc(r.drive_error)}`;
    }
    toast(msg, 30000);
    const arc = document.getElementById("openArc");
    if (arc) arc.onclick = () => T.opener.openPath(rep.out_dir);
    if (r.drive && r.drive.link) {
      try { await navigator.clipboard.writeText(r.drive.link); } catch (e) { /* clipboard blocked: the link is shown */ }
      const a = document.getElementById("copyLink");
      if (a) a.onclick = () => navigator.clipboard.writeText(r.drive.link).then(() => toast("Đã chép link."), () => {});
    }
    const od = document.getElementById("openDrive");
    if (od && r.drive) od.onclick = () => T.opener.openPath(r.drive.dir.replace(/[\\/][^\\/]+[\\/]?$/, ""));
  } catch (e) {
    m.phase = "ready";
    toast(esc(e));
  }
  st.metas = await invoke("list_sessions");
  renderTabs();
  renderMain();
}

async function pickDriveDir() {
  const def = st.info.drive_dir || (st.info.drive_roots || [])[0];
  const d = await T.dialog.open({ directory: true, multiple: false, title: "Chọn thư mục trên Google Drive để gửi ảnh cho khách", defaultPath: def || undefined });
  if (!d) return false;
  try {
    st.info = Object.assign(st.info, await invoke("set_drive_dir", { path: d }));
    renderDrive(); renderPostBox();
    return true;
  } catch (e) {
    toast(esc(e));
    return false;
  }
}

function renderDrive() {
  const d = st.info.drive_dir;
  $("driveBox").innerHTML = d
    ? `<span>Xuất xong chép lên Google Drive:</span><span class="path">${esc(d)}</span>
       <span class="row"><button class="btn sm" id="driveChange">Đổi thư mục Drive</button><button class="btn sm" id="driveOff">Thôi chép lên Drive</button></span>`
    : `<span>Xuất ảnh chỉ lưu trong máy. Muốn chép thêm lên Google Drive để gửi khách thì chọn thư mục:</span>
       <span class="row"><button class="btn sm" id="driveChange">Chọn thư mục Drive…</button></span>`;
  $("driveChange").onclick = pickDriveDir;
  const off = document.getElementById("driveOff");
  if (off) off.onclick = async () => {
    try { localStorage.setItem("noDrive", "1"); } catch (e) { /* storage off */ }
    st.info = Object.assign(st.info, await invoke("set_drive_dir", { path: null }));
    renderDrive(); renderPostBox();
  };
}

function renderSync() {
  const d = st.info.sync_dir;
  $("syncBox").innerHTML = d
    ? `<span>Dùng chung điều AI đã học với máy khác qua:</span><span class="path">${esc(d)}</span>
       <span class="row"><button class="btn sm" id="syncChange">Đổi thư mục</button><button class="btn sm" id="syncOff">Thôi dùng chung</button></span>`
    : `<span>Làm trên cả máy Win và Mac? Chọn cùng một thư mục trên Google Drive ở mỗi máy để hai máy học chung.</span>
       <span class="row"><button class="btn sm" id="syncChange">Chọn thư mục học chung…</button></span>`;
  $("syncChange").onclick = async () => {
    const def = st.info.sync_dir || (st.info.drive_roots || [])[0];
    const dir = await T.dialog.open({ directory: true, multiple: false, title: "Thư mục trên Google Drive để các máy học chung (chọn cùng thư mục trên mọi máy)", defaultPath: def || undefined });
    if (!dir) return;
    try {
      st.info = Object.assign(st.info, await invoke("set_sync_dir", { path: dir }));
      renderSync();
      renderProfile(await invoke("profile_info", { name: st.prefs.profile }));
      toast("Đã bật học chung. Máy kia chọn cùng thư mục này là hai máy dùng chung điều AI đã học.", 9000);
    } catch (e) {
      toast(esc(e));
    }
  };
  const off = document.getElementById("syncOff");
  if (off) off.onclick = async () => { st.info = Object.assign(st.info, await invoke("set_sync_dir", { path: null })); renderSync(); };
}

const FORMAT_NAMES = { keep: "giữ nguyên", jpeg: "JPG", png: "PNG", tiff: "TIFF", webp: "WebP" };

/** Ask for a folder and change every picture in it to the export format (JPG when «giữ nguyên»). */
async function doConvertFolder() {
  const dir = await T.dialog.open({ directory: true, multiple: false, title: "Chọn thư mục ảnh cần chuyển định dạng" });
  if (!dir) return;
  const format = (st.prefs.export.format && st.prefs.export.format !== "keep") ? st.prefs.export.format : "jpeg";
  const quality = +(st.prefs.export.quality || 92);
  const name = FORMAT_NAMES[format];
  const out = dir.replace(/[\\/]+$/, "") + "_" + (format === "jpeg" ? "JPG" : format === "tiff" ? "TIF" : name.toUpperCase());
  const ok = await ask(`Chuyển mọi ảnh trong thư mục (cả thư mục con) sang ${name}${format === "jpeg" ? `, chất lượng ${quality}` : ""}, lưu vào:\n${out}\n\nĐọc được ảnh điện thoại HEIC/HEIF, RAW, PNG, TIFF, WebP, BMP, GIF. Ảnh gốc giữ nguyên. Ảnh đã là ${name} thì chép nguyên.`, { title: "Chuyển định dạng ảnh", ok: "Chuyển" });
  if (!ok) return;
  busy(true, `Đang chuyển ảnh sang ${name}…`);
  try {
    const r = await invoke("convert_folder", { path: dir, format, quality });
    busy(false);
    toast(
      `Đã chuyển ${r.converted} ảnh sang ${name}` + (r.copied ? `, ${r.copied} ảnh vốn đã là ${name} nên chép nguyên` : "") +
        (r.skipped ? `, bỏ qua ${r.skipped} file không phải ảnh` : "") +
        (r.errors.length ? `, <b>${r.errors.length} lỗi</b>: ${esc(r.errors[0])}` : "") +
        ` · <a id="openConv">Mở thư mục</a>`,
      15000
    );
    const a = document.getElementById("openConv");
    if (a) a.onclick = () => T.opener.openPath(r.out_dir);
  } catch (e) {
    busy(false);
    toast(esc(e));
  }
}

/** Ask where the published photos are: a website (with how many years back) or a folder. */
function askPublished() {
  return new Promise((resolve) => {
    const wrap = document.createElement("div");
    wrap.className = "modal ask";
    wrap.innerHTML = `<form class="box">
      <h3>Học từ ảnh đã đăng</h3>
      <p class="asktext">Ảnh khách đã đăng là ảnh đẹp đạt chuẩn. AI học phong cách của chúng (ảnh kiểu này được chọn), và người xuất hiện trong nhiều ảnh (lãnh đạo, khách mời) thành nhân vật quan trọng. Chỉ dùng trên máy này.</p>
      <label class="field">Trang web<input id="pubUrl" placeholder="https://www.hanu.vn" value="${esc(localStorage.getItem("pubUrl") || "")}"></label>
      <label class="field">Lấy bài đăng trong
        <select id="pubYears"><option value="1">1 năm gần đây</option><option value="2" selected>2 năm gần đây</option><option value="3">3 năm gần đây</option></select>
      </label>
      <p class="asktext note">Facebook bắt đăng nhập nên app không tự lấy được: tải các album về một thư mục rồi bấm «Chọn thư mục ảnh đã đăng».</p>
      <p class="asktext err" id="pubErr" hidden>Nhập địa chỉ trang web.</p>
      <div class="row2 end"><button type="button" class="btn" data-no>Huỷ</button><button type="button" class="btn" data-dir>Chọn thư mục ảnh đã đăng…</button><button type="submit" class="btn primary">Lấy từ trang web</button></div>
    </form>`;
    const done = (v) => { wrap.remove(); document.removeEventListener("keydown", onKey, true); resolve(v); };
    const onKey = (e) => { if (e.key === "Escape") { e.stopPropagation(); done(null); } };
    wrap.querySelector("form").onsubmit = (e) => {
      e.preventDefault();
      const url = wrap.querySelector("#pubUrl").value.trim();
      if (!url) { wrap.querySelector("#pubErr").hidden = false; return; }
      try { localStorage.setItem("pubUrl", url); } catch (_) {}
      done({ url, years: +wrap.querySelector("#pubYears").value });
    };
    wrap.querySelector("[data-dir]").onclick = () => done({ dir: true });
    wrap.querySelector("[data-no]").onclick = () => done(null);
    wrap.onclick = (e) => { if (e.target === wrap) done(null); };
    document.addEventListener("keydown", onKey, true);
    document.body.append(wrap);
    wrap.querySelector("#pubUrl").focus();
  });
}

async function doLearnPublished() {
  const how = await askPublished();
  if (!how) return;
  let r;
  try {
    if (how.dir) {
      const dir = await T.dialog.open({ directory: true, multiple: false, title: "Chọn thư mục ảnh khách đã đăng (album Facebook đã tải về…)" });
      if (!dir) return;
      busy(true, "AI đang xem ảnh đã đăng…");
      r = await invoke("learn_published", { path: dir, name: st.prefs.profile });
    } else {
      busy(true, `Đang đọc trang ${how.url}…`);
      r = await invoke("learn_web", { url: how.url, years: how.years, name: st.prefs.profile });
    }
    busy(false);
  } catch (e) {
    busy(false);
    toast(esc(e), 20000);
    return;
  }
  renderProfile(r.profile);
  const c = r.crawl;
  const people = r.people_new || r.people_known
    ? ` Nhận ra ${r.people_new + r.people_known} người hay xuất hiện trong ảnh đăng` + (r.people_new ? `, thêm ${r.people_new} người vào danh sách nhân vật quan trọng (đổi tên được trong ảnh to)` : "") + "." + (st.prefs.settings.options.key_people ? "" : " Bật tuỳ chọn «Nhân vật chính» để không bao giờ bỏ ảnh tốt duy nhất của họ.")
    : "";
  toast(
    (c ? `Đã đọc ${c.pages} trang của ${esc(c.site)}, lấy ${c.saved + c.had} ảnh đã đăng (bỏ ${c.skipped} hình nhỏ, logo, banner). ` : "") +
      `AI đã học phong cách của ${r.photos} ảnh đã đăng: ảnh giống kiểu được đăng sẽ được cộng điểm.` + people + tunedNote(r.tuned),
    25000
  );
  await reloadAfterLearning();
}

/** What the AI found checking itself on the shows taught. */
function tunedNote(t) {
  if (!t) return " Dạy AI bằng «Học từ show cũ…» (thư mục có cả ảnh gốc và ảnh bạn chọn) để AI có bài tự kiểm tra và tự chỉnh.";
  const pct = (x) => Math.round(x * 100) + "%";
  const auto = st.prefs.settings.options.self_tune !== false;
  return ` AI tự kiểm tra trên ${t.shows.length} show đã dạy: khớp lựa chọn của bạn ${pct(t.before.f1)} → ${pct(t.after.f1)}.` +
    (t.changes.length ? (auto ? " Đã tự chỉnh: " : " Gợi ý chỉnh (đang tắt «AI tự chỉnh»): ") + esc(t.changes.join("; ")) + "." : " Cài đặt hiện tại đã khớp nhất.");
}

/** Reload the open session after the AI re-decided it (new settings, new knowledge). */
async function reloadAfterLearning() {
  for (const k of Object.keys(st.views)) delete st.views[k];
  if (!st.sid) return;
  const v = await invoke("get_session", { id: st.sid }).catch(() => null);
  if (v) st.views[st.sid] = v;
  st.session = null;
  renderMain();
}

async function doSelfTune() {
  busy(true, "AI đang tự kiểm tra trên các show bạn đã dạy…");
  try {
    const r = await invoke("self_tune", { name: st.prefs.profile });
    busy(false);
    renderProfile(r.profile);
    toast(r.tuned ? tunedNote(r.tuned).trim() + (r.tuned.lessons.length ? " Đúc kết: " + esc(r.tuned.lessons.join("; ")) + "." : "") : "Chưa có show nào để AI tự kiểm tra." + tunedNote(null), 20000);
    await reloadAfterLearning();
  } catch (e) {
    busy(false);
    toast(esc(e));
  }
}

/** What a lesson taught about choosing inside a burst. */
const seriesNote = (l) => (l.series ? ` Có ${l.series} loạt ảnh cùng cảnh bạn giữ tấm này, bỏ tấm kia: AI học bạn chọn tấm nào trong loạt.` : "");

async function doLearnShow() {
  const dir = await T.dialog.open({ directory: true, multiple: false, title: "Chọn thư mục một show cũ bạn đã lọc xong" });
  if (!dir) return;
  busy(true, "Đang xem ảnh show cũ…");
  try {
    const r = await invoke("learn_show", { path: dir, name: st.prefs.profile });
    busy(false);
    renderProfile(r.profile);
    const l = r.lesson;
    toast(
      l.only_picks
        ? `Không thấy ảnh gốc trong thư mục này, nên app coi cả ${l.kept} ảnh là ảnh bạn đã chọn và học theo. Học thêm show có cả ảnh gốc để AI biết bạn hay bỏ ảnh kiểu nào.`
        : `Đã học ${l.kept + l.dropped} ảnh của show: bạn chọn ${l.kept}, bỏ ${l.dropped}` + (l.pick_folders.length ? ` (ảnh chọn nằm ở ${l.pick_folders.map((f) => "«" + esc(f.split(/[\\/]/).pop()) + "»").join(", ")})` : "") + `.` + seriesNote(l) + tunedNote(r.tuned) + ` AI áp dụng ngay cho loại sự kiện «${esc(st.prefs.profile)}».`,
      20000
    );
    await reloadAfterLearning();
  } catch (e) {
    busy(false);
    toast(esc(e));
  }
}

/** Ask which open session holds the originals and which the picks. Resolves to [orig, picks] or null. */
function askPair(ready) {
  return new Promise((resolve) => {
    // Bigger session = originals, smaller = picks, as a first guess.
    const bySize = [...ready].sort((a, b) => (b.summary ? b.summary.total : 0) - (a.summary ? a.summary.total : 0));
    const opts = (sel) => ready.map((m) => `<option value="${m.id}" ${m.id === sel ? "selected" : ""}>${esc(m.name)} (${m.summary ? m.summary.total : 0} ảnh)</option>`).join("");
    const wrap = document.createElement("div");
    wrap.className = "modal ask";
    wrap.innerHTML = `<form class="box">
      <h3>Học từ 2 phiên đang mở</h3>
      <p class="asktext">AI so từng ảnh bằng hình và giờ chụp (đổi tên, chỉnh màu, xuất lại vẫn nhận ra) để biết bạn giữ ảnh gốc nào, bỏ ảnh nào, rồi học theo cho loại sự kiện «${esc(st.prefs.profile)}». Ảnh không bị thay đổi.</p>
      <label class="field">Phiên ảnh gốc (cả show)<select id="pairOrig">${opts(bySize[0].id)}</select></label>
      <label class="field">Phiên ảnh bạn đã chọn<select id="pairPick">${opts(bySize[bySize.length - 1].id)}</select></label>
      <p class="asktext err" id="pairErr" hidden>Chọn hai phiên khác nhau.</p>
      <div class="row2 end"><button type="button" class="btn" data-no>Huỷ</button><button type="submit" class="btn primary">Học</button></div>
    </form>`;
    const done = (v) => { wrap.remove(); document.removeEventListener("keydown", onKey, true); resolve(v); };
    const onKey = (e) => { if (e.key === "Escape") { e.stopPropagation(); done(null); } };
    wrap.querySelector("form").onsubmit = (e) => {
      e.preventDefault();
      const o = +wrap.querySelector("#pairOrig").value, p = +wrap.querySelector("#pairPick").value;
      if (o === p) { wrap.querySelector("#pairErr").hidden = false; return; }
      done([o, p]);
    };
    wrap.querySelector("[data-no]").onclick = () => done(null);
    wrap.onclick = (e) => { if (e.target === wrap) done(null); };
    document.addEventListener("keydown", onKey, true);
    document.body.append(wrap);
    wrap.querySelector("[type=submit]").focus();
  });
}

async function doLearnPair() {
  const opened = st.metas.filter((m) => m.source);
  const ready = opened.filter((m) => m.phase === "ready");
  if (ready.length < 2) {
    // Say what each open session is doing, so it's clear what to wait for.
    const state = (m) => m.phase === "ready" ? "đã xong" : m.phase === "failed" ? `lỗi: ${m.error || "không mở được"}` : m.phase === "exporting" ? "đang xuất ảnh" : `đang phân tích ${sessionLabel(m)}`;
    const now = opened.length ? " Hiện có: " + opened.map((m) => `«${esc(m.name)}» ${esc(state(m))}`).join("; ") + "." : "";
    toast(
      (opened.length < 2
        ? "Cần mở hai phiên: một phiên thư mục ảnh gốc của show và một phiên thư mục ảnh bạn đã chọn từ show đó (bấm «+ Phiên mới» để mở thêm)."
        : "Chờ cả hai phiên phân tích xong (tab hiện dạng số chọn/tổng) rồi bấm lại. Sau khi cài bản mới, app đọc lại từng phiên một nên cần chờ một lúc.") + now,
      12000
    );
    return;
  }
  const pair = await askPair(ready);
  if (!pair) return;
  busy(true, "Đang so ảnh đã chọn với ảnh gốc…");
  try {
    const r = await invoke("learn_pair", { id: pair[0], other: pair[1], name: st.prefs.profile });
    busy(false);
    renderProfile(r.profile);
    const l = r.lesson;
    toast(
      `Đã học ${l.kept + l.dropped} ảnh: bạn giữ ${l.kept}, bỏ ${l.dropped}.` +
        (l.unmatched ? ` Có ${l.unmatched} ảnh đã chọn không tìm thấy trong phiên gốc (có thể của show khác hoặc đã cắt khác nhiều).` : "") +
        seriesNote(l) +
        tunedNote(r.tuned) +
        ` Giờ AI chọn ${r.ai_selected} ảnh ở phiên gốc, trúng ${r.ai_agrees}/${l.kept} ảnh bạn đã chọn.`,
      20000
    );
    // Every open session of this event type was re-decided: drop cached views, reload this one.
    await reloadAfterLearning();
  } catch (e) {
    busy(false);
    toast(esc(e));
  }
}

async function doExport() {
  const id = st.sid, m = meta(id);
  if (!m || m.phase !== "ready") return;
  await chooseTickedFirst("xuất");
  if (!(await safetyCheck())) return;
  const src = m.source || "";
  const defParent = st.info.export_parent || src.replace(/[\\/][^\\/]+[\\/]?$/, "");
  const parent = await T.dialog.open({ directory: true, multiple: false, title: "Chọn thư mục để xuất ảnh đã lọc", defaultPath: defParent || undefined });
  if (!parent) return;
  const target = await invoke("export_target", { id, parent });
  const fmt = st.prefs.export.format || "keep";
  const mv = st.prefs.export.move_files && fmt === "keep";
  const what = [`${st.summary.selected} ảnh đã chọn`, st.prefs.export.copy_review ? `${st.summary.review} ảnh cần xem lại` : "", st.prefs.export.copy_rejected ? `${st.summary.rejected} ảnh bị loại` : ""].filter(Boolean).join(", ");
  const msg = mv
    ? `CHUYỂN ${what} (kèm file RAW) sang:\n${target}\n\nẢnh gốc sẽ bị xoá khỏi thư mục cũ, chỉ sau khi bản mới đã kiểm tra khớp từng byte.`
    : fmt !== "keep"
    ? `Xuất ${what} thành file ${FORMAT_NAMES[fmt]}${fmt === "jpeg" ? ` (chất lượng ${st.prefs.export.quality || 92})` : ""} vào:\n${target}\n\nẢnh gốc giữ nguyên.`
    : `Chép ${what} (kèm file RAW, giữ nguyên chất lượng) vào:\n${target}\n\nẢnh gốc giữ nguyên.`;
  if (!(await ask(msg, { title: mv ? "Chuyển ảnh sang thư mục mới" : "Xuất ảnh", ok: mv ? "Chuyển ảnh" : "Chép ảnh" }))) return;
  st.info.export_parent = parent;
  m.phase = "exporting";
  st.progress[id] = { done: 0, total: 0, stage: "Đang xuất ảnh" };
  renderTabs();
  renderMain();
  try {
    const r = await invoke("export_folder", { id, parent });
    m.phase = "ready";
    renderProfile(r.profile);
    const rep = r.report;
    const n = rep.moved || rep.copied + (rep.converted || 0);
    toast(
      `${mv ? "Đã chuyển" : "Đã chép"} ${n} file (${(rep.bytes / 1e9).toFixed(2)} GB) vào ${esc(target)}` +
        (rep.skipped_same ? `, bỏ qua ${rep.skipped_same} file đã có` : "") +
        (rep.cropped ? `, ${rep.cropped} ảnh đã crop (ảnh gốc giữ nguyên)` : "") +
        (rep.errors.length ? `, <b>${rep.errors.length} lỗi</b>: ${esc(rep.errors[0])}` : "") +
        ` · <a id="openOut">Mở thư mục</a>` + cropNotes(rep),
      15000
    );
    const a = document.getElementById("openOut");
    if (a) a.onclick = () => T.opener.openPath(rep.out_dir);
  } catch (e) {
    m.phase = "ready";
    toast(esc(e));
  }
  st.metas = await invoke("list_sessions");
  renderTabs();
  renderMain();
}

/** Copy the selected shots into a sub-folder of the source folder; originals stay as they are. */
async function doGather() {
  const id = st.sid, m = meta(id);
  if (!m || m.phase !== "ready") return;
  const sub = await ask(`Chép ${st.summary.selected} ảnh đã chọn (kèm file RAW, JPEG, XMP cùng tên) sang thư mục con trong:\n${m.source}\n\nẢnh gốc giữ nguyên tại chỗ. Bản chép giống hệt từng byte, có kiểm tra checksum. Tên thư mục con:`, { value: "Anh-da-chon", title: "Chép ảnh đã chọn vào thư mục con", ok: "Chép ảnh" });
  if (!sub || !sub.trim()) return;
  m.phase = "exporting";
  st.progress[id] = { done: 0, total: 0, stage: "Đang chép ảnh đã chọn vào thư mục con" };
  renderTabs();
  renderMain();
  try {
    const r = await invoke("gather_selected", { id, sub: sub.trim() });
    st.views[id] = r.view;
    Object.assign(m, r.view.meta);
    const rep = r.report;
    if (!rep.files && !rep.skipped && rep.errors.length) {
      toast(`<b>Chưa chép được ảnh nào.</b> ${esc(rep.errors[0])}`, 30000);
    } else {
      toast(`Đã chép ${rep.photos} ảnh (${rep.files} file, ${(rep.bytes / 1e9).toFixed(2)} GB) vào ${esc(rep.dir)}` +
        (rep.skipped ? `, ${rep.skipped} file đã có sẵn nên bỏ qua` : "") + `. Ảnh gốc giữ nguyên.` +
        (rep.errors.length ? ` <b>${rep.errors.length} lỗi</b>: ${esc(rep.errors[0])}` : "") + ` · <a id="openOut">Mở thư mục</a>`, 15000);
      const a = document.getElementById("openOut");
      if (a) a.onclick = () => T.opener.openPath(rep.dir);
    }
  } catch (e) {
    toast(esc(e));
  }
  m.phase = "ready";
  st.metas = await invoke("list_sessions");
  renderTabs();
  renderMain();
}

// ---------------------------------------------------------------- detail view

async function openDetail(i) {
  if (st.cur !== i) { cropEd.on = false; cropEd.drag = null; hideCropResult(); }
  st.cur = i;
  $("detail").hidden = false;
  renderDetail();
}

async function renderDetail() {
  const i = st.cur, p = st.session.photos[i], v = st.verdicts[i];
  $("dname").textContent = p.name;
  $("dmeta").textContent = [p.camera, p.width ? `${p.width}×${p.height}` : "", v.time != null ? fmtTime(v.time) : "", p.files.length > 1 ? `${p.files.length} file` : ""].filter(Boolean).join(" · ");
  if (zoom.idx !== i) loadPhoto(i);
  const frame = $("dframe");
  for (const b of frame.querySelectorAll(".fbox")) b.remove();
  const mains = p.faces.map((f, n) => ({ f, n })).filter((x) => x.f.main);
  p.faces.forEach((f, n) => {
    const d = document.createElement("div");
    d.className = "fbox" + (f.closed ? " closed" : "");
    d.dataset.n = n;
    Object.assign(d.style, { left: f.bbox[0] * 100 + "%", top: f.bbox[1] * 100 + "%", width: f.bbox[2] * 100 + "%", height: f.bbox[3] * 100 + "%" });
    const num = mains.length > 1 ? mains.findIndex((x) => x.n === n) + 1 : 0;
    const label = [num > 0 ? `${num}` : "", f.issues[0] || ""].filter(Boolean).join(" · ");
    if (label) d.innerHTML = `<span>${esc(label)}</span>`;
    frame.appendChild(d);
  });
  renderEyes(i, p, mains);
  renderMarks(i);
  updateLoupe(i);
  renderCrop();
  const ai = v.overridden || (aiOff() && v.ai_decision.kind !== "review")
    ? ` <span class="note">(AI ${v.overridden ? "" : "gợi ý "}: ${esc(aiOff() && v.ai_decision.kind === "review" ? "Cần xem lại" : decLabel(v.ai_decision))})</span>`
    : "";
  $("dscore").innerHTML = `<b class="${cls(v.score)}">${v.score.toFixed(1)}</b><span class="verdict">${esc(decLabel(v.decision))}${ai}</span>
    <ul>${v.notes.map((n) => `<li>${esc(n)}</li>`).join("")}${v.fixes.map((n) => `<li class="fix">Gợi ý sửa: ${esc(n)}</li>`).join("")}${
      v.learned != null ? `<li>AI đã học: khả năng bạn giữ ảnh này ${Math.round(v.learned * 100)}% (điểm theo quy tắc ${v.rule_score.toFixed(1)})</li>` : ""
    }${p.error ? `<li>${esc(p.error)}</li>` : ""}</ul>`;
  for (const b of document.querySelectorAll(".dact button")) {
    const k = b.dataset.d;
    b.classList.toggle("on", v.overridden ? k === v.decision.kind : k === "ai");
  }
  $("dcrit").innerHTML = p.scores
    ? p.notes
        .map(([k, notes]) => {
          const s = p.scores[k];
          if (s == null) return k === "people" ? `<div class="crit"><div class="h"><span>${CRIT_LABEL[k]}</span><span class="note">không có người</span></div></div>` : "";
          return `<div class="crit"><div class="h"><span>${CRIT_LABEL[k]}</span><b class="${cls(s)}">${s.toFixed(1)}</b></div><div class="bar"><i style="width:${s * 10}%"></i></div><ul>${notes
            .map((n) => `<li>${esc(n)}</li>`)
            .join("")}</ul></div>`;
        })
        .join("") +
      (p.aesthetic != null
        ? `<div class="crit"><div class="h"><span>Đẹp tổng thể</span><b class="${cls(p.aesthetic)}">${p.aesthetic.toFixed(1)}</b></div><div class="bar"><i style="width:${p.aesthetic * 10}%"></i></div><ul><li>${esc("Mô hình thẩm mỹ nhìn cả bức ảnh (ánh sáng, bố cục, chủ thể nổi bật), cộng/trừ nhẹ vào điểm; AI học gu sẽ tự cân thêm")}</li></ul></div>`
        : "")
    : "";
}

// ---------------------------------------------------------------- zoom & pan

const zoom = { idx: -1, s: 1, tx: 0, ty: 0, bw: 1, bh: 1, full: false, fullLoading: null, drag: null, seq: 0 };
const Z_MAX = 8;

/** Large previews already made (and warmed in the browser), by session and photo, least
 *  recently used first: past 80, the one looked at longest ago is forgotten. */
const bigCache = new Map();
const BIG_KEEP = 80;
/** Previews being made run two at a time; the photo on screen jumps the queue. */
const bigQueue = [];
let bigRunning = 0;

function bigPump() {
  while (bigRunning < 2 && bigQueue.length) {
    const job = bigQueue.shift();
    bigRunning++;
    invoke("big_preview", { id: job.sid, idx: job.i })
      .then((src) => {
        const url = fileSrc(src);
        const im = new Image();
        im.src = url;
        return (im.decode ? im.decode() : Promise.resolve()).then(() => url, () => url);
      })
      .then(job.ok, job.fail)
      .finally(() => { bigRunning--; bigPump(); });
  }
}

function bigPreview(i, urgent) {
  const key = `${st.sid}:${i}`;
  if (!bigCache.has(key)) {
    let job;
    const pr = new Promise((ok, fail) => { job = { sid: st.sid, i, key, ok, fail }; });
    pr.catch(() => bigCache.delete(key));
    bigCache.set(key, pr);
    if (urgent) bigQueue.unshift(job); else bigQueue.push(job);
    while (bigCache.size > BIG_KEEP) bigCache.delete(bigCache.keys().next().value);
    bigPump();
  } else {
    // Used again: now the most recent.
    const pr = bigCache.get(key);
    bigCache.delete(key);
    bigCache.set(key, pr);
    if (urgent) {
      // Already waiting behind prefetches: move it to the front.
      const at = bigQueue.findIndex((j) => j.key === key);
      if (at > 0) bigQueue.unshift(bigQueue.splice(at, 1)[0]);
    }
  }
  return bigCache.get(key);
}

/** Photos kept ready around the one on screen: 10 ahead, 5 behind (nearest first). */
const PRE_AHEAD = 10, PRE_BACK = 5;
const PRE_ORDER = [1, 2, -1, 3, 4, -2, 5, 6, -3, 7, 8, -4, 9, 10, -5];

/** Get the next photos (and the ones before) ready, so stepping through never waits. */
function prefetchAround(i) {
  const pos = st.view.indexOf(i);
  // Forget prefetches for photos we have stepped away from.
  for (let k = bigQueue.length - 1; k >= 0; k--) {
    const j = bigQueue[k];
    const d = st.view.indexOf(j.i) - pos;
    if (j.sid !== st.sid || d < -PRE_BACK || d > PRE_AHEAD) { bigQueue.splice(k, 1); bigCache.delete(j.key); j.fail(new Error("skip")); }
  }
  for (const d of PRE_ORDER) {
    const n = st.view[pos + d];
    if (n != null && !st.session.photos[n].error) bigPreview(n).catch(() => {});
  }
}

function loadPhoto(i) {
  const p = st.session.photos[i];
  const img = $("dimg");
  zoom.idx = i;
  zoom.full = false;
  zoom.fullLoading = null;
  const seq = ++zoom.seq;
  zoomTo(1, null); // the frame already has the photo's fitted size, whatever is drawn in it
  if (p.error) {
    img.src = p.thumb ? fileSrc(p.thumb) : "";
    return;
  }
  const big = bigPreview(i, true);
  let shown = false;
  big.then((url) => { if (zoom.seq === seq && !zoom.full) { shown = true; img.src = url; } }).catch(() => {});
  // Start on the neighbours straight away (they queue behind this one).
  prefetchAround(i);
  // Ready in a moment? Skip the thumbnail flash; otherwise show it stretched to size meanwhile.
  setTimeout(() => { if (!shown && zoom.seq === seq && p.thumb) img.src = fileSrc(p.thumb); }, 60);
}

/** Size of the photo fitted into the viewer, from its real proportions. */
function fitSize() {
  const stage = $("dstage"), img = $("dimg");
  const p = zoom.idx >= 0 ? st.session.photos[zoom.idx] : null;
  const aw = Math.max(1, stage.clientWidth - 20), ah = Math.max(1, stage.clientHeight - 20);
  const ratio = p && p.width && p.height ? p.width / p.height : (img.naturalWidth || 3) / (img.naturalHeight || 2);
  const w = Math.min(aw, ah * ratio);
  return [Math.round(w), Math.round(w / ratio)];
}

/** Load the preview at its native size once the user zooms past the 2560 px version. */
function ensureFull() {
  if (zoom.full || zoom.fullLoading || zoom.idx < 0 || st.session.photos[zoom.idx].error) return zoom.fullLoading || Promise.resolve();
  const seq = zoom.seq, img = $("dimg");
  $("zPct").textContent = "Đang tải…";
  zoom.fullLoading = invoke("big_preview", { id: st.sid, idx: zoom.idx, full: true })
    .then((src) => new Promise((ok) => {
      if (zoom.seq !== seq) return ok();
      img.onload = () => { img.onload = null; zoom.full = true; showZoom(); ok(); };
      img.onerror = () => { img.onerror = null; ok(); };
      img.src = fileSrc(src);
    }))
    .catch(() => {})
    .finally(() => { zoom.fullLoading = null; showZoom(); });
  return zoom.fullLoading;
}

/** Width of the image when it fits the stage (zoom 1). */
function baseWidth() {
  return zoom.s > 1.001 ? zoom.bw : ($("dimg").offsetWidth || 1);
}

/** Scale at which one image pixel = one screen pixel. */
function scale100() {
  const img = $("dimg"), base = baseWidth();
  const p = st.session.photos[zoom.idx];
  const long = Math.max(img.naturalWidth, img.naturalHeight) || 1;
  // Before the full-size preview arrives, estimate it from the camera's pixel size.
  const fullLong = zoom.full ? long : Math.max(long, p ? Math.max(p.width, p.height) : 0);
  const natural = img.naturalWidth * (fullLong / long);
  return Math.max(1, natural / base / (window.devicePixelRatio || 1));
}

/**
 * Zoomed, the image is laid out at its real zoomed size and only moved with translate().
 * Scaling it with transform: scale() looks smooth but WebKit (macOS) then enlarges a bitmap
 * drawn at fit size, which is exactly the blur we must not show when checking focus.
 */
function showZoom() {
  const f = $("dframe"), img = $("dimg");
  const zoomed = zoom.s > 1.001;
  if (zoomed) {
    const w = Math.round(zoom.bw * zoom.s), h = Math.round(zoom.bh * zoom.s);
    f.style.cssText = `position:absolute;left:0;top:0;width:${w}px;height:${h}px;max-width:none;max-height:none;transform:translate(${Math.round(zoom.tx)}px,${Math.round(zoom.ty)}px)`;
    img.style.cssText = "width:100%;height:100%;max-width:none;max-height:none";
  } else {
    // Always the full fitted size, even while only the small thumbnail is loaded.
    const [w, h] = fitSize();
    f.style.cssText = `width:${w}px;height:${h}px;max-width:none;max-height:none`;
    img.style.cssText = "width:100%;height:100%;max-width:none;max-height:none";
  }
  f.style.setProperty("--zs", 1);
  $("dstage").classList.toggle("zoomed", zoomed);
  if (zoom.fullLoading) return;
  $("zPct").textContent = !zoomed ? "Vừa khung" : Math.round((zoom.s / scale100()) * 100) + "%";
}

/** Zoom to scale `s` keeping the screen point (cx, cy) fixed; null = centre of the view. */
function zoomTo(s, at) {
  const f = $("dframe"), stage = $("dstage").getBoundingClientRect();
  if (zoom.s <= 1.001) {
    // Leaving the fitted view: remember where and how big the image sits.
    const r = f.getBoundingClientRect();
    zoom.bw = r.width || 1; zoom.bh = r.height || 1;
    zoom.tx = r.left - stage.left; zoom.ty = r.top - stage.top;
  }
  s = Math.min(Math.max(s, 1), Z_MAX * Math.max(1, scale100()));
  if (s <= 1.001) {
    zoom.s = 1; zoom.tx = 0; zoom.ty = 0;
    return showZoom();
  }
  const px = at ? at[0] - stage.left : stage.width / 2, py = at ? at[1] - stage.top : stage.height / 2;
  const ux = (px - zoom.tx) / zoom.s, uy = (py - zoom.ty) / zoom.s; // point on the fitted image
  zoom.tx = px - ux * s;
  zoom.ty = py - uy * s;
  zoom.s = s;
  clampPan();
  showZoom();
  const dpr = window.devicePixelRatio || 1;
  if (!zoom.full && zoom.s * zoom.bw * dpr > $("dimg").naturalWidth * 0.95) ensureFull();
}

/** Keep at least part of the image on screen (coordinates inside the stage). */
function clampPan() {
  const stage = $("dstage").getBoundingClientRect();
  const w = zoom.bw * zoom.s, h = zoom.bh * zoom.s;
  const minX = stage.width - 80 - w, maxX = 80;
  const minY = stage.height - 80 - h, maxY = 80;
  zoom.tx = Math.min(Math.max(zoom.tx, Math.min(minX, maxX)), Math.max(minX, maxX));
  zoom.ty = Math.min(Math.max(zoom.ty, Math.min(minY, maxY)), Math.max(minY, maxY));
}

async function zoom100(at) {
  if (zoom.s > 1.001 && Math.abs(zoom.s - scale100()) < 0.05) return zoomTo(1, null);
  await ensureFull();
  zoomTo(scale100(), at);
}

function wireZoom() {
  const stage = $("dstage");
  stage.addEventListener("wheel", (e) => {
    e.preventDefault();
    if (cropEd.on) return;
    if (!e.ctrlKey && Math.abs(e.deltaX) > Math.abs(e.deltaY) * 0.5 && zoom.s > 1) {
      // Two-finger sideways / diagonal swipe on a trackpad: pan.
      zoom.tx -= e.deltaX; zoom.ty -= e.deltaY;
      clampPan(); showZoom();
      return;
    }
    const k = Math.exp(-e.deltaY * (e.ctrlKey ? 0.01 : 0.002));
    zoomTo(zoom.s * k, [e.clientX, e.clientY]);
  }, { passive: false });
  stage.addEventListener("pointerdown", (e) => {
    if (zoom.s <= 1.001 || e.button !== 0 || e.target.closest(".zoombar")) return;
    zoom.drag = { x: e.clientX, y: e.clientY, tx: zoom.tx, ty: zoom.ty };
    stage.setPointerCapture(e.pointerId);
    stage.classList.add("dragging");
  });
  stage.addEventListener("pointermove", (e) => {
    if (!zoom.drag) return;
    zoom.tx = zoom.drag.tx + e.clientX - zoom.drag.x;
    zoom.ty = zoom.drag.ty + e.clientY - zoom.drag.y;
    clampPan(); showZoom();
  });
  const end = () => { zoom.drag = null; stage.classList.remove("dragging"); };
  stage.addEventListener("pointerup", end);
  stage.addEventListener("pointercancel", end);
  stage.addEventListener("dblclick", (e) => { if (!cropEd.on && !e.target.closest(".zoombar")) zoom100([e.clientX, e.clientY]); });
  $("zIn").onclick = () => zoomTo(Math.max(zoom.s, 1) * 1.5, null);
  $("zOut").onclick = () => zoomTo(zoom.s / 1.5, null);
  $("zFit").onclick = () => zoomTo(1, null);
  $("z100").onclick = () => zoom100(null);
  window.addEventListener("resize", () => { if (!$("detail").hidden) zoomTo(1, null); });
}

async function decide(kind) {
  const i = st.cur;
  if (i < 0) return;
  let decision = null;
  if (kind === "selected") decision = { kind: "selected" };
  else if (kind === "review") decision = { kind: "review" };
  else if (kind === "rejected") {
    const cur = st.verdicts[i];
    decision = { kind: "rejected", reason: cur.ai_decision.kind === "rejected" ? cur.ai_decision.reason : "low-score" };
  }
  const next = nextOf(i);
  applyVerdicts(await invoke("set_decision", { id: st.sid, idx: i, decision }));
  if (advanceOn() && next != null && st.cur === i) openDetail(next);
}

/**
 * One block per main face: Sơn tells the AI whether the eyes are open, the mouth looks good, the
 * face is turned and the head bowed. Each correction is learned for every other photo.
 */
const FACE_MARKS = [
  // [key, label, "no" button, "yes" button]
  ["mouth", "Khẩu hình", "Đẹp", "Xấu"],
  ["turned", "Góc mặt", "Thẳng", "Nghiêng"],
  ["down", "Hướng nhìn", "Ngẩng", "Cúi"],
];

function renderEyes(i, p, mains) {
  const box = $("deyes");
  const rows = mains.filter((x) => x.f.eyes || !x.f.small).slice(0, 8);
  box.hidden = !rows.length || !!p.error;
  if (box.hidden) { box.innerHTML = ""; return; }
  const btn = (on, data, text, title) => `<button class="btn sm${on ? " on" : ""}" ${data}${title ? ` title="${title}"` : ""}>${text}</button>`;
  const again = (data) => `<button class="btn sm" ${data} title="Để AI tự xét lại">↺</button>`;
  box.innerHTML = `<div class="h"><span>Khuôn mặt</span><span class="note">AI nhìn sai? Bấm để sửa, AI nhớ cho lần sau</span></div>` + rows
    .map(({ f, n }) => {
      const who = rows.length > 1 || mains.length > 1 ? `Người ${mains.findIndex((x) => x.n === n) + 1}` : "";
      const hand = (m) => (f.hand_marks || []).includes(m);
      const lines = [];
      if (f.eyes) {
        lines.push(`<div class="eyerow"><span>Mắt${f.by_hand ? ' <em class="note">(bạn sửa)</em>' : ""}</span>
          ${btn(!f.closed, 'data-open="1"', "Mở")}${btn(f.closed, 'data-open="0"', "Nhắm")}${f.by_hand ? again('data-open=""') : ""}</div>`);
      }
      if (!f.small) {
        for (const [m, label, no, yes] of FACE_MARKS) {
          const v = !!f[m];
          lines.push(`<div class="eyerow"><span>${label}${hand(m) ? ' <em class="note">(bạn sửa)</em>' : ""}</span>
            ${btn(!v, `data-mark="${m}" data-yes="0"`, no)}${btn(v, `data-mark="${m}" data-yes="1"`, yes)}${hand(m) ? again(`data-mark="${m}" data-yes=""`) : ""}</div>`);
        }
      }
      if (f.expr) lines.push(`<div class="eyerow"><span>Nét mặt</span><span class="note">${esc(f.expr)}</span></div>`);
      if (f.body) lines.push(`<div class="eyerow"><span>Dáng người</span><span class="note">${esc(f.body)}</span></div>`);
      if (f.known || f.person != null) {
        lines.push(`<div class="eyerow"><span>Quan trọng</span>${f.person != null
          ? `<button class="btn sm on" data-key="1" title="Bấm để đổi tên hoặc bỏ đánh dấu">♛ ${esc(personName(f.person))}</button>`
          : `<button class="btn sm" data-key="1" title="App tìm người này trong mọi ảnh, không loại ảnh của họ vì lỗi nhẹ">♛ Nhân vật quan trọng</button>`}</div>`);
      }
      const whoName = f.person != null ? `${who ? who + " · " : ""}♛ ${esc(personName(f.person))}` : who;
      return `<div class="facegrp" data-n="${n}">${whoName ? `<div class="who">${whoName}</div>` : ""}${lines.join("")}</div>`;
    })
    .join("");
  for (const grp of box.querySelectorAll(".facegrp")) {
    const n = +grp.dataset.n;
    const fb = () => $("dframe").querySelector(`.fbox[data-n="${n}"]`);
    grp.onmouseenter = () => fb()?.classList.add("hl");
    grp.onmouseleave = () => fb()?.classList.remove("hl");
    for (const b of grp.querySelectorAll("button[data-open]")) b.onclick = () => setEyes(i, n, b.dataset.open === "" ? null : b.dataset.open === "1");
    for (const b of grp.querySelectorAll("button[data-mark]")) b.onclick = () => setMark(i, n, b.dataset.mark, b.dataset.yes === "" ? null : b.dataset.yes === "1");
    for (const b of grp.querySelectorAll("button[data-key]")) b.onclick = () => markKeyPerson(i, n);
  }
}

async function setEyes(i, face, open) {
  let r;
  try {
    r = await invoke("set_eyes", { id: st.sid, idx: i, face, open });
  } catch (e) {
    toast(esc(String(e)));
    return;
  }
  faceChanged(i, r, open == null ? "Đã để AI tự xét lại mắt người này." : `Đã ghi nhớ: mắt ${open ? "mở" : "nhắm"}.`);
}

async function setMark(i, face, mark, yes) {
  let r;
  try {
    r = await invoke("set_mark", { id: st.sid, idx: i, face, mark, yes });
  } catch (e) {
    toast(esc(String(e)));
    return;
  }
  const [, label, no, y] = FACE_MARKS.find((x) => x[0] === mark);
  faceChanged(i, r, yes == null ? `Đã để AI tự xét lại ${label.toLowerCase()} người này.` : `Đã ghi nhớ: ${label.toLowerCase()} ${(yes ? y : no).toLowerCase()}.`);
}

function faceChanged(i, r, what) {
  st.session.photos[i] = r.photo;
  applyVerdicts({ verdicts: r.verdicts, summary: r.summary });
  toast(`${what} AI đã học từ ${r.corrected} lần bạn sửa khuôn mặt và xét lại các ảnh khác.`, 3500);
  // Other photos may have changed too (the rule learned): refresh their notes quietly.
  const sid = st.sid;
  invoke("get_session", { id: sid }).then((v) => {
    if (st.sid !== sid || !st.session) return;
    st.session.photos = v.photos;
    if (st.views[sid]) st.views[sid].photos = v.photos;
  }).catch(() => {});
}

function step(d) {
  const pos = st.view.indexOf(st.cur);
  const n = st.view[pos + d];
  if (n != null) openDetail(n);
}

function wireDetail() {
  $("dclose").onclick = () => {
    cropEd.on = false; hideCropResult(); $("detail").hidden = true; st.cur = -1; zoom.idx = -1;
    if (st.pendingLive) { const v = st.pendingLive; st.pendingLive = null; applyLiveView(v); }
  };
  wireCrop();
  for (const b of document.querySelectorAll(".dact button")) b.onclick = () => decide(b.dataset.d === "ai" ? null : b.dataset.d);
  document.addEventListener("keydown", (e) => {
    if ($("detail").hidden || !$("compare").hidden || e.target.matches("input,select,textarea")) return;
    const k = e.key.toLowerCase();
    const mod = e.ctrlKey || e.metaKey;
    if (mod && (k === "z" || k === "y")) {
      e.preventDefault();
      cropHistory(k === "z" && !e.shiftKey);
      return;
    }
    if (cropEd.on) {
      // While framing, only the crop keys count (arrows must not jump to another photo).
      if (k === "enter") { e.preventDefault(); cropSave(); }
      else if (k === "escape") cropStop();
      return;
    }
    if (!$("cropResult").hidden && (k === "escape" || k === "enter" || k === " ")) { e.preventDefault(); hideCropResult(); return; }
    hideCropResult();
    if (k === "c") cropBegin();
    else if (k === "escape") $("dclose").click();
    else if (k === "arrowright") step(1);
    else if (k === "arrowleft") step(-1);
    else if (k === "p") decide("selected");
    else if (k === "x") decide("rejected");
    else if (k === "u") decide(null);
    else if (k === "+" || k === "=") $("zIn").click();
    else if (k === "-" || k === "_") $("zOut").click();
    else if (k === "f") $("zFit").click();
    else if (k === "z") $("z100").click();
    else if (k === "l") { $("optLoupe").checked = !$("optLoupe").checked; $("optLoupe").onchange(); }
    else if (k === "g") compareSeries(st.cur);
    else if (!mod && markKey(e, [st.cur], true)) e.preventDefault();
  });
}

// ---------------------------------------------------------------- crop

/**
 * Sơn draws the frame to keep; only the exported copy is cut (JPEG losslessly, RAW untouched
 * with the crop for Lightroom and a cut JPEG). The frame is `[x, y, w, h]`, fractions of the
 * upright photo.
 */
const CROP_ASPECTS = [
  ["free", "Tự do"], ["orig", "Như ảnh gốc"], ["1:1", "1:1 vuông"],
  ["3:2", "3:2 ngang"], ["2:3", "2:3 dọc"], ["4:3", "4:3 ngang"], ["3:4", "3:4 dọc"],
  ["5:4", "5:4 ngang"], ["4:5", "4:5 dọc (Facebook, Instagram)"], ["16:9", "16:9 ngang"], ["9:16", "9:16 dọc (story, reels)"],
];
const CROP_BADGE = `<span class="crop" title="Đã crop, khi xuất sẽ cắt bớt phần thừa">✂</span>`;
const CROP_MIN = 0.03;
const cropEd = { on: false, r: null, aspect: "free", drag: null, undo: [], redo: [] };
/** Saved crop changes, for Ctrl+Z / Ctrl+Y outside the frame tool: {sid, idx, before, after}. */
const cropLog = { undo: [], redo: [] };
try { cropEd.aspect = localStorage.getItem("cropAspect") || "free"; } catch {}
const clamp = (v, a, b) => Math.min(Math.max(v, a), b);

function photoRatio(p) {
  const img = $("dimg");
  return p && p.width && p.height ? p.width / p.height : (img.naturalWidth || 3) / (img.naturalHeight || 2);
}

/** The chosen aspect as width / height in fractions of the photo (null = free). */
function cropK() {
  const a = cropEd.aspect;
  if (a === "free") return null;
  if (a === "orig") return 1;
  const [x, y] = a.split(":").map(Number);
  return x / y / photoRatio(st.session.photos[st.cur]);
}

/** The frame turned to aspect k, about as big as before, kept inside the photo. */
function withAspect(r, k) {
  const area = r[2] * r[3];
  let w = Math.sqrt(area * k), h = Math.sqrt(area / k);
  const s = Math.min(1, 1 / w, 1 / h);
  w *= s; h *= s;
  const cx = r[0] + r[2] / 2, cy = r[1] + r[3] / 2;
  return [clamp(cx - w / 2, 0, 1 - w), clamp(cy - h / 2, 0, 1 - h), w, h];
}

/** Frame from a fixed corner (ax, ay) to the pointer. */
function cornerRect(ax, ay, px, py, k) {
  const sx = px < ax ? -1 : 1, sy = py < ay ? -1 : 1;
  const maxW = sx < 0 ? ax : 1 - ax, maxH = sy < 0 ? ay : 1 - ay;
  let w = Math.min(Math.abs(px - ax), maxW), h = Math.min(Math.abs(py - ay), maxH);
  if (k) {
    if (w / Math.max(h, 1e-6) > k) h = w / k; else w = h * k;
    if (w > maxW) { w = maxW; h = w / k; }
    if (h > maxH) { h = maxH; w = h * k; }
  }
  w = Math.max(w, Math.min(CROP_MIN, maxW)); h = Math.max(h, Math.min(CROP_MIN, maxH));
  return [sx < 0 ? ax - w : ax, sy < 0 ? ay - h : ay, w, h];
}

/** Frame with one side dragged; with a fixed aspect the other side follows, centred. */
function edgeRect(r0, side, pt, k) {
  let [x, y, w, h] = r0;
  const cx = x + w / 2, cy = y + h / 2;
  if (side === "e" || side === "w") {
    const fixed = side === "e" ? x : x + w;
    w = side === "e" ? clamp(pt[0] - fixed, CROP_MIN, 1 - fixed) : clamp(fixed - pt[0], CROP_MIN, fixed);
    if (k) { h = w / k; const m = 2 * Math.min(cy, 1 - cy); if (h > m) { h = m; w = h * k; } y = cy - h / 2; }
    x = side === "e" ? fixed : fixed - w;
  } else {
    const fixed = side === "s" ? y : y + h;
    h = side === "s" ? clamp(pt[1] - fixed, CROP_MIN, 1 - fixed) : clamp(fixed - pt[1], CROP_MIN, fixed);
    if (k) { w = h * k; const m = 2 * Math.min(cx, 1 - cx); if (w > m) { w = m; h = w / k; } x = cx - w / 2; }
    y = side === "s" ? fixed : fixed - h;
  }
  return [x, y, w, h];
}

function cropPx(p, r) {
  return p.width ? `${Math.round(r[2] * p.width)}×${Math.round(r[3] * p.height)} px` : `${Math.round(r[2] * 100)}% × ${Math.round(r[3] * 100)}%`;
}

function cropNotes(rep) {
  const n = rep.notes || [];
  return n.length ? `<br>${esc(n[0])}${n.length > 1 ? ` (và ${n.length - 1} ảnh khác)` : ""}` : "";
}

function renderCrop() {
  const i = st.cur, p = i >= 0 ? st.session.photos[i] : null;
  const frame = $("dframe");
  for (const x of frame.querySelectorAll(".cropbox,.cropshade")) x.remove();
  if (!p) return;
  const editing = cropEd.on;
  const r = editing ? cropEd.r : p.crop;
  frame.classList.toggle("hascrop", !!r);
  frame.classList.toggle("cropedit", editing);
  $("cropIdle").hidden = editing;
  $("cropEdit").hidden = !editing;
  $("cropStart").disabled = !!p.error;
  $("cropStart").innerHTML = `✂ ${p.crop ? "Sửa crop" : "Crop"} <kbd>C</kbd>`;
  $("cropClear").hidden = !p.crop;
  $("cropView").hidden = !p.crop;
  $("cropInfo").textContent = p.crop ? `Khi xuất giữ ${cropPx(p, p.crop)}` : "";
  if (editing) {
    $("cropAspect").value = cropEd.aspect;
    const jpeg = p.files.some((f) => /\.jpe?g$/i.test(f));
    const mode = st.prefs.export.raw_crop || "both";
    $("cropNote").textContent = jpeg
      ? "Kéo khung hoặc vẽ khung mới. JPEG được cắt thẳng từ dữ liệu gốc, phần giữ lại không bị nén lại."
      : `Kéo khung hoặc vẽ khung mới. File RAW giữ nguyên, khi xuất kèm ${mode === "xmp" ? "khung crop cho Lightroom (.xmp)" : mode === "jpeg" ? "JPEG đã cắt" : "khung crop cho Lightroom (.xmp) và JPEG đã cắt"}.`;
  }
  if (!r) return;
  const sh = document.createElement("div");
  sh.className = "cropshade";
  frame.appendChild(sh);
  const d = document.createElement("div");
  d.className = "cropbox" + (editing ? " edit" : "");
  placeBox(d, sh, r);
  if (editing) d.innerHTML = ["nw", "n", "ne", "e", "se", "s", "sw", "w"].map((h) => `<i data-h="${h}"></i>`).join("") + `<b>${cropPx(p, r)}</b>`;
  frame.appendChild(d);
}

/** Position the frame and darken what will be cut away (a hole in the shade). */
function placeBox(d, sh, r) {
  const [x0, y0, x1, y1] = [r[0], r[1], r[0] + r[2], r[1] + r[3]].map((v) => (v * 100).toFixed(3) + "%");
  Object.assign(d.style, { left: x0, top: y0, width: r[2] * 100 + "%", height: r[3] * 100 + "%" });
  sh.style.clipPath = `polygon(evenodd, 0 0, 100% 0, 100% 100%, 0 100%, 0 0, ${x0} ${y0}, ${x0} ${y1}, ${x1} ${y1}, ${x1} ${y0}, ${x0} ${y0})`;
}

/** Move the frame on screen without rebuilding it (smooth while dragging). */
function placeCrop() {
  const f = $("dframe"), d = f.querySelector(".cropbox"), sh = f.querySelector(".cropshade"), r = cropEd.r;
  if (!d || !sh) return renderCrop();
  placeBox(d, sh, r);
  const b = d.querySelector("b");
  if (b) b.textContent = cropPx(st.session.photos[st.cur], r);
}

function cropBegin() {
  const p = st.cur >= 0 ? st.session.photos[st.cur] : null;
  if (!p || p.error) return;
  zoomTo(1, null);
  cropEd.on = true;
  const k = cropK();
  cropEd.r = p.crop ? [...p.crop] : k ? withAspect([0, 0, 1, 1], k) : [0.05, 0.05, 0.9, 0.9];
  cropEd.undo = [];
  cropEd.redo = [];
  hideCropResult();
  renderCrop();
}

/** Remember the frame before a change, so Ctrl+Z can bring it back. */
function cropMark(before) {
  cropEd.undo.push([...before]);
  if (cropEd.undo.length > 100) cropEd.undo.shift();
  cropEd.redo = [];
}

/** Ctrl+Z / Ctrl+Y: while framing, steps through the frame; otherwise through saved crops. */
async function cropHistory(back) {
  if (cropEd.on) {
    const from = back ? cropEd.undo : cropEd.redo, to = back ? cropEd.redo : cropEd.undo;
    if (!from.length) return;
    to.push([...cropEd.r]);
    cropEd.r = from.pop();
    return renderCrop();
  }
  const from = back ? cropLog.undo : cropLog.redo, to = back ? cropLog.redo : cropLog.undo;
  const e = from[from.length - 1];
  if (!e) return toast(back ? "Không còn gì để hoàn tác." : "Không còn gì để làm lại.", 2000);
  if (e.sid !== st.sid) return toast("Thao tác crop này thuộc phiên khác.", 2500);
  from.pop();
  to.push(e);
  if (st.cur !== e.idx) openDetail(e.idx);
  await setCrop(back ? e.before : e.after, true);
  toast(back ? "Đã hoàn tác crop (Ctrl+Y để làm lại)." : "Đã làm lại crop.", 2500);
}

function cropStop() {
  cropEd.on = false;
  cropEd.drag = null;
  renderCrop();
}

async function cropSave() {
  const r = cropEd.r;
  const full = r[2] > 0.995 && r[3] > 0.995;
  await setCrop(full ? null : r);
}

async function setCrop(crop, fromHistory) {
  const i = st.cur;
  const before = st.session.photos[i].crop || null;
  let v;
  try {
    v = await invoke("set_crop", { id: st.sid, idx: i, crop });
  } catch (e) {
    toast(esc(String(e)));
    return;
  }
  st.session.photos[i] = v;
  cropEd.on = false;
  renderCrop();
  const th = $("grid").querySelector(`.card[data-i="${i}"] .th`);
  if (th) { th.querySelector(".crop")?.remove(); if (v.crop) th.insertAdjacentHTML("beforeend", CROP_BADGE); }
  if (fromHistory) {
    if (v.crop) showCropResult();
    else hideCropResult();
    return;
  }
  cropLog.undo.push({ sid: st.sid, idx: i, before, after: v.crop || null });
  cropLog.redo = [];
  if (v.crop) {
    showCropResult();
    toast(`Đã lưu khung crop (${cropPx(v, v.crop)}). Khi xuất chỉ bản chép được cắt, ảnh gốc giữ nguyên. Ctrl+Z để hoàn tác.`, 4000);
  } else {
    hideCropResult();
    toast("Đã bỏ crop, ảnh sẽ được xuất nguyên khung. Ctrl+Z để hoàn tác.", 3500);
  }
}

/** The finished crop, shown on its own over the photo (what the exported copy will look like). */
function showCropResult() {
  const p = st.cur >= 0 ? st.session.photos[st.cur] : null;
  const img = $("dimg");
  if (!p || !p.crop || !img.naturalWidth) return;
  const [x, y, w, h] = p.crop;
  const sw = img.naturalWidth * w, sh = img.naturalHeight * h;
  const stage = $("dstage");
  const maxW = stage.clientWidth - 40, maxH = stage.clientHeight - 90;
  const s = Math.min(maxW / sw, maxH / sh);
  const dpr = window.devicePixelRatio || 1;
  const c = $("cropResultCanvas");
  c.width = Math.max(1, Math.round(sw * s * dpr));
  c.height = Math.max(1, Math.round(sh * s * dpr));
  c.style.width = Math.round(sw * s) + "px";
  c.style.height = Math.round(sh * s) + "px";
  const g = c.getContext("2d");
  g.imageSmoothingQuality = "high";
  g.drawImage(img, img.naturalWidth * x, img.naturalHeight * y, sw, sh, 0, 0, c.width, c.height);
  $("cropResultInfo").textContent = `Kết quả crop · ${cropPx(p, p.crop)} · phần bên trong giữ nguyên chất lượng`;
  $("cropResult").hidden = false;
}

function hideCropResult() {
  $("cropResult").hidden = true;
}

function wireCrop() {
  $("cropAspect").innerHTML = CROP_ASPECTS.map(([v, t]) => `<option value="${v}">${esc(t)}</option>`).join("");
  $("cropAspect").onchange = () => {
    cropEd.aspect = $("cropAspect").value;
    try { localStorage.setItem("cropAspect", cropEd.aspect); } catch {}
    const k = cropK();
    if (k && cropEd.r) { cropMark(cropEd.r); cropEd.r = withAspect(cropEd.r, k); }
    $("cropAspect").blur();
    renderCrop();
  };
  $("cropStart").onclick = cropBegin;
  $("cropView").onclick = showCropResult;
  $("cropResultClose").onclick = hideCropResult;
  $("cropResultEdit").onclick = cropBegin;
  $("cropSave").onclick = cropSave;
  $("cropCancel").onclick = cropStop;
  $("cropClear").onclick = () => setCrop(null);
  const frame = $("dframe");
  const at = (e) => {
    const b = frame.getBoundingClientRect();
    return [clamp((e.clientX - b.left) / b.width, 0, 1), clamp((e.clientY - b.top) / b.height, 0, 1)];
  };
  frame.addEventListener("pointerdown", (e) => {
    if (!cropEd.on || e.button !== 0) return;
    e.stopPropagation();
    e.preventDefault();
    const h = e.target.dataset?.h;
    const mode = h || (e.target.closest(".cropbox") ? "move" : "new");
    cropEd.drag = { mode, start: at(e), r0: [...cropEd.r], moved: false };
    frame.setPointerCapture(e.pointerId);
  });
  frame.addEventListener("pointermove", (e) => {
    const g = cropEd.drag;
    if (!g) return;
    const [x, y, w, h] = g.r0;
    // Shift: keep the frame's own shape, only make it bigger or smaller.
    const pt = at(e), k = e.shiftKey && g.mode !== "new" ? w / h : e.shiftKey && cropEd.r ? cropEd.r[2] / cropEd.r[3] : cropK();
    if (!g.moved && Math.hypot(pt[0] - g.start[0], pt[1] - g.start[1]) < 0.005) return;
    g.moved = true;
    if (g.mode === "move") {
      cropEd.r = [clamp(x + pt[0] - g.start[0], 0, 1 - w), clamp(y + pt[1] - g.start[1], 0, 1 - h), w, h];
    } else if (g.mode === "new") {
      cropEd.r = cornerRect(g.start[0], g.start[1], pt[0], pt[1], k);
    } else if (g.mode.length === 2) {
      const ax = g.mode.includes("w") ? x + w : x, ay = g.mode.includes("n") ? y + h : y;
      cropEd.r = cornerRect(ax, ay, pt[0], pt[1], k);
    } else {
      cropEd.r = edgeRect(g.r0, g.mode, pt, k);
    }
    placeCrop();
  });
  const end = () => {
    const g = cropEd.drag;
    if (g && g.moved) cropMark(g.r0);
    cropEd.drag = null;
  };
  // Mouse wheel while framing: the frame grows or shrinks around its centre, same shape.
  $("dstage").addEventListener("wheel", (e) => {
    if (!cropEd.on || !cropEd.r) return;
    e.preventDefault();
    const [x, y, w, h] = cropEd.r;
    let f = Math.exp(-e.deltaY * 0.0015);
    f = Math.min(f, 1 / w, 1 / h);
    const nw = Math.max(CROP_MIN, w * f), nh = (nw / w) * h;
    if (nh < CROP_MIN) return;
    if (!cropEd.wheel) cropMark(cropEd.r);
    clearTimeout(cropEd.wheel);
    cropEd.wheel = setTimeout(() => { cropEd.wheel = 0; }, 400);
    const cx = x + w / 2, cy = y + h / 2;
    cropEd.r = [clamp(cx - nw / 2, 0, 1 - nw), clamp(cy - nh / 2, 0, 1 - nh), nw, nh];
    placeCrop();
  }, { passive: false });
  frame.addEventListener("pointerup", end);
  frame.addEventListener("pointercancel", end);
}

// ---------------------------------------------------------------- chat with the AI

// Quick requests, grouped. Each one is just text the chat understands; typing works the same.
const CHAT_GROUPS = [
  ["Loại sự kiện", ["Đây là đám cưới", "Hội nghị – hội thảo", "Sân khấu – biểu diễn", "Tiệc – gala", "Kỷ yếu – ảnh nhóm", "Thể thao"]],
  ["Người & khuôn mặt", ["Mắt nhân vật chính phải mở", "Loại ảnh há miệng, khẩu hình xấu", "Mặt nghiêng đẹp vẫn giữ", "Người phát biểu phải ngẩng đầu", "Người phát biểu cúi đầu vẫn giữ", "Ưu tiên nhân vật chính, cận mặt", "Ưu tiên ảnh có người cười", "Giữ ảnh nhắm mắt"]],
  ["Bố cục & kỹ thuật", ["Bố cục, góc chụp quan trọng nhất", "Độ nét quan trọng nhất", "Tôi thích ảnh tông tối", "Không quan tâm màu sắc", "Bỏ qua nhiễu hạt", "Sửa thay vì loại"]],
  ["Số lượng", ["Chỉ giữ 300 ảnh", "Chọn nhiều hơn", "Khắt khe hơn", "Mỗi loạt giữ 2 ảnh", "Mỗi nhóm nhận giải giữ 1 ảnh", "Đủ khoảnh khắc", "Bỏ giới hạn số ảnh"]],
  ["Gu của tôi", ["Chọn theo phong cách của tôi", "Tin gu của tôi nhiều hơn", "AI đã học được gì từ tôi?", "Chỉ dùng tiêu chí máy, tắt gu"]],
  ["Hỏi & hoàn tác", ["Tóm tắt phiên này", "Vì sao nhiều ảnh bị loại?", "Đang chấm theo thiết lập nào?", "Hoàn tác", "Đặt lại mặc định"]],
];
let chatGroup = 0;
let chatBusy = false;
/** Settings before each chat change, newest last, so «Hoàn tác» can step back. */
const chatUndo = [];
const isUndo = (t) => /^(hoàn tác|hoan tac|undo|quay lại như cũ|quay lai nhu cu|trả lại như cũ|tra lai nhu cu)/i.test(t.trim());

function renderChips() {
  $("chatTabs").innerHTML = CHAT_GROUPS.map(([g], i) => `<button type="button" class="${i === chatGroup ? "on" : ""}" data-i="${i}">${esc(g)}</button>`).join("");
  for (const b of $("chatTabs").children) b.onclick = () => { chatGroup = +b.dataset.i; renderChips(); };
  $("chatChips").innerHTML = CHAT_GROUPS[chatGroup][1].map((x) => `<button type="button">${esc(x)}</button>`).join("");
  for (const b of $("chatChips").children) b.onclick = () => sendChat(b.textContent);
}

function showPrefs(prefs) {
  st.prefs = prefs;
  const m = meta();
  if (m) m.prefs = JSON.parse(JSON.stringify(prefs));
  renderPresets();
  renderWeights();
  renderRules();
  renderOptions();
  renderAiSwitch();
}

async function undoChat() {
  const prev = chatUndo.pop();
  if (!prev) {
    chatAdd("ai", `Chưa có thay đổi nào từ trò chuyện để hoàn tác.<span class="by">AI trong máy</span>`);
    return;
  }
  const before = st.session && st.verdicts ? st.verdicts.filter((v) => v.decision.kind === "selected").length : null;
  const v = await invoke("save_prefs", { id: st.sid, prefs: prev });
  showPrefs(prev);
  if (v && st.session) applyVerdicts(v);
  const after = v ? v.verdicts.filter((x) => x.decision.kind === "selected").length : null;
  chatAdd("ai", `Đã trả thiết lập về như trước lần chỉnh vừa rồi.${before != null && after != null ? `\nẢnh đã chọn: ${before} → ${after}.` : ""}<span class="by">AI trong máy</span>`);
}

function chatAdd(kind, html) {
  const d = document.createElement("div");
  d.className = "msg " + kind;
  d.innerHTML = html;
  $("chatMsgs").appendChild(d);
  $("chatMsgs").scrollTop = 1e9;
  return d;
}

async function sendChat(text) {
  text = text.trim();
  if (!text || chatBusy) return;
  chatBusy = true;
  $("chatInput").value = "";
  chatAdd("me", esc(text));
  if (isUndo(text)) {
    try { await undoChat(); } catch (e) { chatAdd("ai", esc(e) + `<span class="by">lỗi</span>`); }
    chatBusy = false;
    return;
  }
  const before = JSON.parse(JSON.stringify(st.prefs));
  const claude = $("chatClaude").checked;
  const wait = chatAdd("ai wait", claude ? "Đang hỏi Claude…" : "Đang xử lý…");
  try {
    const r = await invoke("chat", { id: st.sid, message: text, useClaude: claude });
    wait.remove();
    chatAdd("ai", esc(r.reply) + (r.changes.length ? `<ul>${r.changes.map((c) => `<li>${esc(c)}</li>`).join("")}</ul>` : "") + `<span class="by">${r.by === "claude" ? "Claude" : "AI trong máy"}</span>`);
    if (r.prefs) {
      chatUndo.push(before);
      if (chatUndo.length > 20) chatUndo.shift();
      showPrefs(r.prefs);
    }
    if (r.verdicts && st.session) applyVerdicts(r.verdicts);
  } catch (e) {
    wait.remove();
    chatAdd("ai", esc(e) + `<span class="by">lỗi</span>`);
  } finally {
    chatBusy = false;
  }
}

function wireChat() {
  const open = (on) => {
    $("chat").hidden = !on;
    $("chatFab").hidden = on;
    $("chatFab").setAttribute("aria-expanded", String(on));
    if (on) $("chatInput").focus();
  };
  $("chatFab").onclick = () => open(true);
  $("chatClose").onclick = () => open(false);
  renderChips();
  $("chatForm").onsubmit = (e) => { e.preventDefault(); sendChat($("chatInput").value); };
  $("chatInput").onkeydown = (e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); sendChat($("chatInput").value); } };
  $("chatClaude").onchange = () => {
    $("chatWho").textContent = $("chatClaude").checked ? "Đang dùng Claude qua Claude Code" : "Đang dùng AI trong máy";
    try { localStorage.setItem("useClaude", $("chatClaude").checked ? "1" : "0"); } catch (e) { /* storage off */ }
  };
  chatAdd("ai", "Bạn muốn chọn ảnh theo kiểu nào? Nói tự nhiên, ví dụ «ưu tiên ảnh có người cười, chỉ giữ 300 ảnh». Tôi chỉnh cách chấm và chọn lại ngay cho phiên đang mở.\n\nAI cũng học gu của bạn mỗi lần bạn xuất ảnh hoặc sửa tay.<span class=\"by\">AI trong máy</span>");
  checkClaude(false);
}

/** Look for Claude Code on this computer; `asked` = the user pressed «Kiểm tra lại». */
async function checkClaude(asked) {
  const hint = $("chatHint");
  if (asked) hint.textContent = "Đang tìm Claude Code trên máy…";
  let c;
  try { c = await invoke("claude_status"); } catch (e) { c = { found: false, hint: String(e) }; }
  $("chatClaude").disabled = !c.found;
  if (c.found) {
    hint.textContent = `${c.hint} · ${c.version || ""}`;
    let pref = asked ? "1" : "0";
    try { pref = asked ? "1" : localStorage.getItem("useClaude") || "0"; } catch (e) { /* storage off */ }
    if (pref === "1") { $("chatClaude").checked = true; $("chatClaude").onchange(); }
  } else {
    hint.innerHTML = `${esc(c.hint)} <button type="button" class="btn sm" id="chatRecheck">Kiểm tra lại</button>`;
    $("chatRecheck").onclick = () => checkClaude(true);
  }
}

// ---------------------------------------------------------------- web version

function renderWeb(w) {
  const box = $("webBox");
  if (window.RP_WEB) {
    box.innerHTML = `<p class="note">Bạn đang dùng bản web. Thư mục, ảnh và AI đã học đều là của máy tính đang mở Son Vu Media; chọn hay chuyển ảnh ở đây là làm trên máy đó.</p>
      <button class="btn" id="webLogout">Đăng xuất</button>`;
    $("webLogout").onclick = async () => { await fetch("/api/logout", { method: "POST", headers: { "X-RP": "1" } }); location.reload(); };
    return;
  }
  if (!w) return;
  const r = w.remote;
  const remoteLine = !r.on ? "" : r.state === "ready"
    ? `<div class="wurl"><a href="#" data-url="${esc(r.url)}">${esc(r.url)}</a><button class="btn sm" data-copy="${esc(r.url)}">Chép</button></div>`
    : r.state === "error" ? `<p class="note err">${esc(r.error || "Không kết nối được")}</p>`
    : `<p class="note">${esc(r.error || "Đang mở đường truy cập từ xa…")}</p>`;
  box.innerHTML = `
    <div class="wurl"><a href="#" data-url="${esc(w.local_url)}">${esc(w.local_url)}</a></div>
    <label class="chk"><input type="checkbox" id="webLan" ${w.lan ? "checked" : ""}> Cho điện thoại, máy khác cùng wifi vào</label>
    ${w.lan && w.lan_url ? `<div class="wurl"><a href="#" data-url="${esc(w.lan_url)}">${esc(w.lan_url)}</a><button class="btn sm" data-copy="${esc(w.lan_url)}">Chép</button></div>` : ""}
    <label class="chk"><input type="checkbox" id="webRemote" ${r.on ? "checked" : ""}> Vào từ bất kỳ đâu qua internet</label>
    ${remoteLine}
    <div class="wpass">Mật khẩu <code>${esc(w.password)}</code><button class="btn sm" id="webNewPass">Đổi</button></div>
    <details class="wfixed" ${w.fixed_host ? "open" : ""}>
      <summary>Địa chỉ cố định (tên miền riêng)</summary>
      <p class="note">Link internet tự sinh sẽ đổi mỗi lần mở ứng dụng. Muốn địa chỉ cố định (ví dụ pick.sonvumedia.vn), tạo một Tunnel trong tài khoản Cloudflare miễn phí rồi dán mã vào đây.</p>
      <input id="webHost" placeholder="pick.tenmien.vn" value="${esc(w.fixed_host || "")}">
      <input id="webToken" type="password" placeholder="${w.has_token ? "Đã lưu mã tunnel (dán mã mới để thay)" : "Mã tunnel Cloudflare"}">
      <button class="btn sm" id="webSaveFixed">Lưu</button>
    </details>
    <p class="note">Ai có mật khẩu là điều khiển được máy này: mở thư mục, chọn, chuyển và xuất ảnh. Máy phải bật và đang mở ứng dụng thì web mới vào được.</p>`;
  for (const a of box.querySelectorAll("a[data-url]")) a.onclick = (e) => { e.preventDefault(); invoke("open_web", { path: a.dataset.url }).catch((x) => toast(esc(String(x)))); };
  for (const b of box.querySelectorAll("[data-copy]")) b.onclick = () => navigator.clipboard.writeText(b.dataset.copy).then(() => toast("Đã chép link."), () => toast(esc(b.dataset.copy)));
  const set = (args) => invoke("web_set", args).then(renderWeb).catch((x) => toast(esc(String(x))));
  $("webLan").onchange = () => set({ lan: $("webLan").checked });
  $("webRemote").onchange = () => set({ remote: $("webRemote").checked });
  $("webNewPass").onclick = async () => {
    if (await ask("Mọi trình duyệt đang vào bản web sẽ phải đăng nhập lại.", { title: "Tạo mật khẩu mới?", ok: "Tạo mật khẩu mới" })) set({ newPassword: true });
  };
  $("webSaveFixed").onclick = () => set({ tunnelHost: $("webHost").value.trim(), tunnelToken: $("webToken").value.trim() || null });
}

function wireWeb() {
  if (window.RP_WEB) return renderWeb(null);
  invoke("web_info").then(renderWeb).catch(() => { $("webSec").hidden = true; });
  T.event.listen("web-changed", (e) => renderWeb(e.payload));
}

// ---------------------------------------------------------------- graphics card

function renderGpu(g) {
  if (!g) return;
  $("optGpu").checked = g.on;
  const ai = g.ai || {};
  const ms = (v) => (v >= 10 ? Math.round(v) : Math.round(v * 10) / 10).toLocaleString("vi-VN");
  let t;
  if (ai.gpu) {
    t = `AI đang chạy trên card <b>${esc(ai.gpu)}</b>` + (ai.gpuMs ? ` (thử: ${ms(ai.gpuMs)} ms trên card, ${ms(ai.cpuMs)} ms trên CPU).` : ".");
  } else if (ai.runtime) {
    t = `AI chạy trên CPU bằng ONNX Runtime` + (ai.note ? ` (${esc(ai.note)}).` : ".");
  } else {
    t = `AI chạy trên CPU như cũ` + (ai.note ? ` (${esc(ai.note)}).` : ".");
  }
  const c = g.colour || {};
  if (c.gpu) {
    t += ` Màu kiểu Camera Raw khi lưu và xem ảnh chạy trên card <b>${esc(c.gpu)}</b>` + (c.gpuMs ? ` (thử: ${ms(c.gpuMs)} ms trên card, ${ms(c.cpuMs)} ms trên CPU).` : ".");
  } else if (c.checking) {
    t += " Đang thử card cho bước màu…";
  } else {
    t += ` Màu kiểu Camera Raw chạy trên CPU` + (c.note ? ` (${esc(c.note)}).` : ".");
  }
  if (g.on !== st.gpuOnAtStart) t += " Bật hay tắt có hiệu lực khi mở lại app.";
  $("gpuNote").innerHTML = t;
}

function wireGpu() {
  const load = () => invoke("gpu_info").then((g) => { if (st.gpuOnAtStart === undefined) st.gpuOnAtStart = g.on; renderGpu(g); return g; });
  // The card is checked on a thread at start: ask again until it has an answer.
  let tries = 0;
  const poll = () => load().then((g) => { if (g.on && ((!g.ai.gpu && !g.ai.note) || (g.colour && g.colour.checking)) && ++tries < 12) setTimeout(poll, 2500); }).catch(() => { $("gpuSec").hidden = true; });
  poll();
  $("optGpu").onchange = () => invoke("gpu_set", { yes: $("optGpu").checked }).then(renderGpu).catch((x) => toast(esc(String(x))));
}

// ---------------------------------------------------------------- boot

(async function boot() {
  st.info = await invoke("app_info");
  st.prefs = JSON.parse(JSON.stringify(st.info.defaults));
  st.metas = st.info.sessions;
  renderMeta();
  wireRail();
  wireIn();
  wireResults();
  wireDetail();
  wireZoom();
  wirePro();
  wireGroups();
  wireChat();
  wireWeb();
  wireGpu();
  renderDrive(); renderPostBox();
  renderSync();
  if (!st.metas.length) await newSession();
  await selectSession(st.metas[0].id);
  await loadKeyPeople();
  restoreSessions();
})();

// ---------------------------------------------------------------- kinds of shoot, stars, labels, loupe, compare

const MODE_NOTE = {
  event: "Loại ảnh nhắm mắt và mờ mắt, mỗi loạt liên thanh giữ tấm đẹp nhất, ưu tiên khoảnh khắc cười, chia đoạn sự kiện theo giờ.",
  studio: "Giữ 3 biến thể mỗi loạt để chọn dáng và biểu cảm. Nhắm mắt chỉ cảnh báo, không tự loại. Mắt hoặc chi tiết chưa nét thì đưa vào Xem lại.",
  product: "Bỏ qua khuôn mặt, gom ảnh theo góc chụp. Ảnh rung nhẹ hoặc lệch nét bị loại ngay, kể cả khi chỉ kém tấm nét nhất cùng góc.",
};
/** Colour labels, keys 6–9 (Lightroom's order). */
const LABEL_KEYS = ["Red", "Yellow", "Green", "Blue"];
const LABEL_VI = { Red: "Đỏ", Yellow: "Vàng", Green: "Xanh lá", Blue: "Xanh dương", Purple: "Tím" };

function renderShootMode() {
  const m = st.prefs.settings.options.mode || "event";
  for (const b of $("shootMode").children) b.setAttribute("aria-pressed", String(b.dataset.m === m));
  $("shootModeNote").textContent = MODE_NOTE[m] || "";
}

const markOf = (i) => (st.session && st.session.marks ? st.session.marks[i] : null) || null;

function advanceOn() {
  try { return localStorage.getItem("advance") !== "0"; } catch (e) { return true; }
}

/** The photo after `i` in the list on screen (taken before a decision moves it to another tab). */
function nextOf(i) {
  const pos = st.view.indexOf(i);
  return pos >= 0 ? st.view[pos + 1] ?? null : null;
}

async function setMark(idxs, patch) {
  if (!idxs.length) return;
  try {
    const r = await invoke("set_rating", { id: st.sid, idxs, ...patch });
    st.session.marks = r;
    renderGrid();
    if (st.cur >= 0) renderMarks(st.cur);
    if (!$("compare").hidden) renderCompareInfo();
  } catch (e) {
    toast(esc(String(e)));
  }
}

/** Keys 1–5 stars (again = off), 0 no stars, 6–9 colour labels (again = off). True when used. */
function markKey(e, idxs, advance) {
  if (e.ctrlKey || e.metaKey || e.altKey || !idxs.length) return false;
  const k = e.key;
  if (!/^[0-9]$/.test(k)) return false;
  const n = +k, one = idxs.length === 1 ? markOf(idxs[0]) : null;
  let patch;
  if (n <= 5) patch = { stars: one && one.stars === n ? 0 : n };
  else {
    const l = LABEL_KEYS[n - 6];
    if (!l) return false;
    patch = { label: one && one.label === l ? "" : l };
  }
  const next = advance && idxs.length === 1 ? nextOf(idxs[0]) : null;
  setMark(idxs, patch).then(() => { if (advance && advanceOn() && next != null && patch.stars) openDetail(next); });
  return true;
}

function renderMarks(i) {
  const m = markOf(i) || { stars: 0, label: null };
  $("dstars").innerHTML = [1, 2, 3, 4, 5].map((n) => `<button data-s="${n}" class="${n <= m.stars ? "on" : ""}" role="radio" aria-checked="${n === m.stars}" title="${n} sao (phím ${n})">★</button>`).join("");
  $("dlabels").innerHTML = LABEL_KEYS.map((l, k) => `<button class="lab${m.label === l ? " on" : ""}" data-l="${l}" role="radio" aria-checked="${m.label === l}" title="Nhãn ${LABEL_VI[l]} (phím ${k + 6})"></button>`).join("");
  for (const b of $("dstars").children) b.onclick = () => setMark([i], { stars: m.stars === +b.dataset.s ? 0 : +b.dataset.s });
  for (const b of $("dlabels").children) b.onclick = () => setMark([i], { label: m.label === b.dataset.l ? "" : b.dataset.l });
}

// ---- 1:1 loupe

let loupeSeq = 0;
function updateLoupe(i) {
  const p = st.session.photos[i];
  const on = $("optLoupe").checked && p && !p.error;
  $("loupe").hidden = !on;
  if (!on) return;
  const seq = ++loupeSeq;
  const size = Math.round($("loupe").clientWidth * (window.devicePixelRatio || 1)) || 400;
  $("loupeImg").removeAttribute("src");
  $("loupeTag").textContent = "Đang soi…";
  invoke("loupe", { id: st.sid, idx: i, longSide: size })
    .then((r) => {
      if (seq !== loupeSeq) return;
      $("loupeImg").src = fileSrc(r.path);
      $("loupeTag").textContent = r.kind === "face" ? "Mặt 1:1" : "Vùng nét nhất 1:1";
    })
    .catch(() => { if (seq === loupeSeq) $("loupe").hidden = true; });
}

// ---- pre-export check

/** Parts of the event (several photos in a row) where nothing is chosen. */
function emptyRuns() {
  const by = new Map();
  st.verdicts.forEach((v, i) => {
    if (!by.has(v.moment)) by.set(v.moment, []);
    by.get(v.moment).push(i);
  });
  const out = [];
  for (const idxs of by.values()) {
    if (idxs.length < 4 || idxs.some((i) => st.verdicts[i].decision.kind === "selected")) continue;
    const best = idxs.reduce((a, b) => (st.verdicts[b].score > st.verdicts[a].score ? b : a));
    const t = idxs.map((i) => st.verdicts[i].time).filter((x) => x != null);
    out.push({ n: idxs.length, best, start: t.length ? Math.min(...t) : null });
  }
  return out.sort((a, b) => (a.start ?? 0) - (b.start ?? 0));
}

/** Warn when a run of photos lost every frame (a moment may be missing). False = do not export. */
async function safetyCheck() {
  if ((st.prefs.settings.options.mode || "event") === "product") return true;
  const runs = emptyRuns();
  if (!runs.length) return true;
  const list = runs.slice(0, 6).map((r) => `• ${r.start != null ? fmtTime(r.start).slice(0, 5) : "?"}: ${r.n} ảnh liên tiếp`).join("\n");
  const more = runs.length > 6 ? `\n… và ${runs.length - 6} đoạn khác` : "";
  const k = await choose(`Có ${runs.length} đoạn ảnh liên tiếp không có ảnh nào được chọn, có thể sót khoảnh khắc:\n${list}${more}`, [["go", "Vẫn xuất"], ["look", "Xem đoạn đầu tiên"]], "Kiểm tra trước khi xuất");
  if (k === "look") {
    setTab("all");
    st.reason = ""; st.scene = ""; st.grade = ""; st.person = null;
    $("reasonSel").value = "";
    renderGrid();
    openDetail(runs[0].best);
  }
  return k === "go";
}

async function doWriteXmp() {
  const m = meta();
  if (!m || m.phase !== "ready") return toast("Phiên này chưa phân tích xong.");
  const ok = await ask("App sẽ ghi file .xmp ngay cạnh mỗi file RAW gốc của phiên này: số sao, nhãn màu, và từ khoá «Son Vu Media» (Đã chọn / Cần xem lại / Bị loại, loại ảnh, điểm AI, đoạn sự kiện).\n\nFile RAW không bị đụng tới. File .xmp đã có (do Lightroom ghi) được giữ nguyên các thông số chỉnh màu, chỉ thay sao, nhãn và từ khoá của app.", { title: "Ghi XMP cạnh ảnh gốc", ok: "Ghi XMP" });
  if (!ok) return;
  try {
    const r = await invoke("write_xmp", { id: st.sid });
    toast(`Đã ghi ${r.written} file .xmp cạnh ảnh RAW gốc${r.skipped_jpeg ? `, bỏ qua ${r.skipped_jpeg} ảnh không có RAW (Lightroom không đọc .xmp của JPEG)` : ""}${r.errors.length ? `. <b>${r.errors.length} lỗi</b>: ${esc(r.errors[0])}` : ""}.`, 9000);
  } catch (e) {
    toast(esc(String(e)));
  }
}

// ---- compare 2–4 photos, zoom and pan together

const cmp = { idxs: [], focus: 0, s: 1, cx: 0.5, cy: 0.5, drag: null, full: new Set() };

function openCompare(idxs) {
  idxs = [...new Set(idxs)].filter((i) => st.session.photos[i] && !st.session.photos[i].error);
  if (idxs.length < 2) return toast("Tích 2 đến 4 ảnh rồi bấm «So sánh» (phím C).");
  if (idxs.length > 4) { toast("So sánh tối đa 4 ảnh: lấy 4 ảnh đầu."); idxs = idxs.slice(0, 4); }
  const cur = st.cur >= 0 ? idxs.indexOf(st.cur) : -1;
  Object.assign(cmp, { idxs, focus: Math.max(0, cur), s: 1, cx: 0.5, cy: 0.5, drag: null, full: new Set() });
  const g = $("cmpGrid");
  g.className = `cmpgrid n${idxs.length}`;
  g.innerHTML = idxs.map((i, k) => `<div class="cpane" data-k="${k}"><div class="cinfo"></div><img alt="" draggable="false"></div>`).join("");
  $("compare").hidden = false;
  [...g.children].forEach((pane, k) => {
    const i = idxs[k], img = pane.querySelector("img");
    const p = st.session.photos[i];
    if (p.thumb) img.src = fileSrc(p.thumb);
    img.onload = () => layoutCompare();
    bigPreview(i, true).then((url) => { if (!cmp.full.has(i)) img.src = url; }).catch(() => {});
    pane.onpointerdown = (e) => {
      cmp.focus = k;
      renderCompareInfo();
      if (e.button !== 0) return;
      cmp.drag = { x: e.clientX, y: e.clientY, cx: cmp.cx, cy: cmp.cy, w: pane.querySelector("img").offsetWidth || 1, h: pane.querySelector("img").offsetHeight || 1 };
      pane.setPointerCapture(e.pointerId);
    };
    pane.onpointermove = (e) => {
      if (!cmp.drag || cmp.s <= 1.001) return;
      cmp.cx = Math.min(1, Math.max(0, cmp.drag.cx - (e.clientX - cmp.drag.x) / cmp.drag.w));
      cmp.cy = Math.min(1, Math.max(0, cmp.drag.cy - (e.clientY - cmp.drag.y) / cmp.drag.h));
      layoutCompare();
    };
    pane.onpointerup = pane.onpointercancel = () => { cmp.drag = null; };
    pane.onwheel = (e) => {
      e.preventDefault();
      const r = pane.getBoundingClientRect(), im = pane.querySelector("img");
      const ux = (e.clientX - r.left - im.offsetLeft) / (im.offsetWidth || 1);
      const uy = (e.clientY - r.top - im.offsetTop) / (im.offsetHeight || 1);
      cmpZoom(cmp.s * Math.exp(-e.deltaY * (e.ctrlKey ? 0.01 : 0.002)), pane, ux, uy, e.clientX - r.left, e.clientY - r.top);
    };
    pane.ondblclick = (e) => {
      const r = pane.getBoundingClientRect(), im = pane.querySelector("img");
      const ux = (e.clientX - r.left - im.offsetLeft) / (im.offsetWidth || 1);
      const uy = (e.clientY - r.top - im.offsetTop) / (im.offsetHeight || 1);
      const s100 = cmpScale100(pane, i);
      cmpZoom(Math.abs(cmp.s - s100) < 0.05 ? 1 : s100, pane, ux, uy, e.clientX - r.left, e.clientY - r.top);
    };
  });
  renderCompareInfo();
  layoutCompare();
}

function cmpFit(pane, i) {
  const p = st.session.photos[i], im = pane.querySelector("img");
  const ratio = p.width && p.height ? p.width / p.height : (im.naturalWidth || 3) / (im.naturalHeight || 2);
  const pw = pane.clientWidth, ph = pane.clientHeight;
  const w = Math.min(pw, ph * ratio);
  return { w, h: w / ratio, pw, ph };
}

function cmpScale100(pane, i) {
  const p = st.session.photos[i], f = cmpFit(pane, i), im = pane.querySelector("img");
  const native = p.width ? Math.max(p.width, p.height) : Math.max(im.naturalWidth, im.naturalHeight);
  return Math.max(1, native / Math.max(f.w, f.h) / (window.devicePixelRatio || 1));
}

/** Zoom every pane to `s`, keeping the point (ux, uy) of `pane` under the pointer (px, py). */
function cmpZoom(s, pane, ux, uy, px, py) {
  const k = +pane.dataset.k, f = cmpFit(pane, cmp.idxs[k]);
  s = Math.min(Math.max(s, 1), 16);
  if (s <= 1.001) { cmp.s = 1; cmp.cx = 0.5; cmp.cy = 0.5; return layoutCompare(); }
  const w = f.w * s, h = f.h * s;
  cmp.cx = Math.min(1, Math.max(0, ux + (f.pw / 2 - px) / w));
  cmp.cy = Math.min(1, Math.max(0, uy + (f.ph / 2 - py) / h));
  cmp.s = s;
  layoutCompare();
}

function layoutCompare() {
  const dpr = window.devicePixelRatio || 1;
  for (const pane of $("cmpGrid").children) {
    const i = cmp.idxs[+pane.dataset.k], im = pane.querySelector("img");
    const f = cmpFit(pane, i);
    const w = f.w * cmp.s, h = f.h * cmp.s;
    const left = cmp.s <= 1.001 ? (f.pw - w) / 2 : f.pw / 2 - cmp.cx * w;
    const top = cmp.s <= 1.001 ? (f.ph - h) / 2 : f.ph / 2 - cmp.cy * h;
    im.style.cssText = `width:${Math.round(w)}px;height:${Math.round(h)}px;left:${Math.round(left)}px;top:${Math.round(top)}px`;
    // Past the 2560 px preview: every pixel of the file.
    if (!cmp.full.has(i) && w * dpr > (im.naturalWidth || 1) * 0.95 && cmp.s > 1.001) {
      cmp.full.add(i);
      invoke("big_preview", { id: st.sid, idx: i, full: true }).then((src) => { im.src = fileSrc(src); }).catch(() => cmp.full.delete(i));
    }
  }
}

function renderCompareInfo() {
  [...$("cmpGrid").children].forEach((pane, k) => {
    const i = cmp.idxs[k], p = st.session.photos[i], v = st.verdicts[i], m = markOf(i);
    pane.classList.toggle("focus", k === cmp.focus);
    pane.classList.toggle("selected", v.decision.kind === "selected");
    pane.querySelector(".cinfo").innerHTML = `<b class="${cls(v.score)}">${v.score.toFixed(1)}</b>${esc(p.name)} · ${esc(decLabel(v.decision))}${m && m.stars ? ` · ${"★".repeat(m.stars)}` : ""}${m && m.label ? ` · ${esc(LABEL_VI[m.label] || m.label)}` : ""}`;
  });
  $("cmpTitle").textContent = `So sánh ${cmp.idxs.length} ảnh`;
}

function closeCompare() {
  $("compare").hidden = true;
  $("cmpGrid").innerHTML = "";
}

/** Compare the photo with the other frames of its burst (at most 4, the best ones). */
function compareSeries(i) {
  const v = st.verdicts[i];
  let same = v.series != null ? st.verdicts.filter((x) => x.series === v.series).map((x) => x.idx) : [];
  if (same.length < 2) {
    // No burst: the photos around it.
    const pos = st.view.indexOf(i);
    same = st.view.slice(Math.max(0, pos - 1), pos + 3);
  }
  const others = same.filter((x) => x !== i).sort((a, b) => st.verdicts[b].score - st.verdicts[a].score).slice(0, 3);
  openCompare([i, ...others].sort((a, b) => (st.verdicts[a].time ?? 0) - (st.verdicts[b].time ?? 0)));
}

async function compareDecide(kind) {
  const i = cmp.idxs[cmp.focus], cur = st.verdicts[i];
  let decision = null;
  if (kind === "selected") decision = { kind: "selected" };
  else if (kind === "rejected") decision = { kind: "rejected", reason: cur.ai_decision.kind === "rejected" ? cur.ai_decision.reason : "low-score" };
  try {
    applyVerdicts(await invoke("set_decision", { id: st.sid, idx: i, decision }));
    renderCompareInfo();
  } catch (e) {
    toast(esc(String(e)));
  }
}

function wirePro() {
  try { $("optAdvance").checked = localStorage.getItem("advance") !== "0"; } catch (e) { $("optAdvance").checked = true; }
  try { $("optLoupe").checked = localStorage.getItem("loupe") !== "0"; } catch (e) { $("optLoupe").checked = true; }
  $("optAdvance").onchange = () => { try { localStorage.setItem("advance", $("optAdvance").checked ? "1" : "0"); } catch (e) { /* storage off */ } };
  $("optLoupe").onchange = () => {
    try { localStorage.setItem("loupe", $("optLoupe").checked ? "1" : "0"); } catch (e) { /* storage off */ }
    if (st.cur >= 0) updateLoupe(st.cur);
  };
  $("dCompare").onclick = () => compareSeries(st.cur);
  $("btnCompare").onclick = () => openCompare([...st.sel]);
  $("cmpClose").onclick = closeCompare;
  window.addEventListener("resize", () => { if (!$("compare").hidden) layoutCompare(); });
  document.addEventListener("keydown", (e) => {
    if ($("compare").hidden || e.target.matches("input,select,textarea") || document.querySelector(".modal:not([hidden])")) return;
    const k = e.key.toLowerCase();
    if (k === "escape") closeCompare();
    else if (k === "arrowright" || k === "tab") cmp.focus = (cmp.focus + 1) % cmp.idxs.length;
    else if (k === "arrowleft") cmp.focus = (cmp.focus + cmp.idxs.length - 1) % cmp.idxs.length;
    else if (k === "p") return void (e.preventDefault(), compareDecide("selected"));
    else if (k === "x") return void (e.preventDefault(), compareDecide("rejected"));
    else if (k === "u") return void (e.preventDefault(), compareDecide(null));
    else if (markKey(e, [cmp.idxs[cmp.focus]], false)) { /* stars / label */ }
    else return;
    e.preventDefault();
    e.stopPropagation();
    renderCompareInfo();
  }, true);
}

// ---------------------------------------------------------------- group review («Duyệt theo nhóm»)

/**
 * Sơn goes through the show one group at a time: frames of one shot (a burst, a group photo
 * taken again), or a few loose photos of one moment. Photos with a clear fault stay in «Bị loại»
 * and are not shown. The AI's picks are already ticked: Enter agrees, a number picks another
 * frame. Every group he goes through teaches the AI how he chooses (decide_group), and the
 * share of groups where its pick was already his is shown («AI đoán trúng»).
 */
const gr = { groups: [], at: 0, keep: new Set(), moments: new Set(), focus: 0, hist: [] };
/** Faults the AI is sure of: not worth his time. Duplicates, low scores, «enough» are shown. */
const GR_SOFT = new Set(["duplicate", "low-score", "enough", "not-starred"]);
const GR_LOOSE = 6;

function grIsFault(v) {
  // A fault with feeling in it (laughter, a handshake…) is shown: the moment may matter more.
  return !v.overridden && v.decision.kind === "rejected" && !GR_SOFT.has(v.decision.reason) && !v.maybe_moment;
}

function grBuild() {
  const vs = st.verdicts.filter((v) => st.session.photos[v.idx] && !st.session.photos[v.idx].error);
  const byTime = [...vs].sort((a, b) => (a.time ?? 0) - (b.time ?? 0) || a.idx - b.idx);
  const series = new Map();
  for (const v of byTime) if (v.series != null) { if (!series.has(v.series)) series.set(v.series, []); series.get(v.series).push(v.idx); }
  const groups = [];
  const seen = new Set();
  let loose = null;
  const flush = () => { if (loose && loose.idxs.length) groups.push(loose); loose = null; };
  for (const v of byTime) {
    if (seen.has(v.idx)) continue;
    const members = v.series != null && series.get(v.series).length > 1 ? series.get(v.series) : null;
    if (members) {
      flush();
      members.forEach((i) => seen.add(i));
      const idxs = members.filter((i) => !grIsFault(st.verdicts[i]));
      if (idxs.length) groups.push({ shot: true, idxs, key: `s${Math.min(...members)}` });
      continue;
    }
    seen.add(v.idx);
    if (grIsFault(v)) continue;
    if (!loose || loose.moment !== v.moment || loose.idxs.length >= GR_LOOSE) { flush(); loose = { shot: false, idxs: [], moment: v.moment, key: "" }; }
    loose.idxs.push(v.idx);
    loose.key = `l${loose.idxs[0]}`;
  }
  flush();
  return groups;
}

function grDone(g) {
  return g.idxs.every((i) => st.verdicts[i].overridden);
}

function grHitsKey() { return `grHits:${st.sid}`; }
function grHitsLoad() { try { return JSON.parse(localStorage.getItem(grHitsKey()) || "{}"); } catch (e) { return {}; } }
function grHitsSave(h) { try { localStorage.setItem(grHitsKey(), JSON.stringify(h)); } catch (e) { /* storage off */ } }

function openGroups() {
  if (!st.session || !st.verdicts.length) return toast("Mở một show đã phân tích xong trước.");
  gr.groups = grBuild();
  if (!gr.groups.length) { toast("Không còn nhóm nào để duyệt: mọi ảnh đều bị loại vì lỗi rõ ràng."); return openSpot(); }
  const first = gr.groups.findIndex((g) => !grDone(g));
  gr.hist = [];
  gr.spotted = false;
  $("groupRev").hidden = false;
  grShow(first >= 0 ? first : 0);
}

function closeGroups() {
  $("groupRev").hidden = true;
  $("grStrip").innerHTML = "";
  renderGrid();
}

function grShow(at) {
  gr.at = Math.max(0, Math.min(at, gr.groups.length - 1));
  const g = gr.groups[gr.at];
  gr.keep = new Set(g.idxs.filter((i) => st.verdicts[i].decision.kind === "selected"));
  gr.moments = new Set();
  // The AI's own pick, before Sơn changes anything (what «đoán trúng» is measured on).
  g.ai = new Set(g.idxs.filter((i) => st.verdicts[i].ai_decision.kind === "selected"));
  const best = g.idxs.findIndex((i) => gr.keep.has(i));
  gr.focus = best >= 0 ? best : 0;
  $("grStrip").innerHTML = g.idxs.map((i, k) => {
    const p = st.session.photos[i], v = st.verdicts[i];
    return `<div class="grtile" data-k="${k}"><img alt="" src="${p.thumb ? fileSrc(p.thumb) : ""}" draggable="false"><span class="n">${k < 9 ? k + 1 : ""}</span>${g.ai.has(i) ? `<span class="ai" title="AI chọn tấm này">AI</span>` : ""}${g.spot ? `<span class="ai" title="Lý do AI bỏ">${esc(REASONS[v.decision.reason] || "")}</span>` : ""}${v.maybe_moment ? `<span class="mm" title="${esc(v.notes.find((n) => n.startsWith("Có thể là khoảnh khắc")) || "")}">Khoảnh khắc?</span>` : ""}<span class="mk" hidden>♥ Khoảnh khắc</span><span class="sc">${v.score.toFixed(1)}</span></div>`;
  }).join("");
  [...$("grStrip").children].forEach((t) => {
    const k = +t.dataset.k;
    t.onclick = (e) => { grPick(k, e.shiftKey || e.ctrlKey || e.metaKey); };
    t.onmouseenter = () => { gr.focus = k; grRender(); };
  });
  grFacesBuild(g);
  // The next groups' frames, so Enter shows the next one at once.
  for (const n of [1, 2]) for (const i of (gr.groups[gr.at + n] || { idxs: [] }).idxs.slice(0, 4)) bigPreview(i, false);
  grRender();
}

/**
 * Each person's face, frame by frame (as in cullmate's «Choose the frame»): in a group photo or
 * a burst of a couple, who blinked or spoke in which frame is seen at a glance, without
 * zooming into every frame. People are the main faces of the frame that shows the most of
 * them; the same person in another frame is the face nearest to the same place (frames of one
 * shot are framed alike).
 */
const GR_FACES = 8;
function grPeopleOf(g) {
  const usable = (f) => f.main && !f.small;
  let ref = null;
  for (const i of g.idxs) {
    const n = (st.session.photos[i].faces || []).filter(usable).length;
    if (n && (!ref || n > ref.n)) ref = { i, n };
  }
  if (!ref) return [];
  const people = st.session.photos[ref.i].faces.filter(usable).sort((a, b) => a.bbox[0] - b.bbox[0]).slice(0, GR_FACES);
  return people.map((r) => g.idxs.map((i) => {
    let best = null, bd = 0.6;
    for (const f of st.session.photos[i].faces || []) {
      if (f.small) continue;
      const dx = (f.bbox[0] + f.bbox[2] / 2 - r.bbox[0] - r.bbox[2] / 2) / r.bbox[2];
      const dy = (f.bbox[1] + f.bbox[3] / 2 - r.bbox[1] - r.bbox[3] / 2) / r.bbox[3];
      const d = Math.hypot(dx, dy);
      if (d < bd) { bd = d; best = f; }
    }
    return best;
  }));
}

function grFaceTip(f) {
  if (!f) return "Không thấy người này trong tấm này";
  const t = [f.closed ? "nhắm mắt" : "", f.mouth ? "khẩu hình xấu" : "", f.turned ? "quay đi" : "", f.down ? "cúi đầu" : "", f.expr || ""].filter(Boolean);
  return t.length ? t.join(", ") : "ổn";
}

function grFacesBuild(g) {
  const box = $("grFaces");
  const people = g.shot && g.idxs.length > 1 ? grPeopleOf(g) : [];
  g.people = people;
  box.hidden = !people.length;
  if (!people.length) { box.innerHTML = ""; return; }
  box.innerHTML = `<div class="grfhead"><b>Mặt từng người (${people.length})</b><br>viền đỏ: nhắm mắt; vàng: miệng xấu, quay đi, cúi</div>` + g.idxs.map((i, k) => {
    const cells = people.map((row) => {
      const f = row[k];
      if (!f) return `<span class="miss" title="${grFaceTip(f)}"></span>`;
      const cls = f.closed ? "bad" : f.mouth || f.turned || f.down ? "warn" : "";
      return `<canvas width="120" height="120" class="${cls}" title="${esc(grFaceTip(f))}"></canvas>`;
    }).join("");
    const shut = people.filter((row) => row[k] && row[k].closed).length;
    return `<div class="grfrow" data-k="${k}"><span class="n">${k < 9 ? k + 1 : ""}</span><span class="cnt">${shut ? `${shut} nhắm` : ""}</span>${cells}</div>`;
  }).join("");
  [...box.querySelectorAll(".grfrow")].forEach((r) => {
    const k = +r.dataset.k;
    r.onclick = (e) => grPick(k, e.shiftKey || e.ctrlKey || e.metaKey);
    r.onmouseenter = () => { gr.focus = k; grRender(); };
  });
  const draw = (k, src) => {
    const img = new Image();
    img.onload = () => {
      if (gr.groups[gr.at] !== g) return;
      const row = box.querySelector(`.grfrow[data-k="${k}"]`);
      if (!row) return;
      const W = img.naturalWidth, H = img.naturalHeight;
      const cv = [...row.querySelectorAll("canvas")];
      let c = 0;
      people.forEach((p) => {
        const f = p[k];
        if (!f) return;
        const el = cv[c++];
        const [x, y, w, h] = f.bbox;
        const side = Math.min(Math.max(w * W, h * H) * 1.35, W, H), cx = (x + w / 2) * W, cy = (y + h / 2) * H;
        const sx = clamp(cx - side / 2, 0, W - side), sy = clamp(cy - side / 2, 0, H - side);
        el.getContext("2d").drawImage(img, sx, sy, side, side, 0, 0, el.width, el.height);
      });
    };
    img.src = src;
  };
  g.idxs.forEach((i, k) => {
    const p = st.session.photos[i];
    if (p.thumb) draw(k, fileSrc(p.thumb));
    // Faces in a group photo are small in the thumbnail: the large preview, for the first frames.
    if (k < 12) bigPreview(i, false).then((url) => draw(k, url)).catch(() => {});
  });
}

function grRender() {
  const g = gr.groups[gr.at];
  const done = gr.groups.filter(grDone).length;
  const unsure = g.idxs.some((i) => st.verdicts[i].unsure);
  if (g.spot) {
    const h = grSpotLoad();
    $("grTitle").innerHTML = `Kiểm tra ảnh bị bỏ · ${g.idxs.length} ảnh AI loại vì lỗi mà bạn không được thấy khi duyệt${h.seen ? ` <span class="note">(đến giờ AI bỏ nhầm ${h.wrong}/${h.seen} ảnh đã kiểm)</span>` : ""}`;
    $("grHint").textContent = "Phím số: giữ tấm AI bỏ nhầm. M: giữ vì khoảnh khắc. Enter: xong, các tấm còn lại đúng là nên bỏ. K: thêm ảnh khác.";
    $("grHits").textContent = "";
  } else
  $("grTitle").innerHTML = `Nhóm ${gr.at + 1}/${gr.groups.length} · ${g.shot ? `loạt ${g.idxs.length} tấm cùng cảnh` : `${g.idxs.length} ảnh cùng khoảnh khắc`}${unsure ? ` · <span class="unsure" title="Hai tấm đầu nhóm gần bằng điểm nhau: AI không chắc bạn thích tấm nào">AI chưa chắc</span>` : ""} <span class="note">(đã duyệt ${done})</span>`;
  if (!g.spot) $("grHint").textContent = g.shot
    ? "Enter: đồng ý. Phím số: chọn tấm đó thay. Shift+số: giữ thêm tấm. M: giữ vì khoảnh khắc. X: bỏ cả nhóm."
    : "Enter: đồng ý. Phím số: bật/tắt giữ tấm đó. M: giữ vì khoảnh khắc. X: bỏ cả nhóm.";
  const h = Object.values(grHitsLoad()).slice(-40);
  if (!g.spot) $("grHits").textContent = h.length >= 5 ? `AI đoán trúng tấm bạn chọn ở ${h.filter(Boolean).length}/${h.length} nhóm gần đây` : "";
  [...$("grStrip").children].forEach((t, k) => {
    t.classList.toggle("keep", gr.keep.has(g.idxs[k]));
    t.classList.toggle("focus", k === gr.focus);
    t.querySelector(".mk").hidden = !gr.moments.has(g.idxs[k]);
  });
  for (const r of $("grFaces").querySelectorAll(".grfrow")) {
    const k = +r.dataset.k;
    r.classList.toggle("keep", gr.keep.has(g.idxs[k]));
    r.classList.toggle("focus", k === gr.focus);
    if (k === gr.focus) r.scrollIntoView({ block: "nearest" });
  }
  const i = g.idxs[gr.focus], v = st.verdicts[i], p = st.session.photos[i];
  const img = $("grImg");
  if (p.thumb && img.dataset.i !== String(i)) img.src = fileSrc(p.thumb);
  img.dataset.i = String(i);
  bigPreview(i, true).then((url) => { if (img.dataset.i === String(i)) img.src = url; }).catch(() => {});
  $("grInfo").innerHTML = `<b>${esc(p.name || "")}</b> · ${v.score.toFixed(1)} điểm${gr.moments.has(i) ? " · <b>giữ vì khoảnh khắc</b>" : gr.keep.has(i) ? " · <b>giữ</b>" : ""}${v.notes.length ? "<br>" + v.notes.slice(0, 3).map(esc).join("<br>") : ""}`;
}

function grPick(k, add) {
  const g = gr.groups[gr.at], i = g.idxs[k];
  if (i == null) return;
  gr.focus = k;
  if (g.shot && !add) gr.keep = new Set([i]);
  else if (gr.keep.has(i)) gr.keep.delete(i);
  else gr.keep.add(i);
  for (const m of [...gr.moments]) if (!gr.keep.has(m)) gr.moments.delete(m);
  grRender();
}

/** «Khoảnh khắc»: keep the focused frame for its feeling (taught apart from good photos). */
function grMoment() {
  const i = gr.groups[gr.at].idxs[gr.focus];
  if (i == null) return;
  if (gr.moments.has(i)) gr.moments.delete(i);
  else { gr.moments.add(i); gr.keep.add(i); }
  grRender();
}

async function grCommit() {
  const g = gr.groups[gr.at];
  const keep = [...gr.keep];
  if (g.spot) return grSpotCommit(g, keep);
  // Hit = the AI had already ticked exactly what he keeps (frames of one shot only: loose
  // photos are not a choice between frames).
  if (g.shot && !grDone(g)) {
    const h = grHitsLoad();
    delete h[g.key];
    h[g.key] = keep.length === g.ai.size && keep.every((i) => g.ai.has(i));
    grHitsSave(h);
  }
  try {
    applyVerdicts(await invoke("decide_group", { id: st.sid, idxs: g.idxs, keep, moments: [...gr.moments].filter((i) => gr.keep.has(i)) }));
  } catch (e) {
    return toast(esc(String(e)));
  }
  grNext();
}

function grNext() {
  gr.hist.push(gr.at);
  // Groups are rebuilt from the new verdicts only when he opens the review again, so the
  // order he is walking stays the same.
  const next = gr.groups.findIndex((g, n) => n > gr.at && !grDone(g));
  if (next < 0 && gr.at + 1 >= gr.groups.length) {
    const groups = gr.groups.filter((g) => !g.spot).length;
    // Once at the end, a look at what the AI threw away unseen (once per opening).
    if (!gr.spotted && grSpotPick().length) {
      toast(`Đã duyệt hết ${groups} nhóm. Xem nhanh vài ảnh AI đã bỏ vì lỗi, để bắt tấm bỏ nhầm (Esc để thôi).`);
      return openSpot();
    }
    closeGroups();
    return toast(groups ? `Đã duyệt hết ${groups} nhóm. Ảnh đã chọn nằm ở tab «Đã chọn».` : "Đã kiểm xong. Tấm bạn giữ nằm ở tab «Đã chọn».");
  }
  grShow(next >= 0 ? next : gr.at + 1);
}

/**
 * «Kiểm tra ảnh bị bỏ» (photo-picker's «Spot check»): photos rejected for a clear fault never
 * reach the group review, so a wrong reject would never be seen or taught. A few of them, a
 * mix of reasons, are shown now and then: the ones Sơn keeps are taught as picks (and correct
 * the eye rule, like any pick), the rest as confirmed rejects, so they are not shown again.
 */
const GR_SPOT = 12;
function grSpotKey() { return `grSpot:${st.sid}`; }
function grSpotLoad() { try { return { seen: 0, wrong: 0, ...JSON.parse(localStorage.getItem(grSpotKey()) || "{}") }; } catch (e) { return { seen: 0, wrong: 0 }; } }
function grSpotSave(h) { try { localStorage.setItem(grSpotKey(), JSON.stringify(h)); } catch (e) { /* storage off */ } }

function grSpotPick() {
  const shown = new Set(gr.groups.filter((g) => g.spot && !grDone(g)).flatMap((g) => g.idxs));
  const by = new Map();
  for (const v of st.verdicts) {
    const p = st.session.photos[v.idx];
    if (!p || p.error || !grIsFault(v) || v.decision.reason === "broken" || shown.has(v.idx)) continue;
    if (!by.has(v.decision.reason)) by.set(v.decision.reason, []);
    by.get(v.decision.reason).push(v.idx);
  }
  const lists = [...by.values()];
  for (const l of lists) for (let a = l.length - 1; a > 0; a--) { const b = Math.floor(Math.random() * (a + 1)); [l[a], l[b]] = [l[b], l[a]]; }
  const out = [];
  while (out.length < GR_SPOT && lists.some((l) => l.length)) for (const l of lists) if (l.length && out.length < GR_SPOT) out.push(l.pop());
  return out.sort((a, b) => (st.verdicts[a].time ?? 0) - (st.verdicts[b].time ?? 0) || a - b);
}

function openSpot() {
  if (!st.session || !st.verdicts.length) return toast("Mở một show đã phân tích xong trước.");
  const idxs = grSpotPick();
  if (!idxs.length) return toast("Không còn ảnh nào AI bỏ vì lỗi mà bạn chưa kiểm.");
  const g = { spot: true, shot: false, idxs, key: "spot" };
  gr.spotted = true;
  if ($("groupRev").hidden) {
    gr.groups = [g];
    gr.hist = [];
    $("groupRev").hidden = false;
    return grShow(0);
  }
  gr.groups.splice(gr.at + 1, 0, g);
  gr.hist.push(gr.at);
  grShow(gr.at + 1);
}

async function grSpotCommit(g, keep) {
  const id = st.sid;
  try {
    let r = null;
    // Kept as a pick (also tells the eye rule these eyes were open), or for its feeling.
    const moments = keep.filter((i) => gr.moments.has(i)), picks = keep.filter((i) => !gr.moments.has(i));
    if (picks.length) r = await invoke("set_decisions", { id, idxs: picks, decision: { kind: "selected" } });
    if (moments.length) r = await invoke("decide_group", { id, idxs: moments, keep: moments, moments });
    // The rest: the AI was right. Same decision, now his (taught, and not shown again).
    const by = new Map();
    for (const i of g.idxs) {
      if (gr.keep.has(i)) continue;
      const d = st.verdicts[i].decision, k = JSON.stringify(d);
      if (!by.has(k)) by.set(k, { d, idxs: [] });
      by.get(k).idxs.push(i);
    }
    for (const b of by.values()) r = await invoke("set_decisions", { id, idxs: b.idxs, decision: b.d });
    if (r) applyVerdicts(r);
  } catch (e) {
    return toast(esc(String(e)));
  }
  const h = grSpotLoad();
  h.seen += g.idxs.length;
  h.wrong += keep.length;
  grSpotSave(h);
  if (keep.length) toast(`Đã giữ ${keep.length} tấm AI bỏ nhầm. AI học từ những tấm này.`);
  grNext();
}

function wireGroups() {
  $("btnGroups").onclick = openGroups;
  $("grClose").onclick = closeGroups;
  $("grOk").onclick = grCommit;
  $("grNone").onclick = () => { gr.keep.clear(); grCommit(); };
  $("grMoment").onclick = grMoment;
  $("grSkip").onclick = () => grShow(gr.at + 1);
  $("grSpot").onclick = openSpot;
  $("grPrev").onclick = () => grShow(gr.hist.length ? gr.hist.pop() : gr.at - 1);
  document.addEventListener("keydown", (e) => {
    if ($("groupRev").hidden || e.target.matches("input,select,textarea") || document.querySelector(".modal:not([hidden])")) return;
    if (!$("compare").hidden) return;
    const k = e.key.toLowerCase();
    const g = gr.groups[gr.at];
    if (k === "escape") closeGroups();
    else if (k === "enter" || k === " ") grCommit();
    else if (k === "x") { gr.keep.clear(); gr.moments.clear(); grCommit(); }
    else if (k === "tab") grShow(gr.at + 1);
    else if (k === "backspace") $("grPrev").click();
    else if (k === "arrowright") { gr.focus = Math.min(gr.focus + 1, g.idxs.length - 1); grRender(); }
    else if (k === "arrowleft") { gr.focus = Math.max(gr.focus - 1, 0); grRender(); }
    else if (k === "p") grPick(gr.focus, true);
    else if (k === "m") grMoment();
    else if (k === "k") openSpot();
    else if (k === "c") openCompare(g.idxs.slice(Math.max(0, gr.focus - 1), Math.max(0, gr.focus - 1) + 4));
    else if (/^Digit[1-9]$/.test(e.code)) grPick(+e.code.slice(5) - 1, e.shiftKey);
    else return;
    e.preventDefault();
    e.stopPropagation();
  }, true);
  document.addEventListener("keydown", (e) => {
    if (e.key.toLowerCase() !== "b" || e.ctrlKey || e.metaKey || e.altKey) return;
    if (!$("groupRev").hidden || !$("detail").hidden || !$("compare").hidden || $("results").hidden || e.target.matches("input,select,textarea") || document.querySelector(".modal:not([hidden]), .busy:not([hidden])")) return;
    e.preventDefault();
    openGroups();
  });
}
