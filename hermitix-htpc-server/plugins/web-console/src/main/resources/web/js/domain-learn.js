/* ===== js/domain-learn.js — 学习域（复习队列/卡组管理）
 * 2026-12-16 批1：自 app.js（4693 行）拆分——机械移动 + 指定修复（主册 §3/§6；归属见批1 manifest）。
 * 2026-12-16 批2：markLearnSub→makeSubnav；原生 confirm×1→Dialog.confirm。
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
const learnSub = makeSubnav({
  domain: "learn", subnavId: "learnSubnav",
  panels: [["learnBrowse", "browse"], ["learnManage", "manage"]],
  onShow: (key) => { if (key === "manage") fillStorageSelect("deckStorage"); }
});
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
    loadLearn, nextDueCard, gradeCard, createDeck,
  });
})();
