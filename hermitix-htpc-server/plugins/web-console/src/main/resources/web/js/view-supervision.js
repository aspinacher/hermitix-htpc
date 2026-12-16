/* ===== js/view-supervision.js — LRN-10 学习督导区块五（L2+L3 实施批 2026-12-16） =====
 * LRN-09 成绩簿区块六（实施批 2026-12-16）：默认最高口径+留痕+趋势（时间轴排序）——同文件落点
 * （本文件 295/800 行余量足，不新建文件/不改 ASSETS）；数据面=GET /api/learn/gradebook（同源复用
 * LRN-10 督导数据路径：作业最新版分+考试 bestScore；信封纪律 body.data.X；scoringCriteria 留痕展示）。
 * 设计「LRN-10-20督导投影设计-2026-12-16-分册2」§3/§5 契约（终稿）：
 * - 区块五「学习督导」落 #view-parental 末尾（同受众守护人/admin；动态 DOM 追加，index.html 视图标记零改动）；
 * - 偏差披露：view-parental.js 已 722/800 行（余 78），四口径 UI 超出该预算 → 按任务书新建视图文件 +
 *   接线（ConsoleResources ASSETS + index.html script 表 + app.js 别名，view-lms/view-parental 先例形态）；
 * - 数据面=GET /api/learn/supervision?childUserId=&from=&to=（L2 督导端点；信封纪律 body.data.X；
 *   错误 body.message 顶层如实呈现，G16 404 同口径）；
 * - 儿童选择器复用 family_child 在管基建（策略区块选择器预填 + usage 工具条同款形态）；
 * - 四口径呈现：时长按域日/课时完成度/作业状态（逾期标红=SC-L06 步6，服务端 overdue 标记）/
 *   考试 bestScore+尝试列表（bestScore=graded 最高口径，成绩簿聚合未决——前端仅呈现不聚合）；
 * - 状态标签复用 lms.g.status.* 与 lms.x.status.* 键面；not_submitted 新键；原生对话框 0（统一 Dialog/EmptyState）。
 * IIFE + window.HX 命名空间；全局别名由 app.js 引导层暴露（harness fns/probes 解析先例 COM-12 B4）。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  /* 视图状态：childUserId=当前查询儿童（工具条输入镜像）；from/to 由日期控件承载 */
  const STATE = { childUserId: "" };

  /* 作业四态+未提交 → i18n 键（复用 lms.g.status.* 面；not_submitted=督导口径新键） */
  const ASSIGNMENT_STATUS_KEYS = {
    draft: "lms.g.status.draft",
    submitted: "lms.g.status.submitted",
    graded: "lms.g.status.graded",
    returned: "lms.g.status.returned",
    not_submitted: "parental.supervision.notSubmitted",
  };
  /* 考试四态 → i18n 键（复用 lms.x.status.* 面） */
  const ATTEMPT_STATUS_KEYS = {
    in_progress: "lms.x.status.in_progress",
    submitted: "lms.x.status.submitted",
    graded: "lms.x.status.graded",
    expired: "lms.x.status.expired",
  };

  function isoDate(d) {
    const p = (x) => String(x).padStart(2, "0");
    return d.getFullYear() + "-" + p(d.getMonth() + 1) + "-" + p(d.getDate());
  }

  function numOr(v, def) {
    if (v == null || v === "") return def;
    const n = Number(v);
    return isFinite(n) ? n : def;
  }

  /** 错误文案：body.message 顶层（信封纪律）+ HTTP 状态（view-parental errText 同形）。 */
  function errText(body, fallbackKey, status) {
    const m = body && body.message;
    return (m != null && String(m) !== "" ? String(m) : T(fallbackKey)) + " (HTTP " + status + ")";
  }

  function statusText(map, status) {
    const key = status != null ? map[status] : null;
    return key ? T(key) : (status != null ? String(status) : "-");
  }

  /* ===== 区块容器：动态追加于 #view-parental 末尾（幂等；index.html 视图标记零改动） ===== */

  function ensureBlock() {
    let card = $("parentalSupervisionCard");
    if (card) return card;
    const view = $("view-parental");
    if (!view || typeof view.appendChild !== "function") return null;
    card = document.createElement("div");
    card.className = "card";
    card.id = "parentalSupervisionCard";
    const h2 = document.createElement("h2");
    h2.textContent = T("parental.supervision.title");
    const box = document.createElement("div");
    box.id = "parentalSupervisionBox";
    card.appendChild(h2);
    card.appendChild(box);
    view.appendChild(card);
    return card;
  }

  /* ===== 工具条（usage 工具条同款形态：儿童 + from/to + 查询） ===== */

  function buildToolbar(box) {
    const bar = document.createElement("div");
    bar.style.cssText = "display:flex;gap:8px;align-items:center;flex-wrap:wrap;margin-bottom:10px";
    const childIn = document.createElement("input");
    childIn.type = "text";
    childIn.id = "parentalSupervisionChild";
    childIn.placeholder = T("parental.supervision.childPlaceholder");
    childIn.style.width = "160px";
    /* 复用 family_child 在管基建：策略区块儿童选择器预填（同源在管列表） */
    const policySel = $("parentalPolicyChildSelect");
    childIn.value = STATE.childUserId || (policySel && policySel.value) || "";
    const today = new Date();
    const weekAgo = new Date(today.getTime() - 6 * 86400000);
    const fromLab = document.createElement("label");
    fromLab.textContent = T("parental.usageFrom") + " ";
    const fromIn = document.createElement("input");
    fromIn.type = "date";
    fromIn.id = "parentalSupervisionFrom";
    fromIn.value = isoDate(weekAgo);
    fromLab.appendChild(fromIn);
    const toLab = document.createElement("label");
    toLab.textContent = T("parental.usageTo") + " ";
    const toIn = document.createElement("input");
    toIn.type = "date";
    toIn.id = "parentalSupervisionTo";
    toIn.value = isoDate(today);
    toLab.appendChild(toIn);
    const qBtn = document.createElement("button");
    qBtn.type = "button";
    qBtn.className = "btn ghost btn-sm";
    qBtn.textContent = T("parental.supervision.query");
    qBtn.onclick = () => reloadSupervisionResult();
    bar.appendChild(childIn);
    bar.appendChild(fromLab);
    bar.appendChild(toLab);
    bar.appendChild(qBtn);
    box.appendChild(bar);
    const result = document.createElement("div");
    result.id = "parentalSupervisionResult";
    box.appendChild(result);
  }

  /** 区块五总装载（view-parental.loadParental 第五区块调用；langchange 随 loadParental 重绘）。 */
  async function loadSupervision() {
    ensureBlock();
    const box = $("parentalSupervisionBox");
    if (!box) return;
    if (!("childElementCount" in box) || !box.childElementCount) buildToolbar(box);
    await reloadSupervisionResult();
  }

  /** 结果区重载（查询按钮与总装载共用；G16 404 经 body.message 如实呈现）。 */
  async function reloadSupervisionResult() {
    const result = $("parentalSupervisionResult");
    if (!result) return;
    const childIn = $("parentalSupervisionChild");
    const childUserId = String((childIn && childIn.value) || "").trim();
    STATE.childUserId = childUserId;
    if (!childUserId) { EmptyState.show(result, { text: T("parental.usageNeedChild") }); return; }
    const fromIn = $("parentalSupervisionFrom");
    const toIn = $("parentalSupervisionTo");
    const qs = "childUserId=" + encodeURIComponent(childUserId) +
      "&from=" + encodeURIComponent(String((fromIn && fromIn.value) || "")) +
      "&to=" + encodeURIComponent(String((toIn && toIn.value) || ""));
    let data = null;
    try {
      const { resp, body } = await api("/api/learn/supervision?" + qs);
      if (resp.ok) data = (body && body.data) || {};
      else { EmptyState.show(result, { text: errText(body, "parental.loadFailed", resp.status) }); return; }
    } catch (e) { EmptyState.show(result, { text: T("parental.loadFailed") }); return; }
    renderSupervisionPanels(data, result);
  }

  /* ===== 渲染（hostile 安全：null/缺字段/空集降级；探针入口） ===== */

  /** 四口径面板总渲染（usage/lessons/assignments/exams；单面板降级不拖垮整块）。 */
  function renderSupervisionPanels(data, box) {
    const target = box || $("parentalSupervisionResult") || document.createElement("div");
    target.innerHTML = "";
    const d = (data && typeof data === "object") ? data : {};
    renderSupervisionUsage(d.usage, target);
    renderSupervisionLessons(d.lessons, target);
    renderSupervisionAssignments(d.assignments, target);
    renderSupervisionExams(d.exams, target);
    return target;
  }

  function panel(titleText) {
    const sec = document.createElement("div");
    sec.style.margin = "12px 0";
    const h3 = document.createElement("h3");
    h3.textContent = titleText;
    h3.style.cssText = "margin:0 0 6px;font-size:14px";
    sec.appendChild(h3);
    return sec;
  }

  /** 简表（headers×rows；单元格=字符串或 {text,red}；textContent 安全；空集→EmptyState）。 */
  function mkTable(host, headers, rows, emptyText) {
    if (!rows.length) { host.appendChild(EmptyState.node({ text: emptyText })); return; }
    const wrap = document.createElement("div");
    wrap.className = "table-wrap";
    const table = document.createElement("table");
    const thead = document.createElement("thead");
    const hr = document.createElement("tr");
    headers.forEach(h => { const th = document.createElement("th"); th.textContent = h; hr.appendChild(th); });
    thead.appendChild(hr);
    table.appendChild(thead);
    const tbody = document.createElement("tbody");
    rows.forEach(cells => {
      const tr = document.createElement("tr");
      cells.forEach(cell => {
        const td = document.createElement("td");
        const obj = (cell && typeof cell === "object") ? cell : { text: cell };
        td.textContent = obj.text != null ? String(obj.text) : "-";
        if (obj.red === true) td.style.color = "#d4380d"; /* 逾期标红（SC-L06 步6） */
        tr.appendChild(td);
      });
      tbody.appendChild(tr);
    });
    table.appendChild(tbody);
    wrap.appendChild(table);
    host.appendChild(wrap);
  }

  /** 口径①时长：总秒数 + 按日（learn 域；服务端已过滤 domain=learn）。 */
  function renderSupervisionUsage(usage, host) {
    const u = (usage && typeof usage === "object") ? usage : {};
    const sec = panel(T("parental.supervision.usageTitle") + " · " + T("parental.supervision.usageTotal") + " " + numOr(u.totalSeconds, 0) + "s");
    const days = (Array.isArray(u.days) ? u.days : []).filter(x => x && typeof x === "object");
    const rows = days.map(d => [d.date != null ? String(d.date) : "-", numOr(d.seconds, 0)]);
    mkTable(sec, [T("parental.date"), T("parental.seconds")], rows, T("parental.supervision.empty"));
    host.appendChild(sec);
  }

  /** 口径②课时：课程行 completedLessons/totalLessons + progressPercent。 */
  function renderSupervisionLessons(lessons, host) {
    const l = (lessons && typeof lessons === "object") ? lessons : {};
    const items = (Array.isArray(l.items) ? l.items : []).filter(x => x && typeof x === "object");
    const sec = panel(T("parental.supervision.lessonsTitle") + " · " + T("parental.supervision.lessonsCount").replace("{n}", String(numOr(l.totalCompleted, 0))));
    const rows = items.map(x => [
      x.title != null ? String(x.title) : "-",
      numOr(x.completedLessons, 0) + "/" + numOr(x.totalLessons, 0),
      numOr(x.progressPercent, 0) + "%",
    ]);
    mkTable(sec, [T("parental.supervision.course"), T("parental.supervision.completedColumn"), T("parental.supervision.progress")],
      rows, T("parental.supervision.empty"));
    host.appendChild(sec);
  }

  /** 口径③作业：计数 chips（submitted/graded/notSubmitted/overdue）+ 明细表（逾期标红）。 */
  function renderSupervisionAssignments(assignments, host) {
    const a = (assignments && typeof assignments === "object") ? assignments : {};
    const items = (Array.isArray(a.items) ? a.items : []).filter(x => x && typeof x === "object");
    const counts = (a.counts && typeof a.counts === "object") ? a.counts : {};
    const sec = panel(T("lms.assignments") + " · " + T("parental.supervision.assignmentsCount").replace("{n}", String(items.length)));
    const chips = document.createElement("div");
    chips.className = "msg";
    chips.style.marginBottom = "6px";
    chips.textContent = [
      T("lms.g.status.submitted") + " " + numOr(counts.submitted, 0),
      T("lms.g.status.graded") + " " + numOr(counts.graded, 0),
      T("parental.supervision.notSubmitted") + " " + numOr(counts.notSubmitted, 0),
    ].join(" · ");
    sec.appendChild(chips);
    const overdueN = numOr(counts.overdue, 0);
    if (overdueN > 0) {
      const overdueBar = document.createElement("div");
      overdueBar.className = "msg";
      overdueBar.style.cssText = "margin-bottom:6px;color:#d4380d";
      overdueBar.textContent = T("parental.supervision.overdue") + " × " + String(overdueN);
      sec.appendChild(overdueBar);
    }
    const rows = items.map(x => {
      const score = x.score != null ? String(x.score) + (x.maxScore != null ? "/" + String(x.maxScore) : "") : "-";
      return [
        x.title != null ? String(x.title) : "-",
        x.dueAt ? relTime(x.dueAt) : "-",
        statusText(ASSIGNMENT_STATUS_KEYS, x.status),
        score,
        x.overdue === true ? { text: T("parental.supervision.overdue"), red: true } : "-",
      ];
    });
    mkTable(sec, [T("lms.assignments"), T("parental.supervision.dueAt"),
      T("parental.status"), T("lms.g.score"), T("parental.supervision.overdue")],
      rows, T("parental.supervision.empty"));
    host.appendChild(sec);
  }

  /** 口径④考试：bestScore（graded 最高）+ 尝试列表（attemptNo/状态/分数）。 */
  function renderSupervisionExams(exams, host) {
    const x = (exams && typeof exams === "object") ? exams : {};
    const items = (Array.isArray(x.items) ? x.items : []).filter(y => y && typeof y === "object");
    const sec = panel(T("lms.exams"));
    const rows = items.map(item => {
      const attempts = (Array.isArray(item.attempts) ? item.attempts : []).filter(y => y && typeof y === "object");
      const attemptText = attempts.length ? attempts.map(y =>
        T("parental.supervision.attemptNo") + String(numOr(y.attemptNo, 0)) + " " +
        statusText(ATTEMPT_STATUS_KEYS, y.status) + (y.score != null ? " " + String(y.score) : "")
      ).join(" · ") : "-";
      return [
        item.title != null ? String(item.title) : "-",
        item.bestScore != null ? String(item.bestScore) : "-",
        attemptText,
      ];
    });
    mkTable(sec, [T("lms.exams"), T("parental.supervision.bestScore"), T("parental.supervision.attempts")],
      rows, T("parental.supervision.empty"));
    host.appendChild(sec);
  }


  /* ===== LRN-09 成绩簿（区块六）：默认最高口径+留痕+趋势（时间轴排序） ===== */

  /** 区块容器：动态追加于 #view-parental 末尾（区块五之后；幂等；index.html 视图标记零改动）。 */
  function ensureGradebookBlock() {
    let card = $("parentalGradebookCard");
    if (card) return card;
    const view = $("view-parental");
    if (!view || typeof view.appendChild !== "function") return null;
    card = document.createElement("div");
    card.className = "card";
    card.id = "parentalGradebookCard";
    const h2 = document.createElement("h2");
    h2.textContent = T("parental.gradebook.title");
    const box = document.createElement("div");
    box.id = "parentalGradebookBox";
    card.appendChild(h2);
    card.appendChild(box);
    view.appendChild(card);
    return card;
  }

  /* 工具条（督导工具条同款形态：儿童+from/to+查询；儿童选择器复用 family_child 在管基建预填） */
  function buildGradebookToolbar(box) {
    const bar = document.createElement("div");
    bar.style.cssText = "display:flex;gap:8px;align-items:center;flex-wrap:wrap;margin-bottom:10px";
    const childIn = document.createElement("input");
    childIn.type = "text";
    childIn.id = "parentalGradebookChild";
    childIn.placeholder = T("parental.supervision.childPlaceholder");
    childIn.style.width = "160px";
    const policySel = $("parentalPolicyChildSelect");
    childIn.value = STATE.childUserId || (policySel && policySel.value) || "";
    const today = new Date();
    const weekAgo = new Date(today.getTime() - 6 * 86400000);
    const fromLab = document.createElement("label");
    fromLab.textContent = T("parental.usageFrom") + " ";
    const fromIn = document.createElement("input");
    fromIn.type = "date";
    fromIn.id = "parentalGradebookFrom";
    fromIn.value = isoDate(weekAgo);
    fromLab.appendChild(fromIn);
    const toLab = document.createElement("label");
    toLab.textContent = T("parental.usageTo") + " ";
    const toIn = document.createElement("input");
    toIn.type = "date";
    toIn.id = "parentalGradebookTo";
    toIn.value = isoDate(today);
    toLab.appendChild(toIn);
    const qBtn = document.createElement("button");
    qBtn.type = "button";
    qBtn.className = "btn ghost btn-sm";
    qBtn.textContent = T("parental.supervision.query");
    qBtn.onclick = () => reloadGradebookResult();
    bar.appendChild(childIn);
    bar.appendChild(fromLab);
    bar.appendChild(toLab);
    bar.appendChild(qBtn);
    box.appendChild(bar);
    const result = document.createElement("div");
    result.id = "parentalGradebookResult";
    box.appendChild(result);
  }

  /** 区块六总装载（view-parental.loadParental 第六区块调用；langchange 随 loadParental 重绘）。 */
  async function loadGradebook() {
    ensureGradebookBlock();
    const box = $("parentalGradebookBox");
    if (!box) return;
    if (!("childElementCount" in box) || !box.childElementCount) buildGradebookToolbar(box);
    await reloadGradebookResult();
  }

  /** 结果区重载（查询按钮与总装载共用；G16 404 经 body.message 如实呈现）。 */
  async function reloadGradebookResult() {
    const result = $("parentalGradebookResult");
    if (!result) return;
    const childIn = $("parentalGradebookChild");
    const childUserId = String((childIn && childIn.value) || "").trim();
    STATE.childUserId = childUserId;
    if (!childUserId) { EmptyState.show(result, { text: T("parental.usageNeedChild") }); return; }
    const fromIn = $("parentalGradebookFrom");
    const toIn = $("parentalGradebookTo");
    const qs = "childUserId=" + encodeURIComponent(childUserId) +
      "&from=" + encodeURIComponent(String((fromIn && fromIn.value) || "")) +
      "&to=" + encodeURIComponent(String((toIn && toIn.value) || ""));
    let data = null;
    try {
      const { resp, body } = await api("/api/learn/gradebook?" + qs);
      if (resp.ok) data = (body && body.data) || {};
      else { EmptyState.show(result, { text: errText(body, "parental.loadFailed", resp.status) }); return; }
    } catch (e) { EmptyState.show(result, { text: T("parental.loadFailed") }); return; }
    renderGradebookPanels(data, result);
  }

  /* ===== 渲染（hostile 安全：null/缺字段/空集降级；探针入口） ===== */

  /** 成绩簿总渲染（scoringCriteria 留痕 chip+逐课程面板+合计；单课程降级不拖垮整块）。 */
  function renderGradebookPanels(data, box) {
    const target = box || $("parentalGradebookResult") || document.createElement("div");
    target.innerHTML = "";
    const d = (data && typeof data === "object") ? data : {};
    /* 计分口径留痕展示（scoringCriteria="highest" 默认最高；产品可配其他口径时此处如实呈现） */
    const criteria = document.createElement("div");
    criteria.className = "msg";
    criteria.style.marginBottom = "8px";
    criteria.textContent = T("parental.gradebook.scoringCriteria") + ": " +
      (d.scoringCriteria === "highest" ? T("parental.gradebook.highest") : String(d.scoringCriteria || "-"));
    target.appendChild(criteria);
    const courses = (Array.isArray(d.courses) ? d.courses : []).filter(x => x && typeof x === "object");
    if (!courses.length) {
      target.appendChild(EmptyState.node({ text: T("parental.gradebook.empty") }));
    } else {
      courses.forEach(c => renderGradebookCourse(c, target));
    }
    renderGradebookTotals(d.totals, target);
    return target;
  }

  /** 单课程面板：作业表+考试表+趋势（时间轴排序；服务端已排序，前端如实呈现）。 */
  function renderGradebookCourse(course, host) {
    const c = (course && typeof course === "object") ? course : {};
    const sec = panel(c.title != null ? String(c.title) : (c.courseId != null ? String(c.courseId) : "-"));
    const assignments = (Array.isArray(c.assignments) ? c.assignments : []).filter(x => x && typeof x === "object");
    const aSec = document.createElement("div");
    aSec.style.margin = "6px 0";
    const aTitle = document.createElement("h4");
    aTitle.textContent = T("parental.gradebook.assignmentsTitle") + " · " +
      T("parental.gradebook.assignmentCount").replace("{n}", String(assignments.length));
    aTitle.style.cssText = "margin:0 0 4px;font-size:13px";
    aSec.appendChild(aTitle);
    const aRows = assignments.map(x => [
      x.title != null ? String(x.title) : "-",
      statusText(ASSIGNMENT_STATUS_KEYS, x.status),
      x.score != null ? String(x.score) + (x.maxScore != null ? "/" + String(x.maxScore) : "") : "-",
      x.submittedAt ? relTime(x.submittedAt) : "-",
      x.gradedAt ? relTime(x.gradedAt) : "-",
    ]);
    mkTable(aSec, [T("lms.assignments"), T("parental.status"), T("lms.g.score"),
      T("parental.gradebook.submittedAt"), T("parental.gradebook.gradedAt")],
      aRows, T("parental.gradebook.empty"));
    sec.appendChild(aSec);

    const exams = (Array.isArray(c.exams) ? c.exams : []).filter(x => x && typeof x === "object");
    const xSec = document.createElement("div");
    xSec.style.margin = "6px 0";
    const xTitle = document.createElement("h4");
    xTitle.textContent = T("parental.gradebook.examsTitle") + " · " +
      T("parental.gradebook.examCount").replace("{n}", String(exams.length));
    xTitle.style.cssText = "margin:0 0 4px;font-size:13px";
    xSec.appendChild(xTitle);
    const xRows = exams.map(x => [
      x.title != null ? String(x.title) : "-",
      x.bestScore != null ? String(x.bestScore) : "-",
      numOr(x.attemptsCount, 0),
      x.gradedAt ? relTime(x.gradedAt) : "-",
    ]);
    mkTable(xSec, [T("lms.exams"), T("parental.supervision.bestScore"),
      T("parental.gradebook.attemptsCount"), T("parental.gradebook.gradedAt")],
      xRows, T("parental.gradebook.empty"));
    sec.appendChild(xSec);

    renderGradebookTrend(c.trend, sec);
    host.appendChild(sec);
  }

  /** 趋势（按时间排序）：时间·类型·项目·得分（服务端已按时间轴升序；hostile 降级空集）。 */
  function renderGradebookTrend(trend, host) {
    const sec = document.createElement("div");
    sec.style.margin = "6px 0";
    const items = (Array.isArray(trend) ? trend : []).filter(x => x && typeof x === "object");
    const h = document.createElement("h4");
    h.textContent = T("parental.gradebook.trendTitle") + " · " +
      T("parental.gradebook.trendCount").replace("{n}", String(items.length));
    h.style.cssText = "margin:0 0 4px;font-size:13px";
    sec.appendChild(h);
    const rows = items.map(x => {
      const kindKey = x.kind === "exam" ? "parental.gradebook.kindExam" : "parental.gradebook.kindAssignment";
      return [
        x.at ? relTime(x.at) : (x.date != null ? String(x.date) : "-"),
        T(kindKey),
        x.title != null ? String(x.title) : "-",
        x.score != null ? String(x.score) : "-",
      ];
    });
    mkTable(sec, [T("parental.gradebook.time"), T("parental.gradebook.kind"),
      T("parental.gradebook.item"), T("lms.g.score")],
      rows, T("parental.gradebook.trendEmpty"));
    host.appendChild(sec);
  }

  /** 合计 chips（计数+均值；均值=已呈现得分的描述统计，服务端一位小数）。 */
  function renderGradebookTotals(totals, host) {
    const t = (totals && typeof totals === "object") ? totals : {};
    const sec = panel(T("parental.gradebook.totalsTitle"));
    const chips = document.createElement("div");
    chips.className = "msg";
    chips.textContent = [
      T("parental.gradebook.assignmentCount").replace("{n}", String(numOr(t.assignments, 0))),
      T("parental.gradebook.gradedAssignmentsLabel") + " " + numOr(t.gradedAssignments, 0),
      T("parental.gradebook.examCount").replace("{n}", String(numOr(t.exams, 0))),
      T("parental.gradebook.gradedExamsLabel") + " " + numOr(t.gradedExams, 0),
      T("parental.gradebook.avgAssignmentScore") + " " + (t.avgAssignmentScore != null ? String(t.avgAssignmentScore) : "-"),
      T("parental.gradebook.avgExamBestScore") + " " + (t.avgExamBestScore != null ? String(t.avgExamBestScore) : "-"),
    ].join(" · ");
    sec.appendChild(chips);
    host.appendChild(sec);
  }
  HX.supervision = Object.assign(HX.supervision || {}, {
    loadSupervision, reloadSupervisionResult, renderSupervisionPanels,
    renderSupervisionUsage, renderSupervisionLessons, renderSupervisionAssignments, renderSupervisionExams,
    // LRN-09 成绩簿（区块六；同文件落点——295/800 行余量足，不新建文件/不改 ASSETS）
    loadGradebook, reloadGradebookResult, renderGradebookPanels,
    renderGradebookCourse, renderGradebookTrend, renderGradebookTotals,
  });
})();
