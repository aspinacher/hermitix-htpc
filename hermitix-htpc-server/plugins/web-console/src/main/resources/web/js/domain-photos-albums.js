/* ===== js/domain-photos-albums.js — 图片域·相册（相册 CRUD/口令解锁/令牌/存储选项）
 * 2026-12-16 批1：自 app.js（4693 行）拆分——机械移动 + 指定修复（主册 §3/§6；归属见批1 manifest）。
 * 2026-12-16 批2：#albumPwModal 并入统一 #modal 体系（分册1 §4）——openAlbumPw/closeAlbumPw/submitAlbumPw 语义、
 * X-Space-Unlock 令牌、hermitix_album_tokens 存储、8h 有效期提示文案逐字保持；423 重试链（loadPhotos 预检 +
 * 解锁成功 loadPhotos/loadAlbums 自动重试 + readAlbumPhotos 423→解锁）环节不变。原生 prompt/confirm×3→Dialog。
 * 2026-12-16 fe-batches photos-trash-slideshow：VIS-35 回收站子视图（ensureTrashView/loadTrash/还原/彻底删/清空——
 *   面板与子导航按钮动态生成，index.html 本批冻结）；VIS-16 相册放映（Q7 终签=客户端兜底：相册源+批注解说不放幻灯片）；
 *   相册管理行增「放映」入口。800 行铁律：图片域新增逻辑由本文件与 domain-photos.js 分载（两文件均 <800）。
 *   2026-12-17 第280轮·图片域UX修复批B：相册选择器 pickAlbumDialog（下拉现有相册+末项「新建相册…」）；
 *   addToAlbum 名称输入 prompt → 选择器包装（单照片「加相册」按钮已随批B删除——单张=批量选择勾 1 张）。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

let ALBUMS_CACHE = [];
async function loadAlbums() {
  const { resp, body } = await api("/api/vision/albums");
  const list = $("albumManageList");
  list.innerHTML = "";
  if (!resp.ok) {
    failMsg($("photoMsg"), "相册加载失败 (HTTP " + resp.status + ")", loadAlbums);
    /* 批3（反模式清理，主册 §5.2 第4条）：T() HTML 包裹反模式 → EmptyState 纯文本；
     * DOM 一致（div.empty）；文案键「相册加载失败，请重试」已补 en 裸键。 */
    EmptyState.show(list, { kind: "error", text: T("相册加载失败，请重试") });
    return;
  }
  ALBUMS_CACHE = body.data || [];
  window.__ALBUMS = ALBUMS_CACHE;
  renderAlbumSidebar(ALBUMS_CACHE);
  const sel = $("albumFilter");
  const keep = sel.value;
  sel.innerHTML = '<option value="">' + T("全部相册") + '</option>';
  ALBUMS_CACHE.forEach(a => {
    const o = document.createElement("option"); o.value = a.id; o.textContent = a.name; sel.appendChild(o);
  });
  sel.value = keep;
  /* 批3（分册1 §3/§6）：手写相册 cm-row 收编 renderManageRows——行 DOM 一致（div.cm-row > span.cm-name + span.cm-ops）；
   * 每相册照片数预取（顺序 await，顺序与语义同原），张数与 🔒 徽标为 cm-name 尾部 cat-cnt 节点（extras）；
   * 空态走 EmptyState（T("暂无相册，先创建一个")，en 裸键已补；原 T() HTML 包裹反模式随之清除）。
   * 差异披露：原实现每相册取数完成即追加行，收编后为全部取数完成后一次性渲染（renderManageRows 语义）。 */
  const rowsData = [];
  for (const a of ALBUMS_CACHE) {
    let count = 0;
    try { const r2 = await albumPhotosApi(a.id); if (r2.resp.ok) count = Array.isArray(r2.body.data) ? r2.body.data.length : 0; } catch (e) {}
    rowsData.push({ album: a, count: count });
  }
  renderManageRows(list, rowsData, {
    label: (r) => r.album.name || "-",
    extras: (r) => {
      const out = [];
      const cnt = document.createElement("span");
      cnt.className = "cat-cnt";
      cnt.textContent = " (" + r.count + T(" 张)");
      out.push(cnt);
      // 第238轮：已加锁相册行内显示 🔒
      if (r.album.passwordEnabled) {
        const lock = document.createElement("span");
        lock.className = "cat-cnt"; lock.title = T("已设置口令"); lock.textContent = " \ud83d\udd12";
        out.push(lock);
      }
      return out;
    },
    ops: (r) => {
      const a = r.album;
      const out = [
        mkGhostSm(T("查看"), () => viewAlbum(a.id)),
        /* fe-batches photos-trash-slideshow（VIS-16，Q7 终签=客户端兜底）：相册放映入口——相册照片序列全屏播放。 */
        mkGhostSm(T("放映"), () => startAlbumSlideshow(a.id)),
        mkGhostSm(T("改名"), () => renameAlbumUi(a.id, a.name)),
        mkGhostSm(a.passwordEnabled ? T("改密") : T("设密"), () => openAlbumPw("set", a.id, a.name))
      ];
      if (a.passwordEnabled) out.push(mkGhostSm(T("取消密码"), () => openAlbumPw("clear", a.id, a.name)));
      out.push(mkGhostSm(T("删除"), () => deleteAlbumUi(a.id, a.name)));
      return out;
    },
    empty: "暂无相册，先创建一个"
  });
}

