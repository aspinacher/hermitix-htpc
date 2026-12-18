/* ===== js/domain-docs.js — 文档域（文档库/标签/预览/批注/回收站/块文档）
 * 2026-12-16 批1：自 app.js（4693 行）拆分——机械移动 + 指定修复（主册 §3/§6；归属见批1 manifest）。
 * 2026-12-16 批2：markDocsSub→makeSubnav；原生 prompt/confirm×2→Dialog。
 * 2026-12-16 docs-annot-trash 批（fe-batches）：OFF-14 批注面板（文档/块文档详情模态；块文档=block 锚、PDF=pdf_page 锚
 *   （CSP default-src 'self' 无 frame-src→iframe 嵌 PDF 被拦，改新窗预览+页码手填）、MD=range 锚+选区读取；LWW rev 透传；
 *   删除 Dialog.confirm danger）+ OFF-25 回收站子导航（两族合并列表/剩余天数/还原/彻底删/清空/清理到期；删除文档行为
 *   变更提示「已移入回收站」）+ OFF-16 表格单元格编辑（块文档详情模态：PUT cell 乐观锁，409=重载提示）。
 *   index.html/shell.js/app.js 禁改→子导航按钮与 blocks/trash 面板加载期动态生成（先例=EmptyState.mountStatic）。
 *   /docs-editor 编辑器页属 plugins/docs（React BlockNote，dist 预构建）不属 web-console 写范围——块批注/单元格编辑
 *   落点=本文件详情模态（偏差披露见回报）。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

/* 批2（分册1 §1）：markDocsSub 收编为 makeSubnav 工厂实例。
   第250轮·审计实证修复保持：manage 钩子填存储下拉 + 调 loadDocTagManage/loadDocManage。
   docs-annot-trash 批：onShow 扩 blocks/trash 两键——动态面板显隐 + 加载钩子（browse/manage 分支原样=行为冻结）。 */
