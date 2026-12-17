/* ===== js/view-lms-exam.js — G6 LMS · B5b 考试尝试流程 =====
 * 蓝图：LMS主体契约设计-2026-12-16-分册1 §3 API 契约（B3 已交付端点族实读：LmsExamEndpoints/LmsAttemptEndpoints/
 * LmsGrading 归一化语义）+ §5 前端契约。范围（B5b 第三块）：
 *  学生：开考（POST /exams/{id}/attempts，窗口/次数 409 提示）→ 答卷（questions 脱敏态、PUT /attempts/{id}/answers
 *  增量保存、close_at 截止提示）→ 交卷（PUT /attempts/{id} submitted）→ 自动评分结果（POST /attempts/{id}/grade）
 *  + 回看答卷（交卷后 answerJson 下发）。
 *  教师：尝试列表（GET /exams/{id}/attempts 全量）+ 主观题批改（POST grade {scores:{questionId:score}}）。
 * 脱敏纪律（卷4b §L5.3）：in_progress 考生 answerJson/explanation 服务端置 null——客户端不缓存不渲染双保险。
 * 信封纪律（fe-fm 教训）：数据一律 body.data.X；错误消息信封顶层 body.message。
 * 权限推断（偏差披露）：成员端点 owner 限定，teacher 无自查端点——教师视角按「课程属主 或 尝试列表含 userId≠me 行」推断。
 * 接线：动态 DOM——#lmsExamWrap 挂 #learnLms 面板（view-lms.js 生成；index.html 仅 script 表追加）。
 * render-harness：fns=openLmsExam（无参回退 HX.lms.currentDetail）；probe=renderLmsExamQuestions hostile 字面量。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM）；行内直连事件。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  const Q_KINDS = ["single_choice", "multi_choice", "true_false", "fill_blank", "short_answer", "essay"];
  const OBJECTIVE_KINDS = ["single_choice", "multi_choice", "true_false", "fill_blank"];
  const ATTEMPT_STATUSES = ["in_progress", "submitted", "graded", "expired"];
  let EXAM = { examId: "", exam: null, questions: [], attempts: [], teacherMode: false, me: "" };
  let SHEET = { attempt: null, exam: null, answers: {}, dirty: {} };
  let ME_ID = "";

  /* ===== 工具（view-lms 同形态；IIFE 隔离故不复用） ===== */
  function xEl(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }
  function xI18n(el, key) { el.setAttribute("data-i18n", key); return el; }
  function xPill(text, ok) { return xEl("span", "pill" + (ok ? " ok" : ""), text); }
  function xMeta(text) { return xEl("span", "cat-cnt", text); }
  function xBtn(label, cls, fn) {
    const b = xEl("button", "btn" + (cls ? " " + cls : "") + " btn-sm", label);
    b.type = "button";
    b.onclick = fn;
    return b;
  }
  function xFmt(iso) { return String(iso == null ? "" : iso).replace("T", " ").slice(0, 16) || "-"; }
  function xErrText(body, fallbackKey, status) { return ((body && body.message) || T(fallbackKey)) + " (HTTP " + status + ")"; }
  function xInList(keys, v) { return keys.indexOf(String(v == null ? "" : v)) >= 0; }
  function xRow() {
    const r = xEl("div");
    r.style.cssText = "display:flex;align-items:center;gap:8px;padding:3px 0;flex-wrap:wrap";
    return r;
  }
  async function xMe() {
    if (ME_ID) return ME_ID;
    try {
      const r = await api("/api/auth/me");
      if (r.resp.ok) {
        const d = r.body.data || r.body || {};
        const u = d.user || d;
        ME_ID = String(u.userId != null ? u.userId : (u.id != null ? u.id : ""));
      }
    } catch (e) { /* 失败按未知用户（教师视角降级推断） */ }
    return ME_ID;
  }
  function xAttemptPill(st) {
    return xInList(ATTEMPT_STATUSES, st) ? xPill(T("lms.x.status." + st), st === "graded") : xPill(String(st == null ? "-" : st), false);
  }
  function xKindPill(kind) {
    return xInList(Q_KINDS, kind) ? xPill(T("lms.x.qKind." + kind), false) : xPill(String(kind == null ? "-" : kind), false);
  }

  /* JSON 宽松解析（LmsGrading 归一化语义对齐：数组→集合；对象→值字段；失败→裸文本）。 */
  function xParseLoose(raw) {
    if (raw == null) return null;
    const text = String(raw);
    try { return JSON.parse(text); } catch (e) { return null; }
  }
  function xResponseText(raw) {
    if (raw == null || String(raw) === "") return "";
    const node = xParseLoose(raw);
    if (node == null) return String(raw);
    if (Array.isArray(node)) return node.map(v => String(v == null ? "" : v)).join(", ");
    if (typeof node === "object") {
      for (const f of ["choice", "answer", "value", "response"]) {
        if (node[f] != null) return String(node[f]);
      }
      return String(raw);
    }
    return String(node);
  }
  function xParseOptions(optionsJson) {
    const node = xParseLoose(optionsJson);
    if (Array.isArray(node)) return node.map(v => (v != null && typeof v === "object") ? JSON.stringify(v) : String(v));
    if (node != null && typeof node === "object" && Array.isArray(node.options)) {
      return node.options.map(v => (v != null && typeof v === "object") ? JSON.stringify(v) : String(v));
    }
    return null;
  }
  function xParseMulti(raw) {
    const node = xParseLoose(raw);
    if (Array.isArray(node)) return node.map(v => String(v));
    if (raw == null || String(raw) === "") return [];
    return String(raw).split(/[,，;；\s]+/).filter(Boolean);
  }

  /* ===== 面板挂载（动态 DOM；#learnLms 由 view-lms.js ensureLmsUI 生成） ===== */
  function ensureLmsExamUI() {
    const host = $("learnLms") || $("view-learn");
    if (!host || typeof host.appendChild !== "function") return;
    if (!$("lmsExamWrap")) {
      const w = xEl("div", "hide");
      w.id = "lmsExamWrap";
      host.appendChild(w);
    }
  }
  function eShowExamWrap(show) {
    ensureLmsExamUI();
    const wrap = $("lmsExamWrap");
    if (!wrap) return null;
    wrap.classList.toggle("hide", !show);
    if (show) {
      ["lmsListWrap", "lmsDetailWrap", "lmsEditWrap", "lmsSubWrap"].forEach(id => {
        const el = $(id);
        if (el && el.classList) el.classList.add("hide");
      });
    }
    return show ? wrap : null;
  }

  /* ===== 考试入口（课程详情考试行「进入考试」） ===== */
  async function openLmsExam(exam) {
    ensureLmsExamUI();
    if ((!exam || exam.id == null) && HX.lms && typeof HX.lms.currentDetail === "function") {
      const d = HX.lms.currentDetail();
      const list = (d && Array.isArray(d.exams)) ? d.exams : [];
      exam = list.find(x => x && x.id != null) || null;
    }
    if (!exam || exam.id == null) return;
    const wrap = eShowExamWrap(true);
    if (!wrap) return;
    wrap.innerHTML = "";
    wrap.appendChild(xEl("div", "msg", T("加载中…")));
    const me = await xMe();
    const examId = String(exam.id);
    const de = await api("/api/learn/exams/" + encodeURIComponent(examId));
    if (!de.resp.ok) {
      wrap.innerHTML = "";
      failMsg(wrap, xErrText(de.body, "lms.x.loadFailed", de.resp.status), () => { openLmsExam(exam); });
      return;
    }
    const examFull = (de.body && de.body.data) || {};
    const questions = Array.isArray(examFull.questions) ? examFull.questions : [];
    const at = await api("/api/learn/exams/" + encodeURIComponent(examId) + "/attempts?limit=100");
    const attempts = (at.resp.ok && at.body && at.body.data && Array.isArray(at.body.data.items)) ? at.body.data.items : [];
    let teacherMode = false;
    try {
      const c = await api("/api/learn/courses/" + encodeURIComponent(String(examFull.courseId == null ? "" : examFull.courseId)));
      if (c.resp.ok) {
        const cv = (c.body && c.body.data) || {};
        teacherMode = !!me && String(cv.ownerUserId == null ? "" : cv.ownerUserId) === me;
      }
    } catch (e) { /* 课程探测失败按非属主 */ }
    if (!teacherMode && attempts.some(x => x && String(x.userId) !== me)) teacherMode = true; /* 推断：他人尝试行=作者侧 */
    EXAM = { examId, exam: examFull, questions, attempts, teacherMode, me };
    renderLmsExamPanel(wrap);
  }

  function closeLmsExam() {
    eShowExamWrap(false);
    const cid = EXAM.exam && EXAM.exam.courseId != null ? String(EXAM.exam.courseId) : "";
    if (HX.lms && HX.lms.openLmsCourse && cid) HX.lms.openLmsCourse(cid);
    else if (HX.lms && HX.lms.loadLmsCourses) HX.lms.loadLmsCourses();
  }

  function renderLmsExamPanel(wrap) {
    const x = EXAM.exam || {};
    const head = xEl("div", "page-head");
    head.appendChild(xEl("h1", null, T("lms.x.takeExam") + " · " + String(x.title == null ? "" : x.title)));
    /* 第280轮·R2：返回钮独立行收编入 page-head 工具行（desc 之后挂载保持 actions 居末；处理器不变）。 */
    const actions = xEl("div", "page-actions");
    const backBtn = xBtn(T("lms.back"), "ghost", () => { closeLmsExam(); });
    xI18n(backBtn, "lms.back");
    actions.appendChild(backBtn);
    const metaBits = [];
    if (x.durationMinutes != null) metaBits.push(T("lms.duration") + ": " + x.durationMinutes + " " + T("lms.minutes"));
    if (x.maxScore != null) metaBits.push(T("lms.maxScore") + ": " + x.maxScore + (x.passScore != null ? " / " + T("lms.passScore") + ": " + x.passScore : ""));
    if (x.attemptsAllowed != null) metaBits.push(T("lms.attemptsAllowed") + ": " + x.attemptsAllowed);
    metaBits.push(T("lms.x.questionsCount") + ": " + EXAM.questions.length);
    if (x.openAt || x.closeAt) {
      metaBits.push((x.openAt ? T("lms.openAt") + ": " + xFmt(x.openAt) : "") + (x.closeAt ? " → " + T("lms.closeAt") + ": " + xFmt(x.closeAt) : ""));
    }
    metaBits.push(EXAM.teacherMode ? T("lms.x.teacherHint") : T("lms.x.studentHint"));
    head.appendChild(xEl("div", "desc", metaBits.join(" · ")));
    head.appendChild(actions);
    wrap.appendChild(head);
    const me = String(EXAM.me || "");
    const mine = EXAM.attempts.filter(a => a && String(a.userId) === me);
    const allowed = x.attemptsAllowed != null ? Number(x.attemptsAllowed) : 1;
    const myCard = xEl("div", "card");
    myCard.appendChild(xI18n(xEl("h2", null, T("lms.x.attemptsMine")), "lms.x.attemptsMine"));
    const inProgress = mine.find(a => a && String(a.status) === "in_progress");
    const latestGraded = mine.slice().reverse().find(a => a && String(a.status) === "graded");
    const closed = x.closeAt != null && Date.now() > new Date(String(x.closeAt).replace(" ", "T")).getTime();
    if (inProgress && inProgress.id != null) {
      const row = xRow();
      row.appendChild(xMeta(T("lms.x.attemptN") + " #" + (inProgress.attemptNo != null ? inProgress.attemptNo : "-")));
      row.appendChild(xAttemptPill(inProgress.status));
      const resumeBtn = xBtn(T("lms.x.resumeAttempt"), "", () => { openLmsAttemptSheet(inProgress); });
      xI18n(resumeBtn, "lms.x.resumeAttempt");
      row.appendChild(resumeBtn);
      myCard.appendChild(row);
    } else if (mine.length < allowed) {
      const startBtn = xBtn(T("lms.x.startAttempt"), "", () => { startLmsAttempt(); });
      xI18n(startBtn, "lms.x.startAttempt");
      myCard.appendChild(startBtn);
      if (closed) myCard.appendChild(xMeta(T("lms.x.closedNote")));
    } else {
      myCard.appendChild(xMeta(T("lms.x.attemptsUsedUp")));
    }
    if (mine.length) {
      mine.slice().reverse().forEach(a => {
        a = a || {};
        if (a.id == null) return;
        const row = xRow();
        row.appendChild(xMeta(T("lms.x.attemptN") + " #" + (a.attemptNo != null ? a.attemptNo : "-")));
        row.appendChild(xAttemptPill(a.status));
        if (a.score != null) row.appendChild(xMeta(T("lms.x.totalScore") + ": " + a.score + (x.passScore != null ? " / " + T("lms.passScore") + ": " + x.passScore : "")));
        if (a.submittedAt) row.appendChild(xMeta(xFmt(a.submittedAt)));
        if (String(a.status) === "graded" || String(a.status) === "submitted") {
          const revBtn = xBtn(T("lms.x.reviewAnswers"), "ghost", () => { openLmsAttemptReview(a); });
          xI18n(revBtn, "lms.x.reviewAnswers");
          row.appendChild(revBtn);
        }
        myCard.appendChild(row);
      });
    }
    if (latestGraded && String(latestGraded.status) === "graded" && x.passScore != null && latestGraded.score != null) {
      const badge = Number(latestGraded.score) >= Number(x.passScore)
        ? xPill(T("lms.x.passBadge"), true) : xPill(T("lms.x.failBadge"), false);
      myCard.appendChild(badge);
    }
    wrap.appendChild(myCard);
    if (EXAM.teacherMode) {
      const tCard = xEl("div", "card");
      tCard.appendChild(xI18n(xEl("h2", null, T("lms.x.attemptsAll")), "lms.x.attemptsAll"));
      const listBox = xEl("div");
      tCard.appendChild(listBox);
      wrap.appendChild(tCard);
      renderManageRows(listBox, EXAM.attempts, {
        label: (a) => {
          a = a || {};
          return String(a.userId == null ? "-" : a.userId) + " · " + T("lms.x.attemptN") + " #" + (a.attemptNo != null ? a.attemptNo : "-");
        },
        extras: (a) => {
          a = a || {};
          const nodes = [xAttemptPill(a.status)];
          if (a.score != null) nodes.push(xMeta(" " + T("lms.x.totalScore") + ": " + a.score));
          if (a.startedAt) nodes.push(xMeta(" " + xFmt(a.startedAt)));
          return nodes;
        },
        ops: (a) => {
          a = a || {};
          const st = String(a.status == null ? "" : a.status);
          if (a.id == null || (st !== "submitted" && st !== "graded")) return [];
          return [xBtn(T("lms.x.gradeSubjective"), "", () => { openLmsAttemptGrade(a); })];
        },
        empty: "lms.x.noAttempts",
      });
    }
  }

  /* 开考：POST /exams/{id}/attempts（窗口/次数服务端 409：考试未开始/已结束/尝试次数已用尽）。 */
  async function startLmsAttempt() {
    if (!EXAM.examId) return;
    const { resp, body } = await api("/api/learn/exams/" + encodeURIComponent(EXAM.examId) + "/attempts", { method: "POST" });
    if (resp.ok) {
      const attempt = (body && body.data) || {};
      toast(T("lms.x.startedDone"));
      openLmsAttemptSheet(attempt);
      return;
    }
    toast(xErrText(body, "lms.saveFailed", resp.status), false);
  }

  /* ===== 答卷（GET answers 预填；PUT answers 增量保存；close_at 截止） ===== */
  async function openLmsAttemptSheet(attempt) {
    attempt = attempt || {};
    if (attempt.id == null) return;
    const wrap = eShowExamWrap(true);
    if (!wrap) return;
    wrap.innerHTML = "";
    wrap.appendChild(xEl("div", "msg", T("加载中…")));
    const { resp, body } = await api("/api/learn/attempts/" + encodeURIComponent(String(attempt.id)) + "/answers?limit=500");
    if (!resp.ok) {
      wrap.innerHTML = "";
      failMsg(wrap, xErrText(body, "lms.x.answersLoadFailed", resp.status), () => { openLmsAttemptSheet(attempt); });
      return;
    }
    const rows = (body && body.data && Array.isArray(body.data.items)) ? body.data.items : [];
    const answers = {};
    rows.forEach(a => {
      a = a || {};
      if (a.questionId != null) answers[String(a.questionId)] = a.responseJson != null ? String(a.responseJson) : "";
    });
    SHEET = { attempt, exam: EXAM.exam, answers, dirty: {} };
    renderLmsSheetPanel(wrap);
  }

  function renderLmsSheetPanel(wrap) {
    const attempt = SHEET.attempt || {};
    const x = SHEET.exam || EXAM.exam || {};
    const head = xEl("div", "page-head");
    /* 第283轮·R2：答题卡返回钮独立行收编入 page-head 工具行（第280轮三处返回行收编的同款第5处；处理器不变）。 */
    const sheetActions = xEl("div", "page-actions");
    const backBtn = xBtn(T("lms.back"), "ghost", () => { openLmsExam({ id: EXAM.examId }); });
    xI18n(backBtn, "lms.back");
    sheetActions.appendChild(backBtn);
    head.appendChild(xEl("h1", null, String(x.title == null ? "" : x.title)));
    const metaBits = [T("lms.x.attemptN") + " #" + (attempt.attemptNo != null ? attempt.attemptNo : "-")];
    if (attempt.startedAt) metaBits.push(xFmt(attempt.startedAt));
    const closed = x.closeAt != null && Date.now() > new Date(String(x.closeAt).replace(" ", "T")).getTime();
    metaBits.push(T("lms.x.closeAtNote") + ": " + (x.closeAt ? xFmt(x.closeAt) : "-"));
    if (closed) metaBits.push(T("lms.x.closedNote"));
    head.appendChild(xEl("div", "desc", metaBits.join(" · ")));
    head.appendChild(sheetActions);
    wrap.appendChild(head);
    const card = xEl("div", "card");
    if (!EXAM.questions.length) {
      card.appendChild(EmptyState.node({ text: T("lms.x.questionsEmpty") }));
      wrap.appendChild(card);
      return;
    }
    const qBox = renderLmsExamQuestions(EXAM.questions, SHEET.answers, {
      editable: !closed,
      onAnswer: (qid, value) => {
        SHEET.answers[qid] = value;
        SHEET.dirty[qid] = true;
      },
    });
    card.appendChild(qBox);
    wrap.appendChild(card);
    const bar = xRow();
    const saveBtn = xBtn(T("lms.x.saveAnswers"), "ghost", () => { saveLmsAnswers(); });
    xI18n(saveBtn, "lms.x.saveAnswers");
    if (closed) saveBtn.disabled = true;
    bar.appendChild(saveBtn);
    const submitBtn = xBtn(T("lms.x.submitExam"), "", () => { submitLmsAttempt(); });
    xI18n(submitBtn, "lms.x.submitExam");
    if (closed) submitBtn.disabled = true;
    bar.appendChild(submitBtn);
    wrap.appendChild(bar);
  }

  /* 题目渲染（纯函数；hostile 安全——probe 覆盖 null 字段类）。
   * opts: {editable, onAnswer(qid, value)}；answersMap={questionId: responseJson 文本}。
   * 值编码对齐 LmsGrading 归一化：单选/填空/主观=裸文本；多选=JSON 数组串；判断=true/false。 */
  function renderLmsExamQuestions(questions, answersMap, opts) {
    opts = opts || {};
    answersMap = answersMap || {};
    const box = xEl("div");
    const list = Array.isArray(questions) ? questions : [];
    if (!list.length) {
      box.appendChild(EmptyState.node({ text: T("lms.x.questionsEmpty") }));
      return box;
    }
    list.forEach((q, qi) => {
      q = q || {};
      const qid = q.id != null ? String(q.id) : "";
      const kind = q.kind == null ? "" : String(q.kind);
      const block = xEl("div");
      block.style.cssText = "padding:8px 0;border-bottom:1px solid var(--color-line, #ddd)";
      const head = xRow();
      head.appendChild(xEl("b", null, (qi + 1) + "."));
      head.appendChild(xKindPill(q.kind));
      if (q.score != null) head.appendChild(xMeta(T("lms.x.qScore") + ": " + q.score));
      block.appendChild(head);
      block.appendChild(xEl("div", null, String(q.stem == null ? "" : q.stem) || "-"));
      const saved = answersMap[qid] != null ? String(answersMap[qid]) : "";
      if (!opts.editable || !qid) {
        block.appendChild(xMeta(saved ? xResponseText(saved) : T("lms.x.noAnswer")));
        box.appendChild(block);
        return;
      }
      const onAnswer = typeof opts.onAnswer === "function" ? opts.onAnswer : null;
      const emit = (value) => { if (onAnswer) onAnswer(qid, value); };
      const options = xParseOptions(q.optionsJson);
      if (kind === "single_choice") {
        if (options && options.length) {
          options.forEach(opt => {
            const lab = xEl("label");
            lab.style.cssText = "display:flex;gap:6px;align-items:center;padding:2px 0";
            const rb = xEl("input");
            rb.type = "radio";
            rb.name = "lmsx-q-" + qid;
            rb.value = opt;
            rb.checked = saved !== "" && xResponseText(saved).trim().toUpperCase() === opt.trim().toUpperCase();
            rb.addEventListener("change", () => { if (rb.checked) emit(opt); });
            lab.appendChild(rb);
            lab.appendChild(xEl("span", null, opt));
            block.appendChild(lab);
          });
        } else {
          const inp = xEl("input");
          inp.type = "text";
          inp.style.width = "220px";
          inp.value = saved;
          inp.setAttribute("aria-label", T("lms.x.qKind.single_choice"));
          inp.addEventListener("change", () => { emit(inp.value); });
          block.appendChild(inp);
        }
      } else if (kind === "multi_choice") {
        const selected = xParseMulti(saved);
        if (options && options.length) {
          options.forEach(opt => {
            const lab = xEl("label");
            lab.style.cssText = "display:flex;gap:6px;align-items:center;padding:2px 0";
            const cb = xEl("input");
            cb.type = "checkbox";
            cb.value = opt;
            cb.checked = selected.some(s => s.trim().toUpperCase() === opt.trim().toUpperCase());
            cb.addEventListener("change", () => {
              const picked = Array.from(block.querySelectorAll("input[type=checkbox]")).filter(b => b.checked).map(b => b.value);
              emit(JSON.stringify(picked));
            });
            lab.appendChild(cb);
            lab.appendChild(xEl("span", null, opt));
            block.appendChild(lab);
          });
        } else {
          const inp = xEl("input");
          inp.type = "text";
          inp.style.width = "220px";
          inp.value = saved;
          inp.setAttribute("aria-label", T("lms.x.qKind.multi_choice"));
          inp.addEventListener("change", () => { emit(JSON.stringify(xParseMulti(inp.value))); });
          block.appendChild(inp);
        }
      } else if (kind === "true_false") {
        ["true", "false"].forEach(v => {
          const lab = xEl("label");
          lab.style.cssText = "display:flex;gap:6px;align-items:center;padding:2px 0";
          const rb = xEl("input");
          rb.type = "radio";
          rb.name = "lmsx-q-" + qid;
          rb.value = v;
          rb.checked = xResponseText(saved).trim().toLowerCase() === v;
          rb.addEventListener("change", () => { if (rb.checked) emit(v); });
          lab.appendChild(rb);
          lab.appendChild(xEl("span", null, T(v === "true" ? "lms.x.tfTrue" : "lms.x.tfFalse")));
          block.appendChild(lab);
        });
      } else if (kind === "fill_blank") {
        const inp = xEl("input");
        inp.type = "text";
        inp.style.width = "280px";
        inp.value = saved;
        inp.setAttribute("aria-label", T("lms.x.qKind.fill_blank"));
        inp.addEventListener("change", () => { emit(inp.value); });
        block.appendChild(inp);
      } else {
        const ta = xEl("textarea");
        ta.style.cssText = "width:100%;min-height:70px";
        ta.value = saved;
        ta.setAttribute("aria-label", xInList(Q_KINDS, kind) ? T("lms.x.qKind." + kind) : T("lms.submit"));
        ta.addEventListener("change", () => { emit(ta.value); });
        block.appendChild(ta);
      }
      box.appendChild(block);
    });
    return box;
  }

  /* 增量保存：PUT /attempts/{id}/answers {answers:[{questionId, responseJson}]}（仅 dirty 项；uk 幂等 upsert）。 */
  async function saveLmsAnswers() {
    if (!SHEET.attempt || SHEET.attempt.id == null) return;
    const dirtyIds = Object.keys(SHEET.dirty || {});
    if (!dirtyIds.length) { toast(T("lms.x.savedDone")); return; }
    const payload = {
      answers: dirtyIds.map(qid => ({ questionId: qid, responseJson: SHEET.answers[qid] != null ? String(SHEET.answers[qid]) : null })),
    };
    const { resp, body } = await api("/api/learn/attempts/" + encodeURIComponent(String(SHEET.attempt.id)) + "/answers",
      { method: "PUT", body: JSON.stringify(payload) });
    if (resp.ok) {
      SHEET.dirty = {};
      toast(T("lms.x.savedDone"));
    } else {
      toast(xErrText(body, "lms.saveFailed", resp.status), false);
    }
  }

  /* 交卷：PUT submitted（durationUsedSec 留痕）→ POST grade 自动评分 → 结果渲染。 */
  async function submitLmsAttempt() {
    const attempt = SHEET.attempt;
    if (!attempt || attempt.id == null) return;
    if (!(await Dialog.confirm({ message: T("lms.x.submitConfirm") }))) return;
    const started = attempt.startedAt != null ? new Date(String(attempt.startedAt).replace(" ", "T")).getTime() : NaN;
    const usedSec = isNaN(started) ? null : Math.max(0, Math.round((Date.now() - started) / 1000));
    const payload = { status: "submitted" };
    if (usedSec != null) payload.durationUsedSec = usedSec;
    let { resp, body } = await api("/api/learn/attempts/" + encodeURIComponent(String(attempt.id)),
      { method: "PUT", body: JSON.stringify(payload) });
    if (!resp.ok) {
      toast(xErrText(body, "lms.saveFailed", resp.status), false);
      return;
    }
    const graded = await api("/api/learn/attempts/" + encodeURIComponent(String(attempt.id)) + "/grade", { method: "POST", body: JSON.stringify({}) });
    if (!graded.resp.ok) {
      toast(xErrText(graded.body, "lms.x.gradeDone", graded.resp.status), false);
      return;
    }
    const d = (graded.body && graded.body.data) || {};
    const pending = Array.isArray(d.pendingSubjective) ? d.pendingSubjective : [];
    const resultAttempt = d.attempt || attempt;
    toast(pending.length
      ? T("lms.x.pendingSubjective") + " " + pending.length + " " + T("lms.x.qUnit")
      : T("lms.x.submittedDone") + (resultAttempt.score != null ? " · " + T("lms.x.totalScore") + ": " + resultAttempt.score : ""), !pending.length);
    openLmsExam({ id: EXAM.examId });
  }

  /* ===== 教师批改（主观题）：POST /attempts/{id}/grade {scores:{questionId:score}} ===== */
  async function openLmsAttemptGrade(attempt) {
    attempt = attempt || {};
    if (attempt.id == null) return;
    const at = await api("/api/learn/attempts/" + encodeURIComponent(String(attempt.id)));
    if (!at.resp.ok) { toast(xErrText(at.body, "lms.loadFailed", at.resp.status), false); return; }
    const attemptFull = (at.body && at.body.data) || {};
    const ex = await api("/api/learn/exams/" + encodeURIComponent(String(attemptFull.examId == null ? "" : attemptFull.examId)));
    if (!ex.resp.ok) { toast(xErrText(ex.body, "lms.loadFailed", ex.resp.status), false); return; }
    const examFull = (ex.body && ex.body.data) || {};
    const questions = Array.isArray(examFull.questions) ? examFull.questions : [];
    const an = await api("/api/learn/attempts/" + encodeURIComponent(String(attempt.id)) + "/answers?limit=500");
    const answers = {};
    if (an.resp.ok) {
      const rows = (an.body && an.body.data && Array.isArray(an.body.data.items)) ? an.body.data.items : [];
      rows.forEach(a => {
        a = a || {};
        if (a.questionId != null) answers[String(a.questionId)] = a;
      });
    }
    const box = xEl("div");
    const hint = xEl("div", "msg", T("lms.x.graderHint"));
    hint.style.marginBottom = "8px";
    box.appendChild(hint);
    const inputs = {};
    questions.forEach((q, qi) => {
      q = q || {};
      const qid = q.id != null ? String(q.id) : "";
      const kind = q.kind == null ? "" : String(q.kind);
      const ans = answers[qid];
      const row = xEl("div");
      row.style.cssText = "padding:6px 0;border-bottom:1px solid var(--color-line, #ddd)";
      const head = xRow();
      head.appendChild(xEl("b", null, (qi + 1) + ". " + String(q.stem == null ? "" : q.stem)));
      head.appendChild(xKindPill(q.kind));
      if (q.score != null) head.appendChild(xMeta("/ " + q.score));
      row.appendChild(head);
      const respText = ans && ans.responseJson != null ? xResponseText(ans.responseJson) : "";
      row.appendChild(xMeta((respText || T("lms.x.noAnswer")) + (ans && ans.awardedScore != null ? " · " + T("lms.x.awarded") + ": " + ans.awardedScore : "")));
      if (qid && !xInList(OBJECTIVE_KINDS, kind)) {
        const lab = xEl("label", null, T("lms.x.gradeSubjective"));
        lab.style.cssText = "display:flex;gap:6px;align-items:center";
        const inp = xEl("input");
        inp.type = "number";
        inp.min = "0";
        if (q.score != null) inp.max = String(q.score);
        inp.style.width = "90px";
        inp.value = ans && ans.awardedScore != null ? String(ans.awardedScore) : "";
        inp.setAttribute("aria-label", T("lms.x.scoreHint"));
        lab.appendChild(inp);
        row.appendChild(lab);
        inputs[qid] = inp;
      }
      box.appendChild(row);
    });
    const saveFn = async () => {
      const scores = {};
      Object.keys(inputs).forEach(qid => {
        const raw = String(inputs[qid].value || "").trim();
        if (raw === "") return;
        const num = Number(raw);
        if (Number.isInteger(num) && num >= 0) scores[qid] = num;
      });
      const payload = Object.keys(scores).length ? { scores } : {};
      const { resp, body } = await api("/api/learn/attempts/" + encodeURIComponent(String(attempt.id)) + "/grade",
        { method: "POST", body: JSON.stringify(payload) });
      if (resp.ok) {
        const d = (body && body.data) || {};
        const pending = Array.isArray(d.pendingSubjective) ? d.pendingSubjective : [];
        toast(pending.length ? T("lms.x.pendingSubjective") + " " + pending.length + " " + T("lms.x.qUnit") : T("lms.x.gradeDone"), !pending.length);
        Modal.close();
        openLmsExam({ id: EXAM.examId });
      } else {
        toast(xErrText(body, "lms.saveFailed", resp.status), false);
      }
    };
    Modal.open({
      title: T("lms.x.attemptGradeTitle") + " · " + String(attemptFull.userId == null ? "" : attemptFull.userId) + " #" + (attemptFull.attemptNo != null ? attemptFull.attemptNo : ""),
      bodyEl: box,
      actions: [
        { label: T("取消"), kind: "ghost", onClick: () => { Modal.close(); } },
        { label: T("lms.x.gradeAutoOnly"), kind: "ghost", onClick: async () => {
          const { resp, body } = await api("/api/learn/attempts/" + encodeURIComponent(String(attempt.id)) + "/grade",
            { method: "POST", body: JSON.stringify({}) });
          if (resp.ok) { toast(T("lms.x.gradeDone")); Modal.close(); openLmsExam({ id: EXAM.examId }); }
          else toast(xErrText(body, "lms.saveFailed", resp.status), false);
        } },
        { label: T("lms.x.gradeSubmit"), onClick: saveFn },
      ],
    });
  }

  /* ===== 回看答卷（交卷/评分后 answerJson 下发——重取考试详情含答案 + 答卷含 awardedScore） ===== */
  async function openLmsAttemptReview(attempt) {
    attempt = attempt || {};
    if (attempt.id == null || !EXAM.examId) return;
    const ex = await api("/api/learn/exams/" + encodeURIComponent(EXAM.examId));
    if (!ex.resp.ok) { toast(xErrText(ex.body, "lms.x.loadFailed", ex.resp.status), false); return; }
    const examFull = (ex.body && ex.body.data) || {};
    const questions = Array.isArray(examFull.questions) ? examFull.questions : [];
    const an = await api("/api/learn/attempts/" + encodeURIComponent(String(attempt.id)) + "/answers?limit=500");
    const answers = {};
    if (an.resp.ok) {
      const rows = (an.body && an.body.data && Array.isArray(an.body.data.items)) ? an.body.data.items : [];
      rows.forEach(a => {
        a = a || {};
        if (a.questionId != null) answers[String(a.questionId)] = a;
      });
    }
    const box = xEl("div");
    questions.forEach((q, qi) => {
      q = q || {};
      const qid = q.id != null ? String(q.id) : "";
      const ans = answers[qid];
      const row = xEl("div");
      row.style.cssText = "padding:6px 0;border-bottom:1px solid var(--color-line, #ddd)";
      const head = xRow();
      head.appendChild(xEl("b", null, (qi + 1) + ". " + String(q.stem == null ? "" : q.stem)));
      head.appendChild(xKindPill(q.kind));
      if (q.score != null) head.appendChild(xMeta("/ " + q.score));
      if (ans && ans.awardedScore != null) head.appendChild(xPill(T("lms.x.awarded") + ": " + ans.awardedScore, Number(ans.awardedScore) > 0));
      row.appendChild(head);
      const respText = ans && ans.responseJson != null ? xResponseText(ans.responseJson) : "";
      row.appendChild(xMeta(T("lms.submit") + ": " + (respText || T("lms.x.noAnswer"))));
      if (q.answerJson != null && String(q.answerJson) !== "") {
        row.appendChild(xMeta(T("lms.x.correctAnswer") + ": " + xResponseText(q.answerJson)));
      }
      if (q.explanation != null && String(q.explanation) !== "") {
        row.appendChild(xMeta(T("lms.x.explanation") + ": " + String(q.explanation)));
      }
      box.appendChild(row);
    });
    Modal.open({ title: T("lms.x.reviewAnswers"), bodyEl: box });
  }

  /* ===== 语言切换：面板可见时按新语言重绘 ===== */
  document.addEventListener("hermitix:langchange", () => {
    const wrap = $("lmsExamWrap");
    if (wrap && wrap.classList && !wrap.classList.contains("hide") && EXAM.examId) {
      openLmsExam({ id: EXAM.examId });
    }
  });

  HX.lmsExam = Object.assign(HX.lmsExam || {}, {
    openLmsExam, renderLmsExamQuestions,
  });

  /* 加载期一次性动态接线（defer 脚本——DOM 已就绪）；守卫幂等，harness stub 环境安全空转。 */
  ensureLmsExamUI();
})();
