/* ===== js/view-lms.js — G6 LMS · B5 学习域第四子导航「课程」 =====
 * 蓝图：LMS主体契约设计-2026-12-16-分册1 §5 前端契约 + §3 API 契约（B2/B3 已交付端点族实读：LmsCourseEndpoints/
 * LmsEnrollmentEndpoints/LmsMemberEndpoints/LmsAssignmentEndpoints/LmsExamEndpoints）。
 * 范围：课程列表（q/status 过滤 + limit/offset 翻页；LRN-01 课程卡 totalLessons/completedLessons/progressPercent）
 * + 课程详情（大纲树 chapters 嵌套 lessons，LRN-03 + 课时三态进度 PUT /lessons/{id}/progress，LRN-05 + 报名/退订
 * + 属主 编辑/发布（422 missing[] 提示）/归档/软删 + 成员管理 role teacher|student）+ 作业/考试入口（课程域列表
 * + 基础文本提交；提交历史/批改与考试尝试深度交互登记后续批）。
 * 信封纪律（fe-fm 教训）：api() 返回 body={code,message,data}——数据字段一律 body.data.X；错误消息信封顶层 body.message。
 * 分页={items,limit,offset}（无 total → 按返回 items 长度判翻页）。
 * 接线：动态 DOM——子导航按钮/面板全部动态生成（index.html 结构不变，仅 script 表追加一行，com05-frontend 先例）；
 * LEARN_SUB_CFG 由 domain-learn.js 导出：面板注册 push(["learnLms","lms"]) + onShow lms 分支挂 HX.lms.onShow。
 * render-harness：fns=loadLmsCourses/openLmsCourse；probes=openLmsCourse(arg)/renderLmsOutline/renderLmsCourseCard。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM）；行内直连事件，不改 app.js 别名表。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  const PAGE_SIZE = 20;
  const VIS_KEYS = ["private", "family", "shared"];
  const KIND_KEYS = ["reading", "video", "audio", "quiz", "assignment", "exam", "external"];
  const SUB_KEYS = ["text", "file", "url", "none"];
  const PROG_KEYS = ["not_started", "in_progress", "completed"];
  const STATUS_KEYS = ["draft", "published", "archived"];
  const LMS_STATE = { q: "", status: "", offset: 0, items: [] };
  let LMS_MODE = "list";
  let LMS_DETAIL = null;
  let ME_ID = "";

  /* ===== 工具 ===== */
  function lmsEl(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }
  function lmsI18n(el, key) { el.setAttribute("data-i18n", key); return el; }
  function lmsPill(text, ok) { return lmsEl("span", "pill" + (ok ? " ok" : ""), text); }
  function lmsMetaSpan(text) { return lmsEl("span", "cat-cnt", text); }
  function lmsBtn(label, cls, fn) {
    const b = lmsEl("button", "btn" + (cls ? " " + cls : "") + " btn-sm", label);
    b.type = "button";
    b.onclick = fn;
    return b;
  }
  function lmsFmt(iso) { return String(iso == null ? "" : iso).replace("T", " ").slice(0, 16) || "-"; }
  function lmsSetMsg(text) { const el = $("lmsMsg"); if (el) el.textContent = text || ""; }
  function lmsErrText(body, fallbackKey, status) { return ((body && body.message) || T(fallbackKey)) + " (HTTP " + status + ")"; }
  function lmsInList(keys, v) { return keys.indexOf(String(v == null ? "" : v)) >= 0; }
  function lmsStatusPill(status) {
    return lmsInList(STATUS_KEYS, status) ? lmsPill(T("lms.status." + status), status === "published") : null;
  }
  function lmsVisibilityPill(vis) { return lmsInList(VIS_KEYS, vis) ? lmsPill(T("lms.visibility." + vis), false) : null; }
  function lmsKindLabel(k) { return lmsInList(KIND_KEYS, k) ? T("lms.kind." + k) : (String(k == null ? "" : k) || "-"); }
  function lmsSubLabel(t) { return lmsInList(SUB_KEYS, t) ? T("lms.sub." + t) : (String(t == null ? "" : t) || "-"); }
  function lmsRoleLabel(r) { return (r === "teacher" || r === "student") ? T("lms.role." + r) : (String(r == null ? "" : r) || "-"); }

  async function lmsMe() {
    if (ME_ID) return ME_ID;
    try {
      const r = await api("/api/auth/me");
      if (r.resp.ok) {
        const d = r.body.data || r.body || {};
        const u = d.user || d;
        ME_ID = String(u.userId != null ? u.userId : (u.id != null ? u.id : ""));
      }
    } catch (e) { /* auth/me 失败不阻断浏览（属主操作隐藏） */ }
    return ME_ID;
  }

  /* ===== 子导航接线（动态 DOM，同 ensureLearnShareUI 形态；守卫幂等，harness stub 环境安全空转） ===== */
  function ensureLmsUI() {
    const sub = $("learnSubnav");
    if (sub && typeof sub.appendChild === "function" && !$("learnSubnavLms")) {
      const b = lmsEl("button", null, T("lms.title"));
      b.id = "learnSubnavLms";
      b.type = "button";
      b.setAttribute("data-act", "sub");
      b.setAttribute("data-domain", "learn");
      b.setAttribute("data-view", "lms");
      lmsI18n(b, "lms.title");
      sub.appendChild(b);
    }
    const cfg = HX.learn && HX.learn.LEARN_SUB_CFG;
    if (cfg && Array.isArray(cfg.panels) && !cfg.panels.some(p => p[1] === "lms")) cfg.panels.push(["learnLms", "lms"]);
    const view = $("view-learn");
    if (!view || typeof view.appendChild !== "function" || $("learnLms")) return;
    const panel = lmsEl("div", "hide");
    panel.id = "learnLms";
    const head = lmsEl("div", "page-head");
    head.appendChild(lmsI18n(lmsEl("h1", null, T("lms.title")), "lms.title"));
    head.appendChild(lmsI18n(lmsEl("div", "desc", T("lms.desc")), "lms.desc"));
    const actions = lmsEl("div", "page-actions");
    const search = lmsEl("input");
    search.id = "lmsSearch";
    search.type = "search";
    search.style.width = "220px";
    search.setAttribute("aria-label", T("lms.searchPlaceholder"));
    search.setAttribute("placeholder", T("lms.searchPlaceholder"));
    search.setAttribute("data-i18n-attr", "placeholder:lms.searchPlaceholder");
    actions.appendChild(search);
    const sel = lmsEl("select");
    sel.id = "lmsStatusFilter";
    sel.setAttribute("aria-label", T("lms.statusAll"));
    [["", "lms.statusAll"], ["draft", "lms.status.draft"], ["published", "lms.status.published"], ["archived", "lms.status.archived"]].forEach(o => {
      const op = lmsEl("option", null, T(o[1]));
      op.value = o[0];
      lmsI18n(op, o[1]);
      sel.appendChild(op);
    });
    actions.appendChild(sel);
    const refreshBtn = lmsBtn(T("刷新"), "ghost", () => {
      if (LMS_MODE === "detail" && LMS_DETAIL && LMS_DETAIL.course) openLmsCourse(LMS_DETAIL.course.id);
      else loadLmsCourses();
    });
    refreshBtn.id = "lmsRefreshBtn";
    lmsI18n(refreshBtn, "刷新");
    actions.appendChild(refreshBtn);
    const createBtn = lmsBtn(T("lms.newCourse"), "", () => { openLmsCourseForm(null); });
    createBtn.id = "lmsCreateBtn";
    lmsI18n(createBtn, "lms.newCourse");
    actions.appendChild(createBtn);
    head.appendChild(actions);
    panel.appendChild(head);
    const msg = lmsEl("div", "msg");
    msg.id = "lmsMsg";
    panel.appendChild(msg);
    const listWrap = lmsEl("div");
    listWrap.id = "lmsListWrap";
    const list = lmsEl("div");
    list.id = "lmsList";
    listWrap.appendChild(list);
    const pagerBar = lmsEl("div", "form-row");
    pagerBar.id = "lmsPagerBar";
    listWrap.appendChild(pagerBar);
    panel.appendChild(listWrap);
    const detailWrap = lmsEl("div", "hide");
    detailWrap.id = "lmsDetailWrap";
    panel.appendChild(detailWrap);
    view.appendChild(panel);
    const doSearch = () => { LMS_STATE.q = String(search.value || "").trim(); LMS_STATE.offset = 0; loadLmsCourses(); };
    search.addEventListener("keydown", (ev) => { if (ev.key === "Enter") doSearch(); });
    search.addEventListener("change", doSearch);
    sel.addEventListener("change", () => { LMS_STATE.status = String(sel.value || ""); LMS_STATE.offset = 0; loadLmsCourses(); });
  }

  /* ===== 课程列表（GET /api/learn/courses；信封 body.data.{items,limit,offset}） ===== */
  async function loadLmsCourses() {
    ensureLmsUI();
    const box = $("lmsList");
    if (!box) return;
    lmsSetMsg("");
    box.innerHTML = "";
    box.appendChild(EmptyState.node({ text: T("加载中…") }));
    let data = null;
    let errMsg = "";
    try {
      const url = "/api/learn/courses?limit=" + PAGE_SIZE + "&offset=" + LMS_STATE.offset +
        "&q=" + encodeURIComponent(LMS_STATE.q || "") + "&status=" + encodeURIComponent(LMS_STATE.status || "");
      const { resp, body } = await api(url);
      if (resp.ok) data = (body && body.data) || {};
      else errMsg = lmsErrText(body, "lms.loadFailed", resp.status);
    } catch (e) { errMsg = T("lms.loadFailed"); }
    box.innerHTML = "";
    if (!data) {
      failMsg(box, errMsg || T("lms.loadFailed"), () => { loadLmsCourses(); });
      renderLmsPager(0);
      return;
    }
    const items = Array.isArray(data.items) ? data.items : [];
    LMS_STATE.items = items;
    if (!items.length) {
      EmptyState.show(box, { text: T("lms.empty"), action: { label: T("lms.newCourse"), onAct: () => { openLmsCourseForm(null); } } });
      renderLmsPager(0);
      return;
    }
    items.forEach(c => { box.appendChild(renderLmsCourseCard(c)); });
    renderLmsPager(items.length);
  }

  function renderLmsPager(n) {
    const bar = $("lmsPagerBar");
    if (!bar) return;
    bar.innerHTML = "";
    const prev = mkGhostSm(T("上一页"), () => { LMS_STATE.offset = Math.max(0, LMS_STATE.offset - PAGE_SIZE); loadLmsCourses(); });
    prev.disabled = LMS_STATE.offset <= 0;
    const info = lmsEl("span", "msg", T("已加载 ") + n + T(" 条"));
    const next = mkGhostSm(T("下一页"), () => { LMS_STATE.offset += PAGE_SIZE; loadLmsCourses(); });
    next.disabled = n < PAGE_SIZE;
    bar.appendChild(prev);
    bar.appendChild(info);
    bar.appendChild(next);
  }

  /* 课程卡（LRN-01：总课时 + 完成%；hostile 字面量安全——probe 覆盖 null 字段类） */
  function renderLmsCourseCard(c) {
    c = c || {};
    const card = lmsEl("div", "card");
    const head = lmsEl("div", "form-row");
    head.appendChild(lmsEl("b", null, String(c.title == null ? "-" : c.title)));
    const stPill = lmsStatusPill(c.status);
    if (stPill) head.appendChild(stPill);
    const visPill = lmsVisibilityPill(c.visibility);
    if (visPill) head.appendChild(visPill);
    card.appendChild(head);
    if (c.subtitle) card.appendChild(lmsMetaSpan(String(c.subtitle)));
    const total = Number(c.totalLessons) || 0;
    const done = Number(c.completedLessons) || 0;
    const metaBits = [];
    if (c.subject) metaBits.push(T("lms.metaSubject") + ": " + String(c.subject));
    if (c.gradeLevel) metaBits.push(T("lms.metaGrade") + ": " + String(c.gradeLevel));
    metaBits.push(T("lms.lessonsCompleted") + ": " + done + " / " + total);
    card.appendChild(lmsEl("div", "cat-cnt", metaBits.join(" · ")));
    const pct = Math.max(0, Math.min(100, Number(c.progressPercent) || 0));
    const pctRow = lmsEl("div");
    pctRow.style.cssText = "display:flex;align-items:center;gap:8px;margin-top:6px";
    const bar = lmsEl("span", "mini-bar");
    const fill = lmsEl("span", "fill");
    fill.style.width = pct + "%";
    bar.appendChild(fill);
    pctRow.appendChild(bar);
    pctRow.appendChild(lmsEl("span", "msg", T("lms.progress") + " " + pct + "%"));
    card.appendChild(pctRow);
    const ops = lmsEl("div", "form-row");
    ops.style.marginTop = "8px";
    const openBtn = lmsBtn(T("查看"), "ghost", () => { openLmsCourse(c.id); });
    lmsI18n(openBtn, "查看");
    ops.appendChild(openBtn);
    card.appendChild(ops);
    return card;
  }

  /* ===== 课程详情（大纲树 + 课时进度 + 报名/属主操作 + 作业/考试入口） ===== */
  async function openLmsCourse(id) {
    ensureLmsUI();
    if (!id) {
      const first = LMS_STATE.items[0];
      id = first && first.id != null ? String(first.id) : "";
    }
    if (!id) return;
    const me = await lmsMe();
    const d1 = await api("/api/learn/courses/" + encodeURIComponent(id));
    if (!d1.resp.ok) {
      toast(lmsErrText(d1.body, "lms.detailFailed", d1.resp.status), false);
      return;
    }
    const course = (d1.body && d1.body.data) || {};
    const chapters = Array.isArray(course.chapters) ? course.chapters : [];
    const progressMap = {};
    try {
      const p = await api("/api/learn/progress?courseId=" + encodeURIComponent(id));
      if (p.resp.ok) {
        const rows = (p.body && p.body.data && Array.isArray(p.body.data.items)) ? p.body.data.items : [];
        rows.forEach(x => { if (x && x.lessonId != null) progressMap[String(x.lessonId)] = String(x.status || "not_started"); });
      }
    } catch (e) { /* 未报名 404 → 空进度表（进度控件隐藏） */ }
    let enrollment = null;
    try {
      const en = await api("/api/learn/enrollments?courseId=" + encodeURIComponent(id));
      if (en.resp.ok) {
        const rows = (en.body && en.body.data && Array.isArray(en.body.data.items)) ? en.body.data.items : [];
        enrollment = rows.find(x => x && String(x.userId) === String(me)) || null;
      }
    } catch (e) { /* 报名查询失败按未报名处理 */ }
    let assignments = [];
    let exams = [];
    try {
      const asg = await api("/api/learn/assignments?courseId=" + encodeURIComponent(id));
      if (asg.resp.ok && asg.body && asg.body.data && Array.isArray(asg.body.data.items)) assignments = asg.body.data.items;
    } catch (e) { /* 入口列表降级空 */ }
    try {
      const exm = await api("/api/learn/exams?courseId=" + encodeURIComponent(id));
      if (exm.resp.ok && exm.body && exm.body.data && Array.isArray(exm.body.data.items)) exams = exm.body.data.items;
    } catch (e) { /* 入口列表降级空 */ }
    LMS_DETAIL = { course, chapters, progressMap, enrollment, me, assignments, exams };
    renderLmsDetail();
  }

  function closeLmsDetail() {
    LMS_MODE = "list";
    LMS_DETAIL = null;
    const wrap = $("lmsDetailWrap");
    const listWrap = $("lmsListWrap");
    if (wrap) { wrap.classList.add("hide"); wrap.innerHTML = ""; }
    if (listWrap) listWrap.classList.remove("hide");
  }

  function renderLmsDetail() {
    const d = LMS_DETAIL;
    const wrap = $("lmsDetailWrap");
    const listWrap = $("lmsListWrap");
    if (!wrap || !d || !d.course) return;
    LMS_MODE = "detail";
    if (listWrap) listWrap.classList.add("hide");
    wrap.classList.remove("hide");
    wrap.innerHTML = "";
    const course = d.course || {};
    const me = String(d.me || "");
    const isOwner = !!me && String(course.ownerUserId == null ? "" : course.ownerUserId) === me;
    const enrolled = !!d.enrollment && String(d.enrollment.status || "") !== "dropped";
    const head = lmsEl("div", "page-head");
    const backRow = lmsEl("div", "form-row");
    const backBtn = lmsBtn(T("lms.back"), "ghost", () => { closeLmsDetail(); });
    lmsI18n(backBtn, "lms.back");
    backRow.appendChild(backBtn);
    head.appendChild(backRow);
    head.appendChild(lmsEl("h1", null, String(course.title == null ? "-" : course.title)));
    head.appendChild(lmsEl("div", "desc", String(course.description == null ? (course.subtitle == null ? "" : course.subtitle) : course.description)));
    const actions = lmsEl("div", "page-actions");
    if (isOwner) {
      const editBtn = lmsBtn(T("编辑"), "ghost", () => { openLmsCourseForm(course); });
      lmsI18n(editBtn, "编辑");
      actions.appendChild(editBtn);
      if (String(course.status || "") !== "published") {
        const pubBtn = lmsBtn(T("lms.publish"), "", () => { publishLmsCourse(String(course.id || "")); });
        lmsI18n(pubBtn, "lms.publish");
        actions.appendChild(pubBtn);
      }
      if (String(course.status || "") !== "archived") {
        const arcBtn = lmsBtn(T("lms.archive"), "ghost", () => { archiveLmsCourse(String(course.id || "")); });
        lmsI18n(arcBtn, "lms.archive");
        actions.appendChild(arcBtn);
      }
      const delBtn = lmsBtn(T("删除"), "danger", () => { deleteLmsCourse(course); });
      lmsI18n(delBtn, "删除");
      actions.appendChild(delBtn);
      const memBtn = lmsBtn(T("lms.members"), "ghost", () => { openLmsMembers(String(course.id || ""), course.title); });
      lmsI18n(memBtn, "lms.members");
      actions.appendChild(memBtn);
      /* 2026-12-16 G6 B5b：结构编辑入口（属主）——章节/课时/资源 CRUD（HX.lmsEdit 新视图文件）。 */
      const structBtn = lmsBtn(T("lms.e.editStructure"), "", () => { if (HX.lmsEdit) HX.lmsEdit.openLmsStructure(String(course.id || "")); });
      lmsI18n(structBtn, "lms.e.editStructure");
      actions.appendChild(structBtn);
    } else if (enrolled) {
      const dropBtn = lmsBtn(T("lms.unenroll"), "ghost", () => { dropLmsEnrollment(); });
      lmsI18n(dropBtn, "lms.unenroll");
      actions.appendChild(dropBtn);
    } else if (String(course.status || "") !== "archived") {
      const enrollBtn = lmsBtn(T("lms.enroll"), "", () => { enrollLmsCourse(String(course.id || "")); });
      lmsI18n(enrollBtn, "lms.enroll");
      actions.appendChild(enrollBtn);
    }
    head.appendChild(actions);
    wrap.appendChild(head);
    const metaBits = [];
    const stPill = lmsStatusPill(course.status);
    if (stPill) metaBits.push(stPill.textContent);
    const visPill = lmsVisibilityPill(course.visibility);
    if (visPill) metaBits.push(visPill.textContent);
    if (course.subject) metaBits.push(T("lms.metaSubject") + ": " + String(course.subject));
    if (course.gradeLevel) metaBits.push(T("lms.metaGrade") + ": " + String(course.gradeLevel));
    if (course.estimatedMinutes != null) metaBits.push(T("lms.metaEstimated") + ": " + course.estimatedMinutes + " " + T("lms.minutes"));
    if (course.publishedAt) metaBits.push(T("lms.metaPublished") + ": " + lmsFmt(course.publishedAt));
    metaBits.push(T("创建时间") + ": " + lmsFmt(course.createdAt));
    if (enrolled) metaBits.push(T("lms.enrolledBadge"));
    const meta = lmsEl("div", "msg", metaBits.join(" · "));
    meta.id = "lmsDetailMeta";
    wrap.appendChild(meta);
    if (!enrolled) wrap.appendChild(lmsMetaSpan(T("lms.enrollHint")));
    const outlineCard = lmsEl("div", "card");
    outlineCard.appendChild(lmsI18n(lmsEl("h2", null, T("lms.outline")), "lms.outline"));
    outlineCard.appendChild(renderLmsOutline(d.chapters, { progressMap: d.progressMap || {}, enrolled }));
    wrap.appendChild(outlineCard);
    const asgCard = lmsEl("div", "card");
    asgCard.appendChild(lmsI18n(lmsEl("h2", null, T("lms.assignments")), "lms.assignments"));
    renderLmsAssignments(asgCard, d.assignments, enrolled);
    wrap.appendChild(asgCard);
    const examCard = lmsEl("div", "card");
    examCard.appendChild(lmsI18n(lmsEl("h2", null, T("lms.exams")), "lms.exams"));
    renderLmsExams(examCard, d.exams);
    wrap.appendChild(examCard);
    wrap.appendChild(lmsMetaSpan(T("lms.deepNote")));
  }

  /* 大纲树（章节嵌套课时；hostile 字面量安全——probe 覆盖 null 字段类）。
   * ctx: { progressMap, enrolled }；enrolled → 三态按钮（PUT progress）；未报名 → 只读状态文本。 */
  function renderLmsOutline(chapters, ctx) {
    ctx = ctx || {};
    const box = lmsEl("div");
    const list = Array.isArray(chapters) ? chapters : [];
    if (!list.length) {
      box.appendChild(EmptyState.node({ text: T("lms.noChapters") }));
      return box;
    }
    const progMap = ctx.progressMap || {};
    list.forEach(ch => {
      ch = ch || {};
      const chHead = lmsEl("div", null, String(ch.title == null ? "-" : ch.title));
      chHead.style.cssText = "font-weight:600;margin:8px 0 4px;color:var(--color-ink2)";
      box.appendChild(chHead);
      const lessons = Array.isArray(ch.lessons) ? ch.lessons : [];
      if (!lessons.length) box.appendChild(lmsMetaSpan(T("lms.noLessons")));
      lessons.forEach(l => {
        l = l || {};
        const row = lmsEl("div");
        row.style.cssText = "display:flex;align-items:center;gap:8px;padding:3px 0;flex-wrap:wrap";
        row.appendChild(lmsPill(lmsKindLabel(l.kind), false));
        row.appendChild(lmsEl("span", null, String(l.title == null ? "-" : l.title)));
        if (l.durationMinutes != null) row.appendChild(lmsMetaSpan(l.durationMinutes + " " + T("lms.minutes")));
        if (Number(l.required) === 1) {
          const req = lmsPill(T("lms.requiredBadge"), true);
          lmsI18n(req, "lms.requiredBadge");
          row.appendChild(req);
        }
        const lid = l.id != null ? String(l.id) : "";
        if (ctx.enrolled && lid) {
          const cur = lmsInList(PROG_KEYS, progMap[lid]) ? progMap[lid] : "not_started";
          PROG_KEYS.forEach(st => {
            const b = lmsBtn(T("lms.prog." + st), cur === st ? "" : "ghost", () => { if (cur !== st) setLessonProgress(lid, st); });
            lmsI18n(b, "lms.prog." + st);
            row.appendChild(b);
          });
        } else if (lmsInList(PROG_KEYS, progMap[lid])) {
          row.appendChild(lmsMetaSpan(T("lms.prog." + progMap[lid])));
        }
        box.appendChild(row);
      });
    });
    return box;
  }

  async function setLessonProgress(lessonId, status) {
    if (!LMS_DETAIL || !lessonId || !lmsInList(PROG_KEYS, status)) return;
    const { resp, body } = await api("/api/learn/lessons/" + encodeURIComponent(lessonId) + "/progress",
      { method: "PUT", body: JSON.stringify({ status }) });
    if (resp.ok) {
      LMS_DETAIL.progressMap[lessonId] = String(status);
      toast(T("lms.progressDone"));
      renderLmsDetail();
    } else {
      toast(lmsErrText(body, "lms.saveFailed", resp.status), false);
    }
  }

  function renderLmsAssignments(box, list, enrolled) {
    const items = Array.isArray(list) ? list : [];
    if (!items.length) {
      box.appendChild(EmptyState.node({ text: T("lms.noAssignments") }));
      return;
    }
    items.forEach(a => {
      a = a || {};
      const row = lmsEl("div");
      row.style.cssText = "display:flex;align-items:center;gap:8px;padding:4px 0;flex-wrap:wrap";
      row.appendChild(lmsEl("b", null, String(a.title == null ? "-" : a.title)));
      row.appendChild(lmsPill(lmsSubLabel(a.submissionType), false));
      if (a.dueAt) row.appendChild(lmsMetaSpan(T("lms.dueAt") + ": " + lmsFmt(a.dueAt)));
      if (a.maxScore != null) row.appendChild(lmsMetaSpan(T("lms.maxScore") + ": " + a.maxScore));
      if (Number(a.allowLate) === 1) row.appendChild(lmsPill(T("lms.allowLate"), false));
      if (enrolled && a.id != null) {
        const subBtn = lmsBtn(T("lms.submit"), "ghost", () => { openLmsSubmit(a); });
        lmsI18n(subBtn, "lms.submit");
        row.appendChild(subBtn);
      }
      /* 2026-12-16 G6 B5b：作业行「提交与批改」入口（教师全量+批改；学生本人历史）。 */
      if (a.id != null) {
        const subListBtn = lmsBtn(T("lms.g.submissions"), "ghost", () => { if (HX.lmsEdit) HX.lmsEdit.openLmsSubmissions(a); });
        lmsI18n(subListBtn, "lms.g.submissions");
        row.appendChild(subListBtn);
      }
      box.appendChild(row);
    });
  }

  function renderLmsExams(box, list) {
    const items = Array.isArray(list) ? list : [];
    if (!items.length) {
      box.appendChild(EmptyState.node({ text: T("lms.noExams") }));
      return;
    }
    items.forEach(x => {
      x = x || {};
      const row = lmsEl("div");
      row.style.cssText = "display:flex;align-items:center;gap:8px;padding:4px 0;flex-wrap:wrap";
      row.appendChild(lmsEl("b", null, String(x.title == null ? "-" : x.title)));
      if (x.durationMinutes != null) row.appendChild(lmsMetaSpan(T("lms.duration") + ": " + x.durationMinutes + " " + T("lms.minutes")));
      if (x.maxScore != null) row.appendChild(lmsMetaSpan(T("lms.maxScore") + ": " + x.maxScore + (x.passScore != null ? " / " + T("lms.passScore") + ": " + x.passScore : "")));
      if (x.attemptsAllowed != null) row.appendChild(lmsMetaSpan(T("lms.attemptsAllowed") + ": " + x.attemptsAllowed));
      if (x.openAt || x.closeAt) {
        const win = (x.openAt ? T("lms.openAt") + ": " + lmsFmt(x.openAt) : "") + (x.closeAt ? " → " + T("lms.closeAt") + ": " + lmsFmt(x.closeAt) : "");
        row.appendChild(lmsMetaSpan(win));
      }
      /* 2026-12-16 G6 B5b：考试行「进入考试」入口（学生开考/答卷/交卷；教师尝试列表+主观题批改）。 */
      if (x.id != null) {
        const takeBtn = lmsBtn(T("lms.x.takeExam"), "ghost", () => { if (HX.lmsExam) HX.lmsExam.openLmsExam(x); });
        lmsI18n(takeBtn, "lms.x.takeExam");
        row.appendChild(takeBtn);
      }
      box.appendChild(row);
    });
  }

  /* 基础文本提交（submissionType=text；文件/链接与批改深度交互登记后续批——lms.submitNote 提示）。 */
  function openLmsSubmit(a) {
    a = a || {};
    if (String(a.submissionType || "text") !== "text") {
      toast(T("lms.submitNote"), false);
      return;
    }
    const box = lmsEl("div");
    const hint = lmsEl("div", "msg", T("lms.submitNote"));
    hint.style.marginBottom = "8px";
    box.appendChild(hint);
    const ta = lmsEl("textarea");
    ta.style.cssText = "width:100%;min-height:120px";
    ta.setAttribute("aria-label", T("lms.submit"));
    ta.setAttribute("placeholder", T("lms.submitTextPlaceholder"));
    ta.setAttribute("data-i18n-attr", "placeholder:lms.submitTextPlaceholder");
    box.appendChild(ta);
    Modal.open({
      title: T("lms.submit") + " · " + String(a.title == null ? "" : a.title),
      bodyEl: box,
      actions: [
        { label: T("取消"), kind: "ghost", onClick: () => { Modal.close(); } },
        { label: T("lms.submit"), onClick: async () => {
          const text = String(ta.value || "").trim();
          if (!text) { toast(T("lms.submitRequired"), false); return; }
          const { resp, body } = await api("/api/learn/assignments/" + encodeURIComponent(String(a.id || "")) + "/submissions",
            { method: "POST", body: JSON.stringify({ contentText: text }) });
          if (resp.ok) { toast(T("lms.submitDone")); Modal.close(); }
          else toast(lmsErrText(body, "lms.saveFailed", resp.status), false);
        } },
      ],
    });
  }

  /* ===== 报名/退订 ===== */
  async function enrollLmsCourse(id) {
    if (!id) return;
    const { resp, body } = await api("/api/learn/courses/" + encodeURIComponent(id) + "/enroll", { method: "POST" });
    if (resp.ok) { toast(T("lms.enrolledDone")); openLmsCourse(id); }
    else toast(lmsErrText(body, "lms.saveFailed", resp.status), false);
  }

  async function dropLmsEnrollment() {
    const d = LMS_DETAIL;
    if (!d || !d.enrollment || d.enrollment.id == null) return;
    if (!(await Dialog.confirm({ message: T("lms.unenrollConfirm") }))) return;
    const { resp, body } = await api("/api/learn/enrollments/" + encodeURIComponent(String(d.enrollment.id)),
      { method: "PUT", body: JSON.stringify({ status: "dropped" }) });
    if (resp.ok) { toast(T("lms.unenrolledDone")); openLmsCourse(String((d.course && d.course.id) || "")); }
    else toast(lmsErrText(body, "lms.saveFailed", resp.status), false);
  }

  /* ===== 属主操作：编辑/发布/归档/软删 ===== */
  function openLmsCourseForm(course) {
    course = course || null;
    const box = lmsEl("div");
    const mkRow = (labelKey, input) => {
      const row = lmsEl("div", "form-row");
      row.style.marginBottom = "6px";
      const lab = lmsEl("label", null, T(labelKey));
      lab.style.cssText = "min-width:120px";
      lmsI18n(lab, labelKey);
      row.appendChild(lab);
      row.appendChild(input);
      box.appendChild(row);
    };
    const mkText = (w) => { const i = lmsEl("input"); i.style.width = w; return i; };
    const fTitle = mkText("280px");
    fTitle.value = course ? String(course.title == null ? "" : course.title) : "";
    fTitle.setAttribute("aria-label", T("lms.formTitle"));
    mkRow("lms.formTitle", fTitle);
    const fSub = mkText("280px");
    fSub.value = course ? String(course.subtitle == null ? "" : course.subtitle) : "";
    fSub.setAttribute("aria-label", T("lms.formSubtitle"));
    mkRow("lms.formSubtitle", fSub);
    const fDesc = lmsEl("textarea");
    fDesc.style.cssText = "width:280px;min-height:60px";
    fDesc.value = course ? String(course.description == null ? "" : course.description) : "";
    fDesc.setAttribute("aria-label", T("lms.formDescription"));
    mkRow("lms.formDescription", fDesc);
    const fSubject = mkText("160px");
    fSubject.value = course ? String(course.subject == null ? "" : course.subject) : "";
    fSubject.setAttribute("aria-label", T("lms.formSubject"));
    mkRow("lms.formSubject", fSubject);
    const fGrade = mkText("160px");
    fGrade.value = course ? String(course.gradeLevel == null ? "" : course.gradeLevel) : "";
    fGrade.setAttribute("aria-label", T("lms.formGrade"));
    mkRow("lms.formGrade", fGrade);
    const fVis = lmsEl("select");
    fVis.setAttribute("aria-label", T("lms.formVisibility"));
    VIS_KEYS.forEach(v => {
      const op = lmsEl("option", null, T("lms.visibility." + v));
      op.value = v;
      lmsI18n(op, "lms.visibility." + v);
      fVis.appendChild(op);
    });
    fVis.value = course && lmsInList(VIS_KEYS, course.visibility) ? String(course.visibility) : "family";
    mkRow("lms.formVisibility", fVis);
    const fEst = lmsEl("input");
    fEst.type = "number";
    fEst.min = "0";
    fEst.style.width = "120px";
    fEst.value = course && course.estimatedMinutes != null ? String(course.estimatedMinutes) : "";
    fEst.setAttribute("aria-label", T("lms.formEstMinutes"));
    mkRow("lms.formEstMinutes", fEst);
    const saveFn = async () => {
      const title = String(fTitle.value || "").trim();
      if (!title) { toast(T("lms.titleRequired"), false); return; }
      const estRaw = String(fEst.value || "").trim();
      const estNum = Number(estRaw);
      const est = estRaw === "" ? null : (Number.isInteger(estNum) && estNum >= 0 ? estNum : null);
      const payload = {
        title,
        visibility: String(fVis.value || "family"),
        subtitle: String(fSub.value || "").trim() || null,
        description: String(fDesc.value || "").trim() || null,
        subject: String(fSubject.value || "").trim() || null,
        gradeLevel: String(fGrade.value || "").trim() || null,
        estimatedMinutes: est,
      };
      const { resp, body } = course
        ? await api("/api/learn/courses/" + encodeURIComponent(String(course.id || "")),
            { method: "PUT", body: JSON.stringify(Object.assign({ rev: Number(course.rev) || 0 }, payload)) })
        : await api("/api/learn/courses", { method: "POST", body: JSON.stringify(payload) });
      if (resp.ok) {
        toast(course ? T("lms.updatedDone") : T("lms.createdDone"));
        Modal.close();
        if (LMS_MODE === "detail" && LMS_DETAIL && LMS_DETAIL.course) openLmsCourse(String(LMS_DETAIL.course.id || ""));
        else loadLmsCourses();
      } else {
        toast(lmsErrText(body, "lms.saveFailed", resp.status), false);
      }
    };
    Modal.open({
      title: course ? T("编辑") + " · " + String(course.title == null ? "" : course.title) : T("lms.newCourse"),
      bodyEl: box,
      actions: [
        { label: T("取消"), kind: "ghost", onClick: () => { Modal.close(); } },
        { label: T("保存"), onClick: saveFn },
      ],
    });
  }

  /* 发布：422 missing[]（chapters/lessons/resources）走信封顶层 message 透传提示。 */
  async function publishLmsCourse(id) {
    if (!id) return;
    const { resp, body } = await api("/api/learn/courses/" + encodeURIComponent(id) + "/publish", { method: "POST" });
    if (resp.ok) { toast(T("lms.publishDone")); openLmsCourse(id); }
    else toast(lmsErrText(body, "lms.saveFailed", resp.status), false);
  }

  async function archiveLmsCourse(id) {
    if (!id) return;
    if (!(await Dialog.confirm({ message: T("lms.archiveConfirm") }))) return;
    const { resp, body } = await api("/api/learn/courses/" + encodeURIComponent(id) + "/archive", { method: "POST" });
    if (resp.ok) { toast(T("lms.archiveDone")); openLmsCourse(id); }
    else toast(lmsErrText(body, "lms.saveFailed", resp.status), false);
  }

  async function deleteLmsCourse(course) {
    course = course || {};
    const ok = await Dialog.confirm({
      message: T("lms.deleteConfirmPre") + String(course.title == null ? "" : course.title) + T("lms.deleteConfirmPost"),
      danger: true,
    });
    if (!ok) return;
    const { resp, body } = await api("/api/learn/courses/" + encodeURIComponent(String(course.id || "")), { method: "DELETE" });
    if (resp.ok || resp.status === 204) {
      toast(T("lms.deletedDone"));
      closeLmsDetail();
      loadLmsCourses();
    } else {
      toast(lmsErrText(body, "lms.saveFailed", resp.status), false);
    }
  }

  /* ===== 课程成员（owner 全权；private 不开放邀请——服务端 409 透传） ===== */
  function openLmsMembers(courseId, courseName) {
    if (!courseId) return;
    const box = lmsEl("div");
    const hint = lmsEl("div", "msg", T("lms.membersNote"));
    hint.style.marginBottom = "8px";
    box.appendChild(hint);
    const row = lmsEl("div", "form-row");
    row.style.marginBottom = "8px";
    const input = lmsEl("input");
    input.style.width = "200px";
    input.setAttribute("placeholder", T("用户名"));
    input.setAttribute("aria-label", T("lms.memberUser"));
    input.setAttribute("data-i18n-attr", "placeholder:用户名");
    const roleSel = lmsEl("select");
    roleSel.setAttribute("aria-label", T("lms.memberRole"));
    ["teacher", "student"].forEach(r => {
      const op = lmsEl("option", null, T("lms.role." + r));
      op.value = r;
      lmsI18n(op, "lms.role." + r);
      roleSel.appendChild(op);
    });
    const listBox = lmsEl("div");
    listBox.id = "lmsMemberList";
    const doInvite = async () => {
      const uid = String(input.value || "").trim();
      if (!uid) { toast(T("请输入用户名"), false); return; }
      const { resp, body } = await api("/api/learn/courses/" + encodeURIComponent(courseId) + "/members",
        { method: "POST", body: JSON.stringify({ userId: uid, role: String(roleSel.value || "student") }) });
      if (resp.ok) { input.value = ""; toast(T("lms.invitedDone")); refreshLmsMembers(courseId, listBox); }
      else toast(lmsErrText(body, "lms.saveFailed", resp.status), false);
    };
    const inviteBtn = lmsBtn(T("lms.invite"), "", doInvite);
    lmsI18n(inviteBtn, "lms.invite");
    row.appendChild(input);
    row.appendChild(roleSel);
    row.appendChild(inviteBtn);
    box.appendChild(row);
    box.appendChild(listBox);
    Modal.open({ title: T("lms.members") + " · " + String(courseName == null ? "" : courseName), bodyEl: box });
    refreshLmsMembers(courseId, listBox);
  }

  async function refreshLmsMembers(courseId, listBox) {
    if (!listBox || typeof listBox.appendChild !== "function") return;
    listBox.innerHTML = "";
    const { resp, body } = await api("/api/learn/courses/" + encodeURIComponent(courseId) + "/members");
    if (!resp.ok) {
      listBox.appendChild(lmsEl("div", "msg", lmsErrText(body, "lms.loadFailed", resp.status)));
      return;
    }
    const items = (body && body.data && Array.isArray(body.data.items)) ? body.data.items : [];
    renderManageRows(listBox, items, {
      label: (m) => String((m && m.userId) == null ? "-" : m.userId) + "（" + lmsRoleLabel(m && m.role) + "）",
      extras: (m) => [lmsMetaSpan(" " + String((m && m.status) == null ? "" : m.status))],
      ops: (m) => [mkGhostSm(T("移除"), async () => {
        if (!(await Dialog.confirm({ message: T("确认移除成员「") + String((m && m.userId) == null ? "" : m.userId) + T("」？移除后对方将不能再查看该课程。"), danger: true }))) return;
        const r2 = await api("/api/learn/course-members/" + encodeURIComponent(String((m && m.id) == null ? "" : m.id)), { method: "DELETE" });
        if (r2.resp.ok || r2.resp.status === 204) {
          toast(T("已移除成员：") + String((m && m.userId) == null ? "" : m.userId));
          refreshLmsMembers(courseId, listBox);
        } else {
          toast(lmsErrText(r2.body, "lms.saveFailed", r2.resp.status), false);
        }
      })],
      empty: "lms.noMembers",
    });
  }

  /* ===== 语言切换：面板可见时按新语言重绘当前模式（同 view-notifications 承接） ===== */
  document.addEventListener("hermitix:langchange", () => {
    const panel = $("learnLms");
    if (!panel || panel.classList.contains("hide")) return;
    if (LMS_MODE === "detail" && LMS_DETAIL) renderLmsDetail();
    else loadLmsCourses();
  });

  HX.lms = Object.assign(HX.lms || {}, {
    ensureLmsUI, loadLmsCourses, openLmsCourse, closeLmsDetail,
    renderLmsCourseCard, renderLmsOutline,
    /* B5b：当前课程/详情状态访问器——view-lms-edit/view-lms-exam 无参回退与返回详情用。 */
    currentCourseId: () => {
      if (LMS_DETAIL && LMS_DETAIL.course && LMS_DETAIL.course.id != null) return String(LMS_DETAIL.course.id);
      const first = LMS_STATE.items[0];
      return first && first.id != null ? String(first.id) : "";
    },
    currentDetail: () => LMS_DETAIL,
    /* domain-learn.js LEARN_SUB_CFG.onShow lms 分支钩子（懒加载：切到「课程」才拉数据；详情开着保持详情——重取走页头刷新钮）。 */
    onShow: () => {
      if (LMS_MODE === "detail" && LMS_DETAIL) return;
      loadLmsCourses();
    },
  });

  /* 加载期一次性动态接线（defer 脚本——DOM 已就绪）；守卫幂等，harness stub 环境安全空转。 */
  ensureLmsUI();
})();
