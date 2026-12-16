/* ===== web/player-features.js — 播放器增强特性（fe-batches·video-player 工作包，2026-12-16 拆分）=====
 * 从 player.js（1129 行超 800 行铁律）抽出的特性块：字幕/音轨/跳片头片尾/收藏/倍速/
 * 离线下载/队列/影院模式 + 音轨登记表单（MED-14 用户侧闭环，主会话跟进任务 2）。
 * 加载序：index.html 中必须位于 /static/player.js 之后（本文件定义函数，player.js 的
 * 4 处挂载点——applyToken/renderItems×2/playSelected——在运行时调用；两文件均先于用户交互加载）。
 * 铁律不变：只加控件不改播链。
 */

/* ===== fe-batches·video-player 工作包：播放器增强 UI（2026-12-16）=====
 * 字幕（MED-13）/ 音轨（MED-14）/ 跳片头片尾（MED-25）/ 收藏（MED-05）/
 * 倍速（MED-28）/ 离线下载（MED-22）/ 队列（MED-26）/ 影院模式（MED-18）。
 * 铁律：只加控件不改播链——既有 attach/retry/proxy/record 逻辑零改动；
 * 挂载点仅四处（applyToken 登录后拉收藏 / renderItems 末尾同步控制条 /
 * playSelected 成功后拉条目数据 / 新增 ended 连播与 timeupdate 监听）。
 * 后端契约以实读为准（与任务书差异已回报 lead）：
 *   skip-mark = GET/PUT/DELETE（非 POST）；PUT 仅更新 body 出现的键；
 *   收藏 = POST /api/media/favorites {item_id} + DELETE /api/media/favorites/{itemId}；
 *   字幕「激活」为客户端行为（<track> + 服务端 ?format=vtt 转换）；服务端 PUT 仅改名/语言。
 */
const pui = {
  itemId: "", subs: [], activeSubId: "", tracks: [], selectedTrack: "",
  skipMark: null, favorites: null, theater: false
};

// ---------------- 控制条状态同步（收藏星 / 队列位置 / 按钮可用性）----------------
function setBarEnabled() {
  const has = !!selected();
  $("btnFav").disabled = !has;
  $("btnDownload").disabled = !has;
  const n = state.items.length;
  $("btnPrev").disabled = !has || state.selected <= 0;
  $("btnNext").disabled = !has || state.selected < 0 || state.selected >= n - 1;
  const qi = $("queueInfo");
  qi.textContent = (state.selected >= 0 && n) ? (state.selected + 1) + "/" + n : "-";
  // 249轮·界面异常修复：裸「1/4」无解释——补 title 说明其为当前列表内的选中位置
  qi.title = (state.selected >= 0 && n)
    ? T("列表位置：当前第 ") + (state.selected + 1) + T(" 项，共 ") + n + T(" 项（上一个/下一个在当前列表内跳转）")
    : T("未选中条目");
}
function syncPlayerBar() { setBarEnabled(); syncFavStar(); }

// ---------------- MED-05 收藏 ----------------
async function loadFavorites() {
  if (!state.token) return;
  try {
    const list = await api("GET", "/api/media/favorites");
    pui.favorites = new Set((Array.isArray(list) ? list : []).map(x => x && x.id).filter(Boolean));
  } catch (e) {
    pui.favorites = new Set(); // 收藏加载失败不阻断播放；星标按未收藏降级
  }
  syncFavStar();
}
function isFav(id) { return !!(pui.favorites && pui.favorites.has(id)); }
function syncFavStar() {
  const btn = $("btnFav");
  if (!btn) return;
  const it = selected();
  const on = !!(it && isFav(it.id));
  btn.textContent = on ? "★" : "☆";
  btn.title = on ? T("取消收藏") : T("收藏");
}
async function toggleFavorite() {
  const it = selected();
  if (!it) return;
  const on = isFav(it.id);
  try {
    if (on) {
      await api("DELETE", "/api/media/favorites/" + encodeURIComponent(it.id));
      pui.favorites.delete(it.id);
      setStatus(T("已取消收藏"));
    } else {
      await api("POST", "/api/media/favorites", { item_id: it.id });
      pui.favorites.add(it.id);
      setStatus(T("已收藏"));
    }
  } catch (e) { setStatus(T("收藏操作失败：") + e.message, true); }
  syncFavStar();
}

