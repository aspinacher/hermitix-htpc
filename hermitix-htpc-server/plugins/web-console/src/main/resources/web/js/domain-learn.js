/* ===== js/domain-learn.js — 学习域（复习队列/卡组管理）
 * 2026-12-16 批1：自 app.js（4693 行）拆分——机械移动 + 指定修复（主册 §3/§6；归属见批1 manifest）。
 * 2026-12-16 批2：markLearnSub→makeSubnav；原生 confirm×1→Dialog.confirm。
 * 2026-12-16 learn-share 批（fe-batches）：LRN-16 卡组导入导出（导出含 423 解锁链/导入文件选择）+ LRN-17 共享卡组（第三子导航/共享列表/只读详情/共享管理面板）。
 * 2026-12-16 G6 B5（LMS 课程前端批）：第四子导航「课程」接线——LEARN_SUB_CFG.onShow lms 分支 + LEARN_SUB_CFG 导出
 * （view-lms.js 动态面板注册与懒加载据此挂接；本文件其余行为冻结零回归）。
 * 写范围约束：index.html/shell.js/app.js 禁改——新增 UI（子导航按钮/共享面板/导入入口/行内导出·共享按钮）全部动态 DOM 生成并直连事件；
 * 既有卡组列表/复习/统计/删除口令链行为冻结（B1-B6 live 验证态零回归）。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});


/* ===== 学习（LE）===== */
let learnDecks = [];
let deckFilterId = "";

/* 第237轮：卡组入侧栏（两级树推广 learn）——渲染 + 点选筛选复习队列 */
function renderDeckSidebar(decks, dueByDeck) {
  const box = $("deckTreeBody");
  if (!box) return;
  box.innerHTML = "";
  (decks || []).forEach(d => {
    const b = document.createElement("button");
    b.type = "button"; b.className = "cat-node";
    b.setAttribute("data-act", "deck-pick"); b.setAttribute("data-id", d.id);
    b.textContent = d.name || "-";
    const cnt = document.createElement("span");
    cnt.className = "cat-cnt";
    const due = dueByDeck && dueByDeck[d.id] ? dueByDeck[d.id] : 0;
    cnt.textContent = " (" + due + T(" 待复习)");
    b.appendChild(cnt);
    if (String(d.id) === String(deckFilterId)) b.classList.add("active");
    box.appendChild(b);
  });
  if (!(decks || []).length) {
    const e = document.createElement("div");
    e.className = "msg"; e.style.padding = "4px 6px";
    e.textContent = T("暂无卡组（管理页可建）");
    box.appendChild(e);
  }
}

function pickDeck(id) {
  deckFilterId = id || "";
  document.querySelectorAll("#deckTreeBody .cat-node").forEach(b =>
    b.classList.toggle("active", (b.getAttribute("data-id") || "") === deckFilterId));
  const head = document.querySelector("#deckTree .cat-root");
  if (head) head.classList.toggle("active", !deckFilterId);
  // 组内筛选：复习队列按卡组过滤
  renderDue();
  const nm = (learnDecks || []).find(d => String(d.id) === String(deckFilterId));
  const box = $("dueBox");
  if (box && dueCards.length === 0) box.textContent = deckFilterId
    ? ("到期卡片：0 张" + (nm ? ("（卡组「" + nm.name + "」内无到期卡片）") : ""))
    : "到期卡片：0 张";
}

function renderDue() {
  const list = deckFilterId ? dueCards.filter(c => String(c.deckId) === String(deckFilterId)) : dueCards;
  const box = $("dueBox");
  if (box) box.textContent = T("到期卡片：") + list.length + T(" 张");
  dueIndex = 0;
  revealBack = false;
  nextDueCard();
}
let dueCards = [];
let dueIndex = 0;
let revealBack = false;
/* 批2（分册1 §1）：markLearnSub 收编为 makeSubnav 工厂实例（原函数内 manage 钩子→onShow，语义不变）。 */
/* learn-share 批（LRN-17）：cfg 提取为具名常量——panels 数组运行期追加第三面板 ["learnShared","shared"]
 * （index.html 静态子导航表禁改，按钮由 ensureLearnShareUI 动态生成）；onShow 增 shared 分支，manage 钩子逐字保留。 */
