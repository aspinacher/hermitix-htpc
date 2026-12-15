/* ===== 第242轮：i18n 助手（依赖 i18n.js 先加载）===== */
function T(k) { return (window.I18N && window.I18N.t) ? window.I18N.t(k) : k; }
function mediaTypeLabel(t) { return t === "tv" ? T("media.type.tv") : T("media.type.movie"); }
function pluginStateLabel(st) { return st === "STARTED" ? T("state.started") : (st || "-"); }
/* 语言切换后重绘依赖本地化的视图（设置页/媒体库树/相册栏） */
document.addEventListener("hermitix:langchange", function () {
  // 第243轮：切换语言后按当前 hash 重渲对应视图（含首页磁贴/统计/各域列表），
  // 否则 DOMAIN_STATS 等在加载期求值的标签会停留在旧语言。
  var view = (location.hash || "#home").replace("#", "") || "home";
  var R = {
    home: function () { try { if (typeof refresh === "function") refresh(); } catch (e) {} },
    photos: function () { try { if (typeof loadPhotos === "function") loadPhotos(); } catch (e) {} },
    music: function () { try { if (typeof loadMusic === "function") loadMusic(); } catch (e) {} },
    books: function () { try { if (typeof loadShelf === "function") loadShelf(); } catch (e) {} },
    docs: function () { try { if (typeof loadDocs === "function") loadDocs(); } catch (e) {} },
    learn: function () { try { if (typeof loadLearn === "function") loadLearn(); } catch (e) {} },
    games: function () { try { if (typeof loadGames === "function") loadGames(); } catch (e) {} },
    video: function () { try { if (typeof videoLibs === "function") videoLibs(); if (typeof loadVideoItems === "function") loadVideoItems(); } catch (e) {} },
    audit: function () { try { if (typeof loadAudit === "function") loadAudit(); } catch (e) {} },
    settings: function () { try { if (typeof renderSettings === "function") renderSettings(); } catch (e) {} }
  };
  try { (R[view] || R.home)(); } catch (e) {}
  try { if (typeof loadAlbums === "function") loadAlbums(); } catch (e) {}
});

const $ = id => document.getElementById(id);
let token = localStorage.getItem("hermitix_token") || localStorage.getItem("hermitix.token") || "";

/* ===== 框架：视图路由（FP-C104 hash 路由，路由表与既有契约一致）===== */
const VIEWS = ["login", "home", "video", "audit", "music", "photos", "books", "reader", "learn", "docs", "settings", "about", "games"];
function show(view) {
  for (const v of VIEWS) {
    const el = $("view-" + v);
    if (el) el.classList.toggle("hide", v !== view);
  }
  const cur = $("domainCurrent");
  const vlabel = (view === "transcode" || view === "history") ? "视频" : (DOMAIN_LABEL[view] || view);
  if (cur) cur.textContent = vlabel;
  const logged = !!token;
  syncUserMenu();
  $("userBadge").classList.toggle("hide", !logged);
  if (logged) {
    const u = localStorage.getItem("hermitix_user") || "?";
    const badge = $("userBadge");
    badge.textContent = u.slice(0, 1).toUpperCase();
    badge.title = u;
  }
  document.body.classList.toggle("authed", logged);
}
/* ===== 第 162 轮 IA：单按钮域选择器 + 用户头像菜单 ===== */
const DOMAIN_LABEL = {
  photos: "图片", music: "音乐", games: "游戏", books: "书籍", video: "视频",
  learn: "学习", docs: "文档"
};
const VIDEO_SUBS = { items: "媒体库", transcode: "转码", history: "播放历史" };
function markVideoSub(sub) {
  document.querySelectorAll("#videoSubnav button").forEach(b =>
    b.classList.toggle("active", b.getAttribute("data-view") === sub));
  [["videoItems", "items"], ["videoManage", "manage"], ["videoTranscode", "transcode"], ["videoHistory", "history"]]
    .forEach(([id, key]) => { const el = $(id); if (el) el.classList.toggle("hide", key !== sub); });
  if (sub === "manage") { fillStorageSelect("libStorage"); videoLibs(); }
}
function renderDomainMenu() {
  const box = $("domainMenu");
  if (!box) return;
  box.innerHTML = "";
  Object.keys(DOMAIN_LABEL).forEach(v => {
    const b = document.createElement("button");
    b.type = "button";
    b.setAttribute("data-act", "domain-pick");
    b.setAttribute("data-view", v);
    b.textContent = DOMAIN_LABEL[v];
    box.appendChild(b);
  });
}
function closePickers(except) {
  ["domainMenu", "userMenu"].forEach(id => {
    if (id === except) return;
    const el = $(id);
    if (el) el.classList.add("hide");
  });
  ["domainBtn", "userBtn"].forEach(id => {
    const el = $(id);
    if (el) el.setAttribute("aria-expanded", "false");
  });
}
function syncUserMenu() {
  const logged = !!token;
  const u = localStorage.getItem("hermitix_user") || "";
  const name = $("userMenuName");
  if (name) name.textContent = logged ? (T("已登录：") + u) : T("未登录");
  const li = $("userLoginItem"), lo = $("userLogoutItem");
  if (li) li.classList.toggle("hide", logged);
  if (lo) lo.classList.toggle("hide", !logged);
  const badge = $("userBadge"), guest = $("userGuest");
  if (badge) { badge.classList.toggle("hide", !logged); if (logged) badge.textContent = (u || "?").slice(0, 1).toUpperCase(); }
  if (guest) guest.classList.toggle("hide", logged);

}
let SP_EDIT_ID = null;

async function loadStorageProfiles() {
  const tb = document.querySelector("#storageTable tbody"); const empty = $("storageEmpty");
  const msg = $("spMsg"); if (msg) msg.textContent = "";
  if (!tb) return;
  tb.innerHTML = "";
  let res;
  try { res = await api("/api/storage/profiles"); }
  catch (e) {
    const tr = document.createElement("tr"); const td = document.createElement("td");
    td.colSpan = 7; td.textContent = T("需要管理员权限或暂不可用：") + (e.message || ""); td.style.color = "var(--color-anno)";
    tr.appendChild(td); tb.appendChild(tr); return;
  }
  const list = (res.body && res.body.profiles) || [];
  if (empty) empty.classList.toggle("hide", list.length > 0);
  for (const p of list) {
    const tr = document.createElement("tr");
    const c = (t) => { const td = document.createElement("td"); td.textContent = t; tr.appendChild(td); return td; };
    c(p.name || "-");
    c(p.scope === "global" ? "全局" : (p.scope || "").replace("domain:", "") + " 域");
    c(p.publicEndpoint || p.endpoint || "-");
    c(p.bucket || "-");
    const cred = document.createElement("td");
    cred.textContent = (p.accessKey === "***" || p.secretKey === "***") ? T("已设置（不可读）") : T("未设置");
    cred.style.color = "var(--color-ink3)";
    tr.appendChild(cred);
    const st = document.createElement("td");
    const b = document.createElement("span");
    b.className = "badge " + (p.enabled ? "ok" : "bad");
    b.textContent = p.enabled ? T("启用") : T("停用");
    st.appendChild(b); tr.appendChild(st);
    const ops = document.createElement("td"); ops.style.whiteSpace = "nowrap";
    const mk = (label, act, id) => { const btn = document.createElement("button"); btn.type = "button"; btn.className = "btn ghost btn-sm"; btn.textContent = label; btn.dataset.act = act; btn.dataset.id = id; btn.style.marginRight = "4px"; ops.appendChild(btn); };
    mk("编辑", "sp-edit", p.id); mk("测试", "sp-test", p.id); mk("删除", "sp-delete", p.id);
    tr.appendChild(ops);
    tb.appendChild(tr);
  }
}

function storageFormValues() {
  return {
    name: ($("spName") || {}).value || "",
    scope: ($("spScope") || {}).value || "global",
    endpoint: ($("spEndpoint") || {}).value || "",
    publicEndpoint: ($("spPublic") || {}).value || "",
    bucket: ($("spBucket") || {}).value || "",
    region: ($("spRegion") || {}).value || "",
    accessKey: ($("spAccess") || {}).value || "",
    secretKey: ($("spSecret") || {}).value || "",
    pathStyle: true,
    enabled: true
  };
}

function storageFormReset() { SP_EDIT_ID = null; ["spName","spEndpoint","spPublic","spBucket","spRegion","spAccess","spSecret"].forEach(k => { const el = $(k); if (el) el.value = ""; }); }

async function saveStorageProfile(id) {
  const msg = $("spMsg");
  const v = storageFormValues();
  if (!v.name || !v.endpoint || !v.bucket) { if (msg) msg.textContent = T("名称/端点/存储桶必填"); return; }
  if (msg) msg.textContent = "";
  const method = id ? "PUT" : "POST";
  const path = id ? "/api/storage/profiles/" + id : "/api/storage/profiles";
  try {
    const res = await api(path, { method, body: JSON.stringify(v) });
    if (msg) msg.textContent = (id ? T("已保存修改 ") : T("已新建 ")) + (res.body && res.body.name || "");
    storageFormReset();
    loadStorageProfiles();
  } catch (e) {
    if (msg) msg.textContent = T("保存失败：") + (e.message || "");
  }
}

function editStorageProfile(id) {
  const rows = Array.from(document.querySelectorAll("#storageTable tbody tr"));
  // 数据已在表格中，重新拉一次拿表单所需值
  api("/api/storage/profiles").then((res) => {
    const p = ((res.body && res.body.profiles) || []).find(x => x.id === id);
    if (!p) { const m = $("spMsg"); if (m) m.textContent = T("配置不存在"); return; }
    SP_EDIT_ID = id;
    $("spName").value = p.name || "";
    $("spScope").value = p.scope || "global";
    $("spEndpoint").value = p.endpoint || "";
    $("spPublic").value = (p.publicEndpoint && p.publicEndpoint !== p.endpoint) ? p.publicEndpoint : "";
    $("spBucket").value = p.bucket || "";
    $("spRegion").value = p.region || "";
    $("spAccess").value = "";
    $("spSecret").value = "";
    const m = $("spMsg"); if (m) m.textContent = T("已载入「") + p.name + T("」，密钥留空表示不变；改完点「新建配置」位置的保存按钮即保存修改");
  }).catch(() => { const m = $("spMsg"); if (m) m.textContent = T("加载失败"); });
}

async function deleteStorageProfile(id) {
  const msg = $("spMsg");
  if (!confirm(T("确认删除该存储配置？被空间引用的配置会删除失败。"))) return;
  try {
    await api("/api/storage/profiles/" + id, { method: "DELETE" });
    if (msg) msg.textContent = T("已删除");
    loadStorageProfiles();
  } catch (e) {
    if (msg) msg.textContent = T("删除失败：") + (e.message || "");
  }
}

async function testStorageProfile(id) {
  const msg = $("spMsg");
  if (msg) msg.textContent = T("测试中…");
  try {
    const res = await api("/api/storage/profiles/" + id + "/test", { method: "POST" });
    if (msg) msg.textContent = T("连接成功：") + ((res.body && res.body.result) || "OK");
  } catch (e) {
    if (msg) msg.textContent = T("连接失败：") + (e.message || "");
  }
}

async function loadAdminConfig() {
  const list = $("adminConfigList"); const msg = $("cfgMsg");
  if (!list) return;
  if (msg) msg.textContent = "";
  list.innerHTML = "";
  let res;
  try { res = await api("/api/admin/config"); }
  catch (e) {
    const d = document.createElement("div"); d.textContent = T("需要管理员权限或加载失败：") + (e.message || ""); d.style.color = "var(--color-anno)";
    list.appendChild(d); return;
  }
  const keys = (res.body && res.body.keys) || {};
  const writeOnly = new Set((res.body && res.body.writeOnly) || []);
  const names = Object.keys(keys).sort();
  if (!names.length) { list.textContent = T("(暂无配置键)"); return; }
  for (const k of names) {
    const dt = document.createElement("dt"); dt.textContent = k + (writeOnly.has(k) ? T(" (只写)") : "");
    const dd = document.createElement("dd"); dd.textContent = writeOnly.has(k) ? T("***(不可读)") : String(keys[k]);
    list.appendChild(dt); list.appendChild(dd);
  }
  if (res.body && res.body.note && msg) msg.textContent = res.body.note;
}

async function saveAdminConfig() {
  const kEl = $("cfgKey"), vEl = $("cfgValue"), msg = $("cfgMsg");
  const k = kEl ? kEl.value.trim() : ""; const v = vEl ? vEl.value : "";
  if (!k) { if (msg) msg.textContent = T("请填写配置键"); return; }
  if (msg) msg.textContent = "";
  try {
    const res = await api("/api/admin/config", { method: "PUT", body: JSON.stringify({ values: { [k]: v } }) });
    if (msg) msg.textContent = T("已保存 ") + ((res.body && res.body.count) || 1) + T(" 项(重启失效;密钥不回显)");
    if (vEl) vEl.value = "";
    loadAdminConfig();
  } catch (e) {
    if (msg) msg.textContent = T("保存失败：") + (e.message || "");
  }
}

async function renderSettings() {
  const acc = $("settingsAccount"), ses = $("settingsSession"), srv = $("settingsServer");
  if (!acc || !ses || !srv) return;
  const u = localStorage.getItem("hermitix_user") || "(未知)";
  const tok = localStorage.getItem("hermitix_token") ? T("settings.tokenPresent") : T("settings.tokenMissing");
  const ref = localStorage.getItem("hermitix_refresh") ? T("settings.tokenPresent") : T("settings.tokenMissing");
  acc.innerHTML = "";
  ses.innerHTML = "";   // 第242轮修正：原代码只清 acc，导致每次渲染向 settingsSession/settingsServer 追加剧行（语言切换/重复打开设置页时中英行叠加）
  srv.innerHTML = "";
  kvRow(acc, T("用户名"), u);
  kvRow(ses, T("settings.accessToken"), tok);
  kvRow(ses, T("settings.refreshToken"), ref);
  try {
    // 第250轮·审计发现「插件数=0」：/health 的响应是 {code,data,traceId} 信封，
    // 原代码直接读 body.status/body.plugins 全落在信封层 → 整体状态/就绪/插件数/已启动全显示 "-"/0。
    // 这里统一解包（同时兼容裸对象，防止其他插件端点不带信封）。
    const { body } = await api("/health");
    const hd = (body && body.data) ? body.data : (body || {});
    kvRow(srv, T("health.status"), hd.status || "-");
    try {
      const st = await api("/api/health");
      const sd = (st.body && st.body.data) ? st.body.data : (st.body || {});
      kvRow(srv, T("对象存储端点"), sd && sd.storage ? sd.storage : T("不可用"));
    } catch (e) {
      kvRow(srv, T("对象存储端点"), T("不可用"));
    }
    kvRow(srv, T("health.readiness"), hd.readiness || "-");
    const plugins = hd.plugins || [];
    kvRow(srv, T("插件数"), String(plugins.length));
    kvRow(srv, T("settings.pluginStarted"), String(plugins.filter(p => p.state === "STARTED").length));
    loadAdminConfig();
    // 第251轮·审计实证：原 renderSettings 从不调 loadStorageProfiles → 打开设置页时
    // 对象存储表只有表头、空态也隐藏（两者都没渲染），用户看到「光板表头」。
    loadStorageProfiles();
  const pt = $("settingsPluginTable");
    if (pt) {
      const tb = pt.querySelector("tbody");
      tb.innerHTML = "";
      plugins.slice().sort((a, b) => String(a.id).localeCompare(String(b.id))).forEach(p => {
        const tr = document.createElement("tr");
        const t1 = document.createElement("td"); t1.textContent = p.id || "-";
        const t2 = document.createElement("td"); t2.textContent = p.version || "-";
        const t3 = document.createElement("td");
        const b = document.createElement("span");
        const started = p.state === "STARTED";
        b.className = "badge " + (started ? "ok" : "bad");
        b.textContent = p.state === "STARTED" ? T("state.started") : (p.state || "-");
        t3.appendChild(b);
        tr.appendChild(t1); tr.appendChild(t2); tr.appendChild(t3);
        tb.appendChild(tr);
      });
      if (!plugins.length) {
        const tr = document.createElement("tr");
        const td = document.createElement("td");
        td.colSpan = 3;
        td.textContent = T("无插件数据");
        tr.appendChild(td);
        tb.appendChild(tr);
      }
    }
  } catch (e) {
    srv.innerHTML = "";
    kvRow(srv, T("状态"), T("加载失败"));
  }
}
function kvRow(box, k, v) {
  const dt = document.createElement("dt"); dt.textContent = k;
  const dd = document.createElement("dd"); dd.textContent = v == null ? "-" : String(v);
  box.appendChild(dt); box.appendChild(dd);
}
function route() {
  const h = location.hash || "#home";
  if (!token) { show("login"); return; }
  if (h === "#audit") { show("audit"); loadAudit(); }
  else if (h === "#video") { show("video"); loadVideo(); }
  else if (h === "#transcode") { show("video"); markVideoSub("transcode"); loadTranscode(); }
  else if (h === "#history") { show("video"); markVideoSub("history"); loadPlaybackHistory(); }
  else if (h === "#music") { show("music"); loadMusic(); }
  else if (h === "#games") { show("games"); loadGames(); }
  else if (h === "#photos") { show("photos"); loadPhotos(); loadAlbums(); }
  else if (h === "#books") { show("books"); loadShelf(); }
  else if (h === "#learn") { show("learn"); loadLearn(); }
  else if (h === "#docs") { show("docs"); loadDocs(); }
  else if (h === "#transcode" || h === "#history") {
    show("video");
    const sub = h === "#transcode" ? "transcode" : "history";
    markVideoSub(sub);
    if (sub === "transcode") loadTranscode(); else loadPlaybackHistory();
  }
  else if (h === "#settings") { show("settings"); renderSettings(); }
  else if (h === "#about") { show("about"); }
  else if (h === "#reader") { show("reader"); }
  else { show("home"); refresh(); }
}