// 第238轮：模态按钮与回车提交绑定 + 启动时载入已存解锁令牌
/* ===== 第238轮·§3 空间密码：相册解锁/设密（密钥只写不读，对齐 admin-config 口径）===== */
let ALBUM_PW_MODE = "";       // "unlock" | "set" | "clear"
let ALBUM_PW_TARGET = "";     // 目标相册 id
let ALBUM_TOKENS = {};        // albumId -> 解锁令牌（内存态；localStorage 存在 hermitix_album_tokens）

function loadAlbumTokens() {
  try { ALBUM_TOKENS = JSON.parse(localStorage.getItem("hermitix_album_tokens") || "{}") || {}; } catch (e) { ALBUM_TOKENS = {}; }
}

function saveAlbumTokens() {
  try { localStorage.setItem("hermitix_album_tokens", JSON.stringify(ALBUM_TOKENS)); } catch (e) {}
}

function albumToken(id) { return ALBUM_TOKENS[id] || ""; }

/* 批2（分册1 §4）：口令表单动态构建并入统一 #modal——元素 id/类名/data-i18n/文案与原第二模态一致；
   submitAlbumPw 仍经 $("albumPwInput")/$("albumPwMsg") 读写（动态构建后 id 仍在），423 解锁链代码零改动。
   差异披露：标题移入 #modal 头部 modalTitle；确定/取消按钮随表单行（原布局）；Tab 焦点陷阱由统一模态提供（新增，F3 §5.3 口径）。 */
function openAlbumPw(mode, id, name) {
  ALBUM_PW_MODE = mode; ALBUM_PW_TARGET = id;
  const frag = document.createDocumentFragment();
  const hint = document.createElement("div");
  hint.id = "albumPwHint"; hint.className = "msg"; hint.style.marginBottom = "8px";
  frag.appendChild(hint);
  const row = document.createElement("div");
  row.className = "form-row";
  const input = document.createElement("input");
  input.id = "albumPwInput";
  input.type = "password";
  input.placeholder = "口令（6-128 位）";
  input.setAttribute("aria-label", "相册口令");
  input.style.width = "220px";
  const ok = document.createElement("button");
  ok.type = "button"; ok.id = "albumPwOk"; ok.className = "btn btn-sm";
  ok.setAttribute("data-i18n", "确定"); ok.textContent = T("确定");
  ok.onclick = () => submitAlbumPw();
  const cancel = document.createElement("button");
  cancel.type = "button"; cancel.id = "albumPwCancel"; cancel.className = "btn ghost btn-sm";
  cancel.setAttribute("data-i18n", "取消"); cancel.textContent = T("取消");
  cancel.onclick = () => closeAlbumPw();
  row.appendChild(input); row.appendChild(ok); row.appendChild(cancel);
  frag.appendChild(row);
  const msg = document.createElement("div");
  msg.id = "albumPwMsg"; msg.className = "msg"; msg.style.marginTop = "6px";
  frag.appendChild(msg);
  input.value = ""; msg.textContent = "";
  hint.textContent = mode === "unlock"
    ? ("相册「" + (name || id) + "」已加锁，输入口令解锁后查看（本次会话内有效 8 小时）")
    : (mode === "set" ? ("为相册「" + (name || id) + "」设置口令（6-128 位；设密后查看需先解锁）") : ("取消相册「" + (name || id) + "」的口令？取消后无需解锁即可查看"));
  input.addEventListener("keydown", (ev) => { if (ev.key === "Enter") submitAlbumPw(); });
  const titleText = mode === "unlock" ? T("解锁相册") : (mode === "set" ? T("设置相册口令") : T("取消相册口令"));
  Modal.open({
    title: titleText,
    bodyEl: frag,
    onClose: () => { ALBUM_PW_MODE = ""; ALBUM_PW_TARGET = ""; }
  });
  input.focus();
}

function closeAlbumPw() {
  closeModal();
  ALBUM_PW_MODE = ""; ALBUM_PW_TARGET = "";
}

