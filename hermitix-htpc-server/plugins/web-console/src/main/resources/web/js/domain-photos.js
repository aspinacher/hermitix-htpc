/* ===== js/domain-photos.js — 图片域（浏览/网格/灯箱/批量选择/上传/扫描）
 * 2026-12-16 批1：自 app.js（4693 行）拆分——机械移动 + 指定修复（主册 §3/§6；归属见批1 manifest）。
 * 2026-12-16 批2：markPhotoSub→makeSubnav；原生 prompt/confirm×7→Dialog.prompt/Dialog.confirm（消息文案键不变）。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});


/* ===== 图片（VI）===== */
/* 旧 loadDates/loadCategories 已由 refreshPhotoFilters 取代（PH1 分页化时去重，禁两份筛选逻辑） */
/* usability-audit PH1：照片视图接统一分页助手（原 limit=24 硬编码无翻页 = 静默丢条目）。
   url 为函数：日期/分类筛选变化时由分页助手重建请求（reset 由筛选 onchange 触发）。 */
let photoCategoryId = "";
function loadThumb(img, photoId) {
  fetch("/api/vision/photo/" + photoId + "/thumb", { headers: { "Authorization": "Bearer " + token } })
    .then(r => { if (!r.ok) throw new Error("HTTP " + r.status); return r.blob(); })
    .then(b => { img.src = URL.createObjectURL(b); })
    .catch(() => { img.alt = "缩略图加载失败"; });
}
let photoCatFlat = [];
let photoLayout = localStorage.getItem("hermitix_photo_layout") === "list" ? "list" : "grid";
function syncLayoutToggle() {
  document.querySelectorAll(".layout-toggle button").forEach(b =>
    b.classList.toggle("active", (b.getAttribute("data-layout") || "grid") === photoLayout));
}
let photoSideHidden = localStorage.getItem("hermitix_photo_side") === "0";
function syncPhotoSide() {
  const side = $("catSide");
  if (side) side.classList.toggle("hide", photoSideHidden);
  const cols = document.querySelector(".photo-cols");
  if (cols) cols.classList.toggle("noside", photoSideHidden);
  const t = $("photoSideToggle");
  if (t) { t.textContent = photoSideHidden ? "▶" : "◀"; t.title = photoSideHidden ? T("展开分类栏") : T("收起分类栏"); }
}
function syncPhotoCtx() {
  const hit = photoCatFlat.find(c => String(c.id) === photoCategoryId);
  photoCtxRefresh();
  const btn = $("photoUploadBtn");
  if (btn) btn.title = photoCategoryId ? "上传到「" + (hit ? hit.name : "") + "」" : "请先在左侧选择一个分类";
  const nf = $("catNewForm");
  if (nf && !nf.classList.contains("hide")) {
    $("catNameQuick").placeholder = photoCategoryId ? "「" + (hit ? hit.name : "") + T("」下的子分类") : T("顶级分类名");
  }
}
/* 第249轮：侧栏分类改名/删除（用户反馈「分类需要支持删除和重命名」）*/
async function renameCategoryQuick(id) {
  if (!id) return;
  const cur = (photoCatFlat || []).find(c => String(c.id) === String(id));
  const newName = await Dialog.prompt({ title: T("新名称"), value: cur ? cur.name : "" });
  if (newName == null) return;
  const nn = newName.trim();
  if (!nn) { toast(T("名称不能为空")); return; }
  const { resp, body } = await api("/api/vision/categories/" + id, { method: "PUT", body: JSON.stringify({ name: nn }) });
  if (resp.ok) { toast(T("已重命名")); loadAlbums(); loadPhotos(); }
  else toast((body && body.message) || T("重命名失败") + " (HTTP " + resp.status + ")");
}
async function deleteCategoryQuick(id) {
  if (!id) return;
  const cur = (photoCatFlat || []).find(c => String(c.id) === String(id));
  const kids = (photoCatFlat || []).filter(c => String(c.parentId) === String(id)).length;
  const label = cur ? cur.name : id;
  let msg = T("确认删除分类「") + label + T("」？");
  if (kids > 0) msg += " " + T("它的 ") + kids + T(" 个子分类将一并删除。");
  if (!(await Dialog.confirm({ message: msg, danger: true }))) return;
  const { resp, body } = await api("/api/vision/categories/" + id, { method: "DELETE" });
  if (resp.ok) {
    toast(T("分类已删除"));
    if (String(photoCategoryId) === String(id)) { photoCategoryId = ""; }
    loadAlbums(); loadPhotos();
  } else {
    toast((body && body.message) || T("删除失败") + " (HTTP " + resp.status + ")");
  }
}
async function createCategoryQuick() {
  const name = ($("catNameQuick").value || "").trim();
  if (!name) { $("photoMsg").textContent = T("请填写分类名"); return; }
  // 第249轮·用户口径「相册是一级目录，分类是相册内的下级目录」：分类必须建在某个相册下，
  // 用相册内端点（V10 album_id）；没选相册时给出明确提示（而不是建出一个「无家可归」的全局分类）。
  const albId = ($("catNameQuick").getAttribute("data-album") || "") || ($("albumFilter") ? $("albumFilter").value : "");
  if (!albId) { $("photoMsg").textContent = T("请先选择一个相册，再建它的下级分类"); return; }
  const parentId = photoCategoryId || null;
  const { resp, body } = await api("/api/vision/albums/" + albId + "/categories", { method: "POST", body: JSON.stringify({ name: name, parentId: parentId }) });
  if (resp.ok) {
    $("catNameQuick").value = "";
    $("catNewForm").classList.add("hide");
    toast(T("分类已创建：") + name);
    await refreshPhotoFilters();
    loadPhotos();
  } else {
    $("photoMsg").textContent = (body.message || T("创建失败")) + " (HTTP " + resp.status + ")";
  }
}
const photoPager = makePager({
  url: () => {
    const d = $("dateSel").value;
    const alb = $("albumFilter") ? $("albumFilter").value : "";
    const ps = [];
    if (d) ps.push("date=" + encodeURIComponent(d));
    if (photoCategoryId) ps.push("categoryId=" + encodeURIComponent(photoCategoryId));
    if (alb) ps.push("albumId=" + encodeURIComponent(alb));
    return "/api/vision/photos" + (ps.length ? "?" + ps.join("&") : "");
  },
  size: 24, mode: "offset", button: "photoMore", info: "photoPageInfo",
  onError: (resp, body) => { failMsg($("photoMsg"), "照片加载失败 (HTTP " + resp.status + ")", loadPhotos); },
  render: (items, reset) => {
    photoViewIds = items.map(it => it.id);
    const gridMode = photoLayout !== "list";
    $("photoGrid").classList.toggle("hide", !gridMode);
    $("photoList").classList.toggle("hide", gridMode);
    const grid = $("photoGrid");
    const list = $("photoList");
    if (reset) { grid.innerHTML = ""; list.innerHTML = ""; }
    const seenMonth = reset ? {} : (grid._seenMonth || {});
    items.forEach(p => {
      const thumbLoader = (img) => loadThumb(img, p.id);
      if (gridMode) {
        const month = (p.takenAt || "").slice(0, 7);
        const mlabel = month ? month.slice(0, 4) + " 年 " + parseInt(month.slice(5, 7), 10) + " 月" : "未知时间";
        if (!seenMonth[mlabel]) {
          seenMonth[mlabel] = true;
          const h = document.createElement("div");
          h.className = "month-head";
          h.textContent = mlabel;
          grid.appendChild(h);
        }
        const cell = document.createElement("div");
        cell.className = "photo-cell";
        if (photoSelMode) {
          const sb = document.createElement("input");
          sb.type = "checkbox"; sb.className = "sel-box"; sb.setAttribute("data-pid", p.id);
          sb.checked = photoSelSet.has(p.id);
          sb.onclick = (ev) => { ev.stopPropagation(); sb.checked ? photoSelSet.add(p.id) : photoSelSet.delete(p.id); photoSelSyncBar(); };
          cell.classList.toggle("sel-on", sb.checked);
          cell.appendChild(sb);
        }
        const img = document.createElement("img");
        img.alt = p.objectKey;
        img.style.cssText = "background:var(--color-pane)";
        img.title = (p.takenAt || "").replace("T", " ").slice(0, 16);
        const idx = photoViewIds.indexOf(p.id);
        img.onclick = () => { lbOpen(photoViewIds, idx); showDetail(p.id); };
        img.onerror = () => { img.alt = "缩略图加载失败"; };
        thumbLoader(img);
        const ops = document.createElement("div");
        ops.className = "ops";
        const add = document.createElement("button");
        add.className = "btn ghost btn-sm";
        add.textContent = T("加相册");
        add.onclick = () => addToAlbum(p.id);
        ops.appendChild(add);
        cell.appendChild(img); cell.appendChild(ops);
        grid.appendChild(cell);
      } else {
        const row = document.createElement("div");
        row.className = "photo-row";
        if (photoSelMode) {
          const sb = document.createElement("input");
          sb.type = "checkbox"; sb.className = "sel-box"; sb.setAttribute("data-pid", p.id);
          sb.checked = photoSelSet.has(p.id);
          sb.onclick = (ev) => { ev.stopPropagation(); sb.checked ? photoSelSet.add(p.id) : photoSelSet.delete(p.id); photoSelSyncBar(); };
          row.classList.toggle("sel-on", sb.checked);
          row.appendChild(sb);
        }
        const img = document.createElement("img");
        img.alt = p.objectKey;
        img.style.cssText = "background:var(--color-pane)";
        const idx = photoViewIds.indexOf(p.id);
        img.onclick = () => { lbOpen(photoViewIds, idx); showDetail(p.id); };
        img.onerror = () => { img.alt = "缩略图加载失败"; };
        thumbLoader(img);
        const name = document.createElement("div");
        name.className = "pr-name";
        name.textContent = (p.objectKey || "").split("/").pop() || T("(未命名)");
        const time = document.createElement("div");
        time.className = "pr-time";
        time.textContent = (p.takenAt || "").replace("T", " ").slice(0, 16);
        const add = document.createElement("button");
        add.className = "btn ghost btn-sm";
        add.textContent = T("加相册");
        add.onclick = () => addToAlbum(p.id);
        row.appendChild(img); row.appendChild(name); row.appendChild(time); row.appendChild(add);
        list.appendChild(row);
      }
    });
    grid._seenMonth = seenMonth;
    if (photoSelMode) photoSelSyncBar();
    const filtered = !!($("dateSel").value || photoCategoryId || ($("albumFilter") && $("albumFilter").value));
    // 第241轮修正：empty 判据必须看「本批渲染出的条目数」——st.loaded 在 render 之后才累加，
    // 首屏渲染时 loaded 仍是 0，旧判据会把 hide 移除，导致「暂无照片」与真实照片并存（截图可见的怪象）。
    const empty = items.length === 0 && photoPager.st.loaded === 0;
    $("photoEmpty").classList.toggle("hide", !empty || filtered);
    $("photoZero").classList.toggle("hide", !empty || !filtered);
  }
});
/* ===== 相册页：底部状态栏（统计紧凑单行，替代页头 stat-strip）===== */
function renderPhotoStatusBar() {
  const bar = $("photoStatusBar");
  if (!bar) return;
  const inPhotos = !$("photoBrowse").classList.contains("hide");
  bar.classList.toggle("hide", !inPhotos);
  if (!inPhotos) return;
  const el = $("photoStatusText");
  el.innerHTML = T("统计加载中…");
  Promise.all([
    api("/api/vision/photos").then(r => (r.body.data || []).length).catch(() => null),
    api("/api/vision/albums").then(r => (r.body.data || []).length).catch(() => null),
    api("/api/vision/categories").then(r => (r.body.data || []).length).catch(() => null)
  ]).then(([ph, al, ca]) => {
    if (!inPhotos || !$("photoStatusBar")) return;
    el.innerHTML = T("照片") + " <b>" + (ph ?? "-") + "</b> · " + T("相册") + " <b>" + (al ?? "-") + "</b> · " + T("分类") + " <b>" + (ca ?? "-") + "</b>";
  });
}