const LEARN_SUB_CFG = {
  domain: "learn", subnavId: "learnSubnav",
  panels: [["learnBrowse", "browse"], ["learnManage", "manage"]],
  onShow: (key) => {
    if (key === "manage") fillStorageSelect("deckStorage");
    if (key === "shared") loadSharedDecks();
    /* G6 B5（LMS 课程前端批）：第四子导航「课程」分支——面板/按钮由 view-lms.js 经 HX.learn.LEARN_SUB_CFG 动态注册，
     * 数据懒加载（HX.lms.onShow）；仅 key="lms" 触发，既有 browse/manage/shared 零影响。 */
    if (key === "lms" && HX.lms && typeof HX.lms.onShow === "function") HX.lms.onShow();
  }
};
const learnSub = makeSubnav(LEARN_SUB_CFG);
async function loadLearn() {
  learnSub.select("browse");
  renderDomainStats("learnStats", DOMAIN_STATS.learn.specs, DOMAIN_STATS.learn.extras);
  const { resp, body } = await api("/api/learn/decks");
  const tbody = $("deckTable").querySelector("tbody");
  tbody.innerHTML = "";
  learnDecks = resp.ok ? (body.data || []) : [];
  learnDecks.forEach(d => {
    const tr = document.createElement("tr");
    tr.innerHTML = "<td>" + esc(d.name) + "</td><td class='c-count'>…</td><td class='c-due'>…</td>";
    const td = document.createElement("td");
    /* learn-share 批（LRN-16/17）：卡组行增「导出」「共享」两钮（动态生成直连 onclick；既有删除钮与口令链零改动）。 */
    const expBtn = document.createElement("button");
    expBtn.type = "button";
    expBtn.className = "btn ghost btn-sm";
    expBtn.setAttribute("data-i18n", "导出");
    expBtn.textContent = T("导出");
    expBtn.onclick = () => { exportDeck(d.id, d.name); };
    td.appendChild(expBtn);
    const shareBtn = document.createElement("button");
    shareBtn.type = "button";
    shareBtn.className = "btn ghost btn-sm";
    shareBtn.setAttribute("data-i18n", "共享");
    shareBtn.textContent = T("共享");
    shareBtn.onclick = () => { openShareManage(d.id, d.name); };
    td.appendChild(shareBtn);
    const del = document.createElement("button");
    del.className = "btn danger btn-sm";
    del.textContent = T("删除");
    del.onclick = async () => {
      if (!(await Dialog.confirm({ message: T("确认删除卡组「") + d.name + T("」？其下卡片将一并删除。"), danger: true }))) return;
      const { resp } = await api("/api/learn/decks/" + d.id, { method: "DELETE" });
      if (resp.ok) { toast(T("卡组已删除：") + d.name); loadLearn(); }
      else { toast(T("删除卡组失败 (HTTP ") + resp.status + ")", false); }
    };
    td.appendChild(del);
    tr.appendChild(td);
    tbody.appendChild(tr);
  });
  $("deckEmpty").classList.toggle("hide", learnDecks.length > 0);
  // 2026-12-16：瞬时失败重试一次——原先单次失败即静默置空 dueCards（CDP 实证：服务端队列
  // 有卡而 UI 显示「到期卡片：0 张」，重触发 loadLearn 即恢复），用户会看到假的「无卡可复习」。
  let { resp: r2, body: b2 } = await api("/api/learn/review");
  if (!r2.ok) {
    await new Promise(res => setTimeout(res, 800));
    ({ resp: r2, body: b2 } = await api("/api/learn/review"));
  }
  dueCards = r2.ok ? (b2.data && b2.data.items || []) : [];
  dueIndex = 0;
  const dueByDeck = {};
  // 第251轮·审计实证：原代码先 renderDeckSidebar 再填 dueByDeck → 侧栏「待复习」恒为 0，
  // 与主区「到期卡片：N 张」矛盾。调整顺序：先统计再渲染。
  dueCards.forEach(c => { if (c.deckId) dueByDeck[c.deckId] = (dueByDeck[c.deckId] || 0) + 1; });
  renderDeckSidebar(learnDecks, dueByDeck);
  const deckRows = $("deckTable").querySelectorAll("tbody tr");
  for (let i = 0; i < learnDecks.length; i++) {
    const tr = deckRows[i];
    if (!tr) continue;
    const due = dueByDeck[learnDecks[i].id] || 0;
    tr.querySelector(".c-due").textContent = due > 0 ? String(due) : "0";
    const { resp: rc, body: bcs } = await api("/api/learn/decks/" + learnDecks[i].id + "/cards");
    tr.querySelector(".c-count").textContent = rc.ok ? String((bcs.data || []).length) : "-";
  }
  nextDueCard();
  const { resp: r3, body: b3 } = await api("/api/learn/stats?days=7");
  const st = $("statsTable").querySelector("tbody");
  st.innerHTML = "";
  if (r3.ok) {
    const rows = b3.data && b3.data.items || [];
    const maxRev = Math.max(1, ...rows.map(r2 => Number(r2.reviews) || 0));
    rows.forEach(row => {
      const tr = document.createElement("tr");
      const w = Math.round((Number(row.reviews) || 0) / maxRev * 100);
      tr.innerHTML = "<td>" + row.day + "</td><td>" + row.reviews +
        "<span class=\"mini-bar\"><span class=\"fill\" style=\"width:" + w + "%\"></span></span>" +
        "</td><td>" + row.correct + "</td>";
      st.appendChild(tr);
    });
    /* 批3（反模式清理，主册 §5.2 第4条）：T() HTML 包裹反模式 → 纯文本键 + createElement；
     * DOM 一致（tr>td.empty[colspan=3]）；文案键「近 7 天暂无学习记录」已补 en 裸键。 */
    if (!rows.length) {
      st.innerHTML = "";
      const tr = document.createElement("tr");
      const td = document.createElement("td");
      td.setAttribute("colspan", "3");
      td.className = "empty";
      td.textContent = T("近 7 天暂无学习记录");
      tr.appendChild(td);
      st.appendChild(tr);
    }
  }
}
function nextDueCard() {
  const dueBox = $("dueBox");
  // 第250轮·审计实证 bug：原代码只在「无到期卡片」分支更新 dueBox，
  // 有卡片时直接渲染复习区 → 标题下的「加载中…」永远不消失（判读实测残留）。
  if (dueIndex >= dueCards.length) {
    $("reviewArea").classList.add("hide");
    if (dueBox) dueBox.textContent = dueCards.length ? T("到期卡片：0 张（全部完成）") : T("到期卡片：0 张");
    return;
  }
  if (dueBox) dueBox.textContent = T("到期卡片：") + dueCards.length + T(" 张");
  const card = dueCards[dueIndex];
  $("reviewArea").classList.remove("hide");
  $("cardFront").textContent = card.front;
  $("cardBack").textContent = revealBack ? card.back : T("（点评级后显示背面）");
  const hint = $("reviewHint");
  if (hint) hint.textContent = revealBack
    ? T("答案已显示——按 1-4 评分（空格=正确）")
    : T("先回想答案：空格显示背面，或点任一级评");
}
async function gradeCard(grade) {
  if (dueIndex >= dueCards.length) return;
  const card = dueCards[dueIndex];
  if (!revealBack) { revealBack = true; $("cardBack").textContent = card.back; return; }
  const { resp, body } = await api("/api/learn/review/" + card.id, {
    method: "POST", body: JSON.stringify({ grade }) });
  if (resp.ok) {
    dueIndex++; revealBack = false;
    nextDueCard();
  const days = body.data && body.data.intervalDays != null ? body.data.intervalDays : "-";
  $("dueBox").textContent = T("剩余 ") + (dueCards.length - dueIndex) + T(" 张 · 下次间隔 ") + days + T(" 天");
  }
}
async function createDeck() {
  const name = $("deckName").value;
  if (!name) return;
  const spEl = $("deckStorage"), pfEl = $("deckPrefix");
  const payload = { name };
  if (spEl && spEl.value) payload.storageProfileId = spEl.value;
  if (pfEl && pfEl.value.trim()) payload.storagePrefix = pfEl.value.trim();
  const { resp } = await api("/api/learn/decks", { method: "POST", body: JSON.stringify(payload) });
  if (resp.ok) { $("deckName").value = ""; toast(T("卡组已创建：") + name); loadLearn(); }
  else toast(T("创建卡组失败"), false);
}

  HX.learn = Object.assign(HX.learn || {}, {
    renderDeckSidebar, pickDeck, renderDue, learnSub,
    /* G6 B5：LEARN_SUB_CFG 导出——view-lms.js push(["learnLms","lms"]) 面板注册（同 ensureLearnShareUI 形态）。 */
    LEARN_SUB_CFG,
    loadLearn, nextDueCard, gradeCard, createDeck,
    /* learn-share 批（LRN-16/17）导出面：共享列表/详情/导出/导入/共享管理（行内直连，不经 ACTIONS 表）。 */
    ensureLearnShareUI, loadSharedDecks, openSharedDeck,
    exportDeck, promptDeckUnlock, importDeckFromFile,
    openShareManage, refreshShareMembers,
  });

