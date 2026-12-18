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
 *   2026-12-18 第295轮·相册密码模态竞态修复批：相册密码面（openAlbumPw/closeAlbumPw/submitAlbumPw/albumPhotosApi/
 *   readAlbumPhotos/令牌状态与 423 链）拆块至 js/domain-photos-album-pw.js（783/800 余量不足＋竞态修复增量；
 *   拆块先例=第290轮 photo-sidebar-tree.js；注册归属不变 HX.photos，别名表零改动）——本文件保留相册 CRUD/管理枢纽/回收站/放映。
 *   2026-12-18 第296轮·trash-dto-name 配方落地批：回收站行主标签=照片名称（it.name，回落 "-"）+相册/分类挂链徽章
 *   （;; 聚合列首值/title 全量）；FORMAT·SIZE·taken 降为副信息（renderTrashRows；名称即数据·零新 i18n 键）。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
*/
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

let ALBUMS_CACHE = [];
async function loadAlbums() {
  const { resp, body } = await api("/api/vision/albums");
  /* 第292轮：管理页改表格（tbody=albumManageBody；容器内静态表——不再整体 innerHTML 清空容器）；
   * 错误态=跨列错误行（EmptyState div 不适用 tbody 语义）。 */
  if (!resp.ok) {
    failMsg($("photoMsg"), "相册加载失败 (HTTP " + resp.status + ")", loadAlbums);
    renderAlbumTableFallback(T("相册加载失败，请重试"));
    return;
  }
  ALBUMS_CACHE = body.data || [];
  window.__ALBUMS = ALBUMS_CACHE;
  HX.photos.renderAlbumSidebar(ALBUMS_CACHE); /* 第290轮：树渲染函数已移 js/photo-sidebar-tree.js（HX.photos 注册归属不变）——命名空间调用（第282轮纪律） */
  const sel = $("albumFilter");
  const keep = sel.value;
  sel.innerHTML = '<option value="">' + T("全部相册") + '</option>';
  ALBUMS_CACHE.forEach(a => {
    const o = document.createElement("option"); o.value = a.id; o.textContent = a.name; sel.appendChild(o);
  });
  sel.value = keep;
  /* 第292轮（用户裁决「重构为存储绑定+相册运维枢纽」）：管理页=绑定表（相册名|绑定|照片数|创建时间|运维）。
   * 每相册照片数预取（顺序 await，语义同原 renderManageRows 批）；🔒 徽标移相册名单元格（行内保留）。 */
  const rowsData = [];
  for (const a of ALBUMS_CACHE) {
    let count = 0;
    try { const r2 = await albumPhotosApi(a.id); if (r2.resp.ok) count = Array.isArray(r2.body.data) ? r2.body.data.length : 0; } catch (e) {}
    rowsData.push({ album: a, count: count });
  }
  await renderAlbumManageTable(rowsData);
}

/* ===== 第292轮：相册管理枢纽——绑定列/内联改绑（用户裁决「重构为存储绑定+相册运维枢纽」）=====
 * 绑定契约：album.storageProfileId → 解析 profile → 类型徽标（本地/对象）+ local:/path 或 对象:bucket+prefix；无绑定=「默认继承」。
 * 回落（后端未部署期，storage-local-be 并行开发）：profile.type 缺失按 S3 展示·不报错；localPath/local_path/storageType 别名兼容
 *（与 sidebar-create.js 第291轮 scProfileLabel 同口径）。
 * 改绑：PUT /api/vision/albums/{id} {name, storageProfileId, storagePrefix}——当前部署后端 PUT 仅消费 name
 *（live 探针实证：storageProfileId 回读 null；缺口已扩范围 storage-local-be）→ 响应回读不一致=未生效 → toast 披露（禁静默）；
 * 后端部署后走生效分支（双态断言口径，主会话批准）。 */
let ALBUM_STORAGE_PROFILES = null; /* profile 缓存（全量；下拉/改绑只取 enabled）；null=未载入（表格首渲懒加载） */
let ALBUM_PROFILES_OK = false;     /* 上次载入是否成功：false（非管理员/端点失败）→ 已绑相册显示「配置不可读」 */
let ALBUM_REBIND_STATE = null;     /* 内联改绑行单开状态 { albumId, row } */

