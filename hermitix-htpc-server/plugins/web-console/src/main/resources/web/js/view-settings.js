/* ===== js/view-settings.js — 设置视图（账户/会话/存储配置/管理配置）
 * 2026-12-16 批1：自 app.js（4693 行）拆分——机械移动 + 指定修复（主册 §3/§6；归属见批1 manifest）。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

let SP_EDIT_ID = null;

/* 信封解包助手：宿主 HttpResponseImpl.json 统一包 {code,message,data,traceId}（Envelope.ok，全插件一致，CDP live 实证）——数据字段一律 body.data.X；兼容裸对象（先例 /health 第250轮）；错误消息 res.body.message 在信封顶层不解包（fmErr 保持）。 */
function apiData(res) { const b = (res && res.body) || {}; return (b && b.data) ? b.data : b; }

async function loadStorageProfiles() {
  const tb = document.querySelector("#storageTable tbody"); const empty = $("storageEmpty");
  const msg = $("spMsg"); if (msg) msg.textContent = "";
  if (!tb) return;
  tb.innerHTML = "";
  let res;
  try { res = await api("/api/storage/profiles"); }
  catch (e) {
    const tr = document.createElement("tr"); const td = document.createElement("td");
    td.colSpan = 7; td.textContent = T("需要管理员权限或暂不可用：") + (e.message || ""); td.style.color = "var(--color-anno)";
    tr.appendChild(td); tb.appendChild(tr); return;
  }
  const list = apiData(res).profiles || []; // 信封修复：data.profiles（宿主统一包 {code,data}）
  if (empty) empty.classList.toggle("hide", list.length > 0);
  for (const p of list) {
    const tr = document.createElement("tr");
    const c = (t) => { const td = document.createElement("td"); td.textContent = t; tr.appendChild(td); return td; };
    c(p.name || "-");
    c(spScopeLabel(p.scope)); // fm-console-ui 批：完整 pluginId 作用域→友好域名（全局/图片域/…）
    c(p.publicEndpoint || p.endpoint || "-");
    c(p.bucket || "-");
    const cred = document.createElement("td");
    cred.textContent = (p.accessKey === "***" || p.secretKey === "***") ? T("已设置（不可读）") : T("未设置");
    cred.style.color = "var(--color-ink3)";
    tr.appendChild(cred);
    const st = document.createElement("td");
    const b = document.createElement("span");
    b.className = "badge " + (p.enabled ? "ok" : "bad");
    b.textContent = p.enabled ? T("启用") : T("停用");
    st.appendChild(b); tr.appendChild(st);
    const ops = document.createElement("td"); ops.style.whiteSpace = "nowrap";
    const mk = (label, act, id) => { const btn = document.createElement("button"); btn.type = "button"; btn.className = "btn ghost btn-sm"; btn.textContent = label; btn.dataset.act = act; btn.dataset.id = id; btn.style.marginRight = "4px"; ops.appendChild(btn); };
    mk("编辑", "sp-edit", p.id); mk("测试", "sp-test", p.id); mk("删除", "sp-delete", p.id);
    tr.appendChild(ops);
    tb.appendChild(tr);
  }
}

function storageFormValues() {
  return {
    name: ($("spName") || {}).value || "",
    scope: ($("spScope") || {}).value || "global",
    endpoint: ($("spEndpoint") || {}).value || "",
    publicEndpoint: ($("spPublic") || {}).value || "",
    bucket: ($("spBucket") || {}).value || "",
    region: ($("spRegion") || {}).value || "",
    accessKey: ($("spAccess") || {}).value || "",
    secretKey: ($("spSecret") || {}).value || "",
    pathStyle: true,
    enabled: true
  };
}

function storageFormReset() { SP_EDIT_ID = null; ["spName","spEndpoint","spPublic","spBucket","spRegion","spAccess","spSecret"].forEach(k => { const el = $(k); if (el) el.value = ""; }); }

async function saveStorageProfile(id) {
  const msg = $("spMsg");
  const v = storageFormValues();
  if (!v.name || !v.endpoint || !v.bucket) { if (msg) msg.textContent = T("名称/端点/存储桶必填"); return; }
  if (msg) msg.textContent = "";
  /* E2E 扩面批修复（申报）：①编辑态 SP_EDIT_ID 此前从未被消费——shell ACTIONS sp-create 恒传 null，
     editStorageProfile 承诺的「点保存按钮即保存修改」落空（实测：编辑+保存→POST 重复名 422）；
     修复=id 缺省回落 SP_EDIT_ID（编辑态→PUT）。②原实现不查 resp.ok——失败（422 等）也显「已新建」
     并 storageFormReset 冲掉用户输入；修复=失败显服务端 message 且保留表单。 */
  const targetId = id != null ? id : SP_EDIT_ID;
  const method = targetId ? "PUT" : "POST";
  const path = targetId ? "/api/storage/profiles/" + targetId : "/api/storage/profiles";
  try {
    const res = await api(path, { method, body: JSON.stringify(v) });
    if (res.resp.ok) {
      if (msg) msg.textContent = (targetId ? T("已保存修改 ") : T("已新建 ")) + (apiData(res).name || "");
      storageFormReset();
      loadStorageProfiles();
    } else {
      if (msg) msg.textContent = ((res.body && res.body.message) || T("保存失败")) + " (HTTP " + res.resp.status + ")";
    }
  } catch (e) {
    if (msg) msg.textContent = T("保存失败：") + (e.message || "");
  }
}

function editStorageProfile(id) {
  const rows = Array.from(document.querySelectorAll("#storageTable tbody tr"));
  // 数据已在表格中，重新拉一次拿表单所需值
  api("/api/storage/profiles").then((res) => {
    const p = (apiData(res).profiles || []).find(x => x.id === id);
    if (!p) { const m = $("spMsg"); if (m) m.textContent = T("配置不存在"); return; }
    SP_EDIT_ID = id;
    $("spName").value = p.name || "";
    $("spScope").value = spScopeFull(p.scope); // fm-console-ui 批：历史短名 scope 兼容映射为完整 pluginId 形态
    $("spEndpoint").value = p.endpoint || "";
    $("spPublic").value = (p.publicEndpoint && p.publicEndpoint !== p.endpoint) ? p.publicEndpoint : "";
    $("spBucket").value = p.bucket || "";
    $("spRegion").value = p.region || "";
    $("spAccess").value = "";
    $("spSecret").value = "";
    const m = $("spMsg"); if (m) m.textContent = T("已载入「") + p.name + T("」，密钥留空表示不变；改完点「新建配置」位置的保存按钮即保存修改");
  }).catch(() => { const m = $("spMsg"); if (m) m.textContent = T("加载失败"); });
}

