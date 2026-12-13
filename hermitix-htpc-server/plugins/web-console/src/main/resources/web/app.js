
const $ = id => document.getElementById(id);
let token = localStorage.getItem("hermitix_token") || localStorage.getItem("hermitix.token") || "";

/* ===== 框架：视图路由（FP-C104 hash 路由，路由表与既有契约一致）===== */
// 第 156 轮：补 transcode/history（第 75 轮「VIEWS 漏项=白屏」教训复发——漏项视图进入后内容区全空；
// 此两类此前不在路由表，因 console JS 从未在真实浏览器执行，冒烟与 harness 均失明）。
const VIEWS = ["login", "home", "video", "transcode", "history", "audit", "music", "photos", "books", "reader", "learn", "docs", "settings", "about"];
function show(view) {
  for (const v of VIEWS) {
    const el = $("view-" + v);
    if (el) el.classList.toggle("hide", v !== view);
  }
  // 第 156 轮 IA 重构：域切换改为顶栏按钮组（原 data-nav 链接改 .domains button + data-view）。
  const cur = $("domainCurrent");
  const vlabel = (view === "transcode" || view === "history") ? "视频" : (DOMAIN_LABEL[view] || view);
  if (cur) cur.textContent = vlabel;
  // 右上角登录态：已登录=退出钮+头像；未登录=登录钮（域按钮组此时由 CSS 隐藏，只露登录页）。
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
// 第 163 轮（用户反馈：域切换应该只有域，不要啥都放上去；转码/播放历史回归各自域）。
const DOMAIN_LABEL = {
  photos: "图片", music: "音乐", books: "书籍", video: "视频",
  learn: "学习", docs: "文档"
};
const VIDEO_SUBS = { items: "媒体库", transcode: "转码", history: "播放历史" };
function markVideoSub(sub) {
  document.querySelectorAll("#videoSubnav button").forEach(b =>
    b.classList.toggle("active", b.getAttribute("data-view") === sub));
  const items = $("videoItems"), manage = $("videoManage");
  if (items) items.classList.toggle("hide", sub !== "items");
  if (manage) manage.classList.toggle("hide", sub !== "manage");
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
  if (name) name.textContent = logged ? ("已登录：" + u) : "未登录";
  const li = $("userLoginItem"), lo = $("userLogoutItem");
  if (li) li.classList.toggle("hide", logged);
  if (lo) lo.classList.toggle("hide", !logged);
  const badge = $("userBadge"), guest = $("userGuest");
  if (badge) { badge.classList.toggle("hide", !logged); if (logged) badge.textContent = (u || "?").slice(0, 1).toUpperCase(); }
  if (guest) guest.classList.toggle("hide", logged);

}
async function renderSettings() {
  const acc = $("settingsAccount"), ses = $("settingsSession"), srv = $("settingsServer");
  if (!acc || !ses || !srv) return;
  const u = localStorage.getItem("hermitix_user") || "(未知)";
  const tok = localStorage.getItem("hermitix_token") ? "存在" : "缺失";
  const ref = localStorage.getItem("hermitix_refresh") ? "存在" : "缺失";
  acc.innerHTML = "";
  kvRow(acc, "用户名", u);
  kvRow(ses, "access token", tok);
  kvRow(ses, "refresh token", ref);
  try {
    const { body } = await api("/health");
    kvRow(srv, "整体状态", body.status || "-");
    // 第 192 轮：对象存储端点只读展示（media /api/health 免鉴权；兑现设置页承诺，禁假数据）。
    try {
      const st = await api("/api/health");
      kvRow(srv, "对象存储端点", st.ok && st.body && st.body.storage ? st.body.storage : "不可用");
    } catch (e) {
      kvRow(srv, "对象存储端点", "不可用");
    }
    kvRow(srv, "readiness", body.readiness || "-");
    const plugins = body.plugins || [];
    kvRow(srv, "插件数", String(plugins.length));
    kvRow(srv, "已启动", String(plugins.filter(p => p.state === "STARTED").length));
    // 第 183 轮：插件清单（id+版本+状态徽章；真实 /health 数据）。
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
        b.textContent = p.state || "-";
        t3.appendChild(b);
        tr.appendChild(t1); tr.appendChild(t2); tr.appendChild(t3);
        tb.appendChild(tr);
      });
      if (!plugins.length) {
        const tr = document.createElement("tr");
        const td = document.createElement("td");
        td.colSpan = 3;
        td.textContent = "无插件数据";
        tr.appendChild(td);
        tb.appendChild(tr);
      }
    }
  } catch (e) {
    srv.innerHTML = "";
    kvRow(srv, "状态", "加载失败");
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
  else if (h === "#transcode") { show("transcode"); loadTranscode(); }
  else if (h === "#history") { show("history"); loadPlaybackHistory(); }
  else if (h === "#music") { show("music"); loadMusic(); }
  else if (h === "#photos") { show("photos"); loadPhotos(); loadAlbums(); }
  else if (h === "#books") { show("books"); loadShelf(); }
  else if (h === "#learn") { show("learn"); loadLearn(); }
  else if (h === "#docs") { show("docs"); loadDocs(); }
  // 第 163 轮：转码/播放历史=视频域子页（经视频域子导航进入，域名保持视频）。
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
// ㊿+40轮：CSP 合规迁移——script-src self 不含 unsafe-inline 时按 CSP 规范会阻断行内事件处理器属性。
// 一次性把全部 [onclick] 属性迁为 addEventListener（HTML 结构零改，行为等价；禁 unsafe-inline 放宽）。
// 同时把少量隐式全局（select 的 onchange）一并迁（此函数只迁带 onclick 属性的，select 另行处理）。

// CSP 彻底合规（第 155 轮·用户 GUI 反馈「页面完全不对」根因）：script-src self 既阻断内联
// <script>（已外置为 app.js），也阻断内联事件属性与 eval。原 (0,eval) 迁移器同样被禁。
// 正解=静态事件委托：HTML 元素带 data-act="<动作名>[ <参数>]"，此处集中绑定，零 eval。
(function bindActions() {
  const ACTIONS = {
    logout: () => logout(),
    // 第 156 轮 IA 重构：左上 logo 点击回首页；域按钮按 data-view 切 hash；登录钮回登录视图。
    home: () => { location.hash = "#home"; },
    nav: (el) => { const v = el.getAttribute("data-view"); if (v) location.hash = "#" + v; },
    // 第 189 轮：书籍多级分类 CRUD 与筛选。
    "bcat-create": () => createBookCat(),
    "bcat-reload": () => loadBookCatManage(),
    "bcat-pick": (el) => { bookCatFilterId = el.getAttribute("data-id") || ""; renderBookCatFilter(); shelfPager.reset(); shelfPager.loadMore(); },
    // 第 185 轮：docs 多级标签 CRUD 与筛选。
    "doc-tag-create": () => createDocTag(),
    "doc-tag-reload": () => loadDocTagManage(),
    "doc-tag-pick": (el) => { docTagFilterId = el.getAttribute("data-id") || ""; renderDocTagFilter(); loadDocs(); },
    // 第 179 轮：播放器队列手动切歌。
    "music-prev": () => musicQueuePrev(),
    "music-next": () => musicQueueNext(),
    // 第 178 轮：epub 阅读控件。
    "epub-prev": () => epubPage(-1),
    "epub-next": () => epubPage(1),
    "epub-font-dec": () => epubFontStep(-10),
    "epub-font-inc": () => epubFontStep(10),
    // 第 177 轮：图片灯箱导航。
    "lb-prev": () => lbGo(-1),
    "lb-next": () => lbGo(1),
    // 第 169 轮：学习域复习/管理子导航。
    lsub: (el) => markLearnSub(el.getAttribute("data-view") || "browse"),
    // 第 168 轮：文档域浏览/管理子导航。
    dsub: (el) => markDocsSub(el.getAttribute("data-view") || "browse"),
    // 第 166 轮：书籍域浏览/管理子导航。
    bsub: (el) => markBooksSub(el.getAttribute("data-view") || "browse"),
    // 第 165 轮：音乐域浏览/管理子导航。
    msub: (el) => markMusicSub(el.getAttribute("data-view") || "browse"),
    // 第 164 轮：图片域「浏览/管理」子导航 + 分类 CRUD。
    psub: (el) => markPhotoSub(el.getAttribute("data-view") || "browse"),
    "create-cat": () => createCategory(),
    "reload-cats": () => loadCategoryManage(),
    // 第 163 轮：视频域子导航 + 用户菜单导航（设置/关于/审计）。
    vsub: (el) => {
    const v = el.getAttribute("data-view");
    if (v === "transcode" || v === "history") { location.hash = "#" + v; }
    else { markVideoSub(v || "items"); }
  },
    "user-nav": (el) => { const v = el.getAttribute("data-view"); closePickers(null); if (v) location.hash = "#" + v; },
    // V8 多级库树（第 161 轮）：点库节点=筛选+回第 1 页。
    // 第 162 轮：单按钮域选择器 + 用户头像菜单（用户反馈：一排按钮改一个按钮；头像按钮点开菜单）。
    "domain-menu": () => { const m = $("domainMenu"); const open = m.classList.contains("hide"); closePickers(open ? "domainMenu" : null); m.classList.toggle("hide", !open); $("domainBtn").setAttribute("aria-expanded", open ? "true" : "false"); if (open && !m.hasChildNodes()) // 第 177 轮：灯箱键盘导航（模态打开时左右键翻页；Esc 既有路径关闭）。
document.addEventListener("keydown", ev => {
  const modal = $("modal");
  if (!modal || modal.classList.contains("hide")) return;
  if (ev.key === "ArrowLeft") { lbGo(-1); }
  else if (ev.key === "ArrowRight") { lbGo(1); }
});
  // 第 178 轮：连播（播放结束自动下一首）。
  const pl = $("player");
  if (pl) pl.addEventListener("ended", () => musicQueueNext());
renderDomainMenu(); },
    "domain-pick": (el) => { const v = el.getAttribute("data-view"); closePickers(null); if (v) location.hash = "#" + v; },
    "user-menu": () => { const m = $("userMenu"); const open = m.classList.contains("hide"); closePickers(open ? "userMenu" : null); syncUserMenu(); m.classList.toggle("hide", !open); $("userBtn").setAttribute("aria-expanded", open ? "true" : "false"); },
    "goto-login": () => show("login"),
    // V7 多级分类树（第 158 轮）：点分类节点=设筛选+重载照片列表。
    "cat-pick": (el) => { photoCategoryId = el.getAttribute("data-id") || ""; markCategoryActive(); loadPhotos(); },
    "vlib-pick": (el) => { videoLibFilterId = el.getAttribute("data-id") || ""; videoPage = 1; markLibraryActive(); loadVideoItems(); },
    // 第 159 轮：音乐三级树——artist 展开收起、album 精确 scope、返回全部。
    "artist-toggle": (el) => toggleArtistAlbums(el.getAttribute("data-id")),
    "album-scope": (el) => scopeAlbumTracks(el.getAttribute("data-id"), el.getAttribute("data-name")),
    "music-scope-all": () => musicScopeAll(),
    login: () => login(),
    register: () => register(),
    toggleReg: () => toggleReg(),
    refresh: () => refresh(),
    scanPhotos: () => scanPhotos(),
    loadPhotos: () => loadPhotos(),
    "photo-upload-pick": () => document.getElementById("photoUpload").click(),
    "photo-upload": (el) => uploadPhotos(el),
    "photo-more": () => photoPager.loadMore(),
    "create-album": () => createAlbum(),
    scanMusic: () => scanMusic(),
    "music-search": () => { musicPager.reset(); musicPager.loadMore(); },
    "music-more": () => musicPager.loadMore(),
    "video-lib-create": () => createVideoLibrary(),
    "video-upload": (el) => uploadVideos(el),
    "video-page-reset": () => { videoPage = 1; loadVideoItems(); },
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
    grade: (n) => gradeCard(Number(n)),
    "doc-upload": () => uploadDoc(),
    "docs-load": () => loadDocs(),
    "audit-load": () => loadAudit(),
    "audit-more": () => auditPager.loadMore(),
    "close-modal": () => closeModal()
  };
  // data-act 参数语义："photo-upload self"=委托目标即 file input；"video-upload videoFile"=
  // 按 id 取 file input；"grade N"=评分档位；其余动作忽略参数。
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
    const name = el.getAttribute("data-act").split(" ")[0];
    if (name === "loadPhotos") { ev.preventDefault(); loadPhotos(); }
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
  // ㊿+30轮：401 -> 用 refresh 换新 token 后重试一次（_retried 防循环；刷新失败保持 401 透传）。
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
      // refresh 轮换：新 refresh 一并落盘（旧 refresh 失效）。
      if (body.data.refresh) localStorage.setItem("hermitix_refresh", body.data.refresh);
      return true;
    }
    expireSession();
    return false;
  } catch (e) { expireSession(); return false; }
}
// ㊿+43轮：refresh 失败 = 会话真正过期（非瞬时错误）→ 清三键 + 回登录页 + 明确提示（usability-audit L2 高）：
// 否则各视图只显示「加载失败 (HTTP 401)」，用户不知道该重新登录。
function expireSession() {
  token = "";
  localStorage.removeItem("hermitix_token");
  localStorage.removeItem("hermitix.token");
  localStorage.removeItem("hermitix_refresh");
  localStorage.removeItem("hermitix_user");
  show("login");
  $("loginMsg").textContent = "登录已过期，请重新登录";
}
function toast(msg, ok = true) {
  // usability-audit G3：toast 容器补 aria-live（读屏播报成功/失败；此前完全不播报）。
  const box = $("toastBox");
  if (box && !box.getAttribute("role")) { box.setAttribute("role", "status"); box.setAttribute("aria-live", "polite"); }
  const t = document.createElement("div");
  t.className = "toast" + (ok ? "" : " err");
  t.textContent = msg;
  $("toastBox").appendChild(t);
  setTimeout(() => { t.classList.add("out"); setTimeout(() => t.remove(), 320); }, 3200);
}
// usability-audit G5：模态焦点管理（打开时焦点进入面板、Tab 圈禁、关闭后焦点回归触发元素；
// 原焦点不进入不圈禁不回归，键盘用户进得去出不来）。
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
// usability-audit P5：相对时间助手（「x 分钟前」；ISO 串解析失败时退回原始截断串，禁抛错）。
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
  // url 可为字符串或函数（筛选条件变化时由调用方重建，如照片的日期/分类）。
  function url() {
    const base = typeof cfg.url === "function" ? cfg.url() : cfg.url;
    const sep = base.indexOf("?") >= 0 ? "&" : "?";
    if (cfg.mode === "offset") return base + sep + "limit=" + cfg.size + "&offset=" + st.loaded;
    if (cfg.mode === "page") return base + sep + "size=" + cfg.size + "&page=" + st.page;
    return base + sep + "limit=" + (st.loaded + cfg.size);
  }
  function paint(total) {
    if (info) info.textContent = "已加载 " + st.loaded + (total != null ? " / 共 " + total : "") + " 条";
    if (btn) {
      btn.disabled = st.done || st.busy;
      btn.textContent = st.done ? "已全部加载" : "加载更多";
    }
  }
  async function loadMore() {
    if (st.busy || st.done) return;
    st.busy = true; if (btn) btn.textContent = "加载中…";
    const { resp, body } = await api(url());
    st.busy = false;
    if (!resp.ok) {
      paint(); if (btn) btn.textContent = "加载更多";
      if (cfg.onError) { cfg.onError(resp, body); }
      // ㊿+45轮：兜底——未配 onError 的 pager 也禁静默（第 114 轮 pager 化把 BK1 族修复打回：
      // 加载失败经助手集中处理后无任何可见反馈，视图显示空态文案伪装「没数据」）。
      else if (info) { info.textContent = "加载失败 (HTTP " + resp.status + ")，请重试"; }
      return;
    }
    let items, total = null;
    if (cfg.mode === "page") { total = body.total; items = body.events || []; }
    else if (cfg.mode === "offset") { items = body.data && body.data.items || []; }
    else { items = Array.isArray(body) ? body : body.data || []; }
    if (cfg.mode === "limit" && st.loaded > 0) items = items.slice(st.loaded); // 累加形态只渲染新增尾段
    const rendered = cfg.render(items, st.loaded === 0);
    st.loaded += items.length;
    if (cfg.mode === "page") st.page += 1;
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
// usability-audit L1：全站 Enter 提交（单点监听，禁逐视图复制）。Enter 在输入框/下拉内触发对应主操作。
document.addEventListener("keydown", e => {
  // usability-audit LE5：复习区数字键 1-4 评分（0=忘记/1=困难/2=正确/3=简单）。
  if (e.target && (e.target.tagName === "INPUT" || e.target.tagName === "SELECT")) return;
  if (!$("reviewArea").classList.contains("hide") && ["1", "2", "3", "4"].includes(e.key)) {
    e.preventDefault();
    gradeCard(Number(e.key) - 1);
    return;
  }
  // 第 198 轮：Anki 式快捷键——空格=显示答案（已显示则按「正确」提交）。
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
    bookQuery: loadShelf, docQuery: loadDocs, tcTaskId: queryTranscode, videoLibName: createVideoLibrary };
  const fn = map[id];
  if (fn) { e.preventDefault(); fn(); }
  else if (id === "videoTitle") { e.preventDefault(); document.getElementById("videoFile").click(); }
});
// XSS 防护：用户可控字段进 innerHTML 前必须转义（标题/作者/tags/批注正文/审计 detail 全部是
// 用户可控数据：文件名、书名、批注内容均可达）。textContent 赋值不受影响，仅 innerHTML 拼接需要。
function esc(s) {
  return String(s == null ? "" : s)
    .replace(/&/g, "&" + "amp;")
    .replace(/</g, "&" + "lt;")
    .replace(/>/g, "&" + "gt;")
    .replace(/"/g, "&" + "quot;")
    .replace(/'/g, "&" + "#39;");
}
// ㊿+38轮：错误态统一呈现（Cloudscape 三态规范的错误态）——失败文案 + 行内重试按钮（autoClick 自动触发重试）。
function failMsg(el, text, retryFn) {
  // ㊿+43轮：usability-audit 教训（P1 同款类）——元素缺失时禁抛（否则整视图渲染中断）。
  if (!el) return;
  el.textContent = text + " ";
  if (typeof retryFn !== "function") return;
  const b = document.createElement("button");
  b.className = "btn ghost btn-sm"; b.textContent = "重试";
  b.onclick = retryFn;
  el.appendChild(b);
}
function closeModal() {
  $("modal").classList.add("hide");
  // G5：焦点回归触发元素（禁焦点丢失回文档起点）。
  if (modalLastFocus && modalLastFocus.focus) modalLastFocus.focus();
  modalLastFocus = null;
}
// G5：Tab 圈禁在模态内（前引到最后、后引到最前）。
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
  $("regToggle").textContent = toReg ? "已有账号？返回登录" : "没有账号？注册新账号";
  $("loginMsg").textContent = "";
  $("regMsg").textContent = "";
}
async function login() {
  $("loginMsg").textContent = "";
  // usability-audit L5：提交期间禁用按钮 + 「登录中…」（防网络慢时重复提交多次登录请求）。
  const btn = document.querySelector("#loginForm button");
  if (btn && btn.disabled) return;
  if (btn) { btn.disabled = true; btn.textContent = "登录中…"; }
  const { resp, body } = await api("/api/auth/login", {
    method: "POST",
    body: JSON.stringify({ username: $("username").value, password: $("password").value })
  });
  if (btn) { btn.disabled = false; btn.textContent = "登录"; }
  if (resp.ok && body.data && body.data.access) {
    token = body.data.access;
    // 第 156 轮：存用户名供右上角头像（首字母 + title）；登出一并清（见 logout）。
    localStorage.setItem("hermitix_user", $("username").value || "?");
    // ㊿+26轮：双页共享会话——写两键（播放器页读 hermitix.token，本页读 hermitix_token）。
    localStorage.setItem("hermitix_token", token);
    localStorage.setItem("hermitix.token", token);
    // ㊿+30轮：存 refresh（token 30 分钟过期；api() 401 时自动刷新重试一次）。
    if (body.data.refresh) localStorage.setItem("hermitix_refresh", body.data.refresh);
    // 第 177 轮：灯箱键盘导航（模态打开时左右键翻页；Esc 既有路径关闭）。
document.addEventListener("keydown", ev => {
  const modal = $("modal");
  if (!modal || modal.classList.contains("hide")) return;
  if (ev.key === "ArrowLeft") { lbGo(-1); }
  else if (ev.key === "ArrowRight") { lbGo(1); }
});
  // 第 178 轮：连播（播放结束自动下一首）。
  const pl = $("player");
  if (pl) pl.addEventListener("ended", () => musicQueueNext());
renderDomainMenu();
document.addEventListener("click", ev => { const p = ev.target && ev.target.closest ? ev.target.closest(".picker") : null; if (!p) closePickers(null); });
syncUserMenu();
route();
  } else {
    $("loginMsg").textContent = (body.message || "登录失败") + " (HTTP " + resp.status + ")";
  }
}
async function register() {
  $("regMsg").textContent = "";
  // usability-audit L5（注册同款）：提交期间禁用 + 「注册中…」。
  const btn = document.querySelector("#regForm button");
  if (btn && btn.disabled) return;
  if (btn) { btn.disabled = true; btn.textContent = "注册中…"; }
  const restore = () => { if (btn) { btn.disabled = false; btn.textContent = "注册"; } };
  const { resp, body } = await api("/api/auth/register", {
    method: "POST",
    body: JSON.stringify({ username: $("regUsername").value, password: $("regPassword").value })
  });
  if (resp.ok) {
    toast("注册成功，请登录");
    $("username").value = $("regUsername").value;
    toggleReg();
  } else {
    $("regMsg").textContent = (body.message || "注册失败") + " (HTTP " + resp.status + ")";
  }
  restore();
}
function logout() {
  token = "";
  // ㊿+26轮：双键同清（两页共享会话，禁留下单侧会话）；㊿+30轮：refresh 一并清。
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
// 第 172 轮：域首页 hero 统计条——数据源 /health checks.*.metrics（单次调用，真实数据）。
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
  // /health 为信封结构 {code,data}：metrics 真身在 data.checks（第 203 轮修复：
  // 原按裸 h.checks 读恒空 → 首页磁贴与域统计条显「-」）；h.checks 兜底防信封化回退。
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
  specs.forEach(sp => statChip(box, sp.label, metricValue(sp.check, sp.key), !!sp.accent));
  for (const ex of (extras || [])) {
    try { statChip(box, ex.label, await ex.load(), !!ex.accent); } catch (e) { /* 单项失败不阻断其他统计 */ }
  }
  if (!box.children.length) {
    const d = document.createElement("div");
    d.className = "stat";
    const b = document.createElement("b"); b.textContent = "-";
    const s = document.createElement("span"); s.textContent = "统计暂不可用";
    d.appendChild(b); d.appendChild(s); box.appendChild(d);
  }
}
// 第 172 轮：键名全部来自 live /health 核验（vision=photos、music=tracks、book=books、
// media=mediaItems、docs=documents；music/learn 无 artists/decks 指标，走各域真实端点副计数）。
const DOMAIN_STATS = {
  photos: {
    specs: [{ check: "vision", key: "photos", label: "照片", accent: true }],
    extras: [
      { label: "相册", load: async () => { const { body } = await api("/api/vision/albums"); return (body.data || []).length; } },
      { label: "分类", load: async () => { const { body } = await api("/api/vision/categories"); return (body.data || []).length; } }
    ]
  },
  music: {
    specs: [{ check: "music", key: "tracks", label: "曲目", accent: true }],
    extras: [
      { label: "艺术家", load: async () => { const { body } = await api("/api/music/artists"); return (body.data || []).length; } }
    ]
  },
  books: {
    specs: [{ check: "book", key: "books", label: "书籍", accent: true }],
    extras: []
  },
  video: {
    specs: [{ check: "media", key: "mediaItems", label: "视频条目", accent: true }],
    extras: [
      { label: "媒体库", load: async () => { const { body } = await api("/api/libraries"); return Array.isArray(body) ? body.length : (body.data || []).length; } }
    ]
  },
  docs: {
    specs: [{ check: "docs", key: "documents", label: "文档", accent: true }],
    extras: []
  },
  learn: {
    specs: [],
    extras: [
      { label: "卡组", accent: true, load: async () => { const { body } = await api("/api/learn/decks"); return (body.data || []).length; } },
      { label: "今日待复习", load: async () => { const { body } = await api("/api/learn/review"); return (body.data || body.items || []).length; } }
    ]
  }
};
// 第 196 轮：首页内容概览磁贴（实时计数+点击进域；消费优先 IA）。
async function renderDomainTiles() {
  const box = $("domainTiles");
  if (!box) return;
  box.innerHTML = "";
  await healthMetrics();
  const specs = [
    { view: "photos", name: "图片", check: "vision", key: "photos" },
    { view: "music", name: "音乐", check: "music", key: "tracks" },
    { view: "books", name: "书籍", check: "book", key: "books" },
    { view: "video", name: "视频", check: "media", key: "mediaItems" },
    { view: "docs", name: "文档", check: "docs", key: "documents" },
    { view: "learn", name: "学习", check: "learn", key: "decks", live: true }
  ];
  for (const sp of specs) {
    let num = metricValue(sp.check, sp.key);
    if (num == null && sp.live) {
      try {
        const { body } = await api("/api/learn/decks");
        num = (body.data || []).length;
      } catch (e) { num = null; }
    }
    const t = document.createElement("button");
    t.type = "button";
    t.className = "tile";
    t.setAttribute("data-act", "nav");
    t.setAttribute("data-view", sp.view);
    const n1 = document.createElement("div"); n1.className = "t-num"; n1.textContent = num == null ? "-" : String(num);
    const n2 = document.createElement("div"); n2.className = "t-name"; n2.textContent = sp.name;
    const n3 = document.createElement("div"); n3.className = "t-hint"; n3.textContent = "点击进入" + sp.name + "域";
    t.appendChild(n1); t.appendChild(n2); t.appendChild(n3);
    box.appendChild(t);
  }
}async function refresh() {
  renderDomainTiles();
  try {
    const { body } = await api("/health");
    // usability-audit H6：先判信封 code，非 ok 走错误态（禁 body.data 空 → 裸 undefined）。
    if (body.code !== "ok") { failMsg($("healthBox"), "健康数据加载失败", refresh); return; }
    const d = body.data || {};
    const up = d.status === "UP";
    // usability-audit H1：readiness 补 pill 类（原缺类 → 无色无边框，状态语义丢失）。
    // usability-audit H3：补「更新于 HH:MM:SS」数据新鲜度（原无任何时间戳，用户无法判断看的是几秒前的状态）。
    const now = new Date();
    const stamp = "更新于 " + String(now.getHours()).padStart(2, "0") + ":" +
      String(now.getMinutes()).padStart(2, "0") + ":" + String(now.getSeconds()).padStart(2, "0");
    $("healthBox").innerHTML = "整体 <span class='pill big " + (up ? "ok" : "down") + "'>" + esc(d.status) +
      "</span> &nbsp; readiness <span class='pill " + (d.readiness === "UP" ? "ok" : "down") + "'>" + esc(d.readiness) +
      "</span> &nbsp; <span style='color:var(--color-ink3);font-size:12px'>" + stamp + "</span>";
    const pill = $("svcStatus");
    pill.textContent = up ? "服务正常" : "服务异常";
    pill.className = "pill " + (up ? "ok" : "down");
    const tbody = $("pluginTable").querySelector("tbody");
    tbody.innerHTML = "";
    (d.plugins || []).forEach(p => {
      const tr = document.createElement("tr");
      // 插件元数据虽由服务端产出，仍按同一 esc 纪律走（纵深防御：禁按「来源可信」分类豁免）。
      tr.innerHTML = "<td>" + esc(p.id) + "</td><td>" + esc(p.version) + "</td><td class='" +
        (p.state === "STARTED" ? "ok" : "down") + "'>" + esc(p.state) + "</td>";
      tbody.appendChild(tr);
    });
    const chips = $("metricChips");
    chips.innerHTML = "";
    METRIC_CHIPS.forEach(c => {
      const m = d.checks && d.checks[c.check] && d.checks[c.check].metrics || {};
      if (typeof m[c.key] === "number") {
        const el = document.createElement("div");
        el.className = "chip";
        // usability-audit H5：chip 加 title 统计口径（原只有数字+标签，用户不知道数字含义）。
        el.title = c.label + "：" + (c.key === "mediaItems" ? "媒体条目总数" : c.key) + "（/health 探针 metrics）";
        el.innerHTML = "<b>" + m[c.key] + "</b>" + c.label;
        chips.appendChild(el);
      }
    });
  } catch (e) {
    // usability-audit H2：首页错误态纳入统一 failMsg（带重试），禁裸 Error 对象直出（L4）。
    failMsg($("healthBox"), "健康数据加载失败", refresh);
    $("svcStatus").textContent = "离线";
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
      // usability-audit A3：时间统一格式化到分钟（与原 ISO 串不一致、与播放历史格式不统一）。
      const when = (ev.occurredAt || "").replace("T", " ").slice(0, 16);
      tr.innerHTML = "<td>" + esc(when || "-") + "</td><td>" + esc(ev.eventType) + "</td><td>" +
        esc(ev.actorUserId || "-") + "</td><td><pre class='pre-in'>" + esc(ev.detailJson || "{}") + "</pre></td>";
      tbody.appendChild(tr);
    });
    if (auditPager.st.loaded === 0) tbody.innerHTML = "<tr><td colspan='4' class='empty'>暂无审计事件</td></tr>";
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
    e.textContent = "艺术家加载失败，请重试";
    box.appendChild(e);
    return;
  }
  (body.data || []).forEach(a => {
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
  if (!resp.ok) { toast("专辑加载失败 (HTTP " + resp.status + ")"); return; }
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
  $("musicScopeBar").textContent = "专辑：" + (name || albumId);
  $("musicScopeAll").classList.remove("hide");
  $("musicMore").classList.add("hide");
  $("musicPageInfo").textContent = "";
  const { resp, body } = await api("/api/music/albums/" + encodeURIComponent(albumId) + "/tracks");
  const tbody = $("musicTable").querySelector("tbody");
  tbody.innerHTML = "";
  if (!resp.ok) {
    tbody.innerHTML = "<tr><td colspan=5 class='empty'>专辑曲目加载失败 (HTTP " + resp.status + ")</td></tr>";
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
    btn.textContent = "播放";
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
    return "/api/music/tracks" + (q ? "?q=" + encodeURIComponent(q) : "");
  },
  size: 50, mode: "offset", button: "musicMore", info: "musicPageInfo",
  // usability-audit BK1 族（第 134 轮补）：pager 化曾把失败处理集中进助手且未配 onError → 静默吞掉。
  onError: (resp, body) => { failMsg($("musicMsg"), "曲目加载失败 (HTTP " + resp.status + ")", loadMusic); },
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
      btn.textContent = "播放";
      // 契约核准：GET /api/music/track/{id}/stream（单数 track；曾在分页化时误写 tracks/id/play —— 禁猜路由）。
      // usability-audit M3：播放中的行高亮 + aria-current（原播放中行无任何标识，切歌后旧行状态残留）。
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
    const q = $("musicQuery").value.trim();
    const empty = musicPager.st.loaded === 0;
    $("musicEmpty").classList.toggle("hide", !empty || !!q);
    $("musicZero").classList.toggle("hide", !empty || !q);
  }
});
// 第 165 轮：音乐域「浏览/管理」子导航（管理功能不放域首页，IA 四批推广）。
function markMusicSub(sub) {
  document.querySelectorAll("#musicSubnav button").forEach(b =>
    b.classList.toggle("active", b.getAttribute("data-view") === sub));
  $("musicBrowse").classList.toggle("hide", sub !== "browse");
  $("musicManage").classList.toggle("hide", sub !== "manage");
}
async function loadMusic() {
  markMusicSub("browse");
  renderDomainStats("musicStats", DOMAIN_STATS.music.specs, DOMAIN_STATS.music.extras);
  musicPager.reset();
  musicPager.loadMore();
  if (!musicScope) loadArtists(); // scoped（专辑精确）模式不重拉树，保留用户展开态
}
// 第 178 轮：epub 阅读增强（字号调节+上下页）与音乐连播（ended 自动下一首+队列位置）。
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
  if (!epubRendition) { $("readerMsg").textContent = "阅读器未就绪"; return; }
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
  if (musicQueueIdx <= 0) { const q2 = $("musicQueue"); if (q2) q2.textContent = "已在队列首"; return; }
  musicQueueIdx -= 1;
  musicQueueRender();
  await playTrack(musicQueueIds[musicQueueIdx], true);
}
async function musicQueueNext() {
  if (musicQueueIdx < 0 || musicQueueIdx + 1 >= musicQueueIds.length) {
    const q2 = $("musicQueue"); if (q2) q2.textContent = musicQueueIds.length ? "队列播放完毕" : "";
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
    $("musicMsg").textContent = "";
    musicQueueIdx = musicQueueIds.indexOf(id);
    musicQueueRender();
    if (!quiet) highlightTrackRow(id);
  } else {
    $("musicMsg").textContent = "取播放地址失败 (HTTP " + resp.status + ")";
  }
}
async function scanMusic() {
  $("musicMsg").textContent = "扫描中…";
  const { resp, body } = await api("/api/music/scan", { method: "POST" });
  if (resp.ok) {
    const added = body.data && body.data.added || 0, refreshed = body.data && body.data.refreshed || 0;
    $("musicMsg").textContent = "扫描完成：新增 " + added + " / 刷新 " + refreshed;
    toast("音乐库扫描完成：新增 " + added);
    loadMusic();
  } else {
    $("musicMsg").textContent = "扫描失败 (HTTP " + resp.status + ")";
    toast("音乐库扫描失败", false);
  }
}