/* ===== 相册页：批量选择（选择模式 + 全选本页 + 批量加相册/移动/删除）===== */
let photoSelMode = false;
const photoSelSet = new Set();
function photoSelSyncBar() {
  const bar = $("photoSelBar");
  if (bar) bar.classList.toggle("hide", !photoSelMode);
  const cnt = $("photoSelCount");
  if (cnt) cnt.textContent = T("已选 ") + photoSelSet.size + T(" 张");
  document.querySelectorAll("#photoGrid .photo-cell, #photoList .photo-row").forEach(cell => {
    const box = cell.querySelector(".sel-box");
    if (box) { box.checked = photoSelSet.has(box.getAttribute("data-pid")); cell.classList.toggle("sel-on", box.checked); }
  });
}
function photoSelSetMode(on) {
  photoSelMode = on;
  const t = $("photoSelToggle");
  if (t) { t.classList.toggle("active", on); t.textContent = on ? T("退出选择") : T("批量选择"); }
  if (!on) { photoSelSet.clear(); }
  photoSelSyncBar();
  if (typeof loadPhotos === "function") loadPhotos();
}
async function photoSelPromptAlbum() {
  if (!photoSelSet.size) { toast(T("请先选择照片"), false); return; }
  const name = await Dialog.prompt({ title: T("把所选 ") + photoSelSet.size + T(" 张加入相册（输入相册名）："), value: "" });
  if (name == null) return;
  const hit = ALBUMS_CACHE.find(a => (a.name || "").trim() === name.trim());
  if (!hit) { toast(T("相册不存在"), false); return; }
  let ok = 0, skip = 0;
  for (const pid of photoSelSet) {
    const { resp } = await api("/api/vision/albums/" + hit.id + "/photos", { method: "POST", body: JSON.stringify({ photoId: pid }) });
    if (resp.ok) ok++; else skip++;
  }
  toast(T("已加入相册「") + hit.name + "」：" + ok + T(" 张") + (skip ? T("（" + skip + T(" 张失败/已在）")) : ""), skip === 0);
  $("photoMsg").textContent = T("批量加相册完成：") + ok + " / " + photoSelSet.size;
  // 第260轮：加完也刷新（相册计数会变），并退出选择态（与移动/删除一致）
  photoSelSet.clear(); photoSelSyncBar(); loadPhotos(); renderPhotoStatusBar();
}
async function photoSelPromptMove() {
  if (!photoSelSet.size) { toast(T("请先选择照片"), false); return; }
  const name = await Dialog.prompt({ title: T("把所选 ") + photoSelSet.size + T(" 张移动到分类（输入分类名）："), value: "" });
  if (name == null) return;
  const hit = (photoCatFlat || []).find(c => (c.name || "").trim() === name.trim());
  if (!hit) { toast(T("分类不存在"), false); return; }
  let ok = 0, fail = 0;
  for (const pid of photoSelSet) {
    const { resp } = await api("/api/vision/photo/" + pid + "/move", { method: "POST", body: JSON.stringify({ categoryId: hit.id }) });
    resp.ok ? ok++ : fail++;
  }
  toast(T("批量移动完成：成功 ") + ok + T(" 失败 ") + fail, fail === 0);
  $("photoMsg").textContent = T("批量移动完成：") + ok + " / " + photoSelSet.size;
  photoSelSet.clear(); photoSelSyncBar(); loadPhotos(); renderPhotoStatusBar();
}
async function photoSelDelete() {
  if (!photoSelSet.size) { toast(T("请先选择照片"), false); return; }
  if (!(await Dialog.confirm({ message: T("确认删除所选 ") + photoSelSet.size + T(" 张照片？此操作不可恢复。"), danger: true }))) return;
  let ok = 0, fail = 0;
  for (const pid of photoSelSet) {
    const { resp } = await api("/api/vision/photo/" + pid, { method: "DELETE" });
    resp.ok ? ok++ : fail++;
  }
  toast(T("批量删除完成：成功 ") + ok + T(" 失败 ") + fail, fail === 0);
  $("photoMsg").textContent = T("批量删除完成：") + ok + " / " + photoSelSet.size;
  photoSelSet.clear(); photoSelSyncBar(); loadPhotos(); renderPhotoStatusBar();
}