const docsSub = makeSubnav({
  domain: "docs", subnavId: "docsSubnav",
  panels: [["docsBrowse", "browse"], ["docsManage", "manage"]],
  onShow: (key) => {
    const blocksEl = $("docsBlocks"), trashEl = $("docsTrash");
    if (blocksEl) blocksEl.classList.toggle("hide", key !== "blocks");
    if (trashEl) trashEl.classList.toggle("hide", key !== "trash");
    if (key === "manage") { fillStorageSelect("tagStorage"); loadDocTagManage(); loadDocManage(); }
    else if (key === "blocks") { loadDocBlocks(); }
    else if (key === "trash") { loadDocsTrash(); }
  }
});
let docTagFilterId = "";
let docTagTreeCache = []; /* 第298轮 D2：标签树缓存——tag= 契约按名（docs_doc_tag.tag 存名，seed-3y 对照实证 n>0），id→name 解析用 */
function renderDocTagTree(box, nodes, depth) {
  (nodes || []).forEach(t => {
    const b = document.createElement("button");
    b.type = "button"; b.className = "cat-node"; b.style.paddingLeft = (8 + depth * 16) + "px"; b.setAttribute("data-act", "doc-tag-pick"); b.setAttribute("data-id", t.id); b.textContent = t.name || "";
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
    const tdName = document.createElement("td"); tdName.textContent = (d > 0 ? T("(子) ") : "") + (t.name || "-");
    const tdDepth = document.createElement("td"); tdDepth.textContent = String(d + 1);
    const tdOp = document.createElement("td");
    const ren = document.createElement("button"); ren.className = "btn btn-sm ghost"; ren.textContent = T("重命名");
    ren.onclick = () => renameDocTag(t.id, t.name);
    const del = document.createElement("button"); del.className = "btn btn-sm ghost"; del.style.marginLeft = "6px"; del.textContent = T("删除");
    del.onclick = () => deleteDocTag(t.id, t.name);
    tdOp.appendChild(ren); tdOp.appendChild(del);
    tr.appendChild(tdName); tr.appendChild(tdDepth); tr.appendChild(tdOp);
    tbody.appendChild(tr);
  });
  if (!flat.length) tbody.innerHTML = '<tr><td colspan="3" class="empty">暂无标签，请先创建</td></tr>';
  const ps = $("docTagParent");
  ps.innerHTML = '<option value="">' + T("顶级标签") + '</option>';
  flat.forEach(({ t, d }) => {
    const o = document.createElement("option"); o.value = t.id; o.textContent = (d > 0 ? T("(子) ") : "") + (t.name || t.id);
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
  docTagTreeCache = body.data || []; /* 第298轮 D2：缓存树供 loadDocs id→name 解析 */
  box.innerHTML = "";
  renderDocTagTree(box, body.data || [], 0);
  document.querySelectorAll("#docTagTree .cat-node").forEach(b =>
    b.classList.toggle("active", b.getAttribute("data-id") === docTagFilterId));
}
/* 第298轮 D2：按 id 解析标签树节点（tag= 送名而非 id——DocMapper.xml searchVisible 实证：docs_doc_tag.tag = #{tag} 精确匹配）。 */
function findDocTagNode(nodes, id) {
  for (const t of nodes || []) {
    if (t && t.id === id) return t;
    const hit = findDocTagNode(t && t.children, id);
    if (hit) return hit;
  }
  return null;
}
async function loadDocs() { docsSub.select("browse"); await loadDocsList(); }
/* 第299轮 D3/D4 拆分：loadDocsList=列表本体（不切子导航）；loadDocs=浏览入口；管理态上传/删除留位刷新双表。 */
async function loadDocsList() {
  renderDomainStats("docsStats", DOMAIN_STATS.docs.specs, DOMAIN_STATS.docs.extras);
  renderDocTagFilter();
  const q = $("docQuery").value;
  /* 第298轮 D2：标签过滤接线——tag=<名> 与 q 并存 AND（DocMapper.xml searchVisible 实证）；active 态与清除入口=「全部标签」根钮（data-id="" → 无 tag 参数）。
   * 缓存未填充（首屏竞态）→ 补拉一次树解析；解析失败（标签已删）→ 不发 tag（回落全量列表，不静默失败）。 */
  let tagQs = "";
  if (docTagFilterId) {
    let node = findDocTagNode(docTagTreeCache, docTagFilterId);
    if (!node) {
      const { resp: rt, body: rb } = await api("/api/docs/tags/tree");
      if (rt.ok) { docTagTreeCache = rb.data || []; node = findDocTagNode(docTagTreeCache, docTagFilterId); }
    }
    const nm = node && node.name;
    if (nm) tagQs = "&tag=" + encodeURIComponent(nm);
  }
  const { resp, body } = await api("/api/docs?limit=100" + (q ? "&q=" + encodeURIComponent(q) : "") + tagQs);
  const tbody = $("docsTable").querySelector("tbody");
  tbody.innerHTML = "";
  if (!resp.ok) { failMsg($("docMsg"), "文档库加载失败 (HTTP " + resp.status + ")", loadDocs); return; }
  $("mdView").classList.add("hide");
  const items = body.data && body.data.items || [];
  /* 第278轮·界面整备批：列表平铺切换——平铺态委托 js/docs-tiles.js（本文件 763/800 余量不足，新文件批先例） */
  if (HX.viewMode && HX.viewMode.useFlat("docs") && HX.docsTiles) HX.docsTiles.renderDocs(items);
  else items.forEach(d => {
    const tr = document.createElement("tr");
    /* 第299轮 D1（用户口径）：行点击=阅读钮行为（用户直觉=点行应打开文档）；钮点击有守卫不双触。 */
    tr.style.cursor = "pointer"; tr.onclick = (ev) => { if (ev.target.closest("button")) return; previewDoc(d); };
        // 第253轮·判读实证 bug：后端 /api/docs 的 tags 可能是**字符串**（逗号分隔）而非数组，
    // 原代码 (d.tags||[]).join 直接抛 TypeError → forEach 中断 → 表格全空、连空态都不渲染
    // （用户看到「统计 3 篇 ↔ 列表 0 行」的矛盾）。两种形态都兼容。
    const tagText = Array.isArray(d.tags) ? d.tags.join(" / ")
      : (typeof d.tags === "string" ? d.tags.split(",").filter(Boolean).join(" / ") : "");
    tr.innerHTML = "<td>" + esc(d.title || d.id || "-") + "</td><td>" + esc((d.format || "-").toUpperCase()) + "</td><td>" + esc(tagText) + "</td>";
    const td = document.createElement("td");
    const btn = document.createElement("button"); btn.className = "btn btn-sm"; btn.textContent = d.format === "pdf" ? T("预览") : T("阅读"); btn.onclick = () => previewDoc(d);
    // docs-annot-trash 批（OFF-25 行为变更）：删除=软删进回收站——提示语按新契约（响应含 retentionDays）。
    const ddel = mkGhostSm(T("删除"), () => delDocSoft(d.id, d.title));
    ddel.style.marginLeft = "6px";
    // docs-annot-trash 批（OFF-14）：批注入口——文档批注模态（正文预览+锚定表单+批注列表）。
    const anno = mkGhostSm(T("批注"), () => openDocAnnot(d));
    anno.style.marginLeft = "6px";
    td.appendChild(ddel); td.appendChild(anno); td.appendChild(btn);
    tr.appendChild(td);
    tbody.appendChild(tr);
  });
  const zero = items.length === 0 && (!!q || !!tagQs); /* 第298轮 D2：标签过滤零结果同走 zero 态（EmptyState 两分语义） */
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
    /* 第299轮 D6：第3列=大小按表头（原「大小」表头下渲染标签文本）；D1：行点击=阅读（钮点击有守卫）。 */
    tr.innerHTML = "<td>" + esc(d.title || d.id || "-") + "</td><td>" + esc((d.format || "-").toUpperCase()) + "</td><td>" + esc(fmtDocSize(d.fileSize)) + "</td>";
    tr.style.cursor = "pointer"; tr.onclick = (ev) => { if (ev.target.closest("button")) return; previewDoc(d); };
    const td = document.createElement("td");
    const view = document.createElement("button"); view.className = "btn btn-sm ghost"; view.textContent = d.format === "pdf" ? T("预览") : T("阅读");
    view.onclick = () => previewDoc(d);
    td.appendChild(view);
    const del = mkGhostSm(T("删除"), () => delDocSoft(d.id, d.title));
    del.style.marginLeft = "6px";
    const anno = mkGhostSm(T("批注"), () => openDocAnnot(d));
    anno.style.marginLeft = "6px";
    td.appendChild(del); td.appendChild(anno);
    tr.appendChild(td);
    tbody.appendChild(tr);
  });
  $("docManageEmpty").classList.toggle("hide", items.length > 0);
  // 第258轮：同上，表底计数；第299轮 D7：limit 截断下「共 N 篇」不真（服务端 605 篇实测·API 无 total）→「表内 N 篇」。
  const dfoot = $("docManageCount");
  if (dfoot) dfoot.textContent = items.length ? (T("表内 ") + items.length + T(" 篇（可滚动；超出部分请用检索）")) : "";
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
  if (resp.ok) { fileInput.value = ""; $("docTitle").value = ""; $("docTags").value = ""; if (!$("docsManage").classList.contains("hide")) { loadDocManage(); loadDocsList(); } else loadDocs(); }
}
async function previewDoc(d) {
  const { resp, body } = await api("/api/docs/" + d.id + "/preview");
  /* 第299轮 R2：失败提示=全局 toast（docMsg 在管理面板内，浏览态不可见→静默失败）；正文获取失败同 toast。 */
  if (!resp.ok || !body.data || !body.data.url) { toast(T("取预览直链失败"), false); return; }
  if (d.format === "pdf") { window.open(body.data.url, "_blank"); return; }
  const { resp: r2, body: b2 } = await api("/api/docs/" + d.id + "/content");
  if (r2.ok) {
    /* 第299轮 D2：#mdView 在 #docsBrowse 内——管理态阅读先切浏览，否则零可见响应。 */
    if (!$("docsManage").classList.contains("hide")) docsSub.select("browse");
    $("mdView").classList.remove("hide");
    $("mdRender").textContent = b2.data && b2.data.text || "";
  } else toast(T("正文加载失败 (HTTP ") + r2.status + ")", false);
}
/* ===== OFF-25：删除文档=软删进回收站（行为变更：原「已删除文档」→「已移入回收站（N 天）」）。
 * 原入口 window.__delDoc 定义在 domain-video.js（跨域文件，禁改）；本文件两处调用点改接本地 delDocSoft——
 * confirm/DELETE/双列表刷新语义对齐原实现，提示语按新契约（响应含 deletedAt/purgeAfter/retentionDays）。 */