// V8 多级库树（第 161 轮·IA 各域多级分类 video 域前端）：库筛选由平面 select 改树面板。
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
    b.textContent = (x.name || "") + (x.type ? " · " + x.type : "");
    box.appendChild(b);
    if (x.children && x.children.length) renderLibraryTree(box, x.children, depth + 1);
  });
}
function markLibraryActive() {
  document.querySelectorAll("#videoLibTree .cat-node").forEach(b =>
    b.classList.toggle("active", b.getAttribute("data-id") === videoLibFilterId));
}
/* ===== 视频库（M1 ME；端点为裸结构：库=数组，条目={page,total,items}）===== */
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
      tdName.textContent = (lib.parentId ? "(子) " : "") + (lib.name || "-");
      const tdType = document.createElement("td"); tdType.textContent = lib.type || "-";
      const tdOp = document.createElement("td");
      const scan = document.createElement("button");
      scan.className = "btn btn-sm ghost"; scan.textContent = "扫描";
      scan.onclick = () => scanVideoLibrary(lib.id, lib.name);
      tdOp.appendChild(scan);
      tr.appendChild(tdName); tr.appendChild(tdType); tr.appendChild(tdOp);
      t.querySelector("tbody").appendChild(tr);
    });
    // V8 多级库树：筛选面板渲染 + 父库下拉同步填充。
    const treeBox = $("videoLibTreeBody");
    treeBox.innerHTML = "";
    renderLibraryTree(treeBox, buildLibraryTree(libs), 0);
    markLibraryActive();
    const ps = $("videoLibParent");
    ps.innerHTML = '<option value="">顶级库（无父级）</option>';
    libs.forEach(lib => {
      const o = document.createElement("option");
      o.value = lib.id;
      o.textContent = (lib.parentId ? "(子) " : "") + (lib.name || lib.id);
      ps.appendChild(o);
    });
    $("videoLibEmpty").classList.toggle("hide", libs.length > 0);
    videoLibCache = libs;
    return libs;
  });
}
let videoPage = 1;
const VIDEO_PAGE_SIZE = 20;
function loadVideoItems() {
  const libId = videoLibFilterId;
  const url = "/api/media?size=" + VIDEO_PAGE_SIZE + "&page=" + videoPage + (libId ? "&library_id=" + encodeURIComponent(libId) : "");
  return api(url).then(({ resp, body }) => {
    const t = $("videoItemTable");
    t.querySelector("tbody").innerHTML = "";
    if (!resp.ok) { failMsg($("videoMsg"), "条目加载失败 (HTTP " + resp.status + ")", loadVideoItems); return; }
    const items = body && body.items || [];
    items.forEach(m => {
      const tr = document.createElement("tr");
      const tdTitle = document.createElement("td"); tdTitle.textContent = m.titleRaw || m.objectKey || m.id;
      // 第 175 轮：海报列（媒体海报端点服务端待补——用占位+扩展名角标，禁假图）。
      const tdPoster = document.createElement("td");
      const poster = document.createElement("div"); poster.className = "vpost";
      poster.textContent = "▶";
      poster.title = m.objectKey || "";
      // 第 191 轮：真实海报（V9 端点）；失败/503 静默保持占位（禁假图）。
      api("/api/media/" + m.id + "/poster").then(({ resp, body }) => {
        if (resp.ok && body && body.data && body.data.url) {
          const img = document.createElement("img");
          img.src = body.data.url;
          img.alt = m.titleRaw || m.objectKey || "";
          img.style.cssText = "position:absolute;inset:0;width:100%;height:100%;object-fit:cover";
          poster.insertBefore(img, poster.firstChild);
          poster.style.background = "var(--color-pane)";
        }
      });
      const extU = (m.objectKey || "").split(".").pop().toUpperCase();
      if (extU && extU !== (m.objectKey || "")) {
        const badge = document.createElement("span"); badge.className = "badge";
        badge.textContent = extU.length <= 4 ? extU : extU.slice(0, 4);
        poster.appendChild(badge);
      }
      tdPoster.appendChild(poster);
      const libName = (videoLibCache || []).find(l => l.id === m.libraryId);
      const tdLib = document.createElement("td");
      tdLib.textContent = m.libraryId ? (libName ? (libName.name || libName.id) : "（库已删除）") : "未分配";
      const ext = (m.objectKey || "").split(".").pop().toUpperCase();
      const tdType = document.createElement("td"); tdType.textContent = ext && ext !== (m.objectKey || "") ? ext : "-";
      const tdSize = document.createElement("td"); tdSize.textContent = m.fileSize ? (Math.round(m.fileSize / 1048576 * 10) / 10 + " MB") : "-";
      const tdOp = document.createElement("td");
      const a = document.createElement("a"); a.href = "/?item=" + encodeURIComponent(m.id); a.target = "_blank"; a.rel = "noopener";
      a.textContent = "播放";
      const sel = document.createElement("select");
      sel.className = "btn-sm"; sel.style.marginLeft = "6px";
      const def = document.createElement("option"); def.value = ""; def.textContent = "移入库…";
      sel.appendChild(def);
      const libs = videoLibCache || [];
      libs.forEach(lib => {
        if (lib.id === m.libraryId) return;
        const o = document.createElement("option"); o.value = lib.id; o.textContent = lib.name || lib.id;
        sel.appendChild(o);
      });
      sel.onchange = () => { if (sel.value) assignMediaItem(m.id, sel.value); };
      tdOp.appendChild(a); tdOp.appendChild(sel);
      tr.appendChild(tdPoster); tr.appendChild(tdTitle); tr.appendChild(tdLib); tr.appendChild(tdType); tr.appendChild(tdSize); tr.appendChild(tdOp);
      t.querySelector("tbody").appendChild(tr);
    });
    const zero = items.length === 0 && !!libId;
    $("videoItemEmpty").classList.toggle("hide", items.length > 0 || zero);
    $("videoItemZero").classList.toggle("hide", !zero);
    // ㊿+34轮：分页信息与边界（total 来自服务端；上一页在第 1 页禁用、下一页在末页禁用）。
    const total = body && body.total || 0;
    const pages = Math.max(1, Math.ceil(total / VIDEO_PAGE_SIZE));
    $("videoPageInfo").textContent = "第 " + videoPage + " / " + pages + " 页 · 共 " + total + " 条";
    $("videoPrev").disabled = videoPage <= 1;
    $("videoNext").disabled = videoPage >= pages;
  });
}
async function assignMediaItem(id, libraryId) {
  const { resp, body } = await api("/api/media/" + id + "/assign", { method: "POST", body: JSON.stringify({ library_id: libraryId }) });
  if (resp.ok) { toast("已移入库"); loadVideoItems(); }
  else { toast("移入库失败：" + (body.message || "HTTP " + resp.status), false); loadVideoItems(); }
}
function loadVideo() {
  markVideoSub("items");
  renderDomainStats("videoStats", DOMAIN_STATS.video.specs, DOMAIN_STATS.video.extras);
  videoLibs().then(() => loadVideoItems());
}
async function createVideoLibrary() {
  const name = $("videoLibName").value.trim();
  if (!name) { $("videoMsg").textContent = "库名不能为空"; return; }
  const type = $("videoLibType").value;
  const { resp, body } = await api("/api/libraries", { method: "POST", body: JSON.stringify({ name, type }) });
  if (resp.status === 201) {
    $("videoLibName").value = "";
    $("videoMsg").textContent = "";
    toast("媒体库已创建：" + name);
    videoLibs().then(() => loadVideoItems());
  } else {
    const reason = body && body.message || "HTTP " + resp.status;
    $("videoMsg").textContent = "创建失败：" + reason;
    toast("媒体库创建失败", false);
  }
}
async function scanVideoLibrary(id, name) {
  $("videoMsg").textContent = "扫描中…";
  // usability-audit V3：扫描期间禁用按钮防连点（原可连点触发多次扫描请求）。
  const btns = document.querySelectorAll("#videoLibTable button");
  btns.forEach(b => b.disabled = true);
  const { resp, body } = await api("/api/libraries/" + id + "/scan", { method: "POST", body: JSON.stringify({}) });
  btns.forEach(b => b.disabled = false);
  if (resp.ok) {
    const added = body && body.added != null ? body.added : (body.data && body.data.added);
    $("videoMsg").textContent = "";
    toast("「" + (name || id) + "」扫描完成" + (added != null ? "：新增 " + added : ""));
    videoPage = 1;
    loadVideoItems();
  } else {
    $("videoMsg").textContent = "扫描失败 (HTTP " + resp.status + ")";
    toast("扫描失败", false);
  }
}