(function bindActions() {
  const ACTIONS = {
    logout: () => logout(),
    home: () => { location.hash = "#home"; },
    nav: (el) => { const v = el.getAttribute("data-view"); if (v) location.hash = "#" + v; },
    "bcat-create": () => createBookCat(),
    "bcat-reload": () => loadBookCatManage(),
    "bcat-pick": (el) => { bookCatFilterId = el.getAttribute("data-id") || ""; renderBookCatFilter(); shelfPager.reset(); shelfPager.loadMore(); },
    "doc-tag-create": () => createDocTag(),
    "doc-tag-reload": () => loadDocTagManage(),
    "doc-tag-pick": (el) => { docTagFilterId = el.getAttribute("data-id") || ""; renderDocTagFilter(); loadDocs(); },
    // 第261轮：切 tab 后由动作负责加载对应数据（markGamesSub 只管可见性，避免递归）
    "gsub": (el) => {
      const v = el.getAttribute("data-view") || "browse";
      markGamesSub(v);
      if (v === "manage") loadGameManageAll();
      else loadGames();
    },
    "games-reload": () => { if ($("gamesManage").classList.contains("hide")) loadGames(); else loadGameManageAll(); },
    "games-sync-pull": () => gameSyncPull(),
    "games-sync-push": () => gameSyncPush(),
    "game-lib-reload": () => loadGameLibrary(),
    "game-add": () => addGameUi(),
    "game-detail": (el) => openGameDetail(el.getAttribute("data-id")),
    "game-detail-back": () => closeGameDetail(false),
    "game-tpl-reload": () => loadGameTemplates(),
    "game-tpl-enable": (el) => enableTplToProfile(el.getAttribute("data-id")),
    "game-prof-enable": () => enableTplToProfile(($("gameTplPick") || {}).value),
    "game-prof-reload": () => loadGameProfiles(),
    "game-prof-register": () => registerGameProfile(),
    "game-steam-one": () => steamImportOne(),
    "game-steam-batch": () => steamImportBatch(),
    "game-rom-upload": () => uploadRom(),
    "game-rom-download": () => romDownloadUi(),
    "game-rom-verify": () => romVerifyUi(),
    "game-rom-delete": () => romDeleteUi(),
    "game-room-create": () => roomCreateUi(),
    "game-room-join": () => roomJoinUi(),
    "game-room-reload": () => loadRooms(),
    "game-room-ready": () => roomReadyToggle(),
    "game-room-input-test": () => roomInputTest(),
    "game-room-state-beat": () => roomStateBeat(),
    "game-room-leave": () => roomLeaveUi(),
    "game-room-copy-invite": () => roomCopyInvite(),
    "game-dev-register": () => registerMyDevice(),
    "music-prev": () => musicQueuePrev(),
    "music-next": () => musicQueueNext(),
    "epub-prev": () => epubPage(-1),
    "epub-next": () => epubPage(1),
    "epub-font-dec": () => epubFontStep(-10),
    "epub-font-inc": () => epubFontStep(10),
    "lb-prev": () => lbGo(-1),
    "lb-next": () => lbGo(1),
    lsub: (el) => markLearnSub(el.getAttribute("data-view") || "browse"),
    dsub: (el) => markDocsSub(el.getAttribute("data-view") || "browse"),
    bsub: (el) => markBooksSub(el.getAttribute("data-view") || "browse"),
    msub: (el) => markMusicSub(el.getAttribute("data-view") || "browse"),
    psub: (el) => markPhotoSub(el.getAttribute("data-view") || "browse"),
    "create-cat": () => createCategory(),
    "reload-cats": () => loadCategoryManage(),
    vsub: (el) => {
    const v = el.getAttribute("data-view") || "items";
    markVideoSub(v);
    if (v === "transcode") loadTranscode();
    else if (v === "history") loadPlaybackHistory();
  },
    "user-nav": (el) => { const v = el.getAttribute("data-view"); closePickers(null); if (v) location.hash = "#" + v; },
    "cfg-reload": () => loadAdminConfig(),
    "sp-create": () => saveStorageProfile(null),
    "sp-edit": (el) => editStorageProfile(el.getAttribute("data-id")),
    "sp-delete": (el) => deleteStorageProfile(el.getAttribute("data-id")),
    "sp-test": (el) => testStorageProfile(el.getAttribute("data-id")),
    "sp-reload": () => loadStorageProfiles(),
    "cfg-save": () => saveAdminConfig(),
    "domain-menu": () => { const m = $("domainMenu"); const open = m.classList.contains("hide"); closePickers(open ? "domainMenu" : null); m.classList.toggle("hide", !open); $("domainBtn").setAttribute("aria-expanded", open ? "true" : "false"); if (open && !m.hasChildNodes()) // 第 177 轮：灯箱键盘导航（模态打开时左右键翻页；Esc 既有路径关闭）。
document.addEventListener("keydown", ev => {
  const modal = $("modal");
  if (!modal || modal.classList.contains("hide")) return;
  if (ev.key === "ArrowLeft") { lbGo(-1); }
  else if (ev.key === "ArrowRight") { lbGo(1); }
});
  const pl = $("player");
  if (pl) pl.addEventListener("ended", () => musicQueueNext());
renderDomainMenu(); },
    "domain-pick": (el) => { const v = el.getAttribute("data-view"); closePickers(null); if (v) location.hash = "#" + v; },
    "user-menu": () => { const m = $("userMenu"); const open = m.classList.contains("hide"); closePickers(open ? "userMenu" : null); syncUserMenu(); m.classList.toggle("hide", !open); $("userBtn").setAttribute("aria-expanded", open ? "true" : "false"); },
    "goto-login": () => show("login"),
    // 第249轮：点侧栏里的分类同时选中它所属的相册（分类是相册内的下级目录）
    "cat-pick": (el) => { photoCategoryId = el.getAttribute("data-id") || ""; const alb = el.getAttribute("data-album"); if (alb) { const sel = $("albumFilter"); if (sel) sel.value = alb; } markCategoryActive(); markAlbumActive(); syncPhotoCtx(); loadPhotos(); },
    "photo-layout": (el) => { photoLayout = el.getAttribute("data-layout") === "list" ? "list" : "grid"; localStorage.setItem("hermitix_photo_layout", photoLayout); syncLayoutToggle(); photoPager.reset(); photoPager.loadMore(); },
    "cat-new-toggle": () => { $("catNewForm").classList.toggle("hide"); $("catNameQuick").focus(); },
    // 第249轮：在指定相册下建分类 / 侧栏分类改名 / 侧栏分类删除
    "cat-new-under": (el) => {
      const alb = el.getAttribute("data-album") || "";
      if (!alb) { toast(T("请先选择相册")); return; }
      const sel = $("albumFilter");
      if (sel) sel.value = alb;
      const form = $("catNewForm");
      if (form) form.classList.remove("hide");
      $("catNameQuick").focus();
      $("catNameQuick").setAttribute("data-album", alb);
    },
    "cat-rename": (el) => renameCategoryQuick(el.getAttribute("data-id") || ""),
    "cat-delete": (el) => deleteCategoryQuick(el.getAttribute("data-id") || ""),
    "cat-create-quick": () => createCategoryQuick(),
    "vlib-pick": (el) => { videoLibFilterId = el.getAttribute("data-id") || ""; videoPage = 1; markLibraryActive(); loadVideoItems(); },
    "artist-toggle": (el) => toggleArtistAlbums(el.getAttribute("data-id")),
    "album-scope": (el) => scopeAlbumTracks(el.getAttribute("data-id"), el.getAttribute("data-name")),
    "music-scope-all": () => musicScopeAll(),
    login: () => login(),
    register: () => register(),
    toggleReg: () => toggleReg(),
    refresh: () => refresh(),
    scanPhotos: () => scanPhotos(),
    loadPhotos: () => loadPhotos(),
    "photo-upload-pick": () => {
      if (!photoCategoryId) {
        $("photoMsg").textContent = T("请先在左侧选择一个分类，再上传");
        toast(T("请先在左侧选择一个分类，再上传"), false);
        return;
      }
      document.getElementById("photoUpload").click();
    },
    "photo-side-toggle": () => {
      photoSideHidden = !photoSideHidden;
      localStorage.setItem("hermitix_photo_side", photoSideHidden ? "0" : "1");
      syncPhotoSide();
    },
    // 第252轮：图片浏览页补刷新入口（侧栏树由 loadPhotos 内部渲染，无独立 loadCatTree）
  "photos-refresh": () => { loadPhotos(); },
  // 第26x轮：相册页批量选择（选择模式/全选本页/清除/批量加相册/批量移动/批量删除）
  "photo-sel-toggle": () => photoSelSetMode(!photoSelMode),
  "photo-sel-page": () => { photoViewIds.forEach(id => photoSelSet.add(id)); photoSelSyncBar(); },
  "photo-sel-clear": () => { photoSelSet.clear(); photoSelSyncBar(); },
  "photo-sel-album": () => photoSelPromptAlbum(),
  "photo-sel-move": () => photoSelPromptMove(),
  "photo-sel-del": () => photoSelDelete(),
  "photo-upload": (el) => uploadPhotos(el),
    "photo-more": () => photoPager.loadMore(),
    "create-album": () => createAlbum(),
    scanMusic: () => scanMusic(),
  // 第253轮：上传曲目（审核发现的音乐域上传出口缺口）
  "music-upload": () => uploadMusic(),
  // 第258轮：音乐管理页曲目列表刷新
  "music-track-reload": () => loadTrackManage(),
    "music-search": () => { musicPager.reset(); musicPager.loadMore(); },
  // 第252轮：浏览页补刷新入口（审核缺口）
  "music-refresh": () => { musicPager.reset(); musicPager.loadMore(); loadArtists(); loadMusicFacets(); renderDomainStats("musicStats", DOMAIN_STATS.music.specs, DOMAIN_STATS.music.extras); },
    "music-facet-change": () => { musicPager.reset(); musicPager.loadMore(); },
    "music-dim-create": () => createMusicDimension(),
    "book-facet-change": () => { shelfPager.reset(); shelfPager.loadMore(); },
    "book-dim-create": () => createBookDimension(),
    "music-more": () => musicPager.loadMore(),
    "video-lib-create": () => createVideoLibrary(),
    "video-upload": (el) => uploadVideos(el),
    "video-page-reset": () => { videoPage = 1; loadVideoItems(); },
    "video-facet-change": () => { videoPage = 1; loadVideoItems(); },
    "video-dim-create": () => createVideoDimension(),
    "video-page-prev": () => { videoPage = Math.max(1, videoPage - 1); loadVideoItems(); },
    "video-page-next": () => { videoPage = videoPage + 1; loadVideoItems(); },
    "transcode-submit": () => submitTranscode(),
    "transcode-query": () => queryTranscode(),
    "transcode-cancel": () => cancelTranscodeTask(),
    "history-load": () => loadPlaybackHistory(),
    "history-more": () => historyPager.loadMore(),
    "book-upload": () => uploadBook(),
    "shelf-load": () => loadShelf(),
    "shelf-more": () => shelfPager.loadMore(),
    "goto-books": () => { location.hash = "#books"; },
    "deck-create": () => createDeck(),
    "playlist-create": () => createPlaylist(), "playlist-reload": () => loadPlaylistManage(),
    "deck-pick": (el) => pickDeck(el.getAttribute("data-id") || ""),
    "album-pick": (el) => pickAlbum(el.getAttribute("data-id") || ""),
    grade: (n) => gradeCard(Number(n)),
    "doc-upload": () => uploadDoc(),
    "docs-load": () => loadDocs(),
  // 第252轮：文档浏览页补刷新入口
  "docs-refresh": () => loadDocs(),
  // 第258轮：文档管理页刷新（管理卡列表）
  "docs-reload": () => loadDocManage(),
    "audit-load": () => loadAudit(),
    "audit-more": () => auditPager.loadMore(),
    "close-modal": () => closeModal()
  };
  document.addEventListener("click", ev => {
    const el = ev.target && ev.target.closest ? ev.target.closest("[data-act]") : null;
    if (!el) return;
    const parts = el.getAttribute("data-act").split(" ");
    const name = parts[0], arg = parts[1];
    const fn = ACTIONS[name];
    if (!fn) return;
    if (name === "photo-upload" || name === "video-upload") {
      fn(arg === "self" ? el : document.getElementById(arg));
    } else if (name === "grade") {
      fn(arg);
    } else {
      fn(el);
    }
  });
  document.addEventListener("change", ev => {
    const el = ev.target && ev.target.closest ? ev.target.closest("[data-act]") : null;
    if (!el) return;
    const parts = el.getAttribute("data-act").split(" ");
    const name = parts[0], arg = parts[1];
    if (name === "loadPhotos") { ev.preventDefault(); loadPhotos(); return; }
    if (name === "game-lib-filter") { ev.preventDefault(); loadGameLibrary(); return; }
    if (name === "game-tpl-filter") { ev.preventDefault(); loadGameTemplates(); return; }
    if (name === "photo-upload" || name === "video-upload") {
      const fn = ACTIONS[name];
      if (fn) fn(arg === "self" ? el : document.getElementById(arg));
    }
  });
})();

window.addEventListener("hashchange", route);
window.addEventListener("keydown", e => { if (e.key === "Escape") closeModal(); });

/* ===== 通用：请求与反馈 ===== */
async function api(path, opts) {
  opts = opts || {};
  const headers = Object.assign({"Content-Type": "application/json"}, opts.headers || {});
  if (token) headers["Authorization"] = "Bearer " + token;
  const resp = await fetch(path, Object.assign({headers}, opts));
  if (resp.status === 401 && token && !opts._retried) {
    if (await tryRefresh()) {
      return api(path, Object.assign({}, opts, {_retried: true}));
    }
  }
  const body = await resp.json().catch(() => ({}));
  return { resp, body };
}
async function tryRefresh() {
  const refresh = localStorage.getItem("hermitix_refresh") || "";
  if (!refresh) { expireSession(); return false; }
  try {
    const resp = await fetch("/api/auth/refresh", {
      method: "POST",
      headers: {"Content-Type": "application/json"},
      body: JSON.stringify({ refresh })
    });
    if (!resp.ok) { expireSession(); return false; }
    const body = await resp.json();
    if (body.data && body.data.access) {
      token = body.data.access;
      localStorage.setItem("hermitix_token", token);
      localStorage.setItem("hermitix.token", token);
      if (body.data.refresh) localStorage.setItem("hermitix_refresh", body.data.refresh);
      return true;
    }
    expireSession();
    return false;
  } catch (e) { expireSession(); return false; }
}
function expireSession() {
  token = "";
  localStorage.removeItem("hermitix_token");
  localStorage.removeItem("hermitix.token");
  localStorage.removeItem("hermitix_refresh");
  localStorage.removeItem("hermitix_user");
  show("login");
  $("loginMsg").textContent = T("登录已过期，请重新登录");
}
function toast(msg, ok = true) {
  const box = $("toastBox");
  if (box && !box.getAttribute("role")) { box.setAttribute("role", "status"); box.setAttribute("aria-live", "polite"); }
  const t = document.createElement("div");
  t.className = "toast" + (ok ? "" : " err");
  t.textContent = msg;
  $("toastBox").appendChild(t);
  setTimeout(() => { t.classList.add("out"); setTimeout(() => t.remove(), 320); }, 3200);
}
let modalLastFocus = null;
function modalFocusables() {
  const nodes = Array.from($("modal").querySelectorAll("button, a[href], input, select, textarea, [tabindex]"));
  return nodes.filter(n => !n.disabled && n.tabIndex !== -1);
}
function openModal() {
  modalLastFocus = document.activeElement;
  $("modal").classList.remove("hide");
  const first = modalFocusables()[0];
  if (first) first.focus();
}
function relTime(iso) {
  if (!iso) return "-";
  const t = new Date(iso.replace(" ", "T"));
  if (isNaN(t.getTime())) return String(iso).replace("T", " ").slice(0, 16);
  const diff = Math.max(0, Date.now() - t.getTime());
  const min = Math.floor(diff / 60000);
  if (min < 1) return "刚刚";
  if (min < 60) return min + " 分钟前";
  const hr = Math.floor(min / 60);
  if (hr < 24) return hr + " 小时前";
  const day = Math.floor(hr / 24);
  if (day < 30) return day + " 天前";
  return String(iso).replace("T", " ").slice(0, 10);
}
/* ===== 通用「加载更多」分页助手（usability-audit 分页族：PH1/M1/BK2/P2/A4）=====
 * 研究库反面模式 1：硬编码 limit 无翻页 = 静默丢条目。三种服务端形态一个助手适配：
 *  - offset 形态（vision/music/books）：offset=已加载数，limit=每页大小；
 *  - page   形态（audit）：page 递增，size=每页大小；
 *  - limit  形态（playback history，mapper 仅 LIMIT）：limit=已加载数+每页大小，取尾段（结果有序时稳定）。
 * 每视图只配 { url, size, mode, button, info, empty, render }，禁复制分页逻辑。 */
