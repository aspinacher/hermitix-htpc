/* ===== js/domain-video.js — 视频域（媒体库/转码/播放历史）
 * 2026-12-16 批1：自 app.js（4693 行）拆分——机械移动 + 指定修复（主册 §3/§6；归属见批1 manifest）。
 * 2026-12-16 批2：markVideoSub→makeSubnav；手写分页→makePager pageNav（videoPager）；维度管理三胞胎→makeFacetManage；原生 confirm/prompt→Dialog。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

const VIDEO_SUBS = { items: "媒体库", transcode: "转码", history: "播放历史" };
/* 批2（分册1 §1）：markVideoSub 收编为 makeSubnav 工厂实例。原函数内 manage 钩子→onShow；
   原 vsub 动作层 transcode/history 加载钩子→onAction（261轮「可见性与加载分离」铁律保持；route 的显式加载不受影响）。 */
const videoSub = makeSubnav({
  domain: "video", subnavId: "videoSubnav", defaultKey: "items",
  panels: [["videoItems", "items"], ["videoManage", "manage"], ["videoTranscode", "transcode"], ["videoHistory", "history"]],
  onShow: (key) => { if (key === "manage") { fillStorageSelect("libStorage"); videoLibs(); } },
  onAction: (key) => { if (key === "transcode") loadTranscode(); else if (key === "history") loadPlaybackHistory(); }
});

