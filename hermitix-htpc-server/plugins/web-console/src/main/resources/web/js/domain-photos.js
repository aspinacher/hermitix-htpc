/* ===== js/domain-photos.js — 图片域（浏览/网格/灯箱/批量选择/上传/扫描）
 * 2026-12-16 批1：自 app.js（4693 行）拆分——机械移动 + 指定修复（主册 §3/§6；归属见批1 manifest）。
 * 2026-12-16 批2：markPhotoSub→makeSubnav；原生 prompt/confirm×7→Dialog.prompt/Dialog.confirm（消息文案键不变）。
 * 2026-12-16 fe-batches photos-trash-slideshow：VIS-15 avif/jxl/heic 预览适配（photoMediaNode/photoPreviewNode 回落块）；
 *   VIS-35 删除行为变更提示（软删入回收站 toast）；分册2 §4.3 photos stat-strip 补齐（ensurePhotosStatsStrip）；
 *   photoSub 增 trash 子视图位（面板/按钮由 domain-photos-albums.js 动态生成——index.html 本批冻结）。
 *   2026-12-17 第280轮·图片域UX修复批：A 上传直传（去分类门槛）/ B 单照片加相册按钮删除+批量选择器化 /
 *   C 页头chrome压缩（统计卡与底部状态栏重复→删除 + 刷新/批量选择行并入 ctx-head 单行）。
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

/* ===== fe-batches photos-trash-slideshow（VIS-15 avif/jxl 预览适配，store-only 格式口径）=====
 * 上传白名单已扩 11 格式，avif/jxl/heic 为 store-only（无服务端缩略图/宽高；/thumb 无缩略图时回落原图字节+原 Content-Type）：
 * - avif：浏览器原生渲染（Chrome 85+/Firefox 93+/Safari 16.4+）→ img 直开原图，零特殊处理；
 * - jxl：无浏览器解码器（已知限制）→ 不发缩略图请求，直接放「格式提示+下载」回落块；
 * - heic/heif：Safari 原生渲染、其余浏览器不渲染 → 尝试渲染，onerror 回落同提示+下载；
 * - 其余 onerror/取流失败 → photoPreviewNode（提示+下载按钮），替代原裸 alt 文案。
 * index.html/shell.js/app.js 本批冻结 → 回落 DOM 全动态生成（style.cssText + 按钮 onclick，CSP 合规同批2 动态构建先例）。
 */
function photoPreviewFormat(p) { return String((p && p.format) || "").toLowerCase(); }
function photoPreviewBlocked(p) { return photoPreviewFormat(p) === "jxl"; }
function photoDownloadOriginal(id, p) {
  const name = ((p && p.objectKey) || "").split("/").pop() || String(id || "photo");
  fetch("/api/vision/photo/" + id + "/original", { headers: { "Authorization": "Bearer " + token } })
    .then(r => { if (!r.ok) throw new Error("HTTP " + r.status); return r.blob(); })
    .then(b => {
      const a = document.createElement("a");
      a.href = URL.createObjectURL(b);
      a.download = name;
      document.body.appendChild(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(a.href), 4000);
    })
    .catch(() => toast(T("原图下载失败"), false));
}
/* 预览回落块三形态：grid（1/1 与格图同尺寸）/ row（48px 与行图同尺寸，点击进灯箱看提示+下载）/ modal（灯箱/放映宽区）。 */
function photoPreviewNode(p, msg, mode) {
  const box = document.createElement("div");
  const base = "display:flex;flex-direction:column;align-items:center;justify-content:center;gap:6px;background:var(--color-pane);color:var(--color-ink3);font-size:12px;text-align:center;box-sizing:border-box;padding:8px;";
  if (mode === "row") box.style.cssText = base + "width:48px;height:48px;padding:2px;font-size:11px;border-radius:6px;border:1px solid var(--color-border);cursor:pointer;";
  else if (mode === "modal") box.style.cssText = base + "width:100%;min-height:160px;border:1px solid var(--color-border);border-radius:var(--r-ctl);";
  else box.style.cssText = base + "width:100%;aspect-ratio:1/1;cursor:pointer;";
  const t1 = document.createElement("div");
  t1.textContent = msg != null ? msg : T("预览加载失败");
  box.appendChild(t1);
  if (mode !== "row") {
    const dl = document.createElement("button");
    dl.type = "button"; dl.className = "btn ghost btn-sm";
    dl.textContent = T("下载");
    dl.onclick = (ev) => { ev.stopPropagation(); photoDownloadOriginal(p && p.id, p); };
    box.appendChild(dl);
  }
  return box;
}
/* 网格/列表媒体节点：jxl store-only → 不发缩略图请求，直接放回落块；其余格式仍走缩略图→blob，
 * 失败原位替换为同回落块（heic/heif Safari 原生渲染成功，其余浏览器 onerror 回落）。compact=列表行形态。 */
