/* ===== js/domain-docs.js — 文档域（文档库/标签/预览）
 * 2026-12-16 批1：自 app.js（4693 行）拆分——机械移动 + 指定修复（主册 §3/§6；归属见批1 manifest）。
 * 2026-12-16 批2：markDocsSub→makeSubnav；原生 prompt/confirm×2→Dialog。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

/* 批2（分册1 §1）：markDocsSub 收编为 makeSubnav 工厂实例。
   第250轮·审计实证修复保持：manage 钩子填存储下拉 + 调 loadDocTagManage/loadDocManage。 */
const docsSub = makeSubnav({
  domain: "docs", subnavId: "docsSubnav",
  panels: [["docsBrowse", "browse"], ["docsManage", "manage"]],
  onShow: (key) => { if (key === "manage") { fillStorageSelect("tagStorage"); loadDocTagManage(); loadDocManage(); } }
});
let docTagFilterId = "";
function renderDocTagTree(box, nodes, depth) {
  (nodes || []).forEach(t => {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "cat-node";
    b.style.paddingLeft = (8 + depth * 16) + "px";
    b.setAttribute("data-act", "doc-tag-pick");
    b.setAttribute("data-id", t.id);
    b.textContent = t.name || "";
    box.appendChild(b);
    if (t.children && t.children.length) renderDocTagTree(box, t.children, depth + 1);
  });
}
async function loadDocTagManage() {
  const { resp, body } = await api("/api/docs/tags/tree");
  const tbody = $("docTagTable").querySelector("tbody");
  tbody.innerHTML = "";
  if (!resp.ok) { $("docTagMsg").textContent = T("标签加载失败 (HTTP ") + resp.status + ")"; return; }
  const roots = body.data || [];
  const flat = [];
  const walk = (nodes, depth) => {
    (nodes || []).forEach(t => {
      flat.push({ t: t, d: depth });
      walk(t.children, depth + 1);
    });
  };
  walk(roots, 0);
  flat.forEach(({ t, d }) => {
    const tr = document.createElement("tr");
    const tdName = document.createElement("td");
    tdName.textContent = (d > 0 ? T("(子) ") : "") + (t.name || "-");
    const tdDepth = document.createElement("td"); tdDepth.textContent = String(d + 1);
    const tdOp = document.createElement("td");
    const ren = document.createElement("button");
    ren.className = "btn btn-sm ghost"; ren.textContent = T("重命名");
    ren.onclick = () => renameDocTag(t.id, t.name);
    const del = document.createElement("button");
    del.className = "btn btn-sm ghost"; del.style.marginLeft = "6px"; del.textContent = T("删除");
    del.onclick = () => deleteDocTag(t.id, t.name);
    tdOp.appendChild(ren); tdOp.appendChild(del);
    tr.appendChild(tdName); tr.appendChild(tdDepth); tr.appendChild(tdOp);
    tbody.appendChild(tr);
  });
  if (!flat.length) tbody.innerHTML = '<tr><td colspan="3" class="empty">暂无标签，请先创建</td></tr>';
  const ps = $("docTagParent");
  ps.innerHTML = '<option value="">' + T("顶级标签") + '</option>';
  flat.forEach(({ t, d }) => {
    const o = document.createElement("option");
    o.value = t.id; o.textContent = (d > 0 ? T("(子) ") : "") + (t.name || t.id);
    ps.appendChild(o);
  });
}
async function createDocTag() {
  const name = $("docTagName").value.trim();
  if (!name) { $("docTagMsg").textContent = T("请填写标签名"); return; }
  const parentId = $("docTagParent").value;
  const spEl = $("tagStorage"), pfEl = $("tagPrefix");
  const payload = { name: name, parentId: parentId || null };
  if (spEl && spEl.value) payload.storageProfileId = spEl.value;
  if (pfEl && pfEl.value.trim()) payload.storagePrefix = pfEl.value.trim();
  const { resp, body } = await api("/api/docs/tags/tree", { method: "POST", body: JSON.stringify(payload) });
  if (resp.ok) { $("docTagName").value = ""; toast(T("标签已创建：") + name); loadDocTagManage(); renderDocTagFilter(); }
  else { $("docTagMsg").textContent = (body.message || T("创建失败")) + " (HTTP " + resp.status + ")"; }
}
async function renameDocTag(id, oldName) {
  const name = await Dialog.prompt({ title: T("重命名标签："), value: oldName || "" });
  if (name == null) return;
  const trimmed = name.trim();
  if (!trimmed) { toast(T("标签名不能为空")); return; }
  const { resp, body } = await api("/api/docs/tags/tree/" + encodeURIComponent(id), { method: "PUT", body: JSON.stringify({ name: trimmed }) });
  if (resp.ok) { toast(T("已重命名：") + trimmed); loadDocTagManage(); renderDocTagFilter(); }
  else { $("docTagMsg").textContent = (body.message || T("重命名失败")) + " (HTTP " + resp.status + ")"; }
}
async function deleteDocTag(id, name) {
  if (!(await Dialog.confirm({ message: T("删除标签「") + (name || id) + "」？", danger: true }))) return;
  const { resp, body } = await api("/api/docs/tags/tree/" + encodeURIComponent(id), { method: "DELETE" });
  if (resp.ok) { toast(T("标签已删除：") + (name || id)); loadDocTagManage(); renderDocTagFilter(); }
  else { $("docTagMsg").textContent = (body.message || T("删除失败")) + " (HTTP " + resp.status + ")"; }
}
async function renderDocTagFilter() {
  const box = $("docTagTreeBody");
  if (!box) return;
  const { resp, body } = await api("/api/docs/tags/tree");
  if (!resp.ok) return;
  box.innerHTML = "";
  renderDocTagTree(box, body.data || [], 0);
  document.querySelectorAll("#docTagTree .cat-node").forEach(b =>
    b.classList.toggle("active", b.getAttribute("data-id") === docTagFilterId));
}
async function loadDocs() {
  docsSub.select("browse");
  renderDomainStats("docsStats", DOMAIN_STATS.docs.specs, DOMAIN_STATS.docs.extras);
  renderDocTagFilter();
  const q = $("docQuery").value;
  const { resp, body } = await api("/api/docs?limit=100" + (q ? "&q=" + encodeURIComponent(q) : ""));
  const tbody = $("docsTable").querySelector("tbody");
  tbody.innerHTML = "";
  if (!resp.ok) { failMsg($("docMsg"), "文档库加载失败 (HTTP " + resp.status + ")", loadDocs); return; }
  $("mdView").classList.add("hide");
  const items = body.data && body.data.items || [];
  items.forEach(d => {
    const tr = document.createElement("tr");
        // 第253轮·判读实证 bug：后端 /api/docs 的 tags 可能是**字符串**（逗号分隔）而非数组，
    // 原代码 (d.tags||[]).join 直接抛 TypeError → forEach 中断 → 表格全空、连空态都不渲染
    // （用户看到「统计 3 篇 ↔ 列表 0 行」的矛盾）。两种形态都兼容。
    const tagText = Array.isArray(d.tags) ? d.tags.join(" / ")
      : (typeof d.tags === "string" ? d.tags.split(",").filter(Boolean).join(" / ") : "");
    tr.innerHTML = "<td>" + esc(d.title || d.id || "-") + "</td><td>" + esc((d.format || "-").toUpperCase()) + "</td><td>" + esc(tagText) + "</td>";
    const td = document.createElement("td");
    const btn = document.createElement("button");
    btn.className = "btn btn-sm";
    btn.textContent = d.format === "pdf" ? T("预览") : T("阅读");
    btn.onclick = () => previewDoc(d);
    const ddel = mkGhostSm(T("删除"), () => window.__delDoc(d.id, d.title));
    ddel.style.marginLeft = "6px";
    td.appendChild(ddel);
    td.appendChild(btn);
    tr.appendChild(td);
    tbody.appendChild(tr);
  });
  const zero = items.length === 0 && !!q;
  $("docsEmpty").classList.toggle("hide", items.length > 0 || zero);
  $("docsZero").classList.toggle("hide", !zero);
}
// 第258轮：文档管理页的文档列表（此前管理页只有上传+标签，删除入口只在浏览页——判读提的「管理侧缺失」）
async function loadDocManage() {
  const tb = $("docManageTable"); if (!tb) return;
  const tbody = tb.querySelector("tbody"); tbody.innerHTML = "";
  const { resp, body } = await api("/api/docs?limit=100");
  if (!resp.ok) return;
  const items = (body.data && body.data.items) || [];
  items.forEach(d => {
    const tr = document.createElement("tr");
    const tagText = Array.isArray(d.tags) ? d.tags.join(" / ")
      : (typeof d.tags === "string" ? d.tags.split(",").filter(Boolean).join(" / ") : "");
    tr.innerHTML = "<td>" + esc(d.title || d.id || "-") + "</td><td>" + esc((d.format || "-").toUpperCase()) + "</td><td>" + esc(tagText) + "</td>";
    const td = document.createElement("td");
    const view = document.createElement("button");
    view.className = "btn btn-sm ghost"; view.textContent = d.format === "pdf" ? T("预览") : T("阅读");
    view.onclick = () => previewDoc(d);
    td.appendChild(view);
    const del = mkGhostSm(T("删除"), () => window.__delDoc(d.id, d.title));
    del.style.marginLeft = "6px";
    td.appendChild(del);
    tr.appendChild(td);
    tbody.appendChild(tr);
  });
  $("docManageEmpty").classList.toggle("hide", items.length > 0);
  // 第258轮：同上，表底计数
  const dfoot = $("docManageCount");
  if (dfoot) dfoot.textContent = items.length ? (T("共 ") + items.length + T(" 篇（表内可滚动）")) : "";
}

