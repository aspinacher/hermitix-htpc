/* ===== js/domain-games.js — 游戏域（库/模板/模拟器/Steam/ROM/设备/同步）
 * 2026-12-16 批1：自 app.js（4693 行）拆分——机械移动 + 指定修复（主册 §3/§6；归属见批1 manifest）。
 * 2026-12-16 批2：markGamesSub→makeSubnav（261轮「可见性与加载分离」铁律保持：加载钩子走 onAction）；原生 prompt/confirm×10→Dialog。
 * 2026-12-16 games-C-live：A10 首启引导（轻量形态，一次性引导卡；分册2 §4.5 无 A10 专项设计→按任务书空态+入口指引口径）。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
 * 2026-12-19 game-redesign 实施批（proposal.md §4）：过滤状态单源（GAME_FILTER）+ 渲染层外置 js/games-tiles.js（海报墙/最近游玩/独立详情屏/集合侧栏/chips）。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});


/* ===== 文档（DC）===== */
/* ===== 游戏域（2026-12-15 功能点复盘批：游戏库/模拟器中心/ROM 托管/联机房间） ===== */
/* 铁律（261轮）：子导航只切可见性，数据加载由动作层负责，杜绝递归。
   批2（分册1 §1）：markGamesSub 收编为 makeSubnav 工厂实例——onShow 留空（只切可见性）；
   原 gsub 动作层加载钩子→onAction（语义不变）。 */
const gamesSub = makeSubnav({
  domain: "games", subnavId: "gamesSubnav",
  panels: [["gamesBrowse", "browse"], ["gamesManage", "manage"]],
  onAction: (key) => { if (key === "manage") loadGameManageAll(); else loadGames(); }
});
/* A11：客户端上报 os+arch（win/mac/linux × x64/arm64），模板按此过滤/标注。 */
function clientOsArch() {
  const ua = navigator.userAgent || "";
  let os = "windows";
  if (/mac/i.test(ua)) os = "macos";
  else if (/linux|x11/i.test(ua)) os = "linux";
  let arch = "x64";
  if (/arm/i.test(ua)) arch = "arm64";
  return { os: os, arch: arch };
}
/* ===== 2026-12-19 game-redesign 实施批：过滤状态单源（chips/侧栏写入 → loadGameLibrary 读取；q/system 仍读 DOM 输入） ===== */
const GAME_FILTER = { status: "", source: "", fav: false, tag: "" };
function getGameFilter() { return GAME_FILTER; }
function setGameFilter(key, value) {
  if (!Object.prototype.hasOwnProperty.call(GAME_FILTER, key)) return;
  GAME_FILTER[key] = value;
  if (HX.gamesTiles && HX.gamesTiles.syncChips) HX.gamesTiles.syncChips(GAME_FILTER);
  loadGameLibrary();
}
function resetGameFilters() {
  GAME_FILTER.status = ""; GAME_FILTER.source = ""; GAME_FILTER.fav = false; GAME_FILTER.tag = "";
  const qi = $("gameLibQuery"); if (qi) qi.value = "";
  const sy = $("gameLibSystem"); if (sy) sy.value = "";
  if (HX.gamesTiles && HX.gamesTiles.syncChips) HX.gamesTiles.syncChips(GAME_FILTER);
  loadGameLibrary();
}
async function loadGames() {
  if (!$("gamesManage").classList.contains("hide")) { await loadGameManageAll(); return; }
  gamesSub.select("browse");
  /* 第283轮（R4 裁决=删）：A10 首启引导卡删除（教学性文案+内部工单号；功能入口全部保留）。 */
  /* 2026-12-19 重设计批：模拟器模板/ROM 下拉收纳进管理页「模拟器」「收录」组（proposal §4.1 管理收纳层）→ 浏览态不再加载。 */
  renderDomainStats("gamesStats", DOMAIN_STATS.games.specs, DOMAIN_STATS.games.extras);
  await loadGameLibrary();
}
async function loadGameManageAll() {
  renderDomainStats("gamesStats", DOMAIN_STATS.games.specs, DOMAIN_STATS.games.extras);
  await Promise.all([loadGameProfiles(), loadGameDevices(), loadRooms(), fillRomGameSelect(), loadGameTemplates()]);
}
/* ---------- 游戏库（B1/B5/B7） ---------- */
// 2026-12-15 契约审查实证：GET /api/games 返回 {items,total,limit,offset} 对象形态（分页带 total），
// 其余列表端点为数组形态——统一用 unwrapList 防御性解包，两种形态都接得住。
function unwrapList(d) { return Array.isArray(d) ? d : (d && Array.isArray(d.items) ? d.items : []); }
let GAME_LIB = [];
const GAME_SYS_SET = new Set();
let GAME_DETAIL_ID = "";
function gameStatusText(s) {
  return ({ unplayed: T("未玩"), playing: T("在玩"), cleared: T("通关"), dropped: T("放弃") })[s] || T("未玩");
}
/* 2026-12-19 game-redesign 实施批（proposal §4.1 屏1）：库首页=筛选 chips+最近游玩横排+海报墙；
 * 渲染层外置 js/games-tiles.js（HX.gamesTiles），本函数只负责取数/过滤状态/渲染编排。
 * 后端参数不变（q/system/status/source/favorite/limit——零后端改动）。 */
