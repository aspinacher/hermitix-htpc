/* ===== 第248轮·CSP 修复：播放器页内联脚本全部外置 =====
 * 根因：media 插件的 CSP 是 script-src 'self'（无 unsafe-inline），
 * 页面上三段内联脚本（hls 地址注入 / i18n T 包装 / 主逻辑）全被浏览器拦下，
 * 导致健康检查/媒体库/播放/转码整页不工作（health 恒显「未连接」）。
 * 修复：内联全部抽到本外部文件（script-src 'self' 允许），CSP 不削弱。
 * hls 离线地址改由服务端注入 <meta name="x-hermitix-hls">（meta 不受 CSP 限制）。
 */

/* 第248轮：i18n.js 只暴露 window.I18N（t/setLang/getLang/apply/dict），
     控制台 app.js 自己定义了全局 T()；播放器页同样调用 T()，必须在此补一个包装，
     否则首条 T() 抛 ReferenceError → 内联脚本整体死亡 → 健康检查/媒体库/播放/转码全废。 */
  window.T = function (k) {
    try {
      return (window.I18N && typeof window.I18N.t === "function") ? window.I18N.t(k) : k;
    } catch (e) { return k; }
  };

// hls.js 离线地址：服务端在 <meta name="x-hermitix-hls"> 注入（仅在 jar 内有 hls.min.js 时）；
// 未注入时回落 CDN。
(function () {
  try {
    var meta = document.querySelector('meta[name="x-hermitix-hls"]');
    if (meta && meta.content) window.__HERMITIX_HLS_URL__ = meta.content;
  } catch (e) {}
})();


"use strict";
const $ = (id) => document.getElementById(id);
const base = window.location.origin;
const state = { token: localStorage.getItem("hermitix.token") || localStorage.getItem("hermitix_token") || "", pairId: null, items: [], selected: -1, timer: null };
// 可配置应用标题（品牌）：public 端点取值；失败保持 HTML 静态默认（Hermitix HTPC）。
let appTitle = "";

// ㊿+39轮：XSS 防护（sec-baseline-audit #1 高危）——titleRaw 完全用户可控
//（POST /api/media body title / PUT /api/media/{id} / 扫描文件名 stem 三条写入面），
// 直拼 innerHTML = 存储型 XSS 可窃 localStorage token → esc() 五实体转义。
function esc(s) {
  return String(s == null ? "" : s)
    .replace(/&/g, "&" + "amp;")
    .replace(/</g, "&" + "lt;")
    .replace(/>/g, "&" + "gt;")
    .replace(/"/g, "&" + "quot;")
    .replace(/'/g, "&" + "#39;");
}
function setStatus(text, isError) {
  const el = $("status");
  el.textContent = text || "";
  el.style.color = isError ? "#ff8484" : "var(--muted)";
}
// 249轮·界面异常修复：播放器空状态占位开关（无源时盖住黑屏+死控件；起播挂载成功后隐藏）
function setVideoPlaceholder(show) {
  const el = $("videoPh");
  if (el) el.style.display = show ? "" : "none";
}
function authHeaders(extra) {
  const h = Object.assign({}, extra || {});
  if (state.token) h["Authorization"] = "Bearer " + state.token;
  return h;
}
async function api(method, path, body, _retried) {
  const opt = { method, headers: authHeaders(body ? { "Content-Type": "application/json" } : {}) };
  if (body) opt.body = JSON.stringify(body);
  const resp = await fetch(base + path, opt);
  // ㊿+31轮：401 -> 用共享 refresh（控制台登录写入 hermitix_refresh）换新 token 后重试一次
  //（_retried 防循环；刷新失败按原 401 抛出，不掩盖）。
  if (resp.status === 401 && !_retried) {
    const refreshed = await tryRefreshToken();
    if (refreshed) return api(method, path, body, true);
  }
  const text = await resp.text();
  let json = null;
  try { json = text ? JSON.parse(text) : null; } catch { json = { raw: text }; }
  if (!resp.ok) {
    const msg = json && (json.message || json.code) ? json.message || json.code : resp.status;
    throw new Error(msg + " (" + resp.status + ")");
  }
  return json;
}
// ㊿+31轮：token 自动刷新（复用控制台登录写入的 hermitix_refresh；refresh 轮换后三键同步落盘）。
async function tryRefreshToken() {
  const refresh = localStorage.getItem("hermitix_refresh") || "";
  if (!refresh) return false;
  try {
    const resp = await fetch(base + "/api/auth/refresh", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ refresh })
    });
    if (!resp.ok) return false;
    const json = await resp.json();
    if (json.data && json.data.access) {
      applyToken(json.data.access, true);
      if (json.data.refresh) {
        localStorage.setItem("hermitix_refresh", json.data.refresh);
      }
      return true;
    }
    return false;
  } catch (e) { return false; }
}
function fmtSize(n) {
  if (!n && n !== 0) return "-";
  const u = ["B", "KB", "MB", "GB", "TB"];
  let i = 0; let v = n;
  while (v >= 1024 && i < u.length - 1) { v /= 1024; i++; }
  return v.toFixed(v >= 100 || i === 0 ? 0 : 1) + " " + u[i];
}
function fmtDuration(sec) {
  if (!sec && sec !== 0) return "-";
  const s = Math.round(sec);
  return Math.floor(s / 60) + ":" + String(s % 60).padStart(2, "0");
}

