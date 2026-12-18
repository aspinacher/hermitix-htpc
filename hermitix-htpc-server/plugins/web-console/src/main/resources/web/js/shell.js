/* ===== js/shell.js — 视图路由与框架（DOMAINS 注册表/VIEWS/show/route/makePager/模态/ACTIONS 表）
 * 2026-12-16 批1：自 app.js（4693 行）拆分——机械移动 + 指定修复（主册 §3/§6；归属见批1 manifest）。
 * 2026-12-16 批2：统一组件落地（分册1 六组件）——makeSubnav（收编 markXxxSub ×7，ACTIONS 七动作收敛为通用 sub）/
 * makePager pageNav 模式（video 分页收编）/Modal 统一（#albumPwModal 并入 #modal 体系）/Dialog.confirm+prompt/
 * EmptyState/renderManageRows/makeFacetManage。调用侧逐域替换；行为冻结=组件化等价替换（变更点逐项披露见批2回报）。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

/* 语言切换后重绘依赖本地化的视图（设置页/媒体库树/相册栏） */
/* 2026-12-16 批1（主册 §6.4）：重绘映射 R 由 DOMAINS 注册表派生；reload=langchange 重绘覆盖（photos/video 与 route 加载不同），其余域即 load。 */
document.addEventListener("hermitix:langchange", function () {
  // 第243轮：切换语言后按当前 hash 重渲对应视图（含首页磁贴/统计/各域列表），
  // 否则 DOMAIN_STATS 等在加载期求值的标签会停留在旧语言。
  var view = (location.hash || "#home").replace("#", "") || "home";
  var R = {
    home: function () { try { if (typeof refresh === "function") refresh(); } catch (e) {} },
    audit: function () { try { if (typeof loadAudit === "function") loadAudit(); } catch (e) {} },
    settings: function () { try { if (typeof renderSettings === "function") renderSettings(); } catch (e) {} }
  };
  for (const d of DOMAINS) {
    R[d.id] = function () { const f = d.reload || d.load; try { if (typeof f === "function") f(); } catch (e) {} };
  }
  try { (R[view] || R.home)(); } catch (e) {}
  try { if (typeof loadAlbums === "function") loadAlbums(); } catch (e) {}
});


/* ===== 框架：视图路由（FP-C104 hash 路由，路由表与既有契约一致）===== */
/* ===== 域注册表（单一事实源，主册 §6.4）：DOMAINS 为唯一域清单；VIEWS/DOMAIN_LABEL/route 分支/langchange R/首页磁贴五处派生于此，新增域=只在此加一条。
   数组顺序=首页磁贴渲染顺序（与原 renderDomainTiles specs 字面量一致）。
   字段：load=路由导航加载；reload=langchange 重绘覆盖（仅 photos/video 需要）；statsKey/metricKey=/health 指标读位；liveCount=磁贴实时计数。===== */
const DOMAINS = [
  { id: "photos", label: "图片", iconId: "photos", desc: "浏览与管理照片", route: "#photos",
    load: () => { loadPhotos(); loadAlbums(); },
    reload: () => { loadPhotos(); },
    statsKey: "vision", metricKey: "photos" },
  { id: "music", label: "音乐", iconId: "music", desc: "曲目与歌单", route: "#music",
    load: () => { loadMusic(); },
    statsKey: "music", metricKey: "tracks" },
  { id: "books", label: "书籍", iconId: "books", desc: "书库与在线阅读", route: "#books",
    load: () => { loadShelf(); },
    statsKey: "book", metricKey: "books" },
  { id: "video", label: "视频", iconId: "video", desc: "媒体库与播放", route: "#video",
    load: () => { loadVideo(); },
    reload: () => { videoLibs(); loadVideoItems(); },
    statsKey: "media", metricKey: "mediaItems" },
  { id: "docs", label: "文档", iconId: "docs", desc: "文档检索与预览", route: "#docs",
    load: () => { loadDocs(); },
    statsKey: "docs", metricKey: "documents" },
  { id: "games", label: "游戏", iconId: "games", desc: "游戏库、模拟器与联机", route: "#games",
    load: () => { loadGames(); },
    liveCount: async () => (await api("/api/emulators/templates")).body.data.length },
  { id: "learn", label: "学习", iconId: "learn", desc: "卡组与间隔复习", route: "#learn",
    load: () => { loadLearn(); },
    statsKey: "learn", metricKey: "decks",
    liveCount: async () => (await api("/api/learn/decks")).body.data.length }
];
const DOM_BY_ID = Object.fromEntries(DOMAINS.map(d => [d.id, d]));
/* VIEWS=视图全集（15 项；顺序不再承载语义——show() 按集合显隐；notifications=COM-05 通知中心全视图；parental=COM-12 家长控制全视图）。 */
const VIEWS = ["login", "home", ...DOMAINS.map(d => d.id), "reader", "settings", "about", "audit", "notifications", "parental"];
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
  if (typeof refreshNotifBadge === "function") refreshNotifBadge();
}
/* ===== 第 162 轮 IA：单按钮域选择器 + 用户头像菜单 ===== */
/* 域标签表（派生自 DOMAINS 注册表，主册 §6.4）。原 7 域字面量顺序为 photos,music,games,books,video,learn,docs，
   现随注册表顺序 photos,music,books,video,docs,games,learn——唯一可见差异是域菜单按钮排序。 */