// ---------------- MED-28 倍速（纯客户端 playbackRate；服务端零依赖）----------------
const RATE_KEY = "hermitix.rate";
const RATE_VALUES = [0.5, 0.75, 1, 1.25, 1.5, 2];
function initRateControl() {
  const sel = $("selRate");
  let saved = 1;
  try { saved = parseFloat(localStorage.getItem(RATE_KEY)) || 1; } catch (e) {}
  sel.value = String(RATE_VALUES.indexOf(saved) >= 0 ? saved : 1);
  applyRate();
  sel.onchange = () => {
    applyRate();
    try { localStorage.setItem(RATE_KEY, sel.value); } catch (e) {}
  };
}
function applyRate() {
  const v = parseFloat($("selRate").value);
  if (v > 0) { try { $("video").playbackRate = v; } catch (e) {} }
}

// ---------------- MED-26 队列（当前列表内 prev/next；视频无服务端队列端点）----------------
function queueJump(delta) {
  const n = state.items.length;
  if (!n || state.selected < 0) return;
  const next = state.selected + delta;
  if (next < 0 || next >= n) return;
  state.selected = next;
  renderItems();
  playSelected();
}

// ---------------- MED-13 字幕 ----------------
function hintDiv(text) {
  const d = document.createElement("div");
  d.className = "hint";
  d.textContent = text;
  return d;
}
async function loadSubtitles() {
  const it = selected();
  if (!it) return;
  pui.subs = [];
  try {
    const list = await api("GET", "/api/media/" + it.id + "/subtitles");
    pui.subs = Array.isArray(list) ? list : [];
  } catch (e) {
    const box = $("subList");
    box.innerHTML = "";
    box.appendChild(hintDiv(T("字幕列表加载失败：") + e.message));
    return;
  }
  renderSubList();
}
function renderSubList() {
  const box = $("subList");
  box.innerHTML = "";
  if (!pui.subs.length) {
    box.appendChild(hintDiv(T("该条目暂无字幕，可上传外挂字幕或提取内嵌字幕")));
    return;
  }
  pui.subs.forEach(sub => {
    const row = document.createElement("div");
    row.className = "sub-row" + (sub.id === pui.activeSubId ? " active" : "");
    const grow = document.createElement("div");
    grow.className = "grow";
    grow.textContent = (sub.label || sub.id) + "（" + (sub.format || "?") + (sub.lang ? " · " + sub.lang : "") + "）";
    row.appendChild(grow);
    if (sub.embedded) {
      const tag = document.createElement("span");
      tag.className = "tag";
      tag.textContent = T("内嵌");
      row.appendChild(tag);
    }
    const canRender = sub.format !== "ass"; // ass 浏览器 <track> 不支持渲染，仅保留登记
    const act = document.createElement("button");
    act.className = "ghost"; act.type = "button";
    act.textContent = sub.id === pui.activeSubId ? T("关闭") : T("激活");
    act.disabled = !canRender;
    if (!canRender) act.title = T("ass 格式浏览器不支持渲染");
    act.onclick = () => { if (sub.id === pui.activeSubId) deactivateSubtitle(); else activateSubtitle(sub); };
    row.appendChild(act);
    const ren = document.createElement("button");
    ren.className = "ghost"; ren.type = "button"; ren.textContent = T("改名");
    ren.onclick = () => renameSubtitle(sub);
    row.appendChild(ren);
    const del = document.createElement("button");
    del.className = "ghost"; del.type = "button"; del.textContent = T("删除");
    del.onclick = () => deleteSubtitle(sub);
    row.appendChild(del);
    box.appendChild(row);
  });
}
function clearDynamicTracks() {
  const v = $("video");
  Array.prototype.slice.call(v.querySelectorAll("track")).forEach(t => {
    if (t.src && String(t.src).indexOf("blob:") === 0) {
      try { URL.revokeObjectURL(t.src); } catch (e) {}
    }
    if (t.remove) t.remove(); else if (t.parentNode) t.parentNode.removeChild(t);
  });
}
async function activateSubtitle(sub) {
  const it = selected();
  if (!it) return;
  try {
    // ?format=vtt：服务端 srt→vtt 转换（MediaSubtitleEndpoints.content）；ass 返回 400，前端已按 canRender 拦截
    const data = await api("GET", "/api/media/" + it.id + "/subtitles/" + sub.id + "?format=vtt");
    const text = data && typeof data.raw === "string" ? data.raw : "";
    if (!text) { setStatus(T("字幕内容为空"), true); return; }
    clearDynamicTracks();
    const url = URL.createObjectURL(new Blob([text], { type: "text/vtt" }));
    const track = document.createElement("track");
    track.kind = "subtitles";
    track.label = sub.label || sub.format || "subtitle";
    if (sub.lang) track.srclang = sub.lang;
    track.default = true;
    track.src = url;
    $("video").appendChild(track);
    pui.activeSubId = sub.id;
    try {
      const tt = $("video").textTracks;
      for (let i = 0; i < tt.length; i++) tt[i].mode = (i === tt.length - 1) ? "showing" : "disabled";
    } catch (e) {}
    setStatus(T("字幕已开启：") + (sub.label || sub.id));
    renderSubList();
  } catch (e) { setStatus(T("字幕加载失败：") + e.message, true); }
}
function deactivateSubtitle() {
  clearDynamicTracks();
  pui.activeSubId = "";
  renderSubList();
  setStatus(T("字幕已关闭"));
}
function cycleSubtitles() {
  if (pui.activeSubId) { deactivateSubtitle(); return; }
  const first = pui.subs.find(s => s.format !== "ass");
  if (first) activateSubtitle(first);
}
async function renameSubtitle(sub) {
  const label = prompt(T("字幕名称"), sub.label || "");
  if (label == null) return;
  const it = selected();
  if (!it) return;
  try {
    await api("PUT", "/api/media/" + it.id + "/subtitles/" + sub.id, { label: label.trim() || null });
    await loadSubtitles();
    setStatus(T("字幕已改名"));
  } catch (e) { setStatus(T("改名失败：") + e.message, true); }
}
async function deleteSubtitle(sub) {
  if (!confirm(T("确认删除字幕「") + (sub.label || sub.id) + T("」？"))) return;
  const it = selected();
  if (!it) return;
  try {
    await api("DELETE", "/api/media/" + it.id + "/subtitles/" + sub.id);
    if (pui.activeSubId === sub.id) deactivateSubtitle();
    await loadSubtitles();
    setStatus(T("字幕已删除"));
  } catch (e) { setStatus(T("删除字幕失败：") + e.message, true); }
}
async function uploadSubtitle() {
  const it = selected();
  if (!it) { setStatus(T("请先选择条目"), true); return; }
  const input = $("subFile");
  const file = input.files && input.files[0];
  if (!file) { setStatus(T("请先选择字幕文件"), true); return; }
  const ext = (file.name.split(".").pop() || "").toLowerCase();
  if (["srt", "vtt", "ass"].indexOf(ext) < 0) { setStatus(T("仅支持 .srt/.vtt/.ass 字幕文件"), true); return; }
  if (file.size > 2 * 1024 * 1024) { setStatus(T("字幕超过 2MiB 上限"), true); return; }
  try {
    const text = await file.text();
    await api("POST", "/api/media/" + it.id + "/subtitles", {
      format: ext,
      content: text,
      label: file.name.replace(/\.[^.]+$/, "") || null
    });
    input.value = "";
    await loadSubtitles();
    setStatus(T("字幕已上传：") + file.name);
  } catch (e) { setStatus(T("字幕上传失败：") + e.message, true); }
}
async function extractEmbeddedSubtitle() {
  const it = selected();
  if (!it) { setStatus(T("请先选择条目"), true); return; }
  const idxRaw = prompt(T("内嵌字幕轨序号（0 起；ffprobe 口径）"), "0");
  if (idxRaw == null) return;
  const idx = parseInt(idxRaw, 10);
  if (isNaN(idx) || idx < 0) { setStatus(T("轨序号须为 ≥0 的整数"), true); return; }
  try {
    await api("POST", "/api/media/" + it.id + "/subtitles/extract", { track_index: idx, format: "srt" });
    await loadSubtitles();
    setStatus(T("内嵌字幕提取完成"));
  } catch (e) {
    // 提取失败的后端固定文案（图形字幕/容器不支持等）随服务端返回透出
    setStatus(T("内嵌字幕提取失败：") + e.message, true);
  }
}