async function submitAlbumPw() {
  const input = $("albumPwInput"), msg = $("albumPwMsg");
  const pw = input ? input.value : "";
  if (ALBUM_PW_MODE === "set" && (pw.length < 6 || pw.length > 128)) {
    if (msg) msg.textContent = T("口令长度须 6-128 位"); return;
  }
  if (ALBUM_PW_MODE !== "clear" && !pw) { if (msg) msg.textContent = T("请输入口令"); return; }
  const id = ALBUM_PW_TARGET;
  try {
    if (ALBUM_PW_MODE === "unlock") {
      const { resp, body } = await api("/api/vision/albums/" + id + "/unlock", { method: "POST", body: JSON.stringify({ password: pw }) });
      if (resp.ok && body.data && body.data.token) {
        ALBUM_TOKENS[id] = body.data.token; saveAlbumTokens();
        closeAlbumPw(); toast(T("已解锁"));
        const hit = (window.__ALBUMS || []).find(a => String(a.id) === String(id));
        const ctx = $("photoCtxName");
        if (ctx) ctx.textContent = hit ? (T("相册 · ") + hit.name) : T("相册");
        loadPhotos(); loadAlbums();
      } else {
        if (msg) msg.textContent = (body && body.message) || T("口令不正确");
      }
    } else if (ALBUM_PW_MODE === "set") {
      const { resp, body } = await api("/api/vision/albums/" + id + "/password", { method: "PUT", body: JSON.stringify({ password: pw }) });
      if (resp.ok) { closeAlbumPw(); toast(T("已设置口令（查看需解锁）")); delete ALBUM_TOKENS[id]; saveAlbumTokens(); loadAlbums(); }
      else if (msg) msg.textContent = (body && body.message) || T("设置失败");
    } else if (ALBUM_PW_MODE === "clear") {
      const { resp } = await api("/api/vision/albums/" + id + "/password", { method: "DELETE" });
      if (resp.ok) { closeAlbumPw(); delete ALBUM_TOKENS[id]; saveAlbumTokens(); toast(T("已取消口令")); loadPhotos(); loadAlbums(); }
      else if (msg) msg.textContent = T("取消失败");
    }
  } catch (e) {
    if (msg) msg.textContent = T("网络错误，请重试");
  }
}

// 带解锁令牌请求相册内容（无令牌时直接请求，服务端 423 由调用方处理）
async function albumPhotosApi(id) {
  const tok = albumToken(id);
  const opts = {};
  if (tok) opts.headers = { "X-Space-Unlock": tok };
  return api("/api/vision/albums/" + id + "/photos", opts);
}

// 读相册内容：423 → 弹解锁框（解锁成功后自动重试）
async function readAlbumPhotos(id) {
  let r = await albumPhotosApi(id);
  if (r.resp.status === 423) {
    const hit = (window.__ALBUMS || []).find(a => String(a.id) === String(id));
    openAlbumPw("unlock", id, hit ? hit.name : "");
    return null;
  }
  return r;
}
/* 批2：静态接线（ok/cancel/Enter/遮罩/Esc）随第二模态 DOM 删除——ok/cancel/Enter 移入 openAlbumPw 每次动态构建时绑定；
   遮罩点击/Esc 由统一模态既有路径承接（#modal 遮罩 data-act="close-modal" + app.js Esc→closeModal→onClose 复位）。
   启动时载入已存解锁令牌（hermitix_album_tokens）保持不变。 */
(function bindAlbumPwModal() {
  function ready(fn) {
    if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", fn);
    else fn();
  }
  ready(function () {
    loadAlbumTokens();
  });
})();
function viewAlbum(id) {
  const sel = $("albumFilter");
  if (sel) sel.value = id;
  loadPhotos();
}
async function renameAlbumUi(id, oldName) {
  const name = await Dialog.prompt({ title: T("重命名相册："), value: oldName || "" });
  if (name == null) return;
  const t = name.trim();
  if (!t) { toast(T("相册名不能为空"), false); return; }
  const { resp, body } = await api("/api/vision/albums/" + encodeURIComponent(id), { method: "PUT", body: JSON.stringify({ name: t }) });
  if (resp.ok) { toast(T("相册已重命名：") + t); loadAlbums(); }
  else { $("uploadMsg").textContent = (body.message || T("重命名失败")) + " (HTTP " + resp.status + ")"; }
}
async function deleteAlbumUi(id, name) {
  if (!(await Dialog.confirm({ message: T("删除相册「") + (name || id) + T("」？照片本身不会被删除。"), danger: true }))) return;
  const { resp, body } = await api("/api/vision/albums/" + encodeURIComponent(id), { method: "DELETE" });
  if (resp.ok || resp.status === 204) { toast(T("相册已删除：") + (name || id)); loadAlbums(); }
  else { $("uploadMsg").textContent = (body.message || T("删除失败")) + " (HTTP " + resp.status + ")"; }
}
/* 第281轮：返回值=成功标志（既有 data-act="create-album" 调用方忽略返回值，行为零变化）——
 * 侧栏内联相册名输入（js/sidebar-create.js openAlbumEditor）依此决定「成功关输入框 / 失败留输入框」。 */