let videoLibFilterId = "";
function buildLibraryTree(flat) {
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
function renderLibraryTree(box, nodes, depth) {
  (nodes || []).forEach(x => {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "cat-node";
    b.style.paddingLeft = (8 + depth * 16) + "px";
    b.setAttribute("data-act", "vlib-pick");
    b.setAttribute("data-id", x.id);
    b.textContent = (x.name || "") + (x.type ? " · " + mediaTypeLabel(x.type) : "");
    box.appendChild(b);
    if (x.children && x.children.length) renderLibraryTree(box, x.children, depth + 1);
  });
}
function markLibraryActive() {
  document.querySelectorAll("#videoLibTree .cat-node").forEach(b =>
    b.classList.toggle("active", b.getAttribute("data-id") === videoLibFilterId));
}
/* ===== 视频库（M1 ME；端点为裸结构：库=数组，条目={page,total,items}）===== */
    // 第252轮：删除媒体库（后端空库校验 409 时 toast 说明）
    // 第252轮：删除曲目 / 书籍 / 文档（后端新增 DELETE 端点）
    window.__delTrack = async function (id, title) {
      if (!(await Dialog.confirm({ message: T("确认删除曲目「") + (title || id) + T("」？"), danger: true }))) return;
      const r = await api("/api/music/tracks/" + encodeURIComponent(id), { method: "DELETE" });
      if (r.resp.ok) { toast(T("已删除曲目：") + (title || id)); loadMusic(); }
      else toast(T("删除失败 (HTTP ") + r.resp.status + ")", false);
    };
    window.__delBook = async function (id, title) {
      if (!(await Dialog.confirm({ message: T("确认删除书籍「") + (title || id) + T("」？"), danger: true }))) return;
      const r = await api("/api/books/" + encodeURIComponent(id), { method: "DELETE" });
      if (r.resp.ok) { toast(T("已删除书籍：") + (title || id)); loadShelf(); }
      else toast(T("删除失败 (HTTP ") + r.resp.status + ")", false);
    };
    window.__delDoc = async function (id, title) {
      if (!(await Dialog.confirm({ message: T("确认删除文档「") + (title || id) + T("」？"), danger: true }))) return;
      const r = await api("/api/docs/" + encodeURIComponent(id), { method: "DELETE" });
      if (r.resp.ok) { toast(T("已删除文档：") + (title || id)); loadDocs(); if (!$("docsManage").classList.contains("hide")) loadDocManage(); }
      else toast(T("删除失败 (HTTP ") + r.resp.status + ")", false);
    };

    window.__delLibrary = async function (id, name) {
      if (!(await Dialog.confirm({ message: T("确认删除媒体库「") + (name || id) + T("」？库内有条目时会被拒绝。"), danger: true }))) return;
      const r = await api("/api/libraries/" + encodeURIComponent(id), { method: "DELETE" });
      if (r.resp.ok) { toast(T("已删除媒体库：") + (name || id)); videoLibs(); }
      else { toast(T("删除失败 (HTTP ") + r.resp.status + ")" + ((r.body && r.body.message) ? T("：") + r.body.message : ""), false); }
    };

let videoLibCache = [];
function videoLibs() {
  const t = $("videoLibTable");
  t.querySelector("tbody").innerHTML = "";
  return api("/api/libraries").then(({ resp, body }) => {
    if (!resp.ok) { failMsg($("videoMsg"), "库加载失败 (HTTP " + resp.status + ")", videoLibs); return []; }
    $("videoMsg").textContent = "";
    const libs = Array.isArray(body) ? body : (body.data || []);
    libs.forEach(lib => {
      const tr = document.createElement("tr");
      const tdName = document.createElement("td");
      tdName.textContent = (lib.parentId ? T("(子) ") : "") + (lib.name || "-");
      const tdType = document.createElement("td"); tdType.textContent = lib.type ? mediaTypeLabel(lib.type) : "-";
      const tdOp = document.createElement("td");
      const scan = document.createElement("button");
      scan.className = "btn btn-sm ghost"; scan.textContent = T("扫描");
      scan.onclick = () => scanVideoLibrary(lib.id, lib.name);
      const del = document.createElement("button");
      del.className = "btn btn-sm ghost"; del.textContent = T("删除");
      del.onclick = () => window.__delLibrary(lib.id, lib.name);
      tdOp.appendChild(del);
      tdOp.appendChild(scan);
      tr.appendChild(tdName); tr.appendChild(tdType); tr.appendChild(tdOp);
      t.querySelector("tbody").appendChild(tr);
    });
    const treeBox = $("videoLibTreeBody");
    treeBox.innerHTML = "";
    renderLibraryTree(treeBox, buildLibraryTree(libs), 0);
    markLibraryActive();
    const ps = $("videoLibParent");
    ps.innerHTML = '<option value="">' + T("顶级库（无父级）") + '</option>';
    libs.forEach(lib => {
      const o = document.createElement("option");
      o.value = lib.id;
      o.textContent = (lib.parentId ? T("(子) ") : "") + (lib.name || lib.id);
      ps.appendChild(o);
    });
    $("videoLibEmpty").classList.toggle("hide", libs.length > 0);
    videoLibCache = libs;
    return libs;
  });
}
const VIDEO_PAGE_SIZE = 20;
/* 批2（分册1 §3）：维度管理三胞胎收编为 makeFacetManage；load/render 原名保留为委托（调用点与别名表不变）。
   原空态 HTML-in-i18n 反模式（T() 包裹 div 结构字符串）改为 EmptyState 纯文本（主册 §5.2 第4条；文案键不变，en 补裸键）。 */
const videoFacet = makeFacetManage({
  domain: "video", boxId: "videoFacetManage", selId: "videoFacetSel",
  onReload: () => loadVideoFacets(),
  empty: "暂无属性维度，先创建一个（如：类型 / 地区 / 年代）",
  delConfirm: (n) => T("删除属性值「") + n.name + T("」？关联不删除条目本身。")
});
async function loadVideoFacets() { return videoFacet.load(); }
function renderVideoFacetManage() { videoFacet.render(); }
async function createVideoDimension() {
  const name = ($("videoDimName") ? $("videoDimName").value : "").trim();
  if (!name) { toast(T("请填写维度名"), false); return; }
  const { resp, body } = await api("/api/tax/video/dimensions", { method: "POST", body: JSON.stringify({ name: name }) });
  if (resp.ok) { if ($("videoDimName")) $("videoDimName").value = ""; toast(T("维度已创建：") + name); loadVideoFacets(); }
  else toast((body.message || T("创建失败")) + " (HTTP " + resp.status + ")", false);
}
/* 批2（分册1 §2）：video 手写分页（videoPage + videoPrev/videoPageInfo/videoNext 三件套 + video-page-* 动作）收编为 makePager pageNav 模式。
   prev/info/next DOM 由工厂生成（挂载 #videoPagerBar）；解析形态与原一致（裸 body.items/body.total）；
   空/零态判据与 info 文案格式逐字保持；原实现无双击防护——保持不引入（行为冻结）。 */
const videoPager = makePager({
  mode: "pageNav",
  url: () => {
    const libId = videoLibFilterId;
    const facet = $("videoFacetSel") ? $("videoFacetSel").value : "";
    let u = "/api/media";
    if (libId) u += "?library_id=" + encodeURIComponent(libId);
    if (facet) u += (libId ? "&" : "?") + "node=" + encodeURIComponent(facet);
    return u;
  },
  size: VIDEO_PAGE_SIZE,
  bar: "videoPagerBar",
  prev: "videoPrev", info: "videoPageInfo", next: "videoNext",
  onError: (resp) => { $("videoItemTable").querySelector("tbody").innerHTML = ""; failMsg($("videoMsg"), "条目加载失败 (HTTP " + resp.status + ")", loadVideoItems); },
  render: (items) => {
    const t = $("videoItemTable");
    t.querySelector("tbody").innerHTML = "";
    /* 第278轮·界面整备批：列表平铺切换（用户口径①）——平铺态走 renderVideoTiles（js/view-mode.js 共享件）；默认列表=现状不变 */
    if (HX.viewMode && HX.viewMode.useFlat("video")) renderVideoTiles(items);
    else items.forEach(m => {
      const tr = document.createElement("tr");
      const tdTitle = document.createElement("td"); tdTitle.textContent = m.titleRaw || m.objectKey || m.id;
      const tdPoster = document.createElement("td");
      const poster = document.createElement("div"); poster.className = "vpost";
      poster.textContent = "▶";
      poster.title = m.objectKey || "";
      fetch("/api/media/" + m.id + "/poster", { headers: { "Authorization": "Bearer " + token } })
        .then(r2 => { if (!r2.ok) throw new Error("HTTP " + r2.status); return r2.blob(); })
        .then(b2 => {
          const img = document.createElement("img");
          img.src = URL.createObjectURL(b2);
          img.alt = m.titleRaw || m.objectKey || "";
          img.style.cssText = "position:absolute;inset:0;width:100%;height:100%;object-fit:cover";
          poster.insertBefore(img, poster.firstChild);
          poster.style.background = "var(--color-pane)";
        })
        .catch(() => { poster.title = "海报暂不可用"; });
      const extU = (m.objectKey || "").split(".").pop().toUpperCase();
      if (extU && extU !== (m.objectKey || "")) {
        const badge = document.createElement("span"); badge.className = "badge";
        badge.textContent = extU.length <= 4 ? extU : extU.slice(0, 4);
        poster.appendChild(badge);
      }
      tdPoster.appendChild(poster);
      const libName = (videoLibCache || []).find(l => l.id === m.libraryId);
      const tdLib = document.createElement("td");
      tdLib.textContent = m.libraryId ? (libName ? (libName.name || libName.id) : T("（库已删除）")) : T("未分配");
      const ext = (m.objectKey || "").split(".").pop().toUpperCase();
      const tdType = document.createElement("td"); tdType.textContent = ext && ext !== (m.objectKey || "") ? ext : "-";
      const tdSize = document.createElement("td"); tdSize.textContent = m.fileSize ? (Math.round(m.fileSize / 1048576 * 10) / 10 + " MB") : "-";
      const tdOp = document.createElement("td");
      const a = document.createElement("a"); a.href = "/player?item=" + encodeURIComponent(m.id); a.target = "_blank"; a.rel = "noopener";
      a.textContent = T("播放");
      /* D8-1 修复批：海报点击=起播——与行末「播放」链接同语义（深链 /player?item= 新标签；对标
       * references.md 视频域 Jellyfin/Plex「点海报=播放」口径）。盘点 D8-1：海报为最直觉目标却
       * cursor:auto 无 handler 点击零反馈。复用同行 a（href/target/rel 已设）瞬态点击=「播放」链接
       * 已证路径；不加行级点击（278 轮行语义冻结；video.mjs 行末链接契约不变）。 */
      poster.style.cursor = "pointer";
      poster.addEventListener("click", () => a.click());
      /* fe-batches·video-player：库行收藏（MED-05；契约=POST /api/media/favorites {item_id} / DELETE /api/media/favorites/{itemId}） */
      const fav = document.createElement("button");
      fav.className = "btn btn-sm ghost";
      fav.setAttribute("data-fav", m.id);
      fav.textContent = videoFavSet.has(m.id) ? "★" : "☆";
      fav.title = videoFavSet.has(m.id) ? T("取消收藏") : T("收藏");
      fav.onclick = () => toggleVideoFavorite(m.id, fav);
      tdOp.appendChild(fav);
      tdOp.appendChild(a);
      /* 第280轮·R2 行钮收编：收藏+播放保留行内；属性/移入库入「更多 ▾」（row-overflow.js；
         移入库=每库一项，assignMediaItem 行为同原 select onchange；平铺卡形态不动，回报披露）。 */
      const moreBtn = mkRowMoreBtn(() => {
        const out = [{ label: T("属性"), fn: () => openTaxPanel("video", m.id) }];
        (videoLibCache || []).forEach(lib => {
          if (lib.id === m.libraryId) return;
          out.push({ label: T("移入库") + "：" + (lib.name || lib.id), fn: () => assignMediaItem(m.id, lib.id) });
        });
        return out;
      });
      moreBtn.style.marginLeft = "6px";
      tdOp.appendChild(moreBtn);
      tr.appendChild(tdPoster); tr.appendChild(tdTitle); tr.appendChild(tdLib); tr.appendChild(tdType); tr.appendChild(tdSize); tr.appendChild(tdOp);
      t.querySelector("tbody").appendChild(tr);
    });
    const zero = items.length === 0 && !!videoLibFilterId;
    $("videoItemEmpty").classList.toggle("hide", items.length > 0 || zero);
    $("videoItemZero").classList.toggle("hide", !zero);
  }
});

/* ===== 第278轮：视频域平铺卡片——封面=海报 /api/media/{id}/poster（fetch+blob，失败占位 ▶，禁假图）；
 * 操作与行形态对齐（☆收藏/播放/属性▾/移入库▾）；库名/类型/大小进元数据行（内容区是主角，用户口径②）。 ===== */
function renderVideoTiles(items) {
  const grid = $("videoTileGrid");
  if (!grid) return;
  grid.innerHTML = "";
  const list = Array.isArray(items) ? items : [];
  list.forEach(m => {
    const title = m.titleRaw || m.objectKey || m.id;
    const extRaw = (m.objectKey || "").split(".").pop();
    const extU = (extRaw && extRaw !== (m.objectKey || "")) ? extRaw.toUpperCase() : "";
    const libName = (videoLibCache || []).find(l => l.id === m.libraryId);
    const fav = document.createElement("button");
    fav.type = "button";
    fav.className = "btn ghost btn-sm";
    fav.setAttribute("data-fav", m.id);
    fav.textContent = videoFavSet.has(m.id) ? "★" : "☆";
    fav.title = videoFavSet.has(m.id) ? T("取消收藏") : T("收藏");
    fav.onclick = () => toggleVideoFavorite(m.id, fav);
    const play = document.createElement("a");
    play.className = "btn btn-sm";
    play.href = "/player?item=" + encodeURIComponent(m.id);
    play.target = "_blank";
    play.rel = "noopener";
    play.textContent = T("播放");
    const sel = document.createElement("select");
    sel.className = "btn-sm";
    const def = document.createElement("option");
    def.value = "";
    def.textContent = T("移入库 ▾");
    sel.appendChild(def);
    (videoLibCache || []).forEach(lib => {
      if (lib.id === m.libraryId) return;
      const o = document.createElement("option");
      o.value = lib.id;
      o.textContent = lib.name || lib.id;
      sel.appendChild(o);
    });
    sel.onchange = () => { if (sel.value) assignMediaItem(m.id, sel.value); };
    const meta = [m.libraryId ? (libName ? (libName.name || libName.id) : T("（库已删除）")) : T("未分配")];
    if (extU) meta.push(extU);
    if (m.fileSize) meta.push(Math.round(m.fileSize / 1048576 * 10) / 10 + " MB");
    /* 游戏库风格重设计批：时长徽章（m:ss/h:mm:ss；duration 缺失不渲染——禁假数据）+ kind=video 播放浮层 CSS 钩子 */
    const durBadge = (m.duration != null && isFinite(Number(m.duration))) ? HX.viewMode.fmtDuration(Number(m.duration)) : "";
    grid.appendChild(HX.viewMode.tile({
      cover: HX.viewMode.cover({ title: title, glyph: "▶", poster: "/api/media/" + m.id + "/poster", kind: "video", badge: durBadge }),
      title: title,
      meta: meta,
      ops: [fav, play, mkGhostSm(T("属性 ▾"), () => openTaxPanel("video", m.id)), sel]
    }));
  });
}
function loadVideoItems() { return videoPager.go(videoPager.st.page); }
async function assignMediaItem(id, libraryId) {
  const { resp, body } = await api("/api/media/" + id + "/assign", { method: "POST", body: JSON.stringify({ library_id: libraryId }) });
  if (resp.ok) { toast(T("已移入库")); loadVideoItems(); }
  else { toast(T("移入库失败：") + (body.message || "HTTP " + resp.status), false); loadVideoItems(); }
}
/* ===== fe-batches·video-player：视频库行收藏（MED-05）===== */
let videoFavSet = new Set();
async function loadVideoFavorites() {
  try {
    const { resp, body } = await api("/api/media/favorites");
    if (resp.ok) {
      /* 裸数组（media 平铺契约）与信封两形态兼容；字段名 id（MediaFavoriteItem 继承 MediaItem，camelCase） */
      const rows = Array.isArray(body) ? body : (Array.isArray(body.data) ? body.data : []);
      videoFavSet = new Set(rows.map(r => r && r.id).filter(Boolean));
      syncVideoFavStars();
    }
  } catch (e) { /* 收藏加载失败不阻断库列表 */ }
}
function syncVideoFavStars() {
  document.querySelectorAll("#videoItemTable button[data-fav], #videoTileGrid button[data-fav]").forEach(b => {
    const id = b.getAttribute("data-fav");
    const on = videoFavSet.has(id);
    b.textContent = on ? "★" : "☆";
    b.title = on ? T("取消收藏") : T("收藏");
  });
}
async function toggleVideoFavorite(id, btn) {
  const was = videoFavSet.has(id);
  const path = was ? "/api/media/favorites/" + encodeURIComponent(id) : "/api/media/favorites";
  const { resp } = await api(path, was ? { method: "DELETE" } : { method: "POST", body: JSON.stringify({ item_id: id }) });
  if (resp.ok || resp.status === 204) {
    if (was) videoFavSet.delete(id); else videoFavSet.add(id);
    btn.textContent = was ? "☆" : "★";
    btn.title = was ? T("收藏") : T("取消收藏");
    toast(was ? T("已取消收藏") : T("已收藏"));
  } else {
    toast(T("收藏操作失败 (HTTP ") + resp.status + ")", false);
  }
}

function loadVideo() {
  videoSub.select("items");
  renderDomainStats("videoStats", DOMAIN_STATS.video.specs, DOMAIN_STATS.video.extras);
  loadVideoFacets();
  loadVideoFavorites();
  videoLibs().then(() => loadVideoItems());
}
async function createVideoLibrary() {
  const name = $("videoLibName").value.trim();
  if (!name) { $("videoMsg").textContent = T("库名不能为空"); return; }
  const type = $("videoLibType").value;
  const parent = $("videoLibParent").value;
  const spEl = $("libStorage"), pfEl = $("libPrefix");
  const payload = { name, type };
  if (parent) payload.parent_id = parent;
  if (spEl && spEl.value) payload.storage_profile_id = spEl.value;
  if (pfEl && pfEl.value.trim()) payload.storage_path = pfEl.value.trim();
  const { resp, body } = await api("/api/libraries", { method: "POST", body: JSON.stringify(payload) });
  if (resp.status === 201) {
    $("videoLibName").value = "";
    $("videoMsg").textContent = "";
    toast(T("媒体库已创建：") + name);
    videoLibs().then(() => loadVideoItems());
  } else {
    const reason = body && body.message || "HTTP " + resp.status;
    $("videoMsg").textContent = T("创建失败：") + reason;
    toast(T("媒体库创建失败"), false);
  }
}
async function scanVideoLibrary(id, name) {
  $("videoMsg").textContent = T("扫描中…");
  const btns = document.querySelectorAll("#videoLibTable button");
  btns.forEach(b => b.disabled = true);
  const { resp, body } = await api("/api/libraries/" + id + "/scan", { method: "POST", body: JSON.stringify({}) });
  btns.forEach(b => b.disabled = false);
  if (resp.ok) {
    const added = body && body.added != null ? body.added : (body.data && body.data.added);
    $("videoMsg").textContent = "";
    toast("「" + (name || id) + T("」扫描完成") + (added != null ? T("：新增 ") + added : ""));
    videoPager.reset();
  } else {
    $("videoMsg").textContent = T("扫描失败 (HTTP ") + resp.status + ")";
    toast(T("扫描失败"), false);
  }
}

async function uploadVideos(input) {
  const files = input && input.files ? Array.from(input.files) : [];
  if (!files.length) { $("videoUpMsg").textContent = T("请先选择视频文件"); return; }
  const title = $("videoTitle").value.trim();
  const msg = $("videoUpMsg");
  const errs = [];
  let okCount = 0;
  for (let i = 0; i < files.length; i++) {
    const f = files[i];
    const ext = f.name.includes(".") ? f.name.slice(f.name.lastIndexOf(".") + 1).toLowerCase() : "";
    const mime = ext === "mp4" ? "video/mp4" : ext === "webm" ? "video/webm" : ext === "mkv" ? "video/x-matroska" : "video/mp4";
    const objectKey = "media/" + Date.now() + "-" + (f.name || "unnamed.mp4").replace(/[^\w.\-\u4e00-\u9fa5]/g, "_");
    const qTitle = title || f.name.replace(/\.[^.]+$/, "");
    const url = "/api/media/upload?object_key=" + encodeURIComponent(objectKey) +
      "&content_type=" + encodeURIComponent(mime) + "&title=" + encodeURIComponent(qTitle);
    const ok = await new Promise(resolve => {
      const xhr = new XMLHttpRequest();
      xhr.open("POST", url);
      xhr.setRequestHeader("Content-Type", "application/octet-stream");
      xhr.setRequestHeader("Authorization", "Bearer " + token);
      xhr.upload.onprogress = ev => {
        if (ev.lengthComputable) {
          const pct = Math.round(ev.loaded / ev.total * 100);
          msg.textContent = T("上传中 ") + (i + 1) + "/" + files.length + "：" + f.name + " " + pct + "%";
        }
      };
      xhr.onload = () => resolve(xhr.status);
      xhr.onerror = () => resolve(0);
      xhr.send(f);
    });
    if (ok >= 200 && ok < 300) { okCount++; }
    else { errs.push(f.name + " (HTTP " + ok + ")"); msg.textContent = T("上传中 ") + (i + 1) + "/" + files.length + "：" + f.name + T(" 失败"); }
  }
  const failCount = errs.length;
  if (okCount) toast(T("视频上传完成：") + okCount + T(" 个成功") + (failCount ? "，" + failCount + T(" 个失败") : ""), failCount === 0);
  msg.textContent = okCount
    ? "上传完成：" + okCount + " 成功" + (failCount ? " / " + failCount + " 失败：" + errs.join("；") : "")
    : (errs.length ? "上传失败：" + errs.join("；") : msg.textContent);
  input.value = "";
  loadVideoItems();
}

/* ===== 转码与播放历史（M1 ME；端点为裸结构，profile 提交走 name）===== */
let tcPollTimer = null;
let tcLastState = {};
function statusBadge(status) {
  const b = document.createElement("span");
  const s = status || "-";
  b.className = "st-badge " + (s === "RUNNING" ? "st-run" : s === "QUEUED" ? "st-queue" : s === "SUCCEEDED" || s === "DONE" ? "st-ok" : s === "FAILED" ? "st-fail" : s === "CANCELLED" ? "st-cancel" : "st-queue");
  b.textContent = s;
  return b;
}
async function loadMyTranscodeTasks() {
  const { resp, body } = await api("/api/transcode?limit=20");
  const t = $("tcTaskTable"); t.querySelector("tbody").innerHTML = "";
  if (!resp.ok) { failMsg($("tcMsg"), "任务列表加载失败 (HTTP " + resp.status + ")", loadMyTranscodeTasks); return; }
  const rows = Array.isArray(body) ? body : body.data || [];
  rows.forEach(tk => {
    const tr = document.createElement("tr"); tr.className = "item"; tr.style.cursor = "pointer";
    tr.tabIndex = 0; tr.setAttribute("role", "button");
    tr.setAttribute("aria-label", "填入任务 " + (tk.id || "") + " 并查询");
    tr.onclick = () => { $("tcTaskId").value = tk.id || ""; queryTranscode(); };
    tr.onkeydown = ev => { if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); tr.onclick(); } };
    const td1 = document.createElement("td");
    const idFull = tk.id || "-";
    td1.textContent = idFull.length > 13 ? idFull.slice(0, 13) + "…" : idFull;
    if (idFull.length > 13) td1.title = idFull;
    const td2 = document.createElement("td");
    const prof = document.createElement("span"); prof.className = "prof"; prof.textContent = tk.profile || "-";
    td2.appendChild(prof);
    const td3 = document.createElement("td"); td3.appendChild(statusBadge(tk.status));
    const td4 = document.createElement("td");
    const pct = tk.progress != null ? tk.progress : null;
    const bar = document.createElement("div");
    bar.style.cssText = "position:relative;width:80px;height:8px;background:var(--color-pane);border:1px solid var(--color-border);border-radius:4px;overflow:hidden" + (pct == null ? ";opacity:.4" : "");
    const fill = document.createElement("div");
    fill.style.cssText = "position:absolute;inset:0 auto 0 0;width:" + (pct == null ? 0 : pct) + "%;background:var(--color-primary)";
    bar.appendChild(fill);
    td4.appendChild(bar);
    const label = document.createElement("span");
    label.style.cssText = "margin-left:8px;font-size:12px;color:var(--color-ink3)";
    label.textContent = pct != null ? pct + "%" : "-";
    td4.appendChild(label);
    tr.appendChild(td1); tr.appendChild(td2); tr.appendChild(td3); tr.appendChild(td4);
    t.querySelector("tbody").appendChild(tr);
  });
  $("tcTaskEmpty").classList.toggle("hide", rows.length > 0);
  if (tcPollTimer) { clearInterval(tcPollTimer); tcPollTimer = null; }
  const active = rows.some(tk => tk.status === "RUNNING" || tk.status === "QUEUED");
  if (active) {
    tcPollTimer = setInterval(() => { loadMyTranscodeTasks(); }, 4000);
  }
  const next = {};
  rows.forEach(tk => { next[tk.id] = tk.status; });
  Object.keys(tcLastState).forEach(id => {
    const was = tcLastState[id], now = next[id];
    if (was && now && was !== now && (now === "SUCCEEDED" || now === "FAILED" || now === "CANCELLED")) {
      toast(T("转码任务 ") + id.slice(0, 8) + "… " + now, now === "SUCCEEDED");
    }
  });
  tcLastState = next;
}
async function loadTranscode() {
  if (tcPollTimer) { clearInterval(tcPollTimer); tcPollTimer = null; }
  loadMyTranscodeTasks();
  const p = await api("/api/transcode/profiles");
  const ps = p.resp.ok ? (Array.isArray(p.body) ? p.body : p.body.data || []) : [];
  const sel = $("tcProfile"); const keep = sel.value;
  sel.innerHTML = "";
  ps.forEach(pr => {
    const name = pr.name || pr.id || "";
    const o = document.createElement("option"); o.value = name; o.textContent = name;
    sel.appendChild(o);
  });
  if (!ps.length) {
    const o = document.createElement("option");
    o.value = ""; o.textContent = T("（无可用档位，profiles 加载失败或未配置）"); o.disabled = true;
    sel.appendChild(o);
  }
  if (keep && ps.some(pr => (pr.name || pr.id || "") === keep)) sel.value = keep;
  const m = await api("/api/media?size=100");
  const items = m.resp.ok ? (m.body && m.body.items || []) : [];
  const isel = $("tcItem"); const ikeep = isel.value;
  isel.innerHTML = '<option value="">' + T("选择条目…") + '</option>';
  items.forEach(it => {
    const o = document.createElement("option"); o.value = it.id; o.textContent = it.titleRaw || it.id;
    isel.appendChild(o);
  });
  if (ikeep) isel.value = ikeep;
}
let tcTimer = null;
const TC_TERMINAL = ["done", "failed", "cancelled"];
function pollTranscodeTask(id) {
  if (tcTimer) clearInterval(tcTimer);
  tcTimer = setInterval(async () => {
    const ind = $("tcPollIndicator");
    if (ind) ind.textContent = T("每 3s 自动刷新中…");
    if ($("videoTranscode").classList.contains("hide")) { clearInterval(tcTimer); tcTimer = null; return; }
    const { resp, body } = await api("/api/transcode/" + encodeURIComponent(id));
    if (!resp.ok) return;
    renderTranscodeStatus(body || {});
    if (TC_TERMINAL.includes((body || {}).status)) {
      clearInterval(tcTimer); tcTimer = null;
      if (ind) ind.textContent = "";
      toast(T("转码任务结束：") + (body || {}).status, (body || {}).status === "done");
    }
  }, 3000);
}
async function submitTranscode() {
  const itemId = $("tcItem").value;
  if (!itemId) { $("tcMsg").textContent = T("请先选择条目"); return; }
  const profile = $("tcProfile").value;
  const { resp, body } = await api("/api/transcode", { method: "POST", body: JSON.stringify({ item_id: itemId, profile }) });
  if (resp.status === 201) {
    $("tcTaskId").value = body && body.task_id || "";
    $("tcMsg").textContent = "";
    toast(T("转码已提交"));
    if (body && body.task_id) pollTranscodeTask(body.task_id);
  } else {
    $("tcMsg").textContent = T("提交失败：") + (body.message || "HTTP " + resp.status);
    toast(T("转码提交失败"), false);
  }
}
function renderTranscodeStatus(body) {
  const t = $("tcStatusTable"); t.querySelector("tbody").innerHTML = "";
  const b0 = body || {};
  const rows = [["任务", b0.task_id], ["条目", b0.item_id], ["档位", b0.profile], ["状态", b0.status],
    ["进度", b0.progress != null ? b0.progress + "%" : "-"], ["输出", b0.output_key || "-"], ["错误", b0.error_msg || "-"]];
  rows.forEach(r => {
    const tr = document.createElement("tr");
    const td1 = document.createElement("td"); td1.textContent = r[0];
    const td2 = document.createElement("td"); td2.textContent = r[1] == null ? "-" : String(r[1]);
    tr.appendChild(td1); tr.appendChild(td2); t.querySelector("tbody").appendChild(tr);
  });
}
async function queryTranscode() {
  const id = $("tcTaskId").value.trim();
  if (!id) { $("tcMsg").textContent = T("请填写任务 ID"); return; }
  const { resp, body } = await api("/api/transcode/" + encodeURIComponent(id));
  if (!resp.ok) { failMsg($("tcFormMsg"), "查询失败 (HTTP " + resp.status + ")", queryTranscode); return; }
  $("tcMsg").textContent = "";
  renderTranscodeStatus(body || {});
  if (!TC_TERMINAL.includes((body || {}).status)) pollTranscodeTask(id);
}
async function cancelTranscodeTask() {
  const id = $("tcTaskId").value.trim();
  if (!id) { $("tcMsg").textContent = T("请填写任务 ID"); return; }
  if (!(await Dialog.confirm({ message: T("确认取消转码任务 ") + id + T("？进行中的转码将中止。"), danger: true }))) return;
  const { resp } = await api("/api/transcode/" + encodeURIComponent(id), { method: "DELETE" });
  if (resp.ok) { toast(T("已请求取消任务")); queryTranscode(); }
  else { $("tcMsg").textContent = T("取消失败 (HTTP ") + resp.status + ")"; }
}
/* usability-audit P2：播放历史接统一分页助手（limit 累加形态）。 */
const historyPager = makePager({
  url: "/api/playback/history", size: 50, mode: "limit", button: "historyMore", info: "historyPageInfo",
  onError: (resp, body) => { failMsg($("historyMsg"), "历史加载失败 (HTTP " + resp.status + ")", loadPlaybackHistory); },
  render: (rows, reset) => {
    /* 第283轮·列表平铺覆盖补全：平铺分支交 js/list-flat.js 渲染卡片（双容器互斥显隐在 sync 一步完成）；列表模式=现状不变。 */
    if (HX.listFlat && HX.listFlat.renderHistory(rows, reset)) return;
    const t = $("historyTable");
    if (reset) t.querySelector("tbody").innerHTML = "";
    rows.forEach(r => {
      const tr = document.createElement("tr");
      const td1 = document.createElement("td");
      const idText = r.itemId || "-";
      td1.textContent = idText.length > 13 ? idText.slice(0, 13) + "…" : idText;
      if (idText.length > 13) td1.title = idText;
      const pos = r.positionSeconds != null
        ? Math.floor(r.positionSeconds / 60) + " 分 " + (r.positionSeconds % 60) + " 秒" : "-";
      const dur = r.durationSeconds != null ? Math.floor(r.durationSeconds / 60) + " 分" : "-";
      const td2 = document.createElement("td"); td2.appendChild(historyProgress(r.positionSeconds, r.durationSeconds));
      const td3 = document.createElement("td"); td3.textContent = dur;
      const td4 = document.createElement("td");
      td4.textContent = relTime(r.lastPlayedAt);
      if (r.lastPlayedAt) td4.title = String(r.lastPlayedAt).replace("T", " ").slice(0, 19);
      tr.appendChild(td1); tr.appendChild(td2); tr.appendChild(td3); tr.appendChild(td4);
      t.querySelector("tbody").appendChild(tr);
    });
    $("historyEmpty").classList.toggle("hide", historyPager.st.loaded > 0);
  }
});
function historyProgress(posSec, durSec) {
  const box = document.createElement("span");
  box.className = "hbar";
  const track = document.createElement("span"); track.className = "track";
  const fill = document.createElement("span"); fill.className = "fill";
  const ok = typeof posSec === "number" && typeof durSec === "number" && durSec > 0;
  if (ok) {
    const pct = Math.max(0, Math.min(100, Math.round(posSec / durSec * 100)));
    fill.style.width = pct + "%";
    const txt = document.createElement("span"); txt.className = "txt"; txt.textContent = pct + "%";
    track.appendChild(fill); box.appendChild(track); box.appendChild(txt);
  } else {
    box.textContent = posSec != null ? Math.floor(posSec / 60) + T(" 分 ") + (posSec % 60) + T(" 秒") : "-";
  }
  return box;
}
async function loadPlaybackHistory() {
  historyPager.reset();
  historyPager.loadMore();
}

  HX.video = Object.assign(HX.video || {}, {
    videoSub, videoPager, videoFacet,
    buildLibraryTree, renderLibraryTree, markLibraryActive,
    videoLibs, loadVideoFacets, renderVideoFacetManage, createVideoDimension,
    loadVideoItems, assignMediaItem, loadVideo, createVideoLibrary,
    scanVideoLibrary, uploadVideos, loadTranscode, pollTranscodeTask,
    submitTranscode, renderTranscodeStatus, queryTranscode, cancelTranscodeTask,
    historyProgress, loadPlaybackHistory, statusBadge, loadMyTranscodeTasks,
    loadVideoFavorites, syncVideoFavStars, toggleVideoFavorite,
    /* 第278轮：平铺渲染入口（harness fns/probes 解析经 app.js 别名表） */
    renderVideoTiles,
    historyPager,
    __live: {
      videoLibFilterId: { get: () => videoLibFilterId, set: (x) => { videoLibFilterId = x; } }
    }
  });
})();