// 可配置应用标题：引导期拉取一次 → 浏览器标签页 + 页头 h1；连接标签优先用配置标题（第271轮：
// 原「已连接·hermitix-media」为遗留旧名，现跟随配置标题，端点失败回落 /api/health 的 service 字段）。
async function loadAppTitle() {
  try {
    const j = await api("GET", "/api/public/app-title");
    const t = j && j.data && j.data.title;
    if (!t) return;
    appTitle = String(t);
    document.title = appTitle;
    const h1 = $("appTitle");
    if (h1) h1.textContent = appTitle;
  } catch (e) { /* 静默回落静态默认标题 */ }
}

async function checkHealth() {
  try {
    const h = await api("GET", "/api/health");
    // 第248轮：/api/health 实际返回 {status,service,storage}（不含 media/activeTranscodeJobs/tmdbConfigured），
    // 直拼会在标题里显出「undefined」。按字段缺失优雅降级。
    var hSvc = appTitle || h.media || h.service || "";
    var hJobs = (h.activeTranscodeJobs == null) ? "" : h.activeTranscodeJobs;
    var hTxt = T("已连接") + (hSvc ? T(" · ") + hSvc : "") + (hJobs !== "" ? T(" · 转码任务 ") + hJobs : "")
      + (h.tmdbConfigured ? T(" · TMDB 已配置") : (h.tmdbConfigured === false ? T(" · TMDB 未配置") : ""));
    $("health").textContent = hTxt;
    return true;
  } catch (e) {
    $("health").textContent = T("服务不可用：") + e.message;
    return false;
  }
}

function applyToken(token, remember) {
  state.token = token || "";
  if (remember) {
  // ㊿+26轮：双页共享会话——写两键（控制台读 hermitix_token，本页读 hermitix.token）。
  localStorage.setItem("hermitix.token", state.token);
  localStorage.setItem("hermitix_token", state.token);
}
  $("who").textContent = state.token ? T("已登录") : "";
  const logged = !!state.token;
  $("btnRefresh").disabled = !logged;
  // 249轮·界面异常修复：配对登录是「无 token 时登录」的入口（输入框 placeholder 与未登录提示文案均如此引导）；
  // 原 `disabled = !logged` 写反：未登录时被禁（无法配对登录），已登录时反而可用（无意义）。
  $("btnPair").disabled = logged;
  // 249轮·界面异常修复：登录后整组登录表单收起为一行提示+重新展开入口，消除「已登录仍挂登录卡」的观感
  const lf = $("loginForm"), ln = $("loggedInNote");
  if (lf) lf.style.display = logged ? "none" : "";
  if (ln) ln.style.display = logged ? "" : "none";
  $("token").value = logged ? state.token : $("token").value;
  if (logged) { loadCategories(); loadItems(); loadProfiles(); loadFavorites(); }
}