async function createAlbum() {
  const name = $("albumName").value;
  if (!name) return false;
  const spEl = $("albumStorage"), pfEl = $("albumPrefix");
  const body = { name };
  if (spEl && spEl.value) body.storageProfileId = spEl.value;
  if (pfEl && pfEl.value.trim()) body.storagePrefix = pfEl.value.trim();
  const { resp } = await api("/api/vision/albums", { method: "POST", body: JSON.stringify(body) });
  if (resp.ok) { $("albumName").value = ""; if (pfEl) pfEl.value = ""; toast(T("相册已创建：") + name); loadAlbums(); return true; }
  else { toast(T("创建相册失败"), false); return false; }
}
async function loadAlbumStorageOptions() {
  const sel = $("albumStorage");
  if (!sel) return;
  const keep = sel.value;
  sel.innerHTML = '<option value="">' + T("默认存储（继承全局/域配置）") + '</option>';
  try {
    const res = await api("/api/storage/profiles");
    const list = (res.body && res.body.profiles) || [];
    for (const p of list) {
      if (!p.enabled) continue;
      const o = document.createElement("option");
      o.value = p.id;
      o.textContent = p.name + "（" + (p.scope === "global" ? T("全局") : (p.scope || "").replace("domain:", "") + T("域")) + " · " + (p.bucket || "") + "）";
      sel.appendChild(o);
    }
    if (keep) sel.value = keep;
  } catch (e) { /* 非管理员：仅默认项，相册仍可创建 */ }
}
/* ===== 第280轮·UX修复批B：相册选择器（批量「加入相册」从名称输入 prompt → 下拉选择）=====
 * 动因（任务书 B：侵扰+断流双重缺陷）：原 Dialog.prompt 输入相册名，错名即「相册不存在/可在管理页创建」
 * ——既无效率又断流。选择器=下拉列 ALBUMS_CACHE 现有相册 + 末项「新建相册…」（仅新建时 prompt 名称并 POST 创建）。
 * 单照片「加相册」按钮已删（domain-photos.js 网格/列表两处，R3）——单张场景=批量选择勾 1 张（Google Photos 模型）；
 * addToAlbum(photoId) 保留为选择器包装（app.js 别名 A.addToAlbum 仍有效，无跨文件写权需求）。
 * Promise 语义对齐 Dialog.prompt：取消/Esc/遮罩=null；确认=相册对象（新建时=创建后的相册对象）。 */