async function uploadVideos(input) {
  const files = input && input.files ? Array.from(input.files) : [];
  if (!files.length) { $("videoUpMsg").textContent = "请先选择视频文件"; return; }
  const title = $("videoTitle").value.trim();
  // usability-audit V2：上传进度可见——单文件百分比（XMLHttpRequest.upload.onprogress）+
  // 「第 N/M 个」进度 + 失败信息**累加**不覆盖（原一个「上传中…」跑完全部，失败互相覆盖）。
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
          msg.textContent = "上传中 " + (i + 1) + "/" + files.length + "：" + f.name + " " + pct + "%";
        }
      };
      xhr.onload = () => resolve(xhr.status);
      xhr.onerror = () => resolve(0);
      xhr.send(f);
    });
    if (ok >= 200 && ok < 300) { okCount++; }
    else { errs.push(f.name + " (HTTP " + ok + ")"); msg.textContent = "上传中 " + (i + 1) + "/" + files.length + "：" + f.name + " 失败"; }
  }
  const failCount = errs.length;
  if (okCount) toast("视频上传完成：" + okCount + " 个成功" + (failCount ? "，" + failCount + " 个失败" : ""), failCount === 0);
  msg.textContent = okCount
    ? "上传完成：" + okCount + " 成功" + (failCount ? " / " + failCount + " 失败：" + errs.join("；") : "")
    : (errs.length ? "上传失败：" + errs.join("；") : msg.textContent);
  input.value = "";
  loadVideoItems();
}