async function loadPhotos() {
  photoSub.select("browse");
  renderPhotoStatusBar();
  syncLayoutToggle();
  syncPhotoSide();
  if (!(await refreshPhotoFilters())) return;
  // 第238轮：选中相册已加锁且未解锁 → 先弹解锁框，不发无效请求
  const alb = $("albumFilter") ? $("albumFilter").value : "";
  if (alb && !albumToken(alb)) {
    const hit = (window.__ALBUMS || []).find(a => String(a.id) === String(alb));
    const st = await api("/api/vision/albums/" + alb + "/password");
    if (st.resp.ok && st.body && st.body.data && st.body.data.hasPassword) {
      openAlbumPw("unlock", alb, hit ? hit.name : "");
      $("photoMsg").textContent = T("该相册已加锁，请先解锁");
      return;
    }
  }
  photoPager.reset();
  photoPager.loadMore();
}
function buildCategoryTree(flat) {
  const roots = [];
  const byId = {};
  (flat || []).forEach(x => { if (x && x.id != null) byId[x.id] = x; });
  (flat || []).forEach(x => {
    if (!x || x.id == null) return;
    const p = x.parentId ? byId[x.parentId] : null;
    if (p) { (p.children = p.children || []).push(x); }
    else { roots.push(x); }
  });
  return roots;
}
function renderCategoryTree(box, nodes, depth, albumId) {
  (nodes || []).forEach(x => {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "cat-node" + (depth > 0 ? " cat-sub" : "");
    b.style.paddingLeft = (8 + depth * 16) + "px";
    b.setAttribute("data-act", "cat-pick");
    b.setAttribute("data-id", x.id);
    if (albumId) b.setAttribute("data-album", albumId);
    b.textContent = x.name;
    const cnt = document.createElement("span");
    cnt.className = "cat-cnt";
    cnt.textContent = " (" + (x.photoCount || 0) + ")";
    b.appendChild(cnt);
    // 第249轮·用户反馈「分类需要支持删除和重命名」：侧栏节点上直接给操作（悬停显示）
    const ops = document.createElement("span");
    ops.className = "cat-node-ops";
    const rn = document.createElement("button");
    rn.type = "button"; rn.className = "cat-node-op"; rn.title = T("重命名");
    rn.textContent = "✎"; rn.setAttribute("data-act", "cat-rename"); rn.setAttribute("data-id", x.id);
    const del = document.createElement("button");
    del.type = "button"; del.className = "cat-node-op"; del.title = T("删除");
    del.textContent = "🗑"; del.setAttribute("data-act", "cat-delete"); del.setAttribute("data-id", x.id);
    ops.appendChild(rn); ops.appendChild(del);
    b.appendChild(ops);
    box.appendChild(b);
    if (x.children && x.children.length) renderCategoryTree(box, x.children, depth + 1);
  });
}
/* ===== 第236轮：侧栏两级树——相册入侧栏（与分类并列，组标题区分语义）===== */
let ALBUM_SIDEBAR_IDS = new Set();
/* ===== 第249轮·用户口径「相册是一级目录，分类是相册内的二三级目录」=====
   侧栏由「两组并列」改为「一棵树」：相册（一级）→ 分类（二级）→ 子分类（三级）。
   分类经 GET /api/vision/albums/{id}/categories 取得（V10 迁移给 vision_category 补 album_id）。 */