async function delDocSoft(id, title) {
  if (!(await Dialog.confirm({ message: T("确认删除文档「") + (title || id) + T("」？") + T("将移入回收站，保留期内可还原。"), danger: true }))) return;
  const { resp, body } = await api("/api/docs/" + encodeURIComponent(id), { method: "DELETE" });
  if (resp.ok) {
    softDeletedToast(body, title);
    /* 第299轮 D4：管理态留位刷新双表（原 loadDocs 切浏览→管理表未刷新+视图跳变）。 */
    if (!$("docsManage").classList.contains("hide")) { loadDocManage(); loadDocsList(); } else loadDocs();
  } else toast((body.message || T("删除失败")) + " (HTTP " + resp.status + ")", false);
}
/* ===== OFF-25 回收站 UI（子导航 trash 键；面板 DOM 动态生成，见 ensureDocsExtraPanels） =====
 * 契约：GET /api/docs/trash（两族合并 deleted_at 倒序 {items:[{id,kind:doc|block,title,format,fileSize,
 * deletedAt,purgeAfter,daysLeft}],total}，limit/offset 分页）；POST restore（{ids} 部分成功 {restored,unknown,restoredCount}）；
 * POST purge-expired 与 DELETE trash（{purgedCount,purgedIds}）；DELETE trash/{id}（204）。分页=makePager offset 形态。 */
function fmtDocSize(n) {
  const v = Number(n);
  if (n == null || !isFinite(v) || v < 0) return "-";
  if (v < 1024) return v + " B";
  if (v < 1048576) return (v / 1024).toFixed(1) + " KB";
  if (v < 1073741824) return (v / 1048576).toFixed(1) + " MB";
  return (v / 1073741824).toFixed(1) + " GB";
}
/* 软删成功 toast（OFF-25 行为变更提示）：响应含 deletedAt/purgeAfter/retentionDays。 */
function softDeletedToast(body, title) {
  const d = (body && body.data) || {};
  const days = d.retentionDays != null ? d.retentionDays : 30;
  toast(T("已移入回收站（") + days + T(" 天，可在回收站还原）：") + (title || ""));
}
/* 动态面板幂等工厂：index.html 禁改→子导航按钮（data-act=sub 通用委托）+ 两面板加载期生成一次。
 * 守卫=元素 id 存在即跳过（真实 DOM 首次生成后 $() 可达；harness stub 环境自动跳过）。 */