// ---------------- MED-14 音轨（数据面：清单 + 用户偏好；Web 实时切轨不在本批）----------------
async function loadAudioTracks() {
  const it = selected();
  if (!it) return;
  try {
    const data = await api("GET", "/api/media/" + it.id + "/audio-tracks");
    pui.tracks = (data && Array.isArray(data.tracks)) ? data.tracks : [];
    pui.selectedTrack = (data && data.selected) || "";
  } catch (e) {
    const box = $("audioList");
    box.innerHTML = "";
    box.appendChild(hintDiv(T("音轨列表加载失败：") + e.message));
    return;
  }
  renderAudioList();
}
function audioTrackLabel(tr) {
  const parts = [];
  parts.push(tr.label || (T("音轨") + (tr.trackIndex != null ? " " + tr.trackIndex : "")));
  if (tr.language) parts.push(tr.language);
  if (tr.codec) parts.push(tr.codec);
  if (tr.channels) parts.push(tr.channels + T(" 声道"));
  return parts.join(" · ");
}
function renderAudioList() {
  const box = $("audioList");
  box.innerHTML = "";
  if (!pui.tracks.length) {
    box.appendChild(hintDiv(T("该条目暂无音轨登记")));
    return;
  }
  pui.tracks.forEach(tr => {
    const row = document.createElement("div");
    row.className = "audio-row";
    const grow = document.createElement("div");
    grow.className = "grow";
    grow.textContent = audioTrackLabel(tr) + (tr.id === pui.selectedTrack ? "（" + T("当前偏好") + "）" : "");
    row.appendChild(grow);
    if (tr.isDefault) {
      const tag = document.createElement("span");
      tag.className = "tag";
      tag.textContent = T("默认");
      row.appendChild(tag);
    }
    const btn = document.createElement("button");
    btn.className = "ghost"; btn.type = "button";
    btn.textContent = T("选它");
    btn.disabled = tr.id === pui.selectedTrack;
    btn.onclick = () => selectAudioTrack(tr.id);
    row.appendChild(btn);
    box.appendChild(row);
  });
}
async function selectAudioTrack(trackId) {
  const it = selected();
  if (!it) return;
  try {
    await api("PUT", "/api/media/" + it.id + "/audio-tracks/selection", { track_id: trackId });
    pui.selectedTrack = trackId;
    renderAudioList();
    setStatus(T("音轨偏好已保存（Web 端实时切轨待转码派生/客户端路径）"));
  } catch (e) { setStatus(T("音轨选择失败：") + e.message, true); }
}
async function clearAudioPref() {
  const it = selected();
  if (!it) return;
  try {
    await api("PUT", "/api/media/" + it.id + "/audio-tracks/selection", { track_id: null });
    pui.selectedTrack = "";
    renderAudioList();
    setStatus(T("音轨偏好已清除"));
  } catch (e) { setStatus(T("清除偏好失败：") + e.message, true); }
}