/* ===== 转码与播放历史（M1 ME；端点为裸结构，profile 提交走 name）===== */
let tcPollTimer = null;
let tcLastState = {};
// 第 197 轮：转码任务状态五态徽章。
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
    // usability-audit T3：行点击补键盘可及性（tabindex + role=button + Enter/Space 触发，读屏可播报）。
    const tr = document.createElement("tr"); tr.className = "item"; tr.style.cursor = "pointer";
    tr.tabIndex = 0; tr.setAttribute("role", "button");
    tr.setAttribute("aria-label", "填入任务 " + (tk.id || "") + " 并查询");
    tr.onclick = () => { $("tcTaskId").value = tk.id || ""; queryTranscode(); };
    tr.onkeydown = ev => { if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); tr.onclick(); } };
    // usability-audit T4：截断显示但 title 放全量 ID（表格里可悬停复制完整 32 位 UUID）。
    const td1 = document.createElement("td");
    const idFull = tk.id || "-";
    td1.textContent = idFull.length > 13 ? idFull.slice(0, 13) + "…" : idFull;
    if (idFull.length > 13) td1.title = idFull;
    const td2 = document.createElement("td");
    const prof = document.createElement("span"); prof.className = "prof"; prof.textContent = tk.profile || "-";
    td2.appendChild(prof);
    const td3 = document.createElement("td"); td3.appendChild(statusBadge(tk.status));
    // usability-audit T5：进度改细进度条（原纯文本百分比无可视化）。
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
  // 第 179 轮：转码进度轮询——有活动任务时 4s 自刷，全部终态即停。
  if (tcPollTimer) { clearInterval(tcPollTimer); tcPollTimer = null; }
  const active = rows.some(tk => tk.status === "RUNNING" || tk.status === "QUEUED");
  if (active) {
    tcPollTimer = setInterval(() => { loadMyTranscodeTasks(); }, 4000);
  }
  // 第 180 轮：终态跃迁 toast（RUNNING/QUEUED → SUCCEEDED/FAILED/CANCELLED 时通知一次）。
  const next = {};
  rows.forEach(tk => { next[tk.id] = tk.status; });
  Object.keys(tcLastState).forEach(id => {
    const was = tcLastState[id], now = next[id];
    if (was && now && was !== now && (now === "SUCCEEDED" || now === "FAILED" || now === "CANCELLED")) {
      toast("转码任务 " + id.slice(0, 8) + "… " + now, now === "SUCCEEDED");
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
  // usability-audit T6：档位列表为空时插入禁用提示项（原空白下拉，用户不知道发生什么）。
  if (!ps.length) {
    const o = document.createElement("option");
    o.value = ""; o.textContent = "（无可用档位，profiles 加载失败或未配置）"; o.disabled = true;
    sel.appendChild(o);
  }
  if (keep && ps.some(pr => (pr.name || pr.id || "") === keep)) sel.value = keep;
  const m = await api("/api/media?size=100");
  const items = m.resp.ok ? (m.body && m.body.items || []) : [];
  const isel = $("tcItem"); const ikeep = isel.value;
  isel.innerHTML = '<option value="">选择条目…</option>';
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
    // usability-audit T4b：轮询进行中给可见指示（原无任何提示，用户不知道页面在自动刷新）。
    const ind = $("tcPollIndicator");
    if (ind) ind.textContent = "每 3s 自动刷新中…";
    // 离开视图即停（禁后台空转）；终态自停。
    if ($("view-transcode").classList.contains("hide")) { clearInterval(tcTimer); tcTimer = null; return; }
    const { resp, body } = await api("/api/transcode/" + encodeURIComponent(id));
    if (!resp.ok) return;
    renderTranscodeStatus(body || {});
    if (TC_TERMINAL.includes((body || {}).status)) {
      clearInterval(tcTimer); tcTimer = null;
      if (ind) ind.textContent = "";
      toast("转码任务结束：" + (body || {}).status, (body || {}).status === "done");
    }
  }, 3000);
}
async function submitTranscode() {
  const itemId = $("tcItem").value;
  if (!itemId) { $("tcMsg").textContent = "请先选择条目"; return; }
  const profile = $("tcProfile").value;
  const { resp, body } = await api("/api/transcode", { method: "POST", body: JSON.stringify({ item_id: itemId, profile }) });
  if (resp.status === 201) {
    $("tcTaskId").value = body && body.task_id || "";
    $("tcMsg").textContent = "";
    toast("转码已提交");
    if (body && body.task_id) pollTranscodeTask(body.task_id);
  } else {
    $("tcMsg").textContent = "提交失败：" + (body.message || "HTTP " + resp.status);
    toast("转码提交失败", false);
  }
}
function renderTranscodeStatus(body) {
  const t = $("tcStatusTable"); t.querySelector("tbody").innerHTML = "";
  // ㊿+46轮：入参兜底（render-harness 无参探针暴露的脆弱点——生产调用点虽都有 body || {} 保护，
  // 但函数本身不该假设调用方；一行移除整类）。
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
  if (!id) { $("tcMsg").textContent = "请填写任务 ID"; return; }
  // usability-audit T2：错误就地显示在表单下方（原只写页头 tcMsg，与表单相距一屏用户看不到）。
  const { resp, body } = await api("/api/transcode/" + encodeURIComponent(id));
  if (!resp.ok) { failMsg($("tcFormMsg"), "查询失败 (HTTP " + resp.status + ")", queryTranscode); return; }
  $("tcMsg").textContent = "";
  renderTranscodeStatus(body || {});
  // 非终态任务自动轮询（终态单次渲染即可）。
  if (!TC_TERMINAL.includes((body || {}).status)) pollTranscodeTask(id);
}
async function cancelTranscodeTask() {
  const id = $("tcTaskId").value.trim();
  if (!id) { $("tcMsg").textContent = "请填写任务 ID"; return; }
  // usability-audit T1：破坏性操作与删除卡组同策略——二次确认。
  if (!confirm("确认取消转码任务 " + id + "？进行中的转码将中止。")) return;
  const { resp } = await api("/api/transcode/" + encodeURIComponent(id), { method: "DELETE" });
  if (resp.ok) { toast("已请求取消任务"); queryTranscode(); }
  else { $("tcMsg").textContent = "取消失败 (HTTP " + resp.status + ")"; }
}
/* usability-audit P2：播放历史接统一分页助手（limit 累加形态）。 */
const historyPager = makePager({
  url: "/api/playback/history", size: 50, mode: "limit", button: "historyMore", info: "historyPageInfo",
  // usability-audit BK1 族（第 134 轮补）：失败禁走助手默认静默路径。
  onError: (resp, body) => { failMsg($("historyMsg"), "历史加载失败 (HTTP " + resp.status + ")", loadPlaybackHistory); },
  render: (rows, reset) => {
    const t = $("historyTable");
    if (reset) t.querySelector("tbody").innerHTML = "";
    rows.forEach(r => {
      const tr = document.createElement("tr");
      // usability-audit P3：接口只给 itemId（无 title）→ 列头已改「条目」；
      // 显示截断 ID + title 属性放全量（可悬停复制），不假造标题。
      const td1 = document.createElement("td");
      const idText = r.itemId || "-";
      td1.textContent = idText.length > 13 ? idText.slice(0, 13) + "…" : idText;
      if (idText.length > 13) td1.title = idText;
      // 修复第 114 轮多行 edit 丢失的 pos 定义（曾致 td2 引用未定义变量 → 浏览器渲染即
      // ReferenceError，而 node --check 只查语法、冒烟不执行渲染，两道验证都抓不到）。
      const pos = r.positionSeconds != null
        ? Math.floor(r.positionSeconds / 60) + " 分 " + (r.positionSeconds % 60) + " 秒" : "-";
      const dur = r.durationSeconds != null ? Math.floor(r.durationSeconds / 60) + " 分" : "-";
      const td2 = document.createElement("td"); td2.appendChild(historyProgress(r.positionSeconds, r.durationSeconds));
      const td3 = document.createElement("td"); td3.textContent = dur;
      // usability-audit P5：相对时间 + title 原始串（悬停看精确时间）。
      const td4 = document.createElement("td");
      td4.textContent = relTime(r.lastPlayedAt);
      if (r.lastPlayedAt) td4.title = String(r.lastPlayedAt).replace("T", " ").slice(0, 19);
      tr.appendChild(td1); tr.appendChild(td2); tr.appendChild(td3); tr.appendChild(td4);
      t.querySelector("tbody").appendChild(tr);
    });
    $("historyEmpty").classList.toggle("hide", historyPager.st.loaded > 0);
  }
});
// 第 199 轮：播放历史迷你进度条（position/duration 真实百分比；不可算时纯文本）。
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
    box.textContent = posSec != null ? Math.floor(posSec / 60) + " 分 " + (posSec % 60) + " 秒" : "-";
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
// V7 多级分类树（第 158 轮）：分类筛选由 catSel 平面 select 改树面板，选中态存此变量。
let photoCategoryId = "";
const photoPager = makePager({
  url: () => {
    const d = $("dateSel").value;
    const ps = [];
    if (d) ps.push("date=" + encodeURIComponent(d));
    if (photoCategoryId) ps.push("categoryId=" + encodeURIComponent(photoCategoryId));
    return "/api/vision/photos" + (ps.length ? "?" + ps.join("&") : "");
  },
  size: 24, mode: "offset", button: "photoMore", info: "photoPageInfo",
  // usability-audit BK1 族（第 134 轮补）：照片加载失败可见可重试。
  onError: (resp, body) => { failMsg($("photoMsg"), "照片加载失败 (HTTP " + resp.status + ")", loadPhotos); },
  render: (items, reset) => {
    const grid = $("photoGrid");
    if (reset) grid.innerHTML = "";
    photoViewIds = items.map(it => it.id);
    const seenDay = reset ? {} : (grid._seenDay || {});
    items.forEach(p => {
      // 第 174 轮：日期分组头（Photos 式时间线；同日只出一个头，seen 兜底非连续同日）
      const day = (p.takenAt || "").slice(0, 10) || "未知日期";
      if (!seenDay[day]) {
        seenDay[day] = true;
        const h = document.createElement("div");
        h.className = "day-head";
        h.textContent = day;
        grid.appendChild(h);
      }
      const cell = document.createElement("div");
      cell.className = "photo-cell";
      const img = document.createElement("img");
      img.alt = p.objectKey;
      // usability-audit PH5：缩略图占位底色（弱网/慢盘不再长时间空白格）+ 失败明示。
      img.style.cssText = "background:var(--color-pane)";
      // 第 177 轮：灯箱模式（传当前列表与索引，支持左右翻页）。
      const idx = photoViewIds.indexOf(p.id);
      img.onclick = () => { lbOpen(photoViewIds, idx); showDetail(p.id); };
      img.onerror = () => { img.alt = "缩略图加载失败"; };
      api("/api/vision/photo/" + p.id + "/thumb").then(({ resp: r2, body: b2 }) => {
        if (r2.ok && b2.data && b2.data.url) img.src = b2.data.url;
      });
      const cap = document.createElement("div");
      cap.className = "cap";
      cap.textContent = (p.takenAt || "").replace("T", " ").slice(0, 16);
      const ops = document.createElement("div");
      ops.className = "ops";
      const add = document.createElement("button");
      add.className = "btn ghost btn-sm";
      add.textContent = "加相册";
      add.onclick = () => addToAlbum(p.id);
      ops.appendChild(add);
      cell.appendChild(img); cell.appendChild(cap); cell.appendChild(ops);
      grid.appendChild(cell);
    });
    grid._seenDay = seenDay;
    // PH2：有筛选条件且零条 = 零结果态；无筛选且零条 = 初始空态（两分文案）。
    const filtered = !!($("dateSel").value || photoCategoryId);
    const empty = photoPager.st.loaded === 0;
    $("photoEmpty").classList.toggle("hide", !empty || filtered);
    $("photoZero").classList.toggle("hide", !empty || !filtered);
  }
});
async function loadPhotos() {
  markPhotoSub("browse");
  renderDomainStats("photoStats", DOMAIN_STATS.photos.specs, DOMAIN_STATS.photos.extras);
  if (!(await refreshPhotoFilters())) return;
  photoPager.reset();
  photoPager.loadMore();
}
// 筛选下拉数据刷新（日期/分类）；失败时给出可见错误而非空下拉。
// V7 多级分类树（第 158 轮）：平面列表 → 森林；parent 不在集合（孤儿/脏数据）挂根，禁丢弃。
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
function renderCategoryTree(box, nodes, depth) {
  (nodes || []).forEach(x => {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "cat-node";
    b.style.paddingLeft = (8 + depth * 16) + "px";
    b.setAttribute("data-act", "cat-pick");
    b.setAttribute("data-id", x.id);
    b.textContent = x.name;
    const cnt = document.createElement("span");
    cnt.className = "cat-cnt";
    cnt.textContent = " (" + (x.photoCount || 0) + ")";
    b.appendChild(cnt);
    box.appendChild(b);
    if (x.children && x.children.length) renderCategoryTree(box, x.children, depth + 1);
  });
}
function markCategoryActive() {
  document.querySelectorAll("#catTree .cat-node").forEach(b =>
    b.classList.toggle("active", b.getAttribute("data-id") === photoCategoryId));
}
// 第 164 轮：图片域「管理」页——多级分类 CRUD（服务端 /api/vision/categories 契约）。
async function loadCategoryManage() {
  const { resp, body } = await api("/api/vision/categories");
  const tbody = $("catTable").querySelector("tbody");
  tbody.innerHTML = "";
  if (!resp.ok) { $("catMsg").textContent = "分类加载失败 (HTTP " + resp.status + ")"; return; }
  const cats = body.data || [];
  const byId = {}; cats.forEach(c => { if (c && c.id != null) byId[c.id] = c; });
  const depthOf = (c) => { let d = 0, cur = c; while (cur && cur.parentId && d < 10) { cur = byId[cur.parentId]; d++; } return d; };
  cats.forEach(c => {
    const tr = document.createElement("tr");
    const tdName = document.createElement("td");
    tdName.textContent = (c.parentId ? "(子) " : "") + (c.name || "-");
    const tdDepth = document.createElement("td"); tdDepth.textContent = String(depthOf(c) + 1);
    const tdCount = document.createElement("td"); tdCount.textContent = String(c.photoCount || 0);
    const tdOp = document.createElement("td");
    const ren = document.createElement("button");
    ren.className = "btn btn-sm ghost"; ren.textContent = "重命名";
    ren.onclick = () => renameCategory(c.id, c.name);
    const del = document.createElement("button");
    del.className = "btn btn-sm ghost"; del.style.marginLeft = "6px"; del.textContent = "删除";
    del.onclick = () => deleteCategory(c.id, c.name);
    tdOp.appendChild(ren); tdOp.appendChild(del);
    tr.appendChild(tdName); tr.appendChild(tdDepth); tr.appendChild(tdCount); tr.appendChild(tdOp);
    tbody.appendChild(tr);
  });
  const ps = $("catParent");
  ps.innerHTML = '<option value="">顶级分类</option>';
  cats.forEach(c => {
    const o = document.createElement("option");
    o.value = c.id; o.textContent = (c.parentId ? "(子) " : "") + (c.name || c.id);
    ps.appendChild(o);
  });
}
async function createCategory() {
  const name = $("catName").value.trim();
  if (!name) { $("catMsg").textContent = "请填写分类名"; return; }
  const parentId = $("catParent").value;
  const { resp, body } = await api("/api/vision/categories", { method: "POST", body: JSON.stringify({ name: name, parentId: parentId || null }) });
  if (resp.ok) { $("catName").value = ""; toast("分类已创建：" + name); loadCategoryManage(); refreshPhotoFilters(); }
  else { $("catMsg").textContent = (body.message || "创建失败") + " (HTTP " + resp.status + ")"; }
}
async function renameCategory(id, oldName) {
  const name = prompt("重命名分类：", oldName || "");
  if (name == null) return;
  const trimmed = name.trim();
  if (!trimmed) { toast("分类名不能为空"); return; }
  const { resp, body } = await api("/api/vision/categories/" + encodeURIComponent(id), { method: "PUT", body: JSON.stringify({ name: trimmed }) });
  if (resp.ok) { toast("已重命名：" + trimmed); loadCategoryManage(); refreshPhotoFilters(); }
  else { $("catMsg").textContent = (body.message || "重命名失败") + " (HTTP " + resp.status + ")"; }
}
async function deleteCategory(id, name) {
  if (!confirm("删除分类「" + (name || id) + "」？该分类下的照片将失去该分类标记。")) return;
  const { resp, body } = await api("/api/vision/categories/" + encodeURIComponent(id), { method: "DELETE" });
  if (resp.ok || resp.status === 204) { toast("分类已删除：" + (name || id)); loadCategoryManage(); refreshPhotoFilters(); }
  else { $("catMsg").textContent = (body.message || "删除失败") + " (HTTP " + resp.status + ")"; }
}
async function markPhotoSub(sub) {
  document.querySelectorAll("#photoSubnav button").forEach(b =>
    b.classList.toggle("active", b.getAttribute("data-view") === sub));
  $("photoBrowse").classList.toggle("hide", sub !== "browse");
  $("photoManage").classList.toggle("hide", sub !== "manage");
  if (sub === "manage") loadCategoryManage();
}
async function refreshPhotoFilters() {
  const d = $("dateSel");
  const keepD = d.value; // keepC 随 catSel 移除而废止：树选中态由 photoCategoryId 驱动（markCategoryActive 恢复）
  const rd = await api("/api/vision/dates");
  d.innerHTML = '<option value="">全部日期</option>';
  if (rd.resp.ok) (rd.body.data || []).forEach(x => {
    const o = document.createElement("option"); o.value = x; o.textContent = x; d.appendChild(o);
  });
  d.value = keepD;
  const rc = await api("/api/vision/categories");
    const tree = $("catTreeBody");
    tree.innerHTML = "";
    if (rc.resp.ok) renderCategoryTree(tree, buildCategoryTree(rc.body.data || []), 0);
    markCategoryActive();
  if (!rd.resp.ok || !rc.resp.ok) {
    failMsg($("photoMsg"), "筛选条件加载失败，请重试", refreshPhotoFilters);
    return false;
  }
  $("photoMsg").textContent = "";
  return true;
}
// 第 177 轮：图片灯箱——原图端点优先（/original），thumb 兜底；灯箱态跟踪当前列表与位置。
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
  if (!resp.ok) { el.textContent = "加载失败 (HTTP " + resp.status + ")"; openModal(); return; }
  const d = body.data || {};
  const img = document.createElement("img");
  img.alt = d.photo ? d.photo.objectKey : "";
  // 第 177 轮：原图优先（大图查看质量），失败降级 thumb。
  api("/api/vision/photo/" + id + "/original").then(({ resp: r2, body: b2 }) => {
    if (r2.ok && b2.data && b2.data.url) { img.src = b2.data.url; return; }
    api("/api/vision/photo/" + id + "/thumb").then(({ resp: r3, body: b3 }) => {
      if (r3.ok && b3.data && b3.data.url) img.src = b3.data.url;
    });
  });
  el.appendChild(img);
  const cats = (d.categories || []).map(c => c.name).join("、") || "无";
  const meta = document.createElement("div");
  meta.textContent = "文件：" + (d.photo ? d.photo.objectKey : "") + "  ·  分类：" + cats;
  el.appendChild(meta);
  const annos = d.annotations || [];
  const title = document.createElement("div");
  title.style.cssText = "margin-top:8px;font-weight:600;color:var(--color-ink)";
  title.textContent = "批注（" + annos.length + " 条）";
  el.appendChild(title);
  if (!annos.length) {
    const none = document.createElement("div");
    none.textContent = "暂无批注";
    none.style.cssText = "color:var(--color-ink3)";
    el.appendChild(none);
  }
  annos.forEach(a => {
    const row = document.createElement("div");
    const pos = (a.regionX != null && a.regionY != null)
      ? " @(" + Math.round(a.regionX * 100) + "%," + Math.round(a.regionY * 100) + "%)" : "";
    row.textContent = "• " + (a.regionX != null ? "[区域" + pos + "] " : "[整图] ") + a.body;
    el.appendChild(row);
  });
  openModal();
}
async function uploadPhotos(input) {
  const files = Array.from(input.files || []);
  if (!files.length) return;
  let ok = 0, fail = 0;
  // usability-audit PH6：逐张上传给「上传中 N/M」总进度（原无任何进度提示）。
  for (let i = 0; i < files.length; i++) {
    const f = files[i];
    $("photoMsg").textContent = "上传中 " + (i + 1) + "/" + files.length + "：" + f.name;
    try {
      const bytes = new Uint8Array(await f.arrayBuffer());
      const resp = await fetch("/api/vision/upload?filename=" + encodeURIComponent(f.name), {
        method: "POST",
        headers: { "Content-Type": "application/octet-stream", "Authorization": "Bearer " + token },
        body: bytes
      });
      // usability-audit L2 族补口（第 135 轮）：上传走裸 fetch 不经 api() 助手（无 401 自动刷新）→
      // token 过期时显式引导重登并中止循环（原会以失败计数悄悄跑完剩余文件）。
      if (resp.status === 401) {
        expireSession();
        $("uploadMsg").textContent = "登录已过期，请重新登录后重试";
        return;
      }
      resp.ok ? ok++ : fail++;
    } catch (e) { fail++; }
  }
  $("uploadMsg").textContent = "上传完成：成功 " + ok + " 失败 " + fail;
  toast("图片上传完成：成功 " + ok + " 失败 " + fail, fail === 0);
  $("photoMsg").textContent = "";
  input.value = "";
  loadPhotos();
}
async function scanPhotos() {
  $("photoMsg").textContent = "扫描中…";
  const { resp, body } = await api("/api/vision/scan", { method: "POST" });
  if (resp.ok) {
    const added = body.data && body.data.added || 0, refreshed = body.data && body.data.refreshed || 0;
    $("photoMsg").textContent = "扫描完成：新增 " + added + " / 刷新 " + refreshed;
    toast("照片库扫描完成：新增 " + added);
    loadPhotos();
  } else {
    $("photoMsg").textContent = "扫描失败 (HTTP " + resp.status + ")";
    toast("照片库扫描失败", false);
  }
}
async function loadAlbums() {
  const { resp, body } = await api("/api/vision/albums");
  const sel = $("albumSel");
  // PH4：与 HTML 初始 option 一致（选择相册（点照片的「加相册」加入））。
  sel.innerHTML = '<option value="">选择相册（点照片的「加相册」加入）</option>';
  const tbody = $("albumTable").querySelector("tbody");
  tbody.innerHTML = "";
  // ㊿+44轮：usability-audit BK1/DC1 同型族漏网点——相册加载失败原为静默 return，
  // 用户看到「暂无相册」把失败伪装成空态（误导）→ 可见错误 + 重试 + 表格明示失败（禁空态伪装）。
  if (!resp.ok) {
    failMsg($("photoMsg"), "相册加载失败 (HTTP " + resp.status + ")", loadAlbums);
    tbody.innerHTML = "<tr><td colspan='1' class='empty'>相册加载失败，请重试</td></tr>";
    return;
  }
  const albums = body.data || [];
  albums.forEach(a => {
    const o = document.createElement("option"); o.value = a.id; o.textContent = a.name; sel.appendChild(o);
    const tr = document.createElement("tr");
    tr.innerHTML = "<td>" + esc(a.name) + "</td>";
    tbody.appendChild(tr);
  });
  if (!albums.length) tbody.innerHTML = "<tr><td colspan='1' class='empty'>暂无相册</td></tr>";
}
async function createAlbum() {
  const name = $("albumName").value;
  if (!name) return;
  const { resp } = await api("/api/vision/albums", { method: "POST", body: JSON.stringify({ name }) });
  if (resp.ok) { $("albumName").value = ""; toast("相册已创建：" + name); loadAlbums(); }
  else toast("创建相册失败", false);
}
async function addToAlbum(photoId) {
  const albumId = $("albumSel").value;
  if (!albumId) { $("photoMsg").textContent = "请先选择相册"; toast("请先选择相册", false); return; }
  const { resp } = await api("/api/vision/albums/" + albumId + "/photos", { method: "POST", body: JSON.stringify({ photoId }) });
  if (resp.ok) { $("photoMsg").textContent = "已加入相册"; toast("已加入相册"); }
  else { $("photoMsg").textContent = "加入失败 (HTTP " + resp.status + ")"; toast("加入相册失败", false); }
}

