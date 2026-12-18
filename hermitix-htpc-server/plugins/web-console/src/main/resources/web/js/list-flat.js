/* ===== js/list-flat.js — 第283轮·全页清扫批：列表平铺覆盖补全（用户口径「所有的列表都应该支持切换平铺」）=====
 * 第278轮 view-mode 口径延伸：视频/音乐/书籍/文档四域已有 [列表|平铺] 切换；本批补全四处列表型展示：
 *   playlists 歌单管理 / wants 想读清单 / notif 通知列表 = CSS 容器类模式——渲染器零改动（容器 .flat 类切换卡片样式，操作全保留，默认=现状）；
 *   history 播放历史 = 双容器模式（表格↔卡片网格：表格无法流入网格，平铺卡片由本文件渲染，行语义与列表对齐）。
 * 判定（不补 [列表|平铺]，批回报披露）：分类/facet 管理树（管理结构常卡片化）、图片/文档回收站（带批量路径的管理视图）、
 * 游戏库（game-wall 已卡片墙）、LMS 课程卡（已卡片）、各管理/审计表（纯操作表）。
 * 持久化复用 view-mode 键口径 hermitix_view_<key>；默认模式=REG.def（playlists/wants=flat=第280轮卡片化现状不变；history/notif=list=现状不变）。
 * 存储异常回落默认模式=防御回落（与 view-mode.get/set 同构，非用户动作吞错）。
 * 2026-12-19 JS打磨批（设计盘点排序11/D1-4）：播放历史平铺卡复用视频平铺 tile()/cover() 口径（封面网格统一，详见 renderHistory 注）。
 * IIFE + window.HX 命名空间。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});
  const REG = {
    playlists: { container: "playlistManageList", def: "flat", kind: "css" },
    wants: { container: "booksWantsList", def: "flat", kind: "css" },
    notif: { container: "notifViewList", def: "list", kind: "css" },
    history: { container: "historyTableWrap", tile: "historyTileGrid", def: "list", kind: "dual",
      reload: () => { const f = HX.video && HX.video.loadPlaybackHistory; if (f) f(); } }
  };
  function storeKey(key) { return "hermitix_view_" + key; }
  function mode(key) {
    const def = (REG[key] && REG[key].def) || "list";
    try { const v = localStorage.getItem(storeKey(key)); return v === "flat" || v === "list" ? v : def; }
    catch (e) { return def; }
  }
  function setMode(key, m) {
    try { localStorage.setItem(storeKey(key), m === "flat" ? "flat" : "list"); }
    catch (e) { /* 存储不可用忽略：内存态本会话仍生效（view-mode.set 同构防御） */ }
  }
  function isFlat(key) { return mode(key) === "flat"; }
  /* 容器同步（幂等；各渲染入口可直调）：css 模式→容器 .flat 类；dual 模式→wrap/tile 互斥显隐；toggler active 态回填。 */
  function sync(key) {
    const cfg = REG[key];
    if (!cfg) return false;
    const flat = isFlat(key);
    if (cfg.kind === "css") {
      const c = $(cfg.container);
      if (c && c.classList) c.classList.toggle("flat", flat);
    } else {
      const wrap = $(cfg.container), tile = $(cfg.tile);
      if (wrap) wrap.classList.toggle("hide", flat);
      if (tile) tile.classList.toggle("hide", !flat);
    }
    document.querySelectorAll(SEL_TOGGLE(key)).forEach(b =>
      b.classList.toggle("active", b.getAttribute("data-flatmode") === (flat ? "flat" : "list")));
    return flat;
  }
  function SEL_TOGGLE(key) { return '.layout-toggle[data-listflat="' + key + '"] button[data-flatmode]'; }
  function apply(key, m) {
    setMode(key, m === "flat" ? "flat" : "list");
    sync(key);
    const cfg = REG[key];
    if (cfg && cfg.kind === "dual" && cfg.reload) cfg.reload();
  }
  /* ===== 播放历史平铺卡片：行语义与列表对齐（条目直显全量 ID——原「悬停看全量 ID」教学提示已随 R4 清除；
   * 已播位置 分/秒 / 总时长 / 最后播放相对时间）；无操作列（列表亦无操作）。返回是否平铺（dual 容器显隐经 sync 一步完成）。
   * JS 打磨批（设计盘点排序11/D1-4）：卡片复用视频平铺 tile()/cover() 口径（游戏库风格重设计批·302轮）——
   * 封面=/api/media/{itemId}/poster（历史 API 无封面字段，itemId 复用媒体海报端点；fetch+blob 禁预签名直链）；
   * 取流失败/缺失→域图标占位（glyph ▶=302轮占位口径，禁假图）；kind=video=视频域播放浮层 CSS 钩子。
   * 标题/元数据/无操作列行语义零变化。 ===== */
  function renderHistory(rows, reset) {
    const flat = sync("history");
    if (!flat) return false;
    const grid = $("historyTileGrid");
    if (!grid) return true;
    const list = Array.isArray(rows) ? rows : [];
    if (reset) grid.innerHTML = "";
    list.forEach(r0 => {
      const r = r0 || {};
      const meta = [];
      const posTxt = r.positionSeconds != null ? Math.floor(r.positionSeconds / 60) + " 分 " + (r.positionSeconds % 60) + " 秒" : "-";
      const durTxt = r.durationSeconds != null ? Math.floor(r.durationSeconds / 60) + " 分" : "-";
      meta.push(posTxt + " / " + durTxt);
      if (r.lastPlayedAt) meta.push(relTime(r.lastPlayedAt));
      const itemId = r.itemId == null ? "" : String(r.itemId);
      grid.appendChild(HX.viewMode.tile({
        title: itemId || "-",
        meta: meta,
        cover: HX.viewMode.cover({
          glyph: "▶",
          poster: itemId ? "/api/media/" + encodeURIComponent(itemId) + "/poster" : "",
          kind: "video"
        })
      }));
    });
    if (reset && !list.length && HX.shell && HX.shell.EmptyState)
      HX.shell.EmptyState.show(grid, { text: T("暂无播放记录，去视频域播放一条即可续播") });
    return true;
  }
  /* ===== 加载期接线：toggler 直连 onclick（CSP 合规；shell.js ACTIONS 冻结不加 data-act）；active 态按持久化回填。
   * wants toggler 由 domain-books.js 动态建（ensureBooksExtras 先于本文件加载）→ 本接线统一收编。 ===== */
  function wire() {
    Object.keys(REG).forEach(sync);
    document.querySelectorAll(".layout-toggle[data-listflat]").forEach(tog => {
      const key = tog.getAttribute("data-listflat");
      if (!REG[key]) return;
      tog.querySelectorAll("button[data-flatmode]").forEach(btn => {
        btn.onclick = () => apply(key, btn.getAttribute("data-flatmode") || "list");
      });
    });
  }
  wire();
  HX.listFlat = { REG: REG, mode: mode, setMode: setMode, isFlat: isFlat, sync: sync, apply: apply, renderHistory: renderHistory, wire: wire };
})();