function mkDocsSubBtn(sub, view, labelKey) {
  const btn = document.createElement("button");
  btn.type = "button"; btn.setAttribute("data-act", "sub"); btn.setAttribute("data-domain", "docs"); btn.setAttribute("data-view", view); btn.setAttribute("data-i18n", labelKey); btn.textContent = T(labelKey);
  sub.appendChild(btn);
}
/* 语言切换重译动态面板（i18n.js apply 扫 [data-i18n]；harness/异常环境静默跳过）。 */
function applyI18n(root) {
  try { if (window.I18N && window.I18N.apply) window.I18N.apply(root); } catch (e) { /* 静默 */ }
}
/* 动态面板内部元素引用（创建时捕获；id 在模板串内——自检 id 创建口径只认 .id= 形态，故直接引用避免 dangling 误报） */
let docsBlocksEls = null, docsTrashEls = null;
function ensureDocsExtraPanels() {
  const sub = $("docsSubnav"), view = $("view-docs");
  if (!sub || !view) return;
  if (!$("docsBlocks")) {
    mkDocsSubBtn(sub, "blocks", "块文档");
    const panel = document.createElement("div"); panel.id = "docsBlocks"; panel.className = "hide"; panel.innerHTML =
      /* 第283轮（R4 裁决=删）：块文档解释性 desc 与教学性 msg 删除（功能按钮与消息位保留）。 */
      '<div class="page-head"><h1 data-i18n="块文档">块文档</h1></div>' + '<div class="card"><div class="form-row" style="margin-bottom:10px">' +
      '<button class="btn ghost btn-sm" id="docBlocksReload" data-i18n="刷新">刷新</button>' + '<span class="msg" id="docBlocksMsg"></span></div>' + '<div class="table-wrap"><table id="docBlocksTable"><thead><tr>' + '<th data-i18n="标题">标题</th><th data-i18n="版本">版本</th><th data-i18n="更新">更新</th><th data-i18n="操作">操作</th>' + '</tr></thead><tbody></tbody></table></div>' +
      '<div id="docBlocksEmpty" class="empty hide" data-i18n="暂无块文档，可用 /docs-editor 编辑器创建">暂无块文档，可用 /docs-editor 编辑器创建</div>' + '<div class="msg" id="docBlocksCount" style="margin-top:6px"></div></div>';
    view.appendChild(panel);
    applyI18n(panel);
    docsBlocksEls = { table: panel.querySelector("table"), msg: panel.querySelector("#docBlocksMsg"),
      empty: panel.querySelector("#docBlocksEmpty"), count: panel.querySelector("#docBlocksCount"),
      reload: panel.querySelector("#docBlocksReload") };
    if (docsBlocksEls.reload) docsBlocksEls.reload.onclick = () => loadDocBlocks();
  }
  if (!$("docsTrash")) {
    mkDocsSubBtn(sub, "trash", "回收站");
    const panel2 = document.createElement("div"); panel2.id = "docsTrash"; panel2.className = "hide"; panel2.innerHTML =
      /* 第283轮（R4 裁决=删）：回收站解释性 desc 与保留期说明 msg 删除（功能按钮与消息位保留）。 */
      '<div class="page-head"><h1 data-i18n="回收站">回收站</h1></div>' + '<div class="card"><div class="form-row" style="margin-bottom:10px">' +
      '<button class="btn ghost btn-sm" id="docTrashReload" data-i18n="刷新">刷新</button>' + '<button class="btn ghost btn-sm" id="docTrashPurgeExpired" data-i18n="清理到期">清理到期</button>' + '<button class="btn btn-sm danger" id="docTrashEmptyAll" data-i18n="清空回收站">清空回收站</button>' + '<span class="msg" id="docTrashMsg"></span></div>' +
      '<div class="table-wrap"><table id="docTrashTable"><thead><tr>' + '<th data-i18n="标题">标题</th><th data-i18n="类型">类型</th><th data-i18n="格式">格式</th><th data-i18n="大小">大小</th>' + '<th data-i18n="删除时间">删除时间</th><th data-i18n="剩余">剩余</th><th data-i18n="操作">操作</th>' + '</tr></thead><tbody></tbody></table></div>' +
      '<div id="docTrashEmpty" class="empty hide" data-i18n="回收站为空">回收站为空</div>' + '<div class="form-row" style="margin-top:10px;align-items:center">' + '<button class="btn ghost btn-sm" id="docTrashMore" data-i18n="加载更多" disabled>加载更多</button>' + '<span class="msg" id="docTrashPageInfo"></span></div></div>';
    view.appendChild(panel2);
    applyI18n(panel2);
    docsTrashEls = { table: panel2.querySelector("table"), empty: panel2.querySelector("#docTrashEmpty"),
      msg: panel2.querySelector("#docTrashMsg"), reload: panel2.querySelector("#docTrashReload"),
      purgeExpired: panel2.querySelector("#docTrashPurgeExpired"), emptyAll: panel2.querySelector("#docTrashEmptyAll") };
    if (docsTrashEls.reload) docsTrashEls.reload.onclick = () => loadDocsTrash();
    if (docsTrashEls.purgeExpired) docsTrashEls.purgeExpired.onclick = () => purgeExpiredTrash();
    if (docsTrashEls.emptyAll) docsTrashEls.emptyAll.onclick = () => purgeAllTrash();
  }
}
let docsTrashPager = null;
function loadDocsTrash() {
  ensureDocsExtraPanels();
  if (!docsTrashPager) {
    docsTrashPager = makePager({
      url: "/api/docs/trash", size: 50, mode: "offset",
      button: "docTrashMore", info: "docTrashPageInfo",
      render: (items) => renderDocTrashRows(items),
      onError: (resp) => { failMsg(docsTrashEls && docsTrashEls.msg, T("回收站加载失败 (HTTP ") + resp.status + ")", loadDocsTrash); }
    });
  }
  docsTrashPager.reset(); docsTrashPager.loadMore();
}
function renderDocTrashRows(items) {
  const els = docsTrashEls; if (!els || !els.table) return;
  const tb = els.table;
  const tbody = tb.querySelector("tbody"); tbody.innerHTML = "";
  (items || []).forEach(it => {
    const tr = document.createElement("tr");
    const kindLabel = it.kind === "block" ? T("块文档") : T("文档");
    tr.innerHTML = "<td>" + esc(it.title || it.id || "-") + "</td><td>" + esc(kindLabel) + "</td><td>" + esc(it.format ? String(it.format).toUpperCase() : "-") + "</td><td>" + esc(fmtDocSize(it.fileSize)) + "</td><td>" + esc(relTime(it.deletedAt)) + "</td>";
    const tdDays = document.createElement("td");
    const dl = Number(it.daysLeft);
    tdDays.textContent = isFinite(dl) && dl > 0 ? (T("剩 ") + dl + T(" 天")) : T("已到期");
    tr.appendChild(tdDays);
    const tdOp = document.createElement("td");
    const rs = mkGhostSm(T("还原"), () => restoreTrashItem(it));
    const pd = mkGhostSm(T("彻底删除"), () => purgeTrashItem(it));
    pd.style.marginLeft = "6px";
    tdOp.appendChild(rs); tdOp.appendChild(pd);
    tr.appendChild(tdOp);
    tbody.appendChild(tr);
  });
  if (els.empty) els.empty.classList.toggle("hide", (items || []).length > 0);
}
async function restoreTrashItem(it) {
  const { resp, body } = await api("/api/docs/trash/restore", { method: "POST", body: JSON.stringify({ ids: [it.id] }) });
  if (!resp.ok) { toast((body.message || T("还原失败")) + " (HTTP " + resp.status + ")", false); return; }
  const d = (body && body.data) || {};
  const unN = (d.unknown || []).length;
  toast(T("已还原：") + (it.title || it.id) + (unN ? T("（该项已不可还原）") : ""), unN === 0);
  loadDocsTrash();
}
async function purgeTrashItem(it) {
  if (!(await Dialog.confirm({ message: T("彻底删除「") + (it.title || it.id) + T("」？") + T("此操作不可恢复。"), danger: true }))) return;
  const { resp } = await api("/api/docs/trash/" + encodeURIComponent(it.id), { method: "DELETE" });
  if (resp.ok || resp.status === 204) { toast(T("已彻底删除：") + (it.title || it.id)); loadDocsTrash(); }
  else toast(T("彻底删除失败 (HTTP ") + resp.status + ")", false);
}
async function purgeAllTrash() {
  if (!(await Dialog.confirm({ message: T("清空回收站？") + T("所有已删项将被彻底删除，不可恢复。"), danger: true }))) return;
  const { resp, body } = await api("/api/docs/trash", { method: "DELETE" });
  if (resp.ok) {
    const d = (body && body.data) || {};
    toast(T("回收站已清空（") + (d.purgedCount != null ? d.purgedCount : 0) + T(" 项）"));
    loadDocsTrash();
  } else toast((body.message || T("清空失败")) + " (HTTP " + resp.status + ")", false);
}
async function purgeExpiredTrash() {
  const { resp, body } = await api("/api/docs/trash/purge-expired", { method: "POST" });
  if (resp.ok) {
    const d = (body && body.data) || {};
    toast(T("到期清理完成（") + (d.purgedCount != null ? d.purgedCount : 0) + T(" 项）"));
    loadDocsTrash();
  } else toast((body.message || T("清理失败")) + " (HTTP " + resp.status + ")", false);
}
/* ===== OFF-16 + 块批注：块文档列表与详情模态 =====
 * 契约：GET /api/docs/block → {items:[{id,title,contentText,version,...}]}（列表无 blocks）；GET /api/docs/block/{id} →
 * {id,title,blocks,contentText,version,...}；PUT /api/docs/block/{id}/cell {blockId,row,col,version,content|cell 恰一}
 * （乐观锁 409=版本冲突提示重载；表格块=BlockNote {id,type:"table",content:{rows:[[{type:"cell",content:[inline]}]]}}）。
 * 行列增删/列宽/公式=整文档 PUT 契约边界——UI 不做（任务书口径）。 */
