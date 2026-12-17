/* ===== js/core.js — 工具与公共基础设施（$/T/api/toast/会话 token/健康统计/属性打标面板）
 * 2026-12-16 批1：自 app.js（4693 行）拆分——机械移动 + 指定修复（主册 §3/§6；归属见批1 manifest）。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

/* ===== 第242轮：i18n 助手（依赖 i18n.js 先加载）===== */
function T(k) { return (window.I18N && window.I18N.t) ? window.I18N.t(k) : k; }
function mediaTypeLabel(t) { return t === "tv" ? T("media.type.tv") : T("media.type.movie"); }
function pluginStateLabel(st) { return st === "STARTED" ? T("state.started") : (st || "-"); }
const $ = id => document.getElementById(id);
let token = localStorage.getItem("hermitix_token") || localStorage.getItem("hermitix.token") || "";


/* ===== 通用：请求与反馈 ===== */
async function api(path, opts) {
  opts = opts || {};
  const headers = Object.assign({"Content-Type": "application/json"}, opts.headers || {});
  if (token) headers["Authorization"] = "Bearer " + token;
  /* E2E 扩面批修复（申报）：原 Object.assign({headers}, opts) 会被 opts.headers 整体覆写合并结果
     ——凡调用方自传 headers（如文档上传 octet-stream）Authorization 即丢失 → 服务端 401「缺少 Authorization 头」。
     修复=合并后的 headers 置于 assign 末位，不可被 opts 覆写。 */
  const resp = await fetch(path, Object.assign({}, opts, { headers }));
  if (resp.status === 401 && token && !opts._retried) {
    if (await tryRefresh()) {
      return api(path, Object.assign({}, opts, {_retried: true}));
    }
  }
  const body = await resp.json().catch(() => ({}));
  return { resp, body };
}
async function tryRefresh() {
  const refresh = localStorage.getItem("hermitix_refresh") || "";
  if (!refresh) { expireSession(); return false; }
  try {
    const resp = await fetch("/api/auth/refresh", {
      method: "POST",
      headers: {"Content-Type": "application/json"},
      body: JSON.stringify({ refresh })
    });
    if (!resp.ok) { expireSession(); return false; }
    const body = await resp.json();
    if (body.data && body.data.access) {
      token = body.data.access;
      localStorage.setItem("hermitix_token", token);
      localStorage.setItem("hermitix.token", token);
      if (body.data.refresh) localStorage.setItem("hermitix_refresh", body.data.refresh);
      return true;
    }
    expireSession();
    return false;
  } catch (e) { expireSession(); return false; }
}
function expireSession() {
  token = "";
  localStorage.removeItem("hermitix_token");
  localStorage.removeItem("hermitix.token");
  localStorage.removeItem("hermitix_refresh");
  localStorage.removeItem("hermitix_user");
  show("login");
  $("loginMsg").textContent = T("登录已过期，请重新登录");
}
function toast(msg, ok = true) {
  const box = $("toastBox");
  if (box && !box.getAttribute("role")) { box.setAttribute("role", "status"); box.setAttribute("aria-live", "polite"); }
  const t = document.createElement("div");
  t.className = "toast" + (ok ? "" : " err");
  t.textContent = msg;
  $("toastBox").appendChild(t);
  setTimeout(() => { t.classList.add("out"); setTimeout(() => t.remove(), 320); }, 3200);
}
function relTime(iso) {
  if (!iso) return "-";
  const t = new Date(iso.replace(" ", "T"));
  if (isNaN(t.getTime())) return String(iso).replace("T", " ").slice(0, 16);
  const diff = Math.max(0, Date.now() - t.getTime());
  const min = Math.floor(diff / 60000);
  /* 2026-12-17 第279轮 FE-01：手搓中文相对时间 → 原生 Intl.RelativeTimeFormat（零依赖；locale 随 I18N.getLang()，渲染时求值天然跟随语言切换）。
     分桶与旧实现等义：<1分钟=刚刚 / <60分钟=分钟 / <24小时=小时 / <30天=天 / ≥30天=日期回落；未来时间经 Math.max(0,…) 钳制 → 归入刚刚桶。
     Intl 无「立刻」形态（0 → "0秒钟后"/"in 0 seconds"，实测），刚刚桶保留双语字面量；numeric:"always" 保证数值输出不被 ICU auto 形态替换。 */
  const lang = (window.I18N && window.I18N.getLang) ? window.I18N.getLang() : "zh-CN";
  if (min < 1) return lang === "en" ? "just now" : "刚刚";
  const rtf = new Intl.RelativeTimeFormat(lang === "en" ? "en" : "zh-CN", { numeric: "always" });
  if (min < 60) return rtf.format(-min, "minute");
  const hr = Math.floor(min / 60);
  if (hr < 24) return rtf.format(-hr, "hour");
  const day = Math.floor(hr / 24);
  if (day < 30) return rtf.format(-day, "day");
  return String(iso).replace("T", " ").slice(0, 10);
}
// 第253轮：把「数组或逗号串」统一成数组（入库侧字段两种形态都可能出现）
function toArr(v) {
  if (Array.isArray(v)) return v.filter(Boolean);
  if (typeof v === "string") return v.split(",").map(s => s.trim()).filter(Boolean);
  return [];
}
function esc(s) {
  return String(s == null ? "" : s)
    .replace(/&/g, "&" + "amp;")
    .replace(/</g, "&" + "lt;")
    .replace(/>/g, "&" + "gt;")
    .replace(/"/g, "&" + "quot;")
    .replace(/'/g, "&" + "#39;");
}
function failMsg(el, text, retryFn) {
  if (!el) return;
  el.textContent = text + " ";
  if (typeof retryFn !== "function") return;
  const b = document.createElement("button");
  b.className = "btn ghost btn-sm"; b.textContent = T("重试");
  b.onclick = retryFn;
  el.appendChild(b);
}

/* ===== 可配置应用标题（品牌）===== */
/* public 端点取服务端配置的标题 → 浏览器标签页 / 顶栏 logo / 登录页品牌 / 关于页描述。
 * 端点公开（登录页未登录态也要显示）；任何失败静默回落 HTML 静态默认标题（Hermitix HTPC）。 */
async function loadAppTitle() {
  try {
    const { resp, body } = await api("/api/public/app-title");
    if (!resp.ok) return;
    const t = (body && body.data && body.data.title) || "";
    if (!t) return;
    document.title = String(t);
    for (const id of ["logoTitle", "loginBrand", "aboutDesc"]) {
      const el = $(id);
      if (el) el.textContent = String(t);
    }
  } catch (e) { /* 静默回落静态默认标题 */ }
}

/* ===== 设置页「应用标题」卡：读当前值（public 端点）+ admin 保存（PUT /api/admin/app-title，app_settings 持久化）。 =====
 * 归属 core 而非 view-settings：view-settings.js 已 793 行（800 行铁律余量不足），本组函数与 loadAppTitle 同族。 */
async function loadAppTitleCard() {
  const input = $("appTitleInput");
  if (!input) return;
  try {
    const { resp, body } = await api("/api/public/app-title");
    if (!resp.ok) return;
    const t = (body && body.data && body.data.title) || "";
    if (t) input.value = t;
  } catch (e) { /* 加载失败留空，不阻塞设置页其余区块 */ }
}
async function saveAppTitle() {
  const input = $("appTitleInput"), msg = $("appTitleMsg");
  const t = input ? input.value.trim() : "";
  if (!t) { if (msg) msg.textContent = T("请填写应用标题"); return; }
  if (msg) msg.textContent = "";
  try {
    const { resp, body } = await api("/api/admin/app-title", { method: "PUT", body: JSON.stringify({ title: t }) });
    if (!resp.ok) throw new Error((body && body.message) || String(resp.status));
    if (msg) msg.textContent = T("标题已保存（重启后仍生效）");
    await loadAppTitle(); // 保存成功后同步刷新品牌位（标签页/logo/登录页/关于页；await 保证刷新完成后再返回）
  } catch (e) {
    if (msg) msg.textContent = T("保存失败：") + (e.message || "");
  }
}

/* ===== 首页：健康与插件（FP-C102）===== */
const METRIC_CHIPS = [
  { check: "vision", key: "photos", label: "图片" },
  { check: "music", key: "tracks", label: "音乐" },
  { check: "book", key: "books", label: "书籍" },
  { check: "docs", key: "documents", label: "文档" },
  { check: "media", key: "mediaItems", label: "视频" }
];
let HEALTH_CACHE = null;
async function healthMetrics() {
  if (HEALTH_CACHE) return HEALTH_CACHE;
  try {
    const { body } = await api("/health");
    HEALTH_CACHE = body || {};
  } catch (e) { return {}; }
  return HEALTH_CACHE;
}
function metricValue(check, key) {
  const h = HEALTH_CACHE || {};
  const checks = (h.data && h.data.checks) || h.checks || {};
  const m = checks[check] && checks[check].metrics || {};
  const v = m[key];
  return typeof v === "number" ? v : null;
}
function statChip(box, label, value, accent) {
  if (!box || value == null) return;
  const d = document.createElement("div");
  d.className = "stat" + (accent ? " accent" : "");
  const b = document.createElement("b"); b.textContent = String(value);
  const s = document.createElement("span"); s.textContent = label;
  d.appendChild(b); d.appendChild(s); box.appendChild(d);
}
async function renderDomainStats(boxId, specs, extras) {
  const box = $("" + boxId);
  if (!box) return;
  await healthMetrics();
  box.innerHTML = "";
  specs.forEach(sp => statChip(box, T(sp.label), metricValue(sp.check, sp.key), !!sp.accent));
  for (const ex of (extras || [])) {
    try { statChip(box, T(ex.label), await ex.load(), !!ex.accent); } catch (e) { /* 单项失败不阻断其他统计 */ }
  }
  if (!box.children.length) {
    const d = document.createElement("div");
    d.className = "stat";
    const b = document.createElement("b"); b.textContent = "-";
    const s = document.createElement("span"); s.textContent = T("统计暂不可用");
    d.appendChild(b); d.appendChild(s); box.appendChild(d);
  }
}
const DOMAIN_STATS = {
  // 第261轮：renderDomainStats 只对 specs 取 health 指标，load 只在 extras 里被调用——
  // 游戏域没有 health 探针指标，三个计数必须放 extras。
  games: {
    specs: [],
    extras: [
      { label: "游戏库", accent: true, load: async () => { const r2 = await api("/api/games?limit=500"); const d = r2.body.data; return Array.isArray(d) ? d.length : ((d && d.total != null) ? d.total : (d && Array.isArray(d.items) ? d.items.length : 0)); } },
      { label: "游戏模板", load: async () => { const r2 = await api("/api/emulators/templates"); return (r2.body.data || []).length; } },
      { label: "游戏目录", load: async () => { const r2 = await api("/api/catalog/packages"); return (r2.body.data || []).length; } },
      { label: "我的设备", load: async () => { const r2 = await api("/api/devices"); return (r2.body.data || []).length; } }
    ]
  },
  photos: {
    specs: [{ check: "vision", key: "photos", label: T("照片"), accent: true }],
    extras: [
      { label: T("相册"), load: async () => { const { body } = await api("/api/vision/albums"); return (body.data || []).length; } },
      { label: T("分类"), load: async () => { const { body } = await api("/api/vision/categories"); return (body.data || []).length; } }
    ]
  },
  music: {
    specs: [{ check: "music", key: "tracks", label: T("曲目"), accent: true }],
    extras: [
      { label: T("艺术家"), load: async () => { const { body } = await api("/api/music/artists"); return (body.data || []).length; } }
    ]
  },
  books: {
    specs: [{ check: "book", key: "books", label: T("书籍"), accent: true }],
    extras: []
  },
  video: {
    specs: [{ check: "media", key: "mediaItems", label: T("视频条目"), accent: true }],
    extras: [
      { label: T("媒体库"), load: async () => { const { body } = await api("/api/libraries"); return Array.isArray(body) ? body.length : (body.data || []).length; } }
    ]
  },
  docs: {
    specs: [{ check: "docs", key: "documents", label: T("文档"), accent: true }],
    extras: []
  },
  learn: {
    specs: [],
    extras: [
      { label: T("卡组"), accent: true, load: async () => { const { body } = await api("/api/learn/decks"); return (body.data || []).length; } },
      { label: T("今日待复习"), load: async () => { const { body } = await api("/api/learn/review"); return (body.data || body.items || []).length; } }
    ]
  }
};
function mkGhostSm(label, fn) {
  const b = document.createElement("button");
  b.type = "button"; b.className = "btn ghost btn-sm"; b.textContent = label; b.onclick = fn;
  return b;
}


/* ===== 属性打标面板（taxonomy Phase2：跨域通用，模态复用）===== */
let TAX_PANEL = { domain: "", itemId: "", mine: {} };
async function openTaxPanel(domain, itemId) {
  TAX_PANEL = { domain: domain, itemId: itemId, mine: {} };
  const el = $("modalBody");
  el.innerHTML = "";
  const { resp: r2, body: b2 } = await api("/api/tax/" + domain + "/items/" + itemId + "/nodes");
  ((r2.ok && b2.data) || []).forEach(id => { TAX_PANEL.mine[id] = true; });
  const { resp: r1, body: b1 } = await api("/api/tax/" + domain + "/dimensions");
  const dims = (r1.ok && b1.data) || [];
  let any = false;
  for (const d of dims) {
    const { resp: r3, body: b3 } = await api("/api/tax/" + domain + "/dimensions/" + d.id + "/nodes");
    const nodes = (r3.ok && b3.data) || [];
    if (!nodes.length) continue;
    any = true;
    const h = document.createElement("div");
    h.style.cssText = "font-weight:600;margin:8px 0 4px;color:var(--color-ink2)";
    h.textContent = d.name;
    el.appendChild(h);
    nodes.forEach(n => {
      const row = document.createElement("label");
      row.style.cssText = "display:flex;align-items:center;gap:6px;padding:2px 0";
      const cb = document.createElement("input");
      cb.type = "checkbox"; cb.value = n.id; cb.checked = !!TAX_PANEL.mine[n.id];
      cb.dataset.was = TAX_PANEL.mine[n.id] ? "1" : "0";
      row.appendChild(cb);
      const s = document.createElement("span"); s.textContent = n.name;
      row.appendChild(s);
      el.appendChild(row);
    });
  }
  if (!any) {
    const none = document.createElement("div");
    none.style.cssText = "color:var(--color-ink3)";
    none.textContent = T("该域暂无属性维度（在对应域「管理」页创建）");
    el.appendChild(none);
  }
  const save = document.createElement("button");
  save.type = "button"; save.className = "btn btn-sm"; save.textContent = T("保存"); save.style.marginTop = "10px";
  save.onclick = () => saveTaxPanel();
  el.appendChild(save);
  openModal();
}
async function saveTaxPanel() {
  const boxes = Array.from($("modalBody").querySelectorAll("input[type=checkbox]"));
  const toLink = boxes.filter(b => b.checked && b.dataset.was !== "1").map(b => b.value);
  const toUnlink = boxes.filter(b => !b.checked && b.dataset.was === "1").map(b => b.value);
  let ok = 0, fail = 0;
  for (const id of toLink) {
    try {
      const { resp } = await api("/api/tax/" + TAX_PANEL.domain + "/items/" + TAX_PANEL.itemId + "/nodes", { method: "POST", body: JSON.stringify({ nodeId: id }) });
      resp.ok ? ok++ : fail++;
    } catch (e) { fail++; }
  }
  for (const id of toUnlink) {
    try {
      const { resp } = await api("/api/tax/" + TAX_PANEL.domain + "/items/" + TAX_PANEL.itemId + "/nodes/" + id, { method: "DELETE" });
      (resp.ok || resp.status === 204) ? ok++ : fail++;
    } catch (e) { fail++; }
  }
  closeModal();
  toast(T("属性已保存（+") + ok + (fail ? T(" 失败 ") + fail : "") + "）", fail === 0);
}

  HX.core = Object.assign(HX.core || {}, {
    T, mediaTypeLabel, pluginStateLabel, api, loadAppTitle, loadAppTitleCard, saveAppTitle,
    tryRefresh, expireSession, toast, relTime,
    toArr, esc, failMsg, healthMetrics,
    metricValue, statChip, renderDomainStats, mkGhostSm,
    openTaxPanel, saveTaxPanel, DOMAIN_STATS, METRIC_CHIPS,
    $,
    __live: {
      token: { get: () => token, set: (x) => { token = x; } }
    }
  });

  /* core 为依赖链首脚本：makePager（分页器实例创建）与 bindAlbumPwModal（即时接线）在加载期需要 $/T，
     故 core 在 IIFE 末尾自暴露自身 API（等价于 app.js 别名表的首行前置）。 */
  for (const k of Object.keys(HX.core)) {
    if (k !== '__live') globalThis[k] = HX.core[k];
  }
  for (const [name, h] of Object.entries(HX.core.__live || {})) {
    Object.defineProperty(globalThis, name, { get: h.get, set: h.set, configurable: true });
  }
})();
