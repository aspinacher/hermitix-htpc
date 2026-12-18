/* ===== web/player-menu.js — 播放器 QQ影音风格重设计：自绘右键菜单 + 悬浮控制接线 =====
 * 用户口径：「播放界面屏蔽浏览器自己的右键菜单，参考QQ影音的播放风格重新设计播放的界面」
 *          「设计自己的右键菜单」。任务书=.localdata/player-qq-style/brief.md（A/B/C 节）。
 *
 * 职责：
 *  - A1 全页 contextmenu preventDefault（浏览器菜单零出现）+ 自绘深色菜单：光标处弹出、
 *    视口内夹紧、子菜单（声音/画面/字幕/音轨/片头片尾/倍速）、勾选态、Esc/点外部/选后关闭；
 *  - A2 控制条右端 ≡ 钮锚定弹同一菜单（可发现性+可达性）；
 *  - B  悬浮控制条接线：播放/暂停、上一个/下一个、进度条（点击/拖动定位）、时间、
 *    音量（图标+悬停展开滑条）、媒体库、全屏（影院）；单击视频=播放/暂停、双击=影院切换
 *    （250ms 消歧）；自动隐藏（播放中鼠标静止 ~3s → 顶/底条+光标隐藏，mousemove 恢复；
 *    暂停/空态/菜单开/抽屉开/面板开不隐藏）；画面控制（比例/亮度/旋转）；
 *  - C  菜单项全部接既有 player.js / player-features.js 功能（R3：经页面全局函数与 pui/
 *    window.T 既有约定调用；本文件对外仅暴露 window.PM 命名空间，含测试钩子）。
 *
 * 加载序：index.html 末位（player.js / player-features.js / player-audio-derive.js 之后）。
 * CSP：script-src 'self' 无 unsafe-inline——本文件外置，无内联脚本/内联事件属性。
 * 纪律：R2 菜单动作失败=状态条可见反馈（动作统一 try/catch → setStatus 红色）；
 *       R4 菜单文案短标签，无解释性长文案。 */