// 第 189 轮：书籍多级分类管理（V2 树端点）+ 浏览页分类树筛选 + 书架行挂分类。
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
  if (!resp.ok) { $("bookCatMsg").textContent = "分类加载失败 (HTTP " + resp.status + ")"; return; }
  const roots = body.data || [];
  bookCatFlat = flattenBookCats(roots, 0, []);
  bookCatFlat.forEach(c => {
    const tr = document.createElement("tr");
    const tdName = document.createElement("td");
    tdName.textContent = (c.depth > 0 ? "(子) " : "") + c.name;
    const tdDepth = document.createElement("td"); tdDepth.textContent = String(c.depth + 1);
    const tdOp = document.createElement("td");
    const ren = document.createElement("button");
    ren.className = "btn btn-sm ghost"; ren.textContent = "重命名";
    ren.onclick = () => renameBookCat(c.id, c.name);
    const del = document.createElement("button");
    del.className = "btn btn-sm ghost"; del.style.marginLeft = "6px"; del.textContent = "删除";
    del.onclick = () => deleteBookCat(c.id, c.name);
    tdOp.appendChild(ren); tdOp.appendChild(del);
    tr.appendChild(tdName); tr.appendChild(tdDepth); tr.appendChild(tdOp);
    tbody.appendChild(tr);
  });
  if (!bookCatFlat.length) tbody.innerHTML = '<tr><td colspan="3" class="empty">暂无分类，请先创建</td></tr>';
  const ps = $("bookCatParent");
  ps.innerHTML = '<option value="">顶级分类</option>';
  bookCatFlat.forEach(c => {
    const o = document.createElement("option");
    o.value = c.id;
    o.textContent = (c.depth > 0 ? "(子) " : "") + c.name;
    ps.appendChild(o);
  });
}
async function createBookCat() {
  const name = $("bookCatName").value.trim();
  if (!name) { $("bookCatMsg").textContent = "请填写分类名"; return; }
  const parentId = $("bookCatParent").value;
  const { resp, body } = await api("/api/books/categories/tree", { method: "POST", body: JSON.stringify({ name: name, parentId: parentId || null }) });
  if (resp.ok) { $("bookCatName").value = ""; toast("分类已创建：" + name); loadBookCatManage(); renderBookCatFilter(); }
  else { $("bookCatMsg").textContent = (body.message || "创建失败") + " (HTTP " + resp.status + ")"; }
}
async function renameBookCat(id, oldName) {
  const name = prompt("重命名分类：", oldName || "");
  if (name == null) return;
  const trimmed = name.trim();
  if (!trimmed) { toast("分类名不能为空"); return; }
  const { resp, body } = await api("/api/books/categories/tree/" + encodeURIComponent(id), { method: "PUT", body: JSON.stringify({ name: trimmed }) });
  if (resp.ok) { toast("已重命名：" + trimmed); loadBookCatManage(); renderBookCatFilter(); }
  else { $("bookCatMsg").textContent = (body.message || "重命名失败") + " (HTTP " + resp.status + ")"; }
}
async function deleteBookCat(id, name) {
  if (!confirm("删除分类「" + (name || id) + "」？该分类下的书籍将失去该分类标记。")) return;
  const { resp, body } = await api("/api/books/categories/tree/" + encodeURIComponent(id), { method: "DELETE" });
  if (resp.ok) { toast("分类已删除：" + (name || id)); loadBookCatManage(); renderBookCatFilter(); }
  else { $("bookCatMsg").textContent = (body.message || "删除失败") + " (HTTP " + resp.status + ")"; }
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
    // 第 189 轮：分类筛选（多级；服务端聚合子树）。
    const cat = bookCatFilterId;
    const qs = [];
    if (q) qs.push("q=" + encodeURIComponent(q));
    if (cat) qs.push("category_id=" + encodeURIComponent(cat));
    return "/api/books" + (qs.length ? "?" + qs.join("&") : "");
  },
  size: 50, mode: "offset", button: "shelfMore", info: "shelfPageInfo",
  // usability-audit BK1 族（第 134 轮补）：书架加载失败可见可重试（第 114 轮 pager 化曾丢失此修复）。
  onError: (resp, body) => { failMsg($("bookMsg"), "书架加载失败 (HTTP " + resp.status + ")", loadShelf); },
  render: (items, reset) => {
    const tbody = $("shelfTable").querySelector("tbody");
    if (reset) tbody.innerHTML = "";
    items.forEach(b => {
    const tr = document.createElement("tr");
    // ㊿+36轮：books 与 docs 同标准防崩（title/format 均可为 null——models 不保证非空）。
    tr.innerHTML = "<td>" + esc(b.title || b.id || "-") + "</td><td>" + esc(b.author || "-") + "</td><td>" + esc((b.format || "-").toUpperCase()) + "</td><td class='prog' data-id='" + esc(b.id || "") + "'>…</td>";
    const td = document.createElement("td");
    const btn = document.createElement("button");
    btn.className = "btn btn-sm";
    btn.textContent = "阅读";
    btn.onclick = () => openReader(b);
    td.appendChild(btn);
    // 第 189 轮：书架行挂分类（多级分类选择器；变更即挂）。
    const csel = document.createElement("select");
    csel.className = "btn-sm";
    csel.style.marginLeft = "6px";
    const def = document.createElement("option");
    def.value = "";
    def.textContent = "挂分类…";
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
        if (resp.ok) toast("已挂入分类：" + (bookCatFlat.find(x => x.id === v) || {}).name);
        else toast("挂分类失败 (HTTP " + resp.status + ")", false);
        csel.value = "";
      });
    };
    td.appendChild(csel);
    tr.appendChild(td);
    tbody.appendChild(tr);
    api("/api/books/" + b.id + "/progress").then(({ body: pb }) => {
      const cell = tr.querySelector(".prog");
      const pc = pb.data && pb.data.percent || 0;
      cell.innerHTML = "";
      cell.appendChild(progressBar(pc));
    });
  });
    // ㊿+37轮：Carbon 空态两分（初始空 vs 过滤零结果；有检索词时给调整提示）。
    const q = $("bookQuery") ? $("bookQuery").value.trim() : "";
    const zero = shelfPager.st.loaded === 0 && !!q;
    $("shelfEmpty").classList.toggle("hide", shelfPager.st.loaded > 0 || zero);
    $("shelfZero").classList.toggle("hide", !zero);
  }
});
// 第 166 轮：书籍域「浏览/管理」子导航（管理功能不放域首页，IA 四批推广）。
// 第 173 轮：书籍进度改可视化进度条（原纯文本百分比）。
function progressBar(pct) {
  const box = document.createElement("span");
  box.className = "pbar";
  const track = document.createElement("span"); track.className = "track";
  const fill = document.createElement("span"); fill.className = "fill";
  fill.style.width = Math.max(0, Math.min(100, pct)) + "%";
  track.appendChild(fill);
  const txt = document.createElement("span"); txt.className = "txt";
  txt.textContent = pct > 0 ? pct + "%" : "未读";
  box.appendChild(track); box.appendChild(txt);
  return box;
}
function markBooksSub(sub) {
  document.querySelectorAll("#booksSubnav button").forEach(b =>
    b.classList.toggle("active", b.getAttribute("data-view") === sub));
  $("booksBrowse").classList.toggle("hide", sub !== "browse");
  $("booksManage").classList.toggle("hide", sub !== "manage");
}
async function loadShelf() {
  markBooksSub("browse");
  renderBookCatFilter();
  renderDomainStats("booksStats", DOMAIN_STATS.books.specs, DOMAIN_STATS.books.extras);
  shelfPager.reset();
  shelfPager.loadMore();
}
async function uploadBook() {
  const fileInput = $("bookFile");
  const f = fileInput.files && fileInput.files[0];
  const title = $("bookTitle").value;
  if (!f || !title) { $("bookMsg").textContent = "需要书名与文件"; return; }
  const fmt = f.name.toLowerCase().endsWith(".epub") ? "epub" : "pdf";
  $("bookMsg").textContent = "上传中…";
  const buf = await f.arrayBuffer();
  const { resp, body } = await api("/api/books/upload?title=" + encodeURIComponent(title) +
    "&author=" + encodeURIComponent($("bookAuthor").value || "") + "&format=" + fmt,
    { method: "POST", body: buf, headers: { "Content-Type": "application/octet-stream" } });
  $("bookMsg").textContent = resp.ok ? "入库成功" : (body.message || "上传失败") + " (HTTP " + resp.status + ")";
  toast(resp.ok ? "书籍入库成功：" + title : "书籍上传失败", resp.ok);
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
  const { resp, body } = await api("/api/books/" + b.id + "/read");
  if (!resp.ok || !body.data || !body.data.url) { $("readerMsg").textContent = "取阅读直链失败"; return; }
  const url = body.data.url;
  const prog = await api("/api/books/" + b.id + "/progress");
  const saved = prog.body.data || {};
  $("pdfArea").classList.toggle("hide", b.format !== "pdf");
  $("epubArea").classList.toggle("hide", b.format !== "epub");
  if (b.format === "pdf") {
    // BK3：PDF 真实页码跟踪需要服务端页码元数据（Book 模型无页码字段）与阅读器页状态读取能力
    // （跨域预签名 iframe 取不到内部页码）→ 按审计处方「拿不到时退回第 1 页并提示」：
    // 不再用 percent/100*50 猜页（假设全书 50 页，页数不同的书会跳错位置）。
    const pct = Number(saved.percent) || 0;
    $("pdfFrame").src = url + "#page=1";
    $("readerMsg").textContent = pct > 0
      ? "已记录进度 " + pct + "%（PDF 页码跟踪待支持，本次从第 1 页打开）"
      : "";
    // 修复原参数错位：reportProgress(saved.percent || 1, "opened") 把 percent 字段写成了字符串 "opened"。
    reportProgress(String(pct), pct);
  } else {
    renderEpub(url, saved.position, saved.percent || 0);
  }
}
let epubBook = null;
function renderEpub(url, cfi, percent) {
  if (!window.ePub) {
    const s = document.createElement("script");
    s.src = "/console/epub.min.js";
    s.onload = () => renderEpub(url, cfi, percent);
    // usability-audit BK5：脚本 404 时明示（原阅读区永久空白且无解释）。
    s.onerror = () => { $("readerMsg").textContent = "阅读器组件加载失败，请刷新重试"; };
    document.head.appendChild(s);
    return;
  }
  if (epubBook) { try { epubBook.destroy(); } catch (e) {} }
  $("epubViewer").innerHTML = "";
  epubBook = ePub(url);
  const rendition = epubBook.renderTo("epubViewer", { width: "100%", height: "100%" });
  epubRendition = rendition;
  const ctl = $("epubCtl"); if (ctl) ctl.classList.remove("hide");
  epubFontApply();
  if (cfi) rendition.display(cfi); else rendition.display();
  rendition.on("relocated", loc => {
    const pct = Math.round((loc.start.percentage || 0) * 100);
    $("readerMsg").textContent = "进度 " + pct + "%";
    reportProgress(loc.start.cfi, pct);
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
let dueCards = [];
let dueIndex = 0;
let revealBack = false;
// 第 169 轮：学习域「复习/管理」子导航（管理功能不放域首页，IA 四批收尾）。
function markLearnSub(sub) {
  document.querySelectorAll("#learnSubnav button").forEach(b =>
    b.classList.toggle("active", b.getAttribute("data-view") === sub));
  $("learnBrowse").classList.toggle("hide", sub !== "browse");
  $("learnManage").classList.toggle("hide", sub !== "manage");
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
    del.textContent = "删除";
    del.onclick = async () => {
      if (!confirm("确认删除卡组「" + d.name + "」？其下卡片将一并删除。")) return;
      // ㊿+43轮：usability-audit LE1（高）——删除必须校验 resp.ok 才报成功，禁假成功反馈。
      const { resp } = await api("/api/learn/decks/" + d.id, { method: "DELETE" });
      if (resp.ok) { toast("卡组已删除：" + d.name); loadLearn(); }
      else { toast("删除卡组失败 (HTTP " + resp.status + ")", false); }
    };
    td.appendChild(del);
    tr.appendChild(td);
    tbody.appendChild(tr);
  });
  $("deckEmpty").classList.toggle("hide", learnDecks.length > 0);
  const { resp: r2, body: b2 } = await api("/api/learn/review");
  dueCards = r2.ok ? (b2.data && b2.data.items || []) : [];
  dueIndex = 0;
  $("dueBox").textContent = "到期卡片：" + dueCards.length + " 张";
  // usability-audit LE6：卡组统计列——卡片数按 deck 逐一拉取（无批量端点，LAN 控制台规模可接受）；
  // 待复习数从 review 队列按 Card.deckId 分组一次算出。单 deck 失败只显示「-」，不拖垮整表。
  const dueByDeck = {};
  dueCards.forEach(c => { if (c.deckId) dueByDeck[c.deckId] = (dueByDeck[c.deckId] || 0) + 1; });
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
    if (!rows.length) st.innerHTML = "<tr><td colspan='3' class='empty'>近 7 天暂无学习记录</td></tr>";
  }
}
function nextDueCard() {
  if (dueIndex >= dueCards.length) {
    $("reviewArea").classList.add("hide");
    $("dueBox").textContent = dueCards.length ? "到期卡片：0 张（全部完成）" : "到期卡片：0 张";
    return;
  }
  const card = dueCards[dueIndex];
  $("reviewArea").classList.remove("hide");
  $("cardFront").textContent = card.front;
  $("cardBack").textContent = revealBack ? card.back : "（点评级后显示背面）";
  // LE3：按 revealBack 状态给按钮区可见提示（首次=将显示答案，已显示=将提交评分）。
  const hint = $("reviewHint");
  if (hint) hint.textContent = revealBack
    ? "答案已显示——按 1-4 评分（空格=正确）"
    : "先回想答案：空格显示背面，或点任一级评";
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
    // usability-audit LE4：空值保护（原 body.data.intervalDays 无保护，data 缺失即 TypeError 中断复习流）。
  const days = body.data && body.data.intervalDays != null ? body.data.intervalDays : "-";
  $("dueBox").textContent = "剩余 " + (dueCards.length - dueIndex) + " 张 · 下次间隔 " + days + " 天";
  }
}
async function createDeck() {
  const name = $("deckName").value;
  if (!name) return;
  const { resp } = await api("/api/learn/decks", { method: "POST", body: JSON.stringify({ name }) });
  if (resp.ok) { $("deckName").value = ""; toast("卡组已创建：" + name); loadLearn(); }
  else toast("创建卡组失败", false);
}

