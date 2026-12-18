/* ===== js/view-home-continue.js — 首页续播卡（COM-11 前端扇出；com-shell 收尾批） =====
 * 跨域最近访问聚合：每域 top N（3）合并时间序；不建后端聚合层（裁决补篇 #4 口径）。刷新时机=首页加载（refresh）。
 * 数据源口径（后端实读 2026-12-16）：
 *  - video: GET /api/playback/history?limit=N — PlaybackMapper ORDER BY last_played_at DESC；行无标题字段
 *    → GET /api/media/{id} 补标题（titleRaw/objectKey），失败回退 itemId 前缀（视频域历史表同口径）；
 *    继续深链 = /player?item=<id>（domain-video.js 条目行「播放」同款；player.js 实读 location.search item）。
 *  - books: GET /api/books?limit=20 — BookMapper ORDER BY created_at DESC（无「最近阅读」排序参数）；
 *    前端筛 readStatus==="reading" 取 top N；进度 GET /api/books/{id}/progress（percent/updatedAt）；
 *    继续 = openReader(书目对象)（书架「阅读」按钮同款口径，view-reader.js 实读 openReader(b) 签名）。
 *  - docs: GET /api/docs?limit=N — DocMapper ORDER BY created_at DESC；继续 = #docs（无单文档深链，预览在页内）。
 *  - music: GET /api/music/playback/history?limit=N — MusicPlaybackEndpoints（COM-11 数据面，V7 music_play_history，
 *    (user_id, track_id) upsert 对齐 media playback_record）；行自带曲目信息（title/artistName/albumName，无需逐条补查）；
 *    lastPlayedAt 时间序倒序；继续 = 跳 #music 并 HX.music.playTrack(trackId, quiet) 续播
 *    （播放上报=domain-music.js reportMusicPlay 同源，music-recent 批 2026-12-16 接入）。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  /* Lucide 线性图标渲染：sprite 消费（symbol=index.html <body> 顶部 #hx-ic-<iconId>；path 数据 lucide-static@1.94.0，ISC）。iconId 缺失返回空串（优雅降级不出破图）。 */
  function hxIconSvg(iconId, size, extraStyle) {
    if (!iconId) return "";
    return '<svg class="hx-ico" width="' + size + '" height="' + size + '" aria-hidden="true"' + (extraStyle ? ' style="' + extraStyle + '"' : '') + '><use href="#hx-ic-' + iconId + '"/></svg>';
  }
  const CONTINUE_TOP_N = 3;

  /* 时间序排序键：ISO 串（可带空格分隔）→ epoch ms；缺失/畸形 = 0（沉底，不 NaN）。 */
  function tsOf(v) {
    if (!v) return 0;
    const t = new Date(String(v).replace(" ", "T"));
    const ms = t.getTime();
    return Number.isFinite(ms) ? ms : 0;
  }

  /* video 域：播放历史（last_played_at DESC）→ top N；逐条 /api/media/{id} 补标题（失败回退 itemId 前缀）。 */
  async function fetchVideoContinue() {
    const out = [];
    try {
      const { resp, body } = await api("/api/playback/history?limit=10");
      const rows = (resp.ok && (Array.isArray(body) ? body : (body && body.data))) || [];
      const top = (Array.isArray(rows) ? rows : []).filter(r => r && r.itemId).slice(0, CONTINUE_TOP_N);
      for (const r of top) {
        const itemId = String(r.itemId);
        let title = itemId.slice(0, 16) + "…";
        try {
          const m = await api("/api/media/" + encodeURIComponent(itemId));
          const md = (m.resp.ok && m.body && (m.body.data || m.body)) || {};
          if (md.titleRaw || md.objectKey) title = String(md.titleRaw || md.objectKey);
        } catch (e) { /* 标题回退 itemId 前缀 */ }
        out.push({
          domainId: "video", ts: r.lastPlayedAt, title,
          progress: historyProgress(r.positionSeconds, r.durationSeconds),
          timeText: relTime(r.lastPlayedAt),
          go: () => { window.open("/player?item=" + encodeURIComponent(itemId), "_blank", "noopener"); }
        });
      }
    } catch (e) { /* 单域失败不阻断其他域 */ }
    return out;
  }

  /* books 域：书架（created_at DESC）筛「在读」→ top N；逐条 progress（percent/updatedAt）。 */
  async function fetchBookContinue() {
    const out = [];
    try {
      const { resp, body } = await api("/api/books?limit=20");
      const items = (resp.ok && body && body.data && body.data.items) || [];
      const reading = (Array.isArray(items) ? items : []).filter(b => b && b.readStatus === "reading").slice(0, CONTINUE_TOP_N);
      for (const b of reading) {
        let pct = 0, ts = null;
        try {
          const p = await api("/api/books/" + encodeURIComponent(b.id) + "/progress");
          const pd = (p.resp.ok && p.body && p.body.data) || {};
          pct = pd.percent != null ? pd.percent : 0;
          ts = pd.updatedAt || null;
        } catch (e) { /* 进度拉取失败按零进度展示 */ }
        out.push({
          domainId: "books", ts, title: b.title || b.id || "-",
          progress: progressBar(pct),
          timeText: ts ? relTime(ts) : "",
          go: () => { openReader(b); }
        });
      }
    } catch (e) { /* 单域失败不阻断其他域 */ }
    return out;
  }

  /* docs 域：文档库（created_at DESC）→ top N；继续 = 跳文档域（无单文档深链）。 */
  async function fetchDocContinue() {
    const out = [];
    try {
      const { resp, body } = await api("/api/docs?limit=10");
      const items = (resp.ok && body && body.data && body.data.items) || [];
      (Array.isArray(items) ? items : []).slice(0, CONTINUE_TOP_N).forEach(d => {
        out.push({
          domainId: "docs", ts: d && d.createdAt, title: (d && (d.title || d.id)) || "-",
          progress: null,
          timeText: relTime(d && d.createdAt),
          go: () => { location.hash = "#docs"; }
        });
      });
    } catch (e) { /* 单域失败不阻断其他域 */ }
    return out;
  }

  /* music 域：播放历史（lastPlayedAt 倒序，行自带曲目信息）→ top N；继续 = 跳 #music 并续播该曲目。 */
  async function fetchMusicContinue() {
    const out = [];
    try {
      const { resp, body } = await api("/api/music/playback/history?limit=10");
      const rows = (resp.ok && (Array.isArray(body) ? body : (body && body.data))) || [];
      (Array.isArray(rows) ? rows : []).filter(r => r && r.trackId).slice(0, CONTINUE_TOP_N).forEach(r => {
        const title = [r.artistName, r.title].filter(Boolean).join(" - ") || String(r.trackId).slice(0, 16) + "…";
        out.push({
          domainId: "music", ts: r.lastPlayedAt, title,
          progress: null,
          timeText: relTime(r.lastPlayedAt),
          go: () => {
            location.hash = "#music";
            if (HX.music && typeof HX.music.playTrack === "function") HX.music.playTrack(String(r.trackId), true);
          }
        });
      });
    } catch (e) { /* 单域失败不阻断其他域 */ }
    return out;
  }

  function continueRowNode(e) {
    const d = DOM_BY_ID[e.domainId] || { label: e.domainId, iconId: "" };
    const row = document.createElement("div");
    row.className = "cont-row";
    const badge = document.createElement("span");
    badge.className = "cont-badge";
    badge.innerHTML = hxIconSvg(d.iconId, 14, "vertical-align:-2px") + " " + esc(T(d.label));
    row.appendChild(badge);
    const title = document.createElement("span");
    title.className = "cont-title";
    title.textContent = e.title;
    title.title = e.title;
    row.appendChild(title);
    const meta = document.createElement("span");
    meta.className = "cont-meta";
    if (e.progress) meta.appendChild(e.progress);
    if (e.timeText) {
      const tm = document.createElement("span");
      tm.textContent = e.timeText;
      meta.appendChild(tm);
    }
    row.appendChild(meta);
    row.appendChild(mkGhostSm(T("继续"), e.go));
    return row;
  }

  /* 续播卡渲染入口（首页 refresh 调用；单域失败不阻断，全空走 EmptyState）。 */
  async function renderHomeContinue() {
    const box = $("homeContinueList");
    if (!box) return;
    box.innerHTML = "";
    const loading = document.createElement("div");
    loading.className = "msg";
    loading.textContent = T("加载中…");
    box.appendChild(loading);
    let groups = [];
    try {
      groups = await Promise.all([fetchVideoContinue(), fetchBookContinue(), fetchDocContinue(), fetchMusicContinue()]);
    } catch (e) { groups = []; }
    const all = groups.reduce((acc, g) => acc.concat(g || []), []);
    all.sort((a, b) => tsOf(b.ts) - tsOf(a.ts));
    box.innerHTML = "";
    if (!all.length) {
      EmptyState.show(box, { text: T("暂无最近活动：播放视频、阅读书籍或上传文档后，这里会出现续播入口") });
      return;
    }
    // 四域各 top CONTINUE_TOP_N（music-recent 批：原 *3 为三域口径，扩为 *4 保每域配额完整）
    all.slice(0, CONTINUE_TOP_N * 4).forEach(e => box.appendChild(continueRowNode(e)));
  }

  HX.homeContinue = Object.assign(HX.homeContinue || {}, {
    renderHomeContinue,
  });
})();