async function deleteStorageProfile(id) {
  const msg = $("spMsg");
  if (!(await Dialog.confirm({ message: T("确认删除该存储配置？被空间引用的配置会删除失败。"), danger: true }))) return;
  try {
    await api("/api/storage/profiles/" + id, { method: "DELETE" });
    if (msg) msg.textContent = T("已删除");
    loadStorageProfiles();
  } catch (e) {
    if (msg) msg.textContent = T("删除失败：") + (e.message || "");
  }
}

async function testStorageProfile(id) {
  const msg = $("spMsg");
  if (msg) msg.textContent = T("测试中…");
  try {
    const res = await api("/api/storage/profiles/" + id + "/test", { method: "POST" });
    /* E2E 扩面批修复（申报）：原实现不查 resp.ok——非 2xx（如死端点 422「连接失败: …」）也显示
       「连接成功：OK」，误导用户。i18n 键「连接失败：」早已在词典（en: Connection failed）却从未被使用。
       修复=成功/失败分路：成功显 result，失败显服务端 message（或 HTTP 码）。 */
    if (res.resp.ok) msg.textContent = T("连接成功：") + (apiData(res).result || "OK");
    else msg.textContent = T("连接失败：") + ((res.body && res.body.message) || ("HTTP " + res.resp.status));
  } catch (e) {
    if (msg) msg.textContent = T("连接失败：") + (e.message || "");
  }
}

async function loadAdminConfig() {
  const list = $("adminConfigList"); const msg = $("cfgMsg");
  if (!list) return;
  if (msg) msg.textContent = "";
  list.innerHTML = "";
  let res;
  try { res = await api("/api/admin/config"); }
  catch (e) {
    const d = document.createElement("div"); d.textContent = T("需要管理员权限或加载失败：") + (e.message || ""); d.style.color = "var(--color-anno)";
    list.appendChild(d); return;
  }
  const keys = apiData(res).keys || {};
  const writeOnly = new Set(apiData(res).writeOnly || []);
  const names = Object.keys(keys).sort();
  if (!names.length) { list.textContent = T("(暂无配置键)"); return; }
  for (const k of names) {
    const dt = document.createElement("dt"); dt.textContent = k + (writeOnly.has(k) ? T(" (只写)") : "");
    const dd = document.createElement("dd"); dd.textContent = writeOnly.has(k) ? T("***(不可读)") : String(keys[k]);
    list.appendChild(dt); list.appendChild(dd);
  }
  const cfgNote = apiData(res).note;
  if (cfgNote && msg) msg.textContent = cfgNote;
}

async function saveAdminConfig() {
  const kEl = $("cfgKey"), vEl = $("cfgValue"), msg = $("cfgMsg");
  const k = kEl ? kEl.value.trim() : ""; const v = vEl ? vEl.value : "";
  if (!k) { if (msg) msg.textContent = T("请填写配置键"); return; }
  if (msg) msg.textContent = "";
  try {
    const res = await api("/api/admin/config", { method: "PUT", body: JSON.stringify({ values: { [k]: v } }) });
    if (msg) msg.textContent = T("已保存 ") + (apiData(res).count || 1) + T(" 项(重启失效;密钥不回显)");
    if (vEl) vEl.value = "";
    loadAdminConfig();
  } catch (e) {
    if (msg) msg.textContent = T("保存失败：") + (e.message || "");
  }
}

async function renderSettings() {
  const acc = $("settingsAccount"), ses = $("settingsSession"), srv = $("settingsServer");
  if (!acc || !ses || !srv) return;
  const u = localStorage.getItem("hermitix_user") || "(未知)";
  const tok = localStorage.getItem("hermitix_token") ? T("settings.tokenPresent") : T("settings.tokenMissing");
  const ref = localStorage.getItem("hermitix_refresh") ? T("settings.tokenPresent") : T("settings.tokenMissing");
  acc.innerHTML = "";
  ses.innerHTML = "";   // 第242轮修正：原代码只清 acc，导致每次渲染向 settingsSession/settingsServer 追加剧行（语言切换/重复打开设置页时中英行叠加）
  srv.innerHTML = "";
  kvRow(acc, T("用户名"), u);
  kvRow(ses, T("settings.accessToken"), tok);
  kvRow(ses, T("settings.refreshToken"), ref);
  try {
    // 第250轮·审计发现「插件数=0」：/health 的响应是 {code,data,traceId} 信封，
    // 原代码直接读 body.status/body.plugins 全落在信封层 → 整体状态/就绪/插件数/已启动全显示 "-"/0。
    // 这里统一解包（同时兼容裸对象，防止其他插件端点不带信封）。
    const { body } = await api("/health");
    const hd = (body && body.data) ? body.data : (body || {});
    kvRow(srv, T("health.status"), hd.status || "-");
    try {
      const st = await api("/api/health");
      const sd = (st.body && st.body.data) ? st.body.data : (st.body || {});
      kvRow(srv, T("对象存储端点"), sd && sd.storage ? sd.storage : T("不可用"));
    } catch (e) {
      kvRow(srv, T("对象存储端点"), T("不可用"));
    }
    kvRow(srv, T("health.readiness"), hd.readiness || "-");
    const plugins = hd.plugins || [];
    kvRow(srv, T("插件数"), String(plugins.length));
    kvRow(srv, T("settings.pluginStarted"), String(plugins.filter(p => p.state === "STARTED").length));
    loadAdminConfig();
    loadAppTitleCard();
    // 第251轮·审计实证：原 renderSettings 从不调 loadStorageProfiles → 打开设置页时
    // 对象存储表只有表头、空态也隐藏（两者都没渲染），用户看到「光板表头」。
    loadStorageProfiles();
    /* fm-console-ui 批（fe-batches 工作包8）：spScope 完整 pluginId 修正 + FM 管理台入口 + 域绑定分区（三者均幂等，既有区块零改动） */
    fixSpScopeOptions();
    fmInjectEntry();
    renderDomainBindings();
  const pt = $("settingsPluginTable");
    if (pt) {
      const tb = pt.querySelector("tbody");
      tb.innerHTML = "";
      plugins.slice().sort((a, b) => String(a.id).localeCompare(String(b.id))).forEach(p => {
        const tr = document.createElement("tr");
        const t1 = document.createElement("td"); t1.textContent = p.id || "-";
        const t2 = document.createElement("td"); t2.textContent = p.version || "-";
        const t3 = document.createElement("td");
        const b = document.createElement("span");
        const started = p.state === "STARTED";
        b.className = "badge " + (started ? "ok" : "bad");
        b.textContent = p.state === "STARTED" ? T("state.started") : (p.state || "-");
        t3.appendChild(b);
        tr.appendChild(t1); tr.appendChild(t2); tr.appendChild(t3);
        tb.appendChild(tr);
      });
      if (!plugins.length) {
        const tr = document.createElement("tr");
        const td = document.createElement("td");
        td.colSpan = 3;
        td.textContent = T("无插件数据");
        tr.appendChild(td);
        tb.appendChild(tr);
      }
    }
  } catch (e) {
    srv.innerHTML = "";
    kvRow(srv, T("状态"), T("加载失败"));
  }
}
function kvRow(box, k, v) {
  const dt = document.createElement("dt"); dt.textContent = k;
  const dd = document.createElement("dd"); dd.textContent = v == null ? "-" : String(v);
  box.appendChild(dt); box.appendChild(dd);
}