function photoMediaNode(p, idx, compact) {
  if (photoPreviewBlocked(p)) {
    const fb = photoPreviewNode(p, T("JXL 格式：浏览器暂不支持预览，可下载查看"), compact ? "row" : "grid");
    /* 第281轮：JXL 回落点击与图点击同款走 lbOpen+showDetail（查看器计数/箭头导航上下文一致）。 */
    fb.onclick = () => { lbOpen(photoViewIds, idx); showDetail(p.id); };
    return fb;
  }
  const img = document.createElement("img");
  img.alt = p.objectKey;
  img.style.cssText = "background:var(--color-pane)";
  if (!compact) img.title = (p.takenAt || "").replace("T", " ").slice(0, 16);
  img.onclick = () => { lbOpen(photoViewIds, idx); showDetail(p.id); };
  img.onerror = () => {
    const fmt = photoPreviewFormat(p);
    const msg = (fmt === "heic" || fmt === "heif") ? T("HEIC 格式：浏览器暂不支持内联预览，可下载查看") : T("预览加载失败");
    const fb = photoPreviewNode(p, msg, compact ? "row" : "grid");
    if (img.parentNode) img.replaceWith(fb);
  };
  loadThumb(img, p.id);
  return img;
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
  /* 第282轮（delivery-flow-gate R4）：上传按钮 title 悬浮解释行删除（按钮语义自明）；
   * 上传直传口径不变——photo-upload-pick 旧门槛由文件尾 bindPhotoUploadDirect 静态直连旁路。 */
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
        const idx = photoViewIds.indexOf(p.id);
        const media = photoMediaNode(p, idx, false);
        /* 第280轮·UX修复批B（R3 侵扰按钮移除）：网格 cell 悬停「加相册」覆盖层删除——
         * 有批量选择替代路径（勾 1 张 → 加入相册，Google Photos 模型）；sel-box 批量选择保留。 */
        cell.appendChild(media);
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
        const idx = photoViewIds.indexOf(p.id);
        const media = photoMediaNode(p, idx, true);
        const name = document.createElement("div");
        name.className = "pr-name";
        name.textContent = (p.objectKey || "").split("/").pop() || T("(未命名)");
        const time = document.createElement("div");
        time.className = "pr-time";
        time.textContent = (p.takenAt || "").replace("T", " ").slice(0, 16);
        /* 第280轮·UX修复批B（R3）：列表行内「加相册」按钮删除（同网格 cell 口径）。 */
        row.appendChild(media); row.appendChild(name); row.appendChild(time);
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

/* ===== 第280轮·UX修复批C（R1 页头单行化）：photos stat-strip 动态补齐函数删除 =====
 * 原「分册2 §4.3 stat-strip 补齐」与底部状态栏（photoStatusBar，第259轮口径）计数完全重复
 * （照片/相册/分类三卡 vs 状态栏同三项）——本批 UX 裁决=删页头统计卡，计数保留在底部状态栏；
 * 页头由此单行化（h1+描述单行，总高 ≤64px）。ensurePhotosStatsStrip 随之删除（唯一调用方=loadPhotos）。 */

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
  /* 第280轮·UX修复批B：名称输入 prompt → 相册选择器（domain-photos-albums.js pickAlbumDialog：
   * 下拉列现有相册 + 末项「新建相册…」仅新建时输名）。错名即「相册不存在」的断流缺陷随之消除。 */
  const hit = await HX.photos.pickAlbumDialog({ title: T("把所选 ") + photoSelSet.size + T(" 张加入相册") });
  if (!hit) return;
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
/* ===== 第280轮·全局chrome修复批 R3 补刀：批量「移动到分类」名称输入 prompt → 分类选择器 =====
 * photos-ux 批决策点4 后续候选（photoSelPromptMove 错名「分类不存在」断流缺陷）。复用 pickAlbumDialog 模式
 * （domain-photos-albums.js 先例）：下拉列 photoCatFlat 现有分类（parentId 深度表意空格缩进）；无新建哨兵
 * （移动目标必须存在；建分类走侧栏快速新建表单）。Promise 语义对齐 Dialog.prompt：取消/Esc/遮罩=null；确认=分类对象。 */
function pickCatDialog(opts) {
  opts = opts || {};
  return new Promise((resolve) => {
    let settled = false;
    const settle = (v) => { if (!settled) { settled = true; resolve(v); } };
    let confirmed = false;
    const cats = photoCatFlat || [];
    if (!cats.length) { toast(T("暂无分类，请先在左侧创建分类"), false); settle(null); return; }
    const depthOf = (c) => {
      let d = 0, cur = c, guard = 0;
      while (cur && cur.parentId != null && guard++ < 16) {
        const p = cats.find(x => String(x.id) === String(cur.parentId));
        if (!p) break;
        cur = p; d++;
      }
      return d;
    };
    const sel = document.createElement("select");
    sel.style.width = "100%";
    cats.forEach(c => {
      const o = document.createElement("option");
      o.value = String(c.id);
      o.textContent = "　".repeat(depthOf(c)) + (c.name || "-");
      sel.appendChild(o);
    });
    const confirmPick = () => {
      confirmed = true;
      Modal.close();
      settle(cats.find(c => String(c.id) === sel.value) || null);
    };
    Modal.open({
      title: opts.title != null ? opts.title : T("移动到分类"),
      bodyEl: sel,
      actions: [
        { label: T("act.confirm"), kind: "primary", onClick: confirmPick },
        { label: T("act.cancel"), kind: "ghost", onClick: () => { Modal.close(); } }
      ],
      onClose: () => { if (!confirmed) settle(null); },
      focusEl: sel
    });
  });
}
async function photoSelPromptMove() {
  if (!photoSelSet.size) { toast(T("请先选择照片"), false); return; }
  /* 第280轮·全局chrome修复批：名称输入 prompt → 分类选择器（pickCatDialog；错名断流缺陷随之消除）。 */
  const hit = await pickCatDialog({ title: T("把所选 ") + photoSelSet.size + T(" 张移动到分类") });
  if (!hit) return;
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
  /* fe-batches（VIS-35 行为变更）：DELETE /photo/{id} 硬删 → 软删入回收站（30 天保留、可还原；响应含
     deletedAt/purgeAfter/retentionDays）。确认文案与完成 toast 随新契约（「已移入回收站（30 天）」）。 */
  if (!(await Dialog.confirm({ message: T("确认删除所选 ") + photoSelSet.size + T(" 张照片？将移入回收站，30 天后彻底删除。"), danger: true }))) return;
  let ok = 0, fail = 0;
  for (const pid of photoSelSet) {
    const { resp } = await api("/api/vision/photo/" + pid, { method: "DELETE" });
    resp.ok ? ok++ : fail++;
  }
  if (ok > 0) toast(T("已移入回收站（30 天）：成功 ") + ok + (fail ? T(" 失败 ") + fail : ""), fail === 0);
  else toast(T("批量删除完成：成功 ") + ok + T(" 失败 ") + fail, fail === 0);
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
    /* 第281轮·用户口径「创建分类输入框应该出现在要创建的位置」：分类行 ＋ 内联建子分类——
     * 悬停显示（与改名/删除同行 ops 组）；闭包直连 HX.sidebarCreate（stopPropagation 防随行 cat-pick 连带触发）。 */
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
    loadCatSubtree();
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
      /* 第282轮断点修复：原计数表达式引用未定义变量（extras 回调参数实为 r，行数据在 r.cat 下）
       * → 有分类时 ReferenceError（管理页分类树白屏）；按 renderManageRows 契约 label(r)/extras(r) 读取。 */
      cnt.textContent = " (" + ((r && r.cat && r.cat.photoCount) || 0) + ")";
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
/* 批2（分册1 §1）：markPhotoSub 收编为 makeSubnav 工厂实例（原函数内加载钩子→onShow，语义不变）。
   fe-batches photos-trash-slideshow：增 trash 子视图位（VIS-35）——#photoTrash 面板与「回收站」子导航按钮
   由 domain-photos-albums.js 动态生成（index.html 本批冻结）；panels 在 select() 时解析 $(id)，生成顺序安全。 */
const photoSub = makeSubnav({
  domain: "photos", subnavId: "photoSubnav",
  panels: [["photoBrowse", "browse"], ["photoManage", "manage"], ["photoTrash", "trash"]],
  onShow: (key) => {
    if (key === "manage") { loadCategoryManage(); loadAlbumStorageOptions(); loadAlbums(); }
    else if (key === "trash") { if (typeof HX.photos.loadTrash === "function") HX.photos.loadTrash(); }
    else { loadAlbums(); }
  }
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
/* 第281轮：灯箱列表态访问器（js/photo-viewer.js 查看器 chrome 计数/箭头/导航复用 LB_LIST 语义）。 */
function getLbState() { return { list: LB_LIST, index: LB_INDEX }; }
/* 第281轮·照片查看器：showDetail 改接专用查看器层（不再走共享模态——62% 暗遮罩 + 720px 小面板 + 56vh 小图、
   头部标题占位致视觉偏上 = 用户口径问题）。渲染/键盘/JXL-HEIC 回落/批注全在 js/photo-viewer.js（HX.photoViewer）；
   调用点不变：网格/列表图点击、JXL 回落点击、lbGo 前后导航、render-harness fns/probes。 */
async function showDetail(id) {
  return HX.photoViewer.show(id);
}
async function uploadPhotos(input) {
  const files = Array.from(input.files || []);
  if (!files.length) return;
  let ok = 0, fail = 0;
  for (let i = 0; i < files.length; i++) {
    const f = files[i];
    $("photoMsg").textContent = T("上传中 ") + (i + 1) + "/" + files.length + "：" + f.name;
    try {
      const bytes = new Uint8Array(await f.arrayBuffer());
      /* 第280轮·上传直传（去门槛）：硬阻断删除——有分类传分类；无分类省略 categoryId
       *（后端 VisionEndpoints.uploadPhoto blankToNull → VisionUploadService 回落 photos/upload/ 默认池）。 */
      const qs = "filename=" + encodeURIComponent(f.name) + (photoCategoryId ? "&categoryId=" + encodeURIComponent(photoCategoryId) : "");
      const resp = await fetch("/api/vision/upload?" + qs, {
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

/* ===== 第282轮·上传直传断点修复：shell.js ACTIONS "photo-upload-pick" 仍带旧门槛（无分类 → toast + 阻断；
 * shell.js 800 行冻结不可改）——与第280批「上传直传（去门槛）」交付口径冲突（无分类路径 UI 不可达）。
 * 静态直连（sidebar-create #albumGroupAdd 先例）：按钮级监听先于 document 委托触发，stopPropagation 旁路旧动作；
 * 文件输入 change 委托（app.js photo-upload self → uploadPhotos）不变；有/无分类两路径由 uploadPhotos 自身承载。 ===== */
(function bindPhotoUploadDirect() {
  const btn = $("photoUploadBtn");
  if (btn && !btn.getAttribute("data-upload-direct-bound")) {
    btn.setAttribute("data-upload-direct-bound", "1");
    btn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      ev.preventDefault();
      const inp = $("photoUpload");
      if (inp && typeof inp.click === "function") inp.click();
    });
  }
})();

  HX.photos = Object.assign(HX.photos || {}, {
    loadThumb, syncLayoutToggle, syncPhotoSide, syncPhotoCtx,
    renameCategoryQuick, deleteCategoryQuick, createCategoryQuick, renderPhotoStatusBar,
    photoSelSyncBar, photoSelSetMode, photoSelPromptAlbum, photoSelPromptMove,
    photoSelDelete, loadPhotos, buildCategoryTree, renderCategoryTree,
    /* 第282轮：pickCatDialog 暴露（流程探针可达性——photoSelPromptMove 内部调用点不变）。 */
    pickCatDialog,
    renderAlbumSidebar, markAlbumActive, photoCtxCompose, photoCtxRefresh,
    pickAlbum, markCategoryActive, loadCategoryManage,
    createSubCategory, createCategory, renameCategory, deleteCategory,
    photoSub, refreshPhotoFilters, lbOpen, lbUpdatePos, getLbState,
    lbGo, showDetail, uploadPhotos, scanPhotos,
    photoPager, photoSelSet,
    /* fe-batches photos-trash-slideshow：预览适配导出（图片域内跨文件复用——domain-photos-albums.js 放映用） */
    photoPreviewFormat, photoPreviewBlocked, photoPreviewNode, photoDownloadOriginal,
    photoMediaNode,
    __live: {
      photoCategoryId: { get: () => photoCategoryId, set: (x) => { photoCategoryId = x; } },
      photoLayout: { get: () => photoLayout, set: (x) => { photoLayout = x; } },
      photoSideHidden: { get: () => photoSideHidden, set: (x) => { photoSideHidden = x; } },
      photoSelMode: { get: () => photoSelMode, set: (x) => { photoSelMode = x; } },
      photoViewIds: { get: () => photoViewIds, set: (x) => { photoViewIds = x; } }
    }
  });
})();
