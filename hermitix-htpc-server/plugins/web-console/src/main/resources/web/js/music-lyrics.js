/* ===== js/music-lyrics.js — 歌词面板 1:N 多版本切换（媒体域批·歌词切换，2026-12-17） =====
 * 新文件批纪律同 music-ktv.js：domain-music.js 793/800 行余量不足，歌词多版本 UI 一律落本文件；
 * domain-music.js 仅一处 2 行触点（openLyrics 开头委托 HX.musicLyrics.openLyricsMulti，未加载=回退旧面板）。
 * 接线四处先例：ConsoleResources.ASSETS 白名单 + index.html script 表 + render-harness fns/probes + i18n 键。
 *
 * 后端契约（plugins/music live，媒体域批 V8 升级 1:N）：
 *   GET  /api/music/tracks/{id}/lyrics/list        → data.items[]（主版本在前：lang=NULL 原文优先）；
 *   GET  /api/music/tracks/{id}/lyrics?lang=       → 单版本（缺省=主版本；空串 lang=原文行）；
 *   PUT  /api/music/tracks/{id}/lyrics             → body.lang 键定位版本（""=原文行）；offsetMs 曲目级共享；
 *   DELETE /api/music/tracks/{id}/lyrics?lang=     → 仅删该版本（缺省 lang 键=删全部，旧语义）；
 *   POST /api/music/tracks/{id}/lyrics/upload?lang= → 上传至该版本（缺省=主版本行）。
 * 响应=宿主信封（data 在 body.data）；lines[{timeMs,text}] 服务端 LrcParser 解析（本文件无二次解析）。
 * 复用（勿重造）：当前曲目 id=HX.music.musicKtvHooks（domain-music 触点）；跟随滚动偏好同键 hermitix_lyrics_follow；
 *   KTV 入口=HX.musicKtv.openKtv；版本选择偏好存 localStorage hermitix_lyrics_version（仿 follow 先例）。
 * 同步纪律：仅本曲目播放时高亮/跟随（mlSyncId!==musicCurrentId 即冻结，与旧面板/KTV 同款）。
 * 双语呈现=KTV 模式职责（music-ktv.js 语言下拉 原文/译文/双语）；本面板为单版本查看+编辑面。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  const LYRICS_VERSION_PREF_KEY = "hermitix_lyrics_version"; // 面板版本选择偏好（仿 hermitix_lyrics_follow 先例）
  const LYRICS_FOLLOW_KEY = "hermitix_lyrics_follow";         // 跟随滚动偏好（domain-music/music-ktv 同键复用）

  let mlSyncId = "";   // 面板归属曲目 id（空=面板未开；timeupdate 同步门）
  let mlLines = [];    // [{timeMs, el}]（服务端 lines[] 解析产物；此处仅映射，无二次解析）
  let mlOffsetMs = 0;  // 校准偏移（曲目级共享；正值=歌词延后显示，行命中 timeMs+offset<=now）
  let mlActiveIdx = -1;

  function mlHooks() {
    return (HX.music && HX.music.musicKtvHooks) ? HX.music.musicKtvHooks() : { currentId: "", title: "" };
  }
  function mlFollowOn() { try { return localStorage.getItem(LYRICS_FOLLOW_KEY) !== "0"; } catch (e) { return true; } }
  function mlVersionPrefGet() { try { return localStorage.getItem(LYRICS_VERSION_PREF_KEY) || ""; } catch (e) { return ""; } }
  function mlVersionPrefSet(v) { try { localStorage.setItem(LYRICS_VERSION_PREF_KEY, String(v == null ? "" : v)); } catch (e) { /* 忽略 */ } }

  /* —— 版本语义：lang=NULL=原文行；API 定位键 lang=""（空串）；有 lang 即该语言版本 —— */
  function versionLangKey(item) {
    return item && item.lang != null && String(item.lang).trim() ? String(item.lang).trim() : "";
  }
  function versionLabel(item) {
    const lang = versionLangKey(item);
    return lang || T("原文");
  }

  /* —— 播放同步（与 domain-music lyricTimeUpdate 同款命中条件 + 仅本曲目门；函数引用恒定=addEventListener 幂等）—— */
  function mlTimeUpdate() {
    if (!mlSyncId || !mlLines.length || mlSyncId !== mlHooks().currentId) return;
    const pl = $("player");
    if (!pl) return;
    const nowMs = Math.round((Number(pl.currentTime) || 0) * 1000);
    let idx = -1;
    for (let i = 0; i < mlLines.length; i++) { if (mlLines[i].timeMs + mlOffsetMs <= nowMs) idx = i; }
    if (idx === mlActiveIdx) return;
    const prev = mlActiveIdx >= 0 ? mlLines[mlActiveIdx] : null;
    if (prev && prev.el) { prev.el.style.fontWeight = ""; prev.el.style.color = ""; }
    mlActiveIdx = idx;
    if (idx < 0) return;
    const el = mlLines[idx].el;
    el.style.fontWeight = "700"; el.style.color = "var(--color-ink1, #16181d)";
    if (mlFollowOn() && typeof el.scrollIntoView === "function") {
      try { el.scrollIntoView({ block: "center" }); } catch (e) { /* 无滚动容器时忽略 */ }
    }
  }

  /* —— 行渲染（可测纯函数：lines→行 DOM；点行 seek 与旧面板同款 ms+offsetMs 口径）—— */
  function renderLyricLinesBox(box, lines, offsetMs) {
    box.innerHTML = "";
    mlLines = []; mlActiveIdx = -1;
    mlOffsetMs = Number(offsetMs) || 0;
    const wrap = document.createElement("div");
    wrap.style.cssText = "max-height:46vh;overflow:auto;border:1px solid var(--color-line, #ddd);border-radius:6px;padding:8px 10px";
    (Array.isArray(lines) ? lines : []).forEach(ln => {
      const ms = Number(ln && ln.timeMs) || 0;
      const d = document.createElement("div");
      d.style.cssText = "padding:3px 4px;border-radius:4px;cursor:pointer";
      d.textContent = ln && ln.text != null ? String(ln.text) : "";
      d.title = Math.floor(ms / 60000) + ":" + String(Math.floor((ms % 60000) / 1000)).padStart(2, "0");
      d.onclick = () => { const pl = $("player"); if (pl) pl.currentTime = Math.max(0, (ms + mlOffsetMs) / 1000); };
      wrap.appendChild(d);
      mlLines.push({ timeMs: ms, el: d });
    });
    box.appendChild(wrap);
    return wrap;
  }

  /* —— 版本下拉（可测纯函数；onSelect(value) 回调；value=""=原文行，其余=lang 键）—— */
  function buildLyricVersionSelect(items, currentValue, onSelect) {
    const sel = document.createElement("select");
    sel.setAttribute("aria-label", T("歌词版本"));
    const list = Array.isArray(items) ? items : [];
    list.forEach((item, i) => {
      const o = document.createElement("option");
      o.value = String(i);
      const lang = versionLangKey(item);
      o.textContent = versionLabel(item) + (item && item.format ? " · " + item.format : "") + (item && item.source ? " · " + item.source : "");
      o.title = T("歌词版本") + "：" + (lang || T("原文")) + (item && item.updatedAt ? " · " + String(item.updatedAt).slice(0, 10) : "");
      sel.appendChild(o);
    });
    // 恢复偏好（失效回落首项=主版本）
    let pick = 0;
    if (currentValue != null && currentValue !== "") {
      const hit = list.findIndex(it => versionLangKey(it) === String(currentValue));
      if (hit >= 0) pick = hit;
    }
    sel.value = String(pick);
    sel.onchange = () => { if (typeof onSelect === "function") onSelect(sel.value); };
    return sel;
  }

  /* —— 校准偏移行（曲目级：PUT 无 lang 键 → 服务端全版本同步 offset_ms）—— */
  function buildLyricOffsetRowMulti(trackId) {
    const row = document.createElement("div");
    row.className = "form-row"; row.style.cssText = "margin-top:6px;gap:8px;align-items:center";
    const lab = document.createElement("span");
    lab.className = "msg"; lab.textContent = T("校准偏移");
    lab.title = T("正值=歌词延后显示；曲目级校准（全部语言版本共享）");
    const rng = document.createElement("input");
    rng.type = "range"; rng.min = "-3600000"; rng.max = "3600000"; rng.step = "100";
    rng.value = String(mlOffsetMs); rng.style.flex = "1";
    const num = document.createElement("input");
    num.type = "number"; num.min = "-3600000"; num.max = "3600000"; num.step = "10";
    num.value = String(mlOffsetMs); num.style.width = "110px";
    num.setAttribute("aria-label", T("校准偏移") + " ms");
    const val = document.createElement("span");
    val.className = "msg"; val.textContent = mlOffsetMs + " ms";
    const apply = async (v) => {
      const n = Math.max(-3600000, Math.min(3600000, Math.round(Number(v) || 0)));
      const { resp, body } = await api("/api/music/tracks/" + encodeURIComponent(trackId) + "/lyrics",
        { method: "PUT", body: JSON.stringify({ offsetMs: n }) });
      if (!resp.ok) { toast(T("操作失败 (HTTP ") + resp.status + ")", false); return; }
      const d = (body && body.data) || {};
      mlOffsetMs = d.offsetMs != null ? Number(d.offsetMs) || 0 : n;
      rng.value = String(mlOffsetMs); num.value = String(mlOffsetMs); val.textContent = mlOffsetMs + " ms";
      mlActiveIdx = -1; mlTimeUpdate();
    };
    rng.onchange = () => apply(rng.value);
    num.onchange = () => apply(num.value);
    row.appendChild(lab); row.appendChild(rng); row.appendChild(num); row.appendChild(val);
    return row;
  }

  /* —— 面板主体（版本下拉 + 内容 + 跟随 + 偏移 + 动作区）—— */
  function renderMultiPanel(box, trackId, title, items, pickIndex) {
    box.innerHTML = "";
    const list = Array.isArray(items) ? items : [];
    const idx = Math.max(0, Math.min(pickIndex || 0, list.length - 1));
    const v = list[idx] || null;
    mlSyncId = trackId;
    if (list.length > 1) {
      const row = document.createElement("div");
      row.className = "form-row"; row.style.cssText = "margin-bottom:6px;gap:8px;align-items:center";
      const lab = document.createElement("span");
      lab.className = "msg"; lab.textContent = T("歌词版本");
      row.appendChild(lab);
      row.appendChild(buildLyricVersionSelect(list, v ? versionLangKey(v) : "", (val) => {
        mlVersionPrefSet(list[Number(val)] ? versionLangKey(list[Number(val)]) : "");
        renderMultiPanel(box, trackId, title, list, Number(val));
      }));
      box.appendChild(row);
    }
    if (!v) {
      EmptyState.show(box, { text: T("暂无歌词") });
      appendMultiActions(box, trackId, title, null);
      return;
    }
    const isLrc = (v.format || "lrc") === "lrc";
    const lines = isLrc && Array.isArray(v.lines) ? v.lines : [];
    if (lines.length) {
      renderLyricLinesBox(box, lines, v.offsetMs);
      const fr = document.createElement("label");
      fr.className = "msg"; fr.style.cssText = "display:flex;gap:6px;align-items:center;margin-top:6px";
      const cb = document.createElement("input");
      cb.type = "checkbox"; cb.checked = mlFollowOn();
      cb.onchange = () => { try { localStorage.setItem(LYRICS_FOLLOW_KEY, cb.checked ? "1" : "0"); } catch (e) { /* 忽略 */ } };
      fr.appendChild(cb); fr.appendChild(document.createTextNode(T("跟随滚动")));
      box.appendChild(fr);
      box.appendChild(buildLyricOffsetRowMulti(trackId));
      const pl = $("player");
      if (pl) pl.addEventListener("timeupdate", mlTimeUpdate); // 函数引用恒定幂等；关闭经 mlSyncId 门冻结
    } else {
      const pre = document.createElement("pre");
      pre.style.cssText = "white-space:pre-wrap;max-height:46vh;overflow:auto;margin:0";
      pre.textContent = v.lyrics != null ? String(v.lyrics) : "";
      box.appendChild(pre);
    }
    appendMultiActions(box, trackId, title, v);
  }

  /* —— 动作区：粘贴（改本版本）/ 上传（传本版本）/ 删除该版本 / 新建语言版本 / KTV —— */
  function appendMultiActions(box, trackId, title, v) {
    const row = document.createElement("div");
    row.className = "form-row"; row.style.cssText = "margin-top:8px;gap:6px";
    row.appendChild(mkGhostSm(T("粘贴歌词"), () => openLyricsEditMulti(trackId, title, v)));
    row.appendChild(mkGhostSm(T("上传歌词"), () => pickLyricsFileMulti(trackId, v)));
    row.appendChild(mkGhostSm(T("删除该版本"), () => deleteLyricVersionMulti(trackId, title, v)));
    row.appendChild(mkGhostSm(T("新建语言版本"), () => openLyricsNewVersion(trackId, title)));
    row.appendChild(mkGhostSm(T("KTV 模式"), () => {
      if (HX.musicKtv) HX.musicKtv.openKtv(trackId, title);
      else toast(T("歌词加载失败"), false); // music-ktv.js 未加载（理论不可达，白名单有测试守卫）=错误提示，不静默
    }));
    box.appendChild(row);
  }

  async function openLyricsEditMulti(trackId, title, v) {
    const body = document.createElement("div");
    const ta = document.createElement("textarea");
    ta.rows = 12; ta.style.width = "100%";
    ta.value = v && v.lyrics != null ? String(v.lyrics) : "";
    ta.setAttribute("aria-label", T("歌词"));
    body.appendChild(ta);
    const langNote = document.createElement("div");
    langNote.className = "msg"; langNote.style.marginTop = "6px";
    langNote.textContent = T("保存到版本：") + (v ? versionLabel(v) : T("原文")) + T("（偏移为曲目级共享）");
    body.appendChild(langNote);
    Modal.open({ title: T("粘贴歌词"), bodyEl: body, actions: [
      { label: T("保存"), onClick: async () => {
        const payload = { content: ta.value, lang: versionLangKey(v) };
        if (v && v.format === "plain") payload.format = "plain";
        const { resp, body: b2 } = await api("/api/music/tracks/" + encodeURIComponent(trackId) + "/lyrics",
          { method: "PUT", body: JSON.stringify(payload) });
        if (resp.ok) { toast(T("歌词已保存")); openLyricsMulti(trackId, title); }
        else { const em = (b2 && b2.message) || ""; toast((em ? em + " " : "") + T("操作失败 (HTTP ") + resp.status + ")", false); }
      } },
      { label: T("取消"), kind: "ghost", onClick: () => Modal.close() } ] });
  }

  async function openLyricsNewVersion(trackId, title) {
    const body = document.createElement("div");
    const langRow = document.createElement("div");
    langRow.className = "form-row"; langRow.style.cssText = "gap:8px;align-items:center;margin-bottom:6px";
    const langLab = document.createElement("span");
    langLab.className = "msg"; langLab.textContent = T("语言（BCP-47，如 en/ja/zh-TW）");
    const langInput = document.createElement("input");
    langInput.style.width = "200px";
    langInput.setAttribute("aria-label", T("语言（BCP-47，如 en/ja/zh-TW）"));
    langRow.appendChild(langLab); langRow.appendChild(langInput);
    body.appendChild(langRow);
    const ta = document.createElement("textarea");
    ta.rows = 12; ta.style.width = "100%";
    ta.setAttribute("aria-label", T("歌词"));
    body.appendChild(ta);
    Modal.open({ title: T("新建语言版本"), bodyEl: body, actions: [
      { label: T("保存"), onClick: async () => {
        const lang = langInput.value.trim();
        if (!lang) { toast(T("语言必填（新版本需与原文区分）"), false); return; }
        if (lang.length > 16) { toast(T("lang 长度不得超过 16"), false); return; }
        const { resp, body: b2 } = await api("/api/music/tracks/" + encodeURIComponent(trackId) + "/lyrics",
          { method: "PUT", body: JSON.stringify({ content: ta.value, lang }) });
        if (resp.ok) { toast(T("歌词已保存")); mlVersionPrefSet(lang); openLyricsMulti(trackId, title); }
        else { const em = (b2 && b2.message) || ""; toast((em ? em + " " : "") + T("操作失败 (HTTP ") + resp.status + ")", false); }
      } },
      { label: T("取消"), kind: "ghost", onClick: () => Modal.close() } ] });
  }

  function pickLyricsFileMulti(trackId, v) {
    const input = document.createElement("input");
    input.type = "file"; input.accept = ".lrc,.txt"; input.style.display = "none";
    document.body.appendChild(input);
    input.onchange = async () => {
      const f = input.files && input.files[0];
      if (f) {
        try {
          const bytes = new Uint8Array(await f.arrayBuffer());
          const langKey = versionLangKey(v);
          const resp = await fetch("/api/music/tracks/" + encodeURIComponent(trackId) + "/lyrics/upload?filename="
            + encodeURIComponent(f.name) + "&lang=" + encodeURIComponent(langKey),
            { method: "POST", headers: { "Content-Type": "application/octet-stream", "Authorization": "Bearer " + token }, body: bytes });
          if (resp.ok) { toast(T("歌词已保存")); openLyricsMulti(trackId, null); }
          else toast(T("操作失败 (HTTP ") + resp.status + ")", false);
        } catch (e) { toast(T("操作失败"), false); }
      }
      input.remove();
    };
    input.click();
  }

  async function deleteLyricVersionMulti(trackId, title, v) {
    if (!v) return;
    if (!(await Dialog.confirm({ message: T("确认删除该语言版本歌词？") + versionLabel(v) + "？", danger: true }))) return;
    const { resp } = await api("/api/music/tracks/" + encodeURIComponent(trackId) + "/lyrics?lang="
      + encodeURIComponent(versionLangKey(v)), { method: "DELETE" });
    toast(resp.ok ? T("歌词已删除") : T("操作失败 (HTTP ") + resp.status + ")", resp.ok);
    if (resp.ok) openLyricsMulti(trackId, title);
  }

  /* —— 入口（domain-music openLyrics 委托于此；list 端点失败回落单数 GET=旧面板行为）—— */
  async function openLyricsMulti(trackId, title) {
    if (!trackId) return; // 无曲目 id=不可达入口守卫（harness 无参调用安全空转）
    const box = document.createElement("div");
    Modal.open({ title: T("歌词") + (title ? " · " + title : ""), bodyEl: box,
      onClose: () => { mlSyncId = ""; mlLines = []; mlActiveIdx = -1; } });
    const loading = document.createElement("div");
    loading.className = "msg"; loading.textContent = T("加载中…");
    box.appendChild(loading);
    let items = null;
    try {
      const { resp, body } = await api("/api/music/tracks/" + encodeURIComponent(trackId) + "/lyrics/list");
      if (resp.ok) {
        const d = (body && body.data) || {};
        items = Array.isArray(d.items) ? d.items : [];
      }
    } catch (e) { items = null; }
    if (!items) { // list 端点不可用（旧服务端）→ 回落单数 GET（无版本下拉=单版本面板）
      await openLyricsSingleFallback(trackId, title, box);
      return;
    }
    const pick = items.findIndex(it => versionLangKey(it) === mlVersionPrefGet());
    renderMultiPanel(box, trackId, title, items, pick >= 0 ? pick : 0);
  }

  async function openLyricsSingleFallback(trackId, title, box) {
    const { resp, body } = await api("/api/music/tracks/" + encodeURIComponent(trackId) + "/lyrics");
    if (resp.status === 404) {
      box.innerHTML = "";
      EmptyState.show(box, { text: T("暂无歌词") });
      appendMultiActions(box, trackId, title, null);
      return;
    }
    if (!resp.ok) {
      box.innerHTML = "";
      failMsg(box, T("歌词加载失败") + " (HTTP " + resp.status + ")", () => openLyricsMulti(trackId, title));
      return;
    }
    renderMultiPanel(box, trackId, title, [(body && body.data) || {}], 0);
  }

  /* 自暴露（music-ktv.js 同款）：全局名一律带前缀——window.open/close 为原生占用，禁裸名。 */
  HX.musicLyrics = Object.assign(HX.musicLyrics || {}, {
    openLyricsMulti, renderMultiPanel, renderLyricLinesBox, buildLyricVersionSelect, versionLabel, versionLangKey,
    mlTimeUpdate, openLyricsEditMulti, openLyricsNewVersion, deleteLyricVersionMulti,
  });
  for (const k of Object.keys(HX.musicLyrics)) { if (k !== "__live") globalThis[k] = HX.musicLyrics[k]; }
})();