// 第233轮：把存储配置填进相册创建表单（non-admin 时静默不可用，不阻塞相册创建）
// 第234轮：通用存储选项填充（相册/媒体库/卡组共用；non-admin 静默降级）
async function fillStorageSelect(selId) {
  const sel = $(selId);
  if (!sel) return;
  const keep = sel.value;
  sel.innerHTML = '<option value="">' + T("默认存储（继承全局/域配置）") + '</option>';
  try {
    const res = await api("/api/storage/profiles");
    for (const p of apiData(res).profiles || []) {
      if (!p.enabled) continue;
      const o = document.createElement("option");
      o.value = p.id;
      o.textContent = p.name + "（" + spScopeLabel(p.scope) + " · " + (p.bucket || "") + "）"; // fm-console-ui 批：作用域友好标签统一
      sel.appendChild(o);
    }
    if (keep) sel.value = keep;
  } catch (e) { /* 非管理员：仅默认项 */ }
}

/* ===== fm-console-ui 批（fe-batches 工作包8，2026-12-16；含信封修复轮）=====
 * ① spScope 修正（index.html 冻结→渲染期改写短名为完整 pluginId，对齐 COM-03 七域）；② 设置页「域绑定」分区（IA §9.6/bindings）；
 * ③ FM 文件管理台 overlay（storage 域 17 路由 admin-only：浏览/整理/回收站/容量/传输凭证/元数据 refs 保护）。形态：index.html 冻结→全 JS 动态生成，overlay=全视口 fixed 层（先例 fe-photos 放映），z-index 45（#modal 50 下→Dialog/Modal 可叠加）；契约=plugins/storage fm 包（401/403 透传降级）；全部响应数据经 apiData 信封解包（body.data.X）。 */

/* ---- 域常量（对齐 StorageBindingEndpoints.BOUND_DOMAINS：7 域，顺序=响应顺序） ---- */
const SP_DOMAINS = [
  { plugin: "media-plugin", label: "视频域" },
  { plugin: "music-plugin", label: "音乐域" },
  { plugin: "vision-plugin", label: "图片域" },
  { plugin: "book-plugin", label: "书籍域" },
  { plugin: "docs-plugin", label: "文档域" },
  { plugin: "learn-plugin", label: "学习域" },
  { plugin: "storage-plugin", label: "存储域" },
];
/* 历史短名 → 完整 pluginId（读侧兼容映射；数据面已由 com03 批订正，dev01 留有 storage_profile_bak_265 备份） */
const SP_SHORT = { vision: "vision-plugin", media: "media-plugin", music: "music-plugin", book: "book-plugin", docs: "docs-plugin", learn: "learn-plugin", storage: "storage-plugin" };
function spDomainLabel(plugin) {
  const d = SP_DOMAINS.find(x => x.plugin === plugin);
  return d ? T(d.label) : String(plugin || "-");
}
function spScopeFull(scope) {
  const s = String(scope == null ? "" : scope);
  if (!s.startsWith("domain:")) return s || "global";
  const tail = s.slice(7);
  return "domain:" + (SP_SHORT[tail] || tail);
}
function spScopeLabel(scope) {
  const s = String(scope == null ? "" : scope);
  if (!s || s === "global") return T("全局");
  if (s.startsWith("domain:")) return spDomainLabel(SP_SHORT[s.slice(7)] || s.slice(7));
  return s;
}
/* spScope 下拉修正：渲染期重写 options（保留 data-i18n 供语言切换重译）；幂等。 */
function fixSpScopeOptions() {
  const sel = $("spScope");
  if (!sel) return;
  const keep = spScopeFull(sel.value);
  sel.innerHTML = "";
  const mk = (value, labelKey) => { const o = document.createElement("option"); o.value = value; o.setAttribute("data-i18n", labelKey); o.textContent = T(labelKey); sel.appendChild(o); };
  mk("global", "全局（默认）");
  SP_DOMAINS.forEach(d => mk("domain:" + d.plugin, d.label));
  sel.value = Array.from(sel.options || []).some(o => o.value === keep) ? keep : "global";
}