function renderAlbumSidebar(albums) {
  const box = $("albumTreeBody");
  if (!box) return;
  box.innerHTML = "";
  ALBUM_SIDEBAR_IDS = new Set();
  const all = document.createElement("button");
  all.type = "button"; all.className = "cat-node cat-root";
  all.setAttribute("data-act", "album-pick"); all.setAttribute("data-id", "");
  all.textContent = T("全部相册");
  box.appendChild(all);
  (albums || []).forEach(a => {
    ALBUM_SIDEBAR_IDS.add(String(a.id));
    const b = document.createElement("button");
    b.type = "button"; b.className = "cat-node cat-album";
    b.setAttribute("data-act", "album-pick"); b.setAttribute("data-id", a.id);
    b.textContent = "📁 " + (a.name || "-");
    const cnt = document.createElement("span");
    cnt.className = "cat-cnt";
    cnt.textContent = " (" + (a.photoCount == null ? 0 : a.photoCount) + ")";
    b.appendChild(cnt);
    if (a.passwordEnabled) {
      const lock = document.createElement("span");
      lock.className = "cat-cnt"; lock.title = T("已设置口令，点击需解锁"); lock.textContent = " 🔒";
      b.appendChild(lock);
    }
    // 第249轮·用户反馈「创建分类的按钮位置不对」：＋ 移到相册行上（分类是它的下级目录）
    const plus = document.createElement("button");
    plus.type = "button";
    plus.className = "cat-node-add";
    plus.title = T("在此相册下新建分类");
    plus.setAttribute("data-act", "cat-new-under");
    plus.setAttribute("data-album", a.id);
    plus.textContent = "＋";
    b.appendChild(plus);
    box.appendChild(b);
    const holder = document.createElement("div");
    holder.className = "cat-subtree";
    box.appendChild(holder);
    // 异步取该相册内的分类树（失败不阻塞侧栏其余部分）
    api("/api/vision/albums/" + a.id + "/categories").then(({ body }) => {
      const tree = buildCategoryTree(body.data || []);
      renderCategoryTree(holder, tree, 1, a.id);
      markAlbumActive();
    }).catch(() => {});
  });
  if (!(albums || []).length) {
    const e = document.createElement("div");
    e.className = "msg"; e.style.padding = "4px 6px";
    e.textContent = T("暂无相册（管理页可建）");
    box.appendChild(e);
  }
  markAlbumActive();
}
function markAlbumActive() {
  const cur = $("albumFilter") ? $("albumFilter").value : "";
  document.querySelectorAll("#albumTreeBody .cat-node").forEach(b => {
    const id = b.getAttribute("data-id") || "";
    // 根节点（全部相册）不参与高亮，避免与侧栏头部「全部照片」双高亮
    b.classList.toggle("active", id !== "" && id === cur);
  });
}

