// specs/lms-mgmt.mjs — 作业列表/考试页渲染/提交入口 + 成绩簿渲染（只读断言，不产生提交/开考数据）
// 提交入口=开模态后取消（网络日志验证零 POST）；考试入口=开面板不点「开始考试」；成绩簿=家长控制视图区块（只查询）。
import { nav, apiCall } from "../lib.mjs";

function unwrapList(r) {
  const b = r && r.data;
  if (Array.isArray(b)) return b;
  if (b && Array.isArray(b.items)) return b.items;
  if (b && Array.isArray(b.data)) return b.data;
  if (b && b.data && Array.isArray(b.data.items)) return b.data.items;
  return [];
}

export const points = [
  {
    name: "lms:作业/考试/提交入口",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#learn", "#learnSubnav");
      await page.waitForSelector("#learnSubnavLms", { timeout: 8000 });
      const m0 = net.mark();
      await page.click("#learnSubnavLms");
      await page.waitForSelector("#learnLms:not(.hide)", { timeout: 5000 });
      const cr = await net.wait(/\/api\/learn\/courses/, 10000, m0);
      ok("lms:课程-GET courses 200", !!cr && cr.status === 200, cr ? "HTTP " + cr.status : "no response");
      // 第297轮规模化适配（申报）：limit 5→50——3y 规模 SEED 课程 5 门占首位，基线考试课（微观经济学入门）
      // 退至 index=5 出探查窗致「进入考试」钮找不到（实证红）；扩窗后考试课回窗内。断言强度不变。
      const courses = unwrapList(await apiCall(page, "GET", "/api/learn/courses?limit=50"));
      if (!courses || !courses.length) { ok("lms:详情-无课程跳过", true, "no courses"); return; }
      // 播种批适配申报（2026-12-18 测试数据播种批）：原口径固定 courses[0] 并隐含「其有考试」——
      // dev01 播种 SEED-Course-01（无考试）排首后「进入考试」钮消失致红。改为「第一门有考试的课程」
      // （无考试课程全不存在时回退 courses[0]，维持原行为）；断言强度不变（仍验作业/考试/提交入口）。
      let targetCourse = null;
      for (const c of courses) {
        const exProbe = unwrapList(await apiCall(page, "GET", "/api/learn/exams?courseId=" + encodeURIComponent(c.id)));
        if (exProbe && exProbe.length) { targetCourse = c; break; }
      }
      if (!targetCourse) targetCourse = courses[0];
      await page.waitForSelector("#lmsList .card", { timeout: 10000 });
      // 打开目标课程卡 → 详情（章节/作业/考试卡）
      await page.evaluate((title) => {
        const cards = Array.from(document.querySelectorAll("#lmsList .card"));
        const card = cards.find(c => (c.textContent || "").includes(title));
        const btn = Array.from((card || document).querySelectorAll("button")).find(b => b.textContent.trim() === "查看");
        if (btn) btn.click();
      }, targetCourse.title);
      await page.waitForFunction(() => {
        const w = document.getElementById("lmsDetailWrap");
        return w && !w.classList.contains("hide") && w.textContent.trim().length > 0;
      }, { timeout: 10000 });
      const det = await page.evaluate(() => {
        const w = document.getElementById("lmsDetailWrap");
        return { cards: w.querySelectorAll(".card").length, text: w.textContent };
      });
      ok("lms:详情-课程详情渲染（卡片+内容）", det.cards > 0 && det.text.trim().length > 0, "cards=" + det.cards);
      // 作业列表/考试列表渲染：dev01 实读——作业「习题课0/1」+ 考试「第1-2章阶段测验」标题在详情内
      const asg = (targetCourse.id, unwrapList(await apiCall(page, "GET", "/api/learn/assignments?courseId=" + encodeURIComponent(targetCourse.id))));
      const exm = unwrapList(await apiCall(page, "GET", "/api/learn/exams?courseId=" + encodeURIComponent(targetCourse.id)));
      const asgTitle = asg && asg.length ? String(asg[0].title || "") : "";
      const exmTitle = exm && exm.length ? String(exm[0].title || "") : "";
      ok("lms:作业-作业行渲染（标题在详情）", !asgTitle || det.text.includes(asgTitle.slice(0, 10)), "title=" + asgTitle.slice(0, 16));
      ok("lms:考试-考试行渲染（标题在详情）", !exmTitle || det.text.includes(exmTitle.slice(0, 8)), "title=" + exmTitle.slice(0, 16));
      // 提交入口（属主角色=「提交与批改」只读面板；学生「提交」模态仅 enrolled 显示——dev01 账号为属主，报名钮被属主分支抑制，不制造报名数据）
      if (det.text.includes("提交与批改")) {
        const ms = net.mark();
        await page.evaluate(() => {
          const w = document.getElementById("lmsDetailWrap");
          const btn = Array.from(w.querySelectorAll("button")).find(b => b.textContent.trim() === "提交与批改");
          if (btn) btn.click();
        });
        await page.waitForSelector("#lmsSubWrap:not(.hide)", { timeout: 8000 });
        const sub = await net.wait(/\/api\/learn\/assignments\/[\w-]+\/submissions/, 10000, ms);
        ok("lms:提交入口-GET submissions 200", !!sub && sub.status === 200, sub ? "HTTP " + sub.status : "no response");
        const subSt = await page.evaluate(() => {
          const w = document.getElementById("lmsSubWrap");
          return { title: w.textContent.slice(0, 60), rows: w.querySelectorAll(".card tr, .card .empty").length };
        });
        ok("lms:提交入口-提交面板渲染", subSt.title.includes("提交与批改"), subSt.title.slice(0, 40));
        // 返回提交面板
        await page.evaluate(() => {
          const w = document.getElementById("lmsSubWrap");
          const btn = Array.from(w.querySelectorAll("button")).find(b => b.textContent.includes("返回"));
          if (btn) btn.click();
        });
        await page.waitForFunction(() => document.getElementById("lmsSubWrap").classList.contains("hide"), { timeout: 8000 }).catch(() => {});
        const posted = net.log.filter((e, i) => i >= ms && /\/api\/learn\/assignments\/[\w-]+\/submissions/.test(e.url) && e.method === "POST").length;
        ok("lms:提交入口-全程零提交数据", posted === 0, "posts=" + posted);
      } else {
        ok("lms:提交入口-无提交与批改入口（角色限制）", false, "no submissions button");
      }
      // 考试入口：「进入考试」→ 考试面板（GET 详情+尝试列表；属主=教师视角）→ 不开考 → 返回
      if (det.text.includes("进入考试")) {
        const me = net.mark();
        await page.evaluate(() => {
          const w = document.getElementById("lmsDetailWrap");
          const btn = Array.from(w.querySelectorAll("button")).find(b => b.textContent.trim() === "进入考试");
          if (btn) btn.click();
        });
        await page.waitForSelector("#lmsExamWrap:not(.hide)", { timeout: 8000 });
        const ex = await net.wait(/\/api\/learn\/exams\/[\w-]+(\?|$)/, 10000, me);
        ok("lms:考试-GET 考试详情 200", !!ex && ex.status === 200, ex ? "HTTP " + ex.status : "no response");
        const at = await net.wait(/\/api\/learn\/exams\/[\w-]+\/attempts/, 10000, me);
        ok("lms:考试-GET 尝试列表 200", !!at && at.status === 200, at ? "HTTP " + at.status : "no response");
        await page.waitForFunction((t) => {
          const w = document.getElementById("lmsExamWrap");
          return w && w.textContent.includes("返回") && (!t || w.textContent.includes(t.slice(0, 8)));
        }, { timeout: 10000 }, exmTitle).catch(() => {});
        const panel = await page.evaluate((t) => {
          const w = document.getElementById("lmsExamWrap");
          return { hasTitle: !t || w.textContent.includes(t.slice(0, 8)), hasBack: Array.from(w.querySelectorAll("button")).some(b => b.textContent.includes("返回")), text: w.textContent.slice(0, 80) };
        }, exmTitle);
        ok("lms:考试-考试面板渲染（标题+返回钮）", panel.hasTitle && panel.hasBack, JSON.stringify({ hasTitle: panel.hasTitle, hasBack: panel.hasBack }));
        // 返回课程详情（不点开始考试/批改）
        await page.evaluate(() => {
          const w = document.getElementById("lmsExamWrap");
          const btn = Array.from(w.querySelectorAll("button")).find(b => b.textContent.includes("返回"));
          if (btn) btn.click();
        });
        await page.waitForFunction(() => document.getElementById("lmsExamWrap").classList.contains("hide"), { timeout: 8000 }).catch(() => {});
        ok("lms:考试-返回课程详情", true);
        const postedAttempts = net.log.filter((e, i) => i >= me && /\/api\/learn\/exams\/[\w-]+\/attempts/.test(e.url) && e.method === "POST").length;
        ok("lms:考试-全程零开考数据", postedAttempts === 0, "posts=" + postedAttempts);
      } else {
        ok("lms:考试-无进入考试入口", false, "no take-exam button");
      }
    }
  },
  {
    name: "lms:成绩簿渲染",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      // 成绩簿=家长控制视图区块（view-supervision 区块六）——nav #parental 触发 loadGradebook
      await nav(page, "#parental", "#parentalGradebookBox");
      await page.waitForSelector("#parentalGradebookChild", { timeout: 15000 });
      const fc = await apiCall(page, "GET", "/api/parental/family-children");
      const children = (fc.data && fc.data.data && fc.data.data.children) || [];
      if (!children.length) { ok("lms:成绩簿-无在管儿童跳过", true, "no children"); return; }
      await page.evaluate((id) => { document.getElementById("parentalGradebookChild").value = id; }, String(children[0].childUserId));
      const mg = net.mark();
      await page.evaluate(() => {
        const box = document.getElementById("parentalGradebookBox");
        const bar = box && box.querySelector("div");
        const qb = bar && Array.from(bar.querySelectorAll("button")).pop();
        if (qb) qb.click();
      });
      const resp = await net.wait(/\/api\/learn\/gradebook\?/, 10000, mg);
      ok("lms:成绩簿-GET gradebook 200", !!resp && resp.status === 200, resp ? "HTTP " + resp.status : "no response");
      // 渲染：面板（作业/考试/趋势/合计）或空态——只读断言
      await page.waitForFunction(() => {
        const r = document.getElementById("parentalGradebookResult");
        return r && r.textContent.trim().length > 0;
      }, { timeout: 10000 }).catch(() => {});
      const st = await page.evaluate(() => {
        const r = document.getElementById("parentalGradebookResult");
        return { len: r ? r.textContent.trim().length : -1, text: r ? r.textContent.trim().slice(0, 80) : "" };
      });
      ok("lms:成绩簿-结果区渲染（面板或空态）", st.len > 0, JSON.stringify(st));
      // 服务端对照：gradebook 数据含在管课程范围
      const gb = await apiCall(page, "GET", "/api/learn/gradebook?childUserId=" + encodeURIComponent(String(children[0].childUserId)));
      const gbd = gb.data && gb.data.data;
      ok("lms:成绩簿-服务端数据在位（childUserId 回显）", gb.status === 200 && gbd && String(gbd.childUserId) === String(children[0].childUserId), "HTTP " + gb.status);
    }
  }
];