/* ---- 域绑定分区（IA §9.6）：注入「对象存储」卡之后；非 admin 401/403 → 降级提示行 + 隐藏 FM 入口 ---- */
let BIND_CARD = null;
let FM_ENTRY_BTN = null;
function fmBindNote(tbody, text) {
  const tr = document.createElement("tr"); const td = document.createElement("td");
  td.colSpan = 5; td.textContent = text; td.style.color = "var(--color-anno)";
  tr.appendChild(td); tbody.appendChild(tr);
}
function fmHideEntry() { if (FM_ENTRY_BTN && FM_ENTRY_BTN.classList) FM_ENTRY_BTN.classList.add("hide"); }
async function renderDomainBindings() {
  const host = $("storageCard");
  if (!host || !host.parentNode) return;
  if (!BIND_CARD) {
    BIND_CARD = document.createElement("div");
    BIND_CARD.className = "card";
    BIND_CARD.id = "domainBindingsCard";
    const anchor = $("adminConfigCard");
    if (anchor && anchor.parentNode === host.parentNode && host.parentNode.insertBefore) host.parentNode.insertBefore(BIND_CARD, anchor);
    else if (host.parentNode.appendChild) host.parentNode.appendChild(BIND_CARD);
    else return;
  }
  BIND_CARD.innerHTML = "";
  const h2 = document.createElement("h2"); h2.textContent = T("域绑定"); BIND_CARD.appendChild(h2);
  const hint = document.createElement("div"); hint.className = "msg"; hint.style.marginBottom = "8px";
  hint.textContent = T("每域当前生效的存储配置：域级优先，全局兜底；密钥只写不读。");
  BIND_CARD.appendChild(hint);
  const wrap = document.createElement("div"); wrap.className = "table-wrap"; BIND_CARD.appendChild(wrap);
  const tb = document.createElement("table"); wrap.appendChild(tb);
  const hr = document.createElement("tr");
  [T("域"), T("生效配置"), T("作用域"), T("默认"), T("操作")].forEach(k => { const th = document.createElement("th"); th.textContent = k; hr.appendChild(th); });
  const thead = document.createElement("thead"); thead.appendChild(hr); tb.appendChild(thead);
  const tbody = document.createElement("tbody"); tb.appendChild(tbody);
  let res;
  try { res = await api("/api/storage/profiles/bindings"); }
  catch (e) { fmBindNote(tbody, T("需要管理员权限或暂不可用：") + (e.message || "")); fmHideEntry(); return; }
  if (!res.resp.ok) {
    if (res.resp.status === 401 || res.resp.status === 403) fmHideEntry(); // admin-only：非 admin 隐藏 FM 入口（降级提示保留）
    fmBindNote(tbody, T("需要管理员权限或暂不可用：") + fmErr(res));
    return;
  }
  const rows = apiData(res).bindings || []; // 信封修复：data.bindings（CDP live 实证）
  if (!rows.length) { fmBindNote(tbody, T("暂无域绑定数据")); return; }
  for (const b of rows) {
    const tr = document.createElement("tr");
    const c = (t) => { const td = document.createElement("td"); td.textContent = t; tr.appendChild(td); return td; };
    c(spDomainLabel(b.domain));
    c(b.profileName || "-");
    const sc = c("");
    if (b.scope === "domain" || b.scope === "global") {
      const badge = document.createElement("span");
      badge.className = "badge " + (b.scope === "global" ? "ok" : "");
      badge.textContent = b.scope === "global" ? T("全局") : T("域级");
      sc.appendChild(badge);
    } else sc.textContent = T("未绑定");
    c(b.isDefault ? "✓" : "-");
    const ops = document.createElement("td"); ops.style.whiteSpace = "nowrap";
    ops.appendChild(fmBtn(T("新建域级配置"), () => fmPrefillDomainScope(b.domain)));
    tr.appendChild(ops);
    tbody.appendChild(tr);
  }
}
/* 「新建域级配置」入口：预填既有存储表单 scope（完整 pluginId）并聚焦，走既有 POST /api/storage/profiles 流程 */
function fmPrefillDomainScope(domain) {
  fixSpScopeOptions();
  const sel = $("spScope");
  if (sel) sel.value = "domain:" + domain;
  const m = $("spMsg");
  if (m) m.textContent = T("已预填域级作用域：") + "domain:" + domain + T("，填写端点/存储桶/凭据后点「新建配置」。");
  const name = $("spName");
  if (name && name.focus) { name.focus(); if (name.scrollIntoView) name.scrollIntoView({ block: "center" }); }
}
/* FM 入口按钮：注入「对象存储」卡标题后（设置页为唯一可写挂载点；前端无本地角色位 → 点击时探测，非 admin 401/403 降级提示） */
function fmInjectEntry() {
  const card = $("storageCard");
  if (!card) return;
  if (FM_ENTRY_BTN && FM_ENTRY_BTN.parentNode) return;
  FM_ENTRY_BTN = document.createElement("button");
  FM_ENTRY_BTN.type = "button"; FM_ENTRY_BTN.className = "btn btn-sm";
  FM_ENTRY_BTN.setAttribute("data-i18n", "文件管理台"); FM_ENTRY_BTN.textContent = T("文件管理台");
  FM_ENTRY_BTN.onclick = () => openFmConsole();
  const h2 = card.querySelector("h2");
  if (h2 && h2.parentNode && h2.parentNode.insertBefore) h2.parentNode.insertBefore(FM_ENTRY_BTN, h2.nextSibling);
  else if (card.appendChild) card.appendChild(FM_ENTRY_BTN);
}