// 把扁平分类数组展开为树形有序条目：同级按 sort、name 排序，子分类缩进（与桌面端一致）
function buildCategoryTree(cats) {
  const byParent = new Map();
  for (const c of cats || []) {
    const key = c.parentId || "";
    if (!byParent.has(key)) byParent.set(key, []);
    byParent.get(key).push(c);
  }
  for (const list of byParent.values()) {
    list.sort((a, b) => (a.sort ?? 100) - (b.sort ?? 100) || String(a.name).localeCompare(String(b.name)));
  }
  const out = [];
  const visited = new Set();
  (function walk(parent, depth) {
    if (depth > 8) return; // 环保护：深度超限剪断
    for (const c of byParent.get(parent) || []) {
      if (visited.has(c.id)) continue;
      visited.add(c.id);
      out.push({ id: c.id, label: "　".repeat(depth) + c.name });
      walk(c.id, depth + 1);
    }
  })("", 0);
  return out;
}

let activeCategoryId = "";
let categoryNodes = [];

async function loadCategories() {
  try {
    const cats = await api("GET", "/api/categories");
    categoryNodes = buildCategoryTree(cats);
    renderCategoryTree();
  } catch (e) { /* 分类加载失败不阻断 */ }
}

// 树形导航：直接复用 buildCategoryTree 的扁平有序结果（label 已按层级用全角空格缩进）
function renderCategoryTree() {
  const box = $("category");
  if (!box) return;
  box.innerHTML = "";
  box.appendChild(categoryItem("", T("全部分类")));
  for (const node of categoryNodes) {
    box.appendChild(categoryItem(node.id, node.label));
  }
  updateCatPath();
}

function categoryItem(id, label) {
  const li = document.createElement("li");
  li.textContent = label;
  li.title = label.trim();
  li.style.cssText = "cursor:pointer;padding:2px 6px;border-radius:4px;white-space:pre;font-size:13px";
  if (id && id === activeCategoryId) li.style.background = "rgba(255,255,255,0.10)";
  li.onclick = function () { activeCategoryId = id; renderCategoryTree(); loadItems(); };
  return li;
}

function updateCatPath() {
  const el = $("catPath");
  if (!el) return;
  if (!activeCategoryId) { el.textContent = T("全部分类"); return; }
  const hit = categoryNodes.filter(function (n) { return n.id === activeCategoryId; })[0];
  el.textContent = hit ? hit.label.trim() : T("已选分类");
}

async function loadItems() {
  if (!state.token) { setStatus(T("请先登录")); return; }
  const cid = activeCategoryId;
  setStatus(T("加载列表…"));
  try {
    const data = await api("GET", "/api/media?page=1&size=50" + (cid ? "&category_id=" + encodeURIComponent(cid) : ""));
    state.items = data.items || [];
    state.selected = -1;
    renderItems();
    setStatus(T("共 ") + data.total + T(" 个条目"));
    // ㊿+28轮：深链定位（控制台条目行「播放」-> /?item=<id>）；只选中不自动起播
    //（起播涉及网络与全屏副作用，交给用户确认）；列表前 50 条未含时如实提示。
    const want = new URLSearchParams(location.search).get("item");
    if (want) {
      const idx = state.items.findIndex(it => it.id === want);
      if (idx >= 0) {
        state.selected = idx;
        renderItems();
        const rows = $("items").querySelectorAll("tr");
        if (rows[idx]) rows[idx].scrollIntoView({ block: "center" });
        setStatus(T("已定位深链条目，点「播放」开始"));
      } else {
        setStatus(T("深链条目不在当前列表（前 50 条）内，请用分类筛选后查找"));
      }
    }
  } catch (e) { setStatus(T("列表加载失败：") + e.message, true); }
}