/* ===== LRN-16 卡组导入导出（learn-share 批）=====
 * 导出：GET /api/learn/decks/{id}/export → JSON Blob 下载；密码锁卡组 423 → 口令解锁链
 * （POST /unlock 取令牌存 hermitix_deck_tokens，X-Space-Unlock 头重试——相册 423 链同构，密钥只写不读）。
 * 导入：POST /api/learn/decks/import（body=导出载荷）；400 校验详情/409 重名耗尽透传服务端 message。
 */
let DECK_TOKENS = {};
function loadDeckTokens() {
  try { DECK_TOKENS = JSON.parse(localStorage.getItem("hermitix_deck_tokens") || "{}") || {}; } catch (e) { DECK_TOKENS = {}; }
}
function saveDeckTokens() {
  try { localStorage.setItem("hermitix_deck_tokens", JSON.stringify(DECK_TOKENS)); } catch (e) {}
}

async function deckExportApi(id) {
  const opts = {};
  const tok = DECK_TOKENS[id] || "";
  if (tok) opts.headers = { "X-Space-Unlock": tok };
  return api("/api/learn/decks/" + encodeURIComponent(id) + "/export", opts);
}

/* 口令输入模态（type=password——Dialog.prompt 为明文输入不适用；Modal 组件范式同 openAlbumPw）。 */
function promptDeckUnlock(id, name) {
  return new Promise((resolve) => {
    let settled = false;
    const settle = (v) => { if (!settled) { settled = true; resolve(v); } };
    const frag = document.createDocumentFragment();
    const hint = document.createElement("div");
    hint.className = "msg";
    hint.style.marginBottom = "8px";
    hint.textContent = T("卡组「") + (name || id) + T("」已加锁，导出前须输入口令解锁（令牌 8 小时内有效）");
    frag.appendChild(hint);
    const row = document.createElement("div");
    row.className = "form-row";
    const input = document.createElement("input");
    input.type = "password";
    input.id = "deckPwInput";
    input.style.width = "220px";
    input.setAttribute("aria-label", "卡组口令");
    const ok = document.createElement("button");
    ok.type = "button"; ok.id = "deckPwOk"; ok.className = "btn btn-sm";
    ok.setAttribute("data-i18n", "确定"); ok.textContent = T("确定");
    ok.onclick = () => { settle(input.value); Modal.close(); };
    const cancel = document.createElement("button");
    cancel.type = "button"; cancel.id = "deckPwCancel"; cancel.className = "btn ghost btn-sm";
    cancel.setAttribute("data-i18n", "取消"); cancel.textContent = T("取消");
    cancel.onclick = () => { settle(null); Modal.close(); };
    row.appendChild(input); row.appendChild(ok); row.appendChild(cancel);
    frag.appendChild(row);
    input.addEventListener("keydown", (ev) => { if (ev.key === "Enter") { settle(input.value); Modal.close(); } });
    Modal.open({ title: T("解锁卡组"), bodyEl: frag, onClose: () => settle(null) });
    input.focus();
  });
}

