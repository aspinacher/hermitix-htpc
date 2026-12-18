/* ===== js/photo-sidebar-tree.js — 图片域侧栏树（相册→分类层级 + 第290轮相册级/组级折叠）
 * 2026-12-18 第290轮·侧栏折叠批（用户口径「左侧导航栏的相册不能折叠」）：
 * 自 domain-photos.js（786/800 行余量不足，新功能增量触顶→新文件批；
 * 四件套接线先例=settings-storage 批：ASSETS + script 表 + app.js 别名 + harness probes）。
 * 机械移动（函数体不变，除 renderAlbumSidebar 相册行渲染与折叠分支的申报改动）：
 * buildCategoryTree / renderCategoryTree / renderAlbumSidebar / markAlbumActive / ALBUM_SIDEBAR_IDS。
 * 本批新功能：
 * ① 相册级折叠——相册行首 chevron 钮（原生 button：Enter/Space 键盘可达；aria-label+title 随态切换，R4 无解释文案），
 *   点击折叠/展开该相册 .cat-subtree；折叠态隐藏且不拉子树（懒加载语义：展开时才拉，复用第282轮 loadCatSubtree 链）；
 *   持久化 localStorage hermitix_photo_collapse_<albumId>（view-mode/photo_side 先例）。
 * ② 组级折叠——「相册」组头折叠钮（#albumGroupCollapse，index.html 静态 DOM）折叠/展开整个 #albumTreeBody 相册列表
 *   （持久化 hermitix_photo_group；与 photoSideHidden 整体隐藏侧栏语义区分：组级只藏列表·不动侧栏框架）。
 * ③ 内联创建兼容——内联建分类成功后 HX.sidebarCreate.scRefreshSubtree 先调 expandAlbum 展开该相册
 *   （创建后子树自动展开=用户预期·申报语义）；data-subtree 定位刷新兼容折叠态（容器恒在·只切显隐）。
 * 跨文件调用点（domain-photos.js pickAlbum/loadCategoryManage、domain-photos-albums.js loadAlbums）
 * 改 HX.photos.* 命名空间（第282轮纪律）；移动函数注册归属不变（HX.photos）→ app.js 既有别名零改动。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

/* ===== 折叠态持久化（view-mode/photo_side 先例：localStorage 按键、默认展开；try/catch 防存储异常） ===== */
function albCollapsedKey(id) { return "hermitix_photo_collapse_" + id; }
function isAlbumCollapsed(id) { try { return localStorage.getItem(albCollapsedKey(id)) === "1"; } catch (e) { return false; } }
function setAlbumCollapsed(id, on) { try { localStorage.setItem(albCollapsedKey(id), on ? "1" : "0"); } catch (e) { /* 存储不可用忽略 */ } }
const GROUP_COLLAPSE_KEY = "hermitix_photo_group";
function isGroupCollapsed() { try { return localStorage.getItem(GROUP_COLLAPSE_KEY) === "1"; } catch (e) { return false; } }

/* ===== DOM 定位（stub-DOM 兼容：直遍历 albumTreeBody 子节点——render-harness stub 的 querySelectorAll 返回空） ===== */
function treeBox() { return $("albumTreeBody"); }
function findSubtree(albId) {
  const box = treeBox();
  if (!box || !box.children) return null;
  for (let i = 0; i < box.children.length; i++) {
    const c = box.children[i];
    if (c.getAttribute && String(c.getAttribute("data-subtree") || "") === String(albId)) return c;
  }
  return null;
}
function findAlbumRow(albId) {
  const box = treeBox();
  if (!box || !box.children) return null;
  for (let i = 0; i < box.children.length; i++) {
    const c = box.children[i];
    if (c.getAttribute && c.getAttribute("data-act") === "album-pick" && String(c.getAttribute("data-id") || "") === String(albId)) return c;
  }
  return null;
}
function findChevron(albId) {
  const row = findAlbumRow(albId);
  if (!row || !row.children) return null;
  for (let i = 0; i < row.children.length; i++) {
    const c = row.children[i];
    if (c.getAttribute && c.getAttribute("data-tree-chev")) return c;
  }
  return null;
}

/* ===== chevron 可达性+态（aria-label+title 随态切换；R4 无解释文案——按钮语义自明；折叠态加 collapsed 类→CSS 旋转） ===== */
function syncChevron(btn, expanded) {
  if (!btn) return;
  const lab = T(expanded ? "收起相册分类" : "展开相册分类");
  btn.setAttribute("aria-label", lab);
  btn.title = lab;
  btn.classList.toggle("collapsed", !expanded);
}

/* ===== 子树加载器注册表（renderAlbumSidebar 登记；展开时 holder 为空才懒加载） ===== */
let TREE_LOADERS = {};

