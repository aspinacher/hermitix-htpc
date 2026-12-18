/* ===== js/view-notifications.js — COM-05 通知中心（B4 前端批）
 * 设计「通知中心设计-2026-12-16」§6 前端契约：
 * - 顶栏铃铛 #notifBtn（#svcStatus 与域选择器之间）+ 未读徽标 #notifBadge（unreadCount>0 显示）；
 * - 面板 #notifMenu 复用 .dropdown 范式（铃铛点击展开）：时间序列表 + severity 徽标 + 相对时间；
 *   行操作=点击跳转（payload 跳转参数→域路由）+ 标记已读 + 全部已读 + 清空（Dialog.confirm danger 确认门）+ 单条删除；
 *   unreadOnly 过滤切换；分页（size/page）；空态 EmptyState；
 * - 全视图 #view-notifications（面板「查看全部」落点，hash #notifications；shell.js VIEWS/route 接线）；
 * - 轮询：unread-count 30s（轻量端点，设计 §6.2）；页面隐藏暂停（visibility 优化）；shell.show 钩子切视图即刷新徽标。
 * 后端六端点契约（com05-impl 定稿）：成功数据在 data 下——信封纪律 body.data.X；
 * 清空需 ?confirmed=true（未确认 400）；已读幂等；非本人/不存在 404。
 * IIFE + window.HX 命名空间；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  const PANEL_SIZE = 10;
  const VIEW_SIZE = 20;
  const POLL_MS = 30000;

  /* category → 控制台域路由映射（仅 console 有对应页面的域；storage/office/update/system
   * 无 console 域页=只标记已读不跳转——payload 跳转参数（itemId/objectKey/device 等）为展示级证据，
   * 回收站类通知的目标资源多已删除，域级路由为稳健口径）。 */
  const CAT_ROUTE = { vision: "photos", docs: "docs", learn: "learn", media: "video" };
  /* 词典内 category 键全集（未知 category 原样显示，不裸键） */
  const CAT_KEYS = ["vision", "docs", "storage", "office", "learn", "update", "media", "system"];

  /* 面板/全视图各自独立分页状态（size 固定：面板紧凑 10 条/页，全视图 20 条/页=后端默认） */
  const panel = { page: 1, unreadOnly: false, total: 0 };
  const view = { page: 1, unreadOnly: false, total: 0 };

  function notifUrl(st, size) {
    return "/api/notifications?unreadOnly=" + (st.unreadOnly ? "true" : "false") +
      "&page=" + st.page + "&size=" + size;
  }

  function sevLabel(sev) {
    const s = String(sev || "");
    return T(s === "critical" || s === "info" ? "notif.severity." + s : "notif.severity.normal");
  }
  function catLabel(cat) {
    const c = String(cat || "");
    if (CAT_KEYS.indexOf(c) < 0) return c || T("notif.category.system");
    return T("notif.category." + c);
  }

  /* ===== 徽标与 30s 轮询（设计 §6.2：unread-count 轻量端点；独立 setInterval） ===== */
  function setBadge(n) {
    const b = $("notifBadge");
    const count = Number(n) > 0 ? Number(n) : 0;
    if (b) {
      b.textContent = count > 99 ? "99+" : String(count);
      b.classList.toggle("hide", count === 0);
    }
    const btn = $("notifBtn");
    if (btn) btn.setAttribute("aria-label", T("notif.badge") + (count > 0 ? "：" + count : ""));
  }
  async function refreshNotifBadge() {
    if (!token) { setBadge(0); return; }
    try {
      const { resp, body } = await api("/api/notifications/unread-count");
      if (!resp.ok) return;
      const d = (body && body.data) || {};
      setBadge(typeof d.unreadCount === "number" ? d.unreadCount : 0);
    } catch (e) { /* 轮询失败静默，下一轮重试（不炸页面） */ }
  }
  let pollTimer = null;
  function startNotifPolling() {
    refreshNotifBadge();
    if (pollTimer != null) return;
    pollTimer = setInterval(() => {
      if (document.hidden) return; /* 页面隐藏暂停轮询（visibility 优化，回到前台恢复） */
      refreshNotifBadge();
    }, POLL_MS);
  }

  /* ===== 行操作（信封纪律：成功数据在 body.data 下） ===== */
  function notifJumpTarget(it) {
    const route = CAT_ROUTE[String((it && it.category) || "")];
    return route || null;
  }
  async function notifMarkRead(id) {
    try {
      const { resp } = await api("/api/notifications/" + id + "/read", { method: "POST" });
      return resp.ok;
    } catch (e) { return false; }
  }
  async function notifOpenItem(it, ctx) {
    if (it && !it.readAt) await notifMarkRead(it.id);
    const target = notifJumpTarget(it);
    if (target) { closePickers(null); location.hash = target; }
    refreshNotifBadge();
    if (ctx && typeof ctx.reload === "function") ctx.reload();
  }
  async function notifReadAll(ctx) {
    try {
      const { resp, body } = await api("/api/notifications/read-all", { method: "POST" });
      if (!resp.ok) { toast(((body && body.message) || T("notif.readAllFailed")) + " (HTTP " + resp.status + ")", false); return; }
      const d = (body && body.data) || {};
      toast(T("notif.readAllDone") + (typeof d.updatedCount === "number" ? "（" + d.updatedCount + "）" : ""));
      refreshNotifBadge();
      if (ctx && typeof ctx.reload === "function") ctx.reload();
    } catch (e) { toast(T("notif.readAllFailed"), false); }
  }
  async function notifClearAll(ctx) {
    /* 确认门：Dialog.confirm danger（后端未确认 400 契约的前端对应） */
    const ok = await Dialog.confirm({ message: T("notif.clearConfirm"), danger: true });
    if (!ok) return;
    try {
      const { resp, body } = await api("/api/notifications?confirmed=true", { method: "DELETE" });
      if (!resp.ok) { toast(((body && body.message) || T("notif.clearFailed")) + " (HTTP " + resp.status + ")", false); return; }
      const d = (body && body.data) || {};
      toast(T("notif.clearDone") + (typeof d.deletedCount === "number" ? "（" + d.deletedCount + "）" : ""));
      panel.page = 1; view.page = 1;
      refreshNotifBadge();
      if (ctx && typeof ctx.reload === "function") ctx.reload();
    } catch (e) { toast(T("notif.clearFailed"), false); }
  }
  async function notifDeleteOne(it, ctx) {
    try {
      const { resp } = await api("/api/notifications/" + it.id, { method: "DELETE" });
      if (!resp.ok) { toast(T("notif.deleteFailed") + " (HTTP " + resp.status + ")", false); return; }
      toast(T("notif.deleteDone"));
      refreshNotifBadge();
      if (ctx && typeof ctx.reload === "function") ctx.reload();
    } catch (e) { toast(T("notif.deleteFailed"), false); }
  }

  /* ===== 列表渲染（面板与全视图共享） ===== */
  function buildRow(it, ctx) {
    const row = document.createElement("div");
    row.className = "notif-row" + (it.readAt ? "" : " unread");
    const sev = document.createElement("span");
    const sevKey = String(it.severity || "");
    sev.className = "notif-sev sev-" + (sevKey === "critical" || sevKey === "info" ? sevKey : "normal");
    sev.textContent = sevLabel(it.severity);
    row.appendChild(sev);
    const main = document.createElement("div");
    main.className = "notif-main";
    main.setAttribute("role", "button");
    main.tabIndex = 0;
    const target = notifJumpTarget(it);
    if (target) main.title = T("notif.jumpTitle");
    const title = document.createElement("div");
    title.className = "notif-title";
    title.textContent = String(it.title == null ? "" : it.title);
    const cat = document.createElement("span");
    cat.className = "notif-cat";
    cat.textContent = catLabel(it.category);
    title.appendChild(cat);
    main.appendChild(title);
    if (it.body) {
      const bodyEl = document.createElement("div");
      bodyEl.className = "notif-body";
      bodyEl.textContent = String(it.body);
      main.appendChild(bodyEl);
    }
    const meta = document.createElement("div");
    meta.className = "notif-meta";
    meta.textContent = relTime(it.occurredAt) + (it.readAt ? " · " + T("notif.readMark") : "");
    main.appendChild(meta);
    main.addEventListener("click", () => { notifOpenItem(it, ctx); });
    main.addEventListener("keydown", (ev) => { if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); notifOpenItem(it, ctx); } });
    row.appendChild(main);
    const ops = document.createElement("div");
    ops.className = "notif-ops";
    /* 第283轮·R2：标记已读为显式用户点击——网络/HTTP 失败补 toast 反馈（原静默=点了没反应）。 */
    if (!it.readAt) ops.appendChild(mkGhostSm(T("notif.markRead"), () => { notifMarkRead(it.id).then(ok => { if (ok === false) toast(T("操作失败"), false); refreshNotifBadge(); if (ctx && ctx.reload) ctx.reload(); }); }));
    const del = mkGhostSm(T("act.delete"), () => notifDeleteOne(it, ctx));
    del.classList.add("danger");
    ops.appendChild(del);
    row.appendChild(ops);
    return row;
  }
  function buildToolbar(st, ctx) {
    const bar = document.createElement("div");
    bar.className = "notif-toolbar";
    const lab = document.createElement("label");
    lab.className = "notif-unread";
    const cb = document.createElement("input");
    cb.type = "checkbox";
    cb.checked = !!st.unreadOnly;
    cb.addEventListener("change", () => { st.unreadOnly = cb.checked; st.page = 1; if (ctx.reload) ctx.reload(); });
    const sp = document.createElement("span");
    sp.textContent = T("notif.unreadOnly");
    lab.appendChild(cb); lab.appendChild(sp);
    bar.appendChild(lab);
    const spacer = document.createElement("span");
    spacer.className = "grow";
    bar.appendChild(spacer);
    bar.appendChild(mkGhostSm(T("notif.readAll"), () => notifReadAll(ctx)));
    const clearBtn = mkGhostSm(T("notif.clear"), () => notifClearAll(ctx));
    clearBtn.classList.add("danger");
    bar.appendChild(clearBtn);
    if (ctx.viewAll) bar.appendChild(mkGhostSm(T("notif.viewAll"), ctx.viewAll));
    return bar;
  }
  function buildPager(st, size, ctx) {
    const bar = document.createElement("div");
    bar.className = "notif-pager";
    const pages = Math.max(1, Math.ceil(st.total / size));
    const prev = mkGhostSm(T("上一页"), () => { st.page = Math.max(1, st.page - 1); ctx.reload(); });
    prev.disabled = st.page <= 1;
    const info = document.createElement("span");
    info.className = "msg";
    info.textContent = T("第 ") + st.page + " / " + pages + T(" 页 · 共 ") + st.total + T(" 条");
    const next = mkGhostSm(T("下一页"), () => { st.page = Math.min(pages, st.page + 1); ctx.reload(); });
    next.disabled = st.page >= pages;
    bar.appendChild(prev); bar.appendChild(info); bar.appendChild(next);
    return bar;
  }
  /* 列表加载：信封纪律 body.data.{items,total,unreadCount}；空态两分（无数据/仅未读无结果）；
   * 页码越界回钳重取一次（删空末页场景，allowClamp 防递归） */
  async function loadNotifList(st, size, box, ctx, allowClamp) {
    if (!box) return;
    box.innerHTML = "";
    box.appendChild(EmptyState.node({ text: T("加载中…") }));
    let data = null;
    try {
      const { resp, body } = await api(notifUrl(st, size));
      if (resp.ok) data = (body && body.data) || {};
    } catch (e) { data = null; }
    box.innerHTML = "";
    if (!data) {
      EmptyState.show(box, { text: T("notif.loadFailed"), action: { label: T("act.reload"), onAct: () => loadNotifList(st, size, box, ctx, false) } });
      return;
    }
    const items = Array.isArray(data.items) ? data.items : [];
    st.total = typeof data.total === "number" ? data.total : items.length;
    if (typeof data.unreadCount === "number") setBadge(data.unreadCount);
    const pages = Math.max(1, Math.ceil(st.total / size));
    if (allowClamp !== false && st.page > pages) { st.page = pages; return loadNotifList(st, size, box, ctx, false); }
    if (!items.length) {
      EmptyState.show(box, { text: T(st.unreadOnly ? "notif.emptyUnread" : "notif.empty") });
      return;
    }
    items.forEach(it => box.appendChild(buildRow(it, ctx)));
  }

  /* ===== 顶栏下拉面板（.dropdown 范式；每次开/刷新全量重建：工具条+列表+分页） ===== */
  function panelCtx() {
    return {
      reload: () => loadPanel(),
      viewAll: () => { closePickers(null); location.hash = "notifications"; },
    };
  }
  async function loadPanel() {
    const box = $("notifMenu");
    if (!box) return;
    const ctx = panelCtx();
    box.innerHTML = "";
    box.appendChild(buildToolbar(panel, ctx));
    const list = document.createElement("div");
    list.className = "notif-list";
    box.appendChild(list);
    await loadNotifList(panel, PANEL_SIZE, list, ctx);
    box.appendChild(buildPager(panel, PANEL_SIZE, ctx));
  }
  function openNotifPanel() { panel.page = 1; loadPanel(); }

  /* ===== 铃铛开合（shell.js ACTIONS 自注册承接；800 行铁律收口：处理体在本模块，shell.js ACTIONS 表零足迹） ===== */
  function togglePanel() {
    const m = $("notifMenu");
    if (!m) return;
    const open = m.classList.contains("hide");
    closePickers(open ? "notifMenu" : null);
    m.classList.toggle("hide", !open);
    const btn = $("notifBtn");
    if (btn) btn.setAttribute("aria-expanded", open ? "true" : "false");
    if (open) openNotifPanel();
  }

  /* ===== 全视图 #view-notifications（shell.js route 接线；工具条/列表/分页动态构建） ===== */
  function viewCtx() { return { reload: () => loadNotifications() }; }
  async function loadNotifications() {
    const box = $("notifViewList");
    if (!box) return;
    const ctx = viewCtx();
    const tb = $("notifViewToolbar");
    if (tb) { tb.innerHTML = ""; tb.appendChild(buildToolbar(view, ctx)); }
    await loadNotifList(view, VIEW_SIZE, box, ctx);
    const pagerBar = $("notifViewPagerBar");
    if (pagerBar) { pagerBar.innerHTML = ""; pagerBar.appendChild(buildPager(view, VIEW_SIZE, ctx)); }
  }

  /* ===== 语言切换：面板开着按新语言重绘；全视图为当前视图则重绘（shell.js R 表零足迹承接）；徽标 aria 同步 ===== */
  document.addEventListener("hermitix:langchange", () => {
    refreshNotifBadge();
    const m = $("notifMenu");
    if (m && !m.classList.contains("hide")) loadPanel();
    if ((location.hash || "").indexOf("notifications") >= 0) loadNotifications();
  });

  /* ===== ACTIONS 自注册（COM-05 B4 铁律收口：notif-toggle/notif-view-reload 处理体在本模块；
   * app.js 委托监听按名派发——与壳内表定义语义一致；模块缺失时委托静默 no-op，基线不破） ===== */
  if (HX.shell && HX.shell.ACTIONS) {
    HX.shell.ACTIONS["notif-toggle"] = () => togglePanel();
    HX.shell.ACTIONS["notif-view-reload"] = () => loadNotifications();
  }

  /* ===== D8-5 修复批：顶栏 dropdown Esc 关闭+焦点回位（盘点 D8-5：notif/domain/user 3/3 Esc 不关；
   * 对标 references.md TV 通用规则3「单一返回路径/不可迷路」；photo-viewer Esc 纪律同款）。
   * shell.js 800/800 冻结 → 处理体本模块承接（ACTIONS 自注册同先例）；三 dropdown 全覆盖——
   * 关闭路径复用 shell.js closePickers（互斥关闭+aria-expanded 复位），关闭后焦点回触发钮；
   * 模态打开时让位模态自身 Esc 纪律（app.js closeModal），不劫持不拦截。 ===== */
  const PICKER_TRIGGERS = { domainMenu: "domainBtn", userMenu: "userBtn", notifMenu: "notifBtn" };
  document.addEventListener("keydown", ev => {
    if (ev.key !== "Escape") return;
    const modal = $("modal");
    if (modal && !modal.classList.contains("hide")) return;
    const openMenu = Object.keys(PICKER_TRIGGERS).find(id => { const el = $(id); return el && !el.classList.contains("hide"); });
    if (!openMenu) return;
    closePickers(null);
    const btn = $(PICKER_TRIGGERS[openMenu]);
    if (btn && btn.focus) btn.focus();
  });

  HX.notif = Object.assign(HX.notif || {}, {
    loadNotifications, refreshNotifBadge, openNotifPanel, startNotifPolling, togglePanel,
  });
})();