async function fetchAlbumStorageProfiles() {
  try {
    const res = await api("/api/storage/profiles");
    /* 信封修复（披露，主会话批准顺手做）：原 loadAlbumStorageOptions 读 res.body.profiles——宿主统一信封实际在
     * res.body.data.profiles（相册存储下拉从未被填充=「交付却坏」实例）。顶层形态兼容保留。 */
    const raw = (res.body && res.body.data && res.body.data.profiles) || (res.body && res.body.profiles) || [];
    ALBUM_STORAGE_PROFILES = Array.isArray(raw) ? raw : [];
    ALBUM_PROFILES_OK = true;
  } catch (e) { ALBUM_STORAGE_PROFILES = []; ALBUM_PROFILES_OK = false; }
  return ALBUM_STORAGE_PROFILES;
}

function storageTypeOf(p) {
  const t = String((p && (p.type != null ? p.type : p.storageType)) || "S3").toUpperCase();
  return t === "LOCAL" ? "LOCAL" : "S3";
}
function storagePathOf(p) { return String((p && (p.localPath != null ? p.localPath : p.local_path)) || ""); }

/* 纯文本口径（render-harness 探针面）：无绑定 → ""；绑定但 profile 不可解析 → null；否则「本地:<path>」/「对象:<bucket>[/prefix]」。 */
function albumBindingText(album, profiles) {
  const pid = album && album.storageProfileId;
  if (!pid) return "";
  const p = (profiles || []).find(x => String(x.id) === String(pid));
  if (!p) return null;
  if (storageTypeOf(p) === "LOCAL") return "本地:" + (storagePathOf(p) || "-");
  return "对象:" + ((p.bucket || "-") + (album.storagePrefix ? "/" + album.storagePrefix.replace(/^\/+/, "") : ""));
}
function fmtAlbumDate(s) { return s ? String(s).replace("T", " ").slice(0, 16) : "-"; }

function renderAlbumTableFallback(text) {
  const body = $("albumManageBody");
  if (!body) return;
  body.innerHTML = "";
  const tr = document.createElement("tr");
  const td = document.createElement("td");
  td.colSpan = 5; td.textContent = text;
  tr.appendChild(td); body.appendChild(tr);
}

async function renderAlbumManageTable(rows) {
  const body = $("albumManageBody");
  if (!body) return;
  if (ALBUM_STORAGE_PROFILES === null) await fetchAlbumStorageProfiles();
  ALBUM_REBIND_STATE = null; /* 表重渲 → 旧内联改绑行失效 */
  body.innerHTML = "";
  if (!(rows || []).length) { renderAlbumTableFallback(T("暂无相册，先创建一个")); return; }
  rows.forEach(r => {
    const a = r.album || {};
    const tr = document.createElement("tr");
    const td = (content) => { const c = document.createElement("td"); if (content != null) c.textContent = content; tr.appendChild(c); return c; };
    /* 相册名：名称 + 🔒（第238轮加锁徽标，自 extras 迁入） */
    const nameTd = td("");
    const nm = document.createElement("span");
    nm.textContent = a.name || "-";
    nameTd.appendChild(nm);
    if (a.passwordEnabled) {
      const lock = document.createElement("span");
      lock.className = "cat-cnt"; lock.title = T("已设置口令"); lock.textContent = " \ud83d\udd12";
      nameTd.appendChild(lock);
    }
    /* 绑定列：类型徽标 + 路径文本；无绑定=默认继承；已绑但 profile 不可解析=配置不可读 */
    const bindTd = td("");
    const pid = a.storageProfileId;
    if (!pid) {
      const s = document.createElement("span"); s.className = "cat-cnt"; s.textContent = T("默认继承");
      bindTd.appendChild(s);
    } else {
      const p = (ALBUM_STORAGE_PROFILES || []).find(x => x && String(x.id) === String(pid));
      if (!p) {
        const s = document.createElement("span"); s.className = "cat-cnt"; s.textContent = T("配置不可读");
        bindTd.appendChild(s);
      } else {
        const local = storageTypeOf(p) === "LOCAL";
        const badge = document.createElement("span");
        badge.className = "badge"; badge.textContent = T(local ? "本地" : "对象");
        bindTd.appendChild(badge);
        const path = document.createElement("span");
        path.className = "cat-cnt";
        path.textContent = local ? (":" + (storagePathOf(p) || "-")) : (":" + ((p.bucket || "-") + (a.storagePrefix ? "/" + a.storagePrefix.replace(/^\/+/, "") : "")));
        bindTd.appendChild(path);
      }
    }
    td(r.count);
    td(fmtAlbumDate(a.createdAt));
    /* 运维列：查看/改名/改绑/放映/密码/删除（第238轮密码三态 + 第292轮改绑；删除恒末位） */
    const opTd = document.createElement("td");
    const ops = [
      mkGhostSm(T("查看"), () => viewAlbum(a.id)),
      mkGhostSm(T("改名"), () => renameAlbumUi(a.id, a.name)),
      mkGhostSm(T("改绑"), () => toggleAlbumRebind(tr, a)),
      mkGhostSm(T("放映"), () => startAlbumSlideshow(a.id)),
      mkGhostSm(a.passwordEnabled ? T("改密") : T("设密"), () => openAlbumPw("set", a.id, a.name))
    ];
    if (a.passwordEnabled) ops.push(mkGhostSm(T("取消密码"), () => openAlbumPw("clear", a.id, a.name)));
    ops.push(mkGhostSm(T("删除"), () => deleteAlbumUi(a.id, a.name)));
    ops.forEach(b => { b.style.marginRight = "4px"; opTd.appendChild(b); });
    tr.appendChild(opTd);
    body.appendChild(tr);
  });
}