/* ===== 相册级折叠同步：holder 显隐 + chevron 态；展开且子树空→懒加载（第282轮 loadCatSubtree 链） ===== */
function syncAlbumRow(albId) {
  const id = String(albId);
  const collapsed = isAlbumCollapsed(id);
  const holder = findSubtree(id);
  if (holder) holder.classList.toggle("hide", collapsed);
  syncChevron(findChevron(id), !collapsed);
  if (!collapsed && holder && !holder.children.length && TREE_LOADERS[id]) TREE_LOADERS[id]();
}
function toggleAlbum(albId) {
  const id = String(albId);
  setAlbumCollapsed(id, !isAlbumCollapsed(id));
  syncAlbumRow(id);
}
/* 强制展开（幂等·不懒加载）——供 HX.sidebarCreate.scRefreshSubtree 内联建分类刷新前调用：
 * 先展开该相册再定位刷新（创建后子树自动展开=用户预期·申报语义）；内容由调用方 fetch 写入。 */
function expandAlbum(albId) {
  const id = String(albId);
  setAlbumCollapsed(id, false);
  const holder = findSubtree(id);
  if (holder) holder.classList.remove("hide");
  syncChevron(findChevron(id), true);
}

/* ===== 组级折叠：只藏 #albumTreeBody 相册列表（侧栏框架/组头/＋均保留）；chevron 态+aria 随动 ===== */
function syncGroup() {
  const collapsed = isGroupCollapsed();
  const box = treeBox();
  if (box) box.classList.toggle("hide", collapsed);
  const btn = $("albumGroupCollapse");
  if (btn) {
    const lab = T(collapsed ? "展开相册列表" : "收起相册列表");
    btn.setAttribute("aria-label", lab);
    btn.title = lab;
    btn.classList.toggle("collapsed", collapsed);
  }
}
function setGroupCollapsed(on) {
  try { localStorage.setItem(GROUP_COLLAPSE_KEY, on ? "1" : "0"); } catch (e) { /* 存储不可用忽略 */ }
  syncGroup();
}
function toggleGroup() { setGroupCollapsed(!isGroupCollapsed()); }

/* ===== 以下五段自 domain-photos.js 机械移动（第290轮拆块；renderAlbumSidebar 含折叠功能申报改动） ===== */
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
    /* 第281轮·用户口径「创建分类输入框应该出现在要创建的位置」：分类行 ＋ 内联建子分类——
     * 悬停显示（与改名/删除同行 ops 组）；闭包直连 HX.sidebarCreate（stopPropagation 防随行 cat-pick 委托连带触发）。 */
    const cadd = document.createElement("button");
    cadd.type = "button"; cadd.className = "cat-node-add";
    cadd.setAttribute("aria-label", T("在此分类下新建子分类"));
    cadd.textContent = "＋";
    cadd.onclick = (ev) => { ev.stopPropagation(); ev.preventDefault(); HX.sidebarCreate.openCatUnderCategory(x.id, albumId, depth, b); };
    ops.appendChild(cadd);
    b.appendChild(ops);
    box.appendChild(b);
    if (x.children && x.children.length) renderCategoryTree(box, x.children, depth + 1);
  });
}
/* ===== 第236轮：侧栏两级树——相册入侧栏（与分类并列，组标题区分语义） ===== */
let ALBUM_SIDEBAR_IDS = new Set();
/* ===== 第249轮·用户口径「相册是一级目录，分类是相册内的二三级目录」=====
   侧栏由「两组并列」改为「一棵树」：相册（一级）→ 分类（二级）→ 子分类（三级）。
   分类经 GET /api/vision/albums/{id}/categories 取得（V10 迁移给 vision_category 补 album_id）。
   第290轮：相册行首加折叠 chevron（行文本改 span 承载——textContent 赋值会清空子节点）；
   折叠态子树隐藏且不拉取（懒加载），展开态复用 loadCatSubtree。 */