async function loadDocBlocks() {
  const els = docsBlocksEls; if (!els || !els.table) return;
  const tbody = els.table.querySelector("tbody"); tbody.innerHTML = "";
  const { resp, body } = await api("/api/docs/block");
  if (!resp.ok) { failMsg(els.msg, T("块文档加载失败 (HTTP ") + resp.status + ")", loadDocBlocks); return; }
  const items = (body.data && body.data.items) || [];
  items.forEach(d => {
    const tr = document.createElement("tr"); tr.innerHTML = "<td>" + esc(d.title || d.id || "-") + "</td><td>v" + esc(String(d.version != null ? d.version : "-")) + "</td><td>" + esc(relTime(d.updatedAt)) + "</td>";
    const td = document.createElement("td");
    const open = mkGhostSm(T("阅读"), () => openBlockDocDetail(d.id));
    const del = mkGhostSm(T("删除"), () => delBlockDocSoft(d.id, d.title));
    del.style.marginLeft = "6px";
    td.appendChild(open); td.appendChild(del);
    tr.appendChild(td);
    tbody.appendChild(tr);
  });
  if (els.empty) els.empty.classList.toggle("hide", items.length > 0);
  const cnt = els.count;
  if (cnt) cnt.textContent = items.length ? (T("共 ") + items.length + T(" 篇")) : "";
}
async function delBlockDocSoft(id, title) {
  if (!(await Dialog.confirm({ message: T("确认删除文档「") + (title || id) + T("」？") + T("将移入回收站，保留期内可还原。"), danger: true }))) return;
  const { resp, body } = await api("/api/docs/block/" + encodeURIComponent(id), { method: "DELETE" });
  if (resp.ok) { softDeletedToast(body, title); loadDocBlocks(); }
  else toast((body.message || T("删除失败")) + " (HTTP " + resp.status + ")", false);
}
/* BlockNote inline 递归取纯文本（{type:"text",text} 或嵌套结构；表格单元格同口径）。 */
function blockInlineText(node) {
  if (node == null) return "";
  if (typeof node === "string") return node;
  if (Array.isArray(node)) return node.map(blockInlineText).join("");
  if (typeof node === "object") {
    if (typeof node.text === "string") return node.text;
    if (node.content != null) return blockInlineText(node.content);
  }
  return "";
}
async function openBlockDocDetail(id) {
  const { resp, body } = await api("/api/docs/block/" + encodeURIComponent(id));
  if (!resp.ok) { toast(T("块文档加载失败 (HTTP ") + resp.status + ")", false); return; }
  const d = (body && body.data) || {};
  const st = { id: d.id || id, title: d.title || "-", version: d.version, blocks: Array.isArray(d.blocks) ? d.blocks : [], rerender: null };
  const wrap = document.createElement("div"); wrap.style.cssText = "display:flex;gap:16px;align-items:flex-start";
  const left = document.createElement("div"); left.style.cssText = "flex:1 1 58%;min-width:0;max-height:62vh;overflow:auto";
  const right = document.createElement("div"); right.style.cssText = "flex:1 1 42%;min-width:300px;border-left:1px solid var(--color-border);padding-left:14px";
  wrap.appendChild(left); wrap.appendChild(right);
  // 右栏=批注面板（OFF-14 块文档形态：block 锚——点各块「批注」选定锚点后添加）
  const panel = buildAnnotPanel({ target: { blockDocId: st.id }, anchorMode: "block" });
  right.appendChild(panel.node);
  function renderLeft() {
    left.innerHTML = "";
    const head = document.createElement("div"); head.style.cssText = "display:flex;align-items:center;gap:8px;margin-bottom:8px";
    const vt = document.createElement("span"); vt.className = "msg"; vt.textContent = T("当前版本：") + (st.version != null ? st.version : "-");
    head.appendChild(vt); head.appendChild(mkGhostSm(T("刷新"), () => reloadBlockDoc(st)));
    left.appendChild(head);
    const list = document.createElement("div");
    (st.blocks || []).forEach(b => list.appendChild(renderBlockNode(b, st, panel)));
    if (!(st.blocks || []).length) list.appendChild(EmptyState.node({ text: T("该文档暂无块") }));
    left.appendChild(list);
  }
  st.rerender = renderLeft;
  renderLeft();
  Modal.open({ title: T("块文档：") + st.title, bodyEl: wrap,
    actions: [{ label: T("关闭"), kind: "ghost", onClick: () => Modal.close() }] });
  panel.refresh();
}
async function reloadBlockDoc(st) {
  const { resp, body } = await api("/api/docs/block/" + encodeURIComponent(st.id));
  if (!resp.ok) { toast(T("重新加载失败 (HTTP ") + resp.status + ")", false); return false; }
  const d = (body && body.data) || {};
  st.version = d.version; st.blocks = Array.isArray(d.blocks) ? d.blocks : [];
  if (st.rerender) st.rerender();
  return true;
}
function renderBlockNode(b, st, panel) {
  const row = document.createElement("div"); row.style.cssText = "display:flex;gap:8px;align-items:flex-start;padding:6px 0;border-bottom:1px dashed var(--color-border)";
  const main = document.createElement("div"); main.style.cssText = "flex:1;min-width:0";
  const type = String((b && b.type) || "block");
  const tag = document.createElement("span"); tag.style.cssText = "font-size:11px;color:var(--color-ink3);border:1px solid var(--color-border);border-radius:4px;padding:0 4px;margin-right:6px";
  tag.textContent = type;
  main.appendChild(tag); main.appendChild(renderBlockContent(b, st));
  const ops = document.createElement("span"); ops.style.cssText = "flex:0 0 auto";
  // OFF-14：块批注入口——把该块 id 设为面板 block 锚（面板添加按钮随之解禁）
  ops.appendChild(mkGhostSm(T("批注"), () => panel.setAnchor({ anchorKind: "block", anchor: { blockId: String((b && b.id) || "") } })));
  row.appendChild(main); row.appendChild(ops);
  return row;
}
function renderBlockContent(b, st) {
  const box = document.createElement("div");
  const type = String((b && b.type) || "");
  const text = blockInlineText(b && b.content);
  if (type === "table") {
    const rows = (b.content && b.content.rows) || [];
    const table = document.createElement("table"); table.style.cssText = "border-collapse:collapse;width:100%;margin:4px 0";
    rows.forEach((r, ri) => {
      const tr = document.createElement("tr");
      (Array.isArray(r) ? r : []).forEach((cell, ci) => {
        const td = document.createElement("td"); td.style.cssText = "border:1px solid var(--color-border);padding:4px 6px;vertical-align:top";
        td.textContent = blockInlineText(cell && cell.content);
        // OFF-16：单元格编辑入口（乐观锁 PUT；409 处理在 editBlockCell 内）
        const eb = mkGhostSm(T("编辑"), () => editBlockCell(st, String((b && b.id) || ""), ri, ci, td.textContent));
        eb.style.marginLeft = "6px";
        td.appendChild(eb);
        tr.appendChild(td);
      });
      table.appendChild(tr);
    });
    box.appendChild(table);
    return box;
  }
  if (type === "heading") {
    const h = document.createElement("h" + Math.min(6, Math.max(1, Number((b.props && b.props.level) || 1) || 1)));
    h.style.cssText = "margin:4px 0"; h.textContent = text;
    box.appendChild(h);
    return box;
  }
  if (type === "bulletListItem" || type === "numberedListItem") {
    box.style.whiteSpace = "pre-wrap"; box.textContent = (type === "bulletListItem" ? "• " : "1. ") + text;
    return box;
  }
  if (type === "code") {
    const pre = document.createElement("pre"); pre.className = "code"; pre.style.cssText = "white-space:pre-wrap;margin:4px 0";
    pre.textContent = text;
    box.appendChild(pre);
    return box;
  }
  if (type === "image") {
    const url = (b.props && (b.props.url || b.props.link)) || "";
    if (url) { const img = document.createElement("img"); img.src = url; img.style.cssText = "max-width:100%"; box.appendChild(img); }
    else box.textContent = "[image]";
    return box;
  }
  box.style.whiteSpace = "pre-wrap"; box.textContent = text || (type ? "[" + type + "]" : "");
  return box;
}
/* OFF-16 单元格写入：content=替换 inline 内容数组（服务端保留原 cell 其余属性合并）。
 * 409=版本冲突→重新拉取最新 blocks/version 重渲并提示重试（任务书「version 冲突 409 提示重载」）。 */