/* 内联改绑行构造（行内 select 选 profile + prefix input → 保存/取消）；单开（toggleAlbumRebind 管理）。 */
function buildAlbumRebindRow(album) {
  const tr = document.createElement("tr");
  tr.className = "album-rebind-row";
  const td = document.createElement("td");
  td.colSpan = 5;
  const sel = document.createElement("select");
  const opt0 = document.createElement("option");
  opt0.value = ""; opt0.textContent = T("默认存储（继承全局/域配置）");
  sel.appendChild(opt0);
  (ALBUM_STORAGE_PROFILES || []).forEach(p => {
    if (!p || !p.enabled) return; /* 仅 enabled 项可选（第233轮同口径） */
    const o = document.createElement("option");
    o.value = String(p.id);
    const scope = (HX.settings && typeof HX.settings.spScopeLabel === "function") ? HX.settings.spScopeLabel(p.scope) : (p.scope || "");
    o.textContent = (p.name || "-") + "（" + scope + " · " + (storageTypeOf(p) === "LOCAL" ? "本地:" + (storagePathOf(p) || "-") : (p.bucket || "-")) + "）";
    sel.appendChild(o);
  });
  sel.value = album.storageProfileId != null ? String(album.storageProfileId) : "";
  sel.setAttribute("aria-label", T("相册使用的对象存储"));
  const pf = document.createElement("input");
  pf.type = "text";
  pf.value = album.storagePrefix || "";
  pf.placeholder = T("存储路径（可选，默认 album/相册ID/）");
  pf.setAttribute("aria-label", T("存储路径前缀"));
  const save = mkGhostSm(T("保存"), () => saveAlbumRebind(album, sel.value, pf.value));
  const cancel = mkGhostSm(T("取消"), () => {
    if (tr.parentNode) tr.parentNode.removeChild(tr);
    if (ALBUM_REBIND_STATE && ALBUM_REBIND_STATE.row === tr) ALBUM_REBIND_STATE = null;
  });
  td.appendChild(sel); td.appendChild(pf); td.appendChild(save); td.appendChild(cancel);
  tr.appendChild(td);
  return { row: tr, sel: sel, prefix: pf, save: save };
}
function toggleAlbumRebind(tr, album) {
  const st = ALBUM_REBIND_STATE;
  if (st && String(st.albumId) === String(album.id) && st.row.parentNode) { st.row.parentNode.removeChild(st.row); ALBUM_REBIND_STATE = null; return; }
  if (st && st.row.parentNode) st.row.parentNode.removeChild(st.row);
  ALBUM_REBIND_STATE = null;
  const built = buildAlbumRebindRow(album);
  const tbody = tr.parentNode;
  if (tbody && typeof tbody.insertBefore === "function") tbody.insertBefore(built.row, tr.nextSibling || null);
  else if (tbody) tbody.appendChild(built.row);
  ALBUM_REBIND_STATE = { albumId: album.id, row: built.row };
}
async function saveAlbumRebind(album, profileId, prefix) {
  const reqSp = profileId || null;
  const reqPf = String(prefix || "").trim() || null;
  let res;
  try {
    res = await api("/api/vision/albums/" + encodeURIComponent(album.id), { method: "PUT", body: JSON.stringify({ name: album.name || "", storageProfileId: reqSp, storagePrefix: reqPf }) });
  } catch (e) { toast(T("改绑失败") + "：" + ((e && e.message) || e), false); return; }
  if (!res.resp.ok) { toast(((res.body && res.body.message) || T("改绑失败")) + " (HTTP " + res.resp.status + ")", false); return; }
  /* 服务端真值校验：旧后端 PUT 仅消费 name → 回读不一致=未生效 → 披露（禁静默）；生效后 loadAlbums 绑定列即时更新。 */
  const updated = (res.body && res.body.data) || {};
  const applied = String(updated.storageProfileId || "") === String(reqSp || "") && String(updated.storagePrefix || "") === String(reqPf || "");
  if (applied) { toast(T("已改绑")); loadAlbums(); }
  else { toast(T("改绑未生效（服务端未更新存储绑定）"), false); loadAlbums(); }
}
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
  /* 第292轮（主会话警示·storage-local-be 披露6）：PUT /api/vision/albums/{id}=全量替换语义（缺失/null 字段=清除）——
   * 改名必须随 name 同送当前绑定（storageProfileId/storagePrefix 自 ALBUMS_CACHE 回读），否则改名即清绑定；
   * 当前部署后端仅消费 name（多余字段忽略），行为零变化。改绑同口径=一次 PUT 送 name+新绑定全量（saveAlbumRebind）。 */
  const hit = (window.__ALBUMS || []).find(a => String(a.id) === String(id)) || {};
  const { resp, body } = await api("/api/vision/albums/" + encodeURIComponent(id), { method: "PUT", body: JSON.stringify({ name: t, storageProfileId: hit.storageProfileId != null ? hit.storageProfileId : null, storagePrefix: hit.storagePrefix != null ? hit.storagePrefix : null }) });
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
 * 侧栏内联相册名输入（js/sidebar-create.js openAlbumEditor）依此决定「成功关输入框 / 失败留输入框」。
 * 第292轮：可选显式名参 nameArg（管理页创建表单移出 → 侧栏编辑器可直传）；缺省回落 #albumName 读取
 *（隐藏桥接容器 #albumCreateBridge，sidebar-create 第291轮桥接口径不变）。 */