function renderItems() {
  const tb = $("items");
  tb.innerHTML = "";
  if (!state.items.length) {
    tb.innerHTML = '<tr><td colspan="3" class="muted">该分类下暂无条目</td></tr>';
    $("btnPlay").disabled = true; $("btnTranscode").disabled = true; syncPlayerBar();
    return;
  }
  state.items.forEach((it, i) => {
    const tr = document.createElement("tr");
    tr.className = "item" + (i === state.selected ? " selected" : "");
    tr.innerHTML = '<td>' + esc(it.titleRaw || it.objectKey || it.id) + '</td>'
      + '<td class="muted">' + fmtSize(it.fileSize) + '</td>'
      + '<td class="muted">' + fmtDuration(it.duration) + '</td>';
    tr.onclick = () => { state.selected = i; renderItems(); };
    tr.ondblclick = () => { state.selected = i; playSelected(); };
    tb.appendChild(tr);
  });
  $("btnPlay").disabled = false;
  $("btnTranscode").disabled = false;
  syncPlayerBar();
}

function selected() { return state.items[state.selected] || null; }

// ---------------- 播放韧性：HLS 支持 + 指数退避重试 + 直链失败回落代理 ----------------
// hls.js 默认从 CDN 取；可由服务端页面注入 window.__HERMITIX_HLS_URL__ 指向本机托管副本（NAS 无外网时用）
const HLS_URL = window.__HERMITIX_HLS_URL__ || "https://cdn.jsdelivr.net/npm/hls.js@1/dist/hls.min.js";
let hlsInstance = null;
let hlsLoadPromise = null;
let playState = { url: null, proxy: null, tries: 0, usedProxy: false, suppress: false };

function isHlsUrl(u) { u = u || ""; return u.indexOf(".m3u8") >= 0; }

// 加载 hls.js：失败即返回 null，绝不抛错（降级优先）
function loadHlsOnce(src, timeoutMs) {
  if (hlsLoadPromise) return hlsLoadPromise;
  hlsLoadPromise = new Promise(function (resolve) {
    const s = document.createElement("script");
    let settled = false;
    const done = function (ok) { if (!settled) { settled = true; resolve(ok ? window.Hls : null); } };
    s.src = src; s.async = true;
    s.onload = function () { done(true); };
    s.onerror = function () { done(false); };
    setTimeout(function () { done(false); }, timeoutMs);
    document.head.appendChild(s);
  });
  return hlsLoadPromise;
}

async function ensureHls() {
  if (window.Hls && window.Hls.isSupported && window.Hls.isSupported()) return window.Hls;
  if (window.Hls) return null; // 已加载但本浏览器不支持（如 Safari 走原生）
  return await loadHlsOnce(HLS_URL, 6000);
}

function detachPlayback() {
  const v = $("video");
  playState.suppress = true;
  if (hlsInstance) { try { hlsInstance.destroy(); } catch (e) { } hlsInstance = null; }
  try { v.removeAttribute("src"); } catch (e) { }
}

// 挂载播放源；HLS 优先 hls.js，其次原生支持，最后明确降级提示。返回是否成功挂载
async function attachSource(url, isHls) {
  const v = $("video");
  detachPlayback();
  if (isHls) {
    const Hls = await ensureHls();
    if (Hls) {
      hlsInstance = new Hls({
        enableWorker: true, lowLatencyMode: false, backBufferLength: 30,
        maxBufferLength: 30, maxMaxBufferLength: 120,
        manifestLoadingMaxRetry: 3, levelLoadingMaxRetry: 3, fragLoadingMaxRetry: 4
      });
      hlsInstance.on(Hls.Events.ERROR, function (evt, data) {
        if (data && data.fatal) onPlaybackError(T("HLS 致命错误: ") + (data.details || data.type));
      });
      hlsInstance.loadSource(url);
      hlsInstance.attachMedia(v);
      return true;
    }
    if (v.canPlayType("application/vnd.apple.mpegurl")) { v.src = url; return true; }
    $("playInfo").textContent = T("HLS 播放需要 hls.js；可设置 window.__HERMITIX_HLS_URL__ 指向本机托管的 hls.js，或改用 mp4(faststart) profile。");
    setStatus(T("当前浏览器无法播放 HLS，请改用 mp4(faststart) profile 或桌面客户端"), true);
    return false;
  }
  v.src = url;
  return true;
}