function renderAlbumSidebar(albums) {
  const box = $("albumTreeBody");
  if (!box) return;
  box.innerHTML = "";
  ALBUM_SIDEBAR_IDS = new Set();
  TREE_LOADERS = {};
  const all = document.createElement("button");
  all.type = "button"; all.className = "cat-node cat-root";
  all.setAttribute("data-act", "album-pick"); all.setAttribute("data-id", "");
  all.textContent = T("全部相册");
  box.appendChild(all);
  (albums || []).forEach(a => {
    ALBUM_SIDEBAR_IDS.add(String(a.id));
    const collapsed = isAlbumCollapsed(a.id);
    const b = document.createElement("button");
    b.type = "button"; b.className = "cat-node cat-album";
    b.setAttribute("data-act", "album-pick"); b.setAttribute("data-id", a.id);
    /* 第290轮：折叠 chevron（行首；原生 button=Enter/Space 键盘可达；onclick stopPropagation 旁路行 album-pick 委托——
     * 与 ＋ 钮同形态先例）。行文本改 span 承载：原 b.textContent 赋值会清空子节点，chevron 须为行首真子节点。 */
    const chev = document.createElement("button");
    chev.type = "button";
    chev.className = "cat-chev";
    chev.setAttribute("data-tree-chev", "1");
    chev.textContent = "▾";
    syncChevron(chev, !collapsed);
    chev.onclick = (ev) => { ev.stopPropagation(); ev.preventDefault(); toggleAlbum(a.id); };
    b.appendChild(chev);
    const label = document.createElement("span");
    label.className = "cat-album-label";
    label.textContent = "📁 " + (a.name || "-");
    b.appendChild(label);
    const cnt = document.createElement("span");
    cnt.className = "cat-cnt";
    cnt.textContent = " (" + (a.photoCount == null ? 0 : a.photoCount) + ")";
    b.appendChild(cnt);
    if (a.passwordEnabled) {
      const lock = document.createElement("span");
      lock.className = "cat-cnt"; lock.title = T("已设置口令，点击需解锁"); lock.textContent = " 🔒";
      b.appendChild(lock);
    }
    // 第249轮·用户反馈「创建分类的按钮位置不对」：＋ 移到相册行上（分类是它的下级目录）。
    // 第281轮·用户口径「创建分类输入框应该出现在要创建的位置而不是上方」：＋ 改内联（输入框出现在相册行正下方）——
    // 不再走 data-act="cat-new-under" 顶部表单（shell.js 冻结：旧处理器成孤儿无害），闭包直连 HX.sidebarCreate。
    const plus = document.createElement("button");
    plus.type = "button";
    plus.className = "cat-node-add";
    plus.setAttribute("aria-label", T("在此相册下新建分类"));
    plus.setAttribute("data-album", a.id);
    plus.textContent = "＋";
    plus.onclick = (ev) => { ev.stopPropagation(); ev.preventDefault(); HX.sidebarCreate.openCatUnderAlbum(a.id, b); };
    b.appendChild(plus);
    box.appendChild(b);
    const holder = document.createElement("div");
    holder.className = "cat-subtree";
    holder.setAttribute("data-subtree", a.id); // 第281轮：内联创建子树局部刷新定位（HX.sidebarCreate scRefreshSubtree）
    if (collapsed) holder.classList.add("hide"); // 第290轮：折叠态隐藏子树
    box.appendChild(holder);
    // 异步取该相册内的分类树（失败不阻塞侧栏其余部分）
    /* 第286轮·A1-2：失败不再静默（原空 catch=区域空白无提示）——holder 内可见提示 + 重试（failMsg 先例）。 */
    const loadCatSubtree = () => {
      api("/api/vision/albums/" + a.id + "/categories").then(({ body }) => {
        holder.innerHTML = "";
        const tree = buildCategoryTree(body.data || []);
        renderCategoryTree(holder, tree, 1, a.id);
        markAlbumActive();
      }).catch(() => failMsg(holder, T("加载失败"), loadCatSubtree));
    };
    TREE_LOADERS[String(a.id)] = loadCatSubtree;
    if (!collapsed) loadCatSubtree(); // 第290轮：折叠态不拉子树（懒加载：展开时才拉，syncAlbumRow 触发）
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

/* ===== 接线（加载期一次；defer 保证 DOM 就绪——wireSidebarCreate/bindPhotoUploadDirect 同款先例） ===== */
(function wireGroupCollapse() {
  const btn = $("albumGroupCollapse");
  if (btn && !btn.getAttribute("data-group-collapse-bound")) {
    btn.setAttribute("data-group-collapse-bound", "1");
    btn.addEventListener("click", (ev) => { ev.stopPropagation(); ev.preventDefault(); toggleGroup(); });
  }
  syncGroup(); // 组折叠态按持久化回填 + chevron 可达性（aria-label/title 随态）
})();

  HX.photoTree = Object.assign(HX.photoTree || {}, {
    isAlbumCollapsed, setAlbumCollapsed, toggleAlbum, expandAlbum, syncAlbumRow,
    isGroupCollapsed, setGroupCollapsed, toggleGroup, syncGroup,
    renderAlbumSidebar, renderCategoryTree, buildCategoryTree, markAlbumActive,
    getSidebarIds: () => ALBUM_SIDEBAR_IDS,
  });
  /* 移动函数注册归属不变（HX.photos）——app.js 既有别名（A.renderAlbumSidebar 等）与
   * domain-photos/sidebar-create 的 HX.photos.* 调用点零改动（第282轮命名空间纪律）。 */
  HX.photos = Object.assign(HX.photos || {}, {
    renderAlbumSidebar, renderCategoryTree, buildCategoryTree, markAlbumActive,
  });
})();