async function loadGameLibrary() {
  const wall = $("gameLibWall");
  if (!wall) return;
  const q = (($("gameLibQuery") || {}).value) || "";
  const sys = (($("gameLibSystem") || {}).value) || "";
  const ps = new URLSearchParams();
  if (q) ps.set("q", q);
  if (sys) ps.set("system", sys);
  if (GAME_FILTER.status) ps.set("status", GAME_FILTER.status);
  if (GAME_FILTER.source) ps.set("source", GAME_FILTER.source);
  if (GAME_FILTER.fav) ps.set("favorite", "true");
  ps.set("limit", "200");
  let rows = [];
  try {
    const r = await api("/api/games?" + ps.toString());
    rows = r.resp.ok ? unwrapList(r.body.data) : [];
  } catch (e) { toast(T("游戏库加载失败"), false); } /* 第283轮 R2：网络失败必须可见（原静默 catch 违规） */
  let tags = [];
  try {
    const rt = await api("/api/tags");
    if (rt.resp.ok && Array.isArray(rt.body.data)) tags = rt.body.data;
  } catch (e) { /* 标签侧栏为增量增强：取不到时侧栏仅少「我的标签」组，不误导库状态 */ }
  GAME_LIB = rows;
  rows.forEach(g => { if (g && g.systemName) GAME_SYS_SET.add(g.systemName); });
  const sysSel = $("gameLibSystem");
  if (sysSel) {
    const cur = sysSel.value;
    sysSel.innerHTML = '<option value="">' + T("全部系统") + "</option>";
    Array.from(GAME_SYS_SET).sort().forEach(s => {
      const o = document.createElement("option"); o.value = s; o.textContent = s; sysSel.appendChild(o);
    });
    sysSel.value = GAME_SYS_SET.has(cur) ? cur : "";
  }
  /* 标签集合=客户端过滤（后端 /api/games 无 tag 参数；计数=可见数，口径透明） */
  let shown = rows;
  if (GAME_FILTER.tag) {
    shown = rows.filter(g => g && Array.isArray(g.tags) && g.tags.some(tg => tg && String(tg.id) === String(GAME_FILTER.tag)));
  }
  if (HX.gamesTiles) {
    HX.gamesTiles.renderWall(shown);
    HX.gamesTiles.renderRecentRow(rows);
    HX.gamesTiles.renderSidebar(Array.from(GAME_SYS_SET).sort(), tags);
    HX.gamesTiles.syncChips(GAME_FILTER);
  } else {
    wall.innerHTML = "";
    shown.forEach(g => wall.appendChild(gameCard(g)));
  }
  $("gameLibEmpty").classList.toggle("hide", shown.length > 0);
  if (shown.length === 0 && HX.gamesTiles && HX.gamesTiles.injectEmptyCta) HX.gamesTiles.injectEmptyCta();
  const cnt = $("gameLibCount");
  if (cnt) cnt.textContent = T("共 ") + shown.length + T(" 个游戏");
  if (GAME_DETAIL_ID) {
    const g = rows.find(x => x && x.id === GAME_DETAIL_ID);
    if (g) renderGameDetail(g); else closeGameDetail(true);
  }
}
function gameCard(g) {
  /* 2026-12-19 重设计批：海报卡外置 HX.gamesTiles.gameTile（2:3 海报+SVG glyph 占位+.game-card E2E 契约类）；
   * 回落=最小卡（渲染层缺失时墙不得空——R2）。 */
  if (HX.gamesTiles && HX.gamesTiles.gameTile) return HX.gamesTiles.gameTile(g);
  const d = document.createElement("div");
  d.className = "game-card";
  d.setAttribute("data-act", "game-detail");
  d.setAttribute("data-id", String((g && g.id) || ""));
  const t = document.createElement("div");
  t.className = "game-title";
  t.textContent = (g && g.title) || "-";
  d.appendChild(t);
  return d;
}
function gameDetailMsg(text, ok) {
  const m = $("gameDetailMsg");
  if (!m) return;
  m.textContent = text || "";
  m.style.color = ok === false ? "var(--color-anno, #c33)" : "";
}
async function openGameDetail(id) {
  if (!id) return;
  let g = GAME_LIB.find(x => x && x.id === id);
  if (!g) {
    try {
      const r = await api("/api/games/" + encodeURIComponent(id));
      if (r.resp.ok) g = r.body.data;
    } catch (e) { toast(T("条目加载失败"), false); } /* 第283轮 R2：原静默 catch */
  }
  if (!g) { toast(T("条目不可用"), false); return; }
  GAME_DETAIL_ID = id;
  /* 2026-12-19 重设计批（proposal §4.1 屏2）：独立详情屏替换内联展开——库主区整体隐藏、详情面板显示。 */
  const main = $("gamesLibMain");
  const det = $("gamesDetail");
  if (main) main.classList.add("hide");
  if (det) det.classList.remove("hide");
  renderGameDetail(g);
}
function closeGameDetail(silent) {
  GAME_DETAIL_ID = "";
  const det = $("gamesDetail");
  const main = $("gamesLibMain");
  if (det) det.classList.add("hide");
  if (main) main.classList.remove("hide");
  if (!silent) loadGameLibrary();
}
function renderGameDetail(g) {
  /* 2026-12-19 重设计批：详情屏渲染外置 HX.gamesTiles.renderDetail（hero+灰态意图位+动作面）；
   * 容器显隐由 openGameDetail/closeGameDetail 负责；本函数只管内容+消息位清理（app.js 别名面不变）。 */
  gameDetailMsg("");
  if (HX.gamesTiles && HX.gamesTiles.renderDetail) { HX.gamesTiles.renderDetail(g); return; }
  const box = $("gameDetailBody");
  if (box) {
    box.innerHTML = "";
    const h = document.createElement("h3");
    h.textContent = (g && g.title) || "-";
    box.appendChild(h);
  }
}
async function toggleGameFav(id) {
  const g = GAME_LIB.find(x => x.id === id);
  const method = g && g.favorite ? "DELETE" : "POST";
  const r = await api("/api/games/" + encodeURIComponent(id) + "/favorite", { method: method });
  toast(r.resp.ok ? T("收藏状态已更新") : T("操作失败"), r.resp.ok);
  if (r.resp.ok) { loadGameLibrary(); if (GAME_DETAIL_ID === id) openGameDetail(id); }
}
async function setGameStatus(id, status) {
  const r = await api("/api/games/" + encodeURIComponent(id) + "/status", { method: "POST", body: JSON.stringify({ status: status }) });
  toast(r.resp.ok ? T("状态已更新") : T("状态更新失败"), r.resp.ok);
  if (r.resp.ok) loadGameLibrary();
}
async function recordGamePlay(id) {
  const input = await Dialog.prompt({ title: T("本次游玩时长（分钟）："), value: "30" });
  if (input == null) return;
  const mins = parseFloat(input);
  if (!isFinite(mins) || mins <= 0) { toast(T("时长须为正数")); return; }
  const r = await api("/api/games/" + encodeURIComponent(id) + "/play", { method: "POST", body: JSON.stringify({ seconds: Math.round(mins * 60) }) });
  toast(r.resp.ok ? T("已记录游玩时长") : T("记录失败"), r.resp.ok);
  if (r.resp.ok) loadGameLibrary();
}
async function addGameTag(id) {
  // 动态创建的元素不用 $()（smoke id-refs 机校只认 HTML 静态声明）——querySelector 取
  const inp = document.querySelector("#gameDetailTagInput");
  const name = ((inp && inp.value) || "").trim();
  if (!name) { gameDetailMsg(T("请填写标签名"), false); return; }
  let tagId = "";
  try {
    const list = await api("/api/tags");
    const tags = (list.resp.ok && list.body.data) || [];
    const hit = tags.find(x => x.name === name);
    if (hit) tagId = hit.id;
    else {
      const made = await api("/api/tags", { method: "POST", body: JSON.stringify({ name: name }) });
      if (made.resp.ok) tagId = (made.body.data || {}).id;
    }
  } catch (e) {}
  if (!tagId) { gameDetailMsg(T("标签创建失败"), false); return; }
  const r = await api("/api/games/" + encodeURIComponent(id) + "/tags", { method: "POST", body: JSON.stringify({ tagId: tagId }) });
  gameDetailMsg(r.resp.ok ? T("标签已添加") : T("标签绑定失败"), r.resp.ok);
  if (r.resp.ok) { if (inp) inp.value = ""; loadGameLibrary(); if (GAME_DETAIL_ID === id) openGameDetail(id); }
}
async function delGameTag(id, tagId) {
  const r = await api("/api/games/" + encodeURIComponent(id) + "/tags/" + encodeURIComponent(tagId), { method: "DELETE" });
  if (r.resp.ok) { loadGameLibrary(); if (GAME_DETAIL_ID === id) openGameDetail(id); }
}
async function addGameUi() {
  const title = await Dialog.prompt({ title: T("游戏名称：") });
  if (title == null) return;
  const trimmed = title.trim();
  if (!trimmed) { toast(T("名称不能为空")); return; }
  const system = (await Dialog.prompt({ title: T("所属系统（可空，如 PSP/街机）："), value: "" })) || "";
  const r = await api("/api/games", { method: "POST", body: JSON.stringify({ title: trimmed, systemName: system.trim() }) });
  toast(r.resp.ok ? T("游戏已添加：") + trimmed : T("添加失败"), r.resp.ok);
  if (r.resp.ok) { loadGameLibrary(); fillRomGameSelect(); }
}
async function delGameUi(id) {
  if (!(await Dialog.confirm({ message: T("确认删除此条目？（软删，可恢复）"), danger: true }))) return;
  const r = await api("/api/games/" + encodeURIComponent(id), { method: "DELETE" });
  toast(r.resp.ok ? T("条目已删除") : T("删除失败"), r.resp.ok);
  if (r.resp.ok) { closeGameDetail(true); loadGameLibrary(); fillRomGameSelect(); }
}
/* ---------- 模拟器中心（A1/A8/A11） ---------- */
let GAME_TPLS = [];
async function loadGameTemplates() {
  const box = $("gameTplGroups");
  if (!box) return;
  const { os, arch } = clientOsArch();
  const plat = $("gameTplPlatform");
  if (plat) plat.textContent = T("本机平台：") + os + "/" + arch;
  let rows = [];
  try {
    const r = await api("/api/emulators/templates");
    rows = r.resp.ok ? (r.body.data || []) : [];
  } catch (e) { toast(T("加载失败"), false); } /* 第283轮·R2：网络失败补反馈（原空 catch=点了没反应） */
  GAME_TPLS = rows;
  const mineOnly = $("gameTplMineOnly") && $("gameTplMineOnly").checked;
  const groups = new Map();
  rows.forEach(tp => {
    if (mineOnly && (tp.releaseCount == null || tp.releaseCount <= 0)) return;
    const key = tp.systemName || T("其他");
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(tp);
  });
  box.innerHTML = "";
  Array.from(groups.keys()).sort().forEach(sys => {
    const list = groups.get(sys);
    const h = document.createElement("div");
    h.className = "game-tpl-sys";
    h.textContent = sys + "（" + list.length + "）";
    box.appendChild(h);
    list.forEach(tp => {
      const row = document.createElement("div");
      row.className = "game-tpl-row";
      const rel = tp.releaseCount;
      let badge = "";
      if (rel === 0) badge = '<span class="badge bad" title="' + T("无对应平台版本，需手动登记模拟器") + '">' + T("无对应平台版本") + "</span>";
      else if (rel > 0) badge = '<span class="badge ok">' + T("安装包 ") + rel + "</span>";
      row.innerHTML = "<b>" + esc(tp.name || "-") + "</b> " +
        '<span class="msg">' + esc((tp.os || "-") + "/" + (tp.arch || "-")) + "</span> " + badge +
        '<span class="msg">' + esc(tp.romExtensions || "-") + "</span>";
      const btn = document.createElement("button");
      btn.className = "btn ghost btn-sm";
      btn.textContent = T("启用");
      btn.setAttribute("data-act", "game-tpl-enable");
      btn.setAttribute("data-id", tp.id || "");
      row.appendChild(btn);
      box.appendChild(row);
    });
  });
  $("gameTplEmpty").classList.toggle("hide", box.children.length > 0);
  const pick = $("gameTplPick");
  if (pick) {
    const cur = pick.value;
    pick.innerHTML = '<option value="">' + T("从模板一键启用…") + "</option>";
    rows.forEach(tp => {
      const o = document.createElement("option");
      o.value = tp.id || "";
      o.textContent = (tp.name || "-") + " · " + (tp.systemName || "-") + " · " + (tp.os || "-") + "/" + (tp.arch || "-");
      pick.appendChild(o);
    });
    pick.value = rows.some(tp => tp.id === cur) ? cur : "";
  }
}
/* ---------- 我的模拟器（A2/A3/A4） ---------- */
async function loadGameProfiles() {
  const tb = $("gameProfTable");
  if (!tb) return;
  const tbody = tb.querySelector("tbody");
  tbody.innerHTML = "";
  let rows = [];
  try {
    const r = await api("/api/emulator-profiles");
    rows = r.resp.ok ? (r.body.data || []) : [];
  } catch (e) { toast(T("加载失败"), false); } /* 第283轮·R2：网络失败补反馈 */
  rows.forEach(p => {
    const tr = document.createElement("tr");
    const mk = (txt, title) => { const td = document.createElement("td"); td.textContent = txt; if (title) td.title = title; tr.appendChild(td); };
    mk(p.name || "-");
    mk(p.systemName || "-");
    mk((p.os || "-") + "/" + (p.arch || "-"));
    mk(p.executablePath || T("未设置"), p.argsTemplate || "");
    const tdOp = document.createElement("td");
    tdOp.appendChild(mkGhostSm(T("改路径"), () => editGameProfilePath(p.id)));
    tdOp.appendChild(mkGhostSm(T("试运行"), () => dryRunGameProfile(p.id)));
    tdOp.appendChild(mkGhostSm(T("删除"), () => delGameProfile(p.id)));
    tr.appendChild(tdOp);
    tbody.appendChild(tr);
  });
  const emp = $("gameProfEmpty");
  if (emp) emp.classList.toggle("hide", rows.length > 0);
}
function gameProfMsg(text, ok) {
  const m = $("gameProfMsg");
  if (!m) return;
  m.textContent = text || "";
  m.style.color = ok === false ? "var(--color-anno, #c33)" : "";
}
async function enableTplToProfile(templateId) {
  if (!templateId) { gameProfMsg(T("请先选择模板"), false); return; }
  const r = await api("/api/emulator-profiles/from-template", { method: "POST", body: JSON.stringify({ templateId: templateId }) });
  gameProfMsg(r.resp.ok ? T("已从模板启用：补齐可执行路径后即可试运行") : T("启用失败"), r.resp.ok);
  if (r.resp.ok) loadGameProfiles();
}
async function registerGameProfile() {
  const name = (($("gameProfName") || {}).value || "").trim();
  const system = (($("gameProfSystem") || {}).value || "").trim();
  const path = (($("gameProfPath") || {}).value || "").trim();
  if (!name || !system || !path) { gameProfMsg(T("名称/系统/可执行路径均必填"), false); return; }
  const { os, arch } = clientOsArch();
  const r = await api("/api/emulator-profiles", { method: "POST", body: JSON.stringify({ name: name, systemName: system, os: os, arch: arch, executablePath: path }) });
  gameProfMsg(r.resp.ok ? T("模拟器已登记") : T("登记失败"), r.resp.ok);
  if (r.resp.ok) {
    $("gameProfName").value = ""; $("gameProfSystem").value = ""; $("gameProfPath").value = "";
    loadGameProfiles();
  }
}
async function editGameProfilePath(id) {
  const cur = await Dialog.prompt({ title: T("可执行路径："), value: "" });
  if (cur == null) return;
  const r = await api("/api/emulator-profiles/" + encodeURIComponent(id), { method: "PUT", body: JSON.stringify({ executablePath: cur.trim() }) });
  toast(r.resp.ok ? T("路径已更新") : T("更新失败"), r.resp.ok);
  if (r.resp.ok) loadGameProfiles();
}
async function dryRunGameProfile(id) {
  const rom = await Dialog.prompt({ title: T("ROM 路径（仅渲染命令行，不执行）："), value: "rom.bin" });
  if (rom == null) return;
  const r = await api("/api/emulator-profiles/" + encodeURIComponent(id) + "/dry-run", { method: "POST", body: JSON.stringify({ romPath: rom }) });
  if (r.resp.ok) {
    const d = r.body.data || {};
    gameProfMsg(T("试运行命令行：") + (d.command || "-"), true);
    toast(T("已生成命令行（未执行）"));
  } else gameProfMsg(T("试运行失败：") + ((r.body && r.body.message) || r.resp.status), false);
}
async function delGameProfile(id) {
  if (!(await Dialog.confirm({ message: T("确认删除该模拟器登记？"), danger: true }))) return;
  const r = await api("/api/emulator-profiles/" + encodeURIComponent(id), { method: "DELETE" });
  toast(r.resp.ok ? T("已删除") : T("删除失败"), r.resp.ok);
  if (r.resp.ok) loadGameProfiles();
}
/* ---------- Steam 导入（B2/B3） ---------- */
function steamMsg(text, ok) {
  const m = $("steamMsg");
  if (!m) return;
  m.textContent = text || "";
  m.style.color = ok === false ? "var(--color-anno, #c33)" : "";
}
async function steamImportOne() {
  const inp = $("steamInput");
  const v = ((inp && inp.value) || "").trim();
  if (!v) { steamMsg(T("请填写 appid 或商店链接"), false); return; }
  steamMsg(T("正在导入…"));
  const body = /^\d+$/.test(v) ? { appid: v } : { url: v };
  const r = await api("/api/games/import-steam", { method: "POST", body: JSON.stringify(body) });
  if (r.resp.ok) {
    const d = r.body.data || {};
    const g = d.game || d; // 服务形态 {imported, game:{...}}；防御性兼容裸 game
    steamMsg(T("已导入：") + (g.title || v) + (d.imported === false || g.imported === false ? T("（条目已存在）") : ""), true);
    if (inp) inp.value = "";
    loadGameLibrary(); fillRomGameSelect();
  } else steamMsg(T("导入失败：") + ((r.body && r.body.message) || r.resp.status), false);
}
async function steamImportBatch() {
  const ta = $("steamBatch");
  const raw = ((ta && ta.value) || "").trim();
  if (!raw) { steamMsg(T("请填写批量 appid"), false); return; }
  const appids = raw.split(/[\s,]+/).map(s => s.replace(/\D+/g, "")).filter(Boolean);
  if (!appids.length) { steamMsg(T("未解析到 appid"), false); return; }
  steamMsg(T("批量导入中（") + appids.length + T(" 个）…"));
  const r = await api("/api/games/import-steam/batch", { method: "POST", body: JSON.stringify({ appids: appids }) });
  if (r.resp.ok) {
    const d = r.body.data || {};
    steamMsg(T("批量完成：成功 ") + (d.imported != null ? d.imported : "?") + T("，失败 ") + (d.failed != null ? d.failed : "?"), true);
    if (ta) ta.value = "";
    loadGameLibrary(); fillRomGameSelect();
  } else steamMsg(T("批量导入失败：") + ((r.body && r.body.message) || r.resp.status), false);
}
/* ---------- ROM 托管（B10/B11/B12） ---------- */
function romMsg(text, ok) {
  const m = $("romMsg");
  if (!m) return;
  m.textContent = text || "";
  m.style.color = ok === false ? "var(--color-anno, #c33)" : "";
}
async function fillRomGameSelect() {
  const sel = $("romGameSel");
  if (!sel) return;
  let rows = [];
  try {
    const r = await api("/api/games?limit=500");
    rows = r.resp.ok ? unwrapList(r.body.data) : [];
  } catch (e) { toast(T("加载失败"), false); } /* 第283轮·R2：网络失败补反馈 */
  const cur = sel.value;
  sel.innerHTML = '<option value="">' + T("选择游戏…") + "</option>";
  rows.forEach(g => {
    const o = document.createElement("option");
    o.value = g.id || "";
    o.textContent = (g.title || "-") + (g.hasRom ? " · " + T("已有ROM") : "");
    sel.appendChild(o);
  });
  if (rows.some(g => g.id === cur)) sel.value = cur;
}
async function sha256HexBuf(buf) {
  if (!window.crypto || !window.crypto.subtle) return null;
  try {
    const hash = await window.crypto.subtle.digest("SHA-256", buf);
    return Array.from(new Uint8Array(hash)).map(b => b.toString(16).padStart(2, "0")).join("");
  } catch (e) { return null; }
}
async function uploadRom() {
  const id = (($("romGameSel") || {}).value) || "";
  const fileEl = $("romFile");
  const file = fileEl && fileEl.files && fileEl.files[0];
  if (!id) { romMsg(T("请先选择游戏"), false); return; }
  if (!file) { romMsg(T("请选择 ROM 文件"), false); return; }
  romMsg(T("上传中…"));
  let url = "/api/games/" + encodeURIComponent(id) + "/rom";
  try {
    const buf = await file.arrayBuffer();
    const hex = await sha256HexBuf(buf);
    if (hex) url += "?sha256=" + hex;
  } catch (e) { /* 无 crypto.subtle 时服务端自行计算 */ }
  try {
    const r = await api(url, { method: "POST", headers: { "Content-Type": "application/octet-stream" }, body: file });
    if (r.resp.ok) {
      const d = r.body.data || {};
      romMsg(T("上传成功：sha256=") + String(d.sha256 || "-").slice(0, 16) + "… " + (d.size ? (d.size / 1048576).toFixed(2) + " MB" : ""), true);
      if (fileEl) fileEl.value = "";
      fillRomGameSelect(); loadGameLibrary();
    } else romMsg(T("上传失败：") + ((r.body && r.body.message) || r.resp.status), false);
  } catch (e) { romMsg(T("上传异常：") + (e.message || e), false); }
}
async function romDownloadFor(id) {
  const r = await api("/api/games/" + encodeURIComponent(id) + "/rom");
  if (!r.resp.ok) { romMsg(T("该条目暂无 ROM"), false); return; }
  const d = r.body.data || {};
  romMsg(T("直链已生成（") + (d.expiresIn || "?") + T(" 秒内有效）"), true);
  const info = $("romInfo");
  if (info) {
    info.innerHTML = "";
    const a = document.createElement("a");
    a.href = d.url || "#"; a.target = "_blank"; a.rel = "noopener";
    a.textContent = T("下载 ROM（sha256 ") + String(d.sha256 || "-").slice(0, 16) + "…）";
    info.appendChild(a);
  }
  /* 262轮铁律：直链必须真 fetch 验证，不能只给 URL */
  try {
    const probe = await fetch(d.url, { method: "GET" });
    romMsg(T("直链真 fetch 验证：HTTP ") + probe.status, probe.ok);
  } catch (e) { romMsg(T("直链验证失败（跨域或不可达）：") + (e.message || e), false); }
}
async function romDownloadUi() {
  const id = (($("romGameSel") || {}).value) || "";
  if (!id) { romMsg(T("请先选择游戏"), false); return; }
  await romDownloadFor(id);
}
async function romVerifyFor(id) {
  const r = await api("/api/games/" + encodeURIComponent(id) + "/rom/verify");
  if (!r.resp.ok) { romMsg(T("校验失败：") + r.resp.status, false); return; }
  const d = r.body.data || {};
  romMsg(T("服务端 sha256=") + (d.sha256 || "-") + T("，size=") + (d.size != null ? d.size : "-") + T("，exists=") + (d.exists ? "yes" : "no"), d.exists !== false);
}
async function romVerifyUi() {
  const id = (($("romGameSel") || {}).value) || "";
  if (!id) { romMsg(T("请先选择游戏"), false); return; }
  await romVerifyFor(id);
}
async function romDeleteFor(id) {
  if (!(await Dialog.confirm({ message: T("确认移除该 ROM？（服务端对象一并删除）"), danger: true }))) return;
  const r = await api("/api/games/" + encodeURIComponent(id) + "/rom", { method: "DELETE" });
  romMsg(r.resp.ok ? T("ROM 已移除") : T("移除失败"), r.resp.ok);
  if (r.resp.ok) { fillRomGameSelect(); loadGameLibrary(); }
}
async function romDeleteUi() {
  const id = (($("romGameSel") || {}).value) || "";
  if (!id) { romMsg(T("请先选择游戏"), false); return; }
  await romDeleteFor(id);
}
/* ---------- 设备（A7/A9） ---------- */
async function loadGameDevices() {
  const tb = $("gameDevTable");
  if (!tb) return;
  const tbody = tb.querySelector("tbody");
  tbody.innerHTML = "";
  let rows = [];
  try {
    const r = await api("/api/devices");
    rows = r.resp.ok ? (r.body.data || []) : [];
  } catch (e) { toast(T("加载失败"), false); } /* 第283轮·R2：网络失败补反馈 */
  rows.forEach(d => {
    const tr = document.createElement("tr");
    const mk = (txt, title) => { const td = document.createElement("td"); td.textContent = txt; if (title) td.title = title; tr.appendChild(td); };
    mk(d.name || d.id || "-");
    mk((d.os || "-") + "/" + (d.arch || "-"));
    const cores = d.cachedCores || [];
    mk(cores.length ? cores.map(c => (c && c.templateId) || c).join(", ") : T("无"), T("客户端上报的已缓存核心"));
    mk(relTime(d.lastSeenAt));
    const tdOp = document.createElement("td");
    tdOp.appendChild(mkGhostSm(T("移除"), () => revokeGameDevice(d.id, d.name)));
    tr.appendChild(tdOp);
    tbody.appendChild(tr);
  });
  const emp = $("gameDevEmpty");
  if (emp) emp.classList.toggle("hide", rows.length > 0);
}
async function registerMyDevice() {
  const { os, arch } = clientOsArch();
  const name = await Dialog.prompt({ title: T("设备名称："), value: T("网页设备") + "-" + os });
  if (name == null) return;
  const r = await api("/api/devices/register", { method: "POST", body: JSON.stringify({ name: (name || "").trim() || ("web-" + os), os: os, arch: arch }) });
  toast(r.resp.ok ? T("本机已注册为设备") : T("注册失败"), r.resp.ok);
  if (r.resp.ok) loadGameDevices();
}
async function revokeGameDevice(id, name) {
  if (!(await Dialog.confirm({ message: T("确认移除设备「") + (name || id) + T("」？"), danger: true }))) return;
  const r = await api("/api/devices/" + encodeURIComponent(id), { method: "DELETE" });
  toast(r.resp.ok ? T("设备已移除") : T("移除失败 (HTTP ") + r.resp.status + ")", r.resp.ok);
  if (r.resp.ok) loadGameDevices();
}
/* 同步（既有，保留） */
async function gameSyncPull() {
  const r = await api("/api/sync/pull");
  const msg = $("gameSyncMsg");
  if (!r.resp.ok) { if (msg) msg.textContent = T("拉取失败 (HTTP ") + r.resp.status + ")"; return; }
  const ent = (r.body.data && r.body.data.entities) || {};
  const rows = Object.keys(ent).filter(k => k !== "changes").map(k => ({ name: k, n: (ent[k] || []).length }));
  rows.push({ name: "changes", n: (ent.changes || []).length });
  const tb = $("gameSyncTable");
  if (tb) {
    const tbody = tb.querySelector("tbody");
    tbody.innerHTML = "";
    rows.forEach(r2 => {
      const tr = document.createElement("tr");
      tr.innerHTML = "<td>" + esc(r2.name) + "</td><td>" + r2.n + "</td>";
      tbody.appendChild(tr);
    });
  }
  $("gameSyncEmpty").classList.toggle("hide", rows.length > 0);
  if (msg) msg.textContent = T("已拉取最新变更");
  toast(T("同步数据已拉取"));
}
async function gameSyncPush() {
  const r = await api("/api/sync/push", { method: "POST", body: JSON.stringify({ changes: [] }) });
  const msg = $("gameSyncMsg");
  if (msg) msg.textContent = r.resp.ok ? T("已推送（本次无变更）") : T("推送失败 (HTTP ") + r.resp.status + ")";
  toast(r.resp.ok ? T("已推送") : T("推送失败"), r.resp.ok);
}

  /* 第283轮（R4 裁决=删）：A10 首启引导卡整体删除（教学性文案+内部工单号；GAMES_ONBOARD_KEY 随之退役）。 */

  HX.games = Object.assign(HX.games || {}, {
    gamesSub, clientOsArch, loadGames, loadGameManageAll,
    unwrapList, gameStatusText, loadGameLibrary, gameCard, getGameFilter, setGameFilter, resetGameFilters,
    gameDetailMsg, openGameDetail, closeGameDetail, renderGameDetail,
    toggleGameFav, setGameStatus, recordGamePlay, addGameTag,
    delGameTag, addGameUi, delGameUi, loadGameTemplates,
    loadGameProfiles, gameProfMsg, enableTplToProfile, registerGameProfile,
    editGameProfilePath, dryRunGameProfile, delGameProfile, steamMsg,
    steamImportOne, steamImportBatch, romMsg, fillRomGameSelect,
    sha256HexBuf, uploadRom, romDownloadFor, romDownloadUi,
    romVerifyFor, romVerifyUi, romDeleteFor, romDeleteUi,
    loadGameDevices, registerMyDevice, revokeGameDevice, gameSyncPull,
    gameSyncPush,
  });
})();