const ALBUM_NEW_SENTINEL = "__new_album__";
function pickAlbumDialog(opts) {
  opts = opts || {};
  return new Promise((resolve) => {
    let settled = false;
    const settle = (v) => { if (!settled) { settled = true; resolve(v); } };
    let confirmed = false; // 确认点击后由异步流 settle；onClose 仅处理未确认关闭（Esc/遮罩/取消按钮）
    const sel = document.createElement("select");
    sel.style.width = "100%";
    (ALBUMS_CACHE || []).forEach(a => {
      const o = document.createElement("option");
      o.value = String(a.id); o.textContent = a.name || "-";
      sel.appendChild(o);
    });
    const oNew = document.createElement("option");
    oNew.value = ALBUM_NEW_SENTINEL; oNew.textContent = T("新建相册…");
    sel.appendChild(oNew);
    if (!(ALBUMS_CACHE || []).length) sel.value = ALBUM_NEW_SENTINEL; // 无相册 → 直接落新建
    const confirmPick = async () => {
      confirmed = true;
      const v = sel.value;
      Modal.close();
      if (v !== ALBUM_NEW_SENTINEL) { settle((ALBUMS_CACHE || []).find(a => String(a.id) === v) || null); return; }
      const name = await Dialog.prompt({ title: T("新建相册"), value: "" });
      if (name == null) { settle(null); return; }
      const t = name.trim();
      if (!t) { toast(T("相册名不能为空"), false); settle(null); return; }
      const { resp } = await api("/api/vision/albums", { method: "POST", body: JSON.stringify({ name: t }) });
      if (!resp.ok) { toast(T("创建相册失败"), false); settle(null); return; }
      toast(T("相册已创建：") + t);
      await loadAlbums(); // 刷新 ALBUMS_CACHE/侧栏/管理页（下拉与计数同步）
      settle((ALBUMS_CACHE || []).find(a => (a.name || "").trim() === t) || null);
    };
    Modal.open({
      title: opts.title != null ? opts.title : T("加入相册"),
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
/* 第280轮：单照片加入相册=选择器包装（原名称输入 prompt 删除；UI 入口已随批B移除，保留作程序化路径）。 */
async function addToAlbum(photoId) {
  if (!photoId) return;
  const hit = await pickAlbumDialog({ title: T("加入相册") });
  if (!hit) return;
  const { resp } = await api("/api/vision/albums/" + hit.id + "/photos", { method: "POST", body: JSON.stringify({ photoId }) });
  if (resp.ok) { $("photoMsg").textContent = T("已加入相册「") + hit.name + "」"; toast(T("已加入相册「") + hit.name + "」"); }
  else { $("photoMsg").textContent = T("加入失败 (HTTP ") + resp.status + ")"; toast(T("加入相册失败"), false); }
}

/* ===== fe-batches photos-trash-slideshow：回收站子视图（VIS-35）=====
 * index.html/shell.js/app.js 本批冻结 → #photoTrash 面板与 #photoSubnav「回收站」按钮于 DOM ready 动态生成
 * （批2 #albumPwModal 动态构建先例）；子导航入口走既有通用 sub 委托（data-act="sub" data-domain="photos"
 * data-view="trash"），面板显隐由 photoSub.makeSubnav panels 承接（domain-photos.js 侧已加 ["photoTrash","trash"]）。
 * 契约（VisionTrashEndpoints，live）：GET /api/vision/trash?limit&offset → {items,total}（item=photoId/format/
 * fileSize/takenAt/deletedAt/purgeAfter/daysLeft/galleryId；daysLeft 向上取整、0=已到期）；POST /api/vision/trash/
 * restore {photoIds:[...]}（单张/批量，部分成功语义 restored/unknown）；DELETE /api/vision/trash/{photoId} → 204；
 * DELETE /api/vision/trash → {purgedCount,photoIds}。到期清理=服务端读路径惰性任务（30 天，UI 只展示倒计时）。
 */
let TRASH_PAGER = null;
function trashSizeText(n) {
  if (n == null) return "";
  return n >= 1048576 ? (n / 1048576).toFixed(1) + " MB" : Math.max(1, Math.round(n / 1024)) + " KB";
}
function ensureTrashView() {
  const view = $("view-photos");
  const subnav = $("photoSubnav");
  if (!view || !subnav) return;
  if (!$("photoTrash")) {
    const panel = document.createElement("div");
    panel.id = "photoTrash";
    panel.className = "hide";
    const head = document.createElement("div");
    head.className = "page-head";
    const h1 = document.createElement("h1");
    h1.setAttribute("data-i18n", "回收站"); h1.textContent = T("回收站");
    const desc = document.createElement("div");
    desc.className = "desc";
    desc.setAttribute("data-i18n", "回收站中的照片保留 30 天，到期自动彻底删除");
    desc.textContent = T("回收站中的照片保留 30 天，到期自动彻底删除");
    head.appendChild(h1); head.appendChild(desc);
    panel.appendChild(head);
    const toolbar = document.createElement("div");
    toolbar.className = "form-row";
    toolbar.style.marginBottom = "8px";
    const emptyBtn = document.createElement("button");
    emptyBtn.type = "button"; emptyBtn.id = "trashEmptyBtn"; emptyBtn.className = "btn ghost btn-sm";
    emptyBtn.setAttribute("data-i18n", "清空回收站"); emptyBtn.textContent = T("清空回收站");
    emptyBtn.onclick = () => trashEmpty();
    const msg = document.createElement("span");
    msg.className = "msg"; msg.id = "trashMsg";
    toolbar.appendChild(emptyBtn); toolbar.appendChild(msg);
    panel.appendChild(toolbar);
    const listBox = document.createElement("div");
    listBox.id = "trashList";
    panel.appendChild(listBox);
    const pagerRow = document.createElement("div");
    pagerRow.className = "form-row";
    pagerRow.style.marginTop = "10px";
    pagerRow.style.alignItems = "center";
    const more = document.createElement("button");
    more.type = "button"; more.id = "trashMore"; more.className = "btn ghost btn-sm";
    more.setAttribute("data-i18n", "加载更多"); more.textContent = T("加载更多");
    const info = document.createElement("span");
    info.className = "msg"; info.id = "trashPageInfo";
    pagerRow.appendChild(more); pagerRow.appendChild(info);
    panel.appendChild(pagerRow);
    view.appendChild(panel);
  }
  const hasTrashTab = subnav.querySelector ? subnav.querySelector('[data-view="trash"]') : null;
  if (!hasTrashTab) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.setAttribute("data-act", "sub");
    btn.setAttribute("data-domain", "photos");
    btn.setAttribute("data-view", "trash");
    btn.setAttribute("data-i18n", "回收站");
    btn.textContent = T("回收站");
    subnav.appendChild(btn);
  }
  if (!TRASH_PAGER) {
    TRASH_PAGER = makePager({
      url: () => "/api/vision/trash",
      size: 60, mode: "offset", button: "trashMore", info: "trashPageInfo",
      onError: (resp) => { failMsg($("trashMsg"), T("回收站加载失败") + " (HTTP " + resp.status + ")", loadTrash); },
      render: (items) => { renderTrashRows(items); }
    });
    const more = $("trashMore");
    if (more) more.onclick = () => TRASH_PAGER.loadMore();
  }
}
function renderTrashRows(items) {
  const box = $("trashList");
  const msg = $("trashMsg");
  if (msg) msg.textContent = "";
  if (!box) return;
  renderManageRows(box, items || [], {
    label: (it) => {
      const fmt = String((it && it.format) || "-").toUpperCase();
      const size = trashSizeText(it && it.fileSize);
      const taken = it && it.takenAt ? " · " + String(it.takenAt).replace("T", " ").slice(0, 16) : "";
      return fmt + (size ? " · " + size : "") + taken;
    },
    extras: (it) => {
      const badge = document.createElement("span");
      badge.className = "cat-cnt";
      const dl = Number(it && it.daysLeft);
      badge.textContent = (it && it.daysLeft != null && dl > 0) ? (T("剩余 ") + dl + T(" 天")) : T("已到期");
      badge.title = T("到期后自动彻底删除");
      return [badge];
    },
    ops: (it) => [
      mkGhostSm(T("还原"), () => trashRestore(it && it.photoId)),
      mkGhostSm(T("彻底删除"), () => trashPurge(it && it.photoId))
    ],
    empty: "回收站为空：删除的照片会在此保留 30 天"
  });
}
function loadTrash() {
  if (!TRASH_PAGER) ensureTrashView();
  if (!TRASH_PAGER) return;
  TRASH_PAGER.reset();
  TRASH_PAGER.loadMore();
}
async function trashRestore(photoId) {
  if (!photoId) return;
  const { resp, body } = await api("/api/vision/trash/restore", { method: "POST", body: JSON.stringify({ photoIds: [photoId] }) });
  if (resp.ok && body && body.data && (body.data.restored || []).length) {
    toast(T("已还原"));
    loadTrash();
  } else if (resp.ok) {
    toast(T("还原失败"), false);
    loadTrash();
  } else {
    toast(((body && body.message) || T("还原失败")) + " (HTTP " + resp.status + ")", false);
  }
}
async function trashPurge(photoId) {
  if (!photoId) return;
  if (!(await Dialog.confirm({ message: T("确认彻底删除该照片？对象与关联记录将被永久移除，无法恢复。"), danger: true }))) return;
  const { resp, body } = await api("/api/vision/trash/" + encodeURIComponent(photoId), { method: "DELETE" });
  if (resp.ok || resp.status === 204) { toast(T("已彻底删除")); loadTrash(); }
  else toast(((body && body.message) || T("删除失败")) + " (HTTP " + resp.status + ")", false);
}
async function trashEmpty() {
  if (!(await Dialog.confirm({ message: T("确认清空回收站？回收站内所有照片将被彻底删除，无法恢复。"), danger: true }))) return;
  const { resp, body } = await api("/api/vision/trash", { method: "DELETE" });
  if (resp.ok) {
    const n = (body && body.data && body.data.purgedCount) || 0;
    toast(T("回收站已清空") + T("：") + n + T(" 张"));
    loadTrash();
  } else {
    toast(((body && body.message) || T("删除失败")) + " (HTTP " + resp.status + ")", false);
  }
}

/* ===== fe-batches photos-trash-slideshow：相册放映（VIS-16，Q7 终签=客户端兜底口径）=====
 * 服务端 M3 只保契约链（VisionSlideshowChainTest.java:37-144）：① 锁相册放映取数先解锁（423+X-Space-Unlock
 * 复用——readAlbumPhotos 链复用，解锁成功后 loadPhotos/loadAlbums 自动重试语义不变）；② 解说兜底源=photoDetail
 * annotations 全文（T-VIS-05：服务端无 description，客户端按批注拼接）；③ 源洁净（回收站照片不进放映源）。
 * captions/slideshow-config 端点=M4+（01-R3a Q7 终签）；本 UI=客户端兜底：相册照片序列+固定间隔自动播放+
 * EXIF/批注信息层+键盘导航。形态（轻量——分册2 view-photos 节无放映页设计）：「管理」页相册行「放映」按钮 →
 * fixed 全视口序列播放。键盘合同（SC-05 步5 客户端子集）：空格=暂停/继续 · ←/→=切图（重置计时）· C=解说开关 · Esc=退出。
 * 放映键盘监听仅放映期注册（capture 阶段 + stopPropagation，与灯箱/模态既有监听零交叠）。
 */
let SS = null;
const SS_INTERVAL_MS = 5000;
function ssBlobSrc(url) {
  return fetch(url, { headers: { "Authorization": "Bearer " + token } })
    .then(r => { if (!r.ok) throw new Error("HTTP " + r.status); return r.blob(); })
    .then(b => URL.createObjectURL(b));
}
async function startAlbumSlideshow(albumId) {
  if (!albumId) return;
  const hit = (window.__ALBUMS || []).find(a => String(a.id) === String(albumId));
  const albumName = hit ? (hit.name || albumId) : String(albumId);
  const r = await readAlbumPhotos(albumId); // 423 → openAlbumPw("unlock") 链复用；返回 null=等解锁
  if (!r) return;
  if (!r.resp.ok) { toast(((r.body && r.body.message) || T("相册加载失败，请重试")) + " (HTTP " + r.resp.status + ")", false); return; }
  const list = (r.body.data || []).filter(x => x && x.id);
  if (!list.length) { toast(T("该相册暂无照片，无法放映"), false); return; }
  openSlideshow(list, albumName);
}
function openSlideshow(list, albumName) {
  closeSlideshow(); // 幂等：防重复打开
  const overlay = document.createElement("div");
  overlay.id = "photoSlideshow";
  overlay.style.cssText = "position:fixed;inset:0;z-index:55;background:#000;display:flex;flex-direction:column;color:#e8e8e8";
  const bar = document.createElement("div");
  bar.style.cssText = "display:flex;align-items:center;gap:8px;padding:10px 14px;background:rgba(0,0,0,.55);flex-wrap:wrap";
  const title = document.createElement("span");
  title.style.cssText = "font-weight:600;max-width:40vw;overflow:hidden;text-overflow:ellipsis;white-space:nowrap";
  title.textContent = T("放映") + " · " + albumName;
  const pos = document.createElement("span");
  pos.style.cssText = "flex:1 1 auto;text-align:center;opacity:.85;min-width:120px";
  bar.appendChild(title); bar.appendChild(pos);
  const stage = document.createElement("div");
  stage.style.cssText = "flex:1 1 auto;min-height:0;display:flex;align-items:center;justify-content:center;position:relative;padding:8px";
  const caption = document.createElement("div");
  caption.style.cssText = "padding:10px 16px;background:rgba(0,0,0,.55);font-size:15px;line-height:1.5;max-height:26vh;overflow:auto;white-space:pre-line";
  const help = document.createElement("div");
  help.style.cssText = "padding:4px 14px 8px;font-size:12px;opacity:.6;text-align:center";
  help.setAttribute("data-i18n", "放映：空格=暂停/继续 · ←/→=切图 · C=解说 · Esc=退出");
  help.textContent = T("放映：空格=暂停/继续 · ←/→=切图 · C=解说 · Esc=退出");
  overlay.appendChild(bar); overlay.appendChild(stage); overlay.appendChild(caption); overlay.appendChild(help);
  document.body.appendChild(overlay);
  SS = { list, idx: 0, timer: null, paused: false, captionsOn: true, overlay, stage, caption, pos, title, pauseBtn: null, reqToken: 0 };
  const mk = (label, fn) => {
    const b = document.createElement("button");
    b.type = "button"; b.className = "btn ghost btn-sm"; b.textContent = label;
    b.onclick = fn;
    bar.appendChild(b);
    return b;
  };
  mk("‹", () => slideshowGo(-1));
  SS.pauseBtn = mk("⏸", () => slideshowTogglePause());
  mk("›", () => slideshowGo(1));
  mk(T("解说"), () => slideshowToggleCaptions());
  mk("✕ " + T("关闭"), () => closeSlideshow());
  SS.onKey = (ev) => slideshowKey(ev);
  document.addEventListener("keydown", SS.onKey, true);
  slideshowRender();
  slideshowPlay();
}
function slideshowKey(ev) {
  if (!SS) return;
  const k = ev.key;
  if (k === "Escape") { ev.preventDefault(); ev.stopPropagation(); closeSlideshow(); }
  else if (k === "ArrowLeft") { ev.preventDefault(); ev.stopPropagation(); slideshowGo(-1); }
  else if (k === "ArrowRight") { ev.preventDefault(); ev.stopPropagation(); slideshowGo(1); }
  else if (k === " ") { ev.preventDefault(); ev.stopPropagation(); slideshowTogglePause(); }
  else if (k === "c" || k === "C") { ev.preventDefault(); ev.stopPropagation(); slideshowToggleCaptions(); }
}
function slideshowPosText() {
  if (!SS) return;
  SS.pos.textContent = T("第 ") + (SS.idx + 1) + " / " + SS.list.length + T(" 张") + (SS.paused ? " · " + T("已暂停") : "");
}
function slideshowRender() {
  if (!SS) return;
  const p = SS.list[SS.idx] || {};
  const token = ++SS.reqToken;
  slideshowPosText();
  SS.stage.innerHTML = "";
  const fmt = HX.photos.photoPreviewFormat(p);
  if (fmt === "jxl") {
    const fb = HX.photos.photoPreviewNode(p, T("JXL 格式：浏览器暂不支持预览，可下载查看"), "modal");
    fb.style.background = "#111"; fb.style.color = "#bbb"; fb.style.borderColor = "#333";
    SS.stage.appendChild(fb);
  } else {
    const img = document.createElement("img");
    img.alt = p.objectKey || "";
    img.style.cssText = "max-width:100%;max-height:100%;object-fit:contain;cursor:pointer";
    const failNode = () => HX.photos.photoPreviewNode(p,
      (fmt === "heic" || fmt === "heif") ? T("HEIC 格式：浏览器暂不支持内联预览，可下载查看") : T("预览加载失败"), "modal");
    img.onerror = () => { if (SS && SS.reqToken === token && img.parentNode) img.replaceWith(failNode()); };
    SS.stage.appendChild(img);
    ssBlobSrc("/api/vision/photo/" + p.id + "/original")
      .catch(() => ssBlobSrc("/api/vision/photo/" + p.id + "/thumb"))
      .then(u => { if (SS && SS.reqToken === token) img.src = u; })
      .catch(() => { if (SS && SS.reqToken === token && img.parentNode) img.replaceWith(failNode()); });
  }
  /* 解说/EXIF 信息层：兜底源=photoDetail annotations 全文（T-VIS-05）+ photo 元数据（takenAt/format/宽高）。 */
  SS.caption.textContent = T("加载中…");
  api("/api/vision/photo/" + p.id).then(({ resp, body }) => {
    if (!SS || SS.reqToken !== token) return;
    const d = (resp.ok && body && body.data) || {};
    const ph = d.photo || {};
    const annos = toArr(d.annotations).map(a => (a && a.body) || "").filter(Boolean);
    const metaBits = [];
    if (ph.takenAt) metaBits.push(T("拍摄于 ") + String(ph.takenAt).replace("T", " ").slice(0, 16));
    if (ph.format) metaBits.push(String(ph.format).toUpperCase());
    if (ph.width && ph.height) metaBits.push(ph.width + "×" + ph.height);
    const lines = metaBits.slice();
    if (annos.length) lines.push(annos.join("\n"));
    SS.caption.textContent = lines.length ? lines.join("\n") : T("暂无批注");
  }).catch(() => { if (SS && SS.reqToken === token) SS.caption.textContent = "-"; });
}
function slideshowPlay() {
  if (!SS) return;
  if (SS.timer) { clearInterval(SS.timer); SS.timer = null; }
  if (!SS.paused) SS.timer = setInterval(() => slideshowGo(1), SS_INTERVAL_MS);
}
function slideshowGo(delta) {
  if (!SS || SS.list.length < 1) return;
  SS.idx = (SS.idx + delta + SS.list.length) % SS.list.length;
  slideshowPlay(); // 切图重置计时（SC-05 口径）
  slideshowRender();
}
function slideshowTogglePause() {
  if (!SS) return;
  SS.paused = !SS.paused;
  if (SS.pauseBtn) SS.pauseBtn.textContent = SS.paused ? "▶" : "⏸";
  slideshowPlay();
  slideshowPosText(); // 暂停/继续只更新位置行，不重拉当前图（防闪）
}
function slideshowToggleCaptions() {
  if (!SS) return;
  SS.captionsOn = !SS.captionsOn;
  SS.caption.style.display = SS.captionsOn ? "" : "none";
}
function closeSlideshow() {
  if (!SS) return;
  if (SS.timer) clearInterval(SS.timer);
  if (SS.onKey) document.removeEventListener("keydown", SS.onKey, true);
  if (SS.overlay && SS.overlay.parentNode) SS.overlay.remove();
  SS = null;
}

/* fe-batches：回收站面板/子导航按钮 DOM ready 生成（同 bindAlbumPwModal 的 ready() 模式）。 */
(function bindTrashView() {
  function ready(fn) {
    if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", fn);
    else fn();
  }
  ready(function () { ensureTrashView(); });
})();
/* 语言切换：当前停在回收站子视图时重渲染（行文本渲染期 T() 求值）；放映 overlay 不随语言切换重渲（边缘场景，披露）。 */
document.addEventListener("hermitix:langchange", function () {
  try { if (typeof SUBNAV !== "undefined" && SUBNAV.photos && SUBNAV.photos.current() === "trash") loadTrash(); } catch (e) {}
});

  HX.photos = Object.assign(HX.photos || {}, {
    loadAlbums, loadAlbumTokens, saveAlbumTokens, albumToken,
    openAlbumPw, closeAlbumPw, submitAlbumPw, albumPhotosApi,
    readAlbumPhotos, viewAlbum, renameAlbumUi, deleteAlbumUi,
    createAlbum, loadAlbumStorageOptions, addToAlbum, pickAlbumDialog,
    /* fe-batches photos-trash-slideshow：回收站（VIS-35）与放映（VIS-16）导出 */
    loadTrash, trashRestore, trashPurge, trashEmpty, startAlbumSlideshow, closeSlideshow,
  });
})();