/* ===== 文档（DC）===== */
// 第 168 轮：文档域「浏览/管理」子导航（管理功能不放域首页，IA 四批推广）。
function markDocsSub(sub) {
  document.querySelectorAll("#docsSubnav button").forEach(b =>
    b.classList.toggle("active", b.getAttribute("data-view") === sub));
  $("docsBrowse").classList.toggle("hide", sub !== "browse");
  $("docsManage").classList.toggle("hide", sub !== "manage");
}
// 第 185 轮：docs 多级标签管理（V3 树端点）+ 浏览页标签树筛选。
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
  if (!resp.ok) { $("docTagMsg").textContent = "标签加载失败 (HTTP " + resp.status + ")"; return; }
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
    tdName.textContent = (d > 0 ? "(子) " : "") + (t.name || "-");
    const tdDepth = document.createElement("td"); tdDepth.textContent = String(d + 1);
    const tdOp = document.createElement("td");
    const ren = document.createElement("button");
    ren.className = "btn btn-sm ghost"; ren.textContent = "重命名";
    ren.onclick = () => renameDocTag(t.id, t.name);
    const del = document.createElement("button");
    del.className = "btn btn-sm ghost"; del.style.marginLeft = "6px"; del.textContent = "删除";
    del.onclick = () => deleteDocTag(t.id, t.name);
    tdOp.appendChild(ren); tdOp.appendChild(del);
    tr.appendChild(tdName); tr.appendChild(tdDepth); tr.appendChild(tdOp);
    tbody.appendChild(tr);
  });
  if (!flat.length) tbody.innerHTML = '<tr><td colspan="3" class="empty">暂无标签，请先创建</td></tr>';
  const ps = $("docTagParent");
  ps.innerHTML = '<option value="">顶级标签</option>';
  flat.forEach(({ t, d }) => {
    const o = document.createElement("option");
    o.value = t.id; o.textContent = (d > 0 ? "(子) " : "") + (t.name || t.id);
    ps.appendChild(o);
  });
}
async function createDocTag() {
  const name = $("docTagName").value.trim();
  if (!name) { $("docTagMsg").textContent = "请填写标签名"; return; }
  const parentId = $("docTagParent").value;
  const { resp, body } = await api("/api/docs/tags/tree", { method: "POST", body: JSON.stringify({ name: name, parentId: parentId || null }) });
  if (resp.ok) { $("docTagName").value = ""; toast("标签已创建：" + name); loadDocTagManage(); renderDocTagFilter(); }
  else { $("docTagMsg").textContent = (body.message || "创建失败") + " (HTTP " + resp.status + ")"; }
}
async function renameDocTag(id, oldName) {
  const name = prompt("重命名标签：", oldName || "");
  if (name == null) return;
  const trimmed = name.trim();
  if (!trimmed) { toast("标签名不能为空"); return; }
  const { resp, body } = await api("/api/docs/tags/tree/" + encodeURIComponent(id), { method: "PUT", body: JSON.stringify({ name: trimmed }) });
  if (resp.ok) { toast("已重命名：" + trimmed); loadDocTagManage(); renderDocTagFilter(); }
  else { $("docTagMsg").textContent = (body.message || "重命名失败") + " (HTTP " + resp.status + ")"; }
}
async function deleteDocTag(id, name) {
  if (!confirm("删除标签「" + (name || id) + "」？")) return;
  const { resp, body } = await api("/api/docs/tags/tree/" + encodeURIComponent(id), { method: "DELETE" });
  if (resp.ok) { toast("标签已删除：" + (name || id)); loadDocTagManage(); renderDocTagFilter(); }
  else { $("docTagMsg").textContent = (body.message || "删除失败") + " (HTTP " + resp.status + ")"; }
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
  // ㊿+43轮：usability-audit DC1（高）——文档库加载失败必须可见可重试，禁静默空表。
  if (!resp.ok) { failMsg($("docMsg"), "文档库加载失败 (HTTP " + resp.status + ")", loadDocs); return; }
  $("mdView").classList.add("hide");
  // 响应形状以真实 HTTP 实测为准：/api/docs 是 {code:"ok",data:{items,limit,offset}}（自动包装）。
  const items = body.data && body.data.items || [];
  items.forEach(d => {
    const tr = document.createElement("tr");
    tr.innerHTML = "<td>" + esc(d.title || d.id || "-") + "</td><td>" + esc((d.format || "-").toUpperCase()) + "</td><td>" + esc((d.tags || []).join(" / ")) + "</td>";
    const td = document.createElement("td");
    const btn = document.createElement("button");
    btn.className = "btn btn-sm";
    btn.textContent = d.format === "pdf" ? "预览" : "阅读";
    btn.onclick = () => previewDoc(d);
    td.appendChild(btn);
    tr.appendChild(td);
    tbody.appendChild(tr);
  });
  // usability-audit DC2：有检索词且零条 = 零结果态；无检索词且零条 = 初始空态（两分）。
  const zero = items.length === 0 && !!q;
  $("docsEmpty").classList.toggle("hide", items.length > 0 || zero);
  $("docsZero").classList.toggle("hide", !zero);
}
async function uploadDoc() {
  const fileInput = $("docFile");
  const f = fileInput.files && fileInput.files[0];
  const title = $("docTitle").value;
  if (!f || !title) { $("docMsg").textContent = "需要标题与文件"; return; }
  const fmt = f.name.toLowerCase().endsWith(".pdf") ? "pdf" : "md";
  const buf = await f.arrayBuffer();
  const { resp, body } = await api("/api/docs/upload?title=" + encodeURIComponent(title) +
    "&tags=" + encodeURIComponent($("docTags").value || "") + "&format=" + fmt,
    { method: "POST", body: buf, headers: { "Content-Type": "application/octet-stream" } });
  $("docMsg").textContent = resp.ok ? "入库成功" : (body.message || "上传失败") + " (HTTP " + resp.status + ")";
  toast(resp.ok ? "文档入库成功：" + title : "文档上传失败", resp.ok);
  // usability-audit DC4：成功后清空标题与标签（原只清文件，容易重复上传同名文档）。
  if (resp.ok) { fileInput.value = ""; $("docTitle").value = ""; $("docTags").value = ""; loadDocs(); }
}
async function previewDoc(d) {
  const { resp, body } = await api("/api/docs/" + d.id + "/preview");
  if (!resp.ok || !body.data || !body.data.url) { $("docMsg").textContent = "取预览直链失败"; return; }
  if (d.format === "pdf") { window.open(body.data.url, "_blank"); return; }
  const { resp: r2, body: b2 } = await api("/api/docs/" + d.id + "/content");
  if (r2.ok) {
    $("mdView").classList.remove("hide");
    // ㊿+39轮：sec-baseline-audit #2 高危（条件性）——用户上传 md 经 marked.parse 直出 HTML =
    // 存储型 XSS 写入面（marked v12 默认不过滤 HTML；CSP 的 script-src self 是唯一缓解层，
    // 且 style-src unsafe-inline 已说明纯前端策略不可全依赖 CSP）→ 最小修复：**预览降级为
    // 原文 textContent**（预览区用途=读原文；富渲染留待 DOMPurify 级方案，登记 V4 待评）。
    $("mdRender").textContent = b2.data && b2.data.text || "";
  }
}

// 第 177 轮：灯箱键盘导航（模态打开时左右键翻页；Esc 既有路径关闭）。
document.addEventListener("keydown", ev => {
  const modal = $("modal");
  if (!modal || modal.classList.contains("hide")) return;
  if (ev.key === "ArrowLeft") { lbGo(-1); }
  else if (ev.key === "ArrowRight") { lbGo(1); }
});
  // 第 178 轮：连播（播放结束自动下一首）。
  const pl = $("player");
  if (pl) pl.addEventListener("ended", () => musicQueueNext());
renderDomainMenu();
document.addEventListener("click", ev => { const p = ev.target && ev.target.closest ? ev.target.closest(".picker") : null; if (!p) closePickers(null); });
syncUserMenu();
route();
