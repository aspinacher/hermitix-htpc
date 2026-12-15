/* ===== js/view-settings.js — 设置视图（账户/会话/存储配置/管理配置）
 * 2026-12-16 批1：自 app.js（4693 行）拆分——机械移动 + 指定修复（主册 §3/§6；归属见批1 manifest）。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

let SP_EDIT_ID = null;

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
  const list = (res.body && res.body.profiles) || [];
  if (empty) empty.classList.toggle("hide", list.length > 0);
  for (const p of list) {
    const tr = document.createElement("tr");
    const c = (t) => { const td = document.createElement("td"); td.textContent = t; tr.appendChild(td); return td; };
    c(p.name || "-");
    c(p.scope === "global" ? "全局" : (p.scope || "").replace("domain:", "") + " 域");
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
  const method = id ? "PUT" : "POST";
  const path = id ? "/api/storage/profiles/" + id : "/api/storage/profiles";
  try {
    const res = await api(path, { method, body: JSON.stringify(v) });
    if (msg) msg.textContent = (id ? T("已保存修改 ") : T("已新建 ")) + (res.body && res.body.name || "");
    storageFormReset();
    loadStorageProfiles();
  } catch (e) {
    if (msg) msg.textContent = T("保存失败：") + (e.message || "");
  }
}

function editStorageProfile(id) {
  const rows = Array.from(document.querySelectorAll("#storageTable tbody tr"));
  // 数据已在表格中，重新拉一次拿表单所需值
  api("/api/storage/profiles").then((res) => {
    const p = ((res.body && res.body.profiles) || []).find(x => x.id === id);
    if (!p) { const m = $("spMsg"); if (m) m.textContent = T("配置不存在"); return; }
    SP_EDIT_ID = id;
    $("spName").value = p.name || "";
    $("spScope").value = p.scope || "global";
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
    if (msg) msg.textContent = T("连接成功：") + ((res.body && res.body.result) || "OK");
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
  const keys = (res.body && res.body.keys) || {};
  const writeOnly = new Set((res.body && res.body.writeOnly) || []);
  const names = Object.keys(keys).sort();
  if (!names.length) { list.textContent = T("(暂无配置键)"); return; }
  for (const k of names) {
    const dt = document.createElement("dt"); dt.textContent = k + (writeOnly.has(k) ? T(" (只写)") : "");
    const dd = document.createElement("dd"); dd.textContent = writeOnly.has(k) ? T("***(不可读)") : String(keys[k]);
    list.appendChild(dt); list.appendChild(dd);
  }
  if (res.body && res.body.note && msg) msg.textContent = res.body.note;
}

async function saveAdminConfig() {
  const kEl = $("cfgKey"), vEl = $("cfgValue"), msg = $("cfgMsg");
  const k = kEl ? kEl.value.trim() : ""; const v = vEl ? vEl.value : "";
  if (!k) { if (msg) msg.textContent = T("请填写配置键"); return; }
  if (msg) msg.textContent = "";
  try {
    const res = await api("/api/admin/config", { method: "PUT", body: JSON.stringify({ values: { [k]: v } }) });
    if (msg) msg.textContent = T("已保存 ") + ((res.body && res.body.count) || 1) + T(" 项(重启失效;密钥不回显)");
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
    // 第251轮·审计实证：原 renderSettings 从不调 loadStorageProfiles → 打开设置页时
    // 对象存储表只有表头、空态也隐藏（两者都没渲染），用户看到「光板表头」。
    loadStorageProfiles();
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
    for (const p of (res.body && res.body.profiles) || []) {
      if (!p.enabled) continue;
      const o = document.createElement("option");
      o.value = p.id;
      o.textContent = p.name + "（" + (p.scope === "global" ? T("全局") : (p.scope || "").replace("domain:", "") + T("域")) + " · " + (p.bucket || "") + "）";
      sel.appendChild(o);
    }
    if (keep) sel.value = keep;
  } catch (e) { /* 非管理员：仅默认项 */ }
}

  HX.settings = Object.assign(HX.settings || {}, {
    loadStorageProfiles, storageFormValues, storageFormReset, saveStorageProfile,
    editStorageProfile, deleteStorageProfile, testStorageProfile, loadAdminConfig,
    saveAdminConfig, renderSettings, kvRow, fillStorageSelect,
  });
})();