// ---------------- MED-14 音轨登记（用户侧闭环；请求形状实读 MediaAudioEndpoints.add：
// track_index/channels 可选非负整数，codec/language/label 文本可空，is_default 布尔）----------------
function pvField(labelText, type, placeholder) {
  const label = document.createElement("label");
  const span = document.createElement("span");
  span.textContent = labelText;
  const input = document.createElement("input");
  input.type = type || "text";
  if (placeholder) input.placeholder = placeholder;
  label.appendChild(span);
  label.appendChild(input);
  return { label, input };
}
function openAudioAddModal() {
  const it = selected();
  if (!it) { setStatus(T("请先选择条目"), true); return; }
  const overlay = document.createElement("div");
  overlay.className = "pv-modal-overlay";
  const box = document.createElement("div");
  box.className = "pv-modal";
  const h = document.createElement("h3");
  h.textContent = T("登记音轨");
  box.appendChild(h);
  const row1 = document.createElement("div");
  row1.className = "row";
  const lang = pvField(T("语言（BCP-47，如 zh-CN；可空）"), "text");
  const label = pvField(T("标签（可空）"), "text");
  row1.appendChild(lang.label); row1.appendChild(label.label);
  const row2 = document.createElement("div");
  row2.className = "row";
  const tidx = pvField(T("轨道序号（可选，≥0 整数）"), "text");
  const ch = pvField(T("声道数（可选，≥0 整数）"), "text");
  const codec = pvField(T("编码（可空，如 aac）"), "text");
  row2.appendChild(tidx.label); row2.appendChild(ch.label); row2.appendChild(codec.label);
  const defWrap = document.createElement("label");
  defWrap.className = "inline";
  const defChk = document.createElement("input");
  defChk.type = "checkbox";
  const defSpan = document.createElement("span");
  defSpan.textContent = T("默认音轨");
  defWrap.appendChild(defChk); defWrap.appendChild(defSpan);
  const ops = document.createElement("div");
  ops.className = "ops";
  const cancel = document.createElement("button");
  cancel.className = "ghost"; cancel.type = "button"; cancel.textContent = T("取消");
  const submit = document.createElement("button");
  submit.type = "button"; submit.textContent = T("提交");
  ops.appendChild(cancel); ops.appendChild(submit);
  box.appendChild(row1); box.appendChild(row2); box.appendChild(defWrap); box.appendChild(ops);
  overlay.appendChild(box);
  document.body.appendChild(overlay);
  lang.input.focus();
  const onKey = (e) => { if (e.key === "Escape") close(); };
  function close() {
    overlay.remove();
    document.removeEventListener("keydown", onKey);
  }
  document.addEventListener("keydown", onKey);
  cancel.onclick = close;
  overlay.addEventListener("click", (e) => { if (e.target === overlay) close(); });
  submit.onclick = async () => {
    const body = {};
    const langV = lang.input.value.trim();
    const labelV = label.input.value.trim();
    const codecV = codec.input.value.trim();
    const tV = tidx.input.value.trim();
    const cV = ch.input.value.trim();
    if (langV) body.language = langV;
    if (labelV) body.label = labelV;
    if (codecV) body.codec = codecV;
    // 客户端守卫镜像服务端校验（MediaAudioEndpoints.add：非负整数）；空串=不传该键
    if (tV !== "") {
      if (!/^\d+$/.test(tV)) { setStatus(T("轨道序号/声道数须为 ≥0 的整数"), true); return; }
      body.track_index = parseInt(tV, 10);
    }
    if (cV !== "") {
      if (!/^\d+$/.test(cV)) { setStatus(T("轨道序号/声道数须为 ≥0 的整数"), true); return; }
      body.channels = parseInt(cV, 10);
    }
    if (defChk.checked) body.is_default = true;
    if (!langV && !labelV && !codecV && tV === "") {
      setStatus(T("请至少填写一项音轨信息"), true); return;
    }
    try {
      await api("POST", "/api/media/" + it.id + "/audio-tracks", body);
      close();
      await loadAudioTracks();
      setStatus(T("音轨已登记"));
    } catch (e) { setStatus(T("音轨登记失败：") + e.message, true); }
  };
}

