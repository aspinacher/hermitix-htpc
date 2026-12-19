/* ===== js/music-history.js — 音乐最近播放/听歌历史（2026-12-17 其他域 P0 批） =====
 * 新文件批（domain-music.js 793/800 行余量不足——KTV 批 music-ktv.js 同纪律）；ConsoleResources.ASSETS 白名单同步扩容。
 * 复用（勿重造）：
 *  - 数据源=GET /api/music/playback/history?limit=N（MusicPlaybackEndpoints COM-11 数据面，V7 music_play_history；
 *    信封 body.data=数组，行含 trackId/title/artistName/albumName/positionSeconds/durationSeconds/lastPlayedAt，
 *    lastPlayedAt 倒序——view-home-continue.js fetchMusicContinue 同形状实读）；
 *  - 播放=既有 playTrack 路径（HX.music.playTrack：/audio 同源代理+队列定位+COM-11 上报+行高亮），本文件只加入口，
 *    不新建播放路径（KTV 批纪律；CSP 同源 default-src 'self' 无 media-src 口径不变）；
 *  - 行渲染=酷狗最近列表行形态（.kugou-his-row：封面缩略+标题/副信息+播放；2026-12-19 X3 酷狗对标批，原 renderManageRows 通用行）。
 * 触点：index.html #musicBrowse 工具条「最近播放」钮（本文件直连 addEventListener，不加 data-act——shell.js 800 行触顶）；
 * 入口 loadMusicHistory（harness fns）；renderMusicHistoryRows hostile 字面量（harness probes）。 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  const MUSIC_HISTORY_LIMIT = 50; // 端点闭集 1~500（MusicPlaybackEndpoints.history 钳制）；模态展示最近 50 条

  /* —— 行渲染（harness probes 直对象；hostile：title 缺失回落 trackId 前缀→未知曲目；null 行安全）——
   * 2026-12-19 X3 酷狗对标批：renderManageRows 通用行 → 酷狗最近列表行形态（封面缩略+标题+歌手/专辑/时间+播放；
   * 双击行=播放，酷狗 PC 列表惯例）。行 DOM 样式=.kugou-his-*（index.html 音乐 CSS 块，类前缀 scoped）。 —— */
  function renderMusicHistoryRows(box, rows) {
    if (!box) return;
    const list = Array.isArray(rows) ? rows : [];
    box.innerHTML = "";
    if (!list.length) {
      const em = document.createElement("div");
      em.className = "msg";
      em.style.padding = "8px 4px";
      em.textContent = T("暂无播放记录；播放曲目后这里会显示最近播放");
      box.appendChild(em);
      return;
    }
    list.forEach(r => {
      const row = document.createElement("div");
      row.className = "kugou-his-row";
      const cov = document.createElement("span");
      cov.className = "kugou-his-cover"; cov.textContent = "♪"; cov.setAttribute("aria-hidden", "true");
      const main = document.createElement("span");
      main.className = "kugou-his-main";
      const ti = document.createElement("span");
      ti.className = "kugou-his-title";
      if (r && r.title != null && String(r.title) !== "") ti.textContent = String(r.title);
      else if (r && r.trackId) ti.textContent = String(r.trackId).slice(0, 16) + "…";
      else ti.textContent = T("未知曲目");
      const meta = [r && r.artistName, r && r.albumName]
        .filter(x => x != null && String(x) !== "").join(" · ");
      let subTxt = meta;
      if (r && r.lastPlayedAt) subTxt = subTxt ? subTxt + " · " + relTime(r.lastPlayedAt) : relTime(r.lastPlayedAt);
      main.appendChild(ti);
      if (subTxt) {
        const su = document.createElement("span");
        su.className = "kugou-his-sub";
        su.textContent = subTxt;
        if (r && r.lastPlayedAt) { try { su.title = String(r.lastPlayedAt); } catch (e) { /* 无 title 属性时忽略 */ } }
        main.appendChild(su);
      }
      const op = document.createElement("span");
      op.appendChild(mkGhostSm(T("播放"), () => playMusicHistoryTrack(r && r.trackId)));
      row.appendChild(cov); row.appendChild(main); row.appendChild(op);
      row.ondblclick = () => playMusicHistoryTrack(r && r.trackId); // 酷狗 PC：双击行播放
      box.appendChild(row);
    });
  }

  /* —— 播放入口：仅走既有 playTrack（不新建播放路径）；成功即关模态（播放条接管状态展示） —— */
  function playMusicHistoryTrack(trackId) {
    const tid = String(trackId || "");
    if (!tid) return;
    if (HX.music && typeof HX.music.playTrack === "function") {
      HX.music.playTrack(tid);
      Modal.close();
    } else {
      toast(T("播放器未就绪"), false);
    }
  }

  /* —— 主入口（harness fns）：模态 + GET 历史 + 渲染；失败=可见+重试（failMsg 先例） —— */
  async function loadMusicHistory() {
    const box = document.createElement("div");
    Modal.open({
      title: T("最近播放"),
      bodyEl: box,
      actions: [{ label: T("关闭"), kind: "ghost", onClick: () => Modal.close() }]
    });
    const loading = document.createElement("div");
    loading.className = "msg";
    loading.textContent = T("加载中…");
    box.appendChild(loading);
    let res = null;
    try { res = await api("/api/music/playback/history?limit=" + MUSIC_HISTORY_LIMIT); } catch (e) { res = null; }
    if (!res) { box.innerHTML = ""; failMsg(box, T("播放历史加载失败"), loadMusicHistory); return; }
    const { resp, body } = res;
    if (!resp.ok) {
      box.innerHTML = "";
      failMsg(box, T("播放历史加载失败") + " (HTTP " + resp.status + ")", loadMusicHistory);
      return;
    }
    /* 信封纪律：数据在 body.data 下（fe-fm 教训）；数组形状=MusicPlaybackService.recent 视图契约 */
    const d = (body && body.data) || [];
    renderMusicHistoryRows(box, Array.isArray(d) ? d : []);
  }

  /* —— 接线（加载期一次；defer 保证 DOM 就绪——KTV 批 wireKtv 同款） —— */
  (function wireMusicHistory() {
    const btn = $("musicHistoryBtn");
    if (btn && !btn.getAttribute("data-music-history-bound")) {
      btn.setAttribute("data-music-history-bound", "1");
      btn.addEventListener("click", () => { loadMusicHistory(); });
    }
  })();

  HX.musicHistory = Object.assign(HX.musicHistory || {}, {
    loadMusicHistory, renderMusicHistoryRows, playMusicHistoryTrack,
  });

  /* 2026-12-19 酷狗风格播放页批：动态注入 js/music-player-ui.js（新文件批；index.html 禁编辑纪律）。
   * 生产接线待办（已申报 lead）：ConsoleResources.ASSETS 需补 "js/music-player-ui.js"——未入白名单时
   * 该路径走 SPA 回退=HTML 死脚本（第286轮先例），功能缺席但不影响既有 UI；本地代理文件直出。
   * try/catch + body 守卫=render-harness DOM stub 安全；onerror=移除节点防重复。 */
  try {
    if (typeof document !== "undefined" && document.body && !document.getElementById("musicPlayerUiScript")) {
      const __mpScript = document.createElement("script");
      __mpScript.id = "musicPlayerUiScript";
      __mpScript.src = "js/music-player-ui.js";
      __mpScript.onerror = () => { if (__mpScript.parentNode) __mpScript.remove(); };
      document.body.appendChild(__mpScript);
    }
  } catch (e) { /* harness 无 DOM 环境：跳过注入（既有行为零变化） */ }
})();