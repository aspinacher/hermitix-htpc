/* ===== js/domain-photos-albums.js — 图片域·相册（相册 CRUD/口令解锁/令牌/存储选项）
 * 2026-12-16 批1：自 app.js（4693 行）拆分——机械移动 + 指定修复（主册 §3/§6；归属见批1 manifest）。
 * 2026-12-16 批2：#albumPwModal 并入统一 #modal 体系（分册1 §4）——openAlbumPw/closeAlbumPw/submitAlbumPw 语义、
 * X-Space-Unlock 令牌、hermitix_album_tokens 存储、8h 有效期提示文案逐字保持；423 重试链（loadPhotos 预检 +
 * 解锁成功 loadPhotos/loadAlbums 自动重试 + readAlbumPhotos 423→解锁）环节不变。原生 prompt/confirm×3→Dialog。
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
async function createAlbum() {
  const name = $("albumName").value;
  if (!name) return;
  const spEl = $("albumStorage"), pfEl = $("albumPrefix");
  const body = { name };
  if (spEl && spEl.value) body.storageProfileId = spEl.value;
  if (pfEl && pfEl.value.trim()) body.storagePrefix = pfEl.value.trim();
  const { resp } = await api("/api/vision/albums", { method: "POST", body: JSON.stringify(body) });
  if (resp.ok) { $("albumName").value = ""; if (pfEl) pfEl.value = ""; toast(T("相册已创建：") + name); loadAlbums(); }
  else toast(T("创建相册失败"), false);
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
async function addToAlbum(photoId) {
  const name = await Dialog.prompt({ title: T("加入相册（输入相册名）："), value: "" });
  if (name == null) return;
  const trimmed = name.trim();
  if (!trimmed) { toast(T("相册名不能为空"), false); return; }
  const hit = ALBUMS_CACHE.find(a => (a.name || "").trim() === trimmed);
  if (!hit) { $("photoMsg").textContent = T("没有叫「") + trimmed + T("」的相册（可在「管理」页创建）"); toast(T("相册不存在"), false); return; }
  const { resp } = await api("/api/vision/albums/" + hit.id + "/photos", { method: "POST", body: JSON.stringify({ photoId }) });
  if (resp.ok) { $("photoMsg").textContent = T("已加入相册「") + hit.name + "」"; toast(T("已加入相册「") + hit.name + "」"); }
  else { $("photoMsg").textContent = T("加入失败 (HTTP ") + resp.status + ")"; toast(T("加入相册失败"), false); }
}

  HX.photos = Object.assign(HX.photos || {}, {
    loadAlbums, loadAlbumTokens, saveAlbumTokens, albumToken,
    openAlbumPw, closeAlbumPw, submitAlbumPw, albumPhotosApi,
    readAlbumPhotos, viewAlbum, renameAlbumUi, deleteAlbumUi,
    createAlbum, loadAlbumStorageOptions, addToAlbum,
  });
})();
