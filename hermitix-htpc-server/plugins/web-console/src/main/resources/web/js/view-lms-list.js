/* ===== js/view-lms-list.js — G6 LMS · 课程列表（筛选工具条 + 分页 + 课程卡；LRN-01 浏览批自 view-lms.js 拆分）=====
 * 蓝图：LMS主体契约设计-2026-12-16-分册1 §5 前端契约 + §3 API 契约（LmsCourseEndpoints.listCourses 实读：
 * q/status/category/tag/difficulty 过滤参 AND 并存 + limit/offset 分页；courseView=category/tags/difficulty +
 * totalLessons/completedLessons/progressPercent（LRN-01；dev01 实测：category 不区分大小写全等/tag 任一命中/
 * difficulty 三值枚举 beginner|intermediate|advanced，非法 422 信封顶层 message 透传）。
 * 范围：课程列表 GET /api/learn/courses——筛选工具条（搜索/状态/分类/标签/难度）+ 分页 + 课程卡
 * （分类/标签/难度已设置才显示，未设置/缺字段隐藏降级）。
 * 信封纪律（fe-fm 教训）：api() 返回 body={code,message,data}——数据字段一律 body.data.X；错误消息信封顶层 body.message。
 * 分页={items,limit,offset}（无 total → 按返回 items 长度判翻页）。
 * 接线：view-lms.js ensureLmsUI 调 buildLmsListControls(actions) 建工具条（本文件须先于 view-lms.js 加载；
 * HX.lms 保留 loadLmsCourses/renderLmsCourseCard 委托——view-lms-edit/view-lms-exam/app.js 别名表引用零改动）。
 * render-harness：fns=loadLmsCourses；probes=renderLmsCourseCard hostile 字面量（含三字段降级）/taxonomy 字面量/
 * buildLmsListControls 控件数断言。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM）；行内直连事件，不改 app.js 别名表。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  const PAGE_SIZE = 20;
  const VIS_KEYS = ["private", "family", "shared"];
  const STATUS_KEYS = ["draft", "published", "archived"];
  const DIFFICULTY_KEYS = ["beginner", "intermediate", "advanced"];
  const LMS_STATE = { q: "", status: "", category: "", tag: "", difficulty: "", offset: 0, items: [] };

  /* ===== 工具（view-lms.js 同形态；IIFE 隔离故不复用） ===== */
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
  function lmsSetMsg(text) { const el = $("lmsMsg"); if (el) el.textContent = text || ""; }
  function lmsErrText(body, fallbackKey, status) { return ((body && body.message) || T(fallbackKey)) + " (HTTP " + status + ")"; }
  function lmsInList(keys, v) { return keys.indexOf(String(v == null ? "" : v)) >= 0; }
  function lmsStatusPill(status) {
    return lmsInList(STATUS_KEYS, status) ? lmsPill(T("lms.status." + status), status === "published") : null;
  }
  function lmsVisibilityPill(vis) { return lmsInList(VIS_KEYS, vis) ? lmsPill(T("lms.visibility." + vis), false) : null; }
  /* LRN-01 难度 pill：三值枚举翻译；非枚举/未设置 → null（隐藏，不显裸值）。 */
  function lmsDifficultyPill(d) {
    return lmsInList(DIFFICULTY_KEYS, d) ? lmsPill(T("lms.difficulty." + d), false) : null;
  }
  /* LRN-01 标签展示口径：数组 → trim 去空 → " / " 连接（domain-docs 标签展示同形态）；非数组/未设置 → ""。 */
  function lmsTagsText(tags) {
    const list = (Array.isArray(tags) ? tags : []).map(t => String(t == null ? "" : t).trim()).filter(t => t !== "");
    return list.join(" / ");
  }

  /* ===== 筛选工具条（搜索/状态/分类/标签/难度；AND 组合，任一筛选变更重置 offset） =====
   * view-lms.js ensureLmsUI 调用；文本框 Enter/change 触发（原搜索框同形态），下拉 change 触发。 */
  function buildLmsListControls(actions) {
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
    /* LRN-01：分类/标签文本筛选（服务端 trim 后不区分大小写全等；tag 任一命中）。 */
    const catIn = lmsEl("input");
    catIn.id = "lmsCategoryFilter";
    catIn.type = "search";
    catIn.style.width = "130px";
    catIn.setAttribute("aria-label", T("lms.categoryFilter"));
    catIn.setAttribute("placeholder", T("lms.categoryFilter"));
    catIn.setAttribute("data-i18n-attr", "placeholder:lms.categoryFilter");
    actions.appendChild(catIn);
    const tagIn = lmsEl("input");
    tagIn.id = "lmsTagFilter";
    tagIn.type = "search";
    tagIn.style.width = "130px";
    tagIn.setAttribute("aria-label", T("lms.tagFilter"));
    tagIn.setAttribute("placeholder", T("lms.tagFilter"));
    tagIn.setAttribute("data-i18n-attr", "placeholder:lms.tagFilter");
    actions.appendChild(tagIn);
    /* LRN-01：难度下拉（三值枚举 + 全部；非法值服务端 422——前端只发枚举/空）。 */
    const diffSel = lmsEl("select");
    diffSel.id = "lmsDifficultyFilter";
    diffSel.setAttribute("aria-label", T("lms.difficultyAll"));
    [["", "lms.difficultyAll"], ["beginner", "lms.difficulty.beginner"], ["intermediate", "lms.difficulty.intermediate"], ["advanced", "lms.difficulty.advanced"]].forEach(o => {
      const op = lmsEl("option", null, T(o[1]));
      op.value = o[0];
      lmsI18n(op, o[1]);
      diffSel.appendChild(op);
    });
    actions.appendChild(diffSel);
    const apply = () => {
      LMS_STATE.q = String(search.value || "").trim();
      LMS_STATE.status = String(sel.value || "");
      LMS_STATE.category = String(catIn.value || "").trim();
      LMS_STATE.tag = String(tagIn.value || "").trim();
      LMS_STATE.difficulty = String(diffSel.value || "");
      LMS_STATE.offset = 0;
      loadLmsCourses();
    };
    search.addEventListener("keydown", (ev) => { if (ev.key === "Enter") apply(); });
    search.addEventListener("change", apply);
    sel.addEventListener("change", apply);
    catIn.addEventListener("keydown", (ev) => { if (ev.key === "Enter") apply(); });
    catIn.addEventListener("change", apply);
    tagIn.addEventListener("keydown", (ev) => { if (ev.key === "Enter") apply(); });
    tagIn.addEventListener("change", apply);
    diffSel.addEventListener("change", apply);
  }

  /* ===== 课程列表（GET /api/learn/courses；信封 body.data.{items,limit,offset}；LRN-01 五过滤参 AND） ===== */
  async function loadLmsCourses() {
    if (HX.lms && HX.lms.ensureLmsUI) HX.lms.ensureLmsUI();
    const box = $("lmsList");
    if (!box) return;
    lmsSetMsg("");
    box.innerHTML = "";
    box.appendChild(EmptyState.node({ text: T("加载中…") }));
    let data = null;
    let errMsg = "";
    try {
      const url = "/api/learn/courses?limit=" + PAGE_SIZE + "&offset=" + LMS_STATE.offset +
        "&q=" + encodeURIComponent(LMS_STATE.q || "") + "&status=" + encodeURIComponent(LMS_STATE.status || "") +
        "&category=" + encodeURIComponent(LMS_STATE.category || "") +
        "&tag=" + encodeURIComponent(LMS_STATE.tag || "") +
        "&difficulty=" + encodeURIComponent(LMS_STATE.difficulty || "");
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
      EmptyState.show(box, { text: T("lms.empty"), action: { label: T("lms.newCourse"), onAct: () => { if (HX.lms && HX.lms.openLmsCourseForm) HX.lms.openLmsCourseForm(null); } } });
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

  /* 课程卡（LRN-01：总课时 + 完成%；LRN-01 浏览批：分类/标签/难度显示——难度 pill 头部行、分类/标签 meta 行；
   * 已设置才显示，未设置/缺字段隐藏降级；hostile 字面量安全——probe 覆盖 null 字段类）。 */
  function renderLmsCourseCard(c) {
    c = c || {};
    const card = lmsEl("div", "card");
    const head = lmsEl("div", "form-row");
    head.appendChild(lmsEl("b", null, String(c.title == null ? "-" : c.title)));
    const stPill = lmsStatusPill(c.status);
    if (stPill) head.appendChild(stPill);
    const visPill = lmsVisibilityPill(c.visibility);
    if (visPill) head.appendChild(visPill);
    const diffPill = lmsDifficultyPill(c.difficulty);
    if (diffPill) head.appendChild(diffPill);
    card.appendChild(head);
    if (c.subtitle) card.appendChild(lmsMetaSpan(String(c.subtitle)));
    const total = Number(c.totalLessons) || 0;
    const done = Number(c.completedLessons) || 0;
    const metaBits = [];
    if (c.category) metaBits.push(T("lms.metaCategory") + ": " + String(c.category));
    const tagsText = lmsTagsText(c.tags);
    if (tagsText) metaBits.push(T("lms.metaTags") + ": " + tagsText);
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
    const openBtn = lmsBtn(T("查看"), "ghost", () => { if (HX.lms && HX.lms.openLmsCourse) HX.lms.openLmsCourse(c.id); });
    lmsI18n(openBtn, "查看");
    ops.appendChild(openBtn);
    card.appendChild(ops);
    return card;
  }

  HX.lmsList = Object.assign(HX.lmsList || {}, {
    buildLmsListControls, loadLmsCourses, renderLmsPager, renderLmsCourseCard,
    /* 列表状态访问器——view-lms.js openLmsCourse 无参回退/currentCourseId 用（LRN-01 浏览批拆分）。 */
    items: () => LMS_STATE.items,
  });
})();