async function editBlockCell(st, blockId, row, col, curText) {
  const v = await Dialog.prompt({ title: T("编辑单元格") + "（" + (row + 1) + "," + (col + 1) + "）", value: curText || "" });
  if (v == null) return;
  const { resp, body } = await api("/api/docs/block/" + encodeURIComponent(st.id) + "/cell", {
    method: "PUT",
    body: JSON.stringify({ blockId: blockId, row: row, col: col, version: st.version, content: [{ type: "text", text: v, styles: {} }] })
  });
  if (resp.ok) {
    const d = (body && body.data) || {};
    if (d.version != null) st.version = d.version;
    toast(T("单元格已更新") + " v" + st.version);
    if (st.rerender) st.rerender();
  } else if (resp.status === 409) {
    const okReload = await reloadBlockDoc(st);
    toast(okReload ? T("版本冲突——已重新加载最新内容，请重试编辑") : T("版本冲突且重新加载失败，请关闭后重试"), false);
  } else {
    toast((body.message || T("保存失败")) + " (HTTP " + resp.status + ")", false);
  }
}
/* ===== OFF-14 批注面板（文档/块文档详情模态共用） =====
 * 契约：POST /api/docs/annotation（{docId⊕blockDocId 恰一, anchorKind 闭集 block/pdf_page/cfi/epub_cfi/range/form_field,
 * anchor JSON 对象, body?, color?≤16}；重复锚 422；目标须存活——非属主/已删=404）；GET ?doc_id=&block_doc_id=&cursor=&limit=
 *（键集分页 {items,nextCursor,limit}，cursor=nextCursor 原样回传）；PUT /{id}（LWW rev+1，anchor/body/color/resolved 至少一，
 * 已删=404）；DELETE /{id}（软删幂等）。锚型按文档形态：块文档=block（点各块「批注」选锚）；PDF=pdf_page（CSP
 * default-src 'self' 无 frame-src→iframe 嵌 PDF 被拦，改新窗预览+页码手填）；MD=range（字符范围+选区读取）。 */
