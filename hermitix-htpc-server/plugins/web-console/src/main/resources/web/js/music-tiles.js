/* ===== js/music-tiles.js — 音乐域平铺卡片 + 酷狗式曲目列表（X3 酷狗对标批扩容）===== 
 * 第278轮·界面整备批：平铺卡片（renderTracks）；2026-12-19 X3 批：酷狗歌曲列表式表格行（renderTableRows）
 * + 播放全部 + 检索 Enter + 播放暂停态同步。domain-music.js 794/800 余量不足 → 新文件批先例；
 * 域文件仅委托触点（renderMusicRows / musicPager.render）。
 * 曲目无封面端点 → 封面=默认图标占位（酷狗 PC9.1 官方行为：无专辑显示酷狗图标；纯 CSS glyph，禁假图）。
 * 播放高亮 tr.playing 由 domain-music highlightTrackRow 维护，本文件只渲染与接线；
 * E2E 契约：行首钮=封面播放钮（tr:first-child button 即播放）；「更多 ▾」钮保留（openTrackMore 菜单不变）。
 * IIFE + window.HX 命名空间；行内直连事件（HX.music.* 导出面调用，不改 app.js 既有别名）。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  let listItems = []; // 当前列表累积条目（播放全部队列源；reset 批次重置换新）
  function noteItems(items, reset) {
    if (reset) listItems = [];
    (Array.isArray(items) ? items : []).forEach(t => {
      if (t && t.id != null && String(t.id) !== "" && !listItems.some(x => String(x.id) === String(t.id))) listItems.push(t);
    });
  }
  function fmtDur(sec) {
    const s = Math.max(0, Math.floor(Number(sec) || 0));
    if (!s) return "";
    return Math.floor(s / 60) + ":" + String(s % 60).padStart(2, "0");
  }
  /* —— 酷狗默认封面钮（无专辑→默认图标=酷狗既有行为；行内首钮=播放入口）—— */
  function coverBtn(t, onPlay) {
    const b = document.createElement("button");
    b.type = "button"; b.className = "kg-cover-btn";
    const lab = T("播放") + " · " + String((t && t.title) || "");
    b.setAttribute("aria-label", lab); b.title = lab;
    const g = document.createElement("span"); g.className = "cglyph"; g.setAttribute("aria-hidden", "true"); g.textContent = "♪";
    const p = document.createElement("span"); p.className = "cplay"; p.setAttribute("aria-hidden", "true"); p.textContent = "▶";
    const eq = document.createElement("span"); eq.className = "keq"; eq.setAttribute("aria-hidden", "true");
    for (let i = 0; i < 3; i++) eq.appendChild(document.createElement("i"));
    b.appendChild(g); b.appendChild(p); b.appendChild(eq);
    b.onclick = onPlay;
    return b;
  }
  function playTrackAt(t) {
    const tid = String((t && t.id) || "");
    if (!tid || !HX.music) return;
    const ids = listItems.map(x => String((x && x.id) || ""));
    const idx = ids.indexOf(tid);
    if (typeof HX.music.musicQueueOpen === "function") HX.music.musicQueueOpen(ids, idx);
    if (typeof HX.music.playTrack === "function") HX.music.playTrack(tid);
  }
  /* —— 酷狗歌曲列表式表格行（列：封面/曲目/艺术家/专辑/时长/收藏/更多；cells[1]=曲目——musicKtvHooks/resolveMeta 读取面不变）—— */
  function renderTableRows(items, reset) {
    const table = $("musicTable");
    if (!table) return;
    const tbody = table.querySelector("tbody");
    if (!tbody) return;
    if (reset) tbody.innerHTML = "";
    noteItems(items, !!reset);
    (Array.isArray(items) ? items : []).forEach(t => {
      const tr = document.createElement("tr");
      tr.setAttribute("data-tid", String((t && t.id) || ""));
      const tdCover = document.createElement("td"); tdCover.className = "kg-td-cover";
      tdCover.appendChild(coverBtn(t, () => playTrackAt(t)));
      const tdTitle = document.createElement("td"); tdTitle.className = "kg-td-title";
      tdTitle.textContent = String((t && t.title) || "(untitled)");
      const tdArtist = document.createElement("td"); tdArtist.textContent = String((t && t.artistName) || "-");
      const tdAlbum = document.createElement("td"); tdAlbum.textContent = String((t && t.albumName) || "-");
      const tdDur = document.createElement("td"); tdDur.className = "kg-td-dur"; tdDur.textContent = fmtDur(t && t.durationSeconds);
      const tdFav = document.createElement("td");
      const fav = document.createElement("button"); fav.type = "button"; fav.className = "kg-fav-btn";
      const isFav = !!(t && t.favoriteTime);
      fav.setAttribute("data-fav", isFav ? "1" : "0");
      const glyph = document.createElement("span"); glyph.className = "kg-fav-glyph"; glyph.textContent = isFav ? "♥" : "♡";
      const favLab = (isFav ? T("已收藏") : T("收藏")) + " · " + String((t && t.title) || "");
      fav.setAttribute("aria-label", favLab); fav.title = favLab;
      fav.appendChild(glyph);
      fav.onclick = () => { if (HX.music && typeof HX.music.toggleFavorite === "function") HX.music.toggleFavorite(String((t && t.id) || ""), fav, isFav); };
      tdFav.appendChild(fav);
      const tdOp = document.createElement("td");
      tdOp.appendChild(mkGhostSm(T("更多") + " ▾", () => { if (HX.music && typeof HX.music.openTrackMore === "function") HX.music.openTrackMore(t); }));
      tr.appendChild(tdCover); tr.appendChild(tdTitle); tr.appendChild(tdArtist); tr.appendChild(tdAlbum);
      tr.appendChild(tdDur); tr.appendChild(tdFav); tr.appendChild(tdOp);
      tr.ondblclick = () => playTrackAt(t); // 酷狗 PC 先例：双击列表行播放
      tbody.appendChild(tr);
    });
  }
  /* —— 播放全部（酷狗歌曲列表头部惯例：队列=当前列表全部累积条目，从首曲起播）—— */
  function playAll() {
    if (!listItems.length) { toast(T("暂无曲目")); return; }
    playTrackAt(listItems[0]);
  }
  /* —— 平铺卡片（第278轮既有形态不变；reset 参数仅用于列表累积，卡片渲染不变）—— */
  function renderTracks(items, reset) {
    const grid = $("musicTileGrid");
    if (!grid) return;
    grid.innerHTML = "";
    noteItems(items, !!reset);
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
  /* —— 接线（加载期一次；defer 保证 DOM 就绪——music-ktv wireKtv 同款）—— */
  (function wireList() {
    const pa = $("musicPlayAllBtn");
    if (pa && !pa.getAttribute("data-music-playall-bound")) {
      pa.setAttribute("data-music-playall-bound", "1");
      pa.addEventListener("click", playAll);
    }
    const q = $("musicQuery"); // 酷狗：回车=检索（既有 data-act=music-search 路径不变，仅补 Enter 习惯）
    if (q && !q.getAttribute("data-music-enter-bound")) {
      q.setAttribute("data-music-enter-bound", "1");
      q.addEventListener("keydown", ev => {
        if (ev.key !== "Enter") return;
        const btn = document.querySelector('[data-act="music-search"]');
        if (btn && typeof btn.click === "function") btn.click();
      });
    }
  })();
  /* —— 暂停态同步：#player play/pause → #musicTable.kg-paused（播放行动效歌词条随音乐暂停，酷狗播放态语义）—— */
  (function bindPausedSync() {
    const pl = $("player"); const table = $("musicTable");
    if (!pl || !table || pl.getAttribute("data-kg-paused-bound")) return;
    pl.setAttribute("data-kg-paused-bound", "1");
    const sync = () => table.classList.toggle("kg-paused", !!pl.paused);
    pl.addEventListener("play", sync); pl.addEventListener("pause", sync); pl.addEventListener("playing", sync);
  })();

  HX.musicList = { renderTableRows, renderTracks, playAll, noteItems };
  HX.musicTiles = { renderTracks };
})();
