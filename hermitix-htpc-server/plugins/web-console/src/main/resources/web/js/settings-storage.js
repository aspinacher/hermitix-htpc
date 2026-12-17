/* ===== js/settings-storage.js — 存储配置管理（对象存储 profile CRUD / 测试连接 / 表单）
 * 2026-12-18 第286轮审计修复批（C1-1 行数铁律）：自 view-settings.js（807 行 > 800 铁律）拆块——机械移动，行为零变化。
 * IIFE + window.HX 命名空间先例（music-history.js/photo-viewer.js 批）；作用域助手 spScopeLabel/spScopeFull 留在
 * view-settings.js（HX.settings），本文件函数体内经 HX.settings.<fn> 调用期访问（跨命名空间既定形态，
 * 同 view-parental.js:700 HX.supervision 守卫调用形态）。信封解包助手 apiData 两文件各持本地副本（IIFE 本地副本
 * 既定形态，审计 D1-5 口径）。四件套接线：ConsoleResources.ASSETS + index.html script 表 + app.js 别名 + render-harness。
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
    c(HX.settings.spScopeLabel(p.scope)); // fm-console-ui 批：完整 pluginId 作用域→友好域名（全局/图片域/…）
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
    $("spScope").value = HX.settings.spScopeFull(p.scope); // fm-console-ui 批：历史短名 scope 兼容映射为完整 pluginId 形态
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

  HX.settingsStorage = Object.assign(HX.settingsStorage || {}, {
    loadStorageProfiles, storageFormValues, storageFormReset, saveStorageProfile,
    editStorageProfile, deleteStorageProfile, testStorageProfile,
  });
})();