async function startPlayback(useProxy) {
  const v = $("video");
  if (!playState.url) return;
  const target = useProxy && playState.proxy
    ? base + playState.proxy + "?token=" + encodeURIComponent(state.token)
    : playState.url;
  const ok = await attachSource(target, isHlsUrl(target));
  if (!ok) return;
  setVideoPlaceholder(false);
  playState.suppress = false;
  try {
    await v.play();
    playState.tries = 0;
    playState.usedProxy = !!useProxy;
    $("playInfo").textContent = useProxy
      ? T("直链不可用，已回落服务端 Range 代理。")
      : T("默认使用预签名直链；跨域或过期时自动回落服务端 Range 代理。");
  } catch (err) {
    scheduleRetry((err && err.message) ? err.message : String(err));
  }
}

// 指数退避重试（1s/2s/4s，上限 8s）；重试耗尽后回落代理；再失败则明确报错
function scheduleRetry(reason) {
  if (playState.tries >= 3) {
    if (!playState.usedProxy && playState.proxy) {
      playState.tries = 0;
      setStatus(T("重试未成功，回落服务端 Range 代理…"));
      startPlayback(true);
      return;
    }
    setStatus(T("播放失败（已重试并回落）：") + reason, true);
    return;
  }
  playState.tries++;
  const delay = Math.min(1000 * Math.pow(2, playState.tries - 1), 8000);
  setStatus(T("播放中断，第 ") + playState.tries + T(" 次重试将于 ") + delay + T("ms 后进行…"), true);
  setTimeout(function () { startPlayback(playState.usedProxy); }, delay);
}

function onPlaybackError(reason) {
  if (playState.suppress || !playState.url) return;
  scheduleRetry(reason || T("媒体元素错误"));
}

// ---------------- FM-MED-04 Web 续播（媒体域批：起播回读 /api/playback/history 从上次位置续播） ----------------
// 判据=桌面端 hermitix-media session.rs resume_start_secs 纯函数同口径（FM-MED-04）：
//   position<=0 → 从头；duration>0 且 position*10>=duration*9（已看透 ≥90%）→ 从头；其余 → position 续播。
// 服务端无单条目续播查询端点（桌面端 Q-P5 同约束）→ history 列表回读后客户端按 item_id 过滤。
// 铁律「只加控件不改播链」：仅新增 loadedmetadata 监听 + 一次性 seek，attach/retry/proxy/record 零改动。
let resumePending = null;   // {itemId, secs} 待应用的续播目标（null=无）
let resumeApplied = false;  // 本次起播已应用过（重试/连播不重复 seek）

function resumeStartSecs(positionSecs, durationSecs) {
  const pos = Math.floor(Number(positionSecs) || 0);
  if (pos <= 0) return null;
  const dur = Number(durationSecs) || 0;
  if (dur > 0 && pos * 10 >= dur * 9) return null; // 已看透从头播（禁从结尾起播）
  return pos;
}

async function loadResumeTarget(itemId) {
  try {
    const list = await api("GET", "/api/playback/history?limit=200");
    if (!Array.isArray(list)) return null;
    const rec = list.find(r => r && r.itemId === itemId);
    if (!rec) return null;
    return resumeStartSecs(rec.positionSeconds, rec.durationSeconds);
  } catch (e) { return null; } // 回读失败=从头播（诚实降级，不阻断播放）
}

function maybeApplyResume() {
  const v = $("video");
  if (!resumePending || resumeApplied || !v || v.readyState < 1) return; // 元数据未就绪→等 loadedmetadata 再应用
  const secs = resumePending.secs;
  resumeApplied = true;
  try { v.currentTime = secs; } catch (e) { return; }
  setStatus(T("已从 ") + fmtDuration(secs) + T(" 续播"));
}

async function playSelected() {
  const it = selected();
  if (!it) return;
  setStatus(T("获取播放地址…"));
  try {
    const p = await api("POST", "/api/media/" + it.id + "/play");
    playState = { url: p.url, proxy: p.proxy_url || null, tries: 0, usedProxy: false, suppress: false };
    resumePending = null; resumeApplied = false;
    const v = $("video");
    v.preload = "auto";
    v.setAttribute("playsinline", "");
    await startPlayback(false);
    setStatus(T("正在播放：") + (it.titleRaw || it.objectKey));
    loadItemExtras();
    // 续播回读（异步，不阻塞起播）：命中条目 → 记目标；元数据与回读谁先到由 maybeApplyResume 双触发收口
    loadResumeTarget(it.id).then((secs) => {
      if (secs == null) return;
      const cur = selected();
      if (!cur || cur.id !== it.id) return; // 已切条目 → 丢弃在途结果
      resumePending = { itemId: it.id, secs };
      maybeApplyResume();
    });
  } catch (e) { setStatus(T("获取播放地址失败：") + e.message, true); }
}

