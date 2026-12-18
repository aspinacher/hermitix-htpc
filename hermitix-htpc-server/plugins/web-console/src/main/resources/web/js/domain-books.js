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
    /* 第278轮·界面整备批：列表平铺切换（用户口径①）——平铺态走 renderBookTiles；默认列表=现状不变 */
    if (HX.viewMode && HX.viewMode.useFlat("books")) renderBookTiles(items);
    else items.forEach(b => {
    const tr = document.createElement("tr");
    tr.innerHTML = "<td>" + esc(b.title || b.id || "-") + "</td><td>" + esc(b.author || "-") + "</td><td>" + esc((b.format || "-").toUpperCase()) + "</td><td class='prog' data-id='" + esc(b.id || "") + "'>…</td>";
    const td = document.createElement("td");
    const btn = document.createElement("button");
    btn.className = "btn btn-sm";
    btn.textContent = T("阅读");
    btn.onclick = () => openReader(b);
    td.appendChild(btn);
    /* 第280轮·R2 行钮收编（BOO-24/BOO-02 增量控件语义全保留）：阅读+想读保留行内；
       属性/状态/挂分类/元数据/删除入「更多 ▾」溢出菜单（row-overflow.js 助手）。
       handler 逐一核实不变：openTaxPanel / bookStatusCycle(b,null,chip) / 挂分类=每分类一项
       （POST /api/books/{id}/categories/{cat} 同原 select onchange）/ openBookMetaDialog / __delBook。
       状态钮文案=「状态 → 下一态」（want→reading→finished 闭集；finished 只读提示同 bookStatusCycle）。 */
    const chip = document.createElement("span");
    chip.className = "badge";
    chip.style.marginLeft = "6px";
    applyBookStatusChip(chip, b.readStatus);
    const titleTd = tr.querySelector("td");
    if (titleTd) titleTd.appendChild(chip);
    const wantBtn = mkGhostSm(bookWantLabel(b), () => bookWantToggle(b, wantBtn, chip));
    wantBtn.style.marginLeft = "6px";
    td.appendChild(wantBtn);
    const bookNextStatus = (st) => st === "want" ? "reading" : (st === "reading" ? "finished" : "want");
    const moreBtn = mkRowMoreBtn(() => {
      const out = [
        { label: T("属性"), fn: () => openTaxPanel("book", b.id) },
        { label: b.readStatus === "finished" ? T("状态") + "：" + bookStatusText("finished") : T("状态") + " → " + bookStatusText(bookNextStatus(b.readStatus)), fn: () => bookStatusCycle(b, null, chip) }
      ];
      bookCatFlat.forEach(c => out.push({ label: T("挂分类") + "：" + (c.name || c.id), fn: () => {
        api("/api/books/" + b.id + "/categories/" + encodeURIComponent(c.id), { method: "POST" }).then(({ resp }) => {
          if (resp.ok) toast(T("已挂入分类：") + (bookCatFlat.find(x => x.id === c.id) || {}).name);
          else toast(T("挂分类失败 (HTTP ") + resp.status + ")", false);
        });
      } }));
      /* 第293轮：分类摘除入口——在役死路由 DELETE /api/books/{id}/categories/{catId}（book-sec2 批双侧从属校验）首次获 UI 入口
         （books-verify ⑳/㉑：路由在役无入口）。子列表=现挂分类枚举→点击 DELETE→过滤刷新/失败 toast（禁静默）。 */
      out.push({ label: T("摘除分类"), fn: () => openBookCatUnlink(b) });
      out.push({ label: T("元数据"), fn: () => openBookMetaDialog(b) });
      out.push({ label: T("删除"), fn: () => window.__delBook(b.id, b.title), danger: true });
      return out;
    });
    moreBtn.style.marginLeft = "6px";
    td.appendChild(moreBtn);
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

/* ===== 第278轮：书籍域平铺卡片——无封面端点 → 首字/📚 占位块；操作与行形态对齐（阅读/属性▾/挂分类▾/状态/想读/元数据/删除）；
 * 阅读状态 chip + 进度：行形态的逐书 progress 拉取为列表视图特有，平铺态以状态 chip 表意（回报披露）。 ===== */
function renderBookTiles(items) {
  const grid = $("bookTileGrid");
  if (!grid) return;
  grid.innerHTML = "";
  const list = Array.isArray(items) ? items : [];
  list.forEach(b => {
    const chip = document.createElement("span");
    chip.className = "badge";
    applyBookStatusChip(chip, b.readStatus);
    const stBtn = mkGhostSm(bookStatusText(b.readStatus), () => bookStatusCycle(b, stBtn, chip));
    const wantBtn = mkGhostSm(bookWantLabel(b), () => bookWantToggle(b, wantBtn, chip));
    const csel = document.createElement("select");
    csel.className = "btn-sm";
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
    const meta = [String(b.author || "-"), String(b.format || "-").toUpperCase()];
    if (chip.textContent) meta.push(chip.textContent);
    /* 游戏库风格重设计批：格式徽章（EPUB/PDF/MD/TXT 等大写；format 缺失不渲染——禁假数据） */
    const fmtBadge = String(b.format || "").trim().toUpperCase();
    grid.appendChild(HX.viewMode.tile({
      cover: HX.viewMode.cover({ title: b.title || b.id, glyph: "📚", badge: fmtBadge }),
      title: b.title || b.id || "-",
      meta: meta,
      ops: [
        mkGhostSm(T("阅读"), () => openReader(b)),
        mkGhostSm(T("属性 ▾"), () => openTaxPanel("book", b.id)),
        csel, stBtn, wantBtn,
        mkGhostSm(T("元数据"), () => openBookMetaDialog(b)),
        mkGhostSm(T("删除"), () => window.__delBook(b.id, b.title))
      ]
    }));
  });
}
/* ===== 第293轮·分类摘除 UI 入口（死路由激活；books-verify ⑳/㉑）=====
 * 流：行更多菜单「摘除分类」→ GET /api/books/{id}/categories 取现挂分类链接（envelope.data=[{id,bookId,categoryId}] 实读）
 * → 「摘除分类：<名>」子列表模态 → 点击 → DELETE /{id}/categories/{catId} →
 * 成功：toast + 书架过滤刷新（shelfPager reset+loadMore；现按该分类过滤时本书从列表消失=过滤语义自洽）；
 * 失败：toast（禁静默）。仅行形态接线（更多菜单=行形态独有；平铺形态分类操作=挂分类 select 现状不变，回报披露）。 */
async function openBookCatUnlink(b) {
  const { resp, body } = await api("/api/books/" + b.id + "/categories");
  if (!resp.ok) { toast(T("分类加载失败 (HTTP ") + resp.status + ")", false); return; }
  const links = body.data || [];
  if (!links.length) { toast(T("本书未挂任何分类")); return; }
  const bodyEl = document.createElement("div");
  links.forEach(l => {
    const catId = String((l && l.categoryId) || "");
    if (!catId) return;
    const catName = (bookCatFlat.find(x => x.id === catId) || {}).name || catId;
    const row = document.createElement("div");
    row.className = "form-row"; row.style.marginBottom = "6px";
    const btn = document.createElement("button");
    btn.type = "button"; btn.className = "btn ghost btn-sm";
    btn.textContent = T("摘除分类：") + catName;
    btn.onclick = () => { Modal.close(); unlinkBookCategory(b, catId, catName); };
    row.appendChild(btn);
    bodyEl.appendChild(row);
  });
  Modal.open({
    title: T("摘除分类"),
    bodyEl: bodyEl,
    actions: [{ label: T("关闭"), kind: "ghost", onClick: () => Modal.close() }]
  });
}
async function unlinkBookCategory(b, catId, catName) {
  const { resp, body } = await api("/api/books/" + b.id + "/categories/" + encodeURIComponent(catId), { method: "DELETE" });
  if (resp.ok || resp.status === 204) {
    toast(T("已摘除分类：") + catName);
    shelfPager.reset();
    shelfPager.loadMore();
  } else {
    toast((body.message || T("摘除分类失败")) + " (HTTP " + resp.status + ")", false);
  }
}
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
  // 2026-12-16 books-reader 批：想读面板为动态注入的第三视图——导航/语言切换重载一律回到浏览（面板不在 booksSub panels 内）。
  hideWantsView();
  ensureBooksExtras();
  renderBookCatFilter();
  renderDomainStats("booksStats", DOMAIN_STATS.books.specs, DOMAIN_STATS.books.extras);
  loadBookFacets();
  loadBookStatsBadge();
  shelfPager.reset();
  shelfPager.loadMore();
}
async function uploadBook() {
  const fileInput = $("bookFile");
  const f = fileInput.files && fileInput.files[0];
  const title = $("bookTitle").value;
  if (!f || !title) { $("bookMsg").textContent = T("需要书名与文件"); return; }
  // 2026-12-16 books-reader 批：扩展名→格式覆盖后端双白名单（电子书 6 + 有声 3，BookFormats ∪ BookAudioFormats）；
  // 未知扩展名客户端拒（旧「非 epub 即 pdf」口径对非 pdf 文件必因服务端字节嗅探 422，见 BOO-11/BOO-21 上传双判）。
  const ext = (f.name.split(".").pop() || "").toLowerCase();
  const fmt = BOOK_UPLOAD_FORMATS.indexOf(ext) >= 0 ? ext : "";
  if (!fmt) { $("bookMsg").textContent = T("不支持的文件格式（支持 epub/pdf/cbz/txt/html/md/mp3/m4a/m4b）"); return; }
  $("bookMsg").textContent = T("上传中…");
  const buf = await f.arrayBuffer();
  const { resp, body } = await api("/api/books/upload?title=" + encodeURIComponent(title) +
    "&author=" + encodeURIComponent($("bookAuthor").value || "") + "&format=" + fmt,
    { method: "POST", body: buf, headers: { "Content-Type": "application/octet-stream" } });
  $("bookMsg").textContent = resp.ok ? T("入库成功") : (body.message || T("上传失败")) + " (HTTP " + resp.status + ")";
  toast(resp.ok ? T("书籍入库成功：") + title : T("书籍上传失败"), resp.ok);
  if (resp.ok) { fileInput.value = ""; loadShelf(); }
}

/* ===== 2026-12-16 books-reader 批（fe-batches 工作包）：BOO-24 想读清单+阅读状态切换 / BOO-02 元数据录入 / 上传格式扩围 =====
 * 动态生成 DOM 先例=批2 #albumPwModal（index.html/shell.js/app.js 冻结，新 UI 一律 JS 注入）；
 * 行为冻结：既有书架分页/分类/属性逻辑不动，只在书架行加增量控件、在 #view-books 尾挂想读面板。 */
const BOOK_UPLOAD_FORMATS = ["epub", "pdf", "cbz", "txt", "html", "md", "mp3", "m4a", "m4b"];
const BOOK_STATUS_TEXT = { want: "想读", reading: "在读", finished: "读完" };
function bookStatusText(st) { return st ? T(BOOK_STATUS_TEXT[st] || st) : T("未标记"); }
function bookWantLabel(b) { return b.readStatus === "want" ? T("移出想读") : T("想读"); }
function applyBookStatusChip(chip, st) {
  if (!chip) return;
  if (!st) { chip.textContent = ""; chip.style.display = "none"; return; }
  chip.style.display = "";
  chip.textContent = BOOK_STATUS_TEXT[st] ? T(BOOK_STATUS_TEXT[st]) : String(st);
}
async function bookStatusCycle(b, btn, chip) {
  const cur = b.readStatus || null;
  if (cur === "finished") { toast(T("状态闭集 want|reading|finished；想读可在想读清单移出"), false); return; }
  const next = cur === null ? "want" : (cur === "want" ? "reading" : "finished");
  const { resp, body } = await api("/api/books/" + b.id + "/status", { method: "PUT", body: JSON.stringify({ status: next }) });
  if (resp.ok) {
    b.readStatus = next;
    if (btn) btn.textContent = bookStatusText(next);
    applyBookStatusChip(chip, next);
    toast(T("状态已更新：") + bookStatusText(next));
    loadBookStatsBadge();
  } else {
    toast((body.message || T("状态更新失败")) + " (HTTP " + resp.status + ")", false);
  }
}
async function bookWantToggle(b, btn, chip) {
  let ok = false, msg = "";
  if (b.readStatus === "want") {
    const r = await api("/api/books/wants/" + encodeURIComponent(b.id), { method: "DELETE" });
    ok = r.resp.ok || r.resp.status === 204;
    if (ok) { b.readStatus = null; msg = T("已移出想读"); }
    else msg = (r.body.message || T("移出失败")) + " (HTTP " + r.resp.status + ")";
  } else {
    const r = await api("/api/books/wants", { method: "POST", body: JSON.stringify({ bookId: b.id }) });
    ok = r.resp.ok || r.resp.status === 201;
    if (ok) { b.readStatus = "want"; msg = T("已加入想读"); }
    else msg = (r.body.message || T("加入失败")) + " (HTTP " + r.resp.status + ")";
  }
  if (btn) btn.textContent = bookWantLabel(b);
  applyBookStatusChip(chip, b.readStatus);
  toast(msg, ok);
  if (ok) loadBookStatsBadge();
}
/* BOO-02 元数据录入：Modal 表单 +「从 OPF 提取」建议值（建议不自动落库，用户确认后经 PUT 提交）。 */
async function openBookMetaDialog(b) {
  const bodyEl = document.createElement("div");
  const mkField = (labelText, input) => {
    const row = document.createElement("div");
    row.style.marginBottom = "8px";
    const l = document.createElement("label");
    l.style.cssText = "display:block;margin-bottom:2px;color:var(--color-ink3)";
    l.textContent = labelText;
    row.appendChild(l); row.appendChild(input);
    bodyEl.appendChild(row);
  };
  const isbnIn = document.createElement("input");
  isbnIn.type = "text"; isbnIn.value = b.isbn || ""; isbnIn.placeholder = T("10/13 位，可带连字符；留空=清除");
  isbnIn.style.width = "100%";
  const pubIn = document.createElement("input");
  pubIn.type = "text"; pubIn.value = b.publisher || ""; pubIn.placeholder = T("留空=清除");
  pubIn.style.width = "100%";
  const yearIn = document.createElement("input");
  yearIn.type = "text"; yearIn.value = b.publishedYear != null ? String(b.publishedYear) : ""; yearIn.placeholder = "1..2200";
  const sumIn = document.createElement("textarea");
  sumIn.rows = 4; sumIn.value = b.summary || ""; sumIn.placeholder = T("留空=清除");
  sumIn.style.width = "100%";
  mkField(T("ISBN"), isbnIn);
  mkField(T("出版社"), pubIn);
  mkField(T("出版年"), yearIn);
  mkField(T("简介"), sumIn);
  const err = document.createElement("div");
  err.className = "msg";
  bodyEl.appendChild(err);
  const refs = { isbn: isbnIn, publisher: pubIn, year: yearIn, summary: sumIn, err: err };
  Modal.open({
    title: T("元数据 · ") + (b.title || b.id || ""),
    bodyEl: bodyEl,
    actions: [
      { label: T("从 OPF 提取"), kind: "ghost", onClick: () => extractBookMetaToForm(b, refs) },
      { label: T("保存"), kind: "primary", onClick: () => saveBookMeta(b, refs) },
      { label: T("取消"), kind: "ghost", onClick: () => Modal.close() }
    ]
  });
}
async function extractBookMetaToForm(b, refs) {
  if ((b.format || "").toLowerCase() !== "epub") { refs.err.textContent = T("仅 EPUB 支持 OPF 自提取"); return; }
  refs.err.textContent = "";
  const { resp, body } = await api("/api/books/" + b.id + "/metadata/extract");
  if (!resp.ok) { refs.err.textContent = (body.message || T("提取失败")) + " (HTTP " + resp.status + ")"; return; }
  const d = body.data || {};
  let filled = 0;
  if (d.isbn) { refs.isbn.value = d.isbn; filled++; }
  if (d.publisher) { refs.publisher.value = d.publisher; filled++; }
  if (d.publishedYear != null) { refs.year.value = String(d.publishedYear); filled++; }
  if (d.summary) { refs.summary.value = d.summary; filled++; }
  toast(filled > 0 ? T("已提取建议值；确认后再保存") : T("OPF 未提取到元数据"), filled > 0);
}
async function saveBookMeta(b, refs) {
  const isbn = refs.isbn.value.trim();
  const publisher = refs.publisher.value.trim();
  const yearRaw = refs.year.value.trim();
  const summary = refs.summary.value.trim();
  if (isbn) {
    const norm = isbn.replace(/[-\s]/g, "").toUpperCase();
    if (!/^(\d{9}[\dX]|\d{12}[\dX])$/.test(norm)) { refs.err.textContent = T("ISBN 非法（需 10/13 位数字，末位可 X）"); return; }
  }
  let year = null;
  if (yearRaw) {
    year = Number(yearRaw);
    if (!Number.isInteger(year) || year < 1 || year > 2200) { refs.err.textContent = T("出版年需为 1..2200 的整数"); return; }
  }
  refs.err.textContent = "";
  // 部分更新口径：未提供=不动、显式 null=清除 → 四字段全量提交（空=清除）
  const payload = { isbn: isbn || null, publisher: publisher || null, publishedYear: year, summary: summary || null };
  const { resp, body } = await api("/api/books/" + b.id + "/metadata", { method: "PUT", body: JSON.stringify(payload) });
  if (resp.ok) {
    const d = body.data || {};
    b.isbn = d.isbn; b.publisher = d.publisher; b.publishedYear = d.publishedYear; b.summary = d.summary;
    Modal.close();
    toast(T("元数据已保存"));
  } else {
    refs.err.textContent = (body.message || T("保存失败")) + " (HTTP " + resp.status + ")";
  }
}
/* BOO-24 想读清单：子导航入口按钮 + 第三面板（动态注入 #view-books）+ /api/books/stats 统计条。 */
let booksExtrasBuilt = false;
function ensureBooksExtras() {
  if (booksExtrasBuilt) return;
  const sub = $("booksSubnav");
  if (!sub) return;
  booksExtrasBuilt = true;
  const btn = document.createElement("button");
  btn.type = "button";
  btn.id = "booksWantsSubBtn";
  btn.textContent = T("想读清单");
  btn.onclick = () => openWantsView();
  sub.appendChild(btn);
  const panel = document.createElement("div");
  panel.id = "booksWants";
  panel.classList.add("hide");
  const head = document.createElement("div");
  head.className = "page-head";
  const h1 = document.createElement("h1");
  h1.textContent = T("想读清单");
  /* 第283轮（R4 裁决=删）：想读清单解释性 desc 删除。 */
  head.appendChild(h1);
  /* 第280轮·R1+R2 想读清单 head 单行化（全站最重 chrome 样本）：统计 inline（六域同款 head-inline 机制，
     loadBookStatsBadge 的 statChip 写入不变）；返回/刷新并入 page-actions 工具行（处理器不变）；
     原独立 stat-strip 行与返回/刷新 form-row 删除。清单卡片化=#booksWantsList grid（index.html R4 块，纯 CSS）。 */
  const strip = document.createElement("div");
  strip.className = "stat-strip head-inline";
  strip.id = "booksWantsStats";
  head.appendChild(strip);
  const actions = document.createElement("div");
  actions.className = "page-actions";
  actions.appendChild(mkGhostSm(T("返回浏览"), () => hideWantsView()));
  actions.appendChild(mkGhostSm(T("刷新"), () => renderWantsList()));
  /* 第283轮·列表平铺覆盖补全：想读清单 [列表|平铺] 切换（js/list-flat.js wire 统一收编接线；默认平铺=第280轮卡片化现状不变）。 */
  const flatTog = document.createElement("div");
  flatTog.className = "layout-toggle";
  flatTog.setAttribute("data-listflat", "wants");
  flatTog.setAttribute("role", "group");
  flatTog.setAttribute("aria-label", T("视图布局切换"));
  [["list", "列表"], ["flat", "平铺"]].forEach(pair => {
    const fb = document.createElement("button");
    fb.type = "button";
    fb.setAttribute("data-flatmode", pair[0]);
    fb.setAttribute("data-i18n", pair[1]);
    fb.textContent = T(pair[1]);
    flatTog.appendChild(fb);
  });
  actions.appendChild(flatTog);
  head.appendChild(actions);
  const list = document.createElement("div");
  list.id = "booksWantsList";
  list.className = "cat-manage-tree";
  panel.appendChild(head); panel.appendChild(list);
  const vb = $("view-books");
  if (vb) vb.appendChild(panel);
}
function hideWantsView() {
  const p = $("booksWants");
  if (p) p.classList.add("hide");
  const btn = $("booksWantsSubBtn");
  if (btn) btn.classList.remove("active");
  const browse = $("booksBrowse");
  if (browse) browse.classList.remove("hide");
  const manage = $("booksManage");
  if (manage) manage.classList.add("hide");
}
function openWantsView() {
  ensureBooksExtras();
  const p = $("booksWants");
  if (p) p.classList.remove("hide");
  const btn = $("booksWantsSubBtn");
  if (btn) btn.classList.add("active");
  const browse = $("booksBrowse");
  if (browse) browse.classList.add("hide");
  const manage = $("booksManage");
  if (manage) manage.classList.add("hide");
  renderWantsList();
  loadBookStatsBadge();
}
async function putBookStatus(bk, status) {
  const { resp, body } = await api("/api/books/" + bk.id + "/status", { method: "PUT", body: JSON.stringify({ status: status }) });
  if (resp.ok) {
    bk.readStatus = status;
    toast(T("状态已更新：") + bookStatusText(status));
    renderWantsList();
    loadBookStatsBadge();
  } else {
    toast((body.message || T("状态更新失败")) + " (HTTP " + resp.status + ")", false);
  }
}
async function renderWantsList() {
  const list = $("booksWantsList");
  if (!list) return;
  list.innerHTML = "";
  list.textContent = T("加载中…");
  const { resp, body } = await api("/api/books/wants?limit=200");
  if (!resp.ok) {
    EmptyState.show(list, { text: T("想读清单加载失败 (HTTP ") + resp.status + ")" });
    return;
  }
  const d = body.data || {};
  const items = d.items || [];
  if (!items.length) {
    EmptyState.show(list, { text: T("想读清单为空，在书架点「想读」加入") });
    return;
  }
  renderManageRows(list, items, {
    label: (bk) => {
      const wrap = document.createElement("span");
      wrap.textContent = (bk.title || bk.id || "-") + (bk.author ? " · " + bk.author : "") + " [" + String(bk.format || "-").toUpperCase() + "]";
      return wrap;
    },
    ops: (bk) => {
      const out = [];
      out.push(mkGhostSm(T("阅读"), () => openReader(bk)));
      out.push(mkGhostSm(T("开始阅读"), () => putBookStatus(bk, "reading")));
      out.push(mkGhostSm(T("标记读完"), () => putBookStatus(bk, "finished")));
      out.push(mkGhostSm(T("移出想读"), async () => {
        const r = await api("/api/books/wants/" + encodeURIComponent(bk.id), { method: "DELETE" });
        if (r.resp.ok || r.resp.status === 204) { bk.readStatus = null; toast(T("已移出想读")); renderWantsList(); loadBookStatsBadge(); }
        else toast((r.body.message || T("移出失败")) + " (HTTP " + r.resp.status + ")", false);
      }));
      return out;
    },
    empty: "想读清单为空，在书架点「想读」加入"
  });
}
async function loadBookStatsBadge() {
  try {
    const { resp, body } = await api("/api/books/stats");
    if (!resp.ok) return;
    const d = body.data || {};
    const rs = d.byReadStatus || {};
    const btn = $("booksWantsSubBtn");
    if (btn) btn.textContent = T("想读清单") + " (" + (rs.want || 0) + ")";
    const strip = $("booksWantsStats");
    if (strip) {
      strip.innerHTML = "";
      statChip(strip, T("总册数"), d.totalBooks);
      statChip(strip, T("想读"), rs.want);
      statChip(strip, T("在读"), rs.reading);
      statChip(strip, T("读完"), rs.finished);
      statChip(strip, T("书签"), d.bookmarks);
      statChip(strip, T("笔记"), d.notes);
    }
  } catch (e) { /* 单项失败不阻断书架 */ }
}

  HX.books = Object.assign(HX.books || {}, {
    renderBookCatTree, flattenBookCats, loadBookCatManage, createBookCat,
    renameBookCat, deleteBookCat, renderBookCatFilter, progressBar,
    booksSub, bookFacet, uploadBook, loadBookFacets, renderBookFacetManage,
    createBookDimension, loadShelf, shelfPager,
    BOOK_UPLOAD_FORMATS, bookStatusText, bookStatusCycle, bookWantToggle, openBookMetaDialog,
    loadBookStatsBadge, ensureBooksExtras, openWantsView, hideWantsView, renderWantsList, putBookStatus,
    /* 第278轮：平铺渲染入口（harness fns/probes 解析经 app.js 别名表） */
    renderBookTiles,
    __live: {
      bookCatFilterId: { get: () => bookCatFilterId, set: (x) => { bookCatFilterId = x; } }
    }
  });

  /* 2026-12-16 首载注入加固（fe-books 修复回报）：想读入口不再单靠 loadShelf 调用时序——
   * 模块加载期即注入一次（defer 脚本执行时 DOM 已解析），未就绪则 DOMContentLoaded 兜底；
   * loadShelf 内的 ensureBooksExtras 调用保留（booksExtrasBuilt 守卫幂等）——双保险，任何首载路径均可靠。 */
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", ensureBooksExtras);
  } else {
    ensureBooksExtras();
  }
})();
