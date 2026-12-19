/* ===== js/music-player-ui.js — 酷狗风格音乐播放页（2026-12-19 music-kugou 批） =====
 * 新文件批·动态注入：宿主=js/music-history.js 尾部 createElement(script)（index.html 禁编辑纪律）。
 * 生产接线待办（已申报 lead）：ConsoleResources.ASSETS 需补 "js/music-player-ui.js"——未入白名单时
 * /console/js/music-player-ui.js 走 SPA 回退=HTML 死脚本（286 轮先例），功能缺席但不影响既有 UI；
 * 本地代理按文件直出不受白名单限制。
 * 调研依据（.localdata/music-kugou/research.md，每决策带来源）：
 *  - 播放页=封面/信息区+歌词区+标准控制条（CSDN PC9.1 实测：上左队列/上右写真歌词/下播放控制）；
 *  - 无封面→默认图标占位=酷狗既有行为（PC9.1：无专辑显示酷狗图标）→渐变+黑胶+光晕纯 CSS，禁假图；
 *  - 歌词当前行高亮+居中+多层渐变字色（博客园酷狗复刻：当前行画布垂直中心；百度经验桌面歌词多层颜色）；
 *  - 译文行=既有 /lyrics/list 1:N（百度经验「译」开关/双行显示；music-ktv 双语 index 配对同先例）；
 *  - 播放模式一级入口+默认顺序（百度经验单曲循环：播放页左下角模式钮；概念版「入口太深」差评教训）；
 *  - 列表与播放页并存互切不强制跳转（CSDN PC9.1：列表与歌词页同显）。
 *  - 2026-12-19 X3 酷狗对标批：底部播放条（酷狗 PC 播放条形态：封面缩略+歌名/歌手+走带+进度+模式/歌词/队列+音量）
 *    + 播放页默认专辑封面（黑胶旋转→静态默认图标卡，PC9.1 无专辑显示酷狗图标）+ 收藏心（概念版 2.0.4）
 *    + 氛围底（概念版定制化音乐背景轻量落地）。来源引用见 .localdata/music-kugou-x3/REPORT.md。
 * 纪律：#player 唯一音频真相源；播放/队列一律走 HX.music.playTrack/musicQueueOpen（KTV 批：不新建播放路径）；
 *   模式自动切歌经 document 捕获相 ended（先于 app.js 目标相监听）+ globalThis.musicQueueNext 包装（幂等）；
 *   R3 命名空间=HX.musicPlayer + kugou-/musicPlayer* 前缀；R2 失败可见（歌词/队列错误面+重试）。
 */