async function recordPosition(ended) {
  const it = selected();
  const v = $("video");
  if (!it || !v.duration) return;
  try {
    await api("POST", "/api/playback/record", {
      item_id: it.id,
      position_seconds: Math.floor(v.currentTime),
      duration_seconds: Math.floor(v.duration)
    });
    if (ended) setStatus(T("播放结束，进度已记录"));
  } catch (e) { /* 进度上报失败不阻断 */ }
}

async function transcodeSelected() {
  const it = selected();
  if (!it) return;
  const bar = $("tcBar"), fill = bar.firstElementChild;
  bar.style.display = "block"; fill.style.width = "0";
  $("btnTranscode").disabled = true;
  try {
    const prof = currentProfile();
    if (!prof) { setStatus(T("请先选择转码 profile"), true); return; }
    const r = await api("POST", "/api/transcode", { item_id: it.id, profile: prof.id });
    setStatus(T("转码任务已提交：") + r.task_id);
    const started = Date.now();
    const timer = setInterval(async () => {
      try {
        const t = await api("GET", "/api/transcode/" + r.task_id);
        fill.style.width = (t.progress || 0) + "%";
        if (t.status === "done") {
          clearInterval(timer); $("btnTranscode").disabled = false;
          setStatus(T("转码完成：") + (t.outputKey || ""));
        } else if (t.status === "failed") {
          clearInterval(timer); $("btnTranscode").disabled = false;
          setStatus(T("转码失败：") + (t.errorMsg || T("未知原因")), true);
        } else if (Date.now() - started > 5 * 60 * 1000) {
          clearInterval(timer); $("btnTranscode").disabled = false;
          setStatus(T("转码超时，请稍后刷新查看"), true);
        } else {
          setStatus(T("转码中… ") + (t.progress || 0) + "%");
        }
      } catch (e) { clearInterval(timer); $("btnTranscode").disabled = false; setStatus(T("查询转码失败：") + e.message, true); }
    }, 2000);
  } catch (e) {
    $("btnTranscode").disabled = false;
    bar.style.display = "none";
    setStatus(T("提交转码失败：") + e.message, true);
  }
}

async function startPair() {
  setStatus(T("发起扫码配对…"));
  try {
    const p = await api("POST", "/api/auth/pair");
    state.pairId = p.pair_id;
    $("pairBox").style.display = "block";
    $("pairBox").textContent = p.qr_code_data || ("hermitix://pair/" + p.pair_id);
    $("btnBind").disabled = false;
    setStatus(T("等待绑定（60 秒内有效）：手机 App 扫码，或本机点击“模拟手机绑定”"));
    if (state.timer) clearInterval(state.timer);
    state.timer = setInterval(async () => {
      try {
        const r = await api("GET", "/api/auth/pair/" + state.pairId);
        if (r.status === "bound") {
          clearInterval(state.timer); state.timer = null;
          applyToken(r.access_token, true);
          setStatus(T("扫码登录成功"));
        } else if (r.status === "expired") {
          clearInterval(state.timer); state.timer = null;
          setStatus(T("配对已过期，请重新发起"), true);
        }
      } catch { /* 轮询失败忽略，下轮重试 */ }
    }, 2000);
  } catch (e) { setStatus(T("发起配对失败：") + e.message, true); }
}

async function simulateBind() {
  if (!state.pairId) return;
  try {
    await api("POST", "/api/auth/pair/" + state.pairId + "/bind", { user_id: "web" });
    setStatus(T("已绑定，等待轮询取 token…"));
  } catch (e) { setStatus(T("绑定失败：") + e.message, true); }
}

// ---------------- 转码 profile：列出 / 调参 / 新建 / 删除 ----------------
let profiles = [];