function makePager(cfg) {
  const st = { loaded: 0, page: 1, busy: false, done: false };
  const btn = $(cfg.button), info = $(cfg.info);
  function url() {
    const base = typeof cfg.url === "function" ? cfg.url() : cfg.url;
    const sep = base.indexOf("?") >= 0 ? "&" : "?";
    if (cfg.mode === "offset") return base + sep + "limit=" + cfg.size + "&offset=" + st.loaded;
    if (cfg.mode === "page") return base + sep + "size=" + cfg.size + "&page=" + st.page;
    return base + sep + "limit=" + (st.loaded + cfg.size);
  }
  function paint(total) {
    if (info) info.textContent = T("已加载 ") + st.loaded + (total != null ? T(" / 共 ") + total : "") + T(" 条");
    if (btn) {
      btn.disabled = st.done || st.busy;
      btn.textContent = st.done ? T("已全部加载") : T("加载更多");
    }
  }
  async function loadMore() {
    if (st.busy || st.done) return;
    st.busy = true; if (btn) btn.textContent = T("加载中…");
    const { resp, body } = await api(url());
    st.busy = false;
    if (!resp.ok) {
      paint(); if (btn) btn.textContent = T("加载更多");
      if (cfg.onError) { cfg.onError(resp, body); }
      else if (info) { info.textContent = T("加载失败 (HTTP ") + resp.status + T(")，请重试"); }
      return;
    }
    let items, total = null;
    // 2026-12-15 复盘实证 bug：page 模式原读 body.total/body.events，但 api() 返回整信封 {code,data,traceId}，
    // events 在 body.data 里 → 审计页恒显「暂无审计事件」假空态（被误读成「非 admin 才见空态」）。
    if (cfg.mode === "page") {
      const d = (body && body.data) || body || {};
      total = d.total != null ? d.total : body.total;
      items = d.events || body.events || [];
    }
    else if (cfg.mode === "offset") { items = body.data && body.data.items || []; }
    else { items = Array.isArray(body) ? body : body.data || []; }
    if (cfg.mode === "limit" && st.loaded > 0) items = items.slice(st.loaded); // 累加形态只渲染新增尾段
    // 第250轮·审计实证 bug：原顺序是先 render 再 st.loaded += items.length，
    // 导致首屏 render 时 st.loaded 仍是 0 —— 凡是「render 里读 st.loaded===0 判空态」的
    // 页面（音乐/书籍/文档…）都会在有数据的情况下照样显示「曲库为空」这类矛盾空态。
    // 修正：先把 loaded 累加好，再调 render（reset 语义用 firstLoad 标志保留）。
    const firstLoad = st.loaded === 0;
    st.loaded += items.length;
    if (cfg.mode === "page") st.page += 1;
    const rendered = cfg.render(items, firstLoad);
    st.done = items.length < cfg.size || (total != null && st.loaded >= total);
    paint(total);
  }
  function reset() {
    st.loaded = 0; st.page = 1; st.done = false; st.busy = false;
    cfg.render([], true);
    paint();
  }
  return { loadMore, reset, st };
}
document.addEventListener("keydown", e => {
  if (e.target && (e.target.tagName === "INPUT" || e.target.tagName === "SELECT")) return;
  if (!$("reviewArea").classList.contains("hide") && ["1", "2", "3", "4"].includes(e.key)) {
    e.preventDefault();
    gradeCard(Number(e.key) - 1);
    return;
  }
  if (e.key === " " && !$("reviewArea").classList.contains("hide")) {
    e.preventDefault();
    gradeCard(2);
    return;
  }
  if (e.key !== "Enter") return;
  const t = e.target;
  if (!t || (t.tagName !== "INPUT" && t.tagName !== "SELECT")) return;
  const id = t.id;
  const map = { username: login, password: login, regUsername: register, regPassword: register,
    bookQuery: loadShelf, docQuery: loadDocs, tcTaskId: queryTranscode, videoLibName: createVideoLibrary,
    gameLibQuery: loadGameLibrary, roomCodeJoin: roomJoinUi, steamInput: steamImportOne };
  const fn = map[id];
  if (fn) { e.preventDefault(); fn(); }
  else if (id === "videoTitle") { e.preventDefault(); document.getElementById("videoFile").click(); }
});
// 第253轮：把「数组或逗号串」统一成数组（入库侧字段两种形态都可能出现）
function toArr(v) {
  if (Array.isArray(v)) return v.filter(Boolean);
  if (typeof v === "string") return v.split(",").map(s => s.trim()).filter(Boolean);
  return [];
}
function esc(s) {
  return String(s == null ? "" : s)
    .replace(/&/g, "&" + "amp;")
    .replace(/</g, "&" + "lt;")
    .replace(/>/g, "&" + "gt;")
    .replace(/"/g, "&" + "quot;")
    .replace(/'/g, "&" + "#39;");
}
function failMsg(el, text, retryFn) {
  if (!el) return;
  el.textContent = text + " ";
  if (typeof retryFn !== "function") return;
  const b = document.createElement("button");
  b.className = "btn ghost btn-sm"; b.textContent = T("重试");
  b.onclick = retryFn;
  el.appendChild(b);
}
function closeModal() {
  $("modal").classList.add("hide");
  if (modalLastFocus && modalLastFocus.focus) modalLastFocus.focus();
  modalLastFocus = null;
}
document.addEventListener("keydown", e => {
  if (e.key !== "Tab") return;
  const modal = $("modal");
  if (!modal || modal.classList.contains("hide")) return;
  const nodes = modalFocusables();
  if (!nodes.length) return;
  const first = nodes[0], last = nodes[nodes.length - 1];
  if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
  else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
});

/* ===== 认证（FP-C101）===== */
function toggleReg() {
  const toReg = $("regForm").classList.contains("hide");
  $("regForm").classList.toggle("hide", !toReg);
  $("loginForm").classList.toggle("hide", toReg);
  $("regToggle").textContent = toReg ? T("已有账号？返回登录") : T("没有账号？注册新账号");
  $("loginMsg").textContent = "";
  $("regMsg").textContent = "";
}
async function login() {
  $("loginMsg").textContent = "";
  const btn = document.querySelector("#loginForm button");
  if (btn && btn.disabled) return;
  if (btn) { btn.disabled = true; btn.textContent = T("登录中…"); }
  const { resp, body } = await api("/api/auth/login", {
    method: "POST",
    body: JSON.stringify({ username: $("username").value, password: $("password").value })
  });
  if (btn) { btn.disabled = false; btn.textContent = T("登录"); }
  if (resp.ok && body.data && body.data.access) {
    token = body.data.access;
    localStorage.setItem("hermitix_user", $("username").value || "?");
    localStorage.setItem("hermitix_token", token);
    localStorage.setItem("hermitix.token", token);
    if (body.data.refresh) localStorage.setItem("hermitix_refresh", body.data.refresh);
document.addEventListener("keydown", ev => {
  const modal = $("modal");
  if (!modal || modal.classList.contains("hide")) return;
  if (ev.key === "ArrowLeft") { lbGo(-1); }
  else if (ev.key === "ArrowRight") { lbGo(1); }
});
  const pl = $("player");
  if (pl) pl.addEventListener("ended", () => musicQueueNext());
renderDomainMenu();
document.addEventListener("click", ev => { const p = ev.target && ev.target.closest ? ev.target.closest(".picker") : null; if (!p) closePickers(null); });
syncUserMenu();
route();
  } else {
    $("loginMsg").textContent = (body.message || T("登录失败")) + " (HTTP " + resp.status + ")";
  }
}
async function register() {
  $("regMsg").textContent = "";
  const btn = document.querySelector("#regForm button");
  if (btn && btn.disabled) return;
  if (btn) { btn.disabled = true; btn.textContent = T("注册中…"); }
  const restore = () => { if (btn) { btn.disabled = false; btn.textContent = T("注册"); } };
  const { resp, body } = await api("/api/auth/register", {
    method: "POST",
    body: JSON.stringify({ username: $("regUsername").value, password: $("regPassword").value })
  });
  if (resp.ok) {
    toast(T("注册成功，请登录"));
    $("username").value = $("regUsername").value;
    toggleReg();
  } else {
    $("regMsg").textContent = (body.message || T("注册失败")) + " (HTTP " + resp.status + ")";
  }
  restore();
}
function logout() {
  token = "";
  localStorage.removeItem("hermitix_token");
  localStorage.removeItem("hermitix.token");
  localStorage.removeItem("hermitix_refresh");
  localStorage.removeItem("hermitix_user");
  show("login");
}

/* ===== 首页：健康与插件（FP-C102）===== */
const METRIC_CHIPS = [
  { check: "vision", key: "photos", label: "图片" },
  { check: "music", key: "tracks", label: "音乐" },
  { check: "book", key: "books", label: "书籍" },
  { check: "docs", key: "documents", label: "文档" },
  { check: "media", key: "mediaItems", label: "视频" }
];
let HEALTH_CACHE = null;
async function healthMetrics() {
  if (HEALTH_CACHE) return HEALTH_CACHE;
  try {
    const { body } = await api("/health");
    HEALTH_CACHE = body || {};
  } catch (e) { return {}; }
  return HEALTH_CACHE;
}
function metricValue(check, key) {
  const h = HEALTH_CACHE || {};
  const checks = (h.data && h.data.checks) || h.checks || {};
  const m = checks[check] && checks[check].metrics || {};
  const v = m[key];
  return typeof v === "number" ? v : null;
}
function statChip(box, label, value, accent) {
  if (!box || value == null) return;
  const d = document.createElement("div");
  d.className = "stat" + (accent ? " accent" : "");
  const b = document.createElement("b"); b.textContent = String(value);
  const s = document.createElement("span"); s.textContent = label;
  d.appendChild(b); d.appendChild(s); box.appendChild(d);
}
async function renderDomainStats(boxId, specs, extras) {
  const box = $("" + boxId);
  if (!box) return;
  await healthMetrics();
  box.innerHTML = "";
  specs.forEach(sp => statChip(box, T(sp.label), metricValue(sp.check, sp.key), !!sp.accent));
  for (const ex of (extras || [])) {
    try { statChip(box, T(ex.label), await ex.load(), !!ex.accent); } catch (e) { /* 单项失败不阻断其他统计 */ }
  }
  if (!box.children.length) {
    const d = document.createElement("div");
    d.className = "stat";
    const b = document.createElement("b"); b.textContent = "-";
    const s = document.createElement("span"); s.textContent = T("统计暂不可用");
    d.appendChild(b); d.appendChild(s); box.appendChild(d);
  }
}
const DOMAIN_STATS = {
  // 第261轮：renderDomainStats 只对 specs 取 health 指标，load 只在 extras 里被调用——
  // 游戏域没有 health 探针指标，三个计数必须放 extras。
  games: {
    specs: [],
    extras: [
      { label: "游戏库", accent: true, load: async () => { const r2 = await api("/api/games?limit=500"); const d = r2.body.data; return Array.isArray(d) ? d.length : ((d && d.total != null) ? d.total : (d && Array.isArray(d.items) ? d.items.length : 0)); } },
      { label: "游戏模板", load: async () => { const r2 = await api("/api/emulators/templates"); return (r2.body.data || []).length; } },
      { label: "游戏目录", load: async () => { const r2 = await api("/api/catalog/packages"); return (r2.body.data || []).length; } },
      { label: "我的设备", load: async () => { const r2 = await api("/api/devices"); return (r2.body.data || []).length; } }
    ]
  },
  photos: {
    specs: [{ check: "vision", key: "photos", label: T("照片"), accent: true }],
    extras: [
      { label: T("相册"), load: async () => { const { body } = await api("/api/vision/albums"); return (body.data || []).length; } },
      { label: T("分类"), load: async () => { const { body } = await api("/api/vision/categories"); return (body.data || []).length; } }
    ]
  },
  music: {
    specs: [{ check: "music", key: "tracks", label: T("曲目"), accent: true }],
    extras: [
      { label: T("艺术家"), load: async () => { const { body } = await api("/api/music/artists"); return (body.data || []).length; } }
    ]
  },
  books: {
    specs: [{ check: "book", key: "books", label: T("书籍"), accent: true }],
    extras: []
  },
  video: {
    specs: [{ check: "media", key: "mediaItems", label: T("视频条目"), accent: true }],
    extras: [
      { label: T("媒体库"), load: async () => { const { body } = await api("/api/libraries"); return Array.isArray(body) ? body.length : (body.data || []).length; } }
    ]
  },
  docs: {
    specs: [{ check: "docs", key: "documents", label: T("文档"), accent: true }],
    extras: []
  },
  learn: {
    specs: [],
    extras: [
      { label: T("卡组"), accent: true, load: async () => { const { body } = await api("/api/learn/decks"); return (body.data || []).length; } },
      { label: T("今日待复习"), load: async () => { const { body } = await api("/api/learn/review"); return (body.data || body.items || []).length; } }
    ]
  }
};
async function renderDomainTiles() {
  const box = $("domainTiles");
  if (!box) return;
  box.innerHTML = "";
  await healthMetrics();
  const specs = [
    { view: "photos", name: T("图片"), ico: "🖼", desc: T("浏览与管理照片"), check: "vision", key: "photos" },
    { view: "music", name: T("音乐"), ico: "🎵", desc: T("曲目与歌单"), check: "music", key: "tracks" },
    { view: "books", name: T("书籍"), ico: "📚", desc: T("书库与在线阅读"), check: "book", key: "books" },
    { view: "video", name: T("视频"), ico: "🎬", desc: T("媒体库与播放"), check: "media", key: "mediaItems" },
    { view: "docs", name: T("文档"), ico: "📄", desc: T("文档检索与预览"), check: "docs", key: "documents" },
    { view: "games", name: T("游戏"), ico: "🕹", desc: T("游戏库、模拟器与联机"), live: true, count: async () => (await api("/api/emulators/templates")).body.data.length },
    { view: "learn", name: T("学习"), ico: "🧠", desc: T("卡组与间隔复习"), check: "learn", key: "decks", live: true, count: async () => (await api("/api/learn/decks")).body.data.length }
  ];
  for (const sp of specs) {
    let num = metricValue(sp.check, sp.key);
    // 第261轮：live 磁贴取数改为按卡配置（原来写死 learn/decks，
    // 第 7 张「游戏」卡会因此显示卡组数）。每张卡自带 count，失败回退 health 指标。
    if (num == null && sp.live && sp.count) {
      try { num = await sp.count(); } catch (e) { num = null; }
    }
    const t = document.createElement("button");
    t.type = "button";
    t.className = "tile";
    t.setAttribute("data-act", "nav");
    t.setAttribute("data-view", sp.view);
    // 第249轮·二轮调整：卡片改「头部行（图标+名称 … 计数）+ 说明行」，
    // 计数作为视觉锚点放右上，避免原来「大数字压在上面」的失衡感。
    const head = document.createElement("div"); head.className = "t-head";
    const i0 = document.createElement("span"); i0.className = "t-ico"; i0.textContent = sp.ico;
    const n2 = document.createElement("span"); n2.className = "t-name"; n2.textContent = sp.name;
    const n1 = document.createElement("span"); n1.className = "t-num"; n1.textContent = num == null ? "-" : String(num);
    head.appendChild(i0); head.appendChild(n2); head.appendChild(n1);
    const n3 = document.createElement("div"); n3.className = "t-hint"; n3.textContent = sp.desc;
    t.appendChild(head); t.appendChild(n3);
    box.appendChild(t);
  }
}async function refresh() {
  renderDomainTiles();
  try {
    const { body } = await api("/health");
    if (body.code !== "ok") { failMsg($("healthBox"), "健康数据加载失败", refresh); return; }
    const d = body.data || {};
    const up = d.status === "UP";
    const now = new Date();
    const stamp = T("更新于 ") + String(now.getHours()).padStart(2, "0") + ":" +
      String(now.getMinutes()).padStart(2, "0") + ":" + String(now.getSeconds()).padStart(2, "0");
    $("healthBox").innerHTML = T("整体 <span class='pill big ") + (up ? "ok" : "down") + "'>" + esc(d.status) +
      "</span> &nbsp; " + T("health.readiness") + " <span class='pill " + (d.readiness === "UP" ? "ok" : "down") + "'>" + esc(d.readiness) +
      "</span> &nbsp; <span style='color:var(--color-ink3);font-size:12px'>" + stamp + "</span>";
    const pill = $("svcStatus");
    pill.textContent = up ? T("服务正常") : T("服务异常");
    pill.className = "pill " + (up ? "ok" : "down");
    // 第254轮·终评判定：首页状态条的「检测中」是 HTML 里的静态文案，JS 从不更新 → 永久停留。
    // 这里与 svcStatus 同源刷新，并补时间戳（homeStamp 本来就空着）。
    const hp = $("homePill");
    if (hp) {
      hp.textContent = up ? T("服务正常") : T("服务异常");
      hp.className = "pill " + (up ? "ok" : "down");
      hp.removeAttribute("data-i18n");
    }
    const hs = $("homeStamp");
    if (hs) hs.textContent = stamp;
    const tbody = $("pluginTable").querySelector("tbody");
    tbody.innerHTML = "";
    (d.plugins || []).forEach(p => {
      const tr = document.createElement("tr");
      tr.innerHTML = "<td>" + esc(p.id) + "</td><td>" + esc(p.version) + "</td><td class='" +
        (p.state === "STARTED" ? "ok" : "down") + "'>" + esc(p.state) + "</td>";
      tbody.appendChild(tr);
    });
    // 第256轮：插件表底计数（双滚动条下给明确总数）
    const pc = $("pluginCount");
    if (pc) pc.textContent = T("共 ") + (d.plugins || []).length + T(" 个插件（表内可滚动）");

    const chips = $("metricChips");
    chips.innerHTML = "";
    METRIC_CHIPS.forEach(c => {
      const m = d.checks && d.checks[c.check] && d.checks[c.check].metrics || {};
      if (typeof m[c.key] === "number") {
        const el = document.createElement("div");
        el.className = "chip";
        el.title = c.label + "：" + (c.key === "mediaItems" ? "媒体条目总数" : c.key) + "（/health 探针 metrics）";
        el.innerHTML = "<b>" + m[c.key] + "</b>" + c.label;
        chips.appendChild(el);
      }
    });
  } catch (e) {
    failMsg($("healthBox"), "健康数据加载失败", refresh);
    $("svcStatus").textContent = T("离线");
    $("svcStatus").className = "pill down";
  }
}

/* ===== 审计 ===== */
/* usability-audit A4：审计接统一分页助手（page 形态；服务端给 total，直接显示「已加载 X / 共 N」）。
   403 友好提示经 onError 钩子保留（管理端能力提示不随分页丢失）；A1 的「禁裸 JSON」同样在钩子里。 */
const auditPager = makePager({
  url: "/api/audit/events", size: 20, mode: "page", button: "auditMore", info: "auditPageInfo",
  onError: (resp, body) => {
    if (resp.status === 403) {
      $("auditTable").querySelector("tbody").innerHTML =
        '<tr><td colspan="4" class="empty">审计查询需要管理员权限（当前账号无 audit:read）</td></tr>';
      // 第251轮·审计实证：原代码只写空态行就返回，paint() 随后的 btn.disabled = st.done||st.busy
      // 会把 HTML 上的 disabled 摘掉 → 无权限时「加载更多」仍可点，每点一次再发一次 403。
      const more = $("auditMore");
      if (more) { more.disabled = true; more.textContent = T("无权限"); }
      const raw = $("auditRaw");
      const rawBox = raw ? raw.closest("details") : null;
      if (rawBox) rawBox.classList.add("hide");
      return;
    }
    $("auditRaw").classList.remove("hide");
    $("auditRaw").textContent = JSON.stringify(body);
    failMsg($("auditMsg"), "加载失败 (HTTP " + resp.status + ")" + (body.message ? "：" + body.message : ""), loadAudit);
  },
  render: (events, reset) => {
    const tbody = $("auditTable").querySelector("tbody");
    if (reset) tbody.innerHTML = "";
    events.forEach(ev => {
      const tr = document.createElement("tr");
      const when = (ev.occurredAt || "").replace("T", " ").slice(0, 16);
      tr.innerHTML = "<td>" + esc(when || "-") + "</td><td>" + esc(ev.eventType) + "</td><td>" +
        esc(ev.actorUserId || "-") + "</td><td><pre class='pre-in'>" + esc(ev.detailJson || "{}") + "</pre></td>";
      tbody.appendChild(tr);
    });
    if (auditPager.st.loaded === 0) tbody.innerHTML = T("<tr><td colspan='4' class='empty'>暂无审计事件</td></tr>");
  }
});
async function loadAudit() {
  auditPager.reset();
  auditPager.loadMore();
}

/* ===== 音乐三级树（第 159 轮·IA 各域多级分类：artist-album-track 天然三级前端化）===== */
let musicScope = null; // null=全部曲目（pager 模式）；{albumId,name}=专辑精确模式
async function loadArtists() {
  const box = $("artistTree");
  box.innerHTML = "";
  const { resp, body } = await api("/api/music/artists");
  if (!resp.ok) {
    const e = document.createElement("div");
    e.className = "msg";
    e.textContent = T("艺术家加载失败，请重试");
    box.appendChild(e);
    return;
  }
  const artists = body.data || [];
  if (!artists.length) {
    // 第250轮·审计实证：原实现无空态 → 侧栏整块空白，用户以为页面坏了
    const e = document.createElement("div");
    e.className = "msg";
    e.style.padding = "4px 6px";
    e.textContent = T("暂无艺术家（管理页可扫描音乐库）");
    box.appendChild(e);
    return;
  }
  artists.forEach(a => {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "cat-node";
    b.setAttribute("data-act", "artist-toggle");
    b.setAttribute("data-id", a.id);
    b.textContent = "▸ " + (a.name || "(unnamed)");
    box.appendChild(b);
  });
}
async function toggleArtistAlbums(artistId) {
  const box = $("artistTree");
  const head = Array.from(box.children).find(b => b.getAttribute("data-id") === artistId);
  if (!head) return;
  if (head.getAttribute("data-open") === "1") {
    head.setAttribute("data-open", "0");
    head.textContent = "▸ " + head.textContent.slice(2);
    let nd = head.nextElementSibling;
    while (nd && nd.getAttribute("data-depth") !== null) {
      const nx = nd.nextElementSibling;
      nd.remove();
      nd = nx;
    }
    return;
  }
  head.setAttribute("data-open", "1");
  head.textContent = "▾ " + head.textContent.slice(2);
  const { resp, body } = await api("/api/music/artists/" + encodeURIComponent(artistId) + "/albums");
  if (!resp.ok) { toast(T("专辑加载失败 (HTTP ") + resp.status + ")"); return; }
  const frag = document.createDocumentFragment();
  (body.data || []).forEach(al => {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "cat-node";
    b.style.paddingLeft = "24px";
    b.setAttribute("data-depth", "1");
    b.setAttribute("data-act", "album-scope");
    b.setAttribute("data-id", al.id);
    b.setAttribute("data-name", al.name || "");
    const y = al.year ? " (" + al.year + ")" : "";
    b.textContent = (al.name || "(untitled)") + y;
    frag.appendChild(b);
  });
  head.after(frag);
}
async function scopeAlbumTracks(albumId, name) {
  musicScope = { albumId: albumId, name: name };
  $("musicScopeBar").textContent = T("专辑：") + (name || albumId);
  $("musicScopeAll").classList.remove("hide");
  $("musicMore").classList.add("hide");
  $("musicPageInfo").textContent = "";
  const { resp, body } = await api("/api/music/albums/" + encodeURIComponent(albumId) + "/tracks");
  const tbody = $("musicTable").querySelector("tbody");
  tbody.innerHTML = "";
  if (!resp.ok) {
    tbody.innerHTML = T("<tr><td colspan=5 class='empty'>专辑曲目加载失败 (HTTP ") + resp.status + ")</td></tr>";
    return;
  }
  renderMusicRows(body.data || []);
  $("musicEmpty").classList.add("hide");
  $("musicZero").classList.toggle("hide", (body.data || []).length > 0);
}
function renderMusicRows(items) {
  const tbody = $("musicTable").querySelector("tbody");
  musicViewIds = items.map(t => t.id);
  items.forEach(t => {
    const tr = document.createElement("tr");
    const cells = [t.trackNo || "-", "", t.artistName || "-", t.albumName || "-"];
    for (let i = 0; i < 4; i++) {
      const td = document.createElement("td");
      if (i === 1) td.textContent = t.title || "(untitled)";
      else td.textContent = cells[i];
      tr.appendChild(td);
    }
    const tdOp = document.createElement("td");
    const btn = document.createElement("button");
    btn.className = "btn btn-sm";
    btn.textContent = T("播放");
    btn.onclick = () => {
      document.querySelectorAll("#musicTable tr.playing").forEach(r => r.classList.remove("playing"));
      tr.classList.add("playing");
      tr.setAttribute("aria-current", "true");
      musicQueueOpen(musicViewIds, musicViewIds.indexOf(t.id));
      playTrack(t.id);
    };
    tdOp.appendChild(btn);
    tr.appendChild(tdOp);
    tbody.appendChild(tr);
  });
}
function musicScopeAll() {
  musicScope = null;
  $("musicScopeBar").textContent = "";
  $("musicScopeAll").classList.add("hide");
  $("musicMore").classList.remove("hide");
  loadMusic();
}
/* ===== 音乐（MU-5）===== */
/* usability-audit M1+M2：音乐接统一分页助手（offset 形态）+ 检索（契约 searchVisible 支持 q）。 */
const musicPager = makePager({
  url: () => {
    const q = $("musicQuery").value.trim();
    const facet = $("musicFacetSel") ? $("musicFacetSel").value : "";
    const ps = [];
    if (q) ps.push("q=" + encodeURIComponent(q));
    if (facet) ps.push("node=" + encodeURIComponent(facet));
    return "/api/music/tracks" + (ps.length ? "?" + ps.join("&") : "");
  },
  size: 50, mode: "offset", button: "musicMore", info: "musicPageInfo",
  onError: (resp, body) => { failMsg($("musicMsg"), T("曲目加载失败 (HTTP ") + resp.status + ")", loadMusic); },
  render: (items, reset) => {
    const tbody = $("musicTable").querySelector("tbody");
    if (reset) tbody.innerHTML = "";
    items.forEach(t => {
      const tr = document.createElement("tr");
      const cells = [t.trackNo || "-", "", t.artistName || "-", t.albumName || "-"];
      for (let i = 0; i < 4; i++) {
        const td = document.createElement("td");
        if (i === 1) td.textContent = t.title || "(untitled)";
        else td.textContent = cells[i];
        tr.appendChild(td);
      }
      const tdOp = document.createElement("td");
      const btn = document.createElement("button");
      btn.className = "btn btn-sm";
      btn.textContent = T("播放");
      btn.onclick = () => {
        document.querySelectorAll("#musicTable tr.playing").forEach(r => r.classList.remove("playing"));
        tr.classList.add("playing");
        tr.setAttribute("aria-current", "true");
        musicQueueOpen(musicViewIds, musicViewIds.indexOf(t.id));
      playTrack(t.id);
      };
      tdOp.appendChild(btn);
      // 第260轮·功能缺口：后端有 favorites / playlist-tracks 端点，前端从未接入口，
      // 而管理页文案却写「在浏览页把曲目加入歌单」——承诺了却做不到。补齐。
      // 初始态来自列表的 favoriteTime（null=未收藏）
      const fav = mkGhostSm(T("收藏"), () => toggleFavorite(t.id, fav));
      if (t.favoriteTime) { fav.setAttribute("data-fav", "1"); fav.textContent = T("已收藏"); }
      tdOp.appendChild(fav);
      const plBtn = mkGhostSm(T("加入歌单 ▾"), () => addToPlaylist(t.id));
      tdOp.appendChild(plBtn);
      tdOp.appendChild(mkGhostSm(T("属性 ▾"), () => openTaxPanel("music", t.id)));
    const mdel = mkGhostSm(T("删除"), () => window.__delTrack(t.id, t.title));
    mdel.style.marginLeft = "6px";
    tdOp.appendChild(mdel);
      tr.appendChild(tdOp);
      tbody.appendChild(tr);
    });
    const q = $("musicQuery").value.trim();
    const empty = musicPager.st.loaded === 0;
    $("musicEmpty").classList.toggle("hide", !empty || !!q);
    $("musicZero").classList.toggle("hide", !empty || !q);
  }
});
// 第258轮：音乐管理页曲目列表（管理页此前只有上传表单+扫描，删除入口只在浏览页——与文档页同款缺口）
async function loadTrackManage() {
  const tb = $("trackManageTable"); if (!tb) return;
  const tbody = tb.querySelector("tbody"); tbody.innerHTML = "";
  const { resp, body } = await api("/api/music/tracks?limit=100");
  if (!resp.ok) return;
  const items = (body.data && body.data.items) || [];
  items.forEach(t => {
    const tr = document.createElement("tr");
    tr.innerHTML = "<td>" + esc(t.title || t.id || "-") + "</td><td>" + esc(t.artistName || "-") + "</td><td>" + esc(t.albumName || "-") + "</td>";
    const td = document.createElement("td");
    const del = mkGhostSm(T("删除"), () => window.__delTrack(t.id, t.title));
    td.appendChild(del);
    tr.appendChild(td);
    tbody.appendChild(tr);
  });
  $("trackManageEmpty").classList.toggle("hide", items.length > 0);
  // 第258轮：表底计数——表格行少时卡内留白有语义（不是「坏了」）
  const foot = $("trackManageCount");
  if (foot) foot.textContent = items.length ? (T("共 ") + items.length + T(" 首（表内可滚动）")) : "";
}

function markMusicSub(sub) {
  document.querySelectorAll("#musicSubnav button").forEach(b =>
    b.classList.toggle("active", b.getAttribute("data-view") === sub));
  $("musicBrowse").classList.toggle("hide", sub !== "browse");
  $("musicManage").classList.toggle("hide", sub !== "manage");
  if (sub === "manage") { fillStorageSelect("playlistStorage"); loadPlaylistManage(); loadTrackManage(); }
}
async function loadMusic() {
  markMusicSub("browse");
  renderDomainStats("musicStats", DOMAIN_STATS.music.specs, DOMAIN_STATS.music.extras);
  loadMusicFacets();
  musicPager.reset();
  musicPager.loadMore();
  if (!musicScope) loadArtists(); // scoped（专辑精确）模式不重拉树，保留用户展开态
}
let MUSIC_FACETS = [];
async function loadMusicFacets() {
  try {
    const { resp, body } = await api("/api/tax/music/dimensions");
    if (!resp.ok) return;
    const dims = body.data || [];
    MUSIC_FACETS = [];
    for (const d of dims) {
      const r2 = await api("/api/tax/music/dimensions/" + d.id + "/nodes");
      MUSIC_FACETS.push({ id: d.id, name: d.name, nodes: (r2.resp.ok ? r2.body.data : []) || [] });
    }
  } catch (e) { MUSIC_FACETS = []; }
  const sel = $("musicFacetSel");
  if (sel) {
    const keep = sel.value;
    sel.innerHTML = '<option value="">' + T("全部属性") + '</option>';
    MUSIC_FACETS.forEach(f => {
      if (!f.nodes.length) return;
      const og = document.createElement("optgroup");
      og.label = f.name;
      f.nodes.forEach(n => {
        const o = document.createElement("option");
        o.value = n.id; o.textContent = n.name;
        og.appendChild(o);
      });
      sel.appendChild(og);
    });
    sel.value = keep;
  }
  renderMusicFacetManage();
}
function renderMusicFacetManage() {
  const box = $("musicFacetManage");
  if (!box) return;
  box.innerHTML = "";
  MUSIC_FACETS.forEach(f => {
    const row = document.createElement("div");
    row.className = "cm-row";
    const name = document.createElement("span");
    name.className = "cm-name";
    name.textContent = f.name + "（" + f.nodes.length + "）";
    const ops = document.createElement("span");
    ops.className = "cm-ops";
    ops.appendChild(mkGhostSm(T("＋值"), () => {
      const name2 = prompt(T("在「") + f.name + T("」下新增属性值："), "");
      if (name2 == null) return;
      const t = name2.trim();
      if (!t) { toast(T("名称不能为空"), false); return; }
      api("/api/tax/music/dimensions/" + f.id + "/nodes", { method: "POST", body: JSON.stringify({ name: t }) })
        .then(({ resp, body }) => {
          if (resp.ok) { toast(T("已新增：") + t); loadMusicFacets(); }
          else toast((body.message || T("创建失败")) + " (HTTP " + resp.status + ")", false);
        });
    }));
    f.nodes.forEach(n => {
      ops.appendChild(mkGhostSm(n.name + " ×", () => {
        if (!confirm(T("删除属性值「") + n.name + T("」？关联不删除曲目本身。"))) return;
        api("/api/tax/music/dimensions/" + f.id + "/nodes/" + n.id, { method: "DELETE" })
          .then(({ resp, body }) => {
            if (resp.ok || resp.status === 204) { toast(T("已删除：") + n.name); loadMusicFacets(); }
            else toast((body.message || T("删除失败")) + " (HTTP " + resp.status + ")", false);
          });
      }));
    });
    row.appendChild(name); row.appendChild(ops);
    box.appendChild(row);
  });
  if (!MUSIC_FACETS.length) box.innerHTML = T("<div class='empty'>暂无属性维度，先创建一个（如：曲风 / 语言 / 年代）</div>");
}
async function createMusicDimension() {
  const name = ($("musicDimName") ? $("musicDimName").value : "").trim();
  if (!name) { toast(T("请填写维度名"), false); return; }
  const { resp, body } = await api("/api/tax/music/dimensions", { method: "POST", body: JSON.stringify({ name: name }) });
  if (resp.ok) { if ($("musicDimName")) $("musicDimName").value = ""; toast(T("维度已创建：") + name); loadMusicFacets(); }
  else toast((body.message || T("创建失败")) + " (HTTP " + resp.status + ")", false);
}
let epubRendition = null;
let epubFontPct = 120;
let musicQueueIds = [];
let musicQueueIdx = -1;
let musicViewIds = [];
function epubFontApply() {
  if (epubRendition && epubRendition.themes) {
    try { epubRendition.themes.fontSize(epubFontPct + "%"); } catch (e) {}
  }
  const info = $("epubFontInfo");
  if (info) info.textContent = epubFontPct + "%";
}
function epubFontStep(delta) {
  if (!epubRendition) { $("readerMsg").textContent = T("阅读器未就绪"); return; }
  epubFontPct = Math.max(80, Math.min(220, epubFontPct + delta));
  epubFontApply();
}
function epubPage(delta) {
  if (!epubRendition) return;
  try { delta < 0 ? epubRendition.prev() : epubRendition.next(); } catch (e) {}
}
function musicQueueOpen(ids, index) {
  musicQueueIds = ids || [];
  musicQueueIdx = index;
  musicQueueRender();
}
function musicQueueRender() {
  const q2 = $("musicQueue");
  if (!q2) return;
  q2.textContent = musicQueueIds.length && musicQueueIdx >= 0
    ? ("队列 " + (musicQueueIdx + 1) + "/" + musicQueueIds.length)
    : "";
}
async function musicQueuePrev() {
  if (musicQueueIdx <= 0) { const q2 = $("musicQueue"); if (q2) q2.textContent = T("已在队列首"); return; }
  musicQueueIdx -= 1;
  musicQueueRender();
  await playTrack(musicQueueIds[musicQueueIdx], true);
}
async function musicQueueNext() {
  if (musicQueueIdx < 0 || musicQueueIdx + 1 >= musicQueueIds.length) {
    const q2 = $("musicQueue"); if (q2) q2.textContent = musicQueueIds.length ? T("队列播放完毕") : "";
    return;
  }
  musicQueueIdx += 1;
  musicQueueRender();
  await playTrack(musicQueueIds[musicQueueIdx], true);
}
function highlightTrackRow(id) {
  document.querySelectorAll("#musicTable tr.playing").forEach(r => r.classList.remove("playing"));
  const rows = document.querySelectorAll("#musicTable tbody tr");
  rows.forEach(r => { if (r.getAttribute("data-tid") === id) { r.classList.add("playing"); r.setAttribute("aria-current", "true"); } });
}
async function playTrack(id, quiet) {
  const { resp, body } = await api("/api/music/track/" + id + "/stream");
  if (resp.ok && body.data && body.data.url) {
    $("player").src = body.data.url;
    $("player").play();
    const bar = $("musicPlayerBar");
    if (bar) bar.classList.remove("hide");
    $("musicMsg").textContent = "";
    musicQueueIdx = musicQueueIds.indexOf(id);
    musicQueueRender();
    if (!quiet) highlightTrackRow(id);
  } else {
    $("musicMsg").textContent = T("取播放地址失败 (HTTP ") + resp.status + ")";
  }
}
// 第260轮：收藏/取消收藏（后端 POST/DELETE /api/music/favorites，参数 trackId）
async function toggleFavorite(trackId, btn) {
  const isFav = btn && btn.getAttribute("data-fav") === "1";
  const { resp } = isFav
    ? await api("/api/music/favorites/" + encodeURIComponent(trackId), { method: "DELETE" })
    : await api("/api/music/favorites", { method: "POST", body: JSON.stringify({ trackId: trackId }) });
  if (resp.ok) {
    if (btn) { btn.setAttribute("data-fav", isFav ? "0" : "1"); btn.textContent = isFav ? T("收藏") : T("已收藏"); }
    toast(isFav ? T("已取消收藏") : T("已收藏"));
  } else { toast(T("操作失败 (HTTP ") + resp.status + ")", false); }
}
// 第260轮：把曲目加入歌单（列出用户歌单供选择）
async function addToPlaylist(trackId) {
  const { resp, body } = await api("/api/music/playlists");
  if (!resp.ok) { toast(T("歌单加载失败"), false); return; }
  const pls = (body.data || []);
  if (!pls.length) { toast(T("还没有歌单，请先到音乐管理页创建"), false); return; }
  const names = pls.map(p => p.name).join("\n");
  const pick = prompt(T("选择要加入的歌单（输入名称）：") + "\n" + names, pls[0].name);
  if (pick == null) return;
  const hit = pls.find(p => p.name === pick.trim());
  if (!hit) { toast(T("歌单不存在"), false); return; }
  const r2 = await api("/api/music/playlists/" + hit.id + "/tracks", { method: "POST", body: JSON.stringify({ trackId: trackId }) });
  toast(r2.resp.ok ? T("已加入歌单「") + hit.name + T("」") : T("加入失败 (HTTP ") + r2.resp.status + ")", r2.resp.ok);
  if (r2.resp.ok) loadPlaylistManage();
}

async function uploadMusic() {
  const input = $("musicFile");
  const files = Array.from((input && input.files) || []);
  if (!files.length) { $("musicUpMsg").textContent = T("请先选择音频文件"); return; }
  const artist = $("musicArtist").value.trim();
  const album = $("musicAlbum").value.trim();
  let ok = 0, fail = 0;
  for (let i = 0; i < files.length; i++) {
    const f = files[i];
    $("musicUpMsg").textContent = T("上传中 ") + (i + 1) + "/" + files.length + "：" + f.name;
    try {
      const bytes = new Uint8Array(await f.arrayBuffer());
      const resp = await fetch("/api/music/upload?filename=" + encodeURIComponent(f.name)
        + (artist ? "&artist=" + encodeURIComponent(artist) : "")
        + (album ? "&album=" + encodeURIComponent(album) : ""),
        { method: "POST", headers: { "Content-Type": "application/octet-stream", "Authorization": "Bearer " + token }, body: bytes });
      resp.ok ? ok++ : fail++;
    } catch (e) { fail++; }
  }
  $("musicUpMsg").textContent = T("上传完成：") + ok + T(" 成功") + (fail ? "，" + fail + T(" 失败") : "");
  toast(T("曲目上传完成：") + ok + T(" 个成功"), fail === 0);
  if (ok) { input.value = ""; loadMusic(); }
}

async function scanMusic() {
  $("musicMsg").textContent = T("扫描中…");
  const { resp, body } = await api("/api/music/scan", { method: "POST" });
  if (resp.ok) {
    const added = body.data && body.data.added || 0, refreshed = body.data && body.data.refreshed || 0;
    $("musicMsg").textContent = T("扫描完成：新增 ") + added + T(" / 刷新 ") + refreshed;
    toast(T("音乐库扫描完成：新增 ") + added);
    loadMusic();
  } else {
    $("musicMsg").textContent = T("扫描失败 (HTTP ") + resp.status + ")";
    toast(T("音乐库扫描失败"), false);
  }
}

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
      if (!confirm(T("确认删除曲目「") + (title || id) + T("」？"))) return;
      const r = await api("/api/music/tracks/" + encodeURIComponent(id), { method: "DELETE" });
      if (r.resp.ok) { toast(T("已删除曲目：") + (title || id)); loadMusic(); }
      else toast(T("删除失败 (HTTP ") + r.resp.status + ")", false);
    };
    window.__delBook = async function (id, title) {
      if (!confirm(T("确认删除书籍「") + (title || id) + T("」？"))) return;
      const r = await api("/api/books/" + encodeURIComponent(id), { method: "DELETE" });
      if (r.resp.ok) { toast(T("已删除书籍：") + (title || id)); loadShelf(); }
      else toast(T("删除失败 (HTTP ") + r.resp.status + ")", false);
    };
    window.__delDoc = async function (id, title) {
      if (!confirm(T("确认删除文档「") + (title || id) + T("」？"))) return;
      const r = await api("/api/docs/" + encodeURIComponent(id), { method: "DELETE" });
      if (r.resp.ok) { toast(T("已删除文档：") + (title || id)); loadDocs(); if (!$("docsManage").classList.contains("hide")) loadDocManage(); }
      else toast(T("删除失败 (HTTP ") + r.resp.status + ")", false);
    };

    window.__delLibrary = async function (id, name) {
      if (!confirm(T("确认删除媒体库「") + (name || id) + T("」？库内有条目时会被拒绝。"))) return;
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
let videoPage = 1;
const VIDEO_PAGE_SIZE = 20;
let VIDEO_FACETS = [];
async function loadVideoFacets() {
  try {
    const { resp, body } = await api("/api/tax/video/dimensions");
    if (!resp.ok) return;
    const dims = body.data || [];
    VIDEO_FACETS = [];
    for (const d of dims) {
      const r2 = await api("/api/tax/video/dimensions/" + d.id + "/nodes");
      VIDEO_FACETS.push({ id: d.id, name: d.name, nodes: (r2.resp.ok ? r2.body.data : []) || [] });
    }
  } catch (e) { VIDEO_FACETS = []; }
  const sel = $("videoFacetSel");
  if (sel) {
    const keep = sel.value;
    sel.innerHTML = '<option value="">' + T("全部属性") + '</option>';
    VIDEO_FACETS.forEach(f => {
      if (!f.nodes.length) return;
      const og = document.createElement("optgroup");
      og.label = f.name;
      f.nodes.forEach(n => {
        const o = document.createElement("option");
        o.value = n.id; o.textContent = n.name;
        og.appendChild(o);
      });
      sel.appendChild(og);
    });
    sel.value = keep;
  }
  renderVideoFacetManage();
}
function renderVideoFacetManage() {
  const box = $("videoFacetManage");
  if (!box) return;
  box.innerHTML = "";
  VIDEO_FACETS.forEach(f => {
    const row = document.createElement("div");
    row.className = "cm-row";
    const name = document.createElement("span");
    name.className = "cm-name";
    name.textContent = f.name + "（" + f.nodes.length + "）";
    const ops = document.createElement("span");
    ops.className = "cm-ops";
    ops.appendChild(mkGhostSm(T("＋值"), () => {
      const name2 = prompt(T("在「") + f.name + T("」下新增属性值："), "");
      if (name2 == null) return;
      const t = name2.trim();
      if (!t) { toast(T("名称不能为空"), false); return; }
      api("/api/tax/video/dimensions/" + f.id + "/nodes", { method: "POST", body: JSON.stringify({ name: t }) })
        .then(({ resp, body }) => {
          if (resp.ok) { toast(T("已新增：") + t); loadVideoFacets(); }
          else toast((body.message || T("创建失败")) + " (HTTP " + resp.status + ")", false);
        });
    }));
    f.nodes.forEach(n => {
      ops.appendChild(mkGhostSm(n.name + " ×", () => {
        if (!confirm(T("删除属性值「") + n.name + T("」？关联不删除条目本身。"))) return;
        api("/api/tax/video/dimensions/" + f.id + "/nodes/" + n.id, { method: "DELETE" })
          .then(({ resp, body }) => {
            if (resp.ok || resp.status === 204) { toast(T("已删除：") + n.name); loadVideoFacets(); }
            else toast((body.message || T("删除失败")) + " (HTTP " + resp.status + ")", false);
          });
      }));
    });
    row.appendChild(name); row.appendChild(ops);
    box.appendChild(row);
  });
  if (!VIDEO_FACETS.length) box.innerHTML = T("<div class='empty'>暂无属性维度，先创建一个（如：类型 / 地区 / 年代）</div>");
}
async function createVideoDimension() {
  const name = ($("videoDimName") ? $("videoDimName").value : "").trim();
  if (!name) { toast(T("请填写维度名"), false); return; }
  const { resp, body } = await api("/api/tax/video/dimensions", { method: "POST", body: JSON.stringify({ name: name }) });
  if (resp.ok) { if ($("videoDimName")) $("videoDimName").value = ""; toast(T("维度已创建：") + name); loadVideoFacets(); }
  else toast((body.message || T("创建失败")) + " (HTTP " + resp.status + ")", false);
}
function loadVideoItems() {
  const libId = videoLibFilterId;
  const facet = $("videoFacetSel") ? $("videoFacetSel").value : "";
  const url = "/api/media?size=" + VIDEO_PAGE_SIZE + "&page=" + videoPage + (libId ? "&library_id=" + encodeURIComponent(libId) : "") + (facet ? "&node=" + encodeURIComponent(facet) : "");
  return api(url).then(({ resp, body }) => {
    const t = $("videoItemTable");
    t.querySelector("tbody").innerHTML = "";
    if (!resp.ok) { failMsg($("videoMsg"), "条目加载失败 (HTTP " + resp.status + ")", loadVideoItems); return; }
    const items = body && body.items || [];
    items.forEach(m => {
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
      const a = document.createElement("a"); a.href = "/?item=" + encodeURIComponent(m.id); a.target = "_blank"; a.rel = "noopener";
      const tbtn = mkGhostSm(T("属性 ▾"), () => openTaxPanel("video", m.id));
      tdOp.appendChild(tbtn);
      a.textContent = T("播放");
      const sel = document.createElement("select");
      sel.className = "btn-sm"; sel.style.marginLeft = "6px";
      const def = document.createElement("option"); def.value = ""; def.textContent = T("移入库 ▾");
      sel.appendChild(def);
      const libs = videoLibCache || [];
      libs.forEach(lib => {
        if (lib.id === m.libraryId) return;
        const o = document.createElement("option"); o.value = lib.id; o.textContent = lib.name || lib.id;
        sel.appendChild(o);
      });
      sel.onchange = () => { if (sel.value) assignMediaItem(m.id, sel.value); };
      tdOp.appendChild(a);
      tdOp.appendChild(mkGhostSm(T("属性 ▾"), () => openTaxPanel("video", m.id))); tdOp.appendChild(sel);
      tr.appendChild(tdPoster); tr.appendChild(tdTitle); tr.appendChild(tdLib); tr.appendChild(tdType); tr.appendChild(tdSize); tr.appendChild(tdOp);
      t.querySelector("tbody").appendChild(tr);
    });
    const zero = items.length === 0 && !!libId;
    $("videoItemEmpty").classList.toggle("hide", items.length > 0 || zero);
    $("videoItemZero").classList.toggle("hide", !zero);
    const total = body && body.total || 0;
    const pages = Math.max(1, Math.ceil(total / VIDEO_PAGE_SIZE));
    $("videoPageInfo").textContent = T("第 ") + videoPage + " / " + pages + T(" 页 · 共 ") + total + T(" 条");
    $("videoPrev").disabled = videoPage <= 1;
    $("videoNext").disabled = videoPage >= pages;
  });
}
async function assignMediaItem(id, libraryId) {
  const { resp, body } = await api("/api/media/" + id + "/assign", { method: "POST", body: JSON.stringify({ library_id: libraryId }) });
  if (resp.ok) { toast(T("已移入库")); loadVideoItems(); }
  else { toast(T("移入库失败：") + (body.message || "HTTP " + resp.status), false); loadVideoItems(); }
}
function loadVideo() {
  markVideoSub("items");
  renderDomainStats("videoStats", DOMAIN_STATS.video.specs, DOMAIN_STATS.video.extras);
  loadVideoFacets();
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
    videoPage = 1;
    loadVideoItems();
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
}async function loadMyTranscodeTasks() {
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
  if (!confirm(T("确认取消转码任务 ") + id + T("？进行中的转码将中止。"))) return;
  const { resp } = await api("/api/transcode/" + encodeURIComponent(id), { method: "DELETE" });
  if (resp.ok) { toast(T("已请求取消任务")); queryTranscode(); }
  else { $("tcMsg").textContent = T("取消失败 (HTTP ") + resp.status + ")"; }
}
/* usability-audit P2：播放历史接统一分页助手（limit 累加形态）。 */
const historyPager = makePager({
  url: "/api/playback/history", size: 50, mode: "limit", button: "historyMore", info: "historyPageInfo",
  onError: (resp, body) => { failMsg($("historyMsg"), "历史加载失败 (HTTP " + resp.status + ")", loadPlaybackHistory); },
  render: (rows, reset) => {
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
  const newName = window.prompt(T("新名称"), cur ? cur.name : "");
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
  if (!window.confirm(msg)) return;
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
  const name = prompt(T("把所选 ") + photoSelSet.size + T(" 张加入相册（输入相册名）："), "");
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
  const name = prompt(T("把所选 ") + photoSelSet.size + T(" 张移动到分类（输入分类名）："), "");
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
  if (!confirm(T("确认删除所选 ") + photoSelSet.size + T(" 张照片？此操作不可恢复。"))) return;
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
  markPhotoSub("browse");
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
function mkGhostSm(label, fn) {
  const b = document.createElement("button");
  b.type = "button"; b.className = "btn ghost btn-sm"; b.textContent = label; b.onclick = fn;
  return b;
}
async function loadCategoryManage() {
  const { resp, body } = await api("/api/vision/categories");
  const box = $("catManageTree");
  box.innerHTML = "";
  if (!resp.ok) { $("catMsg").textContent = T("分类加载失败 (HTTP ") + resp.status + ")"; return; }
  renderCatManageTree(box, buildCategoryTree(body.data || []), 0);
  if (!box.children.length) box.innerHTML = T("<div class='empty'>暂无分类，先创建一个顶级分类</div>");
}
function renderCatManageTree(box, nodes, depth) {
  (nodes || []).forEach(c => {
    const row = document.createElement("div");
    row.className = "cm-row";
    row.style.paddingLeft = (depth * 18) + "px";
    const name = document.createElement("span");
    name.className = "cm-name";
    name.textContent = c.name || "-";
    const cnt = document.createElement("span");
    cnt.className = "cat-cnt";
    cnt.textContent = " (" + (c.photoCount || 0) + T(" 张)");
    name.appendChild(cnt);
    const ops = document.createElement("span");
    ops.className = "cm-ops";
    ops.appendChild(mkGhostSm(T("＋子分类"), () => createSubCategory(c.id, c.name)));
    ops.appendChild(mkGhostSm(T("改名"), () => renameCategory(c.id, c.name)));
    ops.appendChild(mkGhostSm(T("删除"), () => deleteCategory(c.id, c.name)));
    row.appendChild(name); row.appendChild(ops);
    box.appendChild(row);
    if (c.children && c.children.length) renderCatManageTree(box, c.children, depth + 1);
  });
}
async function createSubCategory(parentId, parentName, parentAlbumId) {
  const name = prompt(T("在「") + parentName + T("」下新建子分类："), "");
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
  const name = prompt(T("重命名分类："), oldName || "");
  if (name == null) return;
  const trimmed = name.trim();
  if (!trimmed) { toast(T("分类名不能为空")); return; }
  const { resp, body } = await api("/api/vision/categories/" + encodeURIComponent(id), { method: "PUT", body: JSON.stringify({ name: trimmed }) });
  if (resp.ok) { toast(T("已重命名：") + trimmed); loadCategoryManage(); refreshPhotoFilters(); }
  else { $("catMsg").textContent = (body.message || T("重命名失败")) + " (HTTP " + resp.status + ")"; }
}
async function deleteCategory(id, name) {
  if (!confirm(T("删除分类「") + (name || id) + T("」？该分类下的照片将失去该分类标记。"))) return;
  const { resp, body } = await api("/api/vision/categories/" + encodeURIComponent(id), { method: "DELETE" });
  if (resp.ok || resp.status === 204) { toast(T("分类已删除：") + (name || id)); loadCategoryManage(); refreshPhotoFilters(); }
  else { $("catMsg").textContent = (body.message || T("删除失败")) + " (HTTP " + resp.status + ")"; }
}
async function markPhotoSub(sub) {
  document.querySelectorAll("#photoSubnav button").forEach(b =>
    b.classList.toggle("active", b.getAttribute("data-view") === sub));
  $("photoBrowse").classList.toggle("hide", sub !== "browse");
  $("photoManage").classList.toggle("hide", sub !== "manage");
  if (sub === "manage") { loadCategoryManage(); loadAlbumStorageOptions(); loadAlbums(); }
  else { loadAlbums(); }
}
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
let ALBUMS_CACHE = [];
async function loadAlbums() {
  const { resp, body } = await api("/api/vision/albums");
  const list = $("albumManageList");
  list.innerHTML = "";
  if (!resp.ok) {
    failMsg($("photoMsg"), "相册加载失败 (HTTP " + resp.status + ")", loadAlbums);
    list.innerHTML = T("<div class='empty'>相册加载失败，请重试</div>");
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
  for (const a of ALBUMS_CACHE) {
    const row = document.createElement("div");
    row.className = "cm-row";
    const name = document.createElement("span");
    name.className = "cm-name";
    name.textContent = a.name || "-";
    const cnt = document.createElement("span");
    cnt.className = "cat-cnt";
    let count = 0;
    try { const r2 = await albumPhotosApi(a.id); if (r2.resp.ok) count = Array.isArray(r2.body.data) ? r2.body.data.length : 0; } catch (e) {}
    cnt.textContent = " (" + count + T(" 张)");
    name.appendChild(cnt);
    // 第238轮：已加锁相册行内显示 🔒
    if (a.passwordEnabled) {
      const lock = document.createElement("span");
      lock.className = "cat-cnt"; lock.title = T("已设置口令"); lock.textContent = " \ud83d\udd12";
      name.appendChild(lock);
    }
    const ops = document.createElement("span");
    ops.className = "cm-ops";
    ops.appendChild(mkGhostSm(T("查看"), () => viewAlbum(a.id)));
    ops.appendChild(mkGhostSm(T("改名"), () => renameAlbumUi(a.id, a.name)));
    ops.appendChild(mkGhostSm(a.passwordEnabled ? T("改密") : T("设密"), () => openAlbumPw("set", a.id, a.name)));
    if (a.passwordEnabled) ops.appendChild(mkGhostSm(T("取消密码"), () => openAlbumPw("clear", a.id, a.name)));
    ops.appendChild(mkGhostSm(T("删除"), () => deleteAlbumUi(a.id, a.name)));
    row.appendChild(name); row.appendChild(ops);
    list.appendChild(row);
  }
  if (!ALBUMS_CACHE.length) list.innerHTML = T("<div class='empty'>暂无相册，先创建一个</div>");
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

function openAlbumPw(mode, id, name) {
  ALBUM_PW_MODE = mode; ALBUM_PW_TARGET = id;
  const input = $("albumPwInput"), msg = $("albumPwMsg"), hint = $("albumPwHint"), title = $("albumPwTitle");
  if (!input) return;
  input.value = ""; if (msg) msg.textContent = "";
  if (hint) hint.textContent = mode === "unlock"
    ? ("相册「" + (name || id) + "」已加锁，输入口令解锁后查看（本次会话内有效 8 小时）")
    : (mode === "set" ? ("为相册「" + (name || id) + "」设置口令（6-128 位；设密后查看需先解锁）") : ("取消相册「" + (name || id) + "」的口令？取消后无需解锁即可查看"));
  if (title) title.textContent = mode === "unlock" ? T("解锁相册") : (mode === "set" ? T("设置相册口令") : T("取消相册口令"));
  $("albumPwModal").classList.remove("hide");
  input.focus();
}

function closeAlbumPw() {
  const m = $("albumPwModal");
  if (m) m.classList.add("hide");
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
(function bindAlbumPwModal() {
  function ready(fn) {
    if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", fn);
    else fn();
  }
  ready(function () {
    loadAlbumTokens();
    const ok = $("albumPwOk"), cancel = $("albumPwCancel"), input = $("albumPwInput");
    if (ok) ok.onclick = submitAlbumPw;
    if (cancel) cancel.onclick = closeAlbumPw;
    if (input) input.addEventListener("keydown", (ev) => { if (ev.key === "Enter") submitAlbumPw(); });
    const mask = $("albumPwModal");
    if (mask) mask.addEventListener("click", (ev) => { if (ev.target === mask) closeAlbumPw(); });
    document.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape" && mask && !mask.classList.contains("hide")) closeAlbumPw();
    });
  });
})();
function viewAlbum(id) {
  const sel = $("albumFilter");
  if (sel) sel.value = id;
  loadPhotos();
}
async function renameAlbumUi(id, oldName) {
  const name = prompt(T("重命名相册："), oldName || "");
  if (name == null) return;
  const t = name.trim();
  if (!t) { toast(T("相册名不能为空"), false); return; }
  const { resp, body } = await api("/api/vision/albums/" + encodeURIComponent(id), { method: "PUT", body: JSON.stringify({ name: t }) });
  if (resp.ok) { toast(T("相册已重命名：") + t); loadAlbums(); }
  else { $("uploadMsg").textContent = (body.message || T("重命名失败")) + " (HTTP " + resp.status + ")"; }
}
async function deleteAlbumUi(id, name) {
  if (!confirm(T("删除相册「") + (name || id) + T("」？照片本身不会被删除。"))) return;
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

// 第233轮：把存储配置填进相册创建表单（non-admin 时静默不可用，不阻塞相册创建）
// 第234轮：通用存储选项填充（相册/媒体库/卡组共用；non-admin 静默降级）
async function fillStorageSelect(selId) {
  const sel = $(selId);
  if (!sel) return;
  const keep = sel.value;
  sel.innerHTML = '<option value="">' + T("默认存储（继承全局/域配置）") + '</option>';
  try {
    const res = await api("/api/storage/profiles");
    for (const p of (res.body && res.body.profiles) || []) {
      if (!p.enabled) continue;
      const o = document.createElement("option");
      o.value = p.id;
      o.textContent = p.name + "（" + (p.scope === "global" ? T("全局") : (p.scope || "").replace("domain:", "") + T("域")) + " · " + (p.bucket || "") + "）";
      sel.appendChild(o);
    }
    if (keep) sel.value = keep;
  } catch (e) { /* 非管理员：仅默认项 */ }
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
  const name = prompt(T("加入相册（输入相册名）："), "");
  if (name == null) return;
  const trimmed = name.trim();
  if (!trimmed) { toast(T("相册名不能为空"), false); return; }
  const hit = ALBUMS_CACHE.find(a => (a.name || "").trim() === trimmed);
  if (!hit) { $("photoMsg").textContent = T("没有叫「") + trimmed + T("」的相册（可在「管理」页创建）"); toast(T("相册不存在"), false); return; }
  const { resp } = await api("/api/vision/albums/" + hit.id + "/photos", { method: "POST", body: JSON.stringify({ photoId }) });
  if (resp.ok) { $("photoMsg").textContent = T("已加入相册「") + hit.name + "」"; toast(T("已加入相册「") + hit.name + "」"); }
  else { $("photoMsg").textContent = T("加入失败 (HTTP ") + resp.status + ")"; toast(T("加入相册失败"), false); }
}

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
  const name = prompt(T("重命名分类："), oldName || "");
  if (name == null) return;
  const trimmed = name.trim();
  if (!trimmed) { toast(T("分类名不能为空")); return; }
  const { resp, body } = await api("/api/books/categories/tree/" + encodeURIComponent(id), { method: "PUT", body: JSON.stringify({ name: trimmed }) });
  if (resp.ok) { toast(T("已重命名：") + trimmed); loadBookCatManage(); renderBookCatFilter(); }
  else { $("bookCatMsg").textContent = (body.message || T("重命名失败")) + " (HTTP " + resp.status + ")"; }
}
async function deleteBookCat(id, name) {
  if (!confirm(T("删除分类「") + (name || id) + T("」？该分类下的书籍将失去该分类标记。"))) return;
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
let currentBook = null;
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
function markBooksSub(sub) {
  document.querySelectorAll("#booksSubnav button").forEach(b =>
    b.classList.toggle("active", b.getAttribute("data-view") === sub));
  $("booksBrowse").classList.toggle("hide", sub !== "browse");
  $("booksManage").classList.toggle("hide", sub !== "manage");
  // 第250轮·审计实证：原代码只填存储下拉，从不调 loadBookCatManage → 分类管理表永远空板
  if (sub === "manage") { fillStorageSelect("catStorage"); loadBookCatManage(); loadBookFacets(); }
}
async function loadShelf() {
let BOOK_FACETS = [];
async function loadBookFacets() {
  try {
    const { resp, body } = await api("/api/tax/book/dimensions");
    if (!resp.ok) return;
    const dims = body.data || [];
    BOOK_FACETS = [];
    for (const d of dims) {
      const r2 = await api("/api/tax/book/dimensions/" + d.id + "/nodes");
      BOOK_FACETS.push({ id: d.id, name: d.name, nodes: (r2.resp.ok ? r2.body.data : []) || [] });
    }
  } catch (e) { BOOK_FACETS = []; }
  const sel = $("bookFacetSel");
  if (sel) {
    const keep = sel.value;
    sel.innerHTML = '<option value="">' + T("全部属性") + '</option>';
    BOOK_FACETS.forEach(f => {
      if (!f.nodes.length) return;
      const og = document.createElement("optgroup");
      og.label = f.name;
      f.nodes.forEach(n => {
        const o = document.createElement("option");
        o.value = n.id; o.textContent = n.name;
        og.appendChild(o);
      });
      sel.appendChild(og);
    });
    sel.value = keep;
  }
  renderBookFacetManage();
}
function renderBookFacetManage() {
  const box = $("bookFacetManage");
  if (!box) return;
  box.innerHTML = "";
  BOOK_FACETS.forEach(f => {
    const row = document.createElement("div");
    row.className = "cm-row";
    const name = document.createElement("span");
    name.className = "cm-name";
    name.textContent = f.name + "（" + f.nodes.length + "）";
    const ops = document.createElement("span");
    ops.className = "cm-ops";
    ops.appendChild(mkGhostSm(T("＋值"), () => {
      const name2 = prompt(T("在「") + f.name + T("」下新增属性值："), "");
      if (name2 == null) return;
      const t = name2.trim();
      if (!t) { toast(T("名称不能为空"), false); return; }
      api("/api/tax/book/dimensions/" + f.id + "/nodes", { method: "POST", body: JSON.stringify({ name: t }) })
        .then(({ resp, body }) => {
          if (resp.ok) { toast(T("已新增：") + t); loadBookFacets(); }
          else toast((body.message || T("创建失败")) + " (HTTP " + resp.status + ")", false);
        });
    }));
    f.nodes.forEach(n => {
      ops.appendChild(mkGhostSm(n.name + " ×", () => {
        if (!confirm(T("删除属性值「") + n.name + T("」？关联不删除书籍本身。"))) return;
        api("/api/tax/book/dimensions/" + f.id + "/nodes/" + n.id, { method: "DELETE" })
          .then(({ resp, body }) => {
            if (resp.ok || resp.status === 204) { toast(T("已删除：") + n.name); loadBookFacets(); }
            else toast((body.message || T("删除失败")) + " (HTTP " + resp.status + ")", false);
          });
      }));
    });
    row.appendChild(name); row.appendChild(ops);
    box.appendChild(row);
  });
  if (!BOOK_FACETS.length) box.innerHTML = T("<div class='empty'>暂无属性维度，先创建一个（如：系列 / 出版社 / 语言）</div>");
}
async function createBookDimension() {
  const name = ($("bookDimName") ? $("bookDimName").value : "").trim();
  if (!name) { toast(T("请填写维度名"), false); return; }
  const { resp, body } = await api("/api/tax/book/dimensions", { method: "POST", body: JSON.stringify({ name: name }) });
  if (resp.ok) { if ($("bookDimName")) $("bookDimName").value = ""; toast(T("维度已创建：") + name); loadBookFacets(); }
  else toast((body.message || T("创建失败")) + " (HTTP " + resp.status + ")", false);
}
  markBooksSub("browse");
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
async function openReader(b) {
  currentBook = b;
  epubRendition = null;
  epubFontPct = 120;
  const ctl0 = $("epubCtl"); if (ctl0) ctl0.classList.add("hide");
  location.hash = "#reader";
  show("reader");
  $("readerTitle").textContent = b.title + (b.author ? " · " + b.author : "");
  // 2026-12-15：网页侧阅读改走同源转发 /content——dev01 实测 RustFS 对 presign 直链不回 CORS 头，
  // epub.js 的 XHR 跨源被浏览器拦截（audio/img/iframe 类标签不受限，故其余域无感）。
  // 2026-12-16：EPUB 不再走 blob URL——全站 CSP connect-src 'self' 不含 blob:，Chromium 对
  // blob: 的 fetch/XHR 一律拦截（对照实证：同一 blob 在 about:blank 可 fetch、/console 被拒），
  // epub.js 解包永远不完成（book 不 archived、无 iframe、无报错）。改为把 Blob 直接交给
  // ePub()：非字符串输入走 openEpub 分支，JSZip.loadAsync 原生吃 Blob，已实测渲染成功。
  // iframe src=blob 不受该 CSP 拦截（对照实证 onload 正常），PDF 路径保留 blob URL。
  let url = "";
  let epubContent = null;
  try {
    const cr = await fetch("/api/books/" + b.id + "/content", { headers: { Authorization: "Bearer " + token } });
    if (!cr.ok) { $("readerMsg").textContent = T("取阅读内容失败 (HTTP ") + cr.status + ")"; return; }
    const blob = await cr.blob();
    if (b.format === "pdf") {
      if (readerBlobUrl) { try { URL.revokeObjectURL(readerBlobUrl); } catch (e) {} }
      readerBlobUrl = URL.createObjectURL(blob);
      url = readerBlobUrl;
    } else {
      epubContent = blob;
    }
  } catch (err) { $("readerMsg").textContent = T("取阅读内容失败"); return; }
  const prog = await api("/api/books/" + b.id + "/progress");
  const saved = prog.body.data || {};
  // 第251轮：有书打开时隐藏空态引导
  const rEmpty = $("readerEmpty");
  if (rEmpty) rEmpty.classList.add("hide");
  $("pdfArea").classList.toggle("hide", b.format !== "pdf");
  $("epubArea").classList.toggle("hide", b.format !== "epub");
  if (b.format === "pdf") {
    const pct = Number(saved.percent) || 0;
    $("pdfFrame").src = url + "#page=1";
    $("readerMsg").textContent = pct > 0
      ? "已记录进度 " + pct + "%（PDF 页码跟踪待支持，本次从第 1 页打开）"
      : "";
    reportProgress(String(pct), pct);
  } else {
    renderEpub(epubContent, saved.position, saved.percent || 0);
  }
}
let epubBook = null;
let readerBlobUrl = ""; // PDF blob URL 生命周期（重开时回收）；EPUB 直传 Blob 不建 URL（2026-12-16 CSP 根因）
function renderEpub(content, cfi, percent) {
  // 2026-12-16：epub.js 为 UMD 构建，解包 EPUB 依赖外部 JSZip——缺 JSZip 时静默解包失败
  //（book.loaded 解析但 archive/package 为 null、无 iframe，阅读器白屏）。先加载 JSZip 再加载 epub.js。
  if (!window.JSZip) {
    const sj = document.createElement("script");
    sj.src = "/console/jszip.min.js";
    sj.onload = () => renderEpub(content, cfi, percent);
    sj.onerror = () => { $("readerMsg").textContent = T("阅读器组件加载失败，请刷新重试"); };
    document.head.appendChild(sj);
    return;
  }
  if (!window.ePub) {
    const s = document.createElement("script");
    s.src = "/console/epub.min.js";
    s.onload = () => renderEpub(content, cfi, percent);
    s.onerror = () => { $("readerMsg").textContent = T("阅读器组件加载失败，请刷新重试"); };
    document.head.appendChild(s);
    return;
  }
  if (epubBook) { try { epubBook.destroy(); } catch (e) {} }
  $("epubViewer").innerHTML = "";
  epubBook = ePub(content); // Blob 直传：非字符串输入走 openEpub，绕开 blob: URL 被 CSP 拦截的问题
  const rendition = epubBook.renderTo("epubViewer", { width: "100%", height: "100%" });
  epubRendition = rendition;
  const ctl = $("epubCtl"); if (ctl) ctl.classList.remove("hide");
  epubFontApply();
  if (cfi) rendition.display(cfi); else rendition.display();
  // 2026-12-16：进度百分比取自 locations.percentageFromLocation——locations 未生成时 total=0
  // 恒返 0（实证：跨章翻页百分比仍 0%，而 CFI 位置在变）。首次 relocated 时 spine 已就绪，
  // 由此触发生成（750 字符/段）；生成完成后回填当前页进度，其后翻页 relocated 自带真实百分比。
  let locationsReady = false;
  let lastCfi = "";
  rendition.on("relocated", loc => {
    lastCfi = loc.start.cfi;
    const pct = Math.round((loc.start.percentage || 0) * 100);
    $("readerMsg").textContent = T("进度 ") + pct + "%";
    reportProgress(loc.start.cfi, pct);
    if (!locationsReady) {
      locationsReady = true;
      try {
        epubBook.locations.generate(750).then(() => {
          try {
            const p2 = Math.round((epubBook.locations.percentageFromCfi(lastCfi) || 0) * 100);
            $("readerMsg").textContent = T("进度 ") + p2 + "%";
            reportProgress(lastCfi, p2);
          } catch (e) {}
        }).catch(() => {});
      } catch (e) {}
    }
  });
}
function reportProgress(position, percent) {
  if (!currentBook) return;
  api("/api/books/" + currentBook.id + "/progress", {
    method: "PUT", body: JSON.stringify({ position: String(position), percent: percent })
  });
}

/* ===== 学习（LE）===== */
let learnDecks = [];
let deckFilterId = "";

/* 第237轮：卡组入侧栏（两级树推广 learn）——渲染 + 点选筛选复习队列 */
function renderDeckSidebar(decks, dueByDeck) {
  const box = $("deckTreeBody");
  if (!box) return;
  box.innerHTML = "";
  (decks || []).forEach(d => {
    const b = document.createElement("button");
    b.type = "button"; b.className = "cat-node";
    b.setAttribute("data-act", "deck-pick"); b.setAttribute("data-id", d.id);
    b.textContent = d.name || "-";
    const cnt = document.createElement("span");
    cnt.className = "cat-cnt";
    const due = dueByDeck && dueByDeck[d.id] ? dueByDeck[d.id] : 0;
    cnt.textContent = " (" + due + T(" 待复习)");
    b.appendChild(cnt);
    if (String(d.id) === String(deckFilterId)) b.classList.add("active");
    box.appendChild(b);
  });
  if (!(decks || []).length) {
    const e = document.createElement("div");
    e.className = "msg"; e.style.padding = "4px 6px";
    e.textContent = T("暂无卡组（管理页可建）");
    box.appendChild(e);
  }
}

function pickDeck(id) {
  deckFilterId = id || "";
  document.querySelectorAll("#deckTreeBody .cat-node").forEach(b =>
    b.classList.toggle("active", (b.getAttribute("data-id") || "") === deckFilterId));
  const head = document.querySelector("#deckTree .cat-root");
  if (head) head.classList.toggle("active", !deckFilterId);
  // 组内筛选：复习队列按卡组过滤
  renderDue();
  const nm = (learnDecks || []).find(d => String(d.id) === String(deckFilterId));
  const box = $("dueBox");
  if (box && dueCards.length === 0) box.textContent = deckFilterId
    ? ("到期卡片：0 张" + (nm ? ("（卡组「" + nm.name + "」内无到期卡片）") : ""))
    : "到期卡片：0 张";
}

function renderDue() {
  const list = deckFilterId ? dueCards.filter(c => String(c.deckId) === String(deckFilterId)) : dueCards;
  const box = $("dueBox");
  if (box) box.textContent = T("到期卡片：") + list.length + T(" 张");
  dueIndex = 0;
  revealBack = false;
  nextDueCard();
}
let dueCards = [];
let dueIndex = 0;
let revealBack = false;
function markLearnSub(sub) {
  document.querySelectorAll("#learnSubnav button").forEach(b =>
    b.classList.toggle("active", b.getAttribute("data-view") === sub));
  $("learnBrowse").classList.toggle("hide", sub !== "browse");
  $("learnManage").classList.toggle("hide", sub !== "manage");
  if (sub === "manage") fillStorageSelect("deckStorage");
}
async function loadLearn() {
  markLearnSub("browse");
  renderDomainStats("learnStats", DOMAIN_STATS.learn.specs, DOMAIN_STATS.learn.extras);
  const { resp, body } = await api("/api/learn/decks");
  const tbody = $("deckTable").querySelector("tbody");
  tbody.innerHTML = "";
  learnDecks = resp.ok ? (body.data || []) : [];
  learnDecks.forEach(d => {
    const tr = document.createElement("tr");
    tr.innerHTML = "<td>" + esc(d.name) + "</td><td class='c-count'>…</td><td class='c-due'>…</td>";
    const td = document.createElement("td");
    const del = document.createElement("button");
    del.className = "btn danger btn-sm";
    del.textContent = T("删除");
    del.onclick = async () => {
      if (!confirm(T("确认删除卡组「") + d.name + T("」？其下卡片将一并删除。"))) return;
      const { resp } = await api("/api/learn/decks/" + d.id, { method: "DELETE" });
      if (resp.ok) { toast(T("卡组已删除：") + d.name); loadLearn(); }
      else { toast(T("删除卡组失败 (HTTP ") + resp.status + ")", false); }
    };
    td.appendChild(del);
    tr.appendChild(td);
    tbody.appendChild(tr);
  });
  $("deckEmpty").classList.toggle("hide", learnDecks.length > 0);
  // 2026-12-16：瞬时失败重试一次——原先单次失败即静默置空 dueCards（CDP 实证：服务端队列
  // 有卡而 UI 显示「到期卡片：0 张」，重触发 loadLearn 即恢复），用户会看到假的「无卡可复习」。
  let { resp: r2, body: b2 } = await api("/api/learn/review");
  if (!r2.ok) {
    await new Promise(res => setTimeout(res, 800));
    ({ resp: r2, body: b2 } = await api("/api/learn/review"));
  }
  dueCards = r2.ok ? (b2.data && b2.data.items || []) : [];
  dueIndex = 0;
  const dueByDeck = {};
  // 第251轮·审计实证：原代码先 renderDeckSidebar 再填 dueByDeck → 侧栏「待复习」恒为 0，
  // 与主区「到期卡片：N 张」矛盾。调整顺序：先统计再渲染。
  dueCards.forEach(c => { if (c.deckId) dueByDeck[c.deckId] = (dueByDeck[c.deckId] || 0) + 1; });
  renderDeckSidebar(learnDecks, dueByDeck);
  const deckRows = $("deckTable").querySelectorAll("tbody tr");
  for (let i = 0; i < learnDecks.length; i++) {
    const tr = deckRows[i];
    if (!tr) continue;
    const due = dueByDeck[learnDecks[i].id] || 0;
    tr.querySelector(".c-due").textContent = due > 0 ? String(due) : "0";
    const { resp: rc, body: bcs } = await api("/api/learn/decks/" + learnDecks[i].id + "/cards");
    tr.querySelector(".c-count").textContent = rc.ok ? String((bcs.data || []).length) : "-";
  }
  nextDueCard();
  const { resp: r3, body: b3 } = await api("/api/learn/stats?days=7");
  const st = $("statsTable").querySelector("tbody");
  st.innerHTML = "";
  if (r3.ok) {
    const rows = b3.data && b3.data.items || [];
    const maxRev = Math.max(1, ...rows.map(r2 => Number(r2.reviews) || 0));
    rows.forEach(row => {
      const tr = document.createElement("tr");
      const w = Math.round((Number(row.reviews) || 0) / maxRev * 100);
      tr.innerHTML = "<td>" + row.day + "</td><td>" + row.reviews +
        "<span class=\"mini-bar\"><span class=\"fill\" style=\"width:" + w + "%\"></span></span>" +
        "</td><td>" + row.correct + "</td>";
      st.appendChild(tr);
    });
    if (!rows.length) st.innerHTML = T("<tr><td colspan='3' class='empty'>近 7 天暂无学习记录</td></tr>");
  }
}
function nextDueCard() {
  const dueBox = $("dueBox");
  // 第250轮·审计实证 bug：原代码只在「无到期卡片」分支更新 dueBox，
  // 有卡片时直接渲染复习区 → 标题下的「加载中…」永远不消失（判读实测残留）。
  if (dueIndex >= dueCards.length) {
    $("reviewArea").classList.add("hide");
    if (dueBox) dueBox.textContent = dueCards.length ? T("到期卡片：0 张（全部完成）") : T("到期卡片：0 张");
    return;
  }
  if (dueBox) dueBox.textContent = T("到期卡片：") + dueCards.length + T(" 张");
  const card = dueCards[dueIndex];
  $("reviewArea").classList.remove("hide");
  $("cardFront").textContent = card.front;
  $("cardBack").textContent = revealBack ? card.back : T("（点评级后显示背面）");
  const hint = $("reviewHint");
  if (hint) hint.textContent = revealBack
    ? T("答案已显示——按 1-4 评分（空格=正确）")
    : T("先回想答案：空格显示背面，或点任一级评");
}
async function gradeCard(grade) {
  if (dueIndex >= dueCards.length) return;
  const card = dueCards[dueIndex];
  if (!revealBack) { revealBack = true; $("cardBack").textContent = card.back; return; }
  const { resp, body } = await api("/api/learn/review/" + card.id, {
    method: "POST", body: JSON.stringify({ grade }) });
  if (resp.ok) {
    dueIndex++; revealBack = false;
    nextDueCard();
  const days = body.data && body.data.intervalDays != null ? body.data.intervalDays : "-";
  $("dueBox").textContent = T("剩余 ") + (dueCards.length - dueIndex) + T(" 张 · 下次间隔 ") + days + T(" 天");
  }
}
/* ===== 第235轮：歌单（music 域补 UI；后端 API 早有而界面缺失）===== */
async function createPlaylist() {
  const nameEl = $("playlistName");
  const name = nameEl ? nameEl.value.trim() : "";
  if (!name) { toast(T("请填写歌单名"), false); return; }
  const spEl = $("playlistStorage"), pfEl = $("playlistPrefix");
  const payload = { name };
  if (spEl && spEl.value) payload.storageProfileId = spEl.value;
  if (pfEl && pfEl.value.trim()) payload.storagePrefix = pfEl.value.trim();
  const { resp, body } = await api("/api/music/playlists", { method: "POST", body: JSON.stringify(payload) });
  if (resp.ok) { nameEl.value = ""; if (pfEl) pfEl.value = ""; toast(T("歌单已创建：") + name); loadPlaylistManage(); }
  else toast(T("创建歌单失败：") + (body.message || resp.status), false);
}

async function loadPlaylistManage() {
  const list = $("playlistManageList");
  if (!list) return;
  list.innerHTML = "";
  let res;
  try { res = await api("/api/music/playlists"); }
  catch (e) { list.innerHTML = "<div class=\"empty\">歌单加载失败</div>"; return; }
  const items = (res.body && (res.body.data || res.body.items)) || [];
  if (!items.length) { list.innerHTML = "<div class=\"empty\">暂无歌单</div>"; return; }
  for (const p of items) {
    const row = document.createElement("div");
    row.className = "cm-row";
    const nm = document.createElement("span");
    nm.className = "cm-name";
    nm.textContent = p.name || "-";
    if (p.storageProfileId) {
      const st = document.createElement("span");
      st.className = "cat-cnt"; st.title = "存储配置 ID：" + p.storageProfileId;
      st.textContent = T(" · 已指定存储");
      nm.appendChild(st);
    }
    const ops = document.createElement("span");
    ops.className = "cm-ops";
    ops.appendChild(mkGhostSm(T("删除"), () => deletePlaylistUi(p.id, p.name)));
    row.appendChild(nm); row.appendChild(ops);
    list.appendChild(row);
  }
}

async function deletePlaylistUi(id, name) {
  if (!confirm(T("确认删除歌单「") + (name || id) + T("」？（曲目不会被删）"))) return;
  const { resp } = await api("/api/music/playlists/" + id, { method: "DELETE" });
  toast(resp.ok ? T("歌单已删除") : T("删除失败"), resp.ok);
  if (resp.ok) loadPlaylistManage();
}
async function createDeck() {
  const name = $("deckName").value;
  if (!name) return;
  const spEl = $("deckStorage"), pfEl = $("deckPrefix");
  const payload = { name };
  if (spEl && spEl.value) payload.storageProfileId = spEl.value;
  if (pfEl && pfEl.value.trim()) payload.storagePrefix = pfEl.value.trim();
  const { resp } = await api("/api/learn/decks", { method: "POST", body: JSON.stringify(payload) });
  if (resp.ok) { $("deckName").value = ""; toast(T("卡组已创建：") + name); loadLearn(); }
  else toast(T("创建卡组失败"), false);
}

/* ===== 文档（DC）===== */
/* ===== 游戏域（2026-12-15 功能点复盘批：游戏库/模拟器中心/ROM 托管/联机房间） ===== */
/* 铁律（261轮）：markGamesSub 只切可见性，数据加载由动作层负责，杜绝递归。 */
function markGamesSub(sub) {
  document.querySelectorAll("#gamesSubnav button").forEach(b =>
    b.classList.toggle("active", b.getAttribute("data-view") === sub));
  $("gamesBrowse").classList.toggle("hide", sub !== "browse");
  $("gamesManage").classList.toggle("hide", sub !== "manage");
}
/* A11：客户端上报 os+arch（win/mac/linux × x64/arm64），模板按此过滤/标注。 */
function clientOsArch() {
  const ua = navigator.userAgent || "";
  let os = "windows";
  if (/mac/i.test(ua)) os = "macos";
  else if (/linux|x11/i.test(ua)) os = "linux";
  let arch = "x64";
  if (/arm/i.test(ua)) arch = "arm64";
  return { os: os, arch: arch };
}
async function loadGames() {
  if (!$("gamesManage").classList.contains("hide")) { await loadGameManageAll(); return; }
  markGamesSub("browse");
  renderDomainStats("gamesStats", DOMAIN_STATS.games.specs, DOMAIN_STATS.games.extras);
  await Promise.all([loadGameLibrary(), loadGameTemplates(), fillRomGameSelect()]);
}
async function loadGameManageAll() {
  renderDomainStats("gamesStats", DOMAIN_STATS.games.specs, DOMAIN_STATS.games.extras);
  await Promise.all([loadGameProfiles(), loadGameDevices(), loadRooms(), fillRomGameSelect(), loadGameTemplates()]);
}
/* ---------- 游戏库（B1/B5/B7） ---------- */
// 2026-12-15 契约审查实证：GET /api/games 返回 {items,total,limit,offset} 对象形态（分页带 total），
// 其余列表端点为数组形态——统一用 unwrapList 防御性解包，两种形态都接得住。
function unwrapList(d) { return Array.isArray(d) ? d : (d && Array.isArray(d.items) ? d.items : []); }
let GAME_LIB = [];
const GAME_SYS_SET = new Set();
let GAME_DETAIL_ID = "";
function gameStatusText(s) {
  return ({ unplayed: T("未玩"), playing: T("在玩"), cleared: T("通关"), dropped: T("放弃") })[s] || T("未玩");
}
async function loadGameLibrary() {
  const wall = $("gameLibWall");
  if (!wall) return;
  const q = ($("gameLibQuery") || {}).value || "";
  const sys = ($("gameLibSystem") || {}).value || "";
  const st = ($("gameLibStatus") || {}).value || "";
  const src = ($("gameLibSource") || {}).value || "";
  const fav = $("gameLibFav") && $("gameLibFav").checked ? "true" : "";
  const ps = new URLSearchParams();
  if (q) ps.set("q", q);
  if (sys) ps.set("system", sys);
  if (st) ps.set("status", st);
  if (src) ps.set("source", src);
  if (fav) ps.set("favorite", fav);
  ps.set("limit", "200");
  let rows = [];
  try {
    const r = await api("/api/games?" + ps.toString());
    rows = r.resp.ok ? unwrapList(r.body.data) : [];
  } catch (e) { /* 端点未就绪不阻断页面 */ }
  GAME_LIB = rows;
  rows.forEach(g => { if (g.systemName) GAME_SYS_SET.add(g.systemName); });
  const sysSel = $("gameLibSystem");
  if (sysSel) {
    const cur = sysSel.value;
    sysSel.innerHTML = '<option value="">' + T("全部系统") + "</option>";
    Array.from(GAME_SYS_SET).sort().forEach(s => {
      const o = document.createElement("option"); o.value = s; o.textContent = s; sysSel.appendChild(o);
    });
    sysSel.value = GAME_SYS_SET.has(cur) ? cur : "";
  }
  wall.innerHTML = "";
  rows.forEach(g => wall.appendChild(gameCard(g)));
  $("gameLibEmpty").classList.toggle("hide", rows.length > 0);
  const cnt = $("gameLibCount");
  if (cnt) cnt.textContent = T("共 ") + rows.length + T(" 个条目（全局目录与我的合并）");
  if (GAME_DETAIL_ID) {
    const g = rows.find(x => x.id === GAME_DETAIL_ID);
    if (g) renderGameDetail(g); else closeGameDetail(true);
  }
}
function gameCard(g) {
  const d = document.createElement("div");
  d.className = "game-card";
  d.setAttribute("data-act", "game-detail");
  d.setAttribute("data-id", g.id || "");
  d.title = g.title || "";
  const cover = document.createElement("div");
  cover.className = "game-cover";
  if (g.coverUrl) {
    const im = document.createElement("img");
    im.src = g.coverUrl; im.loading = "lazy"; im.alt = g.title || "";
    im.onerror = () => { im.remove(); cover.textContent = "🎮"; };
    cover.appendChild(im);
  } else cover.textContent = "🎮";
  const title = document.createElement("div");
  title.className = "game-title";
  title.textContent = (g.favorite ? "⭐ " : "") + (g.title || "-");
  const meta = document.createElement("div");
  meta.className = "game-meta";
  const st = (g.state && g.state.status) || "unplayed";
  meta.textContent = (g.systemName || T("未分类")) + " · " + gameStatusText(st) + (g.hasRom ? " · ROM" : "");
  d.appendChild(cover); d.appendChild(title); d.appendChild(meta);
  return d;
}
function gameDetailMsg(text, ok) {
  const m = $("gameDetailMsg");
  if (!m) return;
  m.textContent = text || "";
  m.style.color = ok === false ? "var(--color-anno, #c33)" : "";
}
async function openGameDetail(id) {
  if (!id) return;
  let g = GAME_LIB.find(x => x.id === id);
  if (!g) {
    try {
      const r = await api("/api/games/" + encodeURIComponent(id));
      if (r.resp.ok) g = r.body.data;
    } catch (e) {}
  }
  if (!g) { toast(T("条目不可用"), false); return; }
  GAME_DETAIL_ID = id;
  renderGameDetail(g);
}
function closeGameDetail(silent) {
  GAME_DETAIL_ID = "";
  const detail = $("gameLibDetail");
  if (detail) detail.classList.add("hide");
  const wall = $("gameLibWall");
  if (wall) wall.classList.remove("hide");
  if (!silent) loadGameLibrary();
}
function renderGameDetail(g) {
  $("gameLibWall").classList.add("hide");
  const empty = $("gameLibEmpty");
  if (empty) empty.classList.add("hide");
  $("gameLibDetail").classList.remove("hide");
  gameDetailMsg("");
  const box = $("gameDetailBody");
  box.innerHTML = "";
  const grid = document.createElement("div");
  grid.className = "game-detail-grid";
  const left = document.createElement("div");
  const cover = document.createElement("div");
  cover.className = "game-cover";
  cover.style.height = "160px";
  if (g.coverUrl) {
    const im = document.createElement("img");
    im.src = g.coverUrl; im.alt = g.title || "";
    im.onerror = () => { im.remove(); cover.textContent = "🎮"; };
    cover.appendChild(im);
  } else cover.textContent = "🎮";
  left.appendChild(cover);
  const romLine = document.createElement("div");
  romLine.className = "msg";
  romLine.style.marginTop = "8px";
  romLine.textContent = g.hasRom
    ? (T("ROM 已托管：") + (g.romSize ? (g.romSize / 1048576).toFixed(1) + " MB · " : "") + (g.romFormat || "-"))
    : T("未上传 ROM");
  left.appendChild(romLine);
  const romOps = document.createElement("div");
  romOps.className = "form-row";
  romOps.style.cssText = "margin-top:6px;flex-wrap:wrap";
  const bDl = document.createElement("button");
  bDl.className = "btn ghost btn-sm"; bDl.textContent = T("下载直链");
  bDl.onclick = () => romDownloadFor(g.id);
  const bVf = document.createElement("button");
  bVf.className = "btn ghost btn-sm"; bVf.textContent = T("校验");
  bVf.onclick = () => romVerifyFor(g.id);
  romOps.appendChild(bDl); romOps.appendChild(bVf);
  if (g.hasRom) {
    const bRm = document.createElement("button");
    bRm.className = "btn ghost btn-sm"; bRm.textContent = T("移除");
    bRm.onclick = () => romDeleteFor(g.id);
    romOps.appendChild(bRm);
  }
  left.appendChild(romOps);
  grid.appendChild(left);
  const right = document.createElement("div");
  const h3 = document.createElement("h3");
  h3.style.margin = "0 0 6px";
  h3.textContent = (g.favorite ? "⭐ " : "") + (g.title || "-");
  right.appendChild(h3);
  const srcLabel = ({ manual: T("手动"), steam: "Steam", rom: T("ROM"), admin: T("全局目录") })[g.source || "manual"] || g.source || "-";
  const meta = document.createElement("div");
  meta.className = "msg";
  meta.style.marginBottom = "8px";
  meta.textContent = [g.systemName || T("未分类"), srcLabel, g.releaseDate || "", g.rating != null ? (T("评分 ") + g.rating) : ""].filter(Boolean).join(" · ");
  right.appendChild(meta);
  if (g.summary) {
    const sm = document.createElement("div");
    sm.className = "msg";
    sm.style.cssText = "margin-bottom:10px;white-space:pre-wrap";
    sm.textContent = g.summary;
    right.appendChild(sm);
  }
  const stRow = document.createElement("div");
  stRow.className = "form-row";
  stRow.style.cssText = "margin-bottom:8px;flex-wrap:wrap";
  const stSel = document.createElement("select");
  stSel.setAttribute("aria-label", T("游玩状态"));
  [["unplayed", T("未玩")], ["playing", T("在玩")], ["cleared", T("通关")], ["dropped", T("放弃")]].forEach(pair => {
    const o = document.createElement("option"); o.value = pair[0]; o.textContent = pair[1]; stSel.appendChild(o);
  });
  stSel.value = (g.state && g.state.status) || "unplayed";
  stSel.onchange = () => setGameStatus(g.id, stSel.value);
  const favBtn = document.createElement("button");
  favBtn.className = "btn ghost btn-sm";
  favBtn.textContent = g.favorite ? T("取消收藏") : T("收藏");
  favBtn.onclick = () => toggleGameFav(g.id);
  const playBtn = document.createElement("button");
  playBtn.className = "btn ghost btn-sm";
  playBtn.textContent = T("记录游玩时长");
  playBtn.onclick = () => recordGamePlay(g.id);
  stRow.appendChild(stSel); stRow.appendChild(favBtn); stRow.appendChild(playBtn);
  const stt = g.state || {};
  if (stt.playSeconds) {
    const pd = document.createElement("span");
    pd.className = "msg";
    pd.textContent = T("累计 ") + Math.max(1, Math.round(stt.playSeconds / 60)) + T(" 分钟");
    stRow.appendChild(pd);
  }
  right.appendChild(stRow);
  const tagRow = document.createElement("div");
  tagRow.className = "form-row";
  tagRow.style.cssText = "margin-bottom:10px;flex-wrap:wrap";
  (g.tags || []).forEach(tg => {
    const chip = document.createElement("span");
    chip.className = "badge";
    chip.style.cursor = "pointer";
    chip.title = T("点击移除标签");
    chip.textContent = (tg.name || "-") + " ✕";
    chip.onclick = () => delGameTag(g.id, tg.id);
    tagRow.appendChild(chip);
  });
  const tagIn = document.createElement("input");
  tagIn.type = "text";
  tagIn.id = "gameDetailTagInput";
  tagIn.placeholder = T("新标签名…");
  tagIn.style.maxWidth = "120px";
  const tagAdd = document.createElement("button");
  tagAdd.className = "btn ghost btn-sm";
  tagAdd.textContent = T("加标签");
  tagAdd.onclick = () => addGameTag(g.id);
  tagRow.appendChild(tagIn); tagRow.appendChild(tagAdd);
  right.appendChild(tagRow);
  const delBtn = document.createElement("button");
  delBtn.className = "btn ghost btn-sm";
  if (g.global) {
    delBtn.textContent = T("全局目录条目（仅管理员可删）");
    delBtn.disabled = true;
  } else {
    delBtn.textContent = T("删除此条目");
    delBtn.onclick = () => delGameUi(g.id);
  }
  right.appendChild(delBtn);
  grid.appendChild(right);
  box.appendChild(grid);
}
async function toggleGameFav(id) {
  const g = GAME_LIB.find(x => x.id === id);
  const method = g && g.favorite ? "DELETE" : "POST";
  const r = await api("/api/games/" + encodeURIComponent(id) + "/favorite", { method: method });
  toast(r.resp.ok ? T("收藏状态已更新") : T("操作失败"), r.resp.ok);
  if (r.resp.ok) { loadGameLibrary(); if (GAME_DETAIL_ID === id) openGameDetail(id); }
}
async function setGameStatus(id, status) {
  const r = await api("/api/games/" + encodeURIComponent(id) + "/status", { method: "POST", body: JSON.stringify({ status: status }) });
  toast(r.resp.ok ? T("状态已更新") : T("状态更新失败"), r.resp.ok);
  if (r.resp.ok) loadGameLibrary();
}
async function recordGamePlay(id) {
  const input = prompt(T("本次游玩时长（分钟）："), "30");
  if (input == null) return;
  const mins = parseFloat(input);
  if (!isFinite(mins) || mins <= 0) { toast(T("时长须为正数")); return; }
  const r = await api("/api/games/" + encodeURIComponent(id) + "/play", { method: "POST", body: JSON.stringify({ seconds: Math.round(mins * 60) }) });
  toast(r.resp.ok ? T("已记录游玩时长") : T("记录失败"), r.resp.ok);
  if (r.resp.ok) loadGameLibrary();
}
async function addGameTag(id) {
  // 动态创建的元素不用 $()（smoke id-refs 机校只认 HTML 静态声明）——querySelector 取
  const inp = document.querySelector("#gameDetailTagInput");
  const name = ((inp && inp.value) || "").trim();
  if (!name) { gameDetailMsg(T("请填写标签名"), false); return; }
  let tagId = "";
  try {
    const list = await api("/api/tags");
    const tags = (list.resp.ok && list.body.data) || [];
    const hit = tags.find(x => x.name === name);
    if (hit) tagId = hit.id;
    else {
      const made = await api("/api/tags", { method: "POST", body: JSON.stringify({ name: name }) });
      if (made.resp.ok) tagId = (made.body.data || {}).id;
    }
  } catch (e) {}
  if (!tagId) { gameDetailMsg(T("标签创建失败"), false); return; }
  const r = await api("/api/games/" + encodeURIComponent(id) + "/tags", { method: "POST", body: JSON.stringify({ tagId: tagId }) });
  gameDetailMsg(r.resp.ok ? T("标签已添加") : T("标签绑定失败"), r.resp.ok);
  if (r.resp.ok) { if (inp) inp.value = ""; loadGameLibrary(); if (GAME_DETAIL_ID === id) openGameDetail(id); }
}
async function delGameTag(id, tagId) {
  const r = await api("/api/games/" + encodeURIComponent(id) + "/tags/" + encodeURIComponent(tagId), { method: "DELETE" });
  if (r.resp.ok) { loadGameLibrary(); if (GAME_DETAIL_ID === id) openGameDetail(id); }
}
async function addGameUi() {
  const title = prompt(T("游戏名称："));
  if (title == null) return;
  const trimmed = title.trim();
  if (!trimmed) { toast(T("名称不能为空")); return; }
  const system = prompt(T("所属系统（可空，如 PSP/街机）："), "") || "";
  const r = await api("/api/games", { method: "POST", body: JSON.stringify({ title: trimmed, systemName: system.trim() }) });
  toast(r.resp.ok ? T("游戏已添加：") + trimmed : T("添加失败"), r.resp.ok);
  if (r.resp.ok) { loadGameLibrary(); fillRomGameSelect(); }
}
async function delGameUi(id) {
  if (!confirm(T("确认删除此条目？（软删，可恢复）"))) return;
  const r = await api("/api/games/" + encodeURIComponent(id), { method: "DELETE" });
  toast(r.resp.ok ? T("条目已删除") : T("删除失败"), r.resp.ok);
  if (r.resp.ok) { closeGameDetail(true); loadGameLibrary(); fillRomGameSelect(); }
}
/* ---------- 模拟器中心（A1/A8/A11） ---------- */
let GAME_TPLS = [];
async function loadGameTemplates() {
  const box = $("gameTplGroups");
  if (!box) return;
  const { os, arch } = clientOsArch();
  const plat = $("gameTplPlatform");
  if (plat) plat.textContent = T("本机平台：") + os + "/" + arch;
  let rows = [];
  try {
    const r = await api("/api/emulators/templates");
    rows = r.resp.ok ? (r.body.data || []) : [];
  } catch (e) {}
  GAME_TPLS = rows;
  const mineOnly = $("gameTplMineOnly") && $("gameTplMineOnly").checked;
  const groups = new Map();
  rows.forEach(tp => {
    if (mineOnly && (tp.releaseCount == null || tp.releaseCount <= 0)) return;
    const key = tp.systemName || T("其他");
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(tp);
  });
  box.innerHTML = "";
  Array.from(groups.keys()).sort().forEach(sys => {
    const list = groups.get(sys);
    const h = document.createElement("div");
    h.className = "game-tpl-sys";
    h.textContent = sys + "（" + list.length + "）";
    box.appendChild(h);
    list.forEach(tp => {
      const row = document.createElement("div");
      row.className = "game-tpl-row";
      const rel = tp.releaseCount;
      let badge = "";
      if (rel === 0) badge = '<span class="badge bad" title="' + T("无对应平台版本，需手动登记模拟器") + '">' + T("无对应平台版本") + "</span>";
      else if (rel > 0) badge = '<span class="badge ok">' + T("安装包 ") + rel + "</span>";
      row.innerHTML = "<b>" + esc(tp.name || "-") + "</b> " +
        '<span class="msg">' + esc((tp.os || "-") + "/" + (tp.arch || "-")) + "</span> " + badge +
        '<span class="msg">' + esc(tp.romExtensions || "-") + "</span>";
      const btn = document.createElement("button");
      btn.className = "btn ghost btn-sm";
      btn.textContent = T("启用");
      btn.setAttribute("data-act", "game-tpl-enable");
      btn.setAttribute("data-id", tp.id || "");
      row.appendChild(btn);
      box.appendChild(row);
    });
  });
  $("gameTplEmpty").classList.toggle("hide", box.children.length > 0);
  const pick = $("gameTplPick");
  if (pick) {
    const cur = pick.value;
    pick.innerHTML = '<option value="">' + T("从模板一键启用…") + "</option>";
    rows.forEach(tp => {
      const o = document.createElement("option");
      o.value = tp.id || "";
      o.textContent = (tp.name || "-") + " · " + (tp.systemName || "-") + " · " + (tp.os || "-") + "/" + (tp.arch || "-");
      pick.appendChild(o);
    });
    pick.value = rows.some(tp => tp.id === cur) ? cur : "";
  }
}
/* ---------- 我的模拟器（A2/A3/A4） ---------- */
async function loadGameProfiles() {
  const tb = $("gameProfTable");
  if (!tb) return;
  const tbody = tb.querySelector("tbody");
  tbody.innerHTML = "";
  let rows = [];
  try {
    const r = await api("/api/emulator-profiles");
    rows = r.resp.ok ? (r.body.data || []) : [];
  } catch (e) {}
  rows.forEach(p => {
    const tr = document.createElement("tr");
    const mk = (txt, title) => { const td = document.createElement("td"); td.textContent = txt; if (title) td.title = title; tr.appendChild(td); };
    mk(p.name || "-");
    mk(p.systemName || "-");
    mk((p.os || "-") + "/" + (p.arch || "-"));
    mk(p.executablePath || T("未设置"), p.argsTemplate || "");
    const tdOp = document.createElement("td");
    tdOp.appendChild(mkGhostSm(T("改路径"), () => editGameProfilePath(p.id)));
    tdOp.appendChild(mkGhostSm(T("试运行"), () => dryRunGameProfile(p.id)));
    tdOp.appendChild(mkGhostSm(T("删除"), () => delGameProfile(p.id)));
    tr.appendChild(tdOp);
    tbody.appendChild(tr);
  });
  const emp = $("gameProfEmpty");
  if (emp) emp.classList.toggle("hide", rows.length > 0);
}
function gameProfMsg(text, ok) {
  const m = $("gameProfMsg");
  if (!m) return;
  m.textContent = text || "";
  m.style.color = ok === false ? "var(--color-anno, #c33)" : "";
}
async function enableTplToProfile(templateId) {
  if (!templateId) { gameProfMsg(T("请先选择模板"), false); return; }
  const r = await api("/api/emulator-profiles/from-template", { method: "POST", body: JSON.stringify({ templateId: templateId }) });
  gameProfMsg(r.resp.ok ? T("已从模板启用：补齐可执行路径后即可试运行") : T("启用失败"), r.resp.ok);
  if (r.resp.ok) loadGameProfiles();
}
async function registerGameProfile() {
  const name = (($("gameProfName") || {}).value || "").trim();
  const system = (($("gameProfSystem") || {}).value || "").trim();
  const path = (($("gameProfPath") || {}).value || "").trim();
  if (!name || !system || !path) { gameProfMsg(T("名称/系统/可执行路径均必填"), false); return; }
  const { os, arch } = clientOsArch();
  const r = await api("/api/emulator-profiles", { method: "POST", body: JSON.stringify({ name: name, systemName: system, os: os, arch: arch, executablePath: path }) });
  gameProfMsg(r.resp.ok ? T("模拟器已登记") : T("登记失败"), r.resp.ok);
  if (r.resp.ok) {
    $("gameProfName").value = ""; $("gameProfSystem").value = ""; $("gameProfPath").value = "";
    loadGameProfiles();
  }
}
async function editGameProfilePath(id) {
  const cur = prompt(T("可执行路径："), "");
  if (cur == null) return;
  const r = await api("/api/emulator-profiles/" + encodeURIComponent(id), { method: "PUT", body: JSON.stringify({ executablePath: cur.trim() }) });
  toast(r.resp.ok ? T("路径已更新") : T("更新失败"), r.resp.ok);
  if (r.resp.ok) loadGameProfiles();
}
async function dryRunGameProfile(id) {
  const rom = prompt(T("ROM 路径（仅渲染命令行，不执行）："), "rom.bin");
  if (rom == null) return;
  const r = await api("/api/emulator-profiles/" + encodeURIComponent(id) + "/dry-run", { method: "POST", body: JSON.stringify({ romPath: rom }) });
  if (r.resp.ok) {
    const d = r.body.data || {};
    gameProfMsg(T("试运行命令行：") + (d.command || "-"), true);
    toast(T("已生成命令行（未执行）"));
  } else gameProfMsg(T("试运行失败：") + ((r.body && r.body.message) || r.resp.status), false);
}
async function delGameProfile(id) {
  if (!confirm(T("确认删除该模拟器登记？"))) return;
  const r = await api("/api/emulator-profiles/" + encodeURIComponent(id), { method: "DELETE" });
  toast(r.resp.ok ? T("已删除") : T("删除失败"), r.resp.ok);
  if (r.resp.ok) loadGameProfiles();
}
/* ---------- Steam 导入（B2/B3） ---------- */
function steamMsg(text, ok) {
  const m = $("steamMsg");
  if (!m) return;
  m.textContent = text || "";
  m.style.color = ok === false ? "var(--color-anno, #c33)" : "";
}
async function steamImportOne() {
  const inp = $("steamInput");
  const v = ((inp && inp.value) || "").trim();
  if (!v) { steamMsg(T("请填写 appid 或商店链接"), false); return; }
  steamMsg(T("正在导入…"));
  const body = /^\d+$/.test(v) ? { appid: v } : { url: v };
  const r = await api("/api/games/import-steam", { method: "POST", body: JSON.stringify(body) });
  if (r.resp.ok) {
    const d = r.body.data || {};
    const g = d.game || d; // 服务形态 {imported, game:{...}}；防御性兼容裸 game
    steamMsg(T("已导入：") + (g.title || v) + (d.imported === false || g.imported === false ? T("（条目已存在）") : ""), true);
    if (inp) inp.value = "";
    loadGameLibrary(); fillRomGameSelect();
  } else steamMsg(T("导入失败：") + ((r.body && r.body.message) || r.resp.status), false);
}
async function steamImportBatch() {
  const ta = $("steamBatch");
  const raw = ((ta && ta.value) || "").trim();
  if (!raw) { steamMsg(T("请填写批量 appid"), false); return; }
  const appids = raw.split(/[\s,]+/).map(s => s.replace(/\D+/g, "")).filter(Boolean);
  if (!appids.length) { steamMsg(T("未解析到 appid"), false); return; }
  steamMsg(T("批量导入中（") + appids.length + T(" 个）…"));
  const r = await api("/api/games/import-steam/batch", { method: "POST", body: JSON.stringify({ appids: appids }) });
  if (r.resp.ok) {
    const d = r.body.data || {};
    steamMsg(T("批量完成：成功 ") + (d.imported != null ? d.imported : "?") + T("，失败 ") + (d.failed != null ? d.failed : "?"), true);
    if (ta) ta.value = "";
    loadGameLibrary(); fillRomGameSelect();
  } else steamMsg(T("批量导入失败：") + ((r.body && r.body.message) || r.resp.status), false);
}
/* ---------- ROM 托管（B10/B11/B12） ---------- */
function romMsg(text, ok) {
  const m = $("romMsg");
  if (!m) return;
  m.textContent = text || "";
  m.style.color = ok === false ? "var(--color-anno, #c33)" : "";
}
async function fillRomGameSelect() {
  const sel = $("romGameSel");
  if (!sel) return;
  let rows = [];
  try {
    const r = await api("/api/games?limit=500");
    rows = r.resp.ok ? unwrapList(r.body.data) : [];
  } catch (e) {}
  const cur = sel.value;
  sel.innerHTML = '<option value="">' + T("选择游戏…") + "</option>";
  rows.forEach(g => {
    const o = document.createElement("option");
    o.value = g.id || "";
    o.textContent = (g.title || "-") + (g.hasRom ? " · " + T("已有ROM") : "");
    sel.appendChild(o);
  });
  if (rows.some(g => g.id === cur)) sel.value = cur;
}
async function sha256HexBuf(buf) {
  if (!window.crypto || !window.crypto.subtle) return null;
  try {
    const hash = await window.crypto.subtle.digest("SHA-256", buf);
    return Array.from(new Uint8Array(hash)).map(b => b.toString(16).padStart(2, "0")).join("");
  } catch (e) { return null; }
}
async function uploadRom() {
  const id = (($("romGameSel") || {}).value) || "";
  const fileEl = $("romFile");
  const file = fileEl && fileEl.files && fileEl.files[0];
  if (!id) { romMsg(T("请先选择游戏"), false); return; }
  if (!file) { romMsg(T("请选择 ROM 文件"), false); return; }
  romMsg(T("上传中…"));
  let url = "/api/games/" + encodeURIComponent(id) + "/rom";
  try {
    const buf = await file.arrayBuffer();
    const hex = await sha256HexBuf(buf);
    if (hex) url += "?sha256=" + hex;
  } catch (e) { /* 无 crypto.subtle 时服务端自行计算 */ }
  try {
    const r = await api(url, { method: "POST", headers: { "Content-Type": "application/octet-stream" }, body: file });
    if (r.resp.ok) {
      const d = r.body.data || {};
      romMsg(T("上传成功：sha256=") + String(d.sha256 || "-").slice(0, 16) + "… " + (d.size ? (d.size / 1048576).toFixed(2) + " MB" : ""), true);
      if (fileEl) fileEl.value = "";
      fillRomGameSelect(); loadGameLibrary();
    } else romMsg(T("上传失败：") + ((r.body && r.body.message) || r.resp.status), false);
  } catch (e) { romMsg(T("上传异常：") + (e.message || e), false); }
}
async function romDownloadFor(id) {
  const r = await api("/api/games/" + encodeURIComponent(id) + "/rom");
  if (!r.resp.ok) { romMsg(T("该条目暂无 ROM"), false); return; }
  const d = r.body.data || {};
  romMsg(T("直链已生成（") + (d.expiresIn || "?") + T(" 秒内有效）"), true);
  const info = $("romInfo");
  if (info) {
    info.innerHTML = "";
    const a = document.createElement("a");
    a.href = d.url || "#"; a.target = "_blank"; a.rel = "noopener";
    a.textContent = T("下载 ROM（sha256 ") + String(d.sha256 || "-").slice(0, 16) + "…）";
    info.appendChild(a);
  }
  /* 262轮铁律：直链必须真 fetch 验证，不能只给 URL */
  try {
    const probe = await fetch(d.url, { method: "GET" });
    romMsg(T("直链真 fetch 验证：HTTP ") + probe.status, probe.ok);
  } catch (e) { romMsg(T("直链验证失败（跨域或不可达）：") + (e.message || e), false); }
}
async function romDownloadUi() {
  const id = (($("romGameSel") || {}).value) || "";
  if (!id) { romMsg(T("请先选择游戏"), false); return; }
  await romDownloadFor(id);
}
async function romVerifyFor(id) {
  const r = await api("/api/games/" + encodeURIComponent(id) + "/rom/verify");
  if (!r.resp.ok) { romMsg(T("校验失败：") + r.resp.status, false); return; }
  const d = r.body.data || {};
  romMsg(T("服务端 sha256=") + (d.sha256 || "-") + T("，size=") + (d.size != null ? d.size : "-") + T("，exists=") + (d.exists ? "yes" : "no"), d.exists !== false);
}
async function romVerifyUi() {
  const id = (($("romGameSel") || {}).value) || "";
  if (!id) { romMsg(T("请先选择游戏"), false); return; }
  await romVerifyFor(id);
}
async function romDeleteFor(id) {
  if (!confirm(T("确认移除该 ROM？（服务端对象一并删除）"))) return;
  const r = await api("/api/games/" + encodeURIComponent(id) + "/rom", { method: "DELETE" });
  romMsg(r.resp.ok ? T("ROM 已移除") : T("移除失败"), r.resp.ok);
  if (r.resp.ok) { fillRomGameSelect(); loadGameLibrary(); }
}
async function romDeleteUi() {
  const id = (($("romGameSel") || {}).value) || "";
  if (!id) { romMsg(T("请先选择游戏"), false); return; }
  await romDeleteFor(id);
}
/* ---------- 设备（A7/A9） ---------- */
async function loadGameDevices() {
  const tb = $("gameDevTable");
  if (!tb) return;
  const tbody = tb.querySelector("tbody");
  tbody.innerHTML = "";
  let rows = [];
  try {
    const r = await api("/api/devices");
    rows = r.resp.ok ? (r.body.data || []) : [];
  } catch (e) {}
  rows.forEach(d => {
    const tr = document.createElement("tr");
    const mk = (txt, title) => { const td = document.createElement("td"); td.textContent = txt; if (title) td.title = title; tr.appendChild(td); };
    mk(d.name || d.id || "-");
    mk((d.os || "-") + "/" + (d.arch || "-"));
    const cores = d.cachedCores || [];
    mk(cores.length ? cores.map(c => (c && c.templateId) || c).join(", ") : T("无"), T("客户端上报的已缓存核心（A9）"));
    mk(relTime(d.lastSeenAt));
    const tdOp = document.createElement("td");
    tdOp.appendChild(mkGhostSm(T("移除"), () => revokeGameDevice(d.id, d.name)));
    tr.appendChild(tdOp);
    tbody.appendChild(tr);
  });
  const emp = $("gameDevEmpty");
  if (emp) emp.classList.toggle("hide", rows.length > 0);
}
async function registerMyDevice() {
  const { os, arch } = clientOsArch();
  const name = prompt(T("设备名称："), T("网页设备") + "-" + os);
  if (name == null) return;
  const r = await api("/api/devices/register", { method: "POST", body: JSON.stringify({ name: (name || "").trim() || ("web-" + os), os: os, arch: arch }) });
  toast(r.resp.ok ? T("本机已注册为设备") : T("注册失败"), r.resp.ok);
  if (r.resp.ok) loadGameDevices();
}
async function revokeGameDevice(id, name) {
  if (!confirm(T("确认移除设备「") + (name || id) + T("」？"))) return;
  const r = await api("/api/devices/" + encodeURIComponent(id), { method: "DELETE" });
  toast(r.resp.ok ? T("设备已移除") : T("移除失败 (HTTP ") + r.resp.status + ")", r.resp.ok);
  if (r.resp.ok) loadGameDevices();
}
/* ---------- 联机房间（C1-C8） ---------- */
let ROOM_CODE = "", ROOM_ROLE = "", ROOM_WS = null, ROOM_HB = null;
let ROOM_SEQ = 0, ROOM_FRAME = 0, ROOM_INBOX = 0, ME_ID = "";
function roleText(role) { return ({ host: T("房主"), guest: T("访客"), observer: T("观战") })[role] || role; }
function roomStatusText(s) { return ({ waiting: T("等待中"), ready: T("已准备"), playing: T("进行中"), ended: T("已结束") })[s] || s || "-"; }
async function myUserId() {
  if (ME_ID) return ME_ID;
  try {
    const r = await api("/api/auth/me");
    if (r.resp.ok) {
      // /api/auth/me 形态：data.user.{userId,username,...}（tokenPayload 包装）；防御性兼容裸对象
      const d = r.body.data || r.body || {};
      const u = d.user || d;
      ME_ID = String(u.userId != null ? u.userId : (u.id != null ? u.id : ""));
    }
  } catch (e) {}
  return ME_ID;
}
async function loadRooms() {
  const tb = $("roomTable");
  if (!tb) return;
  const tbody = tb.querySelector("tbody");
  tbody.innerHTML = "";
  let rows = [];
  try {
    const r = await api("/api/rooms");
    rows = r.resp.ok ? (r.body.data || []) : [];
  } catch (e) {}
  const me = await myUserId();
  rows.forEach(rm => {
    const tr = document.createElement("tr");
    const role = String(rm.hostId) === me ? T("房主") : (String(rm.guestId) === me ? T("访客") : T("对端"));
    const tdCode = document.createElement("td"); tdCode.innerHTML = "<b>" + esc(rm.code || "-") + "</b>"; tr.appendChild(tdCode);
    const tdSt = document.createElement("td"); tdSt.textContent = roomStatusText(rm.status); tr.appendChild(tdSt);
    const tdRole = document.createElement("td"); tdRole.textContent = role; tr.appendChild(tdRole);
    const tdOp = document.createElement("td");
    tdOp.appendChild(mkGhostSm(T("进入"), () => roomEnter(rm.code, "")));
    tdOp.appendChild(mkGhostSm(T("观战"), () => roomEnter(rm.code, "observer")));
    tr.appendChild(tdOp);
    tbody.appendChild(tr);
  });
  const emp = $("roomEmpty");
  if (emp) emp.classList.toggle("hide", rows.length > 0);
}
function roomMsg(text, ok) {
  const m = $("roomMsg");
  if (!m) return;
  m.textContent = text || "";
  m.style.color = ok === false ? "var(--color-anno, #c33)" : "";
}
function roomConn(text, ok) {
  const m = $("roomConn");
  if (!m) return;
  m.textContent = text || "";
  m.style.color = ok === false ? "var(--color-anno, #c33)" : (ok === true ? "var(--color-ok, #2a2)" : "");
}
function roomLogAdd(text) {
  const tb = $("roomLogTable");
  if (!tb) return;
  const tbody = tb.querySelector("tbody");
  const tr = document.createElement("tr");
  const ts = new Date();
  const pad = (n) => String(n).padStart(2, "0");
  const td1 = document.createElement("td");
  td1.textContent = pad(ts.getHours()) + ":" + pad(ts.getMinutes()) + ":" + pad(ts.getSeconds());
  const td2 = document.createElement("td");
  td2.textContent = text;
  tr.appendChild(td1); tr.appendChild(td2);
  tbody.insertBefore(tr, tbody.firstChild);
  while (tbody.children.length > 30) tbody.removeChild(tbody.lastChild);
}
function roomKvRender(room) {
  const box = $("roomKv");
  if (!box || !room) return;
  const me = ME_ID;
  const isHost = String(room.hostId) === me;
  const pairs = [
    [T("房间码"), room.code || "-"],
    [T("状态"), roomStatusText(room.status)],
    [T("我的身份"), roleText(ROOM_ROLE)],
    [T("房主"), String(room.hostId || "-")],
    [T("访客"), room.guestId ? String(room.guestId) : T("空缺")],
    [T("准备状态"), (room.hostReady ? "host✓" : "host✗") + " / " + (room.guestReady ? "guest✓" : "guest✗")],
    [T("收到输入帧"), String(ROOM_INBOX)],
    [T("游戏"), room.gameTitle || room.gameId || T("未指定")]
  ];
  box.innerHTML = pairs.map(p => "<dt>" + esc(p[0]) + "</dt><dd>" + esc(p[1]) + "</dd>").join("");
}
async function roomCreateUi() {
  const r = await api("/api/rooms", { method: "POST", body: JSON.stringify({}) });
  if (!r.resp.ok) { toast(T("建房失败：") + ((r.body && r.body.message) || r.resp.status), false); return; }
  const d = r.body.data || {};
  toast(T("房间已创建：") + (d.code || "?"));
  roomLogAdd(T("创建房间 ") + (d.code || "?"));
  if (d.code) await roomEnter(String(d.code), "");
  loadRooms();
}
async function roomJoinUi() {
  const code = ((($("roomCodeJoin") || {}).value) || "").trim();
  if (!/^\d{6}$/.test(code)) { toast(T("房间码须为 6 位数字")); return; }
  const r = await api("/api/rooms/" + encodeURIComponent(code) + "/join", { method: "POST" });
  if (!r.resp.ok) { toast(T("加入失败：") + ((r.body && r.body.message) || r.resp.status), false); return; }
  toast(T("已加入房间 ") + code);
  await roomEnter(code, "");
  loadRooms();
}
async function roomEnter(code, asObserve) {
  if (!code) return;
  const r = await api("/api/rooms/" + encodeURIComponent(code));
  if (!r.resp.ok) { toast(T("房间不存在或不可用：HTTP ") + r.resp.status, false); return; }
  const room = r.body.data || {};
  ROOM_CODE = String(room.code || code);
  const me = await myUserId();
  if (String(room.hostId) === me) ROOM_ROLE = "host";
  else if (room.guestId != null && String(room.guestId) === me) ROOM_ROLE = "guest";
  else ROOM_ROLE = "observer";
  $("roomDetail").classList.remove("hide");
  const inv = $("roomInvite");
  if (inv) inv.textContent = T("邀请链接：") + location.origin + "/#games（房间码 " + ROOM_CODE + "）";
  roomLogAdd(T("进入房间 ") + ROOM_CODE + T("，身份：") + roleText(ROOM_ROLE));
  roomKvRender(room);
  roomWsOpen();
}
function roomWsOpen() {
  roomWsClose(true);
  try {
    const proto = location.protocol === "https:" ? "wss:" : "ws:";
    const ws = new WebSocket(proto + "//" + location.host + "/ws/room?token=" + encodeURIComponent(token));
    ROOM_WS = ws;
    ws.onopen = () => {
      ws.send(JSON.stringify({ type: "join-room", code: ROOM_CODE, role: ROOM_ROLE }));
      roomConn(T("信令已连接（") + roleText(ROOM_ROLE) + "）", true);
    };
    ws.onmessage = (ev) => {
      let m = null;
      try { m = JSON.parse(ev.data); } catch (e) { return; }
      roomWsHandle(m);
    };
    ws.onclose = () => { if (ROOM_WS === ws) { ROOM_WS = null; roomConn(T("信令已断开"), false); } };
    ws.onerror = () => { /* onclose 跟随 */ };
  } catch (e) { roomConn(T("信令连接失败：") + (e.message || e), false); }
  roomHbStart();
}
function roomWsClose(silent) {
  if (ROOM_HB) { clearInterval(ROOM_HB); ROOM_HB = null; }
  if (ROOM_WS) {
    const ws = ROOM_WS;
    ROOM_WS = null;
    try { ws.onclose = null; ws.onmessage = null; ws.onopen = null; ws.onerror = null; ws.close(); } catch (e) {}
    if (!silent) roomConn(T("信令已断开"), false);
  }
}
function roomHbStart() {
  if (ROOM_HB) clearInterval(ROOM_HB);
  ROOM_HB = setInterval(() => {
    if (ROOM_CODE && ROOM_WS && ROOM_WS.readyState === 1) {
      api("/api/rooms/" + encodeURIComponent(ROOM_CODE) + "/heartbeat", { method: "POST" }).catch(() => {});
    }
  }, 60000);
}
function roomWsHandle(m) {
  if (!m || !m.type) return;
  if (m.type === "joined") {
    if (m.room) { ROOM_CODE = String(m.room.code || ROOM_CODE); roomKvRender(m.room); }
    roomLogAdd(T("已加入信令房间"));
    return;
  }
  if (m.type === "presence") {
    roomLogAdd(T("成员变动：") + (m.event || "?") + " by " + (m.by || "?") + (m.role ? " (" + roleText(m.role) + ")" : ""));
    return;
  }
  if (m.type === "signal") {
    roomLogAdd(T("信令转发：") + (m.from || "?") + " → " + (m.to || "?"));
    return;
  }
  if (m.type === "input") {
    ROOM_INBOX += 1;
    roomLogAdd(T("输入帧 #") + (m.seq != null ? m.seq : "?") + T(" from ") + (m.from || "?"));
    roomKvRender(null);
    api("/api/rooms/" + encodeURIComponent(ROOM_CODE)).then(rr => { if (rr.resp.ok) roomKvRender(rr.body.data || {}); }).catch(() => {});
    return;
  }
  if (m.type === "state") {
    roomLogAdd(T("状态帧 frame=") + (m.frame != null ? m.frame : "?"));
    return;
  }
  if (m.type === "error") {
    roomLogAdd(T("服务端错误：") + (m.message || "?"));
    toast(T("信令错误：") + (m.message || "?"), false);
    return;
  }
  if (m.type === "pong") return;
  roomLogAdd(String(m.type));
}
async function roomReadyToggle() {
  if (!ROOM_CODE) return;
  const r = await api("/api/rooms/" + encodeURIComponent(ROOM_CODE));
  if (!r.resp.ok) return;
  const room = r.body.data || {};
  const me = ME_ID;
  const isHost = String(room.hostId) === me;
  const cur = isHost ? !!room.hostReady : !!room.guestReady;
  const r2 = await api("/api/rooms/" + encodeURIComponent(ROOM_CODE) + "/ready", { method: "POST", body: JSON.stringify({ ready: !cur }) });
  toast(r2.resp.ok ? (!cur ? T("已准备") : T("已取消准备")) : T("操作失败"), r2.resp.ok);
  const r3 = await api("/api/rooms/" + encodeURIComponent(ROOM_CODE));
  if (r3.resp.ok) roomKvRender(r3.body.data || {});
}
function roomInputTest() {
  if (!ROOM_WS || ROOM_WS.readyState !== 1) { toast(T("信令未连接"), false); return; }
  if (ROOM_ROLE === "observer") { toast(T("观战身份不能发送输入"), false); return; }
  ROOM_SEQ += 1;
  ROOM_WS.send(JSON.stringify({ type: "input", seq: ROOM_SEQ, buttons: 1, ts: Date.now() }));
  roomLogAdd(T("已发送测试输入 #") + ROOM_SEQ);
}
function roomStateBeat() {
  if (!ROOM_WS || ROOM_WS.readyState !== 1) { toast(T("信令未连接"), false); return; }
  if (ROOM_ROLE !== "host") { toast(T("仅房主可广播状态帧"), false); return; }
  ROOM_SEQ += 1; ROOM_FRAME += 1;
  ROOM_WS.send(JSON.stringify({ type: "state", frame: ROOM_FRAME, seq: ROOM_SEQ }));
  roomLogAdd(T("已广播状态帧 frame=") + ROOM_FRAME);
}
async function roomLeaveUi() {
  if (!ROOM_CODE) return;
  const r = await api("/api/rooms/" + encodeURIComponent(ROOM_CODE) + "/leave", { method: "POST" });
  roomWsClose(true);
  roomLogAdd(T("已离开房间"));
  ROOM_CODE = ""; ROOM_ROLE = "";
  const detail = $("roomDetail");
  if (detail) detail.classList.add("hide");
  loadRooms();
  toast(r.resp.ok ? T("已离开房间") : T("离开请求失败（可能房间已结束）"), r.resp.ok);
}
function roomCopyInvite() {
  if (!ROOM_CODE) { toast(T("尚未进入房间")); return; }
  const text = location.origin + "/#games 房间码 " + ROOM_CODE;
  if (navigator.clipboard && navigator.clipboard.writeText) {
    navigator.clipboard.writeText(text).then(() => toast(T("邀请链接已复制"))).catch(() => prompt(T("邀请链接："), text));
  } else prompt(T("邀请链接："), text);
}
/* 同步（既有，保留） */
async function gameSyncPull() {
  const r = await api("/api/sync/pull");
  const msg = $("gameSyncMsg");
  if (!r.resp.ok) { if (msg) msg.textContent = T("拉取失败 (HTTP ") + r.resp.status + ")"; return; }
  const ent = (r.body.data && r.body.data.entities) || {};
  const rows = Object.keys(ent).filter(k => k !== "changes").map(k => ({ name: k, n: (ent[k] || []).length }));
  rows.push({ name: "changes", n: (ent.changes || []).length });
  const tb = $("gameSyncTable");
  if (tb) {
    const tbody = tb.querySelector("tbody");
    tbody.innerHTML = "";
    rows.forEach(r2 => {
      const tr = document.createElement("tr");
      tr.innerHTML = "<td>" + esc(r2.name) + "</td><td>" + r2.n + "</td>";
      tbody.appendChild(tr);
    });
  }
  $("gameSyncEmpty").classList.toggle("hide", rows.length > 0);
  if (msg) msg.textContent = T("已拉取，游标 ") + ((r.body.data && r.body.data.cursor) || 0);
  toast(T("同步数据已拉取"));
}
async function gameSyncPush() {
  const r = await api("/api/sync/push", { method: "POST", body: JSON.stringify({ changes: [] }) });
  const msg = $("gameSyncMsg");
  if (msg) msg.textContent = r.resp.ok ? T("已推送（本次无变更）") : T("推送失败 (HTTP ") + r.resp.status + ")";
  toast(r.resp.ok ? T("已推送") : T("推送失败"), r.resp.ok);
}
function markDocsSub(sub) {
  document.querySelectorAll("#docsSubnav button").forEach(b =>
    b.classList.toggle("active", b.getAttribute("data-view") === sub));
  $("docsBrowse").classList.toggle("hide", sub !== "browse");
  $("docsManage").classList.toggle("hide", sub !== "manage");
  // 第250轮·审计实证：同上，标签管理表永远空板
  if (sub === "manage") { fillStorageSelect("tagStorage"); loadDocTagManage(); loadDocManage(); }
}
let docTagFilterId = "";
function renderDocTagTree(box, nodes, depth) {
  (nodes || []).forEach(t => {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "cat-node";
    b.style.paddingLeft = (8 + depth * 16) + "px";
    b.setAttribute("data-act", "doc-tag-pick");
    b.setAttribute("data-id", t.id);
    b.textContent = t.name || "";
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
    const tdName = document.createElement("td");
    tdName.textContent = (d > 0 ? T("(子) ") : "") + (t.name || "-");
    const tdDepth = document.createElement("td"); tdDepth.textContent = String(d + 1);
    const tdOp = document.createElement("td");
    const ren = document.createElement("button");
    ren.className = "btn btn-sm ghost"; ren.textContent = T("重命名");
    ren.onclick = () => renameDocTag(t.id, t.name);
    const del = document.createElement("button");
    del.className = "btn btn-sm ghost"; del.style.marginLeft = "6px"; del.textContent = T("删除");
    del.onclick = () => deleteDocTag(t.id, t.name);
    tdOp.appendChild(ren); tdOp.appendChild(del);
    tr.appendChild(tdName); tr.appendChild(tdDepth); tr.appendChild(tdOp);
    tbody.appendChild(tr);
  });
  if (!flat.length) tbody.innerHTML = '<tr><td colspan="3" class="empty">暂无标签，请先创建</td></tr>';
  const ps = $("docTagParent");
  ps.innerHTML = '<option value="">' + T("顶级标签") + '</option>';
  flat.forEach(({ t, d }) => {
    const o = document.createElement("option");
    o.value = t.id; o.textContent = (d > 0 ? T("(子) ") : "") + (t.name || t.id);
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
  const name = prompt(T("重命名标签："), oldName || "");
  if (name == null) return;
  const trimmed = name.trim();
  if (!trimmed) { toast(T("标签名不能为空")); return; }
  const { resp, body } = await api("/api/docs/tags/tree/" + encodeURIComponent(id), { method: "PUT", body: JSON.stringify({ name: trimmed }) });
  if (resp.ok) { toast(T("已重命名：") + trimmed); loadDocTagManage(); renderDocTagFilter(); }
  else { $("docTagMsg").textContent = (body.message || T("重命名失败")) + " (HTTP " + resp.status + ")"; }
}
async function deleteDocTag(id, name) {
  if (!confirm(T("删除标签「") + (name || id) + "」？")) return;
  const { resp, body } = await api("/api/docs/tags/tree/" + encodeURIComponent(id), { method: "DELETE" });
  if (resp.ok) { toast(T("标签已删除：") + (name || id)); loadDocTagManage(); renderDocTagFilter(); }
  else { $("docTagMsg").textContent = (body.message || T("删除失败")) + " (HTTP " + resp.status + ")"; }
}
async function renderDocTagFilter() {
  const box = $("docTagTreeBody");
  if (!box) return;
  const { resp, body } = await api("/api/docs/tags/tree");
  if (!resp.ok) return;
  box.innerHTML = "";
  renderDocTagTree(box, body.data || [], 0);
  document.querySelectorAll("#docTagTree .cat-node").forEach(b =>
    b.classList.toggle("active", b.getAttribute("data-id") === docTagFilterId));
}
async function loadDocs() {
  markDocsSub("browse");
  renderDomainStats("docsStats", DOMAIN_STATS.docs.specs, DOMAIN_STATS.docs.extras);
  renderDocTagFilter();
  const q = $("docQuery").value;
  const { resp, body } = await api("/api/docs?limit=100" + (q ? "&q=" + encodeURIComponent(q) : ""));
  const tbody = $("docsTable").querySelector("tbody");
  tbody.innerHTML = "";
  if (!resp.ok) { failMsg($("docMsg"), "文档库加载失败 (HTTP " + resp.status + ")", loadDocs); return; }
  $("mdView").classList.add("hide");
  const items = body.data && body.data.items || [];
  items.forEach(d => {
    const tr = document.createElement("tr");
        // 第253轮·判读实证 bug：后端 /api/docs 的 tags 可能是**字符串**（逗号分隔）而非数组，
    // 原代码 (d.tags||[]).join 直接抛 TypeError → forEach 中断 → 表格全空、连空态都不渲染
    // （用户看到「统计 3 篇 ↔ 列表 0 行」的矛盾）。两种形态都兼容。
    const tagText = Array.isArray(d.tags) ? d.tags.join(" / ")
      : (typeof d.tags === "string" ? d.tags.split(",").filter(Boolean).join(" / ") : "");
    tr.innerHTML = "<td>" + esc(d.title || d.id || "-") + "</td><td>" + esc((d.format || "-").toUpperCase()) + "</td><td>" + esc(tagText) + "</td>";
    const td = document.createElement("td");
    const btn = document.createElement("button");
    btn.className = "btn btn-sm";
    btn.textContent = d.format === "pdf" ? T("预览") : T("阅读");
    btn.onclick = () => previewDoc(d);
    const ddel = mkGhostSm(T("删除"), () => window.__delDoc(d.id, d.title));
    ddel.style.marginLeft = "6px";
    td.appendChild(ddel);
    td.appendChild(btn);
    tr.appendChild(td);
    tbody.appendChild(tr);
  });
  const zero = items.length === 0 && !!q;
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
    const tagText = Array.isArray(d.tags) ? d.tags.join(" / ")
      : (typeof d.tags === "string" ? d.tags.split(",").filter(Boolean).join(" / ") : "");
    tr.innerHTML = "<td>" + esc(d.title || d.id || "-") + "</td><td>" + esc((d.format || "-").toUpperCase()) + "</td><td>" + esc(tagText) + "</td>";
    const td = document.createElement("td");
    const view = document.createElement("button");
    view.className = "btn btn-sm ghost"; view.textContent = d.format === "pdf" ? T("预览") : T("阅读");
    view.onclick = () => previewDoc(d);
    td.appendChild(view);
    const del = mkGhostSm(T("删除"), () => window.__delDoc(d.id, d.title));
    del.style.marginLeft = "6px";
    td.appendChild(del);
    tr.appendChild(td);
    tbody.appendChild(tr);
  });
  $("docManageEmpty").classList.toggle("hide", items.length > 0);
  // 第258轮：同上，表底计数
  const dfoot = $("docManageCount");
  if (dfoot) dfoot.textContent = items.length ? (T("共 ") + items.length + T(" 篇（表内可滚动）")) : "";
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
  if (resp.ok) { fileInput.value = ""; $("docTitle").value = ""; $("docTags").value = ""; loadDocs(); if (!$("docsManage").classList.contains("hide")) loadDocManage(); }
}
async function previewDoc(d) {
  const { resp, body } = await api("/api/docs/" + d.id + "/preview");
  if (!resp.ok || !body.data || !body.data.url) { $("docMsg").textContent = T("取预览直链失败"); return; }
  if (d.format === "pdf") { window.open(body.data.url, "_blank"); return; }
  const { resp: r2, body: b2 } = await api("/api/docs/" + d.id + "/content");
  if (r2.ok) {
    $("mdView").classList.remove("hide");
    $("mdRender").textContent = b2.data && b2.data.text || "";
  }
}

document.addEventListener("keydown", ev => {
  const modal = $("modal");
  if (!modal || modal.classList.contains("hide")) return;
  if (ev.key === "ArrowLeft") { lbGo(-1); }
  else if (ev.key === "ArrowRight") { lbGo(1); }
});
  const pl = $("player");
  if (pl) pl.addEventListener("ended", () => musicQueueNext());
renderDomainMenu();
document.addEventListener("click", ev => { const p = ev.target && ev.target.closest ? ev.target.closest(".picker") : null; if (!p) closePickers(null); });
syncUserMenu();
route();

/* ===== 属性打标面板（taxonomy Phase2：跨域通用，模态复用）===== */
let TAX_PANEL = { domain: "", itemId: "", mine: {} };
async function openTaxPanel(domain, itemId) {
  TAX_PANEL = { domain: domain, itemId: itemId, mine: {} };
  const el = $("modalBody");
  el.innerHTML = "";
  const { resp: r2, body: b2 } = await api("/api/tax/" + domain + "/items/" + itemId + "/nodes");
  ((r2.ok && b2.data) || []).forEach(id => { TAX_PANEL.mine[id] = true; });
  const { resp: r1, body: b1 } = await api("/api/tax/" + domain + "/dimensions");
  const dims = (r1.ok && b1.data) || [];
  let any = false;
  for (const d of dims) {
    const { resp: r3, body: b3 } = await api("/api/tax/" + domain + "/dimensions/" + d.id + "/nodes");
    const nodes = (r3.ok && b3.data) || [];
    if (!nodes.length) continue;
    any = true;
    const h = document.createElement("div");
    h.style.cssText = "font-weight:600;margin:8px 0 4px;color:var(--color-ink2)";
    h.textContent = d.name;
    el.appendChild(h);
    nodes.forEach(n => {
      const row = document.createElement("label");
      row.style.cssText = "display:flex;align-items:center;gap:6px;padding:2px 0";
      const cb = document.createElement("input");
      cb.type = "checkbox"; cb.value = n.id; cb.checked = !!TAX_PANEL.mine[n.id];
      cb.dataset.was = TAX_PANEL.mine[n.id] ? "1" : "0";
      row.appendChild(cb);
      const s = document.createElement("span"); s.textContent = n.name;
      row.appendChild(s);
      el.appendChild(row);
    });
  }
  if (!any) {
    const none = document.createElement("div");
    none.style.cssText = "color:var(--color-ink3)";
    none.textContent = T("该域暂无属性维度（在对应域「管理」页创建）");
    el.appendChild(none);
  }
  const save = document.createElement("button");
  save.type = "button"; save.className = "btn btn-sm"; save.textContent = T("保存"); save.style.marginTop = "10px";
  save.onclick = () => saveTaxPanel();
  el.appendChild(save);
  openModal();
}
async function saveTaxPanel() {
  const boxes = Array.from($("modalBody").querySelectorAll("input[type=checkbox]"));
  const toLink = boxes.filter(b => b.checked && b.dataset.was !== "1").map(b => b.value);
  const toUnlink = boxes.filter(b => !b.checked && b.dataset.was === "1").map(b => b.value);
  let ok = 0, fail = 0;
  for (const id of toLink) {
    try {
      const { resp } = await api("/api/tax/" + TAX_PANEL.domain + "/items/" + TAX_PANEL.itemId + "/nodes", { method: "POST", body: JSON.stringify({ nodeId: id }) });
      resp.ok ? ok++ : fail++;
    } catch (e) { fail++; }
  }
  for (const id of toUnlink) {
    try {
      const { resp } = await api("/api/tax/" + TAX_PANEL.domain + "/items/" + TAX_PANEL.itemId + "/nodes/" + id, { method: "DELETE" });
      (resp.ok || resp.status === 204) ? ok++ : fail++;
    } catch (e) { fail++; }
  }
  closeModal();
  toast(T("属性已保存（+") + ok + (fail ? T(" 失败 ") + fail : "") + "）", fail === 0);
}

function toggleTableEmpty(tableId, emptyId) { const tb = document.getElementById(tableId); const em = document.getElementById(emptyId); if (!tb || !em) return; const rows = tb.querySelectorAll("tbody tr").length; em.classList.toggle("hide", rows > 0); }
