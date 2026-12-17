/* ===== js/view-lms-edit.js — G6 LMS · B5b 结构编辑 + 作业提交/批改 =====
 * 蓝图：LMS主体契约设计-2026-12-16-分册1 §3 API 契约（B2/B3 已交付端点族实读：LmsCourseEndpoints/LmsAssignmentEndpoints/
 * LmsMemberEndpoints）+ §5 前端契约。范围（B5b 两块）：
 *  ① 章节/课时结构编辑 CRUD——课程详情属主「结构编辑」入口：章节增删改（sortIndex 定序）、课时增删改（kind 七值/
 *    必修/时长/移章节 chapterId）、课时资源引用管理（resourceDomain 七值/resourceRef/role 三值/删除解引用不删源）。
 *  ② 作业提交/批改——作业行「提交与批改」入口：教师=全量提交列表 + 批改（PUT /submissions/{id}
 *    {status:graded|returned, score, feedback}；四态不跳态——draft 不可批改/returned 只读（服务端 409 透传）；
 *    学生=我的提交历史（服务端仅返本人行）。
 * 信封纪律（fe-fm 教训）：api() 返回 body={code,message,data}——数据字段一律 body.data.X；错误消息信封顶层 body.message。
 * 权限推断（偏差披露）：成员列表端点 owner 限定（listMembers requireOwnedCourse），teacher 角色无自查端点——
 *   批改权按「课程属主 或 提交列表含 userId≠me 行」推断（服务端 isAuthorizable 亦 404 强制，推断仅控按钮显隐）。
 * 接线：动态 DOM——#lmsEditWrap/#lmsSubWrap 挂 #learnLms 面板（view-lms.js 生成；index.html 仅 script 表追加）。
 * render-harness：fns=openLmsStructure/openLmsSubmissions（无参回退 HX.lms.currentCourseId/currentDetail）；
 *   probes=renderLmsEditOutline/renderLmsSubmissionRows hostile 字面量。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM）；行内直连事件，不改 app.js 别名表以外的既有文件。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  const KIND_KEYS = ["reading", "video", "audio", "quiz", "assignment", "exam", "external"];
  const RES_DOMAINS = ["media", "vision", "music", "book", "learn", "office", "external"];
  const RES_ROLES = ["primary", "supplementary", "reference"];
  const SUB_STATUSES = ["draft", "submitted", "graded", "returned"];
  let EDIT = { courseId: "", course: null, chapters: [] };
  let SUB = { assignment: null, items: [], canGrade: false, me: "" };
  let ME_ID = "";

  /* ===== 工具（view-lms.js 同形态；IIFE 隔离故不复用） ===== */
  function eEl(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }
  function eI18n(el, key) { el.setAttribute("data-i18n", key); return el; }
  function ePill(text, ok) { return eEl("span", "pill" + (ok ? " ok" : ""), text); }
  function eMeta(text) { return eEl("span", "cat-cnt", text); }
  function eBtn(label, cls, fn) {
    const b = eEl("button", "btn" + (cls ? " " + cls : "") + " btn-sm", label);
    b.type = "button";
    b.onclick = fn;
    return b;
  }
  function eFmt(iso) { return String(iso == null ? "" : iso).replace("T", " ").slice(0, 16) || "-"; }
  function eErrText(body, fallbackKey, status) { return ((body && body.message) || T(fallbackKey)) + " (HTTP " + status + ")"; }
  function eInList(keys, v) { return keys.indexOf(String(v == null ? "" : v)) >= 0; }
  function eRow() {
    const r = eEl("div");
    r.style.cssText = "display:flex;align-items:center;gap:8px;padding:3px 0;flex-wrap:wrap";
    return r;
  }
  async function eMe() {
    if (ME_ID) return ME_ID;
    try {
      const r = await api("/api/auth/me");
      if (r.resp.ok) {
        const d = r.body.data || r.body || {};
        const u = d.user || d;
        ME_ID = String(u.userId != null ? u.userId : (u.id != null ? u.id : ""));
      }
    } catch (e) { /* 失败按未知用户（owner 操作隐藏/推断降级） */ }
    return ME_ID;
  }
  function eStatusPill(st) {
    return eInList(SUB_STATUSES, st) ? ePill(T("lms.g.status." + st), st === "graded") : ePill(String(st == null ? "-" : st), false);
  }

  /* ===== 面板挂载（动态 DOM；#learnLms 由 view-lms.js ensureLmsUI 生成，脚本序在其后） ===== */
  function ensureLmsEditUI() {
    const host = $("learnLms") || $("view-learn");
    if (!host || typeof host.appendChild !== "function") return;
    if (!$("lmsEditWrap")) {
      const w = eEl("div", "hide");
      w.id = "lmsEditWrap";
      host.appendChild(w);
    }
    if (!$("lmsSubWrap")) {
      const w = eEl("div", "hide");
      w.id = "lmsSubWrap";
      host.appendChild(w);
    }
  }
  function eHideLmsWraps() {
    ["lmsListWrap", "lmsDetailWrap", "lmsExamWrap"].forEach(id => {
      const el = $(id);
      if (el && el.classList) el.classList.add("hide");
    });
  }
  function eShowEditWrap(show) {
    ensureLmsEditUI();
    const wrap = $("lmsEditWrap");
    if (!wrap) return null;
    wrap.classList.toggle("hide", !show);
    if (show) eHideLmsWraps();
    return show ? wrap : null;
  }
  function eShowSubWrap(show) {
    ensureLmsEditUI();
    const wrap = $("lmsSubWrap");
    if (!wrap) return null;
    wrap.classList.toggle("hide", !show);
    if (show) eHideLmsWraps();
    return show ? wrap : null;
  }

  /* ===== ① 结构编辑（B2 端点：chapters/lessons/resources；PUT 带 rev 乐观锁） ===== */
  async function openLmsStructure(courseId) {
    ensureLmsEditUI();
    if (!courseId && HX.lms && typeof HX.lms.currentCourseId === "function") courseId = HX.lms.currentCourseId();
    if (!courseId) return;
    const wrap = eShowEditWrap(true);
    if (!wrap) return;
    wrap.innerHTML = "";
    wrap.appendChild(eEl("div", "msg", T("加载中…")));
    const { resp, body } = await api("/api/learn/courses/" + encodeURIComponent(courseId));
    if (!resp.ok) {
      wrap.innerHTML = "";
      failMsg(wrap, eErrText(body, "lms.detailFailed", resp.status), () => { openLmsStructure(courseId); });
      return;
    }
    const course = (body && body.data) || {};
    EDIT = { courseId: String(courseId), course, chapters: Array.isArray(course.chapters) ? course.chapters : [] };
    renderLmsStructure(wrap);
  }

  function closeLmsStructure() {
    eShowEditWrap(false);
    const d = HX.lms && typeof HX.lms.currentDetail === "function" ? HX.lms.currentDetail() : null;
    if (d && d.course && d.course.id != null) HX.lms.openLmsCourse(String(d.course.id));
    else if (HX.lms && HX.lms.loadLmsCourses) HX.lms.loadLmsCourses();
  }

  function renderLmsStructure(wrap) {
    const course = EDIT.course || {};
    const head = eEl("div", "page-head");
    head.appendChild(eEl("h1", null, T("lms.e.editStructure") + " · " + String(course.title == null ? "" : course.title)));
    /* 第283轮（R4 裁决=删）：发布校验教学 desc 删除（校验失败反馈仍在提交路径）。 */
    /* 第280轮·R2：返回钮独立行收编入 page-head 工具行（返回/新建章节处理器不变）。 */
    const actions = eEl("div", "page-actions");
    const backBtn = eBtn(T("lms.e.backToDetail"), "ghost", () => { closeLmsStructure(); });
    eI18n(backBtn, "lms.e.backToDetail");
    actions.appendChild(backBtn);
    const addBtn = eBtn(T("lms.e.newChapter"), "", () => { openLmsChapterForm(null); });
    eI18n(addBtn, "lms.e.newChapter");
    actions.appendChild(addBtn);
    head.appendChild(actions);
    wrap.appendChild(head);
    const box = eEl("div", "card");
    box.appendChild(eI18n(eEl("h2", null, T("lms.outline")), "lms.outline"));
    box.appendChild(renderLmsEditOutline(EDIT.chapters, { canEdit: true }));
    wrap.appendChild(box);
  }

  /* 大纲树可编辑渲染（纯函数；hostile 安全——probe 覆盖 null 字段类）。opts: {canEdit}。 */
  function renderLmsEditOutline(chapters, opts) {
    opts = opts || {};
    const box = eEl("div");
    const list = Array.isArray(chapters) ? chapters : [];
    if (!list.length) {
      box.appendChild(EmptyState.node({ text: T("lms.noChapters") }));
      return box;
    }
    list.forEach(ch => {
      ch = ch || {};
      const chId = ch.id != null ? String(ch.id) : "";
      const head = eRow();
      head.appendChild(eEl("b", null, String(ch.title == null ? "-" : ch.title)));
      head.appendChild(eMeta("sort=" + (ch.sortIndex != null ? ch.sortIndex : "-")));
      if (opts.canEdit) {
        const editB = eBtn(T("编辑"), "ghost", () => { openLmsChapterForm(ch); });
        eI18n(editB, "编辑");
        head.appendChild(editB);
        const delB = eBtn(T("删除"), "danger", () => { deleteLmsChapter(ch); });
        eI18n(delB, "删除");
        head.appendChild(delB);
        const addLB = eBtn(T("lms.e.addLesson"), "ghost", () => { openLmsLessonForm(null, ch); });
        eI18n(addLB, "lms.e.addLesson");
        head.appendChild(addLB);
      }
      box.appendChild(head);
      const lessons = Array.isArray(ch.lessons) ? ch.lessons : [];
      if (!lessons.length) box.appendChild(eMeta(T("lms.noLessons")));
      lessons.forEach(l => {
        l = l || {};
        const lid = l.id != null ? String(l.id) : "";
        const row = eRow();
        row.style.paddingLeft = "14px";
        if (eInList(KIND_KEYS, l.kind)) {
          const kp = ePill(T("lms.kind." + l.kind), false);
          eI18n(kp, "lms.kind." + l.kind);
          row.appendChild(kp);
        }
        row.appendChild(eEl("span", null, String(l.title == null ? "-" : l.title)));
        if (l.durationMinutes != null) row.appendChild(eMeta(l.durationMinutes + " " + T("lms.minutes")));
        if (Number(l.required) === 1) {
          const req = ePill(T("lms.requiredBadge"), true);
          eI18n(req, "lms.requiredBadge");
          row.appendChild(req);
        }
        row.appendChild(eMeta("sort=" + (l.sortIndex != null ? l.sortIndex : "-")));
        if (opts.canEdit) {
          const editB = eBtn(T("编辑"), "ghost", () => { openLmsLessonForm(l, ch); });
          eI18n(editB, "编辑");
          row.appendChild(editB);
          const resB = eBtn(T("lms.e.resources"), "ghost", () => { openLmsResources(l); });
          eI18n(resB, "lms.e.resources");
          row.appendChild(resB);
          const delB = eBtn(T("删除"), "danger", () => { deleteLmsLesson(l); });
          eI18n(delB, "删除");
          row.appendChild(delB);
        }
        box.appendChild(row);
      });
    });
    return box;
  }

  async function reloadStructure() {
    if (EDIT.courseId) await openLmsStructure(EDIT.courseId);
  }

  /* 章节表单：POST /courses/{id}/chapters | PUT /chapters/{id}（rev 必填；sortIndex 留空=服务端自动排末尾）。 */
  function openLmsChapterForm(chapter) {
    const box = eEl("div");
    const fTitle = eEl("input");
    fTitle.style.width = "280px";
    fTitle.value = chapter ? String(chapter.title == null ? "" : chapter.title) : "";
    fTitle.setAttribute("aria-label", T("lms.e.chapterTitle"));
    const fSort = eEl("input");
    fSort.type = "number";
    fSort.min = "0";
    fSort.style.width = "120px";
    fSort.value = chapter && chapter.sortIndex != null ? String(chapter.sortIndex) : "";
    fSort.setAttribute("aria-label", T("lms.e.sortIndex"));
    fSort.setAttribute("placeholder", T("lms.e.sortAutoHint"));
    fSort.setAttribute("data-i18n-attr", "placeholder:lms.e.sortAutoHint");
    const mkRow = (labelKey, input) => {
      const row = eEl("div", "form-row");
      row.style.marginBottom = "6px";
      const lab = eEl("label", null, T(labelKey));
      lab.style.cssText = "min-width:120px";
      eI18n(lab, labelKey);
      row.appendChild(lab);
      row.appendChild(input);
      box.appendChild(row);
    };
    mkRow("lms.e.chapterTitle", fTitle);
    mkRow("lms.e.sortIndex", fSort);
    const saveFn = async () => {
      const title = String(fTitle.value || "").trim();
      if (!title) { toast(T("lms.e.titleRequired"), false); return; }
      const sortRaw = String(fSort.value || "").trim();
      const sortNum = Number(sortRaw);
      const payload = { title };
      if (sortRaw !== "" && Number.isInteger(sortNum) && sortNum >= 0) payload.sortIndex = sortNum;
      if (chapter && chapter.id != null) {
        const { resp, body } = await api("/api/learn/chapters/" + encodeURIComponent(String(chapter.id)),
          { method: "PUT", body: JSON.stringify(Object.assign({ rev: Number(chapter.rev) || 0 }, payload)) });
        if (resp.ok) { toast(T("lms.e.structDone")); Modal.close(); reloadStructure(); }
        else toast(eErrText(body, "lms.saveFailed", resp.status), false);
        return;
      }
      const { resp, body } = await api("/api/learn/courses/" + encodeURIComponent(EDIT.courseId) + "/chapters",
        { method: "POST", body: JSON.stringify(payload) });
      if (resp.ok) { toast(T("lms.e.structDone")); Modal.close(); reloadStructure(); }
      else toast(eErrText(body, "lms.saveFailed", resp.status), false);
    };
    Modal.open({
      title: chapter ? T("lms.e.editChapter") : T("lms.e.newChapter"),
      bodyEl: box,
      actions: [
        { label: T("取消"), kind: "ghost", onClick: () => { Modal.close(); } },
        { label: T("保存"), onClick: saveFn },
      ],
    });
  }

  async function deleteLmsChapter(chapter) {
    chapter = chapter || {};
    const ok = await Dialog.confirm({
      message: T("lms.e.deleteChapterConfirm") + String(chapter.title == null ? "" : chapter.title) + T("lms.e.deleteConfirmPost"),
      danger: true,
    });
    if (!ok) return;
    const { resp, body } = await api("/api/learn/chapters/" + encodeURIComponent(String(chapter.id == null ? "" : chapter.id)), { method: "DELETE" });
    if (resp.ok || resp.status === 204) { toast(T("lms.e.structDeleted")); reloadStructure(); }
    else toast(eErrText(body, "lms.saveFailed", resp.status), false);
  }

  /* 课时表单：kind 七值/必修/时长/移章节。POST /chapters/{cid}/lessons | PUT /lessons/{id}（rev 必填；chapterId=同课程迁移）。 */
  function openLmsLessonForm(lesson, chapter) {
    const box = eEl("div");
    const fTitle = eEl("input");
    fTitle.style.width = "280px";
    fTitle.value = lesson ? String(lesson.title == null ? "" : lesson.title) : "";
    fTitle.setAttribute("aria-label", T("lms.e.lessonTitle"));
    const fKind = eEl("select");
    fKind.setAttribute("aria-label", T("lms.e.kind"));
    KIND_KEYS.forEach(k => {
      const op = eEl("option", null, T("lms.kind." + k));
      op.value = k;
      eI18n(op, "lms.kind." + k);
      fKind.appendChild(op);
    });
    fKind.value = lesson && eInList(KIND_KEYS, lesson.kind) ? String(lesson.kind) : "reading";
    const fReq = eEl("input");
    fReq.type = "checkbox";
    fReq.checked = lesson ? Number(lesson.required) === 1 : true;
    fReq.setAttribute("aria-label", T("lms.e.requiredFlag"));
    const fDur = eEl("input");
    fDur.type = "number";
    fDur.min = "0";
    fDur.style.width = "120px";
    fDur.value = lesson && lesson.durationMinutes != null ? String(lesson.durationMinutes) : "";
    fDur.setAttribute("aria-label", T("lms.e.durationMinutes"));
    const fSort = eEl("input");
    fSort.type = "number";
    fSort.min = "0";
    fSort.style.width = "120px";
    fSort.value = lesson && lesson.sortIndex != null ? String(lesson.sortIndex) : "";
    fSort.setAttribute("aria-label", T("lms.e.sortIndex"));
    fSort.setAttribute("placeholder", T("lms.e.sortAutoHint"));
    fSort.setAttribute("data-i18n-attr", "placeholder:lms.e.sortAutoHint");
    const fChapter = eEl("select");
    fChapter.setAttribute("aria-label", T("lms.e.moveToChapter"));
    (EDIT.chapters || []).forEach((ch, i) => {
      ch = ch || {};
      const op = eEl("option", null, String(i + 1) + " · " + String(ch.title == null ? "-" : ch.title));
      op.value = ch.id != null ? String(ch.id) : "";
      fChapter.appendChild(op);
    });
    if (chapter && chapter.id != null) fChapter.value = String(chapter.id);
    else if (lesson && lesson.chapterId != null) fChapter.value = String(lesson.chapterId);
    const mkRow = (labelKey, input) => {
      const row = eEl("div", "form-row");
      row.style.marginBottom = "6px";
      const lab = eEl("label", null, T(labelKey));
      lab.style.cssText = "min-width:120px";
      eI18n(lab, labelKey);
      row.appendChild(lab);
      row.appendChild(input);
      box.appendChild(row);
    };
    mkRow("lms.e.lessonTitle", fTitle);
    mkRow("lms.e.kind", fKind);
    mkRow("lms.e.moveToChapter", fChapter);
    mkRow("lms.e.requiredFlag", fReq);
    mkRow("lms.e.durationMinutes", fDur);
    mkRow("lms.e.sortIndex", fSort);
    const saveFn = async () => {
      const title = String(fTitle.value || "").trim();
      if (!title) { toast(T("lms.e.titleRequired"), false); return; }
      const kind = String(fKind.value || "reading");
      if (!eInList(KIND_KEYS, kind)) { toast(T("lms.saveFailed"), false); return; }
      const durRaw = String(fDur.value || "").trim();
      const durNum = Number(durRaw);
      const sortRaw = String(fSort.value || "").trim();
      const sortNum = Number(sortRaw);
      const payload = { title, kind, required: !!fReq.checked };
      payload.durationMinutes = durRaw === "" ? null : (Number.isInteger(durNum) && durNum >= 0 ? durNum : null);
      if (sortRaw !== "" && Number.isInteger(sortNum) && sortNum >= 0) payload.sortIndex = sortNum;
      const targetChapter = String(fChapter.value || "");
      if (lesson && lesson.id != null) {
        payload.rev = Number(lesson.rev) || 0;
        if (targetChapter && targetChapter !== String(lesson.chapterId == null ? "" : lesson.chapterId)) payload.chapterId = targetChapter;
        const { resp, body } = await api("/api/learn/lessons/" + encodeURIComponent(String(lesson.id)),
          { method: "PUT", body: JSON.stringify(payload) });
        if (resp.ok) { toast(T("lms.e.structDone")); Modal.close(); reloadStructure(); }
        else toast(eErrText(body, "lms.saveFailed", resp.status), false);
        return;
      }
      const cid = targetChapter || (chapter && chapter.id != null ? String(chapter.id) : "");
      if (!cid) { toast(T("lms.e.titleRequired"), false); return; }
      const { resp, body } = await api("/api/learn/chapters/" + encodeURIComponent(cid) + "/lessons",
        { method: "POST", body: JSON.stringify(payload) });
      if (resp.ok) { toast(T("lms.e.structDone")); Modal.close(); reloadStructure(); }
      else toast(eErrText(body, "lms.saveFailed", resp.status), false);
    };
    Modal.open({
      title: lesson ? T("lms.e.editLesson") : T("lms.e.newLesson"),
      bodyEl: box,
      actions: [
        { label: T("取消"), kind: "ghost", onClick: () => { Modal.close(); } },
        { label: T("保存"), onClick: saveFn },
      ],
    });
  }

  async function deleteLmsLesson(lesson) {
    lesson = lesson || {};
    const ok = await Dialog.confirm({
      message: T("lms.e.deleteLessonConfirm") + String(lesson.title == null ? "" : lesson.title) + T("lms.e.deleteLessonPost"),
      danger: true,
    });
    if (!ok) return;
    const { resp, body } = await api("/api/learn/lessons/" + encodeURIComponent(String(lesson.id == null ? "" : lesson.id)), { method: "DELETE" });
    if (resp.ok || resp.status === 204) { toast(T("lms.e.structDeleted")); reloadStructure(); }
    else toast(eErrText(body, "lms.saveFailed", resp.status), false);
  }

  /* 资源引用管理：GET/POST /lessons/{id}/resources + DELETE /resources/{id}（解引用不删源，L1.3 不变式①）。 */
  function openLmsResources(lesson) {
    lesson = lesson || {};
    const lid = lesson.id != null ? String(lesson.id) : "";
    if (!lid) return;
    const box = eEl("div");
    const hint = eEl("div", "msg", T("lms.e.resNoteHint"));
    hint.style.marginBottom = "8px";
    box.appendChild(hint);
    const listBox = eEl("div");
    listBox.id = "lmsResList";
    const addRow = eRow();
    const fDomain = eEl("select");
    fDomain.setAttribute("aria-label", T("lms.e.resDomain"));
    RES_DOMAINS.forEach(d => {
      const op = eEl("option", null, d);
      op.value = d;
      fDomain.appendChild(op);
    });
    const fRole = eEl("select");
    fRole.setAttribute("aria-label", T("lms.e.resRole"));
    RES_ROLES.forEach(r => {
      const op = eEl("option", null, r);
      op.value = r;
      fRole.appendChild(op);
    });
    const fRef = eEl("input");
    fRef.style.width = "180px";
    fRef.setAttribute("placeholder", T("lms.e.resRef"));
    fRef.setAttribute("aria-label", T("lms.e.resRef"));
    fRef.setAttribute("data-i18n-attr", "placeholder:lms.e.resRef");
    const fNote = eEl("input");
    fNote.style.width = "140px";
    fNote.setAttribute("placeholder", T("lms.e.resNote"));
    fNote.setAttribute("aria-label", T("lms.e.resNote"));
    fNote.setAttribute("data-i18n-attr", "placeholder:lms.e.resNote");
    const doAdd = async () => {
      const ref = String(fRef.value || "").trim();
      if (!ref) { toast(T("lms.e.refRequired"), false); return; }
      const payload = {
        resourceDomain: String(fDomain.value || "media"),
        resourceRef: ref,
        resourceRole: String(fRole.value || "primary"),
      };
      const note = String(fNote.value || "").trim();
      if (note) payload.note = note;
      const { resp, body } = await api("/api/learn/lessons/" + encodeURIComponent(lid) + "/resources",
        { method: "POST", body: JSON.stringify(payload) });
      if (resp.ok) { fRef.value = ""; fNote.value = ""; toast(T("lms.e.resourceAdded")); refreshLmsResources(lid, listBox); }
      else toast(eErrText(body, "lms.saveFailed", resp.status), false);
    };
    const addBtn = eBtn(T("lms.e.addResourceBtn"), "", doAdd);
    eI18n(addBtn, "lms.e.addResourceBtn");
    addRow.appendChild(fDomain);
    addRow.appendChild(fRole);
    addRow.appendChild(fRef);
    addRow.appendChild(fNote);
    addRow.appendChild(addBtn);
    box.appendChild(addRow);
    box.appendChild(listBox);
    Modal.open({ title: T("lms.e.resources") + " · " + String(lesson.title == null ? "" : lesson.title), bodyEl: box });
    refreshLmsResources(lid, listBox);
  }

  async function refreshLmsResources(lid, listBox) {
    if (!listBox || typeof listBox.appendChild !== "function") return;
    listBox.innerHTML = "";
    const { resp, body } = await api("/api/learn/lessons/" + encodeURIComponent(lid) + "/resources?limit=100");
    if (!resp.ok) {
      listBox.appendChild(eEl("div", "msg", eErrText(body, "lms.loadFailed", resp.status)));
      return;
    }
    const items = (body && body.data && Array.isArray(body.data.items)) ? body.data.items : [];
    renderManageRows(listBox, items, {
      label: (r) => {
        r = r || {};
        return String(r.resourceDomain == null ? "-" : r.resourceDomain) + " · " + String(r.resourceRef == null ? "-" : r.resourceRef);
      },
      extras: (r) => {
        r = r || {};
        return [eMeta(" " + String(r.resourceRole == null ? "" : r.resourceRole) + (r.note ? " · " + String(r.note) : ""))];
      },
      ops: (r) => [mkGhostSm(T("移除"), async () => {
        r = r || {};
        if (!(await Dialog.confirm({ message: T("lms.e.deleteResourceConfirm") + String(r.resourceRef == null ? "" : r.resourceRef) + T("lms.e.deleteResourcePost"), danger: true }))) return;
        const r2 = await api("/api/learn/resources/" + encodeURIComponent(String(r.id == null ? "" : r.id)), { method: "DELETE" });
        if (r2.resp.ok || r2.resp.status === 204) { toast(T("lms.e.structDeleted")); refreshLmsResources(lid, listBox); }
        else toast(eErrText(r2.body, "lms.saveFailed", r2.resp.status), false);
      })],
      empty: "lms.e.noResources",
    });
  }

  /* ===== ② 作业提交/批改（B3 端点：GET submissions 教师全量/学生本人；PUT 批改四态不跳态） ===== */
  async function openLmsSubmissions(assignment) {
    ensureLmsEditUI();
    if ((!assignment || assignment.id == null) && HX.lms && typeof HX.lms.currentDetail === "function") {
      const d = HX.lms.currentDetail();
      const list = (d && Array.isArray(d.assignments)) ? d.assignments : [];
      assignment = list.find(a => a && a.id != null) || null;
    }
    if (!assignment || assignment.id == null) return;
    const wrap = eShowSubWrap(true);
    if (!wrap) return;
    wrap.innerHTML = "";
    wrap.appendChild(eEl("div", "msg", T("加载中…")));
    const me = await eMe();
    let canGrade = false;
    let courseId = String(assignment.courseId == null ? "" : assignment.courseId);
    try {
      const c = await api("/api/learn/courses/" + encodeURIComponent(courseId));
      if (c.resp.ok) {
        const cv = (c.body && c.body.data) || {};
        canGrade = !!me && String(cv.ownerUserId == null ? "" : cv.ownerUserId) === me;
        if (!canGrade) {
          const m = await api("/api/learn/courses/" + encodeURIComponent(courseId) + "/members?limit=100");
          if (m.resp.ok) {
            const rows = (m.body && m.body.data && Array.isArray(m.body.data.items)) ? m.body.data.items : [];
            canGrade = rows.some(x => x && String(x.userId) === me && String(x.role) === "teacher" && String(x.status) === "active");
          }
        }
      }
    } catch (e) { /* 角色探测失败按学生视角（服务端仍强制 404） */ }
    const { resp, body } = await api("/api/learn/assignments/" + encodeURIComponent(String(assignment.id)) + "/submissions?limit=100");
    if (!resp.ok) {
      wrap.innerHTML = "";
      failMsg(wrap, eErrText(body, "lms.loadFailed", resp.status), () => { openLmsSubmissions(assignment); });
      return;
    }
    const items = (body && body.data && Array.isArray(body.data.items)) ? body.data.items : [];
    if (!canGrade && items.some(x => x && String(x.userId) !== me)) canGrade = true; /* 推断：他人行可见=作者侧 */
    SUB = { assignment, items, canGrade, me };
    renderLmsSubPanel(wrap);
  }

  function closeLmsSubmissions() {
    eShowSubWrap(false);
    const cid = SUB.assignment && SUB.assignment.courseId != null ? String(SUB.assignment.courseId) : "";
    if (HX.lms && HX.lms.openLmsCourse && cid) HX.lms.openLmsCourse(cid);
    else if (HX.lms && HX.lms.loadLmsCourses) HX.lms.loadLmsCourses();
  }

  function renderLmsSubPanel(wrap) {
    const a = SUB.assignment || {};
    const head = eEl("div", "page-head");
    /* 第283轮·R2：提交面板返回钮独立行收编入 page-head 工具行（第280轮三处返回行收编的同款第4处；处理器不变）。 */
    const subActions = eEl("div", "page-actions");
    const backBtn = eBtn(T("lms.back"), "ghost", () => { closeLmsSubmissions(); });
    eI18n(backBtn, "lms.back");
    subActions.appendChild(backBtn);
    head.appendChild(eEl("h1", null, T("lms.g.submissions") + " · " + String(a.title == null ? "" : a.title)));
    const metaBits = [];
    if (a.submissionType != null) metaBits.push(T("lms.submit") + ": " + T("lms.sub." + String(a.submissionType)));
    if (a.dueAt) metaBits.push(T("lms.dueAt") + ": " + eFmt(a.dueAt));
    if (a.maxScore != null) metaBits.push(T("lms.maxScore") + ": " + a.maxScore);
    if (Number(a.allowLate) === 1) metaBits.push(T("lms.allowLate"));
    metaBits.push(SUB.canGrade ? T("lms.g.teacherHint") : T("lms.g.studentHint"));
    head.appendChild(eEl("div", "desc", metaBits.join(" · ")));
    head.appendChild(subActions);
    wrap.appendChild(head);
    const box = eEl("div", "card");
    box.appendChild(eI18n(eEl("h2", null, T(SUB.canGrade ? "lms.g.submissions" : "lms.g.myHistory")), SUB.canGrade ? "lms.g.submissions" : "lms.g.myHistory"));
    box.appendChild(renderLmsSubmissionRows(SUB.items, { canGrade: SUB.canGrade, me: SUB.me, maxScore: a.maxScore }));
    wrap.appendChild(box);
  }

  /* 提交行渲染（纯函数；hostile 安全——probe 覆盖 null 字段类）。opts: {canGrade, me, maxScore}。 */
  function renderLmsSubmissionRows(items, opts) {
    opts = opts || {};
    const box = eEl("div");
    const list = Array.isArray(items) ? items : [];
    if (!list.length) {
      box.appendChild(EmptyState.node({ text: T("lms.g.noSubmissions") }));
      return box;
    }
    list.forEach(s => {
      s = s || {};
      const st = String(s.status == null ? "" : s.status);
      const row = eEl("div");
      row.style.cssText = "padding:6px 0;border-bottom:1px solid var(--color-line, #ddd)";
      const head = eRow();
      head.appendChild(eEl("b", null, String(s.userId == null ? "-" : s.userId)));
      head.appendChild(eMeta(T("lms.g.version") + " #" + (s.version != null ? s.version : "-")));
      head.appendChild(eStatusPill(st));
      if (s.submittedAt) head.appendChild(eMeta(T("lms.g.submittedAt") + ": " + eFmt(s.submittedAt)));
      if (s.score != null) head.appendChild(eMeta(T("lms.g.score") + ": " + s.score + (opts.maxScore != null ? " / " + opts.maxScore : "")));
      row.appendChild(head);
      const payloadBits = [];
      if (s.contentText != null && String(s.contentText) !== "") payloadBits.push(String(s.contentText).slice(0, 120));
      if (s.fileKey != null && String(s.fileKey) !== "") payloadBits.push(T("lms.g.payloadFile") + ": " + String(s.fileKey));
      if (s.url != null && String(s.url) !== "") payloadBits.push(T("lms.g.payloadUrl") + ": " + String(s.url));
      if (payloadBits.length) row.appendChild(eEl("div", "msg", payloadBits.join(" · ")));
      if (s.feedback != null && String(s.feedback) !== "") {
        row.appendChild(eMeta(T("lms.g.feedback") + ": " + String(s.feedback)));
      }
      const ops = eRow();
      if (opts.canGrade && (st === "submitted" || st === "graded")) {
        const gradeBtn = eBtn(T("lms.g.grade"), "", () => { openLmsGradeModal(s); });
        eI18n(gradeBtn, "lms.g.grade");
        ops.appendChild(gradeBtn);
      } else if (opts.canGrade && st === "draft") {
        ops.appendChild(eMeta(T("lms.g.draftNote")));
      } else if (opts.canGrade && st === "returned") {
        ops.appendChild(eMeta(T("lms.g.returnedNote")));
      }
      row.appendChild(ops);
      box.appendChild(row);
    });
    return box;
  }

  /* 批改模态：PUT /submissions/{id} {status:graded|returned, score?, feedback?}——graded 必带 score（服务端 422 校验）。 */
  function openLmsGradeModal(sub) {
    sub = sub || {};
    if (sub.id == null) return;
    const maxScore = SUB.assignment && SUB.assignment.maxScore != null ? SUB.assignment.maxScore : null;
    const box = eEl("div");
    const payloadBits = [];
    if (sub.contentText != null && String(sub.contentText) !== "") payloadBits.push(String(sub.contentText));
    if (sub.fileKey != null && String(sub.fileKey) !== "") payloadBits.push(T("lms.g.payloadFile") + ": " + String(sub.fileKey));
    if (sub.url != null && String(sub.url) !== "") payloadBits.push(T("lms.g.payloadUrl") + ": " + String(sub.url));
    const pre = eEl("div", "msg");
    pre.style.cssText = "white-space:pre-wrap;margin-bottom:8px;max-height:160px;overflow:auto";
    pre.textContent = payloadBits.length ? payloadBits.join("\n") : T("lms.x.noAnswer");
    box.appendChild(pre);
    const fStatus = eEl("select");
    fStatus.setAttribute("aria-label", T("lms.g.status"));
    ["graded", "returned"].forEach(v => {
      const op = eEl("option", null, T("lms.g.status." + v));
      op.value = v;
      eI18n(op, "lms.g.status." + v);
      fStatus.appendChild(op);
    });
    fStatus.value = String(sub.status) === "graded" ? "graded" : "returned";
    const fScore = eEl("input");
    fScore.type = "number";
    fScore.min = "0";
    if (maxScore != null) fScore.max = String(maxScore);
    fScore.style.width = "120px";
    fScore.value = sub.score != null ? String(sub.score) : "";
    fScore.setAttribute("aria-label", T("lms.g.score"));
    const fFeedback = eEl("textarea");
    fFeedback.style.cssText = "width:100%;min-height:80px";
    fFeedback.value = sub.feedback != null ? String(sub.feedback) : "";
    fFeedback.setAttribute("placeholder", T("lms.g.feedbackPlaceholder"));
    fFeedback.setAttribute("aria-label", T("lms.g.feedback"));
    fFeedback.setAttribute("data-i18n-attr", "placeholder:lms.g.feedbackPlaceholder");
    const mkRow = (labelKey, input) => {
      const row = eEl("div", "form-row");
      row.style.marginBottom = "6px";
      const lab = eEl("label", null, T(labelKey));
      lab.style.cssText = "min-width:120px";
      eI18n(lab, labelKey);
      row.appendChild(lab);
      row.appendChild(input);
      box.appendChild(row);
    };
    mkRow("lms.g.status", fStatus);
    mkRow(maxScore != null ? T("lms.g.score") + "（≤" + maxScore + "）" : "lms.g.score", fScore);
    mkRow("lms.g.feedback", fFeedback);
    const saveFn = async () => {
      const status = String(fStatus.value || "returned");
      const payload = { status };
      if (status === "graded") {
        const scoreRaw = String(fScore.value || "").trim();
        const scoreNum = Number(scoreRaw);
        if (scoreRaw === "" || !Number.isInteger(scoreNum) || scoreNum < 0) { toast(T("lms.g.scoreRequired"), false); return; }
        payload.score = scoreNum;
      }
      const fb = String(fFeedback.value || "").trim();
      if (fb) payload.feedback = fb;
      const { resp, body } = await api("/api/learn/submissions/" + encodeURIComponent(String(sub.id)),
        { method: "PUT", body: JSON.stringify(payload) });
      if (resp.ok) {
        toast(T("lms.g.saveDone"));
        Modal.close();
        if (SUB.assignment) openLmsSubmissions(SUB.assignment);
      } else {
        toast(eErrText(body, "lms.saveFailed", resp.status), false);
      }
    };
    Modal.open({
      title: T("lms.g.gradingTitle") + " · " + String(sub.userId == null ? "" : sub.userId) + " #" + (sub.version != null ? sub.version : ""),
      bodyEl: box,
      actions: [
        { label: T("取消"), kind: "ghost", onClick: () => { Modal.close(); } },
        { label: T("保存"), onClick: saveFn },
      ],
    });
  }

  /* ===== 语言切换：面板可见时按新语言重绘（同 view-lms 承接） ===== */
  document.addEventListener("hermitix:langchange", () => {
    const subWrap = $("lmsSubWrap");
    if (subWrap && subWrap.classList && !subWrap.classList.contains("hide") && SUB.assignment) {
      openLmsSubmissions(SUB.assignment);
      return;
    }
    const editWrap = $("lmsEditWrap");
    if (editWrap && editWrap.classList && !editWrap.classList.contains("hide") && EDIT.courseId) {
      openLmsStructure(EDIT.courseId);
    }
  });

  HX.lmsEdit = Object.assign(HX.lmsEdit || {}, {
    openLmsStructure, renderLmsEditOutline, openLmsSubmissions, renderLmsSubmissionRows,
  });

  /* 加载期一次性动态接线（defer 脚本——DOM 已就绪）；守卫幂等，harness stub 环境安全空转。 */
  ensureLmsEditUI();
})();