async function createAlbum(nameArg) {
  const nameEl = $("albumName");
  const name = String(nameArg != null ? nameArg : (nameEl ? nameEl.value : "")).trim();
  if (!name) return false;
  const spEl = $("albumStorage"), pfEl = $("albumPrefix");
  const body = { name };
  if (spEl && spEl.value) body.storageProfileId = spEl.value;
  if (pfEl && pfEl.value.trim()) body.storagePrefix = pfEl.value.trim();
  const { resp } = await api("/api/vision/albums", { method: "POST", body: JSON.stringify(body) });
  if (resp.ok) { if (nameEl) nameEl.value = ""; if (pfEl) pfEl.value = ""; toast(T("相册已创建：") + name); loadAlbums(); return true; }
  else { toast(T("创建相册失败"), false); return false; }
}
/* 第292轮：缓存与下拉填充一体（fetchAlbumStorageProfiles 信封修复——原 res.body.profiles 读取层级错误，
 * 下拉从未被填充=「交付却坏」实例；主会话批准顺手做+披露）。选项标签类型感知（本地:/path 或 bucket），
 * 与绑定列同口径；桥接 select #albumStorage 继续填充（sidebar-create 第291轮桥接依赖）。 */
async function loadAlbumStorageOptions() {
  const list = await fetchAlbumStorageProfiles();
  const sel = $("albumStorage");
  if (!sel) return;
  const keep = sel.value;
  sel.innerHTML = '<option value="">' + T("默认存储（继承全局/域配置）") + '</option>';
  for (const p of list) {
    if (!p || !p.enabled) continue;
    const o = document.createElement("option");
    o.value = p.id;
    o.textContent = (p.name || "-") + "（" + (p.scope === "global" ? T("全局") : (p.scope || "").replace("domain:", "") + T("域")) + " · " + (storageTypeOf(p) === "LOCAL" ? "本地:" + (storagePathOf(p) || "-") : (p.bucket || "")) + "）";
    sel.appendChild(o);
  }
  if (keep) sel.value = keep;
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
 * fileSize/takenAt/deletedAt/purgeAfter/daysLeft/galleryId/albumName/categoryName 等；daysLeft 向上取整、0=已到期。
 * 第296轮·trash-dto-name（配方③字段清单）：name=object_key 推导原文件名（VisionTrashService.nameOf，可 null）；
 * albumName/categoryName=;; 分隔聚合列（null=无链接，仅 listTrashed 填充；toItem 实读）——renderTrashRows 主标签
 * 与挂链徽章消费此三面。POST /api/vision/trash/restore {photoIds:[...]}（单张/批量，部分成功语义 restored/unknown）；
 * DELETE /api/vision/trash/{photoId} → 204；DELETE /api/vision/trash → {purgedCount,photoIds}。
 * 到期清理=服务端读路径惰性任务（30 天，UI 只展示倒计时）。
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
    /* 第283轮（R4 裁决=删）：保留期解释行删除。 */
    head.appendChild(h1);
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
    /* 第296轮·trash-dto-name 配方①：主标签=照片名称（it.name，后端 nameOf 从 object_key 推导；缺失回落 "-"）；
     * FORMAT·SIZE·taken 降为副信息（msg 小字；无副信息时纯名称字符串）。 */
    label: (it) => {
      const nm = String((it && it.name) || "-");
      const fmt = String((it && it.format) || "").toUpperCase();
      const size = trashSizeText(it && it.fileSize);
      const taken = it && it.takenAt ? String(it.takenAt).replace("T", " ").slice(0, 16) : "";
      const sub = [fmt, size, taken].filter(Boolean).join(" · ");
      if (!sub) return nm;
      const wrap = document.createElement("span");
      const main = document.createElement("span");
      main.textContent = nm;
      const sec = document.createElement("span");
      sec.className = "msg";
      sec.textContent = " · " + sub;
      wrap.appendChild(main);
      wrap.appendChild(sec);
      return wrap;
    },
    /* 第296轮·trash-dto-name 配方②：albumName/categoryName 挂链徽章——;; 聚合列展示首值、title 全量、
     * null=无链不渲染（名称即数据·零新 i18n 键）；daysLeft 倒计时徽章保持原位（队尾）。 */
    extras: (it) => {
      const out = [];
      const mkLinkBadge = (raw) => {
        const vals = String(raw == null ? "" : raw).split(";;").map(s => s.trim()).filter(Boolean);
        if (!vals.length) return null;
        const b = document.createElement("span");
        b.className = "cat-cnt";
        b.textContent = vals[0];
        b.title = String(raw);
        return b;
      };
      const ab = mkLinkBadge(it && it.albumName);
      if (ab) out.push(ab);
      const cb = mkLinkBadge(it && it.categoryName);
      if (cb) out.push(cb);
      const badge = document.createElement("span");
      badge.className = "cat-cnt";
      const dl = Number(it && it.daysLeft);
      badge.textContent = (it && it.daysLeft != null && dl > 0) ? (T("剩余 ") + dl + T(" 天")) : T("已到期");
      badge.title = T("到期后自动彻底删除");
      out.push(badge);
      return out;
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
  /* 第283轮（R4 裁决=删）：放映键盘图例删除——空格/←→/C/Esc 键盘功能保留（slideshowKey），仅删图例文字。 */
  overlay.appendChild(bar); overlay.appendChild(stage); overlay.appendChild(caption);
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
    loadAlbums, viewAlbum, renameAlbumUi, deleteAlbumUi, createAlbum,
    loadAlbumStorageOptions, addToAlbum, pickAlbumDialog,
    /* 第295轮拆块：相册密码面（loadAlbumTokens/saveAlbumTokens/albumToken/openAlbumPw/closeAlbumPw/
     * submitAlbumPw/albumPhotosApi/readAlbumPhotos）移 js/domain-photos-album-pw.js——
     * HX.photos 同名注册，app.js 别名表零改动。 */
    /* fe-batches photos-trash-slideshow：回收站（VIS-35）与放映（VIS-16）导出 */
    loadTrash, trashRestore, trashPurge, trashEmpty, startAlbumSlideshow, closeSlideshow,
    /* 第292轮：相册管理枢纽——纯文本口径+内联改绑行构造导出（render-harness 探针面） */
    storageTypeOf, albumBindingText, fmtAlbumDate, buildAlbumRebindRow, fetchAlbumStorageProfiles,
  });
})();