async function exportDeck(id, name) {
  let r = await deckExportApi(id);
  if (r.resp.status === 423) {
    const pw = await promptDeckUnlock(id, name);
    if (pw == null) return;
    const u = await api("/api/learn/decks/" + encodeURIComponent(id) + "/unlock", { method: "POST", body: JSON.stringify({ password: pw }) });
    if (u.resp.ok && u.body && u.body.data && u.body.data.token) {
      DECK_TOKENS[id] = u.body.data.token;
      saveDeckTokens();
      r = await deckExportApi(id);
    } else {
      toast(((u.body && u.body.message) || T("解锁失败")) + " (HTTP " + u.resp.status + ")", false);
      return;
    }
    if (r.resp.status === 423) { toast(T("口令不正确"), false); return; }
  }
  if (!r.resp.ok) {
    toast(((r.body && r.body.message) || T("导出失败")) + " (HTTP " + r.resp.status + ")", false);
    return;
  }
  const payload = (r.body && r.body.data != null) ? r.body.data : r.body;
  const blob = new Blob([JSON.stringify(payload, null, 2)], { type: "application/json" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = ((name || "deck") + ".hermitix-learn-deck.json");
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => { try { URL.revokeObjectURL(url); } catch (e) {} }, 4000);
  toast(T("已导出：") + (name || id) + " (" + ((payload && payload.cards || []).length) + T(" 张卡片)"));
}

function ensureLearnImportUi() {
  if ($("learnImportBtn")) return;
  const host = $("deckName") ? $("deckName").parentElement : null;
  if (!host || typeof host.appendChild !== "function") return;
  const btn = document.createElement("button");
  btn.type = "button";
  btn.id = "learnImportBtn";
  btn.className = "btn ghost btn-sm";
  btn.setAttribute("data-i18n", "导入卡组");
  btn.textContent = T("导入卡组");
  const file = document.createElement("input");
  file.type = "file";
  file.id = "learnImportFile";
  file.className = "hide";
  file.accept = ".json,application/json";
  file.setAttribute("aria-label", "卡组导入文件（JSON）");
  btn.onclick = () => { file.click(); };
  file.addEventListener("change", () => { importDeckFromFile(file); });
  host.appendChild(btn);
  host.appendChild(file);
}

async function importDeckFromFile(fileEl) {
  const f = fileEl.files && fileEl.files[0];
  if (!f) return;
  let payload = null;
  try { payload = JSON.parse(await f.text()); } catch (e) { payload = null; }
  fileEl.value = "";
  if (payload == null || typeof payload !== "object") {
    toast(T("文件不是合法 JSON"), false);
    return;
  }
  const { resp, body } = await api("/api/learn/decks/import", { method: "POST", body: JSON.stringify(payload) });
  if (resp.ok) {
    const d = (body && body.data) || {};
    toast(T("卡组已导入：") + (d.name || "-") + " (" + (d.cardCount != null ? d.cardCount : "-") + T(" 张卡片)"));
    loadLearn();
  } else {
    toast(((body && body.message) || T("导入失败")) + " (HTTP " + resp.status + ")", false);
  }
}

/* ===== LRN-17 共享卡组（learn-share 批）=====
 * 第三子导航「共享卡组」+ 面板（动态生成，index.html 禁改）：列表（ownership 徽标）+ 只读详情模态
 * （GET /api/learn/shared/decks/{id}；成员视图仅 front/back，属主视图含调度字段）。
 * 共享管理（仅属主，卡组行「共享」钮 → 模态）：成员列表 renderManageRows + 添加成员（userId 手输——
 * 平台无普通用户列表端点，缺口已回报）+ 移除成员（Dialog.confirm danger → DELETE 204）。
 */
let SHARED_UI = null;

function ensureLearnShareUI() {
  const sub = $("learnSubnav");
  if (sub && typeof sub.appendChild === "function" && !$("learnSubnavShared")) {
    const b = document.createElement("button");
    b.type = "button";
    b.id = "learnSubnavShared";
    b.setAttribute("data-act", "sub");
    b.setAttribute("data-domain", "learn");
    b.setAttribute("data-view", "shared");
    b.setAttribute("data-i18n", "共享卡组");
    b.textContent = T("共享卡组");
    sub.appendChild(b);
  }
  if (LEARN_SUB_CFG.panels && !LEARN_SUB_CFG.panels.some(p => p[1] === "shared")) {
    LEARN_SUB_CFG.panels.push(["learnShared", "shared"]);
  }
  const view = $("view-learn");
  if (view && typeof view.appendChild === "function" && !$("learnShared")) {
    const panel = document.createElement("div");
    panel.id = "learnShared";
    panel.className = "hide";
    panel.innerHTML =
      '<div class="page-head">' +
      '<h1 data-i18n="共享卡组">共享卡组</h1>' +
      '<div class="desc" data-i18n="你拥有的与被共享给你的卡组">你拥有的与被共享给你的卡组</div>' +
      '<div class="page-actions"><button type="button" class="btn ghost btn-sm" id="learnSharedRefresh" data-i18n="刷新">刷新</button><span class="msg" id="learnSharedMsg"></span></div>' +
      '</div>' +
      '<div class="card">' +
      '<h2 data-i18n="卡组">卡组</h2>' +
      '<div class="table-wrap"><table id="sharedDeckTable"><thead><tr><th data-i18n="卡组">卡组</th><th data-i18n="创建时间">创建时间</th><th data-i18n="归属">归属</th><th data-i18n="操作">操作</th></tr></thead><tbody></tbody></table></div>' +
      '<div id="sharedDeckEmpty" class="empty hide" data-i18n="暂无可见卡组——在「管理」页把卡组共享给其他用户后即可见">暂无可见卡组——在「管理」页把卡组共享给其他用户后即可见</div>' +
      '</div>';
    view.appendChild(panel);
    SHARED_UI = {
      panel,
      refresh: panel.querySelector("#learnSharedRefresh"),
      msg: panel.querySelector("#learnSharedMsg"),
      table: panel.querySelector("#sharedDeckTable"),
      empty: panel.querySelector("#sharedDeckEmpty"),
    };
    if (SHARED_UI.refresh) SHARED_UI.refresh.onclick = () => { loadSharedDecks(); };
  }
  ensureLearnImportUi();
}

async function loadSharedDecks() {
  if (!SHARED_UI || !SHARED_UI.table) { ensureLearnShareUI(); }
  if (!SHARED_UI || !SHARED_UI.table) return;
  const { resp, body } = await api("/api/learn/shared/decks");
  if (SHARED_UI.msg) SHARED_UI.msg.textContent = "";
  if (!resp.ok) {
    if (SHARED_UI.msg) SHARED_UI.msg.textContent = ((body && body.message) || T("共享卡组加载失败")) + " (HTTP " + resp.status + ")";
    return;
  }
  const items = (body && body.data) || [];
  const tbody = SHARED_UI.table.querySelector("tbody");
  if (tbody && typeof tbody.appendChild === "function") {
    tbody.innerHTML = "";
    items.forEach(it => {
      const tr = document.createElement("tr");
      const tdName = document.createElement("td");
      tdName.textContent = it.name || "-";
      const tdCreated = document.createElement("td");
      tdCreated.textContent = String(it.createdAt || "").replace("T", " ").slice(0, 16) || "-";
      const tdOwn = document.createElement("td");
      const badge = document.createElement("span");
      badge.className = "pill" + (it.ownership === "owner" ? " ok" : "");
      badge.textContent = it.ownership === "owner" ? T("自有") : T("共享");
      tdOwn.appendChild(badge);
      const tdOps = document.createElement("td");
      const viewBtn = document.createElement("button");
      viewBtn.type = "button";
      viewBtn.className = "btn ghost btn-sm";
      viewBtn.setAttribute("data-i18n", "查看");
      viewBtn.textContent = T("查看");
      viewBtn.onclick = () => { openSharedDeck(it.id); };
      tdOps.appendChild(viewBtn);
      tr.appendChild(tdName); tr.appendChild(tdCreated); tr.appendChild(tdOwn); tr.appendChild(tdOps);
      tbody.appendChild(tr);
    });
  }
  if (SHARED_UI.empty) SHARED_UI.empty.classList.toggle("hide", items.length > 0);
}

async function openSharedDeck(id) {
  const { resp, body } = await api("/api/learn/shared/decks/" + encodeURIComponent(id));
  if (!resp.ok) {
    toast(((body && body.message) || T("共享卡组加载失败")) + " (HTTP " + resp.status + ")", false);
    return;
  }
  const d = (body && body.data) || {};
  const owned = d.ownership === "owner";
  const frag = document.createDocumentFragment();
  const meta = document.createElement("div");
  meta.className = "msg";
  meta.style.marginBottom = "8px";
  meta.textContent = (owned ? T("自有") : T("共享")) + " · " + T("创建：") +
    (String(d.createdAt || "").replace("T", " ").slice(0, 16) || "-") +
    (owned ? "" : " · " + T("共享卡组只读——复习进度仅在属主可见"));
  frag.appendChild(meta);
  const cards = d.cards || [];
  if (!cards.length) {
    const em = document.createElement("div");
    em.className = "empty";
    em.textContent = T("暂无卡片");
    frag.appendChild(em);
  } else {
    const wrap = document.createElement("div");
    wrap.className = "table-wrap";
    const table = document.createElement("table");
    const thead = document.createElement("thead");
    const htr = document.createElement("tr");
    ["正面", "背面"].concat(owned ? ["调度"] : []).forEach(h => {
      const th = document.createElement("th");
      th.setAttribute("data-i18n", h);
      th.textContent = T(h);
      htr.appendChild(th);
    });
    thead.appendChild(htr);
    table.appendChild(thead);
    const tb = document.createElement("tbody");
    cards.forEach(c => {
      const tr = document.createElement("tr");
      const tdF = document.createElement("td"); tdF.textContent = c.front || "";
      const tdB = document.createElement("td"); tdB.textContent = c.back || "";
      tr.appendChild(tdF); tr.appendChild(tdB);
      if (owned) {
        const tdS = document.createElement("td");
        tdS.textContent = "ease " + (c.ease != null ? c.ease : "-") + " · " + T("间隔") + " " +
          (c.intervalDays != null ? c.intervalDays : "-") + T(" 天") + " · " + T("到期") + " " +
          (String(c.dueAt || "").replace("T", " ").slice(0, 16) || "-");
        tr.appendChild(tdS);
      }
      tb.appendChild(tr);
    });
    table.appendChild(tb);
    wrap.appendChild(table);
    frag.appendChild(wrap);
  }
  Modal.open({ title: d.name || T("共享卡组"), bodyEl: frag });
}

async function openShareManage(id, name) {
  const frag = document.createDocumentFragment();
  const hint = document.createElement("div");
  hint.className = "msg";
  hint.style.marginBottom = "8px";
  hint.textContent = T("说明：暂无用户选择列表，需手动输入对方的用户名（账号）。共享为只读（viewer）：对方可见卡片内容，复习进度互不影响。");
  frag.appendChild(hint);
  const row = document.createElement("div");
  row.className = "form-row";
  row.style.marginBottom = "8px";
  const input = document.createElement("input");
  input.id = "learnShareUserInput";
  input.style.width = "200px";
  input.placeholder = T("用户名");
  input.setAttribute("aria-label", "成员用户名");
  input.setAttribute("data-i18n-attr", "placeholder:用户名");
  const addBtn = document.createElement("button");
  addBtn.type = "button";
  addBtn.className = "btn btn-sm";
  addBtn.setAttribute("data-i18n", "添加成员");
  addBtn.textContent = T("添加成员");
  const msg = document.createElement("div");
  msg.id = "learnShareMsg";
  msg.className = "msg";
  msg.style.marginTop = "6px";
  const listBox = document.createElement("div");
  listBox.id = "learnShareMembers";
  const doAdd = async () => {
    const uid = (input.value || "").trim();
    if (!uid) { msg.textContent = T("请输入用户名"); return; }
    const { resp, body } = await api("/api/learn/decks/" + encodeURIComponent(id) + "/share", { method: "POST", body: JSON.stringify({ userId: uid }) });
    if (resp.ok) {
      msg.textContent = "";
      input.value = "";
      toast(T("已共享给：") + uid);
      refreshShareMembers(id, listBox);
    } else {
      msg.textContent = ((body && body.message) || T("共享失败")) + " (HTTP " + resp.status + ")";
    }
  };
  addBtn.onclick = doAdd;
  input.addEventListener("keydown", (ev) => { if (ev.key === "Enter") doAdd(); });
  row.appendChild(input); row.appendChild(addBtn);
  frag.appendChild(row); frag.appendChild(msg); frag.appendChild(listBox);
  Modal.open({ title: T("共享管理 · ") + (name || id), bodyEl: frag });
  refreshShareMembers(id, listBox);
}

async function refreshShareMembers(id, listBox) {
  if (!listBox || typeof listBox.appendChild !== "function") return;
  const { resp, body } = await api("/api/learn/decks/" + encodeURIComponent(id) + "/share");
  listBox.innerHTML = "";
  if (!resp.ok) {
    const d = document.createElement("div");
    d.className = "msg";
    d.textContent = ((body && body.message) || T("成员加载失败")) + " (HTTP " + resp.status + ")";
    listBox.appendChild(d);
    return;
  }
  const items = (body && body.data && body.data.items) || [];
  renderManageRows(listBox, items, {
    label: (m) => (m.userId || "-") + "（" + (m.role || "viewer") + "）",
    extras: (m) => {
      const s = document.createElement("span");
      s.className = "cat-cnt";
      s.textContent = " " + (m.status || "") + " · " + (String(m.createdAt || "").replace("T", " ").slice(0, 16) || "-");
      return [s];
    },
    ops: (m) => [mkGhostSm(T("移除"), async () => {
      if (!(await Dialog.confirm({ message: T("确认移除成员「") + (m.userId || "") + T("」？移除后对方将不能再查看该卡组。"), danger: true }))) return;
      const r2 = await api("/api/learn/decks/" + encodeURIComponent(id) + "/share?userId=" + encodeURIComponent(m.userId || ""), { method: "DELETE" });
      if (r2.resp.ok || r2.resp.status === 204) {
        toast(T("已移除成员：") + (m.userId || ""));
        refreshShareMembers(id, listBox);
      } else {
        toast(((r2.body && r2.body.message) || T("移除失败")) + " (HTTP " + r2.resp.status + ")", false);
      }
    })],
    empty: "暂无共享成员",
  });
}

/* learn-share 批：加载期一次性动态接线（defer 脚本——DOM 已就绪）；全部守卫幂等，harness stub 环境安全空转。 */
loadDeckTokens();
ensureLearnShareUI();
})();
