/* ===== js/music-tiles.js — 音乐域平铺卡片（第278轮·界面整备批）=====
 * domain-music.js 794/800 行余量不足 → 新文件批（先例=music-lyrics/music-history 批）；域文件仅 3 行委托触点：
 * renderMusicRows / musicPager.render 各 1 行平铺分支 + musicScopeGet 导出 1 行（view-mode RELOAD 判专辑 scope 用）。
 * 曲目无封面端点 → 封面=首字/域图标占位块；操作与行形态对齐（播放/收藏/更多▾——歌词/评分/标签/删除经 openTrackMore）。
 * 播放高亮（tr.playing）为表格行形态特有，平铺态不适用（行视图保留原行为；回报披露）。
 * IIFE + window.HX 命名空间；行内直连事件（HX.music.* 导出面调用，不改 app.js 既有别名）。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  /* 平铺曲目列表（items=track 行；musicViewIds 队列态由域文件维护——与行形态分页路径同口径） */
  function renderTracks(items) {
    const grid = $("musicTileGrid");
    if (!grid) return;
    grid.innerHTML = "";
    const list = Array.isArray(items) ? items : [];
    list.forEach(t => {
      const meta = [];
      if (t.artistName) meta.push(String(t.artistName));
      if (t.albumName) meta.push(String(t.albumName));
      if (t.trackNo != null) meta.push("#" + t.trackNo);
      const playBtn = document.createElement("button");
      playBtn.type = "button";
      playBtn.className = "btn btn-sm";
      playBtn.textContent = T("播放");
      playBtn.onclick = () => { HX.music.playTrack(t.id); };
      const favBtn = mkGhostSm(t.favoriteTime ? T("已收藏") : T("收藏"), () => HX.music.toggleFavorite(t.id, favBtn));
      if (t.favoriteTime) favBtn.setAttribute("data-fav", "1");
      const ops = [playBtn, favBtn, mkGhostSm(T("更多") + " ▾", () => HX.music.openTrackMore(t))];
      grid.appendChild(HX.viewMode.tile({
        cover: HX.viewMode.cover({ title: t.title, glyph: "🎵" }),
        title: t.title || "(untitled)",
        meta: meta,
        ops: ops
      }));
    });
  }

  HX.musicTiles = { renderTracks };
})();