// ---------------- MED-25 跳片头片尾（标记存服务端；跳过判定在客户端）----------------
async function loadSkipMark() {
  const it = selected();
  if (!it) return;
  pui.skipMark = null;
  try {
    pui.skipMark = await api("GET", "/api/media/" + it.id + "/skip-mark");
  } catch (e) { /* 失败/无标记 → 按无标记处理（诚实降级） */ }
  renderSkipPanel();
}
function fmtMark(v) { return v == null ? T("未设置") : fmtDuration(v); }
function renderSkipPanel() {
  const m = pui.skipMark || {};
  $("skipInfo").textContent = T("片头：") + fmtMark(m.intro_start) + T(" → ") + fmtMark(m.intro_end)
    + T("　片尾：") + fmtMark(m.outro_start) + T(" → ") + fmtMark(m.outro_end);
}
function skipFieldLabel(f) {
  return { intro_start: T("片头起点"), intro_end: T("片头终点"), outro_start: T("片尾起点"), outro_end: T("片尾终点") }[f] || f;
}
async function markSkipAt(field) {
  const it = selected();
  if (!it) return;
  const v = $("video");
  const sec = Math.floor(v.currentTime || 0);
  const body = {};
  body[field] = sec; // PUT 语义：仅更新出现的键（服务端与既有值合并）
  try {
    pui.skipMark = await api("PUT", "/api/media/" + it.id + "/skip-mark", body);
    renderSkipPanel();
    setStatus(T("已记录 ") + skipFieldLabel(field) + T("＝") + sec + T(" 秒"));
  } catch (e) { setStatus(T("标记失败：") + e.message, true); }
}
async function clearSkipMarks() {
  if (!confirm(T("确认清除该条目的全部跳过标记？"))) return;
  const it = selected();
  if (!it) return;
  try {
    await api("DELETE", "/api/media/" + it.id + "/skip-mark");
    pui.skipMark = null;
    renderSkipPanel();
    hideSkipOsd();
    setStatus(T("跳过标记已清除"));
  } catch (e) { setStatus(T("清除标记失败：") + e.message, true); }
}
function hideSkipOsd() {
  const btn = $("skipOsdBtn");
  btn.style.display = "none";
  btn.dataset.target = "";
}
function onTimeUpdateSkip() {
  const v = $("video");
  const m = pui.skipMark;
  const btn = $("skipOsdBtn");
  if (!m || !v.duration) { hideSkipOsd(); return; }
  const t = v.currentTime;
  let target = -1;
  let label = "";
  // 起点终点都在才命中（只记起点不自动跳——不臆造目标点）
  if (m.intro_start != null && m.intro_end != null && t >= m.intro_start && t < m.intro_end) {
    target = m.intro_end;
    label = T("跳过片头 »");
  } else if (m.outro_start != null && t >= m.outro_start && t < v.duration - 1) {
    target = m.outro_end != null ? m.outro_end : v.duration; // 无终点 → 直达结尾（等效跳过片尾）
    label = T("跳过片尾 »");
  }
  if (target < 0) { hideSkipOsd(); return; }
  if ($("chkAutoSkip").checked) {
    try { v.currentTime = target; } catch (e) {}
    hideSkipOsd();
    setStatus(label + T("（自动）"));
    return;
  }
  btn.style.display = "";
  btn.textContent = label;
  btn.dataset.target = String(target);
}