(function () {
  "use strict";
  const HX = (globalThis.HX = globalThis.HX || {});
  if (typeof document === "undefined" || typeof $ !== "function" || typeof api !== "function") return; // harness/引导缺失守卫

  const MODE_KEY = "hermitix_music_play_mode"; // 顺序|随机|单曲（仿 hermitix_lyrics_follow 先例存 localStorage）
  const VOL_KEY = "hermitix_music_volume";
  const FOLLOW_KEY = "hermitix_lyrics_follow"; // 与 music-lyrics/music-ktv 同键（复用偏好）
  const MODES = ["order", "shuffle", "single"];
  const MODE_ICON = { order: "🔁", shuffle: "🔀", single: "🔂" };
  const MODE_LABEL = { order: T("顺序播放"), shuffle: T("随机播放"), single: T("单曲循环") };

  let pageOpen = false;
  let prevPanel = "browse";
  let curId = "";
  let curMeta = { title: "", artist: "", album: "" };
  let queueItems = [];
  let lyrTrackId = "", lyrLines = [], lyrActiveIdx = -1, lyrOffsetMs = 0;
  let progSeeking = false;
  let lastVol = 1;
  const els = {};

  function modeGet() { try { const m = localStorage.getItem(MODE_KEY); return MODES.indexOf(m) >= 0 ? m : "order"; } catch (e) { return "order"; } }
  function modeSet(m) { try { localStorage.setItem(MODE_KEY, m); } catch (e) { /* 存储不可用忽略 */ } }
  function followOn() { try { return localStorage.getItem(FOLLOW_KEY) !== "0"; } catch (e) { return true; } }
  function hooks() { return (HX.music && HX.music.musicKtvHooks) ? HX.music.musicKtvHooks() : { currentId: "", title: "" }; }
  function fmtTime(sec) { const s = Math.max(0, Math.floor(Number(sec) || 0)); return Math.floor(s / 60) + ":" + String(s % 60).padStart(2, "0"); }

  /* ===== 样式注入（CSP style-src unsafe-inline 合规；全部选择器限定 #musicPlayerPage/kugou- 前缀，零外溢） ===== */
  const CSS_TEXT = `
  #musicPlayerPage { padding: 4px 2px 72px; }
  #musicPlayerPage .kugou-head { display: flex; align-items: center; gap: 10px; margin-bottom: 14px; }
  #musicPlayerPage .kugou-head-title { font-size: 15px; font-weight: 600; color: var(--color-ink2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  #musicPlayerPage .kugou-main { display: grid; grid-template-columns: minmax(360px, 480px) minmax(0, 1fr); gap: 22px; align-items: start; }
  @media (max-width: 980px) { #musicPlayerPage .kugou-main { grid-template-columns: 1fr; } }
  #musicPlayerPage .kugou-cover-wrap { position: relative; width: 100%; aspect-ratio: 1 / 1; max-width: 420px; margin: 0 auto; border-radius: 14px; overflow: hidden;
    background: radial-gradient(120% 120% at 20% 0%, var(--color-sel) 0%, var(--color-bg) 55%, #090e1a 100%);
    border: 1px solid var(--color-border); box-shadow: var(--sh-2, 0 8px 30px rgba(0,0,0,.45)); }
  #musicPlayerPage .kugou-glow { position: absolute; inset: -20%; opacity: .5; filter: blur(6px);
    background: radial-gradient(closest-side at 50% 45%, rgba(125,211,252,.28), rgba(125,211,252,0) 70%); }
  #musicPlayerPage.kugou-playing .kugou-glow { animation: kugouBreathe 3.2s ease-in-out infinite; }
  @keyframes kugouBreathe { 0%, 100% { opacity: .35; } 50% { opacity: .75; } }
  /* X3 酷狗对标批：黑胶旋转 → 酷狗「默认专辑封面」语言（无专辑→静态默认图标卡，PC9.1 官方行为；禁假图） */
  #musicPlayerPage .kugou-disc { position: absolute; inset: 10%; border-radius: 16px; display: flex; align-items: center; justify-content:center;
    background: linear-gradient(160deg, #16233c 0%, #0e1a33 55%, #0b1424 100%);
    border: 1px solid rgba(125,211,252,.16);
    box-shadow: inset 0 0 0 1px rgba(255,255,255,.04), 0 10px 34px rgba(0,0,0,.5); }
  #musicPlayerPage .kugou-disc-label { width: 40%; aspect-ratio: 1 / 1; border-radius: 50%; display: flex; align-items: center; justify-content: center;
    background: radial-gradient(circle at 35% 30%, #1d3552, #12233c 70%); border: 1px solid rgba(125,211,252,.35);
    color: var(--color-accent-soft); font-size: 44px; font-weight: 700; }
  /* X3 酷狗对标批：播放页氛围底（概念版「定制化音乐背景」轻量落地——顶部微光晕，静态） */
  #musicPlayerPage { background: radial-gradient(90% 55% at 50% -8%, rgba(125,211,252,.07), rgba(125,211,252,0) 62%); }
  /* X3 酷狗对标批：标题行+收藏心（概念版 2.0.4 底部操作区含收藏；一级入口） */
  #musicPlayerPage .kugou-title-row { display: flex; align-items: center; justify-content: center; gap: 10px; }
  #musicPlayerPage .kugou-title-row .kugou-title { min-width: 0; }
  #musicPlayerPage .kugou-fav { flex: none; border: 1px solid var(--color-border); background: transparent; color: var(--color-ink3);
    width: 34px; height: 34px; border-radius: 50%; cursor: pointer; font-size: 16px; line-height: 1;
    display: inline-flex; align-items: center; justify-content: center; padding: 0; }
  #musicPlayerPage .kugou-fav:hover { border-color: var(--color-accent-soft); color: var(--color-accent-soft); }
  #musicPlayerPage .kugou-fav[data-fav="1"] { color: #f87171; border-color: rgba(248,113,113,.5); }
  #musicPlayerPage .kugou-meta { text-align: center; margin: 14px auto 6px; max-width: 440px; }
  #musicPlayerPage .kugou-title { font-size: 20px; font-weight: 700; color: var(--color-ink1, #f1f5f9); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  #musicPlayerPage .kugou-artist { font-size: 14px; color: var(--color-ink3); margin-top: 4px; }
  #musicPlayerPage .kugou-album { font-size: 12px; color: var(--color-ink3); opacity: .75; margin-top: 2px; }
  #musicPlayerPage .kugou-prog-row { display: flex; align-items: center; gap: 8px; max-width: 460px; margin: 10px auto 0; }
  #musicPlayerPage .kugou-prog-row .msg { font-size: 12px; color: var(--color-ink3); white-space: nowrap; min-width: 40px; text-align: center; }
  #musicPlayerPage .kugou-prog { flex: 1; min-width: 80px; }
  #musicPlayerPage .kugou-controls { display: flex; align-items: center; justify-content: center; gap: 10px; flex-wrap: wrap; margin: 12px auto 0; max-width: 500px; }
  #musicPlayerPage .kugou-btn { background: transparent; border: 1px solid var(--color-border); color: var(--color-ink2); border-radius: 10px; padding: 8px 12px; font-size: 15px; cursor: pointer; }
  #musicPlayerPage .kugou-btn:hover { border-color: var(--color-accent-soft); color: var(--color-accent-soft); }
  #musicPlayerPage .kugou-play { width: 56px; height: 56px; border-radius: 50%; font-size: 22px; display: flex; align-items: center; justify-content: center;
    background: var(--color-accent-soft); color: #0b1220; border: none; cursor: pointer; box-shadow: 0 4px 18px rgba(125,211,252,.35); }
  #musicPlayerPage .kugou-play:hover { filter: brightness(1.08); }
  #musicPlayerPage .kugou-vol { display: flex; align-items: center; gap: 6px; }
  #musicPlayerPage .kugou-vol input { width: 86px; }
  #musicPlayerPage .kugou-queue-panel { max-width: 500px; margin: 14px auto 0; border: 1px solid var(--color-border); border-radius: 10px; overflow: hidden; }
  #musicPlayerPage .kugou-queue-list { max-height: 260px; overflow: auto; }
  #musicPlayerPage .kugou-q-row { display: flex; align-items: center; gap: 10px; padding: 7px 12px; cursor: pointer; border-bottom: 1px solid var(--color-border); }
  #musicPlayerPage .kugou-q-row:last-child { border-bottom: none; }
  #musicPlayerPage .kugou-q-row:hover { background: var(--color-sel); }
  #musicPlayerPage .kugou-q-idx { width: 26px; text-align: right; color: var(--color-ink3); font-size: 12px; flex: none; }
  #musicPlayerPage .kugou-q-main { flex: 1; min-width: 0; display: block; }
  #musicPlayerPage .kugou-q-title { display: block; font-size: 13px; color: var(--color-ink2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  #musicPlayerPage .kugou-q-sub { display: block; font-size: 11px; color: var(--color-ink3); opacity: .8; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  #musicPlayerPage .kugou-q-dur { font-size: 11px; color: var(--color-ink3); flex: none; }
  #musicPlayerPage .kugou-q-row.kugou-q-cur .kugou-q-title { color: var(--color-accent-soft); font-weight: 600; }
  #musicPlayerPage .kugou-q-row.kugou-q-cur .kugou-q-idx { color: var(--color-accent-soft); }
  #musicPlayerPage .kugou-lyr-card { border: 1px solid var(--color-border); border-radius: 12px; background: var(--color-surface);
    display: flex; flex-direction: column; min-height: 480px; max-height: calc(100vh - 200px); }
  #musicPlayerPage .kugou-lyr-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 10px 14px; border-bottom: 1px solid var(--color-border); }
  #musicPlayerPage .kugou-lyr-head .msg { font-size: 13px; color: var(--color-ink3); display: flex; align-items: center; gap: 6px; }
  #musicPlayerPage .kugou-lyr-scroll { flex: 1; overflow-y: auto; scroll-behavior: smooth; padding: 130px 18px; }
  #musicPlayerPage .kugou-lyr-line { padding: 9px 10px; border-radius: 8px; cursor: pointer; text-align: center; transition: opacity .25s ease; }
  #musicPlayerPage .kugou-lyr-line:hover { background: var(--color-sel); }
  #musicPlayerPage .kugou-lyr-text { font-size: 15px; line-height: 1.5; color: var(--color-ink2); }
  #musicPlayerPage .kugou-lyr-tr { font-size: 12px; line-height: 1.45; color: var(--color-ink3); opacity: .8; margin-top: 3px; }
  #musicPlayerPage .kugou-lyr-line.kugou-lyr-cur .kugou-lyr-text { font-size: 19px; font-weight: 700;
    background: linear-gradient(90deg, var(--color-accent-soft), var(--color-ink2));
    -webkit-background-clip: text; background-clip: text; color: transparent; }
  #musicPlayerPage .kugou-lyr-line.kugou-lyr-cur .kugou-lyr-tr { opacity: 1; color: var(--color-ink2); }
  #musicPlayerPage .kugou-lyr-empty { padding: 40px 16px; text-align: center; color: var(--color-ink3); font-size: 13px; }
  `;

  /* ===== DOM 构建（index.html 禁编辑纪律：全部 JS 构建；id 全 musicPlayer/kugou- 前缀） ===== */
  function mkEl(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }
  function mkBtn(id, cls, text, title) {
    const b = document.createElement("button");
    b.type = "button"; b.id = id; if (cls) b.className = cls; b.textContent = text;
    if (title) { b.title = title; b.setAttribute("aria-label", title); }
    return b;
  }
  function buildPage() {
    const view = $("view-music");
    if (!view || $("musicPlayerPage")) return; // 幂等（重复注入守卫）
    if (!document.getElementById("musicPlayerUiCss")) {
      const st = document.createElement("style");
      st.id = "musicPlayerUiCss";
      st.textContent = CSS_TEXT;
      document.head.appendChild(st);
    }
    const page = document.createElement("section");
    page.id = "musicPlayerPage";
    page.className = "hide";
    const head = mkEl("div", "kugou-head");
    els.backBtn = mkBtn("kugouBackBtn", "btn ghost btn-sm", "← " + T("浏览"), T("返回曲目浏览"));
    els.headTitle = mkEl("span", "kugou-head-title", T("正在播放"));
    els.headTitle.id = "kugouHeadTitle";
    head.appendChild(els.backBtn); head.appendChild(els.headTitle);
    page.appendChild(head);
    const main = mkEl("div", "kugou-main");
    const left = mkEl("div", "kugou-left");
    const coverWrap = mkEl("div", "kugou-cover-wrap");
    coverWrap.appendChild(mkEl("div", "kugou-glow"));
    const disc = mkEl("div", "kugou-disc");
    els.discLabel = mkEl("div", "kugou-disc-label", "♪"); // X3：酷狗默认图标（无专辑→默认图标=官方行为；固定字形，禁假图）
    els.discLabel.id = "kugouDiscLabel";
    disc.appendChild(els.discLabel);
    coverWrap.appendChild(disc);
    left.appendChild(coverWrap);
    const meta = mkEl("div", "kugou-meta");
    const titleRow = mkEl("div", "kugou-title-row"); // X3：标题+收藏心同行（概念版收藏一级入口）
    els.title = mkEl("div", "kugou-title", T("未在播放"));
    els.title.id = "kugouTitle";
    els.favBtn = mkBtn("kugouFavBtn", "kugou-fav", "", T("收藏"));
    els.favGlyph = mkEl("span", "kg-fav-glyph", "♡");
    els.favBtn.appendChild(els.favGlyph);
    titleRow.appendChild(els.title); titleRow.appendChild(els.favBtn);
    els.artist = mkEl("div", "kugou-artist", "");
    els.artist.id = "kugouArtist";
    els.album = mkEl("div", "kugou-album", "");
    els.album.id = "kugouAlbum";
    meta.appendChild(titleRow); meta.appendChild(els.artist); meta.appendChild(els.album);
    left.appendChild(meta);
    const progRow = mkEl("div", "kugou-prog-row");
    els.timeCur = mkEl("span", "msg", "0:00");
    els.timeCur.id = "kugouTimeCur";
    els.prog = document.createElement("input");
    els.prog.type = "range"; els.prog.min = "0"; els.prog.max = "0"; els.prog.step = "0.1"; els.prog.value = "0";
    els.prog.className = "kugou-prog"; els.prog.setAttribute("aria-label", T("播放进度"));
    els.prog.id = "kugouProg";
    els.timeDur = mkEl("span", "msg", "0:00");
    els.timeDur.id = "kugouTimeDur";
    progRow.appendChild(els.timeCur); progRow.appendChild(els.prog); progRow.appendChild(els.timeDur);
    left.appendChild(progRow);
    const ctrls = mkEl("div", "kugou-controls");
    els.modeBtn = mkBtn("kugouModeBtn", "kugou-btn", MODE_ICON[modeGet()], T("播放模式") + "：" + MODE_LABEL[modeGet()]);
    els.prevBtn = mkBtn("kugouPrevBtn", "kugou-btn", "⏮", T("上一曲"));
    els.playBtn = mkBtn("kugouPlayBtn", "kugou-play", "▶", T("播放"));
    els.nextBtn = mkBtn("kugouNextBtn", "kugou-btn", "⏭", T("下一曲"));
    const vol = mkEl("span", "kugou-vol");
    els.muteBtn = mkBtn("kugouMuteBtn", "kugou-btn", "🔊", T("静音"));
    els.vol = document.createElement("input");
    els.vol.type = "range"; els.vol.min = "0"; els.vol.max = "1"; els.vol.step = "0.05"; els.vol.className = "kugou-prog";
    els.vol.setAttribute("aria-label", T("音量"));
    els.vol.id = "kugouVol";
    vol.appendChild(els.muteBtn); vol.appendChild(els.vol);
    els.ktvBtn = mkBtn("kugouKtvBtn", "kugou-btn", "KTV", T("KTV 模式"));
    els.queueBtn = mkBtn("kugouQueueBtn", "kugou-btn", T("队列"), T("播放队列"));
    ctrls.appendChild(els.modeBtn); ctrls.appendChild(els.prevBtn); ctrls.appendChild(els.playBtn); ctrls.appendChild(els.nextBtn);
    ctrls.appendChild(vol); ctrls.appendChild(els.ktvBtn); ctrls.appendChild(els.queueBtn);
    left.appendChild(ctrls);
    els.queuePanel = mkEl("div", "kugou-queue-panel hide");
    els.queuePanel.id = "kugouQueuePanel";
    els.queueList = mkEl("div", "kugou-queue-list");
    els.queueList.id = "kugouQueueList";
    els.queuePanel.appendChild(els.queueList);
    left.appendChild(els.queuePanel);
    main.appendChild(left);
    const lyrCard = mkEl("div", "kugou-lyr-card");
    const lyrHead = mkEl("div", "kugou-lyr-head");
    lyrHead.appendChild(mkEl("span", "msg", T("歌词")));
    const followLab = document.createElement("label");
    followLab.className = "msg";
    els.follow = document.createElement("input");
    els.follow.type = "checkbox"; els.follow.checked = followOn();
    els.follow.id = "kugouFollow";
    els.follow.setAttribute("aria-label", T("跟随滚动"));
    followLab.appendChild(els.follow);
    followLab.appendChild(document.createTextNode(T("跟随滚动")));
    lyrHead.appendChild(followLab);
    lyrCard.appendChild(lyrHead);
    els.lyrBox = mkEl("div", "kugou-lyr-scroll");
    els.lyrBox.id = "kugouLyrics";
    lyrCard.appendChild(els.lyrBox);
    main.appendChild(lyrCard);
    page.appendChild(main);
    const browse = $("musicBrowse");
    if (browse && browse.parentNode === view) view.insertBefore(page, browse); else view.appendChild(page);
    els.page = page;
  }
  function buildTab() {
    const subnav = $("musicSubnav");
    if (!subnav || $("musicPlayerPageTab")) return;
    els.tab = document.createElement("button");
    els.tab.type = "button"; els.tab.id = "musicPlayerPageTab";
    els.tab.textContent = T("播放页");
    els.tab.setAttribute("aria-label", T("播放页"));
    els.tab.addEventListener("click", () => { if (pageOpen) closePlayerPage(); else openPlayerPage(); });
    subnav.appendChild(els.tab);
    /* 播放页打开时点既有子导航（浏览/管理）=先关播放页再走 shell 路由（捕获相先行；终态=目标面板） */
    subnav.addEventListener("click", (ev) => {
      if (!pageOpen) return;
      const b = ev.target && ev.target.closest ? ev.target.closest("button") : null;
      if (!b || b.getAttribute("data-act") !== "sub") return;
      closePlayerPage(b.getAttribute("data-view") === "manage" ? "manage" : "browse");
    }, true);
  }

  /* ===== 播放页开合（列表与播放页并存互切——CSDN PC9.1 联动先例） ===== */
  function setTabActive(on) {
    if (els.tab) els.tab.classList.toggle("active", on);
    document.querySelectorAll("#musicSubnav button[data-act=\"sub\"]").forEach(b => {
      if (on) b.classList.remove("active");
      else b.classList.toggle("active", b.getAttribute("data-view") === prevPanel);
    });
  }
  function openPlayerPage() {
    if (pageOpen || !els.page) return;
    const browse = $("musicBrowse"), manage = $("musicManage");
    prevPanel = manage && !manage.classList.contains("hide") ? "manage" : "browse";
    pageOpen = true;
    if (browse) browse.classList.add("hide");
    if (manage) manage.classList.add("hide");
    els.page.classList.remove("hide");
    setTabActive(true);
    updateCurrent();
    if (!queueItems.length) loadQueue(); // X3：队列缓存预载（收藏态/元信息源；失败面在队列面板可见）
    if (lyrTrackId !== curId) loadLyricsFor(curId); // 开页补拉当前曲目歌词（updateCurrent 曲未变即早退，此处兜底）
    syncPlayState();
    syncProgress();
    lyrSync();
  }
  function closePlayerPage(restore) {
    if (!pageOpen || !els.page) return;
    pageOpen = false;
    els.page.classList.add("hide");
    els.page.classList.remove("kugou-playing");
    setTabActive(false);
    const want = restore || prevPanel;
    const browse = $("musicBrowse"), manage = $("musicManage");
    if (want === "manage") { if (browse) browse.classList.add("hide"); if (manage) manage.classList.remove("hide"); }
    else { if (manage) manage.classList.add("hide"); if (browse) browse.classList.remove("hide"); }
  }

  /* ===== 当前曲目状态同步（#player 唯一真相源；musicCurrentId 经 musicKtvHooks 读取——既有触点勿重造） ===== */
  function resolveMeta(id) {
    const hit = queueItems.find(t => String(t.id) === id);
    if (hit) return { title: String(hit.title || "(untitled)"), artist: String(hit.artistName || ""), album: String(hit.albumName || "") };
    const rows = document.querySelectorAll("#musicTable tbody tr[data-tid]");
    for (let i = 0; i < rows.length; i++) {
      if (rows[i].getAttribute("data-tid") === id && rows[i].cells && rows[i].cells.length >= 4) {
        return { title: rows[i].cells[1].textContent || "", artist: rows[i].cells[2].textContent || "", album: rows[i].cells[3].textContent || "" };
      }
    }
    const h = hooks();
    return { title: h.title || T("未知曲目"), artist: "", album: "" };
  }
  function updateCurrent() {
    const h = hooks();
    const id = String(h.currentId || "");
    if (id === curId) return;
    curId = id;
    curMeta = id ? resolveMeta(id) : { title: "", artist: "", album: "" };
    if (els.title) els.title.textContent = id ? (curMeta.title || T("未知曲目")) : T("未在播放");
    if (els.artist) els.artist.textContent = id ? (curMeta.artist || T("未知艺术家")) : "";
    if (els.album) els.album.textContent = id ? String(curMeta.album || "") : "";
    if (els.headTitle) els.headTitle.textContent = id ? (T("正在播放") + " · " + String(curMeta.title || "")) : T("正在播放");
    syncFavBtn(); // X3：收藏心随曲目切换重建（favHint 取队列缓存 favoriteTime）
    barSyncMeta(); // X3：底部播放条元信息同步（酷狗播放条=歌名+歌手/专辑）
    loadLyricsFor(id);
    updateQueueHighlight();
  }
  function syncPlayState() {
    const pl = $("player"); if (!pl || !els.playBtn) return;
    const paused = !!pl.paused;
    els.playBtn.textContent = paused ? "▶" : "⏸";
    els.playBtn.setAttribute("aria-label", T(paused ? "播放" : "暂停"));
    if (els.page) els.page.classList.toggle("kugou-playing", !paused && pageOpen);
  }
  function syncProgress() {
    const pl = $("player"); if (!pl || !els.prog) return;
    const dur = Number(pl.duration) || 0;
    const cur = Number(pl.currentTime) || 0;
    if (!progSeeking) { els.prog.max = String(Math.max(0, dur)); els.prog.value = String(cur); }
    if (els.timeCur) els.timeCur.textContent = fmtTime(cur);
    if (els.timeDur) els.timeDur.textContent = fmtTime(dur);
  }
  function onTimeUpdate() { syncProgress(); lyrSync(); updateCurrent(); }

  /* ===== 歌词面板（酷狗化：当前行高亮渐变字+邻行透明度梯度+居中平滑滚动+译文副行；数据=既有 /lyrics/list 1:N） ===== */
  function renderLyrEmpty(text) {
    if (!els.lyrBox) return;
    els.lyrBox.innerHTML = "";
    els.lyrBox.appendChild(mkEl("div", "kugou-lyr-empty", text));
  }
  function renderLyrErr(text, tid) {
    if (!els.lyrBox) return;
    els.lyrBox.innerHTML = "";
    failMsg(els.lyrBox, text, () => loadLyricsFor(tid)); // failMsg 先例：错误可见+重试（R2）
  }
  async function loadLyricsFor(id) {
    const tid = String(id || "");
    lyrTrackId = tid; lyrActiveIdx = -1; lyrLines = []; lyrOffsetMs = 0;
    if (!tid) { renderLyrEmpty(T("未在播放")); return; }
    if (!els.lyrBox) return;
    els.lyrBox.innerHTML = "";
    els.lyrBox.appendChild(mkEl("div", "kugou-lyr-empty", T("加载中…")));
    let listRes = null;
    try { listRes = await api("/api/music/tracks/" + encodeURIComponent(tid) + "/lyrics/list"); } catch (e) { listRes = null; }
    if (lyrTrackId !== tid) return; // 已切曲=丢弃在途结果
    let items = null;
    if (listRes && listRes.resp.ok) { const d = (listRes.body || {}).data || {}; items = Array.isArray(d.items) ? d.items : []; }
    else if (listRes && listRes.resp.status !== 404) { renderLyrErr(T("歌词加载失败") + " (HTTP " + listRes.resp.status + ")", tid); return; }
    if (items) { renderLyricsFromVersions(items); return; }
    let res = null; // list 端点 404/不可用（旧服务端）→ 回落单数 GET（music-lyrics 同路径）
    try { res = await api("/api/music/tracks/" + encodeURIComponent(tid) + "/lyrics"); } catch (e) { res = null; }
    if (lyrTrackId !== tid) return;
    if (!res) { renderLyrErr(T("歌词加载失败"), tid); return; }
    if (res.resp.status === 404) { renderLyrEmpty(T("暂无歌词")); return; }
    if (!res.resp.ok) { renderLyrErr(T("歌词加载失败") + " (HTTP " + res.resp.status + ")", tid); return; }
    renderLyricsFromVersions([(res.body || {}).data || {}]);
  }
  function renderLyricsFromVersions(items) {
    if (!els.lyrBox) return;
    const primary = items[0] || {};
    let trans = null;
    for (let i = 1; i < items.length; i++) {
      const it = items[i];
      if (it && it.lang != null && String(it.lang).trim() !== "") { trans = it; break; } // 首个译文版本（music-ktv 双语同口径）
    }
    const isLrc = (primary.format || "lrc") === "lrc";
    const lines = isLrc && Array.isArray(primary.lines) ? primary.lines : [];
    lyrOffsetMs = Number(primary.offsetMs) || 0;
    els.lyrBox.innerHTML = ""; lyrLines = []; lyrActiveIdx = -1;
    if (!lines.length) {
      if (primary.lyrics != null && String(primary.lyrics).trim()) {
        const pre = document.createElement("pre");
        pre.style.cssText = "white-space:pre-wrap;text-align:center;color:var(--color-ink2);font-size:14px;line-height:1.8;margin:0;padding:24px 8px";
        pre.textContent = String(primary.lyrics);
        els.lyrBox.appendChild(pre);
        return;
      }
      renderLyrEmpty(T("暂无歌词"));
      return;
    }
    const transLines = trans && Array.isArray(trans.lines) ? trans.lines : [];
    lines.forEach((ln, i) => {
      const ms = Number(ln && ln.timeMs) || 0;
      const wrap = document.createElement("div");
      wrap.className = "kugou-lyr-line";
      const d = document.createElement("div");
      d.className = "kugou-lyr-text";
      d.textContent = ln && ln.text != null ? String(ln.text) : "";
      wrap.appendChild(d);
      const tr = transLines[i];
      if (tr && tr.text != null && String(tr.text).trim()) {
        const s = document.createElement("div");
        s.className = "kugou-lyr-tr";
        s.textContent = String(tr.text);
        wrap.appendChild(s);
      }
      wrap.title = fmtTime(ms / 1000);
      wrap.onclick = () => { const pl = $("player"); if (pl) pl.currentTime = Math.max(0, (ms + lyrOffsetMs) / 1000); };
      els.lyrBox.appendChild(wrap);
      lyrLines.push({ timeMs: ms, el: wrap });
    });
    paintLyrProximity();
    lyrSync();
  }
  function paintLyrProximity() {
    for (let i = 0; i < lyrLines.length; i++) {
      const el = lyrLines[i].el;
      if (!el || !el.style) continue;
      const d = lyrActiveIdx < 0 ? 99 : Math.abs(i - lyrActiveIdx);
      el.style.opacity = d === 0 ? "1" : d === 1 ? "0.65" : d === 2 ? "0.45" : "0.28"; // KTV 透明度梯度同口径
    }
  }
  function lyrSync() {
    if (!pageOpen || !lyrLines.length) return;
    const h = hooks();
    if (!lyrTrackId || lyrTrackId !== String(h.currentId || "")) return; // 仅本曲目播放时同步（既有纪律）
    const pl = $("player");
    if (!pl) return;
    const nowMs = Math.round((Number(pl.currentTime) || 0) * 1000);
    let idx = -1;
    for (let i = 0; i < lyrLines.length; i++) { if (lyrLines[i].timeMs + lyrOffsetMs <= nowMs) idx = i; }
    if (idx === lyrActiveIdx) return;
    const prev = lyrActiveIdx >= 0 ? lyrLines[lyrActiveIdx] : null;
    if (prev && prev.el && prev.el.classList) prev.el.classList.remove("kugou-lyr-cur");
    lyrActiveIdx = idx;
    paintLyrProximity();
    if (idx < 0) return;
    const el = lyrLines[idx].el;
    if (el && el.classList) el.classList.add("kugou-lyr-cur");
    if (followOn() && el && typeof el.scrollIntoView === "function") {
      try { el.scrollIntoView({ block: "center" }); } catch (e) { /* 无滚动容器时忽略 */ }
    }
  }

  /* ===== 播放队列（队列态 musicQueueIds 为域文件闭包私有、无读面——面板源=/api/music/tracks 首页，
   * 点击经既有 musicQueueOpen+playTrack 重开队列=与行播放同语义；不新建播放路径） ===== */
  async function loadQueue() {
    const box = els.queueList;
    if (!box) return;
    box.innerHTML = "";
    box.appendChild(mkEl("div", "kugou-lyr-empty", T("加载中…")));
    let res = null;
    try { res = await api("/api/music/tracks?limit=50"); } catch (e) { res = null; }
    if (!res) { box.innerHTML = ""; failMsg(box, T("曲目列表加载失败"), loadQueue); return; }
    if (!res.resp.ok) { box.innerHTML = ""; failMsg(box, T("曲目列表加载失败") + " (HTTP " + res.resp.status + ")", loadQueue); return; }
    const d = (res.body || {}).data || {};
    queueItems = Array.isArray(d.items) ? d.items : [];
    renderQueue();
  }
  function renderQueue() {
    const box = els.queueList;
    if (!box) return;
    box.innerHTML = "";
    if (!queueItems.length) { box.appendChild(mkEl("div", "kugou-lyr-empty", T("暂无曲目"))); return; }
    queueItems.forEach((t, i) => {
      const row = document.createElement("div");
      row.className = "kugou-q-row";
      row.setAttribute("data-qid", String((t && t.id) || ""));
      const idx = mkEl("span", "kugou-q-idx", String(i + 1));
      const mainBox = mkEl("span", "kugou-q-main");
      mainBox.appendChild(mkEl("span", "kugou-q-title", String((t && t.title) || "(untitled)")));
      const meta = [t && t.artistName, t && t.albumName].filter(x => x != null && String(x) !== "").join(" · ");
      if (meta) mainBox.appendChild(mkEl("span", "kugou-q-sub", meta));
      const dur = mkEl("span", "kugou-q-dur", t && t.durationSeconds != null ? fmtTime(t.durationSeconds) : "");
      row.appendChild(idx); row.appendChild(mainBox); row.appendChild(dur);
      row.onclick = () => playQueueAt(i);
      box.appendChild(row);
    });
    updateQueueHighlight();
    syncFavBtn(); // X3：队列缓存到位后收藏心状态回填
  }
  function playQueueAt(i) {
    const t = queueItems[i];
    if (!t || !t.id) return;
    const ids = queueItems.map(x => String((x && x.id) || ""));
    if (HX.music && typeof HX.music.musicQueueOpen === "function") HX.music.musicQueueOpen(ids, i);
    if (HX.music && typeof HX.music.playTrack === "function") HX.music.playTrack(String(t.id));
  }
  function updateQueueHighlight() {
    const box = els.queueList;
    if (!box || !box.querySelectorAll) return;
    Array.prototype.forEach.call(box.querySelectorAll(".kugou-q-row"), row => {
      row.classList.toggle("kugou-q-cur", row.getAttribute("data-qid") === curId);
    });
  }

  /* ===== 播放模式（顺序/随机/单曲——本地状态+localStorage，不造后端；来源=research.md ③） ===== */
  function pickShuffleId() {
    const cands = [];
    const rows = document.querySelectorAll("#musicTable tbody tr[data-tid]");
    for (let i = 0; i < rows.length; i++) {
      const tid = rows[i].getAttribute("data-tid");
      if (tid && tid !== curId) cands.push(tid);
    }
    if (!cands.length) {
      queueItems.forEach(t => { const tid = String((t && t.id) || ""); if (tid && tid !== curId) cands.push(tid); });
    }
    if (!cands.length) return "";
    return cands[Math.floor(Math.random() * cands.length)];
  }
  function paintModeBtn() {
    if (!els.modeBtn) return;
    const m = modeGet();
    els.modeBtn.textContent = MODE_ICON[m];
    const lab = T("播放模式") + "：" + MODE_LABEL[m];
    els.modeBtn.title = lab;
    els.modeBtn.setAttribute("aria-label", lab);
  }
  function cycleMode() {
    const next = MODES[(MODES.indexOf(modeGet()) + 1) % MODES.length];
    modeSet(next);
    paintModeBtn();
    barSyncMode(); // X3：播放条模式钮同步
  }
  /* 手动「下一曲」=模式感知（随机→随机候选；顺序/单曲→既有队列序进）。包装 globalThis.musicQueueNext：
   * shell ACTIONS 与 app.js ended 闭链均裸全局名动态解析（app.js 引导层 A=globalThis 实证）→ 包装即全覆盖；
   * 注入时序不定（动态 script 与 defer 交错）→ init/DOMContentLoaded/load 三次幂等尝试。 */
  function wrapQueueNext() {
    const orig = globalThis.musicQueueNext;
    if (typeof orig !== "function" || orig.__kugouWrapped) return;
    const wrapped = function () {
      if (modeGet() === "shuffle") {
        const id = pickShuffleId();
        if (id && HX.music && typeof HX.music.playTrack === "function") { HX.music.playTrack(id, true); return; }
      }
      return orig.apply(this, arguments);
    };
    wrapped.__kugouWrapped = true;
    globalThis.musicQueueNext = wrapped;
    if (HX.music) HX.music.musicQueueNext = wrapped; // HX 面同步（harness/后续调用方一致）
  }
  /* 自动切歌（播完一首）=捕获相 ended（document 捕获先于 app.js 目标相监听，注册先后无关）：
   * 单曲=拦截+原曲重播（队列索引不漂移）；随机=拦截+随机候选（无候选=放行默认顺序）；顺序=放行。 */
  function bindEndedCapture() {
    document.addEventListener("ended", (ev) => {
      const pl = $("player");
      if (!pl || ev.target !== pl) return;
      const mode = modeGet();
      if (mode === "single") {
        ev.stopPropagation();
        try {
          pl.currentTime = 0;
          const p = pl.play();
          if (p && p.catch) p.catch(() => { /* 自动播放策略拒绝=静默（KTV 同款） */ });
        } catch (e) { /* 忽略 */ }
        syncPlayState();
        return;
      }
      if (mode === "shuffle") {
        const id = pickShuffleId();
        if (id && HX.music && typeof HX.music.playTrack === "function") {
          ev.stopPropagation();
          HX.music.playTrack(id, true);
        }
      }
    }, true);
  }

  /* ===== 控制区接线 ===== */
  function wireControls() {
    const pl = $("player");
    els.backBtn.onclick = () => closePlayerPage();
    els.playBtn.onclick = () => {
      if (!pl) return;
      if (pl.paused) { const p = pl.play(); if (p && p.catch) p.catch(() => { /* 自动播放策略=静默 */ }); }
      else pl.pause();
      syncPlayState();
    };
    els.prevBtn.onclick = () => { if (HX.music && typeof HX.music.musicQueuePrev === "function") HX.music.musicQueuePrev(); };
    els.nextBtn.onclick = () => {
      if (typeof globalThis.musicQueueNext === "function") globalThis.musicQueueNext();
      else if (HX.music && typeof HX.music.musicQueueNext === "function") HX.music.musicQueueNext();
    };
    els.modeBtn.onclick = cycleMode;
    els.ktvBtn.onclick = () => {
      const h = hooks();
      if (HX.musicKtv && typeof HX.musicKtv.openKtv === "function") HX.musicKtv.openKtv(curId || h.currentId, curMeta.title);
      else toast(T("歌词加载失败"), false); // music-ktv 未加载=可见错误（R2；白名单守卫下理论不可达）
    };
    els.queueBtn.onclick = () => {
      const hidden = els.queuePanel.classList.contains("hide");
      els.queuePanel.classList.toggle("hide", !hidden);
      if (hidden) loadQueue(); // 每次展开重拉（轻量，免陈旧队列）
    };
    els.prog.addEventListener("input", () => {
      progSeeking = true;
      if (els.timeCur) els.timeCur.textContent = fmtTime(Number(els.prog.value) || 0);
    });
    els.prog.addEventListener("change", () => {
      progSeeking = false;
      const p2 = $("player");
      if (p2) p2.currentTime = Number(els.prog.value) || 0;
    });
    /* X3：播放页音量/静音委托 barApplyVol/barToggleMute（与底部播放条双向同步，单一实现） */
    els.vol.addEventListener("input", () => barApplyVol(els.vol.value));
    els.muteBtn.onclick = () => barToggleMute();
    /* X3：收藏心（酷狗概念版收藏一级入口；三参 toggleFavorite 复用） */
    els.favBtn.onclick = () => {
      if (!curId) { toast(T("未在播放"), false); return; }
      if (HX.music && typeof HX.music.toggleFavorite === "function") HX.music.toggleFavorite(curId, els.favBtn, favHintFor(curId));
    };
    els.follow.onchange = () => { try { localStorage.setItem(FOLLOW_KEY, els.follow.checked ? "1" : "0"); } catch (e) { /* 忽略 */ } };
    if (pl) {
      pl.addEventListener("timeupdate", onTimeUpdate);
      pl.addEventListener("durationchange", syncProgress);
      pl.addEventListener("loadedmetadata", () => { syncProgress(); updateCurrent(); });
      pl.addEventListener("play", () => { syncPlayState(); updateCurrent(); });
      pl.addEventListener("pause", syncPlayState);
      pl.addEventListener("ended", syncPlayState);
    }
  }
  function applyVol() {
    const pl = $("player");
    let v = 1;
    try { const raw = Number(localStorage.getItem(VOL_KEY)); if (isFinite(raw) && raw >= 0 && raw <= 1) v = raw; } catch (e) { /* 默认满音量 */ }
    lastVol = v > 0 ? v : 1;
    if (pl) { pl.volume = v; pl.muted = v === 0; }
    barApplyVol(v); // X3：播放条音量钮/滑条同步（骨架缺失时 barApplyVol 内部守卫）
  }

  /* ===== 收藏心（X3 酷狗对标批：概念版 2.0.4 底部操作区含收藏，一级入口；toggleFavorite 三参形态复用，勿重造路径） ===== */
  function favHintFor(id) {
    const hit = queueItems.find(t => String(t.id) === String(id));
    return hit ? !!hit.favoriteTime : null; // null=队列缓存未载 → 不猜（按钮态由 syncFavBtn 维护）
  }
  function syncFavBtn() {
    if (!els.favBtn) return;
    if (!curId) { els.favBtn.classList.add("hide"); return; }
    els.favBtn.classList.remove("hide");
    const fav = favHintFor(curId);
    els.favBtn.setAttribute("data-fav", fav ? "1" : "0");
    if (els.favGlyph) els.favGlyph.textContent = fav ? "♥" : "♡";
    const lab = (fav ? T("已收藏") : T("收藏")) + " · " + String(curMeta.title || "");
    els.favBtn.title = lab; els.favBtn.setAttribute("aria-label", lab);
  }

  /* ===== 底部播放条（X3 酷狗对标批：酷狗 PC 播放条形态——封面缩略+歌名/歌手+走带+进度+模式/歌词/队列+音量；
   * 骨架=index.html #musicPlayerBar 静态 DOM（本文件只接线与同步；#player 仍为唯一音频真相源）。 ===== */
  const bar = { seeking: false, curId: "" };
  function barSyncMeta() {
    if (!bar.title) return; // 骨架未接线（index.html 未更新）=降级不抛（R2：缺失走既有播放页/管理页，不静默坏）
    const h = hooks();
    const id = String(h.currentId || "");
    if (bar.curId === id) return;
    bar.curId = id;
    const meta = id ? resolveMeta(id) : { title: "", artist: "", album: "" };
    bar.title.textContent = id ? (meta.title || T("未知曲目")) : T("正在播放");
    const sub = [meta.artist, meta.album].filter(x => x != null && String(x).trim() !== "").join(" · ");
    if (bar.artist) bar.artist.textContent = sub;
  }
  function barSyncProgress() {
    const pl = $("player"); if (!pl || !bar.prog) return;
    const dur = Number(pl.duration) || 0;
    const cur = Number(pl.currentTime) || 0;
    if (!bar.seeking) { bar.prog.max = String(Math.max(0, dur)); bar.prog.value = String(cur); }
    if (bar.timeCur) bar.timeCur.textContent = fmtTime(cur);
    if (bar.timeDur) bar.timeDur.textContent = fmtTime(dur);
  }
  function barSyncState() {
    const pl = $("player"); if (!pl) return;
    const paused = !!pl.paused;
    if (bar.playBtn) {
      bar.playBtn.textContent = paused ? "▶" : "⏸";
      const lab = T(paused ? "播放" : "暂停");
      bar.playBtn.setAttribute("aria-label", lab); bar.playBtn.title = lab;
    }
    if (els.page) els.page.classList.toggle("kugou-playing", !paused && pageOpen);
    const bb = $("musicPlayerBar");
    if (bb) bb.classList.toggle("kugou-bar-playing", !paused);
  }
  function barSyncMode() {
    if (!bar.modeBtn) return;
    const m = modeGet();
    bar.modeBtn.textContent = MODE_ICON[m];
    const lab = T("播放模式") + "：" + MODE_LABEL[m];
    bar.modeBtn.title = lab; bar.modeBtn.setAttribute("aria-label", lab);
  }
  function barApplyVol(v) {
    const p = $("player");
    const vv = Math.max(0, Math.min(1, Number(v) || 0));
    if (p) { p.volume = vv; p.muted = vv === 0; }
    lastVol = vv > 0 ? vv : lastVol;
    try { localStorage.setItem(VOL_KEY, String(vv)); } catch (e) { /* 存储不可用忽略 */ }
    const icon = vv === 0 ? "🔇" : "🔊";
    if (bar.vol && Number(bar.vol.value) !== vv) bar.vol.value = String(vv);
    if (bar.muteBtn) bar.muteBtn.textContent = icon;
    if (els.vol && Number(els.vol.value) !== vv) els.vol.value = String(vv); // 播放条/播放页音量双向同步
    if (els.muteBtn) els.muteBtn.textContent = icon;
  }
  function barToggleMute() {
    const p = $("player"); if (!p) return;
    const cur = Number((bar.vol || els.vol || {}).value);
    if (p.muted || cur === 0) { const v = lastVol > 0 ? lastVol : 1; barApplyVol(v); }
    else { lastVol = cur || lastVol; barApplyVol(0); }
  }
  function initBar() {
    bar.prog = $("kugouBarProg"); bar.timeCur = $("kugouBarTimeCur"); bar.timeDur = $("kugouBarTimeDur");
    bar.playBtn = $("kugouBarPlayBtn"); bar.modeBtn = $("kugouBarModeBtn"); bar.title = $("pbTitle");
    bar.artist = $("kugouBarArtist"); bar.cover = $("kugouBarCover"); bar.vol = $("kugouBarVol"); bar.muteBtn = $("kugouBarMuteBtn");
    if (!bar.prog || !bar.playBtn) return; // 骨架缺失=不接线（降级路径，勿抛）
    bar.playBtn.onclick = () => {
      const pl = $("player"); if (!pl) return;
      if (pl.paused) { const p = pl.play(); if (p && p.catch) p.catch(() => { /* 自动播放策略=静默（KTV 同款） */ }); }
      else pl.pause();
      barSyncState();
    };
    if (bar.cover) bar.cover.onclick = () => { openPlayerPage(); };
    if (bar.modeBtn) bar.modeBtn.onclick = () => { cycleMode(); barSyncMode(); };
    const lyr = $("kugouBarLyricBtn");
    if (lyr) lyr.onclick = () => {
      const h = hooks(); const id = String(h.currentId || "");
      if (!id) { toast(T("未在播放"), false); return; }
      if (HX.music && typeof HX.music.openLyrics === "function") HX.music.openLyrics(id, String((bar.title && bar.title.textContent) || ""));
      else toast(T("歌词加载失败"), false); // R2：可见
    };
    const qb = $("kugouBarQueueBtn");
    if (qb) qb.onclick = () => {
      openPlayerPage();
      if (els.queuePanel && els.queuePanel.classList.contains("hide")) { els.queuePanel.classList.remove("hide"); loadQueue(); }
    };
    bar.prog.addEventListener("input", () => { bar.seeking = true; if (bar.timeCur) bar.timeCur.textContent = fmtTime(Number(bar.prog.value) || 0); });
    bar.prog.addEventListener("change", () => { bar.seeking = false; const p2 = $("player"); if (p2) p2.currentTime = Number(bar.prog.value) || 0; });
    if (bar.vol) bar.vol.addEventListener("input", () => barApplyVol(bar.vol.value));
    if (bar.muteBtn) bar.muteBtn.onclick = barToggleMute;
    const pl = $("player");
    if (pl) {
      pl.addEventListener("timeupdate", () => { barSyncProgress(); barSyncMeta(); });
      pl.addEventListener("play", barSyncState);
      pl.addEventListener("pause", barSyncState);
      pl.addEventListener("playing", barSyncState);
      pl.addEventListener("loadedmetadata", barSyncProgress);
      pl.addEventListener("durationchange", barSyncProgress);
      pl.addEventListener("ended", barSyncState);
    }
    barSyncMeta(); barSyncProgress(); barSyncState(); barSyncMode();
  }

  /* ===== 初始化（幂等；harness DOM stub 下 buildPage 因 view-music 缺失安全空转） ===== */
  function init() {
    buildPage();
    if (!els.page) return; // view-music 不存在（harness/异常页面）=整体不挂载
    buildTab();
    wireControls();
    bindEndedCapture();
    paintModeBtn();
    updateCurrent();
    wrapQueueNext();
    initBar(); // X3：底部播放条接线（酷狗播放条）
    applyVol(); // X3：音量初始化置于 initBar 后（播放条滑条/图标一并同步）
  }
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", init);
  else init();
  window.addEventListener("load", wrapQueueNext); // 时序兜底：app.js 引导层别名晚于动态注入时补包装

  HX.musicPlayer = Object.assign(HX.musicPlayer || {}, {
    openPlayerPage, closePlayerPage, cycleMode, modeGet, loadLyricsFor, lyrSync, updateCurrent,
    loadQueue, renderQueue, playQueueAt, pickShuffleId, wrapQueueNext, init,
  });
})();