async function uploadDoc() {
  const fileInput = $("docFile");
  const f = fileInput.files && fileInput.files[0];
  const title = $("docTitle").value;
  if (!f || !title) { $("docMsg").textContent = T("需要标题与文件"); return; }
  const fmt = f.name.toLowerCase().endsWith(".pdf") ? "pdf" : "md";
  const buf = await f.arrayBuffer();
  const { resp, body } = await api("/api/docs/upload?title=" + encodeURIComponent(title) +
    "&tags=" + encodeURIComponent($("docTags").value || "") + "&format=" + fmt,
    { method: "POST", body: buf, headers: { "Content-Type": "application/octet-stream" } });
  $("docMsg").textContent = resp.ok ? T("入库成功") : (body.message || T("上传失败")) + " (HTTP " + resp.status + ")";
  toast(resp.ok ? T("文档入库成功：") + title : T("文档上传失败"), resp.ok);
  if (resp.ok) { fileInput.value = ""; $("docTitle").value = ""; $("docTags").value = ""; loadDocs(); if (!$("docsManage").classList.contains("hide")) loadDocManage(); }
}
async function previewDoc(d) {
  const { resp, body } = await api("/api/docs/" + d.id + "/preview");
  if (!resp.ok || !body.data || !body.data.url) { $("docMsg").textContent = T("取预览直链失败"); return; }
  if (d.format === "pdf") { window.open(body.data.url, "_blank"); return; }
  const { resp: r2, body: b2 } = await api("/api/docs/" + d.id + "/content");
  if (r2.ok) {
    $("mdView").classList.remove("hide");
    $("mdRender").textContent = b2.data && b2.data.text || "";
  }
}

  HX.docs = Object.assign(HX.docs || {}, {
    docsSub, renderDocTagTree, loadDocTagManage, createDocTag,
    renameDocTag, deleteDocTag, renderDocTagFilter, loadDocs,
    loadDocManage, uploadDoc, previewDoc,
    __live: {
      docTagFilterId: { get: () => docTagFilterId, set: (x) => { docTagFilterId = x; } }
    }
  });
})();