/* ---- FM 文件管理台 overlay（全视口动态 DOM；z-index 45 < #modal 50） ---- */
let FM = null;
function fmEl(tag, css, text) { const e = document.createElement(tag); if (css) e.style.cssText = css; if (text != null) e.textContent = text; return e; }
function fmBtn(label, fn, cls) { const b = document.createElement("button"); b.type = "button"; b.className = cls || "btn ghost btn-sm"; b.textContent = label; b.onclick = fn; return b; }
function fmSize(n) {
  if (n == null || isNaN(Number(n))) return "-";
  const u = ["B", "KB", "MB", "GB", "TB"]; let i = 0, v = Number(n);
  while (v >= 1024 && i < u.length - 1) { v /= 1024; i += 1; }
  return (i === 0 ? String(Math.round(v)) : v.toFixed(1)) + " " + u[i];
}
function fmExt(name) { const s = String(name == null ? "" : name); const i = s.lastIndexOf("."); return i > 0 ? s.slice(i + 1).toLowerCase() : "-"; }
function fmQs(obj) {
  const p = [];
  for (const k of Object.keys(obj || {})) { const v = obj[k]; if (v != null && v !== "") p.push(encodeURIComponent(k) + "=" + encodeURIComponent(v)); }
  return p.length ? "?" + p.join("&") : "";
}
function fmErr(res) { return ((res && res.body && res.body.message) || ("HTTP " + (res && res.resp ? res.resp.status : "?"))); }
async function openFmConsole() {
  if (FM) return; // 幂等：已打开则忽略
  let res;
  try { res = await api("/api/file/buckets"); }
  catch (e) { toast(T("需要管理员权限或暂不可用：") + (e.message || ""), false); return; }
  if (!res.resp.ok) { toast(T("需要管理员权限或暂不可用：") + fmErr(res), false); return; } // 401/403 透传降级
  const buckets = apiData(res).buckets || []; // 信封修复：data.buckets（CDP live 实证）
  if (!buckets.length) { toast(T("暂无可用存储配置，请先在上方「对象存储」新建"), false); return; }
  const def = buckets.find(b => b.isDefault) || buckets[0];
  const root = fmEl("div", "position:fixed;inset:0;z-index:45;background:var(--color-bg);display:flex;flex-direction:column;color:var(--color-ink2)");
  root.setAttribute("role", "dialog"); root.setAttribute("aria-label", T("文件管理台"));
  const head = fmEl("div", "display:flex;align-items:center;gap:8px;padding:10px 14px;background:var(--color-pane);border-bottom:1px solid var(--color-border);flex-wrap:wrap");
  head.appendChild(fmEl("b", "font-size:15px;color:var(--color-ink)", T("文件管理台")));
  const tabs = {};
  const mkTab = (key, label) => { const b = fmBtn(label, () => fmSwitchTab(key)); tabs[key] = b; head.appendChild(b); };
  mkTab("browse", T("浏览")); mkTab("trash", T("回收站")); mkTab("usage", T("容量"));
  head.appendChild(fmBtn("✕ " + T("关闭"), closeFmConsole));
  root.appendChild(head);
  const bodyWrap = fmEl("div", "flex:1 1 auto;min-height:0;display:flex;flex-direction:column;padding:10px 14px;overflow:auto");
  const panels = {
    browse: fmEl("div", "display:flex;flex-direction:column;gap:8px;flex:1 1 auto;min-height:0"),
    trash: fmEl("div", "display:none"),
    usage: fmEl("div", "display:none"),
  };
  bodyWrap.appendChild(panels.browse); bodyWrap.appendChild(panels.trash); bodyWrap.appendChild(panels.usage);
  root.appendChild(bodyWrap);
  if (!document.body.appendChild) return;
  document.body.appendChild(root);
  FM = { root, panels, tabs, tab: "browse", buckets, profileId: def.profileId, bucket: def.bucket || "", prefix: "", delimiter: "/", markers: [], nextMarker: null, nameFilter: "", typeFilter: "", sortBy: "name", sortOrder: "asc", seq: 0 };
  fmBuildBrowse();
  fmSyncTabs();
  FM.onKey = (ev) => { if (ev.key !== "Escape") return; if (globalThis.Modal && Modal.isOpen && Modal.isOpen()) return; ev.stopPropagation(); closeFmConsole(); };
  document.addEventListener("keydown", FM.onKey, true);
  fmLoadObjects();
}
function closeFmConsole() {
  if (!FM) return;
  if (FM.onKey) document.removeEventListener("keydown", FM.onKey, true);
  if (FM.root && FM.root.remove) FM.root.remove();
  if (FM.fileInput && FM.fileInput.remove) FM.fileInput.remove();
  FM = null;
}
function fmSwitchTab(key) {
  if (!FM) return;
  FM.tab = key;
  fmSyncTabs();
  if (key === "trash") fmLoadTrash();
  if (key === "usage") fmLoadUsage(false);
}
function fmSyncTabs() {
  for (const k of Object.keys(FM.tabs)) {
    FM.tabs[k].classList.toggle("active", k === FM.tab);
    FM.panels[k].style.display = (k === FM.tab) ? (k === "browse" ? "flex" : "block") : "none";
  }
}
function fmBuildBrowse() {
  const P = FM.panels.browse;
  const bar = fmEl("div", "display:flex;align-items:center;gap:8px;flex-wrap:wrap");
  const sel = document.createElement("select");
  FM.buckets.forEach(b => { const o = document.createElement("option"); o.value = b.profileId; o.textContent = (b.name || b.profileId) + " · " + (b.bucket || "-"); sel.appendChild(o); });
  sel.value = FM.profileId;
  sel.onchange = () => { FM.profileId = sel.value; const b = FM.buckets.find(x => x.profileId === sel.value); FM.bucket = (b && b.bucket) || ""; fmGoRoot(); };
  bar.appendChild(sel);
  const mode = document.createElement("select");
  [["/", T("层级")], ["none", T("平铺")]].forEach(pair => { const o = document.createElement("option"); o.value = pair[0]; o.textContent = pair[1]; mode.appendChild(o); });
  mode.value = FM.delimiter;
  mode.onchange = () => { FM.delimiter = mode.value; fmGoRoot(); };
  bar.appendChild(mode);
  const sortSel = document.createElement("select");
  [[T("名称"), "name"], [T("大小"), "size"], [T("时间"), "time"]].forEach(pair => { const o = document.createElement("option"); o.value = pair[1]; o.textContent = pair[0]; sortSel.appendChild(o); });
  sortSel.value = FM.sortBy;
  sortSel.onchange = () => { FM.sortBy = sortSel.value; fmGoRoot(); };
  bar.appendChild(sortSel);
  const orderSel = document.createElement("select");
  [["asc", T("升序")], ["desc", T("降序")]].forEach(pair => { const o = document.createElement("option"); o.value = pair[0]; o.textContent = pair[1]; orderSel.appendChild(o); });
  orderSel.value = FM.sortOrder;
  orderSel.onchange = () => { FM.sortOrder = orderSel.value; fmGoRoot(); };
  bar.appendChild(orderSel);
  const nameIn = document.createElement("input");
  nameIn.placeholder = T("按名称过滤"); nameIn.style.width = "150px";
  nameIn.onkeydown = (ev) => { if (ev.key === "Enter") { FM.nameFilter = nameIn.value.trim(); fmGoRoot(); } };
  bar.appendChild(nameIn);
  const typeIn = document.createElement("input");
  typeIn.placeholder = T("按扩展名过滤"); typeIn.style.width = "110px";
  typeIn.onkeydown = (ev) => { if (ev.key === "Enter") { FM.typeFilter = typeIn.value.trim().toLowerCase(); fmGoRoot(); } };
  bar.appendChild(typeIn);
  bar.appendChild(fmBtn(T("上传"), fmUploadClick));
  bar.appendChild(fmBtn(T("新建文件夹"), fmCreateFolder));
  bar.appendChild(fmBtn(T("刷新"), () => fmLoadObjects()));
  P.appendChild(bar);
  FM.crumb = fmEl("div", "display:flex;align-items:center;gap:4px;flex-wrap:wrap;font-size:13px");
  P.appendChild(FM.crumb);
  FM.list = fmEl("div", "flex:1 1 auto;min-height:0;overflow:auto");
  P.appendChild(FM.list);
  FM.foot = fmEl("div", "display:flex;align-items:center;gap:8px;flex-wrap:wrap");
  P.appendChild(FM.foot);
}
function fmGoRoot() { if (!FM) return; FM.prefix = ""; FM.markers = []; FM.nextMarker = null; fmLoadObjects(); }
async function fmLoadObjects() {
  if (!FM) return;
  const seq = ++FM.seq; // 快速切换前缀/页签时丢弃过期响应
  FM.list.innerHTML = T("加载中…");
  const q = fmQs({ profile: FM.profileId, bucket: FM.bucket, prefix: FM.prefix, delimiter: FM.delimiter, marker: FM.markers[FM.markers.length - 1] || "", maxKeys: 200, name: FM.nameFilter, type: FM.typeFilter, sort: FM.sortBy, order: FM.sortOrder });
  let res;
  try { res = await api("/api/file/objects" + q); }
  catch (e) { FM.list.textContent = T("加载失败：") + (e.message || ""); return; }
  if (!FM || seq !== FM.seq) return;
  if (!res.resp.ok) { FM.list.textContent = T("加载失败：") + fmErr(res); return; }
  const d = apiData(res); // 信封修复：objects 数据在 data 下
  FM.nextMarker = d.nextMarker || null;
  fmRenderCrumb();
  fmRenderObjects(d);
  fmRenderFoot(d);
}
function fmRenderCrumb() {
  const box = FM.crumb;
  box.innerHTML = "";
  const mkSeg = (label, prefix) => {
    const b = document.createElement("button"); b.type = "button"; b.className = "link-like"; b.textContent = label;
    b.onclick = () => { FM.prefix = prefix; FM.markers = []; FM.nextMarker = null; fmLoadObjects(); };
    box.appendChild(b);
  };
  mkSeg(T("根目录"), "");
  let acc = "";
  for (const s of (FM.prefix ? FM.prefix.split("/").filter(Boolean) : [])) {
    acc += s + "/";
    box.appendChild(fmEl("span", "", " / "));
    mkSeg(s, acc);
  }
}
function fmRenderObjects(d) {
  const list = FM.list;
  list.innerHTML = "";
  const prefixes = d.prefixEntries || [];
  const items = d.items || [];
  if (!prefixes.length && !items.length) {
    EmptyState.show(list, { text: (FM.nameFilter || FM.typeFilter) ? T("没有匹配的对象") : T("该目录下暂无对象") });
    return;
  }
  const tb = document.createElement("table");
  const hr = document.createElement("tr");
  [T("名称"), T("大小"), T("时间"), T("类型"), T("操作")].forEach(k => { const th = document.createElement("th"); th.textContent = k; hr.appendChild(th); });
  const thead = document.createElement("thead"); thead.appendChild(hr); tb.appendChild(thead);
  const tbody = document.createElement("tbody"); tb.appendChild(tbody);
  for (const p of prefixes) {
    const tr = document.createElement("tr");
    const td = document.createElement("td"); td.colSpan = 5;
    const link = document.createElement("button"); link.type = "button"; link.className = "link-like";
    link.textContent = "📁 " + String(p.prefix || "").slice(FM.prefix.length);
    link.onclick = () => { FM.prefix = p.prefix || ""; FM.markers = []; FM.nextMarker = null; fmLoadObjects(); };
    td.appendChild(link); tr.appendChild(td); tbody.appendChild(tr);
  }
  for (const it of items) {
    const tr = document.createElement("tr");
    const c = (t) => { const td = document.createElement("td"); td.textContent = t; tr.appendChild(td); return td; };
    c(it.name || it.key || "-");
    c(fmSize(it.size));
    c(it.lastModified ? relTime(it.lastModified) : "-");
    c(fmExt(it.name));
    const ops = document.createElement("td"); ops.style.whiteSpace = "nowrap";
    ops.appendChild(fmBtn(T("元数据"), () => fmShowMeta(it)));
    ops.appendChild(fmBtn(T("重命名"), () => fmRename(it)));
    ops.appendChild(fmBtn(T("移动"), () => fmMove(it)));
    ops.appendChild(fmBtn(T("下载"), () => fmDownload(it)));
    ops.appendChild(fmBtn(T("删除"), () => fmDelete(it)));
    tr.appendChild(ops);
    tbody.appendChild(tr);
  }
  list.appendChild(tb);
}
function fmRenderFoot(d) {
  const foot = FM.foot;
  foot.innerHTML = "";
  const prev = fmBtn(T("上一页"), () => { if (FM.markers.length > 1) { FM.markers.pop(); fmLoadObjects(); } });
  prev.disabled = FM.markers.length <= 1;
  const next = fmBtn(T("下一页"), () => { if (FM.nextMarker) { FM.markers.push(FM.nextMarker); fmLoadObjects(); } });
  next.disabled = !FM.nextMarker;
  foot.appendChild(prev); foot.appendChild(next);
  let info = T("本页 ") + String(d.count != null ? d.count : (d.items || []).length) + T(" 条");
  if (d.truncated) info += T(" · 还有更多");
  foot.appendChild(fmEl("span", "font-size:12px;color:var(--color-ink3)", info));
}
async function fmShowMeta(it) {
  const res = await api("/api/file/object/meta" + fmQs({ profile: FM.profileId, bucket: FM.bucket, key: it.key }));
  if (!res.resp.ok) { toast(T("加载失败：") + fmErr(res), false); return; }
  const d = apiData(res); // 信封修复：meta 数据在 data 下
  const box = document.createElement("div");
  const row = (k, v) => {
    const dt = document.createElement("div"); dt.style.cssText = "display:flex;gap:8px;padding:2px 0";
    const kk = document.createElement("b"); kk.style.cssText = "min-width:88px;color:var(--color-ink3);font-weight:500"; kk.textContent = k;
    const vv = document.createElement("span"); vv.style.wordBreak = "break-all"; vv.textContent = v == null ? "-" : String(v);
    dt.appendChild(kk); dt.appendChild(vv); box.appendChild(dt);
  };
  row("key", d.key);
  row(T("名称"), d.name);
  row(T("大小"), fmSize(d.size));
  row(T("类型"), d.contentType);
  row(T("时间"), d.lastModified);
  row("ETag", d.etag);
  row("StorageClass", d.storageClass);
  if (d.metadata && Object.keys(d.metadata).length) row("metadata", JSON.stringify(d.metadata));
  const refs = d.refs || [];
  row(T("被引用"), String(d.refCount != null ? d.refCount : refs.length));
  refs.forEach(r => row("  ↳", (r.refDomain || "?") + " / " + (r.refEntityId || "?") + (r.refRole ? " / " + r.refRole : "")));
  Modal.open({ title: d.name || it.key || "", bodyEl: box, actions: [{ label: T("关闭"), kind: "ghost", onClick: () => Modal.close() }] });
}
async function fmRename(it) {
  const v = await Dialog.prompt({ title: T("重命名"), label: T("新名称（可含子目录，用 / 分隔）") + "：", value: it.name || "" });
  if (v == null) return;
  const nk = String(v).trim();
  if (!nk || nk === it.name) return;
  const res = await api("/api/file/rename", { method: "POST", body: JSON.stringify({ profile: FM.profileId, bucket: FM.bucket, key: it.key, newKey: FM.prefix + nk }) });
  if (res.resp.ok) { toast(T("已重命名")); fmLoadObjects(); }
  else toast(T("重命名失败：") + fmErr(res), false);
}
async function fmMove(it) {
  const v = await Dialog.prompt({ title: T("移动到"), label: T("目标前缀（目录路径，留空=根目录）") + "：", value: FM.prefix });
  if (v == null) return;
  let tp = String(v).trim();
  if (tp && !tp.endsWith("/")) tp += "/";
  if (tp === FM.prefix) return;
  const res = await api("/api/file/move", { method: "POST", body: JSON.stringify({ profile: FM.profileId, bucket: FM.bucket, key: it.key, targetPrefix: tp }) });
  if (res.resp.ok) { toast(T("已移动")); fmLoadObjects(); }
  else toast(T("移动失败：") + fmErr(res), false);
}
async function fmCreateFolder() {
  const v = await Dialog.prompt({ title: T("新建文件夹"), label: T("文件夹名称") + "：", value: "" });
  if (v == null) return;
  const nm = String(v).trim();
  if (!nm) return;
  const res = await api("/api/file/prefix", { method: "POST", body: JSON.stringify({ profile: FM.profileId, bucket: FM.bucket, prefix: FM.prefix + nm + "/" }) });
  if (res.resp.ok) { toast(T("已创建目录")); fmLoadObjects(); }
  else toast(T("创建失败：") + fmErr(res), false);
}
async function fmDelete(it) {
  if (!(await Dialog.confirm({ message: T("移入回收站：") + (it.name || it.key) + "？", danger: true }))) return;
  let res = await api("/api/file/object" + fmQs({ profile: FM.profileId, bucket: FM.bucket, key: it.key }), { method: "DELETE" });
  if (!res.resp.ok && res.resp.status === 409) {
    /* fm-ref-int 批删保护：被引用对象 409（message 带引用摘要）→ confirmed=true 级联释放后删除 */
    if (!(await Dialog.confirm({ message: T("该对象被引用，删除将级联释放全部引用：") + "\n" + ((res.body && res.body.message) || ""), danger: true }))) return;
    res = await api("/api/file/object" + fmQs({ profile: FM.profileId, bucket: FM.bucket, key: it.key, confirmed: "true" }), { method: "DELETE" });
  }
  if (res.resp.ok) { toast(T("已移入回收站")); fmLoadObjects(); }
  else toast(T("删除失败：") + fmErr(res), false);
}
function fmUploadClick() {
  if (!FM) return;
  let input = FM.fileInput;
  if (!input) {
    input = document.createElement("input");
    input.type = "file";
    input.style.display = "none";
    input.onchange = () => fmDoUpload(input);
    if (!document.body.appendChild) return;
    document.body.appendChild(input);
    FM.fileInput = input;
  }
  input.value = "";
  if (input.click) input.click();
}
async function fmDoUpload(input) {
  const files = input.files || [];
  const f = files[0];
  if (!f) return;
  let prefix = FM.prefix;
  if (!prefix) {
    const v = await Dialog.prompt({ title: T("上传"), label: T("根目录上传需填目标前缀（目录路径）："), value: "uploads/" });
    if (v == null) return;
    prefix = String(v).trim();
    if (!prefix) { toast(T("前缀不能为空"), false); return; }
    if (!prefix.endsWith("/")) prefix += "/";
  }
  toast(T("上传中… ") + (f.name || ""));
  try {
    const cred = await api("/api/file/upload-url", { method: "POST", body: JSON.stringify({ profile: FM.profileId, bucket: FM.bucket, prefix, fileName: f.name, fileSize: f.size }) });
    if (!cred.resp.ok) { toast(T("上传凭证失败：") + fmErr(cred), false); return; }
    const cd = apiData(cred); // 信封修复：upload-url 凭证在 data 下
    const put = await fetch(cd.url, { method: "PUT", body: f, headers: { "Content-Type": f.type || "application/octet-stream" } });
    if (!put.ok) { toast(T("上传失败：HTTP ") + put.status, false); return; }
    toast(T("已上传：") + (cd.key || f.name || ""));
    fmLoadObjects();
  } catch (e) { toast(T("上传失败：") + (e.message || ""), false); }
}
async function fmDownload(it) {
  const res = await api("/api/file/download-url", { method: "POST", body: JSON.stringify({ profile: FM.profileId, bucket: FM.bucket, key: it.key }) });
  if (!res.resp.ok) { toast(T("下载凭证失败：") + fmErr(res), false); return; }
  const d = apiData(res); // 信封修复：download-url 凭证在 data 下
  const a = document.createElement("a");
  a.href = d.url || ""; a.download = it.name || ""; a.rel = "noopener";
  if (!document.body.appendChild) return;
  document.body.appendChild(a);
  if (a.click) a.click();
  if (a.remove) a.remove();
}
async function fmLoadTrash() {
  if (!FM) return;
  const box = FM.panels.trash;
  box.innerHTML = "";
  const bar = fmEl("div", "display:flex;align-items:center;gap:8px;flex-wrap:wrap;margin-bottom:8px");
  bar.appendChild(fmBtn(T("刷新"), () => fmLoadTrash()));
  bar.appendChild(fmBtn(T("清空回收站"), fmEmptyTrash));
  box.appendChild(bar);
  const list = fmEl("div");
  box.appendChild(list);
  let res;
  try { res = await api("/api/file/recycle" + fmQs({ profile: FM.profileId, bucket: FM.bucket, limit: 200, offset: 0 })); }
  catch (e) { if (FM) list.textContent = T("加载失败：") + (e.message || ""); return; }
  if (!FM) return;
  if (!res.resp.ok) { list.textContent = T("加载失败：") + fmErr(res); return; }
  const items = apiData(res).items || []; // 信封修复：recycle data.items
  if (!items.length) { EmptyState.show(list, { text: T("回收站为空") }); return; }
  const tb = document.createElement("table");
  const hr = document.createElement("tr");
  [T("名称"), T("大小"), T("删除者"), T("删除时间"), T("到期"), T("操作")].forEach(k => { const th = document.createElement("th"); th.textContent = k; hr.appendChild(th); });
  const thead = document.createElement("thead"); thead.appendChild(hr); tb.appendChild(thead);
  const tbody = document.createElement("tbody"); tb.appendChild(tbody);
  for (const it of items) {
    const tr = document.createElement("tr");
    const c = (t) => { const td = document.createElement("td"); td.textContent = t; tr.appendChild(td); return td; };
    c(it.name || it.key || "-");
    c(fmSize(it.size));
    c(it.deletedBy || "-");
    c(it.deletedAt ? relTime(it.deletedAt) : "-");
    c(it.purgeAfter ? String(it.purgeAfter).slice(0, 10) : "-");
    const ops = document.createElement("td"); ops.style.whiteSpace = "nowrap";
    ops.appendChild(fmBtn(T("还原"), async () => {
      const r2 = await api("/api/file/restore", { method: "POST", body: JSON.stringify({ profile: FM.profileId, bucket: FM.bucket, recycleId: it.id }) });
      if (r2.resp.ok) { toast(T("已还原")); fmLoadTrash(); }
      else toast(T("还原失败：") + fmErr(r2), false);
    }));
    ops.appendChild(fmBtn(T("彻底删除"), async () => {
      if (!(await Dialog.confirm({ message: T("彻底删除（不可恢复）：") + (it.name || it.key) + "？", danger: true }))) return;
      const r2 = await api("/api/file/purge", { method: "POST", body: JSON.stringify({ profile: FM.profileId, bucket: FM.bucket, recycleId: it.id, confirmed: true }) });
      if (r2.resp.ok) { toast(T("已彻底删除")); fmLoadTrash(); }
      else toast(T("彻底删除失败：") + fmErr(r2), false);
    }));
    tr.appendChild(ops);
    tbody.appendChild(tr);
  }
  list.appendChild(tb);
}
async function fmEmptyTrash() {
  if (!(await Dialog.confirm({ message: T("清空回收站（全部彻底删除，不可恢复）？"), danger: true }))) return;
  const res = await api("/api/file/recycle/empty", { method: "POST", body: JSON.stringify({ profile: FM.profileId, bucket: FM.bucket, confirmed: true }) });
  if (res.resp.ok) { toast(T("回收站已清空")); fmLoadTrash(); }
  else toast(T("清空失败：") + fmErr(res), false);
}
async function fmLoadUsage(refreshFlag) {
  if (!FM) return;
  const box = FM.panels.usage;
  box.innerHTML = T("加载中…");
  const bar = fmEl("div", "display:flex;align-items:center;gap:8px;margin-bottom:8px");
  bar.appendChild(fmBtn(T("刷新"), () => fmLoadUsage(true)));
  box.appendChild(bar);
  let res;
  try { res = await api("/api/file/usage" + fmQs({ profile: FM.profileId, bucket: FM.bucket, refresh: refreshFlag ? "true" : null })); }
  catch (e) { if (FM) box.textContent = T("加载失败：") + (e.message || ""); return; }
  if (!FM) return;
  if (!res.resp.ok) { box.textContent = T("加载失败：") + fmErr(res); return; }
  const d = apiData(res); // 信封修复：usage 数据在 data 下
  const wrap = fmEl("div", "display:flex;flex-direction:column;gap:12px");
  box.appendChild(wrap);
  const sum = fmEl("div", "display:flex;gap:16px;flex-wrap:wrap");
  const stat = (label, value) => { const s = fmEl("div", "background:var(--color-pane);border:1px solid var(--color-border);border-radius:8px;padding:8px 14px"); s.appendChild(fmEl("b", "display:block;font-size:16px;color:var(--color-ink)", value)); s.appendChild(fmEl("span", "font-size:12px;color:var(--color-ink3)", label)); return s; };
  sum.appendChild(stat(T("总容量"), fmSize(d.totalBytes)));
  sum.appendChild(stat(T("对象数"), String(d.objectCount != null ? d.objectCount : "-")));
  if (d.computedAt) sum.appendChild(stat(T("统计时间"), String(d.computedAt).slice(0, 19).replace("T", " ")));
  wrap.appendChild(sum);
  const sec = (title, items, labelOf) => {
    const s = fmEl("div"); const listBox = fmEl("div");
    s.appendChild(fmEl("div", "font-weight:600;margin-bottom:4px;color:var(--color-ink)", title)); s.appendChild(listBox); wrap.appendChild(s);
    renderManageRows(listBox, items, { label: labelOf, empty: "暂无数据" });
  };
  sec(T("Top10 前缀"), d.topPrefixes || [], (p) => p.prefix + " — " + fmSize(p.bytes) + "（" + (p.count != null ? p.count : 0) + "）");
  sec(T("Top10 大文件"), d.largest || [], (x) => String(x.key || "").split("/").pop() + " — " + fmSize(x.size));
  sec(T("类型分布"), d.typeDistribution || [], (x) => "." + (x.type || "-") + " — " + fmSize(x.bytes) + "（" + (x.count != null ? x.count : 0) + "）");
}

  HX.settings = Object.assign(HX.settings || {}, {
    loadStorageProfiles, storageFormValues, storageFormReset, saveStorageProfile,
    editStorageProfile, deleteStorageProfile, testStorageProfile, loadAdminConfig,
    saveAdminConfig, renderSettings, kvRow, fillStorageSelect,
    /* fm-console-ui 批导出（CDP 复验/后续批次可经 HX.settings 访问；app.js 别名表冻结不加全局） */
    SP_DOMAINS, spScopeFull, spScopeLabel, spDomainLabel, fixSpScopeOptions,
    renderDomainBindings, fmPrefillDomainScope, fmInjectEntry, openFmConsole, closeFmConsole,
  });
})();