const ANNOT_COLORS = ["#eab308", "#f97316", "#ef4444", "#ec4899", "#a855f7", "#22c55e", "#0ea5e9", "#94a3b8"];
/* color 为服务端存量串→CSS 注入防护：仅十六进制色值进 style（本 UI 色输入全为预设 hex）。 */
function annotSafeColor(c) {
  return /^#[0-9a-fA-F]{3,8}$/.test(String(c || "")) ? String(c) : null;
}
function annotAnchorSummary(a) {
  const kind = String(a.anchorKind || "");
  const anc = (a.anchor && typeof a.anchor === "object") ? a.anchor : {};
  if (kind === "block") return T("块 ") + String(anc.blockId || "-");
  if (kind === "pdf_page") return T("PDF 第 ") + String(anc.page != null ? anc.page : "-") + T(" 页");
  if (kind === "range") return String(anc.start != null ? anc.start : 0) + "–" + String(anc.end != null ? anc.end : 0);
  return kind + " " + JSON.stringify(anc).slice(0, 48);
}
/* 选区→root 内字符范围（range 锚自动填充；无选区/不在容器内=null）。 */
function selectionRangeIn(root) {
  try {
    const sel = window.getSelection ? window.getSelection() : null;
    if (!sel || sel.rangeCount === 0 || sel.isCollapsed) return null;
    const range = sel.getRangeAt(0);
    if (!root || typeof root.contains !== "function" || !root.contains(range.commonAncestorContainer)) return null;
    const pre = range.cloneRange();
    pre.selectNodeContents(root); pre.setEnd(range.startContainer, range.startOffset);
    const start = pre.toString().length;
    return { start: start, end: start + range.toString().length };
  } catch (e) { return null; }
}
function buildAnnotPanel(cfg) {
  // cfg: { target: {docId} 或 {blockDocId}, anchorMode: "block"|"pdf_page"|"range", contentEl?（range 选区读取容器） }
  const st = { items: [], cursor: null, busy: false, color: null, anchor: null };
  const node = document.createElement("div");
  const head = document.createElement("div"); head.style.cssText = "font-weight:600;margin-bottom:6px";
  head.textContent = T("批注");
  node.appendChild(head);
  const form = document.createElement("div"); form.style.cssText = "border:1px solid var(--color-border);border-radius:8px;padding:8px;margin-bottom:10px";
  let anchorLabel = null, addBtn = null, pageInput = null, startInput = null, endInput = null;
  if (cfg.anchorMode === "block") {
    anchorLabel = document.createElement("div");
    anchorLabel.className = "msg"; anchorLabel.style.marginBottom = "6px";
    anchorLabel.textContent = T("先在左侧点某个块的「批注」选择锚点");
    form.appendChild(anchorLabel);
  } else if (cfg.anchorMode === "pdf_page") {
    const row = document.createElement("div"); row.className = "form-row"; row.style.marginBottom = "6px";
    const lab = document.createElement("span"); lab.className = "msg"; lab.textContent = T("页码");
    pageInput = document.createElement("input");
    pageInput.type = "number"; pageInput.min = "1"; pageInput.value = "1"; pageInput.style.width = "80px";
    row.appendChild(lab); row.appendChild(pageInput);
    form.appendChild(row);
  } else {
    const row = document.createElement("div"); row.className = "form-row"; row.style.cssText = "margin-bottom:6px;align-items:center";
    const lab = document.createElement("span"); lab.className = "msg"; lab.textContent = T("字符范围");
    startInput = document.createElement("input"); startInput.type = "number"; startInput.min = "0"; startInput.value = "0"; startInput.style.width = "70px";
    const dash = document.createElement("span"); dash.textContent = "–";
    endInput = document.createElement("input"); endInput.type = "number"; endInput.min = "0"; endInput.value = "0"; endInput.style.width = "70px";
    row.appendChild(lab); row.appendChild(startInput); row.appendChild(dash); row.appendChild(endInput);
    if (cfg.contentEl) {
      row.appendChild(mkGhostSm(T("填入所选范围"), () => {
        const r = selectionRangeIn(cfg.contentEl);
        if (!r) { toast(T("请先在正文中选择文本"), false); return; }
        startInput.value = String(r.start); endInput.value = String(r.end);
      }));
    }
    form.appendChild(row);
  }
  const bodyInput = document.createElement("textarea"); bodyInput.rows = 2; bodyInput.placeholder = T("批注内容（可选）");
  bodyInput.style.cssText = "width:100%;resize:vertical";
  form.appendChild(bodyInput);
  const colorRow = document.createElement("div"); colorRow.className = "form-row"; colorRow.style.cssText = "margin-top:6px;align-items:center;flex-wrap:wrap";
  const swatches = [];
  const clearSwatches = () => swatches.forEach(b2 => { b2.style.borderColor = "transparent"; });
  ANNOT_COLORS.forEach(c => {
    const sw = document.createElement("button"); sw.type = "button"; sw.title = c;
    sw.style.cssText = "width:18px;height:18px;border-radius:50%;border:2px solid transparent;background:" + c + ";cursor:pointer;padding:0";
    sw.onclick = () => {
      st.color = st.color === c ? null : c;
      clearSwatches();
      if (st.color) sw.style.borderColor = "var(--color-ink)";
    };
    swatches.push(sw);
    colorRow.appendChild(sw);
  });
  colorRow.appendChild(mkGhostSm(T("无色"), () => { st.color = null; clearSwatches(); }));
  form.appendChild(colorRow);
  const msg = document.createElement("div"); msg.className = "msg";
  form.appendChild(msg);
  addBtn = document.createElement("button");
  addBtn.type = "button"; addBtn.className = "btn btn-sm"; addBtn.style.marginTop = "6px";
  addBtn.textContent = T("添加批注");
  if (cfg.anchorMode === "block") addBtn.disabled = true;
  addBtn.onclick = async () => {
    const pack = collectAnchor();
    if (!pack) { msg.textContent = T("请先选择批注锚点"); return; }
    const payload = Object.assign({}, cfg.target, { anchorKind: pack.anchorKind, anchor: pack.anchor });
    const bv = bodyInput.value;
    if (bv && bv.trim()) payload.body = bv;
    if (st.color) payload.color = st.color;
    const { resp, body } = await api("/api/docs/annotation", { method: "POST", body: JSON.stringify(payload) });
    if (resp.ok) {
      msg.textContent = ""; bodyInput.value = "";
      toast(T("批注已添加"));
      refresh();
    } else msg.textContent = (body.message || T("添加失败")) + " (HTTP " + resp.status + ")";
  };
  form.appendChild(addBtn);
  node.appendChild(form);
  const listBox = document.createElement("div"); listBox.style.cssText = "max-height:40vh;overflow:auto";
  node.appendChild(listBox);
  const moreBtn = mkGhostSm(T("加载更多"), () => fetchPage(false));
  moreBtn.classList.add("hide"); moreBtn.style.marginTop = "6px";
  node.appendChild(moreBtn);
  function collectAnchor() {
    if (cfg.anchorMode === "block") return st.anchor;
    if (cfg.anchorMode === "pdf_page") {
      let p = parseInt(pageInput && pageInput.value, 10);
      if (!isFinite(p) || p < 1) p = 1;
      return { anchorKind: "pdf_page", anchor: { page: p } };
    }
    let s = parseInt(startInput && startInput.value, 10);
    let e2 = parseInt(endInput && endInput.value, 10);
    if (!isFinite(s) || s < 0) s = 0;
    if (!isFinite(e2) || e2 < s) e2 = s;
    return { anchorKind: "range", anchor: { start: s, end: e2 } };
  }
  async function refresh() { st.items = []; st.cursor = null; await fetchPage(true); }
  async function fetchPage(reset) {
    if (st.busy) return;
    st.busy = true; moreBtn.disabled = true;
    const qs = cfg.target.docId != null
      ? "doc_id=" + encodeURIComponent(cfg.target.docId)
      : "block_doc_id=" + encodeURIComponent(cfg.target.blockDocId);
    const { resp, body } = await api("/api/docs/annotation?" + qs + "&limit=100" + (st.cursor ? "&cursor=" + encodeURIComponent(st.cursor) : ""));
    st.busy = false; moreBtn.disabled = false;
    if (!resp.ok) {
      listBox.innerHTML = ""; listBox.appendChild(EmptyState.node({ text: T("批注加载失败 (HTTP ") + resp.status + ")" }));
      return;
    }
    const d = (body && body.data) || {};
    const items = Array.isArray(d.items) ? d.items : [];
    st.items = reset ? items : st.items.concat(items); st.cursor = d.nextCursor || null;
    moreBtn.classList.toggle("hide", !st.cursor);
    renderList();
  }
  function renderList() {
    head.textContent = T("批注") + "（" + st.items.length + "）";
    listBox.innerHTML = "";
    if (!st.items.length) { listBox.appendChild(EmptyState.node({ text: T("暂无批注") })); return; }
    st.items.forEach(a => listBox.appendChild(annotRow(a)));
  }
  function annotRow(a) {
    const row = document.createElement("div"); row.style.cssText = "border-bottom:1px dashed var(--color-border);padding:6px 0";
    const line1 = document.createElement("div"); line1.style.cssText = "display:flex;gap:6px;align-items:baseline";
    const dotColor = annotSafeColor(a.color);
    if (dotColor) {
      const dot = document.createElement("span"); dot.style.cssText = "display:inline-block;width:10px;height:10px;border-radius:50%;background:" + dotColor + ";flex:0 0 auto";
      line1.appendChild(dot);
    }
    const bodyEl = document.createElement("span"); bodyEl.style.cssText = "flex:1;min-width:0;white-space:pre-wrap;word-break:break-word" + (a.resolved ? ";text-decoration:line-through;opacity:.6" : "");
    bodyEl.textContent = a.body || T("（无内容）");
    line1.appendChild(bodyEl);
    if (a.resolved) {
      const rb = document.createElement("span"); rb.className = "msg"; rb.textContent = T("已解决");
      line1.appendChild(rb);
    }
    row.appendChild(line1);
    const line2 = document.createElement("div"); line2.className = "msg"; line2.style.margin = "2px 0";
    line2.textContent = annotAnchorSummary(a) + " · " + relTime(a.updatedAt || a.createdAt) + " · rev" + (a.rev != null ? a.rev : "-");
    row.appendChild(line2);
    const ops = document.createElement("div"); ops.className = "form-row"; ops.style.marginTop = "2px";
    ops.appendChild(mkGhostSm(T("编辑"), async () => {
      const v = await Dialog.prompt({ title: T("编辑批注内容："), value: a.body || "" });
      if (v == null) return;
      const r2 = await api("/api/docs/annotation/" + encodeURIComponent(a.id), { method: "PUT", body: JSON.stringify({ body: v }) });
      if (r2.resp.ok) { toast(T("批注已更新")); refresh(); }
      else if (r2.resp.status === 404) { toast(T("批注已被删除"), false); refresh(); }
      else toast(((r2.body && r2.body.message) || T("更新失败")) + " (HTTP " + r2.resp.status + ")", false);
    }));
    ops.appendChild(mkGhostSm(a.resolved ? T("重开") : T("解决"), async () => {
      const r2 = await api("/api/docs/annotation/" + encodeURIComponent(a.id), { method: "PUT", body: JSON.stringify({ resolved: !a.resolved }) });
      if (r2.resp.ok) refresh();
      else toast(((r2.body && r2.body.message) || T("操作失败")) + " (HTTP " + r2.resp.status + ")", false);
    }));
    const del = mkGhostSm(T("删除"), async () => {
      if (!(await Dialog.confirm({ message: T("删除该批注？"), danger: true }))) return;
      const r2 = await api("/api/docs/annotation/" + encodeURIComponent(a.id), { method: "DELETE" });
      if (r2.resp.ok) { toast(T("批注已删除")); refresh(); }
      else toast(((r2.body && r2.body.message) || T("删除失败")) + " (HTTP " + r2.resp.status + ")", false);
    });
    del.style.marginLeft = "6px";
    ops.appendChild(del);
    row.appendChild(ops);
    return row;
  }
  return {
    node: node,
    refresh: refresh,
    setAnchor(preset) {
      st.anchor = preset;
      if (anchorLabel && preset && preset.anchor && preset.anchor.blockId != null) {
        anchorLabel.textContent = T("锚：块 ") + String(preset.anchor.blockId).slice(0, 8) + "…";
      }
      if (addBtn) addBtn.disabled = false;
    }
  };
}
/* ===== 文档批注模态（上传文档：pdf=pdf_page 锚/md=range 锚）=====
 * CSP default-src 'self'（无 frame-src）→ PDF 预签名直链不可 iframe；左列=「新窗打开预览」按钮（与既有
 * previewDoc window.open 同语义）+ 页码锚定表单。MD 正文 pre 可选中文本（range 锚选区读取）。 */
