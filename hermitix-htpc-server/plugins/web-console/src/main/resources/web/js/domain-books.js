/* ===== js/domain-books.js — 书籍域（书架/分类/属性维度/上传）
 * 2026-12-16 批1：自 app.js（4693 行）拆分——机械移动 + 指定修复（主册 §3/§6；归属见批1 manifest）。
 * 2026-12-16 批2：markBooksSub→makeSubnav；维度管理三胞胎→makeFacetManage；原生 prompt/confirm×2→Dialog。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});


let bookCatFilterId = "";
let bookCatFlat = [];
function renderBookCatTree(box, nodes, depth) {
  (nodes || []).forEach(c => {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "cat-node";
    b.style.paddingLeft = (8 + depth * 16) + "px";
    b.setAttribute("data-act", "bcat-pick");
    b.setAttribute("data-id", c.id);
    b.textContent = c.name || "";
    box.appendChild(b);
    if (c.children && c.children.length) renderBookCatTree(box, c.children, depth + 1);
  });
}
function flattenBookCats(nodes, depth, out) {
  (nodes || []).forEach(c => {
    out.push({ id: c.id, name: c.name || "", depth: depth });
    flattenBookCats(c.children, depth + 1, out);
  });
  return out;
}
async function loadBookCatManage() {
  const { resp, body } = await api("/api/books/categories/tree");
  const tbody = $("bookCatTable").querySelector("tbody");
  tbody.innerHTML = "";
  if (!resp.ok) { $("bookCatMsg").textContent = T("分类加载失败 (HTTP ") + resp.status + ")"; return; }
  const roots = body.data || [];
  bookCatFlat = flattenBookCats(roots, 0, []);
  bookCatFlat.forEach(c => {
    const tr = document.createElement("tr");
    const tdName = document.createElement("td");
    tdName.textContent = (c.depth > 0 ? T("(子) ") : "") + c.name;
    const tdDepth = document.createElement("td"); tdDepth.textContent = String(c.depth + 1);
    const tdOp = document.createElement("td");
    const ren = document.createElement("button");
    ren.className = "btn btn-sm ghost"; ren.textContent = T("重命名");
    ren.onclick = () => renameBookCat(c.id, c.name);
    const del = document.createElement("button");
    del.className = "btn btn-sm ghost"; del.style.marginLeft = "6px"; del.textContent = T("删除");
    del.onclick = () => deleteBookCat(c.id, c.name);
    tdOp.appendChild(ren); tdOp.appendChild(del);
    tr.appendChild(tdName); tr.appendChild(tdDepth); tr.appendChild(tdOp);
    tbody.appendChild(tr);
  });
  if (!bookCatFlat.length) tbody.innerHTML = '<tr><td colspan="3" class="empty">暂无分类，请先创建</td></tr>';
  const ps = $("bookCatParent");
  ps.innerHTML = '<option value="">' + T("顶级分类") + '</option>';
  bookCatFlat.forEach(c => {
    const o = document.createElement("option");
    o.value = c.id;
    o.textContent = (c.depth > 0 ? T("(子) ") : "") + c.name;
    ps.appendChild(o);
  });
}
async function createBookCat() {
  const name = $("bookCatName").value.trim();
  if (!name) { $("bookCatMsg").textContent = T("请填写分类名"); return; }
  const parentId = $("bookCatParent").value;
  const spEl = $("catStorage"), pfEl = $("catPrefix");
  const payload = { name: name, parentId: parentId || null };
  if (spEl && spEl.value) payload.storageProfileId = spEl.value;
  if (pfEl && pfEl.value.trim()) payload.storagePrefix = pfEl.value.trim();
  const { resp, body } = await api("/api/books/categories/tree", { method: "POST", body: JSON.stringify(payload) });
  if (resp.ok) { $("bookCatName").value = ""; toast(T("分类已创建：") + name); loadBookCatManage(); renderBookCatFilter(); }
  else { $("bookCatMsg").textContent = (body.message || T("创建失败")) + " (HTTP " + resp.status + ")"; }
}
async function renameBookCat(id, oldName) {
  const name = await Dialog.prompt({ title: T("重命名分类："), value: oldName || "" });
  if (name == null) return;
  const trimmed = name.trim();
  if (!trimmed) { toast(T("分类名不能为空")); return; }
  const { resp, body } = await api("/api/books/categories/tree/" + encodeURIComponent(id), { method: "PUT", body: JSON.stringify({ name: trimmed }) });
  if (resp.ok) { toast(T("已重命名：") + trimmed); loadBookCatManage(); renderBookCatFilter(); }
  else { $("bookCatMsg").textContent = (body.message || T("重命名失败")) + " (HTTP " + resp.status + ")"; }
}
async function deleteBookCat(id, name) {
  if (!(await Dialog.confirm({ message: T("删除分类「") + (name || id) + T("」？该分类下的书籍将失去该分类标记。"), danger: true }))) return;
  const { resp, body } = await api("/api/books/categories/tree/" + encodeURIComponent(id), { method: "DELETE" });
  if (resp.ok) { toast(T("分类已删除：") + (name || id)); loadBookCatManage(); renderBookCatFilter(); }
  else { $("bookCatMsg").textContent = (body.message || T("删除失败")) + " (HTTP " + resp.status + ")"; }
}
async function renderBookCatFilter() {
  const box = $("bookCatTreeBody");
  if (!box) return;
  const { resp, body } = await api("/api/books/categories/tree");
  if (!resp.ok) return;
  bookCatFlat = flattenBookCats(body.data || [], 0, []);
  box.innerHTML = "";
  renderBookCatTree(box, body.data || [], 0);
  document.querySelectorAll("#bookCatTree .cat-node").forEach(b =>
    b.classList.toggle("active", b.getAttribute("data-id") === bookCatFilterId));
}/* ===== 书籍（BK）===== */
/* usability-audit BK2：书架接统一分页助手（offset 形态 + 检索词进 url）。 */
const shelfPager = makePager({
  url: () => {
    const q = $("bookQuery") ? $("bookQuery").value.trim() : "";
    const cat = bookCatFilterId;
    const qs = [];
    if (q) qs.push("q=" + encodeURIComponent(q));
    if (cat) qs.push("category_id=" + encodeURIComponent(cat));
    const facet = $("bookFacetSel") ? $("bookFacetSel").value : "";
    if (facet) qs.push("node=" + encodeURIComponent(facet));
    return "/api/books" + (qs.length ? "?" + qs.join("&") : "");
  },
  size: 50, mode: "offset", button: "shelfMore", info: "shelfPageInfo",
  onError: (resp, body) => { failMsg($("bookMsg"), "书架加载失败 (HTTP " + resp.status + ")", loadShelf); },
  render: (items, reset) => {
    const tbody = $("shelfTable").querySelector("tbody");
    if (reset) tbody.innerHTML = "";
    items.forEach(b => {
    const tr = document.createElement("tr");
    tr.innerHTML = "<td>" + esc(b.title || b.id || "-") + "</td><td>" + esc(b.author || "-") + "</td><td>" + esc((b.format || "-").toUpperCase()) + "</td><td class='prog' data-id='" + esc(b.id || "") + "'>…</td>";
    const td = document.createElement("td");
    const btn = document.createElement("button");
    btn.className = "btn btn-sm";
    btn.textContent = T("阅读");
    btn.onclick = () => openReader(b);
    td.appendChild(btn);
    const taxBtn = mkGhostSm(T("属性 ▾"), () => openTaxPanel("book", b.id));
    taxBtn.style.marginLeft = "6px";
    td.appendChild(taxBtn);
    const csel = document.createElement("select");
    csel.className = "btn-sm";
    csel.style.marginLeft = "6px";
    const def = document.createElement("option");
    def.value = "";
    def.textContent = T("挂分类 ▾");
    csel.appendChild(def);
    bookCatFlat.forEach(c => {
      const o = document.createElement("option");
      o.value = c.id;
      o.textContent = c.name;
      csel.appendChild(o);
    });
    csel.onchange = () => {
      const v = csel.value;
      if (!v) return;
      api("/api/books/" + b.id + "/categories/" + encodeURIComponent(v), { method: "POST" }).then(({ resp }) => {
        if (resp.ok) toast(T("已挂入分类：") + (bookCatFlat.find(x => x.id === v) || {}).name);
        else toast(T("挂分类失败 (HTTP ") + resp.status + ")", false);
        csel.value = "";
      });
    };
    td.appendChild(csel);
    const bdel = mkGhostSm(T("删除"), () => window.__delBook(b.id, b.title));
    bdel.style.marginLeft = "6px";
    td.appendChild(bdel);
    tr.appendChild(td);
    tbody.appendChild(tr);
    api("/api/books/" + b.id + "/progress").then(({ body: pb }) => {
      const cell = tr.querySelector(".prog");
      const pc = pb.data && pb.data.percent || 0;
      cell.innerHTML = "";
      cell.appendChild(progressBar(pc));
    });
  });
    const q = $("bookQuery") ? $("bookQuery").value.trim() : "";
    const zero = shelfPager.st.loaded === 0 && !!q;
    $("shelfEmpty").classList.toggle("hide", shelfPager.st.loaded > 0 || zero);
    $("shelfZero").classList.toggle("hide", !zero);
  }
});
function progressBar(pct) {
  const box = document.createElement("span");
  box.className = "pbar";
  const track = document.createElement("span"); track.className = "track";
  const fill = document.createElement("span"); fill.className = "fill";
  fill.style.width = Math.max(0, Math.min(100, pct)) + "%";
  track.appendChild(fill);
  const txt = document.createElement("span"); txt.className = "txt";
  txt.textContent = pct > 0 ? pct + "%" : T("未读");
  box.appendChild(track); box.appendChild(txt);
  return box;
}
/* 批2（分册1 §1）：markBooksSub 收编为 makeSubnav 工厂实例。
   第250轮·审计实证修复保持：manage 钩子填存储下拉 + 调 loadBookCatManage/loadBookFacets。 */