// ---------------- MED-22 离线下载（presign 直链；浏览器原生下载）----------------
async function downloadSelected() {
  const it = selected();
  if (!it) return;
  setStatus(T("生成下载链接…"));
  try {
    const p = await api("POST", "/api/media/" + it.id + "/play"); // 重新取 presign（不复用可能已过期的播放地址）
    if (!p || !p.url) throw new Error(T("play 响应缺少 url"));
    const name = (it.objectKey || it.titleRaw || it.id).split("/").pop() || (it.id + ".download");
    const a = document.createElement("a");
    a.href = p.url;
    a.download = name;
    a.rel = "noopener";
    document.body.appendChild(a);
    a.click();
    a.remove();
    let exp = "";
    if (p.expires_at) {
      const d = new Date(p.expires_at);
      if (!isNaN(d.getTime())) exp = T("，链接有效期至 ") + d.toLocaleTimeString();
    }
    setStatus(T("下载已发起：") + name + exp + T("（跨域直链的文件名由存储端决定）"));
  } catch (e) { setStatus(T("下载失败：") + e.message, true); }
}

// ---------------- MED-18 影院模式（全屏+熄灯+字幕自动增强；音乐让位为原生客户端职责，Web 不适用）----------------
function enterTheater() {
  const w = $("theaterWrap");
  const req = w.requestFullscreen || w.webkitRequestFullscreen;
  if (!req) { setStatus(T("当前浏览器不支持全屏影院模式"), true); return; }
  const p = req.call(w);
  if (p && p.catch) p.catch(() => setStatus(T("进入影院模式失败（浏览器拒绝全屏请求）"), true));
}
function exitTheater() {
  const ex = document.exitFullscreen || document.webkitExitFullscreen;
  if (ex) { const p = ex.call(document); if (p && p.catch) p.catch(() => {}); }
}
function syncTheaterState() {
  const fsEl = document.fullscreenElement || document.webkitFullscreenElement;
  pui.theater = !!fsEl && fsEl === $("theaterWrap");
  const btn = $("btnTheater");
  if (btn) btn.classList.toggle("active", pui.theater);
}
function initTheater() {
  $("btnTheater").onclick = () => {
    const fsEl = document.fullscreenElement || document.webkitFullscreenElement;
    if (fsEl === $("theaterWrap")) { exitTheater(); return; }
    enterTheater();
  };
  $("theaterExit").onclick = exitTheater;
  document.addEventListener("fullscreenchange", syncTheaterState);
  document.addEventListener("webkitfullscreenchange", syncTheaterState);
}