const DOMAIN_LABEL = Object.fromEntries(DOMAINS.map(d => [d.id, d.label]));
function renderDomainMenu() {
  const box = $("domainMenu");
  if (!box) return;
  box.innerHTML = "";
  Object.keys(DOMAIN_LABEL).forEach(v => {
    const b = document.createElement("button");
    b.type = "button"; b.setAttribute("data-act", "domain-pick"); // 第271轮两语句一行（800 行铁律余量；core.js 紧凑风格同款）
    b.setAttribute("data-view", v);
    b.innerHTML = (DOM_BY_ID[v] ? '<svg class="hx-ico" width="16" height="16" aria-hidden="true" style="vertical-align:-3px"><use href="#hx-ic-' + DOM_BY_ID[v].iconId + '"/></svg> ' : '') + esc(DOMAIN_LABEL[v]);
    box.appendChild(b);
  });
}
function closePickers(except) {
  ["domainMenu", "userMenu", "notifMenu"].forEach(id => {
    if (id === except) return;
    const el = $(id);
    if (el) el.classList.add("hide");
  });
  ["domainBtn", "userBtn", "notifBtn"].forEach(id => {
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
function route() {
  const h = location.hash || "#home";
  if (!token) { show("login"); return; }
  /* 2026-12-16 批1（主册 §6.2）：删除原 #transcode/#history 死分支（先命中分支在前，后书写分支不可达）。
     §6.4：七域分支由 DOMAINS 注册表派生（load 含 show）；非域视图保留显式分支。
     批2（分册1 §1）：markVideoSub 收编为 SUBNAV.video（makeSubnav 工厂实例）；加载钩子仍在 route 显式调用（与原一致）。 */
  if (h === "#transcode") { show("video"); if (SUBNAV.video) SUBNAV.video.select("transcode"); loadTranscode(); }
  else if (h === "#history") { show("video"); if (SUBNAV.video) SUBNAV.video.select("history"); loadPlaybackHistory(); }
  else if (h === "#audit") { show("audit"); loadAudit(); }
  else if (h === "#notifications") { show("notifications"); loadNotifications(); }
  else if (h === "#parental") { show("parental"); loadParental(); }
  else if (h === "#settings") { show("settings"); renderSettings(); }
  else if (h === "#about") { show("about"); }
  else if (h === "#reader") { show("reader"); }
  else {
    const dom = DOM_BY_ID[h.slice(1)];
    if (dom) { show(dom.id); dom.load(); }
    else { show("home"); refresh(); }
  }
}

/* ===== makeSubnav（批2，分册1 §1）：统一子导航工厂——收编 markVideoSub/markMusicSub/markPhotoSub/markBooksSub/markLearnSub/markDocsSub/markGamesSub ×7 =====
 * cfg: { domain, subnavId, panels: [[面板元素 id, key], ...], defaultKey, onShow(key), onAction(key) }
 * select(key)=按钮 active 切换 + 面板显隐 + onShow(key)（原 markXxxSub 体内钩子，如 video manage 加载）；
 * onAction(key) 由通用 sub 动作在 select 后调用（原 vsub/gsub 动作层加载钩子，261轮「可见性与加载分离」铁律保持）。 */
const SUBNAV = {};
function makeSubnav(cfg) {
  let cur = "";
  function select(key) {
    cur = key;
    document.querySelectorAll("#" + cfg.subnavId + " button").forEach(b =>
      b.classList.toggle("active", b.getAttribute("data-view") === key));
    (cfg.panels || []).forEach(p => {
      const el = $(p[0]);
      if (el) el.classList.toggle("hide", p[1] !== key);
    });
    if (cfg.onShow) cfg.onShow(key);
  }
  const api = { select, current: () => cur, onAction: cfg.onAction, defaultKey: cfg.defaultKey || "browse" };
  if (cfg.domain) SUBNAV[cfg.domain] = api;
  return api;
}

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
    // 批2（分册1 §1）：原 lsub/dsub/bsub/msub/psub/vsub/gsub 七动作收敛为通用 sub 动作（data-act="sub" + data-domain），
    // 按 data-domain 查 SUBNAV 注册表分发；第261轮「可见性与加载分离」由 onAction 保持（games/video 加载钩子在动作层）。
    "sub": (el) => {
      const d = el.getAttribute("data-domain") || "";
      const sub = SUBNAV[d];
      if (!sub) return;
      const v = el.getAttribute("data-view") || sub.defaultKey || "browse";
      sub.select(v);
      if (typeof sub.onAction === "function") sub.onAction(v);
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
    "create-cat": () => createCategory(),
    "reload-cats": () => loadCategoryManage(),
    "user-nav": (el) => { const v = el.getAttribute("data-view"); closePickers(null); if (v) location.hash = "#" + v; },
    "cfg-reload": () => loadAdminConfig(),
    "sp-create": () => saveStorageProfile(null),
    "sp-edit": (el) => editStorageProfile(el.getAttribute("data-id")),
    "sp-delete": (el) => deleteStorageProfile(el.getAttribute("data-id")),
    "sp-test": (el) => testStorageProfile(el.getAttribute("data-id")),
    "cfg-save": () => saveAdminConfig(),
    "app-title-save": () => saveAppTitle(),
    /* 批3（尾 init 去重，主册 §7 批3）：此处原困入灯箱 keydown / player ended 监听器注册块——
     * 已收编为 app.js wireGlobalListeners() 一次性接线（模块加载期注册一次）；此前每次打开域菜单
     * 都会重复注册 player ended 监听器（连播 next 可能双触发）、首开时重复注册灯箱 keydown。
     * 第177轮懒渲染保留：菜单为空时补渲染（引导层加载期已渲染，平时为 no-op）。 */
    "domain-menu": () => {
      const m = $("domainMenu");
      const open = m.classList.contains("hide");
      closePickers(open ? "domainMenu" : null);
      m.classList.toggle("hide", !open);
      $("domainBtn").setAttribute("aria-expanded", open ? "true" : "false");
      if (open && !m.hasChildNodes()) renderDomainMenu();
    },
    "domain-pick": (el) => { const v = el.getAttribute("data-view"); closePickers(null); if (v) location.hash = "#" + v; },
    "user-menu": () => { const m = $("userMenu"); const open = m.classList.contains("hide"); closePickers(open ? "userMenu" : null); syncUserMenu(); m.classList.toggle("hide", !open); $("userBtn").setAttribute("aria-expanded", open ? "true" : "false"); },
    "goto-login": () => show("login"),
    // 第249轮：点侧栏里的分类同时选中它所属的相册（分类是相册内的下级目录）
    "cat-pick": (el) => { photoCategoryId = el.getAttribute("data-id") || ""; const alb = el.getAttribute("data-album"); if (alb) { const sel = $("albumFilter"); if (sel) sel.value = alb; } markCategoryActive(); markAlbumActive(); syncPhotoCtx(); loadPhotos(); },
    "photo-layout": (el) => { photoLayout = el.getAttribute("data-layout") === "list" ? "list" : "grid"; localStorage.setItem("hermitix_photo_layout", photoLayout); syncLayoutToggle(); photoPager.reset(); photoPager.loadMore(); },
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
    "vlib-pick": (el) => { videoLibFilterId = el.getAttribute("data-id") || ""; markLibraryActive(); videoPager.reset(); },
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
    // 批2（分册1 §2）：原 video-page-reset/video-page-prev/video-page-next 三键随 videoPage 手工变量删除
    //（videoPager pageNav 模式接管页码状态；prev/next 按钮由工厂生成、闭包接线）。
    "video-facet-change": () => { videoPager.reset(); },
    "video-dim-create": () => createVideoDimension(),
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
let modalLastFocus = null;
function modalFocusables() {
  const nodes = Array.from($("modal").querySelectorAll("button, a[href], input, select, textarea, [tabindex]"));
  return nodes.filter(n => !n.disabled && n.tabIndex !== -1);
}
/* ===== Modal（批2，分册1 §4）：统一模态管理——#modal 单模态 + 用途注册（原 #albumPwModal 第二套并入）=====
 * Modal.open({ title, bodyEl|bodyHtml, actions:[{label,kind,onClick}], dismissable, focusTrap, onClose, focusEl, allowArrows })
 * 焦点陷阱/Tab 循环复用 app.js 既有 #modal 键盘处理；Esc/遮罩/头部关闭走 closeModal（触发 onClose）。
 * 标题语义：openModal 总是把 #modalTitle 复位为其 data-i18n 默认（照片详情）；Modal.open 的自定义标题在其后覆盖——
 * 旧调用方（showDetail/openTaxPanel 直接 openModal）标题行为与批2前一致。 */
let modalOnClose = null;
let modalArrowGuard = false;
function isModalArrowBlocked() { return modalArrowGuard; }
function modalRestoreTitle() {
  const t = $("modalTitle");
  if (!t) return;
  const k = t.getAttribute("data-i18n");
  if (k && window.I18N && window.I18N.t) t.textContent = window.I18N.t(k);
}
function openModal() {
  modalLastFocus = document.activeElement;
  $("modal").classList.remove("hide");
  modalRestoreTitle();
  const first = modalFocusables()[0];
  if (first) first.focus();
}
const Modal = {
  open(opts) {
    opts = opts || {};
    const body = $("modalBody");
    if (body) {
      body.innerHTML = "";
      if (opts.bodyEl) body.appendChild(opts.bodyEl);
      else if (opts.bodyHtml != null) body.innerHTML = opts.bodyHtml;
      if (opts.actions && opts.actions.length) {
        const bar = document.createElement("div");
        bar.className = "form-row";
        bar.style.marginTop = "10px";
        opts.actions.forEach(a => {
          const b = document.createElement("button");
          b.type = "button";
          b.className = "btn btn-sm" + (a.kind === "ghost" ? " ghost" : (a.kind === "danger" ? " danger" : ""));
          b.textContent = a.label != null ? a.label : "";
          b.onclick = () => { if (a.onClick) a.onClick(); };
          bar.appendChild(b);
        });
        body.appendChild(bar);
      }
    }
    modalOnClose = opts.onClose || null;
    modalArrowGuard = opts.allowArrows !== true;
    openModal();
    const titleEl = $("modalTitle");
    if (titleEl && opts.title != null) titleEl.textContent = opts.title;
    if (opts.focusEl && opts.focusEl.focus) opts.focusEl.focus();
  },
  close() { closeModal(); },
  isOpen() { const m = $("modal"); return !!m && !m.classList.contains("hide"); }
};
/* ===== 通用「加载更多」分页助手（usability-audit 分页族：PH1/M1/BK2/P2/A4）=====
 * 研究库反面模式 1：硬编码 limit 无翻页 = 静默丢条目。四种服务端形态一个助手适配：
 *  - offset 形态（vision/music/books）：offset=已加载数，limit=每页大小；
 *  - page   形态（audit）：page 递增，size=每页大小；
 *  - limit  形态（playback history，mapper 仅 LIMIT）：limit=已加载数+每页大小，取尾段（结果有序时稳定）；
 *  - pageNav 形态（批2，分册1 §2：video 条目 {items,total} 页码式前后翻）：页码状态由工厂持有，
 *    prev/info/next DOM 由工厂生成（挂载 cfg.bar 容器），既有三形态代码路径零改动。
 * 每视图只配 { url, size, mode, button, info, empty, render }，禁复制分页逻辑。 */
function makePager(cfg) {
  const st = { loaded: 0, page: 1, busy: false, done: false };
  /* ===== pageNav（批2）：页码式前后翻（video 条目收编；解析形态与原 loadVideoItems 一致=裸 body.items/body.total）===== */
  if (cfg.mode === "pageNav") {
    const bar = cfg.bar ? $(cfg.bar) : null;
    function ensure(id, maker) {
      let el = id ? $(id) : null;
      if (!el && id && bar) { el = maker(); el.setAttribute("id", id); bar.appendChild(el); }
      return el;
    }
    const mkBtn = (labelKey) => () => {
      const b = document.createElement("button");
      b.type = "button"; b.className = "btn ghost btn-sm";
      b.setAttribute("data-i18n", labelKey); b.textContent = T(labelKey);
      return b;
    };
    const prevBtn = ensure(cfg.prev, mkBtn("上一页"));
    const infoEl = ensure(cfg.info, () => { const s = document.createElement("span"); s.className = "msg"; return s; });
    const nextBtn = ensure(cfg.next, mkBtn("下一页"));
    function buildUrl(page) {
      const base = typeof cfg.url === "function" ? cfg.url() : cfg.url;
      const sep = base.indexOf("?") >= 0 ? "&" : "?";
      return base + sep + "size=" + cfg.size + "&page=" + page;
    }
    function paint(total) {
      const pages = Math.max(1, Math.ceil(total / cfg.size));
      if (infoEl) infoEl.textContent = T("第 ") + st.page + " / " + pages + T(" 页 · 共 ") + total + T(" 条");
      if (prevBtn) prevBtn.disabled = st.page <= 1;
      if (nextBtn) nextBtn.disabled = st.page >= pages;
    }
    async function go(page) {
      st.page = Math.max(1, Number(page) || 1);
      const { resp, body } = await api(buildUrl(st.page));
      if (!resp.ok) { if (cfg.onError) { cfg.onError(resp, body); } return; }
      const items = (body && body.items) || [];
      const total = (body && body.total) || 0;
      if (cfg.render) cfg.render(items, st.page, total);
      paint(total);
    }
    if (prevBtn) prevBtn.onclick = () => go(st.page - 1);
    if (nextBtn) nextBtn.onclick = () => go(st.page + 1);
    return { go, reset: () => go(1), st, get page() { return st.page; } };
  }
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
function closeModal() {
  $("modal").classList.add("hide");
  const cb = modalOnClose;
  modalOnClose = null;
  modalArrowGuard = false;
  if (cb) { try { cb(); } catch (e) {} }
  if (modalLastFocus && modalLastFocus.focus) modalLastFocus.focus();
  modalLastFocus = null;
}

function toggleTableEmpty(tableId, emptyId) { const tb = document.getElementById(tableId); const em = document.getElementById(emptyId); if (!tb || !em) return; const rows = tb.querySelectorAll("tbody tr").length; em.classList.toggle("hide", rows > 0); }

/* ===== EmptyState（批2，分册1 §6）：空态双态统一（empty=无数据 | zero=筛选无结果 | error=加载失败）=====
* show(container, opts)：清空容器并渲染 div.empty（纯文本 textContent，禁 HTML-in-i18n，主册 §5.2 第4条）；
* opts.action 可选主操作按钮。批次 2 消费方=renderManageRows 空态（属性维度三胞胎收编）；
 * 26 处静态 empty/zero div 已于批3 收编：EMPTY_STATES 注册表 + mountStatic（引导层一次性挂载，
 * id/class/data-i18n/文案与原静态 DOM 逐项一致；域代码 classList 切换逻辑不变——行为冻结，
 * 只换 DOM 生成方式；分册1 §6/§7、主册 §7 批3 口径）。 */
const EMPTY_STATES = [
  /* anchor 语义：after=插到该 id 元素之后（兄弟位）；before=插到该 id 元素之前；
   afterTable=插到该表格所在 .table-wrap 之后。hidden=false 默认可见（唯一处 readerEmpty）。
   注册顺序=挂载顺序（Zero 态依赖 Empty 态先挂载）。 */
  { id: "photoEmpty", after: "photoList", hidden: true, text: "暂无照片，可先扫描或上传" },
  { id: "photoZero", after: "photoEmpty", hidden: true, text: "没有匹配该条件的照片，请调整日期或分类" },
  { id: "musicEmpty", afterTable: "musicTable", hidden: true, text: "曲库为空，请先扫描音乐库" },
  { id: "musicZero", after: "musicEmpty", hidden: true, text: "没有匹配的曲目，请调整检索词" },
  { id: "trackManageEmpty", afterTable: "trackManageTable", hidden: true, text: "暂无曲目，请上传或扫描" },
  { id: "gameLibEmpty", after: "gameLibWall", hidden: true, text: "游戏库为空：点「添加游戏」手动建档，或到管理页从 Steam 导入、上传 ROM" },
  { id: "gameTplEmpty", after: "gameTplGroups", hidden: true, text: "暂无模拟器模板" },
  { id: "gameProfEmpty", afterTable: "gameProfTable", hidden: true, text: "还没有我的模拟器：从模板一键启用，或直接登记本机模拟器" },
  { id: "roomEmpty", afterTable: "roomTable", hidden: true, text: "暂无进行中的房间" },
  { id: "gameDevEmpty", afterTable: "gameDevTable", hidden: true, text: "暂无已授权设备" },
  { id: "gameSyncEmpty", afterTable: "gameSyncTable", hidden: true, text: "尚未拉取同步数据" },
  { id: "videoLibEmpty", afterTable: "videoLibTable", hidden: true, text: "尚无媒体库，请先创建" },
  { id: "videoItemEmpty", afterTable: "videoItemTable", hidden: true, text: "无条目，请先创建库并扫描" },
  { id: "videoItemZero", after: "videoItemEmpty", hidden: true, text: "没有匹配该库的条目，请调整筛选或先扫描" },
  { id: "tcTaskEmpty", afterTable: "tcTaskTable", hidden: true, text: "暂无转码任务" },
  { id: "historyEmpty", afterTable: "historyTable", hidden: true, text: "暂无播放记录，去视频域播放一条即可续播" },
  { id: "shelfEmpty", afterTable: "shelfTable", hidden: true, text: "书架为空，请先上传书籍" },
  { id: "shelfZero", after: "shelfEmpty", hidden: true, text: "没有匹配的书籍，请调整检索词" },
  { id: "bookCatEmpty", afterTable: "bookCatTable", hidden: true, text: "暂无分类，请先创建顶级分类" },
  { id: "readerEmpty", before: "pdfArea", hidden: false, text: "请从书籍域选择一本书开始阅读" },
  { id: "deckEmpty", afterTable: "deckTable", hidden: true, text: "暂无卡组，请先创建卡组" },
  { id: "docsEmpty", afterTable: "docsTable", hidden: true, text: "暂无文档，请先上传" },
  { id: "docsZero", after: "docsEmpty", hidden: true, text: "没有匹配的文档，请调整检索词" },
  { id: "docManageEmpty", afterTable: "docManageTable", hidden: true, text: "暂无文档，请先上传" },
  { id: "docTagEmpty", afterTable: "docTagTable", hidden: true, text: "暂无标签，请先创建顶级标签" },
  { id: "storageEmpty", afterTable: "storageTable", hidden: true, text: "暂无存储配置，请先新建（或沿用环境变量注入的默认配置）" },
];
const EmptyState = {
  node(opts) {
    opts = opts || {};
    const d = document.createElement("div");
    d.className = "empty";
    d.textContent = opts.text != null ? opts.text : "";
    return d;
  },
  show(container, opts) {
    if (!container) return null;
    container.innerHTML = "";
    const d = EmptyState.node(opts);
    container.appendChild(d);
    if (opts && opts.action && opts.action.label) {
      const b = mkGhostSm(opts.action.label, opts.action.onAct);
      b.style.marginTop = "8px";
      container.appendChild(b);
    }
    return d;
  },
  hide(container) {
    if (!container) return;
    Array.from(container.children).forEach(n => {
      if (n.classList && n.classList.contains("empty")) n.remove();
    });
  },
  auto(tableEl, cfg) {
    // 表格自动判空（分册1 §6）：0 行 → empty（isZero() 真 → zero）；有行 → 清空。批次 2 暂无调用点
    //（toggleTableEmpty 的调用点在批1拆分后已归零，其本体保留作静态 div 切换兼容）；批次 3 接入静态 div。
    if (!tableEl) return;
    const container = cfg && cfg.container;
    if (!container) return;
    const rows = tableEl.querySelectorAll("tbody tr").length;
    if (rows > 0) { EmptyState.hide(container); return; }
    const spec = (cfg && typeof cfg.isZero === "function" && cfg.isZero()) ? cfg.zero : cfg.empty;
    if (spec) EmptyState.show(container, spec);
  },
  /* 批3：静态空态挂载（app.js 引导层 route() 之前调用一次）。harness stub 环境无
   parentNode/insertBefore → 整体跳过（harness 不校验挂载 DOM；真实 DOM 由 $(id) 幂等守卫防重复）。 */
  mountStatic() {
    EMPTY_STATES.forEach(spec => {
      if (!spec || $(spec.id)) return;
      let ref = null;
      if (spec.after) ref = $(spec.after);
      else if (spec.before) ref = $(spec.before);
      else if (spec.afterTable) { const tb = $(spec.afterTable); ref = (tb && tb.parentNode) ? tb.parentNode : null; }
      if (!ref || !ref.parentNode || typeof ref.parentNode.insertBefore !== "function") return;
      const d = document.createElement("div");
      d.id = spec.id;
      d.className = "empty" + (spec.hidden === false ? "" : " hide");
      d.setAttribute("data-i18n", spec.text);
      d.textContent = spec.text;
      if (spec.before) ref.parentNode.insertBefore(d, ref);
      else ref.parentNode.insertBefore(d, ref.nextSibling);
    });
  }
};

/* ===== renderManageRows（批2，分册1 §3）：通用管理行——box 内逐行渲染 label + 操作按钮，空态走 EmptyState =====
 * cfg: { label(it)->string|Node, ops(it)->[button], empty(文案键，渲染时经 T() 本地化),
 *        rowStyle?(it)->cssText（批3：树行深度缩进等），extras?(it)->[Node]（批3：cm-name 尾部徽标节点） }。
* 行 DOM 与手写 cm-row 一致：div.cm-row > span.cm-name + span.cm-ops。 */
function renderManageRows(box, items, cfg) {
  if (!box) return;
  box.innerHTML = "";
  (items || []).forEach(it => {
    const row = document.createElement("div");
    row.className = "cm-row";
    /* 批3（分册1 §3，相册/分类/歌单行收编）：可选扩展——rowStyle/extras/label-Node；
     * 无扩展时行为与批2 完全一致（makeFacetManage 三域调用侧不受影响）。 */
    if (typeof cfg.rowStyle === "function") { const rs = cfg.rowStyle(it); if (rs) row.style.cssText = rs; }
    const name = document.createElement("span");
    name.className = "cm-name";
    const lab = cfg.label(it);
    if (lab && typeof lab === "object" && typeof lab.appendChild === "function") name.appendChild(lab);
    else name.textContent = lab;
    if (typeof cfg.extras === "function") { ((cfg.extras(it)) || []).forEach(n => { if (n) name.appendChild(n); }); }
    const ops = document.createElement("span");
    ops.className = "cm-ops";
    ((cfg.ops && cfg.ops(it)) || []).forEach(b => ops.appendChild(b));
    row.appendChild(name); row.appendChild(ops);
    box.appendChild(row);
  });
  if (!(items || []).length && cfg && cfg.empty != null) {
    EmptyState.show(box, { kind: "empty", text: T(cfg.empty) });
  }
}

/* ===== makeFacetManage（批2，分册1 §3）：域参数化属性维度管理——收编 renderMusicFacetManage/renderVideoFacetManage/renderBookFacetManage 三胞胎 =====
 * cfg: { domain, boxId, selId, onReload, empty(文案键), delConfirm(node)->string }
 * load()=拉维度列表（/api/tax/{domain}/dimensions + nodes）→ 填 facet 筛选 optgroup → 渲染管理行；
 * ＋值/删除值走 Dialog.prompt/confirm（原 prompt/confirm 语义保持：取消=null 中止、空名 toast、成功 onReload）。 */
function makeFacetManage(cfg) {
  let facets = [];
  async function load() {
    try {
      const { resp, body } = await api("/api/tax/" + cfg.domain + "/dimensions");
      if (!resp.ok) return;
      const dims = body.data || [];
      facets = [];
      for (const d of dims) {
        const r2 = await api("/api/tax/" + cfg.domain + "/dimensions/" + d.id + "/nodes");
        facets.push({ id: d.id, name: d.name, nodes: (r2.resp.ok ? r2.body.data : []) || [] });
      }
    } catch (e) { facets = []; }
    const sel = $(cfg.selId);
    if (sel) {
      const keep = sel.value;
      sel.innerHTML = '<option value="">' + T("全部属性") + '</option>';
      facets.forEach(f => {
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
    renderManage();
  }
  function renderManage() {
    const box = $(cfg.boxId);
    if (!box) return;
    renderManageRows(box, facets, {
      label: (f) => f.name + "（" + f.nodes.length + "）",
      ops: (f) => {
        const out = [];
        out.push(mkGhostSm(T("＋值"), async () => {
          const name2 = await Dialog.prompt({ title: T("在「") + f.name + T("」下新增属性值："), value: "" });
          if (name2 == null) return;
          const t = name2.trim();
          if (!t) { toast(T("名称不能为空"), false); return; }
          api("/api/tax/" + cfg.domain + "/dimensions/" + f.id + "/nodes", { method: "POST", body: JSON.stringify({ name: t }) })
            .then(({ resp, body }) => {
              if (resp.ok) { toast(T("已新增：") + t); cfg.onReload(); }
              else toast((body.message || T("创建失败")) + " (HTTP " + resp.status + ")", false);
            });
        }));
        (f.nodes || []).forEach(n => {
          out.push(mkGhostSm(n.name + " ×", async () => {
            if (!(await Dialog.confirm({ message: cfg.delConfirm(n), danger: true }))) return;
            api("/api/tax/" + cfg.domain + "/dimensions/" + f.id + "/nodes/" + n.id, { method: "DELETE" })
              .then(({ resp, body }) => {
                if (resp.ok || resp.status === 204) { toast(T("已删除：") + n.name); cfg.onReload(); }
                else toast((body.message || T("删除失败")) + " (HTTP " + resp.status + ")", false);
              });
          }));
        });
        return out;
      },
      empty: cfg.empty
    });
  }
  return { load, render: renderManage, get facets() { return facets; } };
}

/* ===== Dialog（批2，分册1 §5）：confirm/prompt 替代原生对话框（Promise 化，42 处调用侧全量替换）=====
 * Dialog.confirm({ title?, message, danger? }) → Promise<boolean>（取消/Esc/遮罩=false；危险操作 danger 红态）。
 * Dialog.prompt({ title?, label?, value?, validate? }) → Promise<string|null>（取消=null；label 支持多行 pre-line）。
 * 实现=Modal 用例（复用焦点陷阱/键盘）；按钮文案走 act.confirm/act.cancel 既有命名空间键；
 * 语义对齐原生：prompt 返回原始串（含空串，调用侧保留原有空名检查），validate 仅在显式提供时生效。 */
const Dialog = {
  confirm(opts) {
    opts = opts || {};
    return new Promise((resolve) => {
      let settled = false;
      const settle = (v) => { if (!settled) { settled = true; resolve(v); } };
      const body = document.createElement("div");
      const msg = document.createElement("div");
      msg.textContent = opts.message != null ? opts.message : "";
      body.appendChild(msg);
      Modal.open({
        title: opts.title != null ? opts.title : T("ui.dialog.confirm"),
        bodyEl: body,
        actions: [
          { label: T("act.confirm"), kind: opts.danger ? "danger" : "primary", onClick: () => { settle(true); Modal.close(); } },
          { label: T("act.cancel"), kind: "ghost", onClick: () => { Modal.close(); } }
        ],
        onClose: () => settle(false)
      });
      const btns = $("modalBody") ? $("modalBody").querySelectorAll("button") : [];
      if (btns.length) { const cancelBtn = btns[btns.length - 1]; if (cancelBtn.focus) cancelBtn.focus(); }
    });
  },
  prompt(opts) {
    opts = opts || {};
    return new Promise((resolve) => {
      let settled = false;
      const settle = (v) => { if (!settled) { settled = true; resolve(v); } };
      const body = document.createElement("div");
      if (opts.label != null) {
        const l = document.createElement("div");
        l.style.whiteSpace = "pre-line";
        l.textContent = opts.label;
        body.appendChild(l);
      }
      const input = document.createElement("input");
      input.type = "text";
      input.value = opts.value != null ? String(opts.value) : "";
      body.appendChild(input);
      const err = document.createElement("div");
      body.appendChild(err);
      const submit = () => {
        const v = input.value;
        if (typeof opts.validate === "function") {
          const r = opts.validate(v);
          if (r !== true) { err.textContent = (typeof r === "string") ? r : ""; return; }
        }
        settle(v); Modal.close();
      };
      input.addEventListener("keydown", (ev) => { if (ev.key === "Enter") { ev.preventDefault(); submit(); } });
      Modal.open({
        title: opts.title != null ? opts.title : (opts.label != null ? String(opts.label).split("\n")[0] : T("ui.dialog.confirm")),
        bodyEl: body,
        actions: [
          { label: T("act.confirm"), kind: "primary", onClick: submit },
          { label: T("act.cancel"), kind: "ghost", onClick: () => { Modal.close(); } }
        ],
        onClose: () => settle(null),
        focusEl: input
      });
    });
  }
};

  HX.shell = Object.assign(HX.shell || {}, {
    show, renderDomainMenu, closePickers, syncUserMenu,
    modalFocusables, openModal, makePager, closeModal, isModalArrowBlocked,
    toggleTableEmpty, route, DOMAINS, DOM_BY_ID,
    makeSubnav, SUBNAV, Modal, Dialog, EmptyState, EMPTY_STATES, renderManageRows, makeFacetManage,
    ACTIONS,
  });

  /* shell 为依赖链次脚本：各域/视图文件加载期创建分页器实例（makePager）与子导航实例（makeSubnav）需要全局 makePager/makeSubnav，
     故 shell 在 IIFE 末尾自暴露自身 API（同 core 模式；app.js 别名表仍为全量全局面的唯一事实源，重复赋同一引用幂等）。 */
  for (const k of Object.keys(HX.shell)) {
    if (k !== '__live') globalThis[k] = HX.shell[k];
  }
  for (const [name, h] of Object.entries(HX.shell.__live || {})) {
    Object.defineProperty(globalThis, name, { get: h.get, set: h.set, configurable: true });
  }
})();