const booksSub = makeSubnav({
  domain: "books", subnavId: "booksSubnav",
  panels: [["booksBrowse", "browse"], ["booksManage", "manage"]],
  onShow: (key) => { if (key === "manage") { fillStorageSelect("catStorage"); loadBookCatManage(); loadBookFacets(); } }
});
/* ===== 第261轮缺陷修复（主册 §6.3；批0 live 点验 2026-12-16 确证）：BOOK_FACETS / loadBookFacets /
   renderBookFacetManage / createBookDimension 原嵌套于 loadShelf 体内，而 ACTIONS「book-dim-create」
   与 markBooksSub("manage") 在全局引用它们 → 点「创建维度」/进管理页 ReferenceError。
   提升为 domain-books 顶层；四个定义原样搬移，loadShelf 保留原函数体。 ===== */
/* 批2（分册1 §3）：维度管理三胞胎收编为 makeFacetManage；load/render 原名保留为委托（调用点与别名表不变）。
   原空态 HTML-in-i18n 反模式改为 EmptyState 纯文本（文案键不变，en 补裸键）。 */
const bookFacet = makeFacetManage({
  domain: "book", boxId: "bookFacetManage", selId: "bookFacetSel",
  onReload: () => loadBookFacets(),
  empty: "暂无属性维度，先创建一个（如：系列 / 出版社 / 语言）",
  delConfirm: (n) => T("删除属性值「") + n.name + T("」？关联不删除书籍本身。")
});
async function loadBookFacets() { return bookFacet.load(); }
function renderBookFacetManage() { bookFacet.render(); }
async function createBookDimension() {
  const name = ($("bookDimName") ? $("bookDimName").value : "").trim();
  if (!name) { toast(T("请填写维度名"), false); return; }
  const { resp, body } = await api("/api/tax/book/dimensions", { method: "POST", body: JSON.stringify({ name: name }) });
  if (resp.ok) { if ($("bookDimName")) $("bookDimName").value = ""; toast(T("维度已创建：") + name); loadBookFacets(); }
  else toast((body.message || T("创建失败")) + " (HTTP " + resp.status + ")", false);
}
async function loadShelf() {
  booksSub.select("browse");
  renderBookCatFilter();
  renderDomainStats("booksStats", DOMAIN_STATS.books.specs, DOMAIN_STATS.books.extras);
  loadBookFacets();
  shelfPager.reset();
  shelfPager.loadMore();
}
async function uploadBook() {
  const fileInput = $("bookFile");
  const f = fileInput.files && fileInput.files[0];
  const title = $("bookTitle").value;
  if (!f || !title) { $("bookMsg").textContent = T("需要书名与文件"); return; }
  const fmt = f.name.toLowerCase().endsWith(".epub") ? "epub" : "pdf";
  $("bookMsg").textContent = T("上传中…");
  const buf = await f.arrayBuffer();
  const { resp, body } = await api("/api/books/upload?title=" + encodeURIComponent(title) +
    "&author=" + encodeURIComponent($("bookAuthor").value || "") + "&format=" + fmt,
    { method: "POST", body: buf, headers: { "Content-Type": "application/octet-stream" } });
  $("bookMsg").textContent = resp.ok ? T("入库成功") : (body.message || T("上传失败")) + " (HTTP " + resp.status + ")";
  toast(resp.ok ? T("书籍入库成功：") + title : T("书籍上传失败"), resp.ok);
  if (resp.ok) { fileInput.value = ""; loadShelf(); }
}

  HX.books = Object.assign(HX.books || {}, {
    renderBookCatTree, flattenBookCats, loadBookCatManage, createBookCat,
    renameBookCat, deleteBookCat, renderBookCatFilter, progressBar,
    booksSub, bookFacet, uploadBook, loadBookFacets, renderBookFacetManage,
    createBookDimension, loadShelf, shelfPager,
    __live: {
      bookCatFilterId: { get: () => bookCatFilterId, set: (x) => { bookCatFilterId = x; } }
    }
  });
})();