// ---------------- 键盘快捷键（F4 §7.6 口径；video 聚焦时由原生控件处理，避免双重响应）----------------
function initKeys() {
  document.addEventListener("keydown", (e) => {
    const tag = e.target && e.target.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
    const v = $("video");
    if (e.target === v) return; // video 聚焦时原生控件处理按键，避免双重 seek/音量
    if (!v.src && !playState.url) return;
    switch (e.key) {
      case " ":
        e.preventDefault();
        if (v.paused) { const p = v.play(); if (p && p.catch) p.catch(() => {}); } else { v.pause(); }
        break;
      case "ArrowLeft": v.currentTime = Math.max(0, (v.currentTime || 0) - 10); break;
      case "ArrowRight": v.currentTime = Math.min(v.duration || Infinity, (v.currentTime || 0) + 10); break;
      case "ArrowUp": e.preventDefault(); v.volume = Math.min(1, (v.volume || 0) + 0.05); break;
      case "ArrowDown": e.preventDefault(); v.volume = Math.max(0, (v.volume || 0) - 0.05); break;
      case "m": case "M": v.muted = !v.muted; break;
      case "f": case "F": $("btnTheater").click(); break;
      case "c": case "C": cycleSubtitles(); break;
      default:
        if (e.key >= "1" && e.key <= "9" && v.duration) {
          v.currentTime = v.duration * (parseInt(e.key, 10) / 10);
        }
    }
  });
}

// ---------------- 条目增强数据装载（playSelected 成功后调用；先清上一条目状态）----------------
async function loadItemExtras() {
  const it = selected();
  pui.itemId = it ? it.id : "";
  pui.activeSubId = "";
  pui.subs = [];
  pui.tracks = [];
  pui.selectedTrack = "";
  pui.skipMark = null;
  clearDynamicTracks();
  renderSubList();
  renderAudioList();
  renderSkipPanel();
  hideSkipOsd();
  syncFavStar();
  if (!it) return;
  loadSubtitles();
  loadAudioTracks();
  loadSkipMark();
}

// ---------------- 面板开关 ----------------
function togglePanel(id) {
  const el = $(id);
  const open = el.classList.toggle("open");
  if (!open) return;
  if (id === "subPanel") loadSubtitles();
  else if (id === "audioPanel") loadAudioTracks();
  else if (id === "skipPanel") loadSkipMark();
}

// ---------------- 装配（新增事件绑定；上方既有绑定零改动）----------------
$("btnFav").onclick = toggleFavorite;
$("btnPrev").onclick = () => queueJump(-1);
$("btnNext").onclick = () => queueJump(1);
$("btnDownload").onclick = downloadSelected;
$("btnSubs").onclick = () => togglePanel("subPanel");
$("btnAudio").onclick = () => togglePanel("audioPanel");
$("btnSkipMark").onclick = () => togglePanel("skipPanel");
$("btnSubUpload").onclick = uploadSubtitle;
$("btnSubExtract").onclick = extractEmbeddedSubtitle;
$("btnAudioClear").onclick = clearAudioPref;
$("btnAudioAdd").onclick = openAudioAddModal;
$("btnMarkIntroStart").onclick = () => markSkipAt("intro_start");
$("btnMarkIntroEnd").onclick = () => markSkipAt("intro_end");
$("btnMarkOutroStart").onclick = () => markSkipAt("outro_start");
$("btnMarkOutroEnd").onclick = () => markSkipAt("outro_end");
$("btnSkipClear").onclick = clearSkipMarks;
$("skipOsdBtn").onclick = () => {
  const target = parseFloat($("skipOsdBtn").dataset.target || "");
  if (!isNaN(target)) { try { $("video").currentTime = target; } catch (e) {} }
  hideSkipOsd();
};
try { $("chkAutoSkip").checked = localStorage.getItem("hermitix.autoskip") === "1"; } catch (e) {}
$("chkAutoSkip").onchange = () => {
  try { localStorage.setItem("hermitix.autoskip", $("chkAutoSkip").checked ? "1" : "0"); } catch (e) {}
};
$("video").addEventListener("timeupdate", onTimeUpdateSkip);
// 连播（MED-26）：默认开（可见 checkbox 可关）；既有 ended 进度记录监听不受影响
$("video").addEventListener("ended", () => {
  if (!$("chkAutoNext").checked) return;
  const n = state.items.length;
  if (state.selected >= 0 && state.selected < n - 1) {
    setStatus(T("连播下一个…"));
    queueJump(1);
  }
});
initRateControl();
initTheater();
initKeys();
setBarEnabled();