"use strict";
(function () {
  const PM = {};
  window.PM = PM;
  PM.stats = { clicks: 0, dblclicks: 0, toggles: 0, menusOpened: 0 };

  /* ---------- i18n 种子注入 ----------
   * 键表机制=web-console i18n.js（DICT zh-CN/en，t() 缺失回退键名）。该文件属其他插件，
   * 本轮写范围禁改——新菜单键经 I18N.dict 公开扩展点在运行时登记 en 译项（zh 键=键名本身，
   * 无需登记）。已存在的键（如「字幕」「媒体库」）不覆盖。整合期建议 lead 把本表移入
   * i18n.js 双块（申报见回报⑦）。 */
  const EN_SEED = {
    "播放": "Play", "暂停": "Pause", "声音": "Sound", "静音": "Mute", "取消静音": "Unmute",
    "画面": "Picture", "比例": "Aspect", "默认": "Default", "拉伸": "Stretch",
    "亮度": "Brightness", "加亮 10%": "Brightness +10%", "减亮 10%": "Brightness -10%",
    "亮度已复位": "Brightness reset", "旋转": "Rotation", "左转 90°": "Rotate left 90°",
    "右转 90°": "Rotate right 90°", "旋转已复位": "Rotation reset", "画面比例：": "Aspect: ",
    "字幕": "Subtitles", "关闭": "Off", "上传外挂字幕": "Upload subtitle file…",
    "提取内嵌字幕": "Extract embedded subtitle…", "字幕面板": "Subtitle panel…",
    "音轨": "Audio track", "登记音轨": "Register audio track…", "音轨面板": "Audio track panel…",
    "片头片尾": "Intro / Outro", "设片头起点": "Set intro start", "设片头终点": "Set intro end",
    "设片尾起点": "Set outro start", "设片尾终点": "Set outro end", "清除设置": "Clear marks",
    "到点自动跳过": "Auto-skip at marks", "跳尾面板": "Skip panel…",
    "倍速": "Speed", "影院模式": "Theater mode", "播完自动连播": "Auto-play next",
    "收藏": "Favorite", "下载": "Download", "媒体库": "Media library", "返回": "Back",
    "菜单操作失败：": "Menu action failed: ", "已开启：": "On: ", "已关闭：": "Off: ",
    "开": "on", "关": "off"
  };
  try {
    const D = window.I18N && window.I18N.dict;
    if (D && D["en"]) { for (const k in EN_SEED) { if (!(k in D["en"])) D["en"][k] = EN_SEED[k]; } }
  } catch (e) { /* i18n 不可用=回退键名（中文），不阻断 */ }

  /* ---------- 画面状态（比例/亮度/旋转；任务书 A 画面▸） ---------- */
  const view = { fit: "contain", bright: 1, rot: 0 };
  PM.view = view;
  function applyView() {
    const w = $("theaterWrap"); const v = $("video");
    if (!w || !v) return;
    w.classList.remove("fit-contain", "fit-cover", "fit-169", "fit-43");
    w.classList.add("fit-" + view.fit);
    v.style.filter = view.bright !== 1 ? "brightness(" + view.bright + ")" : "";
    const rot = ((view.rot % 360) + 360) % 360;
    v.style.transform = rot !== 0 ? "rotate(" + rot + "deg)" : "";
  }
  function fitLabel(f) { return ({ contain: T("默认"), cover: T("拉伸"), "169": "16:9", "43": "4:3" })[f] || f; }
  function setFit(f) { view.fit = f; applyView(); setStatus(T("画面比例：") + fitLabel(f)); }
  function bumpBright(d) {
    view.bright = Math.min(2, Math.max(0.2, Math.round((view.bright + d) * 10) / 10));
    applyView();
    setStatus(T("亮度：") + Math.round(view.bright * 100) + "%");
  }

  /* ---------- 自绘菜单组件（声明式 spec → DOM；子菜单/勾选态/夹紧/关闭） ---------- */
  let menuStack = []; // [{el, owner}] owner=null 为根菜单
  PM.isOpen = () => menuStack.length > 0;
  function closeMenus() {
    for (const m of menuStack) { if (m.el && m.el.parentNode) m.el.parentNode.removeChild(m.el); }
    menuStack = [];
  }
  PM.close = closeMenus;
  function clampXY(el, x, y) {
    const r = el.getBoundingClientRect();
    const maxX = window.innerWidth - r.width - 8;
    const maxY = window.innerHeight - r.height - 8;
    el.style.left = Math.max(8, Math.min(x, maxX)) + "px";
    el.style.top = Math.max(8, Math.min(y, maxY)) + "px";
  }
  function mountHost() { return document.fullscreenElement || document.body; }

  function buildMenu(spec, ownerMenu) {
    const m = document.createElement("div");
    m.className = "pm-menu" + (ownerMenu ? " pm-sub" : " pm-root");
    for (const it of spec) {
      if (it === "---") { const s = document.createElement("div"); s.className = "pm-sep"; m.appendChild(s); continue; }
      const row = document.createElement("div");
      row.className = "pm-item";
      const dis = !!(it.disabled && it.disabled());
      if (dis) row.classList.add("disabled");
      const chk = document.createElement("span");
      chk.className = "pm-chk";
      chk.textContent = (!dis && it.checked && it.checked()) ? "✓" : "";
      const lab = document.createElement("span");
      lab.className = "pm-label";
      lab.textContent = (typeof it.label === "function") ? it.label() : it.label;
      row.appendChild(chk); row.appendChild(lab);
      if (it.sub) {
        const ar = document.createElement("span"); ar.className = "pm-arrow"; ar.textContent = "▸";
        row.appendChild(ar);
        let childEl = null;
        const openChild = () => {
          if (childEl && childEl.parentNode) return;
          for (let i = menuStack.length - 1; i >= 0; i--) {
            if (menuStack[i].owner === m) { menuStack[i].el.remove(); menuStack.splice(i, 1); }
          }
          childEl = buildMenu(it.sub, m);
          mountHost().appendChild(childEl);
          menuStack.push({ el: childEl, owner: m });
          const r = row.getBoundingClientRect();
          const cr = childEl.getBoundingClientRect();
          let px = r.right - 2;
          if (px + cr.width > window.innerWidth - 8) px = r.left - cr.width + 2; // 右侧放不下 → 翻左侧
          clampXY(childEl, px, r.top - 5);
        };
        row.addEventListener("mouseenter", openChild);
        row.addEventListener("click", (e) => { e.stopPropagation(); openChild(); });
      } else if (it.action) {
        row.addEventListener("click", (e) => {
          e.stopPropagation();
          if (dis) return;
          closeMenus(); // 选后关闭（任务书 A）
          try { it.action(); } catch (err) {
            setStatus(T("菜单操作失败：") + ((err && err.message) || err), true); // R2：失败=可见反馈
          }
        });
      } else {
        row.classList.add("disabled");
      }
      m.appendChild(row);
    }
    return m;
  }

  function openMenuAt(x, y, spec, anchor) {
    closeMenus();
    const root = buildMenu(spec, null);
    mountHost().appendChild(root);
    menuStack.push({ el: root, owner: null });
    PM.stats.menusOpened++;
    const r = root.getBoundingClientRect();
    let px = x, py = y;
    if (anchor) { // ≡ 钮锚定：默认弹钮上方右对齐；上方放不下→钮下方
      px = anchor.right - r.width;
      py = anchor.top - r.height - 6;
      if (py < 8) py = anchor.bottom + 6;
    }
    clampXY(root, px, py);
    return root;
  }

  /* ---------- 全局关闭路径：Esc / 点菜单外部 / 全屏切换 ---------- */
  document.addEventListener("contextmenu", (e) => {
    e.preventDefault(); // 任务书 A：/player 全页屏蔽浏览器右键菜单（零出现）
    openMenuAt(e.clientX, e.clientY, buildSpec());
  });
  document.addEventListener("click", (e) => {
    if (!PM.isOpen()) return;
    let t = e.target; let inside = false;
    while (t && t !== document) {
      if (t.classList && t.classList.contains("pm-menu")) { inside = true; break; }
      t = t.parentNode;
    }
    if (!inside) closeMenus();
  });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && PM.isOpen()) { e.stopPropagation(); closeMenus(); }
  });
  document.addEventListener("fullscreenchange", () => { if (PM.isOpen()) closeMenus(); });

  /* ---------- 菜单 spec（任务书 A 菜单项清单；动作接既有功能） ---------- */
  function togglePlay() {
    const v = $("video"); if (!v) return;
    PM.stats.toggles++;
    if (v.paused) { const p = v.play(); if (p && p.catch) p.catch(() => {}); } else { v.pause(); }
  }
  function toggleTheater() {
    const fsEl = document.fullscreenElement || document.webkitFullscreenElement;
    if (fsEl === $("theaterWrap")) exitTheater(); else enterTheater();
  }
  function toggleChk(id, labelFn) {
    const c = $(id); if (!c) return;
    c.checked = !c.checked;
    c.dispatchEvent(new Event("change")); // 触发既有持久化（chkAutoSkip → localStorage）
    setStatus(labelFn(c.checked));
  }
  function openLibrary() {
    const fsEl = document.fullscreenElement || document.webkitFullscreenElement;
    if (fsEl === $("theaterWrap")) exitTheater(); // 影院态下先退影院（抽屉不在全屏子树内）
    document.body.classList.remove("deepclean"); // = 抽屉开（既有语义）
  }
  function subtitleSpec() {
    const items = [];
    items.push({ label: T("关闭"), action: () => {
      showOnlySubtitle(""); pui.activeSubId = "";
      renderSubList();
      setStatus(T("字幕已关闭"));
    } });
    (pui.subs || []).forEach(sub => {
      items.push({
        label: (sub.label || sub.id) + (sub.lang ? "（" + sub.lang + "）" : ""),
        checked: () => pui.activeSubId === sub.id,
        disabled: () => sub.format === "ass", // ass 浏览器不可渲染（既有硬限制 UI 明示口径）
        action: () => { if (pui.activeSubId === sub.id) hideSubtitle(sub); else activateSubtitle(sub); },
      });
    });
    items.push("---");
    items.push({ label: T("上传外挂字幕"), action: () => {
      if (!$("subPanel").classList.contains("open")) togglePanel("subPanel");
      const f = $("subFile"); if (f) f.focus();
    } });
    items.push({ label: T("提取内嵌字幕"), action: extractEmbeddedSubtitle });
    items.push({ label: T("字幕面板"), action: () => togglePanel("subPanel") });
    return { label: T("字幕"), sub: items };
  }
  function audioSpec() {
    const items = [];
    items.push({ label: T("关闭"), action: clearAudioPref }); // 关闭=清除当前偏好（既有函数）
    (pui.tracks || []).forEach(tr => {
      items.push({
        label: audioTrackLabel(tr),
        checked: () => pui.selectedTrack === tr.id,
        action: () => selectAudioTrack(tr.id),
      });
    });
    items.push("---");
    items.push({ label: T("登记音轨"), action: openAudioAddModal }); // 接既有 .pv-modal
    items.push({ label: T("音轨面板"), action: () => togglePanel("audioPanel") });
    return { label: T("音轨"), sub: items };
  }
  function skipSpec() {
    const items = [];
    items.push({ label: T("设片头起点"), action: () => markSkipAt("intro_start") });
    items.push({ label: T("设片头终点"), action: () => markSkipAt("intro_end") });
    items.push({ label: T("设片尾起点"), action: () => markSkipAt("outro_start") });
    items.push({ label: T("设片尾终点"), action: () => markSkipAt("outro_end") });
    items.push({ label: T("清除设置"), action: clearSkipMarks });
    items.push({ label: T("到点自动跳过"), checked: () => !!$("chkAutoSkip") && $("chkAutoSkip").checked,
      action: () => toggleChk("chkAutoSkip", (on) => T("到点自动跳过：") + (on ? T("开") : T("关"))) });
    items.push("---");
    items.push({ label: T("跳尾面板"), action: () => togglePanel("skipPanel") });
    return { label: T("片头片尾"), sub: items };
  }
  function buildSpec() {
    const v = $("video");
    const spec = [];
    spec.push({ label: () => (v && !v.paused) ? T("暂停") : T("播放"), action: togglePlay });
    spec.push({ label: T("声音"), sub: [
      { label: () => (v && v.muted) ? T("取消静音") : T("静音"), action: () => { if (v) v.muted = !v.muted; } },
    ] });
    spec.push({ label: T("画面"), sub: [
      { label: T("比例"), sub: [
        { label: T("默认"), checked: () => view.fit === "contain", action: () => setFit("contain") },
        { label: T("拉伸"), checked: () => view.fit === "cover", action: () => setFit("cover") },
        { label: "16:9", checked: () => view.fit === "169", action: () => setFit("169") },
        { label: "4:3", checked: () => view.fit === "43", action: () => setFit("43") },
      ] },
      { label: T("亮度"), sub: [
        { label: T("加亮 10%"), action: () => bumpBright(0.1) },
        { label: T("减亮 10%"), action: () => bumpBright(-0.1) },
        { label: T("复位"), action: () => { view.bright = 1; applyView(); setStatus(T("亮度已复位")); } },
      ] },
      { label: T("旋转"), sub: [
        { label: T("左转 90°"), action: () => { view.rot -= 90; applyView(); } },
        { label: T("右转 90°"), action: () => { view.rot += 90; applyView(); } },
        { label: T("复位"), action: () => { view.rot = 0; applyView(); setStatus(T("旋转已复位")); } },
      ] },
    ] });
    spec.push(subtitleSpec());
    spec.push(audioSpec());
    spec.push(skipSpec());
    spec.push({ label: T("倍速"), sub: RATE_VALUES.map(rt => ({
      label: rt + "x",
      checked: () => currentRateValue() === rt,
      action: () => setRateValue(rt),
    })) });
    spec.push({ label: T("影院模式"), checked: () => pui.theater, action: toggleTheater });
    spec.push({ label: T("播完自动连播"), checked: () => !!$("chkAutoNext") && $("chkAutoNext").checked,
      action: () => toggleChk("chkAutoNext", (on) => T("播完自动连播：") + (on ? T("开") : T("关"))) });
    spec.push({ label: () => { const it = selected(); const on = !!(it && isFav(it.id)); return (on ? "★ " : "☆ ") + T("收藏"); },
      disabled: () => !selected(), action: () => toggleFavorite() });
    spec.push({ label: T("下载"), disabled: () => !selected(), action: downloadSelected });
    spec.push({ label: T("媒体库"), action: openLibrary });
    spec.push("---");
    spec.push({ label: "← " + T("返回"), action: () => { const b = $("btnBack"); if (b) b.click(); } });
    return spec;
  }

  /* ---------- 底部控制条接线（播放/队列/进度/时间/音量/媒体库/≡/全屏） ---------- */
  function initBar() {
    const v = $("video");
    $("btnPlayMain").onclick = togglePlay;
    $("btnPrev").onclick = () => queueJump(-1);
    $("btnNext").onclick = () => queueJump(1);
    // #btnToggleLib 的 onclick 已由 player.js 绑定（deepclean toggle）——此处不重复绑定
    $("btnMenu").onclick = (e) => {
      e.stopPropagation();
      if (PM.isOpen()) { closeMenus(); return; }
      const r = e.currentTarget.getBoundingClientRect();
      openMenuAt(r.left, r.top, buildSpec(), r);
      wakeUI();
    };
    $("btnFullscreen").onclick = toggleTheater;
    $("btnMute").onclick = () => { v.muted = !v.muted; };
    $("volSlider").addEventListener("input", (e) => {
      v.volume = parseFloat(e.target.value);
      if (v.muted && v.volume > 0) v.muted = false; // 拖音量=取消静音意图（QQ影音口径）
    });
    // 进度条：细轨+accent 填充；点击/拖动定位（pointer capture）
    const seek = $("seekBar");
    let seeking = false;
    const paintSeek = (ratio) => {
      const f = $("seekFill"); if (!f) return;
      const r = (ratio != null) ? ratio : (v.duration ? (v.currentTime || 0) / v.duration : 0);
      f.style.width = (Math.min(1, Math.max(0, r)) * 100) + "%";
    };
    const paintTime = () => {
      const ti = $("timeInfo");
      if (ti) ti.textContent = fmtDuration(v.currentTime || 0) + " / " + fmtDuration(v.duration || 0);
    };
    const seekTo = (clientX) => {
      const track = seek.querySelector(".seek-track");
      const r = track.getBoundingClientRect();
      if (!r.width || !v.duration) return;
      const ratio = Math.min(1, Math.max(0, (clientX - r.left) / r.width));
      try { v.currentTime = ratio * v.duration; } catch (e) { /* seek 失败=状态条反馈由播放链既有错误路径承接 */ }
      paintSeek(ratio);
    };
    seek.addEventListener("pointerdown", (e) => {
      seeking = true;
      try { seek.setPointerCapture(e.pointerId); } catch (err) { /* 老浏览器降级 */ }
      seekTo(e.clientX);
    });
    seek.addEventListener("pointermove", (e) => { if (seeking) seekTo(e.clientX); });
    seek.addEventListener("pointerup", (e) => {
      seeking = false;
      try { seek.releasePointerCapture(e.pointerId); } catch (err) { /* 同上 */ }
    });
    const syncPlayIcon = () => { const b = $("btnPlayMain"); if (b) b.textContent = v.paused ? "▶" : "⏸"; };
    const syncVolUI = () => {
      const b = $("btnMute");
      if (b) b.textContent = v.muted ? "🔇" : (v.volume === 0 ? "🔈" : "🔊");
      const s = $("volSlider");
      if (s && document.activeElement !== s) s.value = String(v.muted ? 0 : (v.volume != null ? v.volume : 1));
    };
    v.addEventListener("timeupdate", () => { paintSeek(); paintTime(); });
    v.addEventListener("loadedmetadata", () => { paintSeek(); paintTime(); });
    v.addEventListener("durationchange", paintTime);
    v.addEventListener("play", () => { syncPlayIcon(); wakeUI(); });
    v.addEventListener("pause", () => { syncPlayIcon(); wakeUI(); });
    v.addEventListener("ended", syncPlayIcon);
    v.addEventListener("volumechange", syncVolUI); // muteBadge 同步在 player.js（300轮），互不干扰
    syncPlayIcon(); syncVolUI(); paintTime();
  }

  /* ---------- 单击/双击消歧（250ms）：单击=播放/暂停；双击=影院全屏切换 ---------- */
  function initVideoGestures() {
    const v = $("video");
    let clickTimer = null;
    v.addEventListener("click", () => {
      PM.stats.clicks++;
      if (clickTimer) return; // 第二击交由 dblclick 处理
      clickTimer = setTimeout(() => { clickTimer = null; togglePlay(); }, 250);
    });
    v.addEventListener("dblclick", () => {
      PM.stats.dblclicks++;
      if (clickTimer) { clearTimeout(clickTimer); clickTimer = null; }
      toggleTheater();
    });
  }

  /* ---------- 自动隐藏（任务书 B：播放中静止 ~3s；暂停/空态/菜单开/抽屉开/面板开不隐藏） ---------- */
  const AH = { idleMs: 3000, timer: null };
  function canAutoHide() {
    const v = $("video");
    if (!v) return false;
    if (!playState.url && !v.currentSrc && !v.src) return false; // 空态不隐藏
    if (v.paused || v.ended) return false;                        // 暂停不隐藏
    if (PM.isOpen()) return false;                                // 菜单开不隐藏
    if (!document.body.classList.contains("deepclean")) return false; // 抽屉开不隐藏
    if (document.querySelector(".player-panel.open")) return false;   // 面板开不隐藏
    if (document.querySelector(".pv-modal-overlay")) return false;    // 登记 modal 开不隐藏
    return true;
  }
  function scheduleAutoHide() {
    if (AH.timer) clearTimeout(AH.timer);
    AH.timer = setTimeout(() => {
      AH.timer = null;
      if (canAutoHide()) document.body.classList.add("ui-idle");
    }, AH.idleMs);
  }
  function wakeUI() {
    document.body.classList.remove("ui-idle");
    scheduleAutoHide();
  }
  document.addEventListener("mousemove", wakeUI, { passive: true });
  PM.uiIdle = () => document.body.classList.contains("ui-idle");
  PM.canAutoHide = canAutoHide;
  PM.wakeUI = wakeUI;

  /* ---------- 测试/探针钩子（E2E 与 DOM 探针用；只读状态+受控开合，不改播放链） ---------- */
  PM.menuLabels = () => Array.prototype.map.call(document.querySelectorAll(".pm-root > .pm-item .pm-label"), e => e.textContent);
  PM.subMenuLabels = () => Array.prototype.map.call(document.querySelectorAll(".pm-sub > .pm-item .pm-label"), e => e.textContent);
  PM.openSpec = () => openMenuAt(Math.round(window.innerWidth / 2), Math.round(window.innerHeight / 2), buildSpec());

  /* ---------- 装配 ---------- */
  applyView();
  initBar();
  initVideoGestures();
})();