async function openDocAnnot(d) {
  const wrap = document.createElement("div"); wrap.style.cssText = "display:flex;gap:16px;align-items:flex-start";
  const left = document.createElement("div"); left.style.cssText = "flex:1 1 58%;min-width:0;max-height:62vh;overflow:auto";
  const right = document.createElement("div"); right.style.cssText = "flex:1 1 42%;min-width:300px;border-left:1px solid var(--color-border);padding-left:14px";
  wrap.appendChild(left); wrap.appendChild(right);
  let anchorMode = "range";
  let selectEl = null;
  if (d.format === "pdf") {
    anchorMode = "pdf_page";
    const box = document.createElement("div"); box.style.cssText = "display:flex;flex-direction:column;gap:10px;align-items:flex-start;padding:8px 0";
    const openBtn = document.createElement("button"); openBtn.type = "button"; openBtn.className = "btn";
    openBtn.textContent = T("新窗打开 PDF 预览"); openBtn.onclick = async () => {
      const r2 = await api("/api/docs/" + encodeURIComponent(d.id) + "/preview");
      if (r2.resp.ok && r2.body.data && r2.body.data.url) window.open(r2.body.data.url, "_blank");
      else toast(T("取预览直链失败"), false);
    };
    /* 第283轮（R4 裁决=删）：CSP 解释行删除（新窗预览按钮保留）。 */
    box.appendChild(openBtn);
    left.appendChild(box);
  } else {
    selectEl = document.createElement("pre");
    selectEl.className = "code"; selectEl.style.cssText = "white-space:pre-wrap;max-height:58vh;overflow:auto;margin:0;user-select:text";
    const { resp, body } = await api("/api/docs/" + encodeURIComponent(d.id) + "/content");
    selectEl.textContent = resp.ok ? ((body.data && body.data.text) || "") : T("正文加载失败 (HTTP ") + resp.status + ")";
    left.appendChild(selectEl);
  }
  const panel = buildAnnotPanel({ target: { docId: d.id }, anchorMode: anchorMode, contentEl: selectEl });
  right.appendChild(panel.node);
  Modal.open({ title: T("批注：") + (d.title || d.id || "-"), bodyEl: wrap,
    actions: [{ label: T("关闭"), kind: "ghost", onClick: () => Modal.close() }] });
  panel.refresh();
}

/* 加载期动态生成：子导航按钮（块文档/回收站）+ 两面板（index.html 禁改；幂等守卫见 ensureDocsExtraPanels）。 */
ensureDocsExtraPanels();

  HX.docs = Object.assign(HX.docs || {}, {
    docsSub, renderDocTagTree, loadDocTagManage, createDocTag,
    renameDocTag, deleteDocTag, renderDocTagFilter, loadDocs,
    loadDocManage, uploadDoc, previewDoc,
    /* docs-annot-trash 批：OFF-14/16/25 新逻辑（app.js 别名表禁改→不暴露全局别名，域内闭包接线） */
    delDocSoft, delBlockDocSoft, loadDocsTrash, loadDocBlocks,
    openBlockDocDetail, openDocAnnot, editBlockCell, ensureDocsExtraPanels,
    __live: {
      docTagFilterId: { get: () => docTagFilterId, set: (x) => { docTagFilterId = x; } }
    }
  });
})();
