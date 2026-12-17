/* ===== js/view-parental.js — COM-12 家长控制治理 UI（B4 Web 治理 UI 批） =====
 * 设计「COM-12家长控制设计-2026-12-16-分册2」§5 Web 治理 UI 契约（终稿；敏感决策①~④已批准推荐提案）：
 * - 全视图 #view-parental（hash #parental；shell.js VIEWS/route 接线；用户菜单入口，#notifications 先例）；
 * - 四区块：
 *   1) 在管儿童（family_child）：在管儿童列表+建联/解联（B3 设计补强端点 /family-children）；
 *   2) 策略配置（每儿童）：enabled/dailyLimitMinutes/extensionMinutes/windows/allowedDomains/maxAgeRating/PIN 入口（B2 端点）；
 *   3) 使用报告：按域日秒数表格（B3 GET /usage；批准①：仅域级秒数/90 天保留期/守护人+admin 可见）；
 *   4) 分级管理：域×条目分级 1-3 设定/移除（B3 /ratings；批准②：三档；未分级=fail-open 不拦截）。
 * - 端点契约：信封纪律 body.data.X（fe-fm 批教训）；错误 body.message 顶层；PIN 红线=只设不改显（pinSet 布尔+pinUpdatedAt）。
 * - 原生对话框 0（统一 Dialog.confirm/prompt）；G16 404 错误经 body.message 如实呈现。
 * IIFE + window.HX 命名空间；全局别名由 app.js 引导层暴露（harness fns/probes 解析先例 com05-frontend/G6 B5）。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  /* 域闭集（分册1 §2.3 content_rating.domain / allowedDomains 同款口径；服务端权威校验，客户端只做选择） */
  const PARENTAL_DOMAINS = ["media", "book", "music", "vision", "learn", "docs", "office", "games"];

  /* 分级三档（批准②：1=普通/2=青少年/3=成人，03-卷4A:30 同口径；未分级=无行=fail-open） */
  const RATING_KEYS = { 1: "parental.rating.1", 2: "parental.rating.2", 3: "parental.rating.3" };

  /* 视图状态：children=family_child 列表（admin 全量/守护人本人）；policies=策略列表（守护人仅自己儿童）；
   * selectedChild=当前选择儿童（策略配置）；ratingsDomain=分级管理当前域 */
  const STATE = { children: [], policies: [], selectedChild: "", ratingsDomain: "media" };

  /* ===== 工具 ===== */

  function msg(text) {
    const el = $("parentalMsg");
    if (el) el.textContent = text || "";
  }

  /** 错误文案：body.message 顶层（信封纪律）+ HTTP 状态；缺失回落 i18n 键。 */
  function errText(body, fallbackKey, status) {
    const m = body && body.message;
    return (m != null && String(m) !== "" ? String(m) : T(fallbackKey)) + " (HTTP " + status + ")";
  }

  function numOr(v, def) {
    if (v == null || v === "") return def;
    const n = Number(v);
    return isFinite(n) ? n : def;
  }

  function isoDate(d) {
    const p = (x) => String(x).padStart(2, "0");
    return d.getFullYear() + "-" + p(d.getMonth() + 1) + "-" + p(d.getDate());
  }

  function ratingLabel(ageRating) {
    const key = RATING_KEYS[Number(ageRating)];
    return key ? T(key) : "-";
  }

  /** 在管儿童与有策略儿童的并集（儿童选择器数据源：在管儿童可能尚无策略行）。 */
  function managedChildIds() {
    const ids = [];
    STATE.children.forEach(c => { if (c && c.childUserId != null && ids.indexOf(String(c.childUserId)) < 0) ids.push(String(c.childUserId)); });
    STATE.policies.forEach(p => { if (p && p.childUserId != null && ids.indexOf(String(p.childUserId)) < 0) ids.push(String(p.childUserId)); });
    return ids.sort();
  }

  function policyFor(childUserId) {
    return STATE.policies.find(p => p && String(p.childUserId) === String(childUserId)) || null;
  }

  /* ===== 区块一：在管儿童（family_child；B3 设计补强端点） ===== */

  async function loadParentalChildren() {
    const box = $("parentalChildrenBox");
    if (!box) return;
    let data = null;
    try {
      const { resp, body } = await api("/api/parental/family-children");
      if (resp.ok) data = (body && body.data) || {};
      else msg(errText(body, "parental.loadFailed", resp.status));
    } catch (e) { data = null; msg(T("parental.loadFailed")); } /* 第283轮·R2：网络异常路径与 HTTP 错误路径同给可见反馈 */
    STATE.children = Array.isArray(data && data.children) ? data.children : [];
    renderChildrenBox();
  }

  function renderChildrenBox() {
    const box = $("parentalChildrenBox");
    if (!box) return;
    box.innerHTML = "";
    const addBtn = mkGhostSm(T("parental.addChild"), () => parentalAddChild());
    addBtn.style.marginBottom = "8px";
    box.appendChild(addBtn);
    if (!STATE.children.length) {
      box.appendChild(EmptyState.node({ text: T("parental.noChildren") }));
      return;
    }
    const wrap = document.createElement("div");
    wrap.className = "table-wrap";
    const table = document.createElement("table");
    const head = document.createElement("thead");
    const hr = document.createElement("tr");
    [T("parental.childUserId"), T("parental.guardianUserId"), T("parental.status"), T("parental.ops")].forEach(h => {
      const th = document.createElement("th");
      th.textContent = h;
      hr.appendChild(th);
    });
    head.appendChild(hr);
    table.appendChild(head);
    const tbody = document.createElement("tbody");
    STATE.children.forEach(c => {
      const cid = c && c.childUserId != null ? String(c.childUserId) : "";
      const tr = document.createElement("tr");
      const tdChild = document.createElement("td");
      tdChild.textContent = cid || "-";
      const tdGuardian = document.createElement("td");
      tdGuardian.textContent = c && c.guardianUserId != null ? String(c.guardianUserId) : "-";
      const tdStatus = document.createElement("td");
      tdStatus.textContent = c && c.status === "active" ? T("parental.status.active") : T("parental.status.revoked");
      const tdOps = document.createElement("td");
      if (cid) {
        const unlinkBtn = mkGhostSm(T("parental.unlink"), () => parentalUnlinkChild(cid));
        unlinkBtn.classList.add("danger");
        tdOps.appendChild(unlinkBtn);
      }
      [tdChild, tdGuardian, tdStatus, tdOps].forEach(td => tr.appendChild(td));
      tbody.appendChild(tr);
    });
    table.appendChild(tbody);
    wrap.appendChild(table);
    box.appendChild(wrap);
  }

  /** 建联儿童（POST /family-children；一儿童一守护人——异守护人 409 由服务端裁决，body.message 呈现）。 */
  async function parentalAddChild() {
    const value = await Dialog.prompt({
      title: T("parental.addChild"),
      label: T("parental.addChildHint"),
      validate: (v) => (String(v || "").trim() ? true : T("parental.childUserIdRequired")),
    });
    if (value == null) return;
    const childUserId = String(value).trim();
    try {
      const { resp, body } = await api("/api/parental/family-children", { method: "POST", body: JSON.stringify({ childUserId }) });
      if (!resp.ok) { toast(errText(body, "parental.linkFailed", resp.status), false); return; }
      toast(T("parental.linked"));
      await loadParentalChildren();
      await loadParentalPolicies();
    } catch (e) { toast(T("parental.linkFailed"), false); }
  }

  /** 解联（DELETE /family-children/{childUserId}；revoked 语义；确认门 Dialog.confirm danger）。 */
  async function parentalUnlinkChild(childUserId) {
    const ok = await Dialog.confirm({ message: T("parental.unlinkConfirm"), danger: true });
    if (!ok) return;
    try {
      const { resp, body } = await api("/api/parental/family-children/" + encodeURIComponent(childUserId), { method: "DELETE" });
      if (!resp.ok) { toast(errText(body, "parental.unlinkFailed", resp.status), false); return; }
      toast(T("parental.unlinked"));
      if (STATE.selectedChild === childUserId) STATE.selectedChild = "";
      await loadParentalChildren();
      await loadParentalPolicies();
    } catch (e) { toast(T("parental.unlinkFailed"), false); }
  }

  /* ===== 区块二：策略配置（每儿童；B2 端点 GET/PUT /policies/{childUserId} + PUT pin） ===== */

  async function loadParentalPolicies() {
    try {
      const { resp, body } = await api("/api/parental/policies");
      if (!resp.ok) {
        msg(errText(body, "parental.loadFailed", resp.status));
        STATE.policies = [];
      } else {
        const d = (body && body.data) || {};
        STATE.policies = Array.isArray(d.policies) ? d.policies : [];
      }
    } catch (e) { STATE.policies = []; msg(T("parental.loadFailed")); } /* 第283轮·R2：网络异常路径与 HTTP 错误路径同给可见反馈 */
    /* 保持选择儿童有效（解联/策略变动后可能失效） */
    const ids = managedChildIds();
    if (STATE.selectedChild && ids.indexOf(STATE.selectedChild) < 0) STATE.selectedChild = "";
    if (!STATE.selectedChild && ids.length) STATE.selectedChild = ids[0];
    renderPolicyBox();
  }

  function renderPolicyBox() {
    const box = $("parentalPolicyBox");
    if (!box) return;
    box.innerHTML = "";
    const ids = managedChildIds();
    if (!ids.length) {
      box.appendChild(EmptyState.node({ text: T("parental.noChildren") }));
      return;
    }
    const row = document.createElement("div");
    row.className = "form-row";
    row.style.cssText = "display:flex;gap:8px;align-items:center;margin-bottom:10px";
    const lab = document.createElement("label");
    lab.textContent = T("parental.policyChild");
    const sel = document.createElement("select");
    sel.id = "parentalPolicyChildSelect";
    ids.forEach(id => {
      const opt = document.createElement("option");
      opt.value = id;
      opt.textContent = id;
      if (id === STATE.selectedChild) opt.selected = true;
      sel.appendChild(opt);
    });
    sel.addEventListener("change", () => {
      STATE.selectedChild = sel.value;
      renderPolicyForm();
    });
    row.appendChild(lab);
    row.appendChild(sel);
    box.appendChild(row);
    renderPolicyForm();
  }

  /**
   * 策略表单（null 安全）：无策略行=Q9 终签默认（enabled=false/60/30/空窗/空域/不限分级，分册1 §3.3 同口径）；
   * 既有行缺字段回落默认；PIN 只显 pinSet/pinUpdatedAt（明文/哈希永不回显，凭据纪律）。
   */
  function renderPolicyForm() {
    const box = $("parentalPolicyBox");
    if (!box) return;
    let formBox = $("parentalPolicyFormBox");
    if (!formBox) {
      formBox = document.createElement("div");
      formBox.id = "parentalPolicyFormBox";
      box.appendChild(formBox);
    }
    formBox.innerHTML = "";
    const childUserId = STATE.selectedChild;
    if (!childUserId) {
      formBox.appendChild(EmptyState.node({ text: T("parental.selectChild") }));
      return;
    }
    const p = policyFor(childUserId) || {};
    const enabled = p.enabled === true;
    const dailyLimit = numOr(p.dailyLimitMinutes, 60);
    const extension = numOr(p.extensionMinutes, 30);
    const windows = Array.isArray(p.windows) ? p.windows : [];
    const domains = Array.isArray(p.allowedDomains) ? p.allowedDomains : [];
    const maxRating = (p.maxAgeRating === 1 || p.maxAgeRating === 2 || p.maxAgeRating === 3) ? p.maxAgeRating : null;

    const grid = document.createElement("div");
    grid.className = "form-row";
    grid.style.cssText = "display:flex;gap:16px;align-items:center;flex-wrap:wrap;margin-bottom:8px";
    const enLab = document.createElement("label");
    const enCb = document.createElement("input");
    enCb.type = "checkbox";
    enCb.id = "parentalEnabled";
    enCb.checked = enabled;
    enLab.appendChild(enCb);
    const enText = document.createElement("span");
    enText.textContent = " " + T("parental.enabled");
    enLab.appendChild(enText);
    grid.appendChild(enLab);
    grid.appendChild(numField("parentalDailyLimit", T("parental.dailyLimitMinutes"), dailyLimit, 90));
    grid.appendChild(numField("parentalExtension", T("parental.extensionMinutes"), extension, 90));
    const mrLab = document.createElement("label");
    mrLab.textContent = T("parental.maxAgeRating") + " ";
    const mrSel = document.createElement("select");
    mrSel.id = "parentalMaxAgeRating";
    [["", T("parental.maxAgeRating.unlimited")], ["1", T("parental.rating.1")], ["2", T("parental.rating.2")], ["3", T("parental.rating.3")]].forEach(pair => {
      const opt = document.createElement("option");
      opt.value = pair[0];
      opt.textContent = pair[1];
      if ((maxRating == null ? "" : String(maxRating)) === pair[0]) opt.selected = true;
      mrSel.appendChild(opt);
    });
    mrLab.appendChild(mrSel);
    grid.appendChild(mrLab);
    formBox.appendChild(grid);

    /* 时段窗编辑器（行=days 文本/startMin/endMin；保存时收集；空行跳过；服务端权威校验 422） */
    const winHint = document.createElement("div");
    winHint.className = "msg";
    winHint.style.margin = "6px 0";
    winHint.textContent = T("parental.windowsHint");
    formBox.appendChild(winHint);
    const winBox = document.createElement("div");
    winBox.id = "parentalWindowsBox";
    formBox.appendChild(winBox);
    windows.forEach(w => appendWindowRow(w));
    formBox.appendChild(mkGhostSm(T("parental.window.add"), () => appendWindowRow(null)));

    /* 允许域勾选（闭集；全不勾=enabled 时全不放行，分册1 §2.3） */
    const domWrap = document.createElement("div");
    domWrap.style.margin = "10px 0";
    const domTitle = document.createElement("div");
    domTitle.className = "msg";
    domTitle.textContent = T("parental.allowedDomainsHint");
    domWrap.appendChild(domTitle);
    PARENTAL_DOMAINS.forEach(d => {
      const lb = document.createElement("label");
      lb.style.cssText = "display:inline-flex;align-items:center;gap:4px;margin-right:12px";
      const cb = document.createElement("input");
      cb.type = "checkbox";
      cb.className = "parental-domain-cb";
      cb.value = d;
      cb.checked = domains.indexOf(d) >= 0;
      lb.appendChild(cb);
      const dText = document.createElement("span");
      dText.textContent = d;
      lb.appendChild(dText);
      domWrap.appendChild(lb);
    });
    formBox.appendChild(domWrap);

    /* 保存 + PIN 行（pinSet 布尔+pinUpdatedAt；设/改/重置同口） */
    const actions = document.createElement("div");
    actions.className = "form-row";
    actions.style.cssText = "display:flex;gap:10px;align-items:center;margin-top:8px;flex-wrap:wrap";
    const saveBtn = document.createElement("button");
    saveBtn.type = "button";
    saveBtn.className = "btn";
    saveBtn.textContent = T("parental.savePolicy");
    saveBtn.onclick = () => parentalSavePolicy();
    actions.appendChild(saveBtn);
    const pinState = document.createElement("span");
    pinState.className = "msg";
    pinState.textContent = p.pinSet === true
      ? T("parental.pinSet") + (p.pinUpdatedAt ? " · " + relTime(p.pinUpdatedAt) : "")
      : T("parental.pinNotSet");
    actions.appendChild(pinState);
    actions.appendChild(mkGhostSm(T("parental.setPin"), () => parentalSetPin()));
    if (p.rev != null) {
      const revSpan = document.createElement("span");
      revSpan.className = "msg";
      revSpan.textContent = "rev " + String(p.rev);
      actions.appendChild(revSpan);
    }
    formBox.appendChild(actions);
  }

  function numField(id, labelText, value, width) {
    const lab = document.createElement("label");
    lab.textContent = labelText + " ";
    const input = document.createElement("input");
    input.type = "number";
    input.id = id;
    input.min = "0";
    input.max = "1440";
    input.value = String(numOr(value, 0));
    input.style.width = width + "px";
    lab.appendChild(input);
    return lab;
  }

  function appendWindowRow(w) {
    const winBox = $("parentalWindowsBox");
    if (!winBox) return;
    const win = (w && typeof w === "object") ? w : {};
    const row = document.createElement("div");
    row.className = "parental-window-row";
    row.style.cssText = "display:flex;gap:6px;align-items:center;margin:4px 0";
    const daysIn = document.createElement("input");
    daysIn.type = "text";
    daysIn.placeholder = "1-7";
    daysIn.style.width = "90px";
    daysIn.title = T("parental.window.days");
    daysIn.value = Array.isArray(win.days) ? win.days.join(",") : "";
    const startIn = document.createElement("input");
    startIn.type = "number";
    startIn.min = "0";
    startIn.max = "1440";
    startIn.style.width = "90px";
    startIn.title = T("parental.window.startMin");
    startIn.value = String(numOr(win.startMin, 600));
    const endIn = document.createElement("input");
    endIn.type = "number";
    endIn.min = "0";
    endIn.max = "1440";
    endIn.style.width = "90px";
    endIn.title = T("parental.window.endMin");
    endIn.value = String(numOr(win.endMin, 1260));
    const del = mkGhostSm("✕", () => row.remove());
    del.classList.add("danger");
    [daysIn, startIn, endIn, del].forEach(n => row.appendChild(n));
    winBox.appendChild(row);
  }

  function collectWindows() {
    const winBox = $("parentalWindowsBox");
    const windows = [];
    if (!winBox || !winBox.children) return windows;
    Array.from(winBox.children).forEach(row => {
      const inputs = (row.children || []).filter(n => n && n.tagName === "INPUT");
      if (inputs.length < 3) return;
      const daysText = String(inputs[0].value || "").trim();
      if (!daysText) return; /* 空行=未填跳过 */
      const days = daysText.split(/[,，\s]+/).filter(Boolean).map(x => Number(x)).filter(n => isFinite(n) && n >= 1 && n <= 7);
      windows.push({ days: days, startMin: Math.round(numOr(inputs[1].value, 0)), endMin: Math.round(numOr(inputs[2].value, 0)) });
    });
    return windows;
  }

  function collectDomains() {
    const domains = [];
    const walk = (n) => {
      if (!n) return;
      if (n.className === "parental-domain-cb" && n.checked) domains.push(String(n.value));
      (n.children || []).forEach(walk);
    };
    walk($("parentalPolicyFormBox"));
    return domains;
  }

  function maxAgeRatingFromSelect() {
    const sel = $("parentalMaxAgeRating");
    const v = sel ? String(sel.value || "") : "";
    return v === "1" || v === "2" || v === "3" ? Number(v) : null;
  }

  /** 保存策略（PUT /policies/{childUserId} 全量 upsert；rev+1 分发变更检测；422 经 body.message 呈现）。 */
  async function parentalSavePolicy() {
    const childUserId = STATE.selectedChild;
    if (!childUserId) { toast(T("parental.selectChildFirst"), false); return; }
    const enCb = $("parentalEnabled");
    const body = {
      enabled: !!(enCb && enCb.checked),
      dailyLimitMinutes: Math.round(numOr(($("parentalDailyLimit") || {}).value, 60)),
      extensionMinutes: Math.round(numOr(($("parentalExtension") || {}).value, 30)),
      windows: collectWindows(),
      allowedDomains: collectDomains(),
      maxAgeRating: maxAgeRatingFromSelect(),
    };
    try {
      const { resp, respBody } = await api("/api/parental/policies/" + encodeURIComponent(childUserId), { method: "PUT", body: JSON.stringify(body) });
      if (!resp.ok) { toast(errText(respBody, "parental.saveFailed", resp.status), false); return; }
      toast(T("parental.saved"));
      await loadParentalPolicies();
    } catch (e) { toast(T("parental.saveFailed"), false); }
  }

  /** 设/改/重置 PIN（PUT .../pin；Dialog.prompt 4~6 位数字校验；明文不落 DOM 不回显）。 */
  async function parentalSetPin() {
    const childUserId = STATE.selectedChild;
    if (!childUserId) { toast(T("parental.selectChildFirst"), false); return; }
    const value = await Dialog.prompt({
      title: T("parental.setPin"),
      label: T("parental.pinHint"),
      validate: (v) => (/^\d{4,6}$/.test(String(v || "")) ? true : T("parental.pinInvalid")),
    });
    if (value == null) return;
    try {
      const { resp, body } = await api("/api/parental/policies/" + encodeURIComponent(childUserId) + "/pin", { method: "PUT", body: JSON.stringify({ pin: String(value) }) });
      if (!resp.ok) { toast(errText(body, "parental.pinFailed", resp.status), false); return; }
      toast(T("parental.pinSaved"));
      await loadParentalPolicies();
    } catch (e) { toast(T("parental.pinFailed"), false); }
  }

  /* ===== 区块三：使用报告（B3 GET /usage；批准①：仅域级秒数/90 天保留期/守护人+admin） ===== */

  function buildUsageToolbar(box) {
    const bar = document.createElement("div");
    bar.style.cssText = "display:flex;gap:8px;align-items:center;flex-wrap:wrap;margin-bottom:10px";
    const childIn = document.createElement("input");
    childIn.type = "text";
    childIn.id = "parentalUsageChild";
    childIn.placeholder = T("parental.usageChildPlaceholder");
    childIn.style.width = "160px";
    childIn.value = STATE.selectedChild || "";
    const today = new Date();
    const weekAgo = new Date(today.getTime() - 6 * 86400000);
    const fromLab = document.createElement("label");
    fromLab.textContent = T("parental.usageFrom") + " ";
    const fromIn = document.createElement("input");
    fromIn.type = "date";
    fromIn.id = "parentalUsageFrom";
    fromIn.value = isoDate(weekAgo);
    fromLab.appendChild(fromIn);
    const toLab = document.createElement("label");
    toLab.textContent = T("parental.usageTo") + " ";
    const toIn = document.createElement("input");
    toIn.type = "date";
    toIn.id = "parentalUsageTo";
    toIn.value = isoDate(today);
    toLab.appendChild(toIn);
    const qBtn = document.createElement("button");
    qBtn.type = "button";
    qBtn.className = "btn ghost btn-sm";
    qBtn.textContent = T("parental.usageQuery");
    qBtn.onclick = () => loadParentalUsage();
    bar.appendChild(childIn);
    bar.appendChild(fromLab);
    bar.appendChild(toLab);
    bar.appendChild(qBtn);
    box.appendChild(bar);
    const result = document.createElement("div");
    result.id = "parentalUsageResult";
    box.appendChild(result);
  }

  /** 使用报告查询（缺省近 7 天窗口；G16 404 经 body.message 呈现；行键集=date/domain/seconds 隐私口径）。 */
  async function loadParentalUsage() {
    const box = $("parentalUsageBox");
    if (!box) return;
    if (!$("parentalUsageResult")) buildUsageToolbar(box);
    const result = $("parentalUsageResult");
    if (!result) return;
    const childIn = $("parentalUsageChild");
    const childUserId = String((childIn && childIn.value) || "").trim();
    if (!childUserId) { EmptyState.show(result, { text: T("parental.usageNeedChild") }); return; }
    const fromIn = $("parentalUsageFrom");
    const toIn = $("parentalUsageTo");
    const qs = "childUserId=" + encodeURIComponent(childUserId) +
      "&from=" + encodeURIComponent(String((fromIn && fromIn.value) || "")) +
      "&to=" + encodeURIComponent(String((toIn && toIn.value) || ""));
    let data = null;
    try {
      const { resp, body } = await api("/api/parental/usage?" + qs);
      if (resp.ok) data = (body && body.data) || {};
      else { EmptyState.show(result, { text: errText(body, "parental.loadFailed", resp.status) }); return; }
    } catch (e) { EmptyState.show(result, { text: T("parental.loadFailed") }); return; }
    renderParentalUsageRows(Array.isArray(data.days) ? data.days : [], result);
  }

  /** 使用表格渲染（hostile 安全：null 字段/空集/非数组降级；探针入口）。 */
  function renderParentalUsageRows(days, box) {
    const target = box || $("parentalUsageResult") || document.createElement("div");
    target.innerHTML = "";
    const rows = (Array.isArray(days) ? days : []).filter(d => d && typeof d === "object");
    if (!rows.length) {
      target.appendChild(EmptyState.node({ text: T("parental.usageEmpty") }));
      return target;
    }
    const wrap = document.createElement("div");
    wrap.className = "table-wrap";
    const table = document.createElement("table");
    const head = document.createElement("thead");
    const hr = document.createElement("tr");
    [T("parental.date"), T("parental.domain"), T("parental.seconds")].forEach(h => {
      const th = document.createElement("th");
      th.textContent = h;
      hr.appendChild(th);
    });
    head.appendChild(hr);
    table.appendChild(head);
    const tbody = document.createElement("tbody");
    rows.forEach(d => {
      const tr = document.createElement("tr");
      const tdDate = document.createElement("td");
      tdDate.textContent = d.date != null ? String(d.date) : "-";
      const tdDomain = document.createElement("td");
      tdDomain.textContent = d.domain != null ? String(d.domain) : "-";
      const tdSec = document.createElement("td");
      tdSec.textContent = String(numOr(d.seconds, 0));
      [tdDate, tdDomain, tdSec].forEach(td => tr.appendChild(td));
      tbody.appendChild(tr);
    });
    table.appendChild(tbody);
    wrap.appendChild(table);
    target.appendChild(wrap);
    return target;
  }

  /* ===== 区块四：分级管理（B3 /ratings；批准②三档；未分级=fail-open 不拦截） ===== */

  function buildRatingToolbar(box) {
    const bar = document.createElement("div");
    bar.style.cssText = "display:flex;gap:8px;align-items:center;flex-wrap:wrap;margin-bottom:10px";
    const domLab = document.createElement("label");
    domLab.textContent = T("parental.domain") + " ";
    const domSel = document.createElement("select");
    domSel.id = "parentalRatingDomain";
    PARENTAL_DOMAINS.forEach(d => {
      const opt = document.createElement("option");
      opt.value = d;
      opt.textContent = d;
      if (d === STATE.ratingsDomain) opt.selected = true;
      domSel.appendChild(opt);
    });
    domSel.addEventListener("change", () => { STATE.ratingsDomain = domSel.value; loadParentalRatings(); });
    domLab.appendChild(domSel);
    const itemIn = document.createElement("input");
    itemIn.type = "text";
    itemIn.id = "parentalRatingItem";
    itemIn.placeholder = T("parental.ratingItemPlaceholder");
    itemIn.style.width = "180px";
    const rateSel = document.createElement("select");
    rateSel.id = "parentalRatingValue";
    [["1", T("parental.rating.1")], ["2", T("parental.rating.2")], ["3", T("parental.rating.3")]].forEach(pair => {
      const opt = document.createElement("option");
      opt.value = pair[0];
      opt.textContent = pair[1];
      rateSel.appendChild(opt);
    });
    const setBtn = document.createElement("button");
    setBtn.type = "button";
    setBtn.className = "btn";
    setBtn.textContent = T("parental.setRating");
    setBtn.onclick = () => parentalSetRating();
    bar.appendChild(domLab);
    bar.appendChild(itemIn);
    bar.appendChild(rateSel);
    bar.appendChild(setBtn);
    box.appendChild(bar);
    const list = document.createElement("div");
    list.id = "parentalRatingList";
    box.appendChild(list);
  }

  async function loadParentalRatings() {
    const box = $("parentalRatingBox");
    if (!box) return;
    if (!("childElementCount" in box) || !box.childElementCount) buildRatingToolbar(box);
    const domain = STATE.ratingsDomain || "media";
    let data = null;
    try {
      const { resp, body } = await api("/api/parental/ratings?domain=" + encodeURIComponent(domain) + "&size=200");
      if (resp.ok) data = (body && body.data) || {};
    } catch (e) { data = null; }
    const list = $("parentalRatingList");
    if (!list) return;
    if (data === null) { EmptyState.show(list, { text: T("parental.loadFailed") }); return; }
    renderParentalRatingRows(Array.isArray(data.items) ? data.items : [], list, domain);
  }

  /** 分级表格渲染（hostile 安全；移除按钮=回落 fail-open 确认门；探针入口）。 */
  function renderParentalRatingRows(items, box, domain) {
    const target = box || $("parentalRatingList") || document.createElement("div");
    target.innerHTML = "";
    const rows = (Array.isArray(items) ? items : []).filter(it => it && typeof it === "object");
    if (!rows.length) {
      target.appendChild(EmptyState.node({ text: T("parental.ratingsEmpty") }));
      return target;
    }
    const wrap = document.createElement("div");
    wrap.className = "table-wrap";
    const table = document.createElement("table");
    const head = document.createElement("thead");
    const hr = document.createElement("tr");
    [T("parental.ratingItem"), T("parental.ratingValue"), T("parental.updatedAt"), T("parental.ops")].forEach(h => {
      const th = document.createElement("th");
      th.textContent = h;
      hr.appendChild(th);
    });
    head.appendChild(hr);
    table.appendChild(head);
    const tbody = document.createElement("tbody");
    rows.forEach(it => {
      const itemId = it.itemId != null ? String(it.itemId) : "";
      const tr = document.createElement("tr");
      const tdItem = document.createElement("td");
      tdItem.textContent = itemId || "-";
      const tdRating = document.createElement("td");
      tdRating.textContent = ratingLabel(it.ageRating);
      const tdUpdated = document.createElement("td");
      tdUpdated.textContent = it.updatedAt ? relTime(it.updatedAt) : "-";
      const tdOps = document.createElement("td");
      if (itemId && domain) {
        const clearBtn = mkGhostSm(T("parental.clearRating"), () => parentalClearRating(String(domain), itemId));
        clearBtn.classList.add("danger");
        tdOps.appendChild(clearBtn);
      }
      [tdItem, tdRating, tdUpdated, tdOps].forEach(td => tr.appendChild(td));
      tbody.appendChild(tr);
    });
    table.appendChild(tbody);
    wrap.appendChild(table);
    target.appendChild(wrap);
    return target;
  }

  /** 设定分级（PUT /ratings/{domain}/{itemId}；闭集 1~3；422 经 body.message 呈现）。 */
  async function parentalSetRating() {
    const domain = STATE.ratingsDomain || "media";
    const itemIn = $("parentalRatingItem");
    const valueSel = $("parentalRatingValue");
    const itemId = String((itemIn && itemIn.value) || "").trim();
    const ageRating = Number(valueSel ? valueSel.value : "");
    if (!itemId) { toast(T("parental.ratingItemRequired"), false); return; }
    if (ageRating !== 1 && ageRating !== 2 && ageRating !== 3) { toast(T("parental.ratingInvalid"), false); return; }
    try {
      const { resp, body } = await api("/api/parental/ratings/" + encodeURIComponent(domain) + "/" + encodeURIComponent(itemId), { method: "PUT", body: JSON.stringify({ ageRating: ageRating }) });
      if (!resp.ok) { toast(errText(body, "parental.ratingFailed", resp.status), false); return; }
      toast(T("parental.ratingSet"));
      await loadParentalRatings();
    } catch (e) { toast(T("parental.ratingFailed"), false); }
  }

  /** 移除分级（DELETE；确认门；回落 fail-open 语义经文案明示）。 */
  async function parentalClearRating(domain, itemId) {
    const ok = await Dialog.confirm({ message: T("parental.clearRatingConfirm"), danger: true });
    if (!ok) return;
    try {
      const { resp, body } = await api("/api/parental/ratings/" + encodeURIComponent(domain) + "/" + encodeURIComponent(itemId), { method: "DELETE" });
      if (!resp.ok) { toast(errText(body, "parental.ratingFailed", resp.status), false); return; }
      toast(T("parental.ratingCleared"));
      await loadParentalRatings();
    } catch (e) { toast(T("parental.ratingFailed"), false); }
  }

  /* ===== 总装载 + 语言切换重绘 + ACTIONS 自注册 + 导出 ===== */

  async function loadParental() {
    await loadParentalChildren();
    await loadParentalPolicies();
    await loadParentalUsage();
    await loadParentalRatings();
    // LRN-10 L3：区块五学习督导（js/view-supervision.js；新文件批——本文件已 722/800 行，四口径 UI 超预算）
    if (HX.supervision && HX.supervision.loadSupervision) await HX.supervision.loadSupervision();
    // LRN-09：区块六成绩簿（js/view-supervision.js 同文件——295/800 行余量足，不新建文件）
    if (HX.supervision && HX.supervision.loadGradebook) await HX.supervision.loadGradebook();
  }

  document.addEventListener("hermitix:langchange", () => {
    if ((location.hash || "").indexOf("parental") < 0) return;
    loadParental();
  });

  /* ACTIONS 自注册（view-notifications 同款收口：处理体在本模块，shell.js ACTIONS 表零足迹） */
  if (HX.shell && HX.shell.ACTIONS) {
    HX.shell.ACTIONS["parental-reload"] = () => loadParental();
    HX.shell.ACTIONS["parental-add-child"] = () => parentalAddChild();
    HX.shell.ACTIONS["parental-save-policy"] = () => parentalSavePolicy();
    HX.shell.ACTIONS["parental-usage-query"] = () => loadParentalUsage();
    HX.shell.ACTIONS["parental-set-rating"] = () => parentalSetRating();
  }

  HX.parental = Object.assign(HX.parental || {}, {
    loadParental, loadParentalChildren, loadParentalPolicies, loadParentalUsage, loadParentalRatings,
    renderChildrenBox, renderPolicyBox, renderPolicyForm,
    renderParentalUsageRows, renderParentalRatingRows,
    parentalAddChild, parentalUnlinkChild, parentalSavePolicy, parentalSetPin,
    parentalSetRating, parentalClearRating,
  });
})();
