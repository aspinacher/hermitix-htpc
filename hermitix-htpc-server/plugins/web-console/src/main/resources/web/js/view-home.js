/* ===== js/view-home.js — 首页视图（域磁贴/健康/插件表）
 * 2026-12-16 批1：自 app.js（4693 行）拆分——机械移动 + 指定修复（主册 §3/§6；归属见批1 manifest）。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  /* Lucide 线性图标渲染：sprite 消费（symbol=index.html <body> 顶部 #hx-ic-<iconId>；path 数据 lucide-static@1.94.0，ISC）。iconId 缺失返回空串（优雅降级不出破图）。 */
  function hxIconSvg(iconId, size, extraStyle) {
    if (!iconId) return "";
    return '<svg class="hx-ico" width="' + size + '" height="' + size + '" aria-hidden="true"' + (extraStyle ? ' style="' + extraStyle + '"' : '') + '><use href="#hx-ic-' + iconId + '"/></svg>';
  }
/* 第303轮·盘点 D8-4 根因修复：renderDomainTiles 重入代际守卫——refresh 双调用（init-route+hashchange 叠加，loadLearn 双调用同型）时
   两渲染交错 append（B 清掉 A 前 5 块、A 补回慢速游戏/学习 2 块=9 块，home spec tiles===7 超时·lead 实测 3/3 复现）。300 轮 playGen 同款：新渲染启动即作废旧渲染。 */
let homeTileGen = 0;
async function renderDomainTiles() {
  const box = $("domainTiles");
  if (!box) return;
  const gen = ++homeTileGen;
  box.innerHTML = "";
  await healthMetrics();
  if (gen !== homeTileGen) return;
  /* 2026-12-16 批1（主册 §6.4）：磁贴 specs 由 DOMAINS 注册表派生（原 7 卡字面量在此；新增域不再改本函数）。
     live/count 仅 games/learn 有；其余走 check/metricKey 的 /health 指标，与原行为一致。 */
  const specs = DOMAINS.map(d => ({
    view: d.id, name: T(d.label), iconId: d.iconId, desc: T(d.desc),
    check: d.statsKey, key: d.metricKey, live: !!d.liveCount, count: d.liveCount
  }));
  for (const sp of specs) {
    let num = metricValue(sp.check, sp.key);
    // 第261轮：live 磁贴取数改为按卡配置（原来写死 learn/decks，
    // 第 7 张「游戏」卡会因此显示卡组数）。每张卡自带 count，失败回退 health 指标。
    if (num == null && sp.live && sp.count) {
      try { num = await sp.count(); } catch (e) { num = null; }
    }
    const t = document.createElement("button");
    t.type = "button";
    t.className = "tile";
    t.setAttribute("data-act", "nav");
    t.setAttribute("data-view", sp.view);
    // 第249轮·二轮调整：卡片改「头部行（图标+名称 … 计数）+ 说明行」，
    // 计数作为视觉锚点放右上，避免原来「大数字压在上面」的失衡感。
    const head = document.createElement("div"); head.className = "t-head";
    const i0 = document.createElement("span"); i0.className = "t-ico"; i0.innerHTML = hxIconSvg(sp.iconId, 22);
    const n2 = document.createElement("span"); n2.className = "t-name"; n2.textContent = sp.name;
    const n1 = document.createElement("span"); n1.className = "t-num"; n1.textContent = num == null ? "-" : String(num);
    head.appendChild(i0); head.appendChild(n2); head.appendChild(n1);
    const n3 = document.createElement("div"); n3.className = "t-hint"; n3.textContent = sp.desc;
    t.appendChild(head); t.appendChild(n3);
    if (gen !== homeTileGen) return; /* 代际守卫：旧渲染中途作废（双调用竞态） */
    box.appendChild(t);
  }
}
async function refresh() {
  renderDomainTiles();
  /* com-shell 收尾批（COM-04/COM-11）：全局搜索扇出 + 续播卡（新模块 js/view-home-search.js / js/view-home-continue.js；
   * typeof 守卫=模块缺失不影响首页基线行为；fire-and-forget 与 renderDomainTiles 同口径）。 */
  if (typeof mountGlobalSearch === "function") mountGlobalSearch();
  if (typeof runGlobalSearch === "function") runGlobalSearch();
  if (typeof renderHomeContinue === "function") renderHomeContinue();
  try {
    const { body } = await api("/health");
    if (body.code !== "ok") { failMsg($("healthBox"), "健康数据加载失败", refresh); return; }
    const d = body.data || {};
    const up = d.status === "UP";
    const now = new Date();
    const stamp = T("更新于 ") + String(now.getHours()).padStart(2, "0") + ":" +
      String(now.getMinutes()).padStart(2, "0") + ":" + String(now.getSeconds()).padStart(2, "0");
    $("healthBox").innerHTML = T("整体 <span class='pill big ") + (up ? "ok" : "down") + "'>" + esc(d.status) +
      "</span> &nbsp; " + T("health.readiness") + " <span class='pill " + (d.readiness === "UP" ? "ok" : "down") + "'>" + esc(d.readiness) +
      "</span> &nbsp; <span style='color:var(--color-ink3);font-size:12px'>" + stamp + "</span>";
    const pill = $("svcStatus");
    pill.textContent = up ? T("服务正常") : T("服务异常");
    pill.className = "pill " + (up ? "ok" : "down");
    // 第254轮·终评判定：首页状态条的「检测中」是 HTML 里的静态文案，JS 从不更新 → 永久停留。
    // 这里与 svcStatus 同源刷新，并补时间戳（homeStamp 本来就空着）。
    const hp = $("homePill");
    if (hp) {
      hp.textContent = up ? T("服务正常") : T("服务异常");
      hp.className = "pill " + (up ? "ok" : "down");
      hp.removeAttribute("data-i18n");
    }
    const hs = $("homeStamp");
    if (hs) hs.textContent = stamp;
    const tbody = $("pluginTable").querySelector("tbody");
    tbody.innerHTML = "";
    (d.plugins || []).forEach(p => {
      const tr = document.createElement("tr");
      tr.innerHTML = "<td>" + esc(p.id) + "</td><td>" + esc(p.version) + "</td><td class='" +
        (p.state === "STARTED" ? "ok" : "down") + "'>" + esc(p.state) + "</td>";
      tbody.appendChild(tr);
    });
    // 第256轮：插件表底计数（双滚动条下给明确总数）
    const pc = $("pluginCount");
    if (pc) pc.textContent = T("共 ") + (d.plugins || []).length + T(" 个插件（表内可滚动）");

    const chips = $("metricChips");
    chips.innerHTML = "";
    METRIC_CHIPS.forEach(c => {
      const m = d.checks && d.checks[c.check] && d.checks[c.check].metrics || {};
      if (typeof m[c.key] === "number") {
        const el = document.createElement("div");
        el.className = "chip";
        el.title = c.label + "：" + (c.key === "mediaItems" ? "媒体条目总数" : c.key) + "（/health 探针 metrics）";
        el.innerHTML = "<b>" + m[c.key] + "</b>" + c.label;
        chips.appendChild(el);
      }
    });
  } catch (e) {
    failMsg($("healthBox"), "健康数据加载失败", refresh);
    $("svcStatus").textContent = T("离线");
    $("svcStatus").className = "pill down";
  }
}

  HX.home = Object.assign(HX.home || {}, {
    renderDomainTiles, refresh,
  });
})();
