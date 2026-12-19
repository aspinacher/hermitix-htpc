/* ===== js/games-tiles.js — 游戏域重设计实施批（2026-12-19，proposal.md §4）：渲染层外置 =====
 * 形态样板=js/music-tiles.js（domain-games.js 701/800 余量不足→新文件批先例；ConsoleResources ASSETS 白名单同批扩容）。
 * 职责（proposal F2/F3/F4/F5/F6 渲染面）：2:3 海报墙（HX.viewMode.tile 类名契约 + .game-card E2E 契约）、
 * 最近游玩横排、独立详情屏（hero+灰态「游玩」意图位）、集合侧栏、筛选 chips 接线。
 * 图标语言（303轮）：无封面占位=SVG 域字形（sprite #hx-ic-games）+标题首字母，禁 🎮emoji、禁假图。
 * 302轮平铺语言：hx-tile/hx-tile-cover/hx-tile-cover-ph/hx-tile-badge 类名契约不变（tile-flat E2E 依赖面）；
 * 海报比例 2:3 由 .game-wall .hx-tile-cover 作用域覆写（决策点④推荐默认），视频/音乐等域 16:9 口径零影响。
 * 游玩 CTA=F6 意图位：客户端 agent 未批准（设计文档待确认项2）→ 灰态 aria-disabled，点击=toast 可见提示，禁假启动。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM）；渲染函数由 HX.games.* 调用，事件直连（shell.js ACTIONS 冻结）。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  /* ---------- 共享小件 ---------- */
  function svgIco(symId, extraCls) {
    const NS = "http://www.w3.org/2000/svg";
    let svg, use;
    if (typeof document.createElementNS === "function") {
      svg = document.createElementNS(NS, "svg");
      use = document.createElementNS(NS, "use");
    } else {
      svg = document.createElement("svg"); /* harness 桩无 createElementNS → 同构降级，仅渲染路径覆盖 */
      use = document.createElement("use");
    }
    svg.setAttribute("class", "hx-ico " + (extraCls || ""));
    svg.setAttribute("aria-hidden", "true");
    use.setAttribute("href", "#" + symId);
    svg.appendChild(use);
    return svg;
  }
  function gameSourceLabel(src) {
    return ({ manual: T("手动"), steam: "Steam", rom: T("ROM"), admin: T("公共目录") })[src || "manual"] || src || "-";
  }
  function fmtPlayTime(sec) {
    const m = Math.max(1, Math.round(Number(sec || 0) / 60));
    if (m < 60) return m + " " + T("分钟");
    const h = Math.floor(m / 60);
    return h + " " + T("小时") + " " + (m % 60) + " " + T("分钟");
  }
  function statusOf(g) { return (g && g.state && g.state.status) || "unplayed"; }
  /* 状态角标：仅非默认态渲染（未玩=默认不渲染，减噪；数据缺失=空，禁假数据） */
  function statusBadge(g) {
    const st = statusOf(g);
    if (st === "unplayed") return null;
    const txt = (HX.games && HX.games.gameStatusText) ? HX.games.gameStatusText(st) : st;
    if (!txt) return null;
    const b = document.createElement("span");
    b.className = "hx-tile-badge game-badge game-badge-" + st;
    b.textContent = txt;
    return b;
  }

  /* ---------- 封面块（302轮类名契约 + 303轮 SVG glyph+首字母占位；封面=直链 img，失败留占位不静默） ---------- */
  function gameCover(g) {
    const box = document.createElement("div");
    box.className = "hx-tile-cover";
    box.setAttribute("data-kind", "game");
    const ph = document.createElement("div");
    ph.className = "hx-tile-cover-ph game-ph";
    ph.appendChild(svgIco("hx-ic-games", "game-glyph-ico"));
    const ini = document.createElement("span");
    ini.className = "game-ph-initial";
    const t = String((g && g.title) || "").trim();
    ini.textContent = t ? t.charAt(0).toUpperCase() : "";
    ph.appendChild(ini);
    box.appendChild(ph);
    if (g && g.coverUrl) {
      const im = document.createElement("img");
      im.src = g.coverUrl; im.loading = "lazy"; im.alt = String((g && g.title) || "");
      im.onerror = () => { im.remove(); }; /* 取流失败留占位（占位=可见状态，非静默失败） */
      box.appendChild(im);
    }
    const badge = statusBadge(g);
    if (badge) box.appendChild(badge);
    if (g && g.favorite) {
      const fav = document.createElement("span");
      fav.className = "game-fav-mark";
      fav.setAttribute("aria-hidden", "true");
      fav.textContent = "★";
      box.appendChild(fav);
    }
    return box;
  }

  /* ---------- 海报墙卡片（HX.viewMode.tile 复用 + .game-card E2E 契约类 + TV/键盘可达） ---------- */
  function gameTile(g) {
    const st = statusOf(g);
    const stText = (HX.games && HX.games.gameStatusText) ? HX.games.gameStatusText(st) : "";
    const meta = [String((g && g.systemName) || T("未分类")), stText, (g && g.hasRom) ? T("ROM") : ""].filter(Boolean).join(" · ");
    const card = HX.viewMode.tile({
      cover: gameCover(g),
      title: (g && g.title) || "-",
      meta: [meta],
      ops: []
    });
    card.classList.add("game-card");
    card.setAttribute("data-act", "game-detail");
    card.setAttribute("data-id", String((g && g.id) || ""));
    card.setAttribute("tabindex", "0");
    card.setAttribute("role", "button");
    card.title = String((g && g.title) || "");
    card.addEventListener("keydown", ev => {
      if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); card.click(); }
    });
    return card;
  }
  function renderWall(items) {
    const wall = $("gameLibWall");
    if (!wall) return;
    wall.innerHTML = "";
    (Array.isArray(items) ? items : []).forEach(g => wall.appendChild(gameTile(g)));
  }

  /* ---------- 最近游玩横排（F5：lastPlayedAt 降序取 12；无数据整行隐藏——S2 反面教训，不做空推荐位） ---------- */
  function renderRecentRow(items) {
    const wrap = $("gameRecentWrap"), row = $("gameRecentRow");
    if (!wrap || !row) return;
    const list = (Array.isArray(items) ? items : [])
      .filter(g => g && g.state && g.state.lastPlayedAt)
      .sort((a, b) => String(b.state.lastPlayedAt).localeCompare(String(a.state.lastPlayedAt)))
      .slice(0, 12);
    wrap.classList.toggle("hide", list.length === 0);
    row.innerHTML = "";
    list.forEach(g => {
      const tile = document.createElement("div");
      tile.className = "games-recent-tile";
      tile.setAttribute("data-act", "game-detail");
      tile.setAttribute("data-id", String(g.id || ""));
      tile.setAttribute("tabindex", "0");
      tile.setAttribute("role", "button");
      tile.title = String(g.title || "");
      tile.appendChild(gameCover(g));
      const nm = document.createElement("div");
      nm.className = "games-recent-name";
      nm.textContent = String(g.title || "-");
      tile.appendChild(nm);
      const tm = document.createElement("div");
      tm.className = "games-recent-time";
      tm.textContent = relTime(g.state.lastPlayedAt);
      tile.appendChild(tm);
      tile.addEventListener("keydown", ev => {
        if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); tile.click(); }
      });
      row.appendChild(tile);
    });
  }

  /* ---------- 集合侧栏（F3：全部/收藏/按状态/按系统/我的标签；标签=客户端过滤，后端 /api/games 无 tag 参数） ---------- */
  function renderSidebar(systems, tags) {
    const box = $("gamesSideList");
    if (!box) return;
    const G = HX.games || {};
    const f = (typeof G.getGameFilter === "function") ? (G.getGameFilter() || {}) : {};
    const setF = (k, v) => { if (typeof G.setGameFilter === "function") G.setGameFilter(k, v); };
    box.innerHTML = "";
    const head = (txt) => {
      const d = document.createElement("div");
      d.className = "games-side-head";
      d.textContent = txt;
      return d;
    };
    const item = (label, active, onClick) => {
      const b = document.createElement("button");
      b.type = "button";
      b.className = "games-side-item" + (active ? " active" : "");
      b.textContent = label;
      b.onclick = onClick;
      return b;
    };
    const isAll = !f.fav && !f.status && !f.system && !f.tag;
    box.appendChild(item(T("全部游戏"), isAll, () => { if (typeof G.resetGameFilters === "function") G.resetGameFilters(); }));
    box.appendChild(item(T("我的收藏"), !!f.fav, () => setF("fav", !f.fav)));
    box.appendChild(head(T("按状态")));
    [["unplayed", T("未玩")], ["playing", T("在玩")], ["cleared", T("通关")], ["dropped", T("放弃")]].forEach(pair => {
      box.appendChild(item(pair[1], f.status === pair[0], () => setF("status", f.status === pair[0] ? "" : pair[0])));
    });
    box.appendChild(head(T("按系统")));
    (Array.isArray(systems) ? systems : []).forEach(s => {
      box.appendChild(item(String(s), f.system === s, () => setF("system", f.system === s ? "" : String(s))));
    });
    const tagList = (Array.isArray(tags) ? tags : []).filter(tg => tg && tg.id);
    if (tagList.length) {
      box.appendChild(head(T("我的标签")));
      tagList.forEach(tg => {
        const tid = String(tg.id);
        box.appendChild(item(String(tg.name || "-"), f.tag === tid, () => setF("tag", f.tag === tid ? "" : tid)));
      });
    }
  }

  /* ---------- 筛选 chips 状态同步（active 由过滤状态单源驱动；harness querySelectorAll=[] 安全空转） ---------- */
  function syncChips(f) {
    f = f || {};
    document.querySelectorAll("#gamesStatusChips button").forEach(b => {
      b.classList.toggle("active", String(b.getAttribute("data-gfv") || "") === String(f.status || ""));
    });
    document.querySelectorAll("#gamesSourceChips button").forEach(b => {
      b.classList.toggle("active", String(b.getAttribute("data-gfv") || "") === String(f.source || ""));
    });
    const fav = $("gameLibFavChip");
    if (fav) {
      fav.classList.toggle("active", !!f.fav);
      fav.setAttribute("aria-pressed", f.fav ? "true" : "false");
    }
  }

  /* ---------- 空态 CTA（proposal §4.2.3：两个真实动作入口；幂等——shell.js 自动挂载的静态空态文本不动） ---------- */
  function injectEmptyCta() {
    const box = $("gameLibEmpty");
    if (!box || box.getAttribute("data-gempty-cta")) return;
    box.setAttribute("data-gempty-cta", "1");
    const wrap = document.createElement("div");
    wrap.className = "games-empty-cta";
    const b1 = mkGhostSm(T("添加游戏"), () => { if (HX.games && HX.games.addGameUi) HX.games.addGameUi(); });
    const b2 = mkGhostSm(T("从 Steam 导入"), () => {
      if (typeof SUBNAV !== "undefined" && SUBNAV.games) SUBNAV.games.select("manage");
      if (HX.games && HX.games.loadGameManageAll) HX.games.loadGameManageAll();
    });
    wrap.appendChild(b1); wrap.appendChild(b2);
    box.appendChild(wrap);
  }

  /* ---------- 独立详情屏（F4 hero + F6 灰态意图位 + 既有动作面：收藏/状态/时长/标签/ROM/删除） ---------- */
  function renderDetail(g) {
    g = g || {};
    const G = HX.games || {};
    const heroBg = $("gameHeroBg"), titleEl = $("gameHeroTitle"), metaEl = $("gameHeroMeta"), badgesEl = $("gameHeroBadges");
    const playBtn = $("gamePlayBtn"), body = $("gameDetailBody");
    if (!titleEl || !body) return;
    const st = statusOf(g);
    const stText = (typeof G.gameStatusText === "function") ? G.gameStatusText(st) : st;
    if (heroBg) {
      heroBg.innerHTML = "";
      heroBg.classList.toggle("no-cover", !g.coverUrl);
      if (g.coverUrl) {
        const im = document.createElement("img");
        im.src = g.coverUrl; im.alt = "";
        im.onerror = () => { im.remove(); };
        heroBg.appendChild(im);
      } else {
        heroBg.appendChild(svgIco("hx-ic-games", "games-hero-glyph"));
      }
    }
    titleEl.textContent = String(g.title || "-");
    if (badgesEl) {
      badgesEl.innerHTML = "";
      [gameSourceLabel(g.source), String(g.systemName || "")].filter(Boolean).forEach(txt => {
        const b = document.createElement("span");
        b.className = "badge";
        b.textContent = txt;
        badgesEl.appendChild(b);
      });
      if (g.hasRom) {
        const b = document.createElement("span");
        b.className = "badge ok";
        b.textContent = T("ROM 已托管");
        badgesEl.appendChild(b);
      }
    }
    if (metaEl) {
      const parts = [];
      if (g.releaseDate) parts.push(String(g.releaseDate));
      if (g.rating != null) parts.push(T("评分 ") + g.rating);
      if (g.state && g.state.playSeconds) parts.push(T("累计 ") + fmtPlayTime(g.state.playSeconds));
      parts.push(stText);
      metaEl.textContent = parts.filter(Boolean).join(" · ");
    }
    /* F6 意图位：agent 未批准 → 灰态 aria-disabled；点击=toast 可见提示（R2 禁静默），不造假启动。 */
    if (playBtn) {
      const hint = T("启动功能待客户端就绪");
      playBtn.title = hint;
      playBtn.onclick = () => { toast(hint); };
    }
    body.innerHTML = "";
    if (g.summary) {
      const sm = document.createElement("div");
      sm.className = "games-detail-summary";
      sm.style.whiteSpace = "pre-wrap";
      sm.textContent = String(g.summary);
      body.appendChild(sm);
    }
    const romRow = document.createElement("div");
    romRow.className = "games-detail-rom";
    romRow.textContent = g.hasRom
      ? (T("已托管 ") + (g.romSize ? (g.romSize / 1048576).toFixed(1) + " MB · " : "") + String(g.romFormat || "-"))
      : T("未上传 ROM 文件");
    body.appendChild(romRow);
    const romOps = document.createElement("div");
    romOps.className = "games-detail-ops";
    romOps.appendChild(mkGhostSm(T("下载 ROM"), () => { if (G.romDownloadFor) G.romDownloadFor(g.id); }));
    romOps.appendChild(mkGhostSm(T("校验"), () => { if (G.romVerifyFor) G.romVerifyFor(g.id); }));
    if (g.hasRom) romOps.appendChild(mkGhostSm(T("移除"), () => { if (G.romDeleteFor) G.romDeleteFor(g.id); }));
    body.appendChild(romOps);
    /* 主动作行：状态 / 收藏 / 记录时长（既有 API 面零改动） */
    const actRow = document.createElement("div");
    actRow.className = "games-detail-ops";
    const stSel = document.createElement("select");
    stSel.setAttribute("aria-label", T("游玩状态"));
    [["unplayed", T("未玩")], ["playing", T("在玩")], ["cleared", T("通关")], ["dropped", T("放弃")]].forEach(pair => {
      const o = document.createElement("option"); o.value = pair[0]; o.textContent = pair[1]; stSel.appendChild(o);
    });
    stSel.value = st;
    stSel.onchange = () => { if (G.setGameStatus) G.setGameStatus(g.id, stSel.value); };
    actRow.appendChild(stSel);
    const favBtn = mkGhostSm(g.favorite ? T("取消收藏") : T("收藏"), () => { if (G.toggleGameFav) G.toggleGameFav(g.id); });
    actRow.appendChild(favBtn);
    actRow.appendChild(mkGhostSm(T("记录时长"), () => { if (G.recordGamePlay) G.recordGamePlay(g.id); }));
    body.appendChild(actRow);
    /* 标签行（既有 tags API；点击 chip=移除） */
    const tagRow = document.createElement("div");
    tagRow.className = "games-detail-ops";
    (Array.isArray(g.tags) ? g.tags : []).forEach(tg => {
      const chip = document.createElement("span");
      chip.className = "badge";
      chip.style.cursor = "pointer";
      chip.title = T("点击移除标签");
      chip.textContent = String((tg && tg.name) || "-") + " ✕";
      chip.onclick = () => { if (G.delGameTag) G.delGameTag(g.id, tg.id); };
      tagRow.appendChild(chip);
    });
    const tagIn = document.createElement("input");
    tagIn.type = "text";
    tagIn.id = "gameDetailTagInput";
    tagIn.placeholder = T("新标签名…");
    tagIn.style.maxWidth = "120px";
    const tagAdd = mkGhostSm(T("加标签"), () => { if (G.addGameTag) G.addGameTag(g.id); });
    tagRow.appendChild(tagIn); tagRow.appendChild(tagAdd);
    body.appendChild(tagRow);
    /* 删除（公共目录条目=只读提示；其余=二次确认软删） */
    const delBtn = document.createElement("button");
    delBtn.className = "btn ghost btn-sm";
    if (g.global) {
      delBtn.textContent = T("公共目录条目（仅管理员可删除）");
      delBtn.disabled = true;
    } else {
      delBtn.textContent = T("删除此条目");
      delBtn.onclick = () => { if (G.delGameUi) G.delGameUi(g.id); };
    }
    body.appendChild(delBtn);
  }

  /* ---------- 静态接线（defer 加载期一次；harness querySelectorAll=[] 安全空转） ---------- */
  (function wireStatic() {
    const bindChip = (b) => {
      if (!b || b.getAttribute("data-gtiles-bound")) return;
      b.setAttribute("data-gtiles-bound", "1");
      b.addEventListener("click", () => {
        const G = HX.games;
        if (!G || typeof G.getGameFilter !== "function" || typeof G.setGameFilter !== "function") return;
        const f = G.getGameFilter() || {};
        const key = b.getAttribute("data-gf") || "";
        const val = b.getAttribute("data-gfv") || "";
        if (key === "fav") { G.setGameFilter("fav", !f.fav); return; }
        G.setGameFilter(key, String(f[key] || "") === val ? "" : val);
      });
    };
    document.querySelectorAll("#gamesStatusChips button, #gamesSourceChips button").forEach(bindChip);
    bindChip($("gameLibFavChip"));
    const q = $("gameLibQuery"); /* 检索 Enter=加载（既有 data-act=game-lib-reload 路径不变，仅补 Enter 习惯——music-tiles 同款） */
    if (q && !q.getAttribute("data-gtiles-enter")) {
      q.setAttribute("data-gtiles-enter", "1");
      q.addEventListener("keydown", ev => {
        if (ev.key !== "Enter") return;
        if (HX.games && typeof HX.games.loadGameLibrary === "function") HX.games.loadGameLibrary();
      });
    }
  })();

  HX.gamesTiles = {
    svgIco, gameSourceLabel, fmtPlayTime, gameCover, gameTile, renderWall,
    renderRecentRow, renderSidebar, syncChips, injectEmptyCta, renderDetail
  };
})();