// 第248轮·用户反馈「相册与分类的关系不明确」：ctx 标题同时显示已选中的相册与分类，
// 之前点完相册再点分类会把相册标题覆盖掉（筛选条件其实还在生效，但用户看不见）。
// 相册筛选态在 #albumFilter.value，分类名从 photoCatFlat 取（与 syncPhotoCtx 同源）。
function photoCtxCompose() {
  const parts = [];
  const albId = ($("albumFilter") && $("albumFilter").value) || "";
  if (albId) {
    const hit = (window.__ALBUMS || []).find(x => String(x.id) === String(albId));
    parts.push(T("相册 · ") + (hit ? (hit.name || albId) : albId));
  }
  if (photoCategoryId) {
    const c = photoCatFlat.find(x => String(x.id) === String(photoCategoryId));
    parts.push(T("分类 · ") + (c ? (c.name || photoCategoryId) : photoCategoryId));
  }
  if (!parts.length) return T("全部照片");
  return parts.join("  +  ");
}
function photoCtxRefresh() {
  const ctx = $("photoCtxName");
  if (ctx) ctx.textContent = photoCtxCompose();
}
function pickAlbum(id) {
  const sel = $("albumFilter");
  if (sel) { sel.value = id || ""; }
  if (!id && $("dateSel")) { /* keep date filter; album cleared only */ }
  markAlbumActive();
  photoCtxRefresh();
  loadPhotos();
}
function markCategoryActive() {
  document.querySelectorAll("#catTree .cat-node").forEach(b =>
    b.classList.toggle("active", b.getAttribute("data-id") === photoCategoryId));
}
async function loadCategoryManage() {
  const { resp, body } = await api("/api/vision/categories");
  const box = $("catManageTree");
  box.innerHTML = "";
  if (!resp.ok) { $("catMsg").textContent = T("分类加载失败 (HTTP ") + resp.status + ")"; return; }
  /* 批3（分册1 §3/§6）：手写分类树 cm-row 收编 renderManageRows——树 DFS 前序展平（与原递归追加顺序等价），
   * 行深度缩进经 rowStyle（padding-left=depth*18px，同原）；照片数为 cm-name 尾部 cat-cnt 节点（extras）；
   * 空态走 EmptyState（T("暂无分类，先创建一个顶级分类")，en 裸键已补；原 T() HTML 包裹反模式随之清除，主册 §5.2 第4条）。
   * 原递归函数 renderCatManageTree 随收编删除（唯一调用方即本函数；HX 导出与 app.js 别名表同步移除）。 */
  const flat = [];
  (function walk(nodes, depth) {
    (nodes || []).forEach(c => {
      flat.push({ cat: c, depth: depth });
      if (c.children && c.children.length) walk(c.children, depth + 1);
    });
  })(buildCategoryTree(body.data || []), 0);
  renderManageRows(box, flat, {
    label: (r) => r.cat.name || "-",
    extras: (r) => {
      const cnt = document.createElement("span");
      cnt.className = "cat-cnt";
      cnt.textContent = " (" + (x.photoCount || 0) + ")";
      return [cnt];
    },
    rowStyle: (r) => "padding-left:" + (r.depth * 18) + "px",
    ops: (r) => {
      const c = r.cat;
      return [
        mkGhostSm(T("＋子分类"), () => createSubCategory(c.id, c.name)),
        mkGhostSm(T("改名"), () => renameCategory(c.id, c.name)),
        mkGhostSm(T("删除"), () => deleteCategory(c.id, c.name))
      ];
    },
    empty: "暂无分类，先创建一个顶级分类"
  });
}
async function createSubCategory(parentId, parentName, parentAlbumId) {
  const name = await Dialog.prompt({ title: T("在「") + parentName + T("」下新建子分类："), value: "" });
  if (name == null) return;
  const t = name.trim();
  if (!t) { toast(T("分类名不能为空"), false); return; }
  // 第259轮·用户反馈「创建分类要在创建的位置显示」：子分类也要带 albumId，
  // 否则它album_id=NULL → 浏览页相册树里根本不显示（用户以为「没建在我建的位置」）。
  // 优先继承父分类的相册（真正的「创建位置」），其次用当前选中的相册
  const albId = parentAlbumId || (($("albumFilter") ? $("albumFilter").value : "")) || "";
  const payload = { name: t, parentId: parentId };
  if (albId) payload.albumId = albId;
  const { resp, body } = await api("/api/vision/categories", { method: "POST", body: JSON.stringify(payload) });
  if (resp.ok) { toast(T("分类已创建：") + t); loadCategoryManage(); refreshPhotoFilters(); }
  else { $("catMsg").textContent = (body.message || T("创建失败")) + " (HTTP " + resp.status + ")"; }
}
async function createCategory() {
  const name = $("catName").value.trim();
  if (!name) { $("catMsg").textContent = T("请填写分类名"); return; }
  const { resp, body } = await api("/api/vision/categories", { method: "POST", body: JSON.stringify({ name: name }) });
  if (resp.ok) { $("catName").value = ""; toast(T("分类已创建：") + name); loadCategoryManage(); refreshPhotoFilters(); }
  else { $("catMsg").textContent = (body.message || T("创建失败")) + " (HTTP " + resp.status + ")"; }
}
async function renameCategory(id, oldName) {
  const name = await Dialog.prompt({ title: T("重命名分类："), value: oldName || "" });
  if (name == null) return;
  const trimmed = name.trim();
  if (!trimmed) { toast(T("分类名不能为空")); return; }
  const { resp, body } = await api("/api/vision/categories/" + encodeURIComponent(id), { method: "PUT", body: JSON.stringify({ name: trimmed }) });
  if (resp.ok) { toast(T("已重命名：") + trimmed); loadCategoryManage(); refreshPhotoFilters(); }
  else { $("catMsg").textContent = (body.message || T("重命名失败")) + " (HTTP " + resp.status + ")"; }
}
async function deleteCategory(id, name) {
  if (!(await Dialog.confirm({ message: T("删除分类「") + (name || id) + T("」？该分类下的照片将失去该分类标记。"), danger: true }))) return;
  const { resp, body } = await api("/api/vision/categories/" + encodeURIComponent(id), { method: "DELETE" });
  if (resp.ok || resp.status === 204) { toast(T("分类已删除：") + (name || id)); loadCategoryManage(); refreshPhotoFilters(); }
  else { $("catMsg").textContent = (body.message || T("删除失败")) + " (HTTP " + resp.status + ")"; }
}
/* 批2（分册1 §1）：markPhotoSub 收编为 makeSubnav 工厂实例（原函数内加载钩子→onShow，语义不变）。 */
const photoSub = makeSubnav({
  domain: "photos", subnavId: "photoSubnav",
  panels: [["photoBrowse", "browse"], ["photoManage", "manage"]],
  onShow: (key) => { if (key === "manage") { loadCategoryManage(); loadAlbumStorageOptions(); loadAlbums(); } else { loadAlbums(); } }
});
async function refreshPhotoFilters() {
  const d = $("dateSel");
  const keepD = d.value; // keepC 随 catSel 移除而废止：树选中态由 photoCategoryId 驱动（markCategoryActive 恢复）
  const rd = await api("/api/vision/dates");
  d.innerHTML = '<option value="">' + T("全部日期") + '</option>';
  if (rd.resp.ok) (rd.body.data || []).forEach(x => {
    const o = document.createElement("option"); o.value = x; o.textContent = x; d.appendChild(o);
  });
  d.value = keepD;
  // 第249轮：侧栏改为一棵树后，分类由 renderAlbumSidebar 按相册渲染（V10 album_id）；
  // 这里只保留 photoCatFlat（ctx 标题按 id 找分类名用），不再渲染已删除的 #catTreeBody。
  const rc = await api("/api/vision/categories");
    if (rc.resp.ok) photoCatFlat = rc.body.data || [];
    syncPhotoCtx();
  if (!rd.resp.ok || !rc.resp.ok) {
    failMsg($("photoMsg"), "筛选条件加载失败，请重试", refreshPhotoFilters);
    return false;
  }
  $("photoMsg").textContent = "";
  return true;
}
let LB_LIST = [];
let LB_INDEX = -1;
let photoViewIds = [];
function lbOpen(ids, index) {
  LB_LIST = ids || [];
  LB_INDEX = index;
  const nav = $("lbNav");
  if (nav) nav.classList.toggle("hide", LB_LIST.length < 2);
  lbUpdatePos();
}
function lbUpdatePos() {
  const p = $("lbPos");
  if (p) p.textContent = LB_LIST.length ? (LB_INDEX + 1) + " / " + LB_LIST.length : "";
}
function lbGo(delta) {
  if (LB_LIST.length < 2 || LB_INDEX < 0) return;
  const next = (LB_INDEX + delta + LB_LIST.length) % LB_LIST.length;
  LB_INDEX = next;
  lbUpdatePos();
  showDetail(LB_LIST[next]);
}
async function showDetail(id) {
  const { resp, body } = await api("/api/vision/photo/" + id);
  const el = $("modalBody");
  el.innerHTML = "";
  if (!resp.ok) { el.textContent = T("加载失败 (HTTP ") + resp.status + ")"; openModal(); return; }
  const d = body.data || {};
  const img = document.createElement("img");
  img.alt = d.photo ? d.photo.objectKey : "";
  const blobSrc = (url) => fetch(url, { headers: { "Authorization": "Bearer " + token } })
    .then(r => { if (!r.ok) throw new Error("HTTP " + r.status); return r.blob(); })
    .then(b => URL.createObjectURL(b));
  blobSrc("/api/vision/photo/" + id + "/original")
    .catch(() => blobSrc("/api/vision/photo/" + id + "/thumb"))
    .then(u => { img.src = u; })
    .catch(() => { img.alt = "图片加载失败"; });
  el.appendChild(img);
  const cats = toArr(d.categories).map(c => (c && c.name) || String(c)).join("、") || "无";
  const meta = document.createElement("div");
  meta.textContent = T("文件：") + (d.photo ? d.photo.objectKey : "") + T("  ·  分类：") + cats;
  el.appendChild(meta);
  const annos = d.annotations || [];
  const title = document.createElement("div");
  title.style.cssText = "margin-top:8px;font-weight:600;color:var(--color-ink)";
  title.textContent = T("批注（") + annos.length + T(" 条）");
  el.appendChild(title);
  if (!annos.length) {
    const none = document.createElement("div");
    none.textContent = T("暂无批注");
    none.style.cssText = "color:var(--color-ink3)";
    el.appendChild(none);
  }
  annos.forEach(a => {
    const row = document.createElement("div");
    const pos = (a.regionX != null && a.regionY != null)
      ? " @(" + Math.round(a.regionX * 100) + "%," + Math.round(a.regionY * 100) + "%)" : "";
    row.textContent = "• " + (a.regionX != null ? T("[区域") + pos + "] " : T("[整图] ")) + a.body;
    el.appendChild(row);
  });
  openModal();
}
async function uploadPhotos(input) {
  const files = Array.from(input.files || []);
  if (!files.length) return;
  if (!photoCategoryId) {
    $("photoMsg").textContent = T("请先在左侧选择一个分类，再上传");
    toast(T("请先在左侧选择一个分类，再上传"), false);
    input.value = "";
    return;
  }
  let ok = 0, fail = 0;
  for (let i = 0; i < files.length; i++) {
    const f = files[i];
    $("photoMsg").textContent = T("上传中 ") + (i + 1) + "/" + files.length + "：" + f.name;
    try {
      const bytes = new Uint8Array(await f.arrayBuffer());
      const resp = await fetch("/api/vision/upload?filename=" + encodeURIComponent(f.name) + "&categoryId=" + encodeURIComponent(photoCategoryId), {
        method: "POST",
        headers: { "Content-Type": "application/octet-stream", "Authorization": "Bearer " + token },
        body: bytes
      });
      if (resp.status === 401) {
        expireSession();
        $("uploadMsg").textContent = T("登录已过期，请重新登录后重试");
        return;
      }
      resp.ok ? ok++ : fail++;
    } catch (e) { fail++; }
  }
  $("uploadMsg").textContent = T("上传完成：成功 ") + ok + T(" 失败 ") + fail;
  toast(T("图片上传完成：成功 ") + ok + T(" 失败 ") + fail, fail === 0);
  $("photoMsg").textContent = "";
  input.value = "";
  loadPhotos();
}
async function scanPhotos() {
  $("photoMsg").textContent = T("扫描中…");
  const { resp, body } = await api("/api/vision/scan", { method: "POST" });
  if (resp.ok) {
    const added = body.data && body.data.added || 0, refreshed = body.data && body.data.refreshed || 0;
    $("photoMsg").textContent = T("扫描完成：新增 ") + added + T(" / 刷新 ") + refreshed;
    toast(T("照片库扫描完成：新增 ") + added);
    loadPhotos();
  } else {
    $("photoMsg").textContent = T("扫描失败 (HTTP ") + resp.status + ")";
    toast(T("照片库扫描失败"), false);
  }
}

  HX.photos = Object.assign(HX.photos || {}, {
    loadThumb, syncLayoutToggle, syncPhotoSide, syncPhotoCtx,
    renameCategoryQuick, deleteCategoryQuick, createCategoryQuick, renderPhotoStatusBar,
    photoSelSyncBar, photoSelSetMode, photoSelPromptAlbum, photoSelPromptMove,
    photoSelDelete, loadPhotos, buildCategoryTree, renderCategoryTree,
    renderAlbumSidebar, markAlbumActive, photoCtxCompose, photoCtxRefresh,
    pickAlbum, markCategoryActive, loadCategoryManage,
    createSubCategory, createCategory, renameCategory, deleteCategory,
    photoSub, refreshPhotoFilters, lbOpen, lbUpdatePos,
    lbGo, showDetail, uploadPhotos, scanPhotos,
    photoPager, photoSelSet,
    __live: {
      photoCategoryId: { get: () => photoCategoryId, set: (x) => { photoCategoryId = x; } },
      photoLayout: { get: () => photoLayout, set: (x) => { photoLayout = x; } },
      photoSideHidden: { get: () => photoSideHidden, set: (x) => { photoSideHidden = x; } },
      photoSelMode: { get: () => photoSelMode, set: (x) => { photoSelMode = x; } },
      photoViewIds: { get: () => photoViewIds, set: (x) => { photoViewIds = x; } }
    }
  });
})();
