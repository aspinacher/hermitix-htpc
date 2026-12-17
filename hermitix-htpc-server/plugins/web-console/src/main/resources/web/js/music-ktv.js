/* ===== js/music-ktv.js — 音乐 KTV 模式（沉浸式大字歌词，随播放同步） =====
 * 2026-12-16 KTV 批（web-console 音乐 KTV 模式）：新文件批——domain-music.js 791/800 行余量不足
 *（LRN-10 L3 view-supervision 新文件同纪律）；ConsoleResources.ASSETS 白名单同步扩容（28→29 项）。
 * 复用（勿重造）：
 *  - 歌词数据=与 music-lyrics 批同一端点 GET /api/music/tracks/{id}/lyrics（服务端 LrcParser 解析
 *    lines[{timeMs,text}]，多端同一真相源；本文件只做时间戳映射，无二次解析；404=无歌词=兜底）；
 *  - 同步纪律=domain-music.js lyricTimeUpdate 同款命中条件（timeMs+offsetMs<=nowMs）+
 *    「仅本曲目播放时同步」门（播放切走=冻结，与歌词面板行为一致）；
 *  - 跟随滚动偏好复用同一 localStorage 键（hermitix_lyrics_follow）。
 * 触点：index.html #musicPlayerBar「KTV 模式」按钮（本文件直连 addEventListener，不加 data-act——
 * shell.js 800 行触顶）；domain-music.js 歌词面板「KTV 模式」入口 → HX.musicKtv.openKtv；
 * 起播/队列/COM-11 上报全部走既有 playTrack（不新建播放路径）。 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  let ktvOpen = false;
  let ktvTrackId = "";
  let ktvTitle = "";
  let ktvLines = []; // [{timeMs, el}] —— KTV 视图自有 DOM 行（全屏 overlay，不与歌词面板共用节点）
  let ktvOffsetMs = 0; // 校准偏移（GET 响应 offsetMs；正值=歌词延后显示，同 music-lyrics 语义）
  let ktvActiveIdx = -1;
  let ktvSeeking = false; // 进度条拖动状态（拖动中 timeupdate 不覆写）
  let ktvOverlay = null, ktvBodyBox = null, ktvProgEl = null, ktvTimeEl = null, ktvPlayBtn = null, ktvHeadTitle = null;
  const KTV_FOLLOW_KEY = "hermitix_lyrics_follow"; // 与 music-lyrics 跟随滚动偏好同键（复用偏好设置）
  /* —— 媒体域批·歌词 1:N 多版本切换：语言下拉（原文/译文/双语）+ 版本清单状态 —— */
  let ktvVersions = [];         // list 端点 items（主版本在前：lang=NULL 原文优先）
  let ktvLangPref = "original"; // 当前选择：original | bilingual | 版本下标串
  let ktvLangSel = null;        // 头栏语言下拉（null=单版本/旧服务端，无下拉）
  const KTV_LANG_KEY = "hermitix_lyrics_ktv_lang"; // 语言选择偏好（仿 hermitix_lyrics_follow 先例存 localStorage）

  /* —— domain-music 触点：当前曲目 id + 播放行标题（HX.music.musicKtvHooks）—— */
  function ktvHooks() {
    return (HX.music && HX.music.musicKtvHooks) ? HX.music.musicKtvHooks() : { currentId: "", title: "" };
  }
  function ktvFollowOn() { try { return localStorage.getItem(KTV_FOLLOW_KEY) !== "0"; } catch (e) { return true; } }
  function fmtKtvTime(sec) { const s = Math.max(0, Math.floor(Number(sec) || 0)); return Math.floor(s / 60) + ":" + String(s % 60).padStart(2, "0"); }

  /* —— 大字渐变：当前句 2.2em accent 加粗；邻句 1.2em；更远 0.9em，透明度递减（KTV 核心视觉）—— */
  function ktvPaint(idx) {
    for (let i = 0; i < ktvLines.length; i++) {
      const el = ktvLines[i].el;
      const d = idx < 0 ? 99 : Math.abs(i - idx);
      if (d === 0) {
        el.style.fontSize = "2.2em"; el.style.fontWeight = "700"; el.style.opacity = "1";
        el.style.color = "var(--color-accent-soft, #7dd3fc)";
      } else if (d === 1) {
        el.style.fontSize = "1.2em"; el.style.fontWeight = "600"; el.style.opacity = "0.55";
        el.style.color = "var(--color-ink2, #e2e8f0)";
      } else {
        el.style.fontSize = "0.9em"; el.style.fontWeight = "400"; el.style.opacity = "0.3";
        el.style.color = "var(--color-ink3, #c3cedd)";
      }
    }
    /* 当前句居中（跟随滚动偏好与歌词面板同键；无滚动容器时忽略） */
    if (idx >= 0 && ktvFollowOn()) {
      const el = ktvLines[idx] && ktvLines[idx].el;
      if (el && typeof el.scrollIntoView === "function") { try { el.scrollIntoView({ block: "center" }); } catch (e) { /* 忽略 */ } }
    }
  }

  /* —— 底部极简控制同步：播放/暂停钮 + 进度 + 时间（曲目名在顶栏标题，常显）—— */
  function ktvSyncProgress() {
    const pl = $("player");
    if (!pl || !ktvProgEl) return;
    const dur = Number(pl.duration) || 0;
    const cur = Number(pl.currentTime) || 0;
    if (!ktvSeeking) { ktvProgEl.max = String(Math.max(0, dur)); ktvProgEl.value = String(cur); }
    if (ktvTimeEl) ktvTimeEl.textContent = fmtKtvTime(cur) + " / " + fmtKtvTime(dur);
    if (ktvPlayBtn) {
      const paused = !!pl.paused;
      ktvPlayBtn.textContent = paused ? "▶" : "⏸";
      ktvPlayBtn.setAttribute("aria-label", T(paused ? "播放" : "暂停"));
    }
  }

  /* —— 播放同步：#player timeupdate → 当前句。命中条件与 music-lyrics lyricTimeUpdate 同款；
   * 门=仅本曲目播放时同步（播放切走冻结，退出队列连播时不追新曲目——与歌词面板一致）。—— */
  function ktvTimeUpdate() {
    if (!ktvOpen) return;
    ktvSyncProgress();
    if (!ktvLines.length) return;
    const h = ktvHooks();
    if (h.currentId !== ktvTrackId) return;
    const pl = $("player");
    if (!pl) return;
    const nowMs = Math.round((Number(pl.currentTime) || 0) * 1000);
    let idx = -1;
    for (let i = 0; i < ktvLines.length; i++) { if (ktvLines[i].timeMs + ktvOffsetMs <= nowMs) idx = i; }
    if (idx === ktvActiveIdx) return;
    ktvActiveIdx = idx;
    ktvPaint(idx);
  }

  /* —— 大字歌词行渲染（lines[]=服务端 LrcParser 解析产物；此处仅映射 timeMs，无二次解析）—— */
  function renderKtvLyrics(box, lines, offsetMs) {
    box.innerHTML = "";
    ktvLines = []; ktvActiveIdx = -1;
    ktvOffsetMs = Number(offsetMs) || 0;
    (Array.isArray(lines) ? lines : []).forEach(ln => {
      const ms = Number(ln && ln.timeMs) || 0;
      const d = document.createElement("div");
      d.style.cssText = "padding:12px 18px;text-align:center;cursor:pointer;line-height:1.35;border-radius:8px;transition:font-size .25s ease,opacity .25s ease,color .25s ease";
      d.textContent = ln && ln.text != null ? String(ln.text) : "";
      d.title = fmtKtvTime(ms / 1000);
      d.onclick = () => { const pl = $("player"); if (pl) pl.currentTime = Math.max(0, (ms + ktvOffsetMs) / 1000); };
      box.appendChild(d);
      ktvLines.push({ timeMs: ms, el: d });
    });
    ktvPaint(-1);
  }

  /* —— 双语文本渲染（媒体域批）：主行=原文（可点词跳转），副行=译文（同 timeMs 配对，index 对齐；不参与同步/绘制）——
   * 行内 el=wrap（字体梯度作用于主+副整体）；译文缺失/无时间轴由调用方降级为单语。—— */
  function renderKtvBilingual(box, lines, offsetMs, secondLines) {
    box.innerHTML = "";
    ktvLines = []; ktvActiveIdx = -1;
    ktvOffsetMs = Number(offsetMs) || 0;
    const second = Array.isArray(secondLines) ? secondLines : [];
    (Array.isArray(lines) ? lines : []).forEach((ln, i) => {
      const ms = Number(ln && ln.timeMs) || 0;
      const wrap = document.createElement("div");
      wrap.style.cssText = "padding:12px 18px;text-align:center;border-radius:8px;transition:font-size .25s ease,opacity .25s ease,color .25s ease";
      const d = document.createElement("div");
      d.style.cssText = "cursor:pointer;line-height:1.35";
      d.textContent = ln && ln.text != null ? String(ln.text) : "";
      d.title = fmtKtvTime(ms / 1000);
      d.onclick = () => { const pl = $("player"); if (pl) pl.currentTime = Math.max(0, (ms + ktvOffsetMs) / 1000); };
      wrap.appendChild(d);
      const tr = second[i];
      if (tr && tr.text != null && String(tr.text).trim()) {
        const s = document.createElement("div");
        s.style.cssText = "font-size:0.72em;opacity:0.65;margin-top:4px;line-height:1.35;color:var(--color-ink3, #c3cedd)";
        s.textContent = String(tr.text);
        wrap.appendChild(s);
      }
      box.appendChild(wrap);
      ktvLines.push({ timeMs: ms, el: wrap });
    });
    ktvPaint(-1);
  }

  /* —— 兜底三视图（原生对话框 0：全部 overlay 内 EmptyState 式呈现）—— */
  function ktvClearBody() { if (ktvBodyBox) ktvBodyBox.innerHTML = ""; ktvLines = []; ktvActiveIdx = -1; }
  function ktvShowEmpty() {
    ktvClearBody();
    const wrap = document.createElement("div");
    wrap.style.cssText = "min-height:100%;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:16px";
    const m = document.createElement("div");
    m.className = "msg"; m.style.fontSize = "1.4em"; m.textContent = T("暂无歌词");
    wrap.appendChild(m);
    wrap.appendChild(mkGhostSm(T("返回"), closeKtv));
    ktvBodyBox.appendChild(wrap);
  }
  function ktvShowPlain(text) {
    /* plain 歌词（无时间戳）：静态居中呈现，不同步（无 timeMs 可映射） */
    ktvClearBody();
    const wrap = document.createElement("div");
    wrap.style.cssText = "min-height:100%;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:6px";
    String(text).split(/\r?\n/).forEach(s => {
      const d = document.createElement("div");
      d.style.cssText = "font-size:1.3em;text-align:center;padding:6px 18px;color:var(--color-ink2, #e2e8f0)";
      d.textContent = s;
      wrap.appendChild(d);
    });
    ktvBodyBox.appendChild(wrap);
  }
  function ktvShowError(status) {
    ktvClearBody();
    const tid = ktvTrackId;
    failMsg(ktvBodyBox, T("歌词加载失败") + " (HTTP " + status + ")", () => openKtv(tid));
  }

  /* —— 媒体域批·头栏语言下拉：原文/双语/各译文版本；单版本=不建（ktvLangSel=null）；偏好存 localStorage —— */
  function ktvBuildLangSelect(headEl) {
    ktvLangSel = null;
    if (!headEl || ktvVersions.length < 2) return;
    const sel = document.createElement("select");
    sel.className = "btn ghost btn-sm";
    sel.setAttribute("aria-label", T("歌词语言"));
    const addOpt = (value, label) => { const o = document.createElement("option"); o.value = value; o.textContent = label; sel.appendChild(o); };
    addOpt("original", T("原文"));
    addOpt("bilingual", T("双语"));
    ktvVersions.forEach((it, i) => {
      if (i === 0) return; // 首项=主版本（「原文」选项已覆盖）
      const lang = it && it.lang != null && String(it.lang).trim() ? String(it.lang).trim() : "";
      addOpt(String(i), lang || T("译文") + i);
    });
    let saved = "original";
    try { saved = localStorage.getItem(KTV_LANG_KEY) || "original"; } catch (e) { saved = "original"; }
    const valid = Array.prototype.some.call(sel.children || [], o => o.value === saved); // children 口径（render-harness DOM stub 无 options 属性；浏览器 children 同义）
    sel.value = valid ? saved : "original";
    ktvLangPref = sel.value;
    sel.onchange = () => {
      ktvLangPref = sel.value;
      try { localStorage.setItem(KTV_LANG_KEY, ktvLangPref); } catch (e) { /* 忽略 */ }
      ktvApplyVersion();
    };
    ktvLangSel = sel;
    if (typeof headEl.insertBefore === "function") headEl.insertBefore(sel, headEl.firstChild);
    else headEl.appendChild(sel);
  }

  /* —— 按当前语言选择渲染（原文/双语/单版本）；双语=原文+首个译文版本（译文无时间轴降级单语）—— */
  function ktvApplyVersion() {
    if (!ktvOpen) return;
    if (!ktvVersions.length) { ktvShowEmpty(); return; } // 清单为空=无歌词（list 路径）
    const primary = ktvVersions[0] || {};
    if (ktvLangPref === "bilingual" && ktvVersions.length > 1) {
      const second = ktvVersions[1] || {};
      const pLines = Array.isArray(primary.lines) ? primary.lines : [];
      const sLines = Array.isArray(second.lines) ? second.lines : [];
      if (pLines.length && sLines.length) {
        renderKtvBilingual(ktvBodyBox, pLines, primary.offsetMs, sLines);
      } else if (pLines.length) {
        renderKtvLyrics(ktvBodyBox, pLines, primary.offsetMs);
      } else {
        ktvRenderKtvVersionText(primary);
      }
    } else if (/^[0-9]+$/.test(ktvLangPref)) {
      ktvRenderKtvVersionText(ktvVersions[Number(ktvLangPref)] || primary);
    } else {
      ktvRenderKtvVersionText(primary);
    }
    ktvMaybePlay();
    ktvTimeUpdate();
  }
  function ktvRenderKtvVersionText(v) {
    const lines = Array.isArray(v && v.lines) ? v.lines : [];
    if (lines.length) { renderKtvLyrics(ktvBodyBox, lines, v && v.offsetMs); return; }
    if (v && v.lyrics != null && String(v.lyrics).trim()) { ktvShowPlain(v.lyrics); return; }
    ktvShowEmpty();
  }

  /* 非当前曲目=经既有 playTrack 起播（KTV 语义=跟唱；起播走 domain-music 原路径：/audio 代理+队列定位+COM-11 上报+行高亮） */
  function ktvMaybePlay() {
    const h = ktvHooks();
    if (h.currentId === ktvTrackId) return; // 已在播=播放不中断（KTV 模式核心要求）
    if (typeof playTrack === "function") playTrack(ktvTrackId);
  }

  /* —— 入口：全屏沉浸 overlay（z-index 70 > 模态 50/灯箱 60；暗色主题令牌）—— */
  async function openKtv(trackId, title) {
    const h0 = ktvHooks();
    if (!trackId) { trackId = h0.currentId || ""; title = title || h0.title || ""; }
    if (!trackId) { toast(T("请先播放曲目")); return; }
    if (ktvOpen) closeKtv(); // 重入/换曲=重建（同曲目刷新同路径）
    ktvTrackId = String(trackId); ktvTitle = title || h0.title || ""; ktvOffsetMs = 0; ktvSeeking = false;
    ktvVersions = []; ktvLangSel = null; // 媒体域批：重入/换曲=版本清单与下拉重建
    ktvOverlay = document.createElement("div");
    ktvOverlay.id = "ktvOverlay";
    ktvOverlay.style.cssText = "position:fixed;inset:0;z-index:70;background:var(--color-bg, #0b1220);color:var(--color-ink, #ffffff);display:flex;flex-direction:column";
    const head = document.createElement("div");
    head.style.cssText = "display:flex;align-items:center;gap:12px;padding:14px 20px;border-bottom:1px solid var(--color-border, #1e293b)";
    ktvHeadTitle = document.createElement("span");
    ktvHeadTitle.style.cssText = "flex:1;font-size:16px;font-weight:600;overflow:hidden;text-overflow:ellipsis;white-space:nowrap";
    ktvHeadTitle.textContent = ktvTitle || T("KTV 模式");
    const hint = document.createElement("span");
    hint.className = "msg"; hint.textContent = T("按 Esc 退出");
    head.appendChild(ktvHeadTitle);
    head.appendChild(hint);
    head.appendChild(mkGhostSm(T("退出 KTV"), closeKtv));
    ktvOverlay.appendChild(head);
    ktvBodyBox = document.createElement("div");
    ktvBodyBox.id = "ktvBody";
    ktvBodyBox.style.cssText = "flex:1;overflow:auto;padding:16vh 6vw";
    ktvOverlay.appendChild(ktvBodyBox);
    const foot = document.createElement("div");
    foot.style.cssText = "display:flex;align-items:center;gap:12px;padding:12px 20px;border-top:1px solid var(--color-border, #1e293b)";
    ktvPlayBtn = document.createElement("button");
    ktvPlayBtn.type = "button"; ktvPlayBtn.className = "btn ghost btn-sm";
    ktvPlayBtn.onclick = () => {
      const pl = $("player"); if (!pl) return;
      if (pl.paused) { const p = pl.play(); if (p && p.catch) p.catch(() => { /* 自动播放策略拒绝=静默 */ }); }
      else pl.pause();
      ktvSyncProgress();
    };
    ktvProgEl = document.createElement("input");
    ktvProgEl.type = "range"; ktvProgEl.min = "0"; ktvProgEl.max = "0"; ktvProgEl.step = "0.1"; ktvProgEl.value = "0";
    ktvProgEl.style.cssText = "flex:1";
    ktvProgEl.setAttribute("aria-label", T("播放进度"));
    ktvProgEl.addEventListener("input", () => {
      ktvSeeking = true;
      const pl = $("player");
      if (ktvTimeEl) ktvTimeEl.textContent = fmtKtvTime(Number(ktvProgEl.value) || 0) + " / " + fmtKtvTime((pl && Number(pl.duration)) || 0);
    });
    ktvProgEl.addEventListener("change", () => {
      ktvSeeking = false;
      const pl = $("player"); if (pl) pl.currentTime = Number(ktvProgEl.value) || 0;
    });
    ktvTimeEl = document.createElement("span");
    ktvTimeEl.className = "msg"; ktvTimeEl.style.whiteSpace = "nowrap";
    foot.appendChild(ktvPlayBtn);
    foot.appendChild(ktvProgEl);
    foot.appendChild(ktvTimeEl);
    ktvOverlay.appendChild(foot);
    document.body.appendChild(ktvOverlay);
    ktvOpen = true;
    const pl = $("player");
    if (pl) pl.addEventListener("timeupdate", ktvTimeUpdate); // 同一函数引用重复 addEventListener 幂等（浏览器去重）
    ktvTimeUpdate();
    /* —— 歌词加载（媒体域批·1:N 多版本：先取版本清单建语言下拉；list 端点不可用（404=旧服务端/网络失败）回落单数 GET=旧行为）—— */
    const loading = document.createElement("div");
    loading.className = "msg"; loading.style.cssText = "text-align:center;padding-top:20vh";
    loading.textContent = T("加载中…");
    ktvBodyBox.appendChild(loading);
    let listRes = null;
    try { listRes = await api("/api/music/tracks/" + encodeURIComponent(ktvTrackId) + "/lyrics/list"); } catch (e) { listRes = null; }
    if (!ktvOpen) return; // 已退出（Esc/重入）：丢弃在途结果
    const listData = listRes && listRes.resp.ok ? ((listRes.body || {}).data || null) : null;
    if (listData && Array.isArray(listData.items)) {
      ktvVersions = listData.items;
      ktvBuildLangSelect(head);
      ktvApplyVersion();
      return;
    }
    if (listRes && listRes.resp.status !== 404) { ktvShowError(listRes.resp.status); return; }
    let res = null;
    try { res = await api("/api/music/tracks/" + encodeURIComponent(ktvTrackId) + "/lyrics"); } catch (e) { res = null; }
    if (!ktvOpen) return; // 已退出（Esc/重入）：丢弃在途结果
    if (!res) { ktvShowError(0); return; }
    const resp = res.resp, body = res.body || {};
    if (resp.status === 404) { ktvShowEmpty(); return; }
    if (!resp.ok) { ktvShowError(resp.status); return; }
    const data = body.data || {};
    const lyricLines = Array.isArray(data.lines) ? data.lines : [];
    if (lyricLines.length) {
      renderKtvLyrics(ktvBodyBox, lyricLines, data.offsetMs);
      ktvMaybePlay();
      ktvTimeUpdate();
    } else if (data.lyrics != null && String(data.lyrics).trim()) {
      ktvShowPlain(data.lyrics);
      ktvMaybePlay();
    } else {
      ktvShowEmpty();
    }
  }

  /* —— 退出：音频不中断（绝不触碰 #player 播放态；仅底部控制可暂停/定位）—— */
  function closeKtv() {
    if (!ktvOpen) return;
    ktvOpen = false;
    const pl = $("player");
    if (pl) pl.removeEventListener("timeupdate", ktvTimeUpdate);
    if (ktvOverlay && typeof ktvOverlay.remove === "function") ktvOverlay.remove();
    ktvOverlay = null; ktvBodyBox = null; ktvProgEl = null; ktvTimeEl = null; ktvPlayBtn = null; ktvHeadTitle = null;
    ktvLines = []; ktvActiveIdx = -1; ktvTrackId = ""; ktvTitle = ""; ktvSeeking = false;
    ktvVersions = []; ktvLangSel = null; // 媒体域批：退出清版本清单/下拉（语言偏好留存，下次打开恢复）
  }

  /* —— 接线（加载期一次；defer 保证 DOM 就绪）：播放条入口 + Esc 退出 —— */
  (function wireKtv() {
    const kb = $("musicKtvBtn");
    if (kb && !kb.getAttribute("data-ktv-bound")) {
      kb.setAttribute("data-ktv-bound", "1");
      kb.addEventListener("click", () => { const h = ktvHooks(); openKtv(h.currentId, h.title); });
    }
    /* Esc=退出 KTV。stopPropagation=只关最上层（拦截 app.js window 级 closeModal；KTV 关闭时不拦截，基线零回归）。 */
    document.addEventListener("keydown", ev => {
      if (!ktvOpen || ev.key !== "Escape") return;
      if (typeof ev.stopPropagation === "function") ev.stopPropagation();
      closeKtv();
    });
  })();

  /* 自暴露（core.js 同款）：全局名一律 ktv 前缀/openKtv 形态——window.open/close 为原生占用，禁裸名。 */
  HX.musicKtv = Object.assign(HX.musicKtv || {}, {
    openKtv, closeKtv, renderKtvLyrics, renderKtvBilingual, ktvTimeUpdate, ktvSyncProgress, ktvPaint,
  });
  for (const k of Object.keys(HX.musicKtv)) { if (k !== "__live") globalThis[k] = HX.musicKtv[k]; }
})();