function currentProfile() {
  const id = $("profile").value;
  return profiles.find(p => p.id === id || p.name === id) || null;
}

function syncProfileUI() {
  const p = currentProfile();
  const box = $("profileArgs");
  box.value = p ? (p.args || "") : "";
  box.disabled = !p;
  $("btnSaveArgs").disabled = !p;
  $("btnDelProfile").disabled = !p || p.builtin;
  $("btnTranscode").disabled = !p || !selected();
}

async function loadProfiles() {
  if (!state.token) return;
  try {
    const list = await api("GET", "/api/transcode/profiles");
    profiles = Array.isArray(list) ? list : [];
    const sel = $("profile");
    const keep = sel.value;
    sel.innerHTML = "";
    for (const p of profiles) {
      const o = document.createElement("option");
      o.value = p.id;
      o.textContent = p.name + (p.builtin ? "" : " *") + "  [" + p.type + "]";
      sel.appendChild(o);
    }
    if (keep) sel.value = keep;
    sel.disabled = profiles.length === 0;
    $("btnNewProfile").disabled = false;
    syncProfileUI();
  } catch (e) { setStatus(T("加载转码 profile 失败：") + e.message, true); }
}

async function saveProfileArgs() {
  const p = currentProfile();
  if (!p) return;
  try {
    await api("PUT", "/api/transcode/profiles/" + encodeURIComponent(p.id), { args: $("profileArgs").value });
    setStatus(T("已保存 ") + p.name + T(" 的转码参数"));
    await loadProfiles();
  } catch (e) { setStatus(T("保存失败：") + e.message, true); }
}

async function createProfile() {
  const name = prompt(T("新 profile 名称（小写字母/数字/._-，以字母或数字开头）"));
  if (!name) return;
  const type = prompt(T("类型：mp4 | hls | frames"), "mp4");
  if (!type) return;
  const args = prompt(T("ffmpeg 参数（例：-vf scale=-2:720 -c:v libx264 -b:v 2M）"), "") || "";
  try {
    await api("POST", "/api/transcode/profiles", { name: name, type: type, args: args });
    setStatus(T("已新建 profile：") + name);
    await loadProfiles();
  } catch (e) { setStatus(T("新建失败：") + e.message, true); }
}

async function deleteProfile() {
  const p = currentProfile();
  if (!p || p.builtin) return;
  if (!confirm(T("确认删除 profile：") + p.name + " ？")) return;
  try {
    await api("DELETE", "/api/transcode/profiles/" + encodeURIComponent(p.id));
    setStatus(T("已删除 profile：") + p.name);
    await loadProfiles();
  } catch (e) { setStatus(T("删除失败：") + e.message, true); }
}


$("btnUseToken").onclick = () => applyToken($("token").value.trim(), true);
$("btnReopenLogin").onclick = () => {
  $("loginForm").style.display = "";
  $("loggedInNote").style.display = "none";
};
$("btnPair").onclick = startPair;
$("btnBind").onclick = simulateBind;
$("btnRefresh").onclick = loadItems;
$("btnPlay").onclick = playSelected;
$("btnTranscode").onclick = transcodeSelected;
$("profile").onchange = syncProfileUI;
$("btnSaveArgs").onclick = saveProfileArgs;
$("btnNewProfile").onclick = createProfile;
$("btnDelProfile").onclick = deleteProfile;
$("video").addEventListener("loadedmetadata", maybeApplyResume); // FM-MED-04 续播：元数据就绪即应用续播位置
$("video").addEventListener("pause", () => recordPosition(false));
$("video").addEventListener("ended", () => recordPosition(true));
$("video").addEventListener("error", () => onPlaybackError(T("媒体元素错误")));
$("video").addEventListener("stalled", () => { if (playState.url) setStatus(T("网络缓冲不足（stalled），等待恢复…"), true); });

(async function init() {
  loadAppTitle();
  const ok = await checkHealth();
  if (state.token) {
    applyToken(state.token, false);
  } else {
    setStatus(ok ? T("服务已就绪。扫码配对或粘贴 access_token 登录。") : "");
  }
  setInterval(checkHealth, 30000);
})();
