// specs/docs-search-ui.mjs — 第298轮·seed-3y 缺陷 D2/D3 修复验证批（P2 用户可见；修复=domain-docs.js loadDocs tag 接线 + app.js keydown Enter 映射可达）。
// 注册态=注释（裁决⑤·部署后启用）：本 spec 断言的是新前端行为——部署前旧前端点标签不发 tag=（D2 缺陷实况）、
//   INPUT 上 Enter 映射不可达（D3 死代码），三点必红；部署含本批 web-console 版本后转绿。
//   run.js SPEC_FILES 注册行（本批写权外，部署批/主会话追加，置于 seed-3y-scale 注释行同形态）：
//     ["docs-search-ui", "./specs/docs-search-ui.mjs"],
// 功能点：①标签过滤流（点标签→tag= 请求发出→active 态→列表收敛→「全部标签」清除复原·自建数据自清理）
//   ②bookQuery Enter 检索（键入→Enter→/api/books?q= 请求发出且列表命中→复位）
//   ③docQuery Enter 检索（键入→Enter→/api/docs?q= 请求发出且列表命中→复位）。
// 契约依据（后端真值，2026-12-18 dev01 实证）：GET /api/docs?tag=<名> 按 docs_doc_tag.tag 精确匹配（DocMapper.xml
//   searchVisible/searchFulltextVisible 同构 WHERE）；tag 与 q 并存 AND；seed-3y 对照 n>0（SEED-Tag-03 → 5 篇）。
// API 直建文档循 docs-mgmt createDocViaFetch 先例（UI 上传钮 Authorization 缺陷已申报——套件不依赖部署版本）。
import { nav, apiCall } from "../lib.mjs";

const SFX = Date.now().toString(36);

function unwrapList(r) {
  const b = r && r.data;
  if (Array.isArray(b)) return b;
  if (b && Array.isArray(b.items)) return b.items;
  if (b && Array.isArray(b.data)) return b.data;
  if (b && b.data && Array.isArray(b.data.items)) return b.data.items;
  return [];
}

/* 服务端契约直建带标签文档（唯一字节 md；docs-mgmt 同款）。 */
async function createDocViaFetch(page, title, tags) {
  return page.evaluate(async (args) => {
    const token = localStorage.getItem("hermitix_token") || localStorage.getItem("hermitix.token") || "";
    const buf = new TextEncoder().encode("# E2E 文档 " + args.title + "\n唯一内容 " + Date.now() + " " + Math.random() + "\n");
    const r = await fetch("/api/docs/upload?title=" + encodeURIComponent(args.title) + "&tags=" + encodeURIComponent(args.tags || "") + "&format=md", {
      method: "POST",
      headers: { "Content-Type": "application/octet-stream", Authorization: "Bearer " + token },
      body: buf
    });
    const body = await r.json().catch(() => null);
    return { status: r.status, body };
  }, { title, tags });
}

/* 标签树节点点击（seed-3y-scale 探针同款：querySelectorAll 按 data-id 定位 → 原生 click 走 ACTIONS 委托）。 */
async function clickTagNode(page, id) {
  await page.evaluate((tid) => {
    const b = Array.from(document.querySelectorAll("#docTagTree .cat-node")).find((x) => x.getAttribute("data-id") === tid);
    if (b) b.click();
  }, id);
}

/* 「全部标签」根钮点击（data-id 空=清除过滤入口；index.html 静态钮）。 */
async function clickTagRoot(page) {
  await page.evaluate(() => {
    const b = Array.from(document.querySelectorAll("#docTagTree .cat-node")).find((x) => !x.getAttribute("data-id"));
    if (b) b.click();
  });
}

export const points = [
  {
    name: "docs-ui:标签过滤流（点标签→tag= 请求→收敛→清除复原·自清理）",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const tagName = "E2ETagUI" + SFX;
      const docTitle = "E2ETagUIDoc" + SFX;
      await nav(page, "#docs", "#docsTable");
      // 基线行数在列表真渲染后取（nav 等的是 table 元素存在，行渲染异步——0 行基线会使复原断言失真）
      await page.waitForFunction(() => document.querySelectorAll("#docsTable tbody tr").length > 0, { timeout: 10000 }).catch(() => {});
      const rows0 = await page.evaluate(() => document.querySelectorAll("#docsTable tbody tr").length);
      // 建标签 + 建带标签文档（API 直建；树名=docs_doc_tag.tag 名同串——seed-3y 播种同形态）
      const t = await apiCall(page, "POST", "/api/docs/tags/tree", { name: tagName });
      const tagId = (t.data && t.data.data && t.data.data.id) || null;
      ok("docs-ui:标签-建-API 2xx", !!tagId && t.status < 300, "HTTP " + t.status);
      if (!tagId) return;
      const up = await createDocViaFetch(page, docTitle, tagName);
      ok("docs-ui:标签-挂-建带标签文档 2xx", up.status < 300, "HTTP " + up.status);
      try {
        // 刷新→标签树重绘：新标签节点出现
        await page.click("#docsBrowse [data-act='docs-refresh']");
        await page.waitForFunction((n) => Array.from(document.querySelectorAll("#docTagTreeBody .cat-node")).some((b) => b.textContent === n), { timeout: 10000 }, tagName).catch(() => {});
        const nodeSeen = await page.evaluate((n) => Array.from(document.querySelectorAll("#docTagTreeBody .cat-node")).some((b) => b.textContent === n), tagName);
        ok("docs-ui:标签-树-新节点出现", nodeSeen, nodeSeen ? "" : "tag node not found in #docTagTreeBody");
        if (!nodeSeen) return;
        // 点标签节点 → tag= 请求发出（D2 修复判据；修复前无 tag= 参数=缺陷实况）
        const m = net.mark();
        await clickTagNode(page, tagId);
        const hit = await net.wait(/\/api\/docs\?[^]*[?&]tag=/, 15000, m);
        ok("docs-ui:标签-点-tag= 请求发出", !!hit && hit.status < 300, hit ? "HTTP " + hit.status + " " + decodeURIComponent(hit.url) : "no response——修复前 loadDocs 仅传 q（domain-docs.js:117）");
        // active 态：仅新标签节点高亮（「全部标签」根钮退位）
        await page.waitForFunction((tid) => {
          const act = Array.from(document.querySelectorAll("#docTagTree .cat-node")).filter((x) => x.classList.contains("active")).map((x) => x.getAttribute("data-id"));
          return act.length === 1 && act[0] === tid;
        }, { timeout: 8000 }, tagId).catch(() => {});
        const active = await page.evaluate(() => Array.from(document.querySelectorAll("#docTagTree .cat-node")).filter((x) => x.classList.contains("active")).map((x) => x.getAttribute("data-id")));
        ok("docs-ui:标签-点-active 态唯一", active.length === 1 && active[0] === tagId, JSON.stringify(active));
        // 列表收敛：tag 精确匹配 → 仅带标签文档一行
        await page.waitForFunction((t) => {
          const rows = Array.from(document.querySelectorAll("#docsTable tbody tr"));
          return rows.length === 1 && rows[0].textContent.includes(t);
        }, { timeout: 10000 }, docTitle).catch(() => {});
        const rowsAfter = await page.evaluate(() => Array.from(document.querySelectorAll("#docsTable tbody tr")).map((r) => r.textContent));
        ok("docs-ui:标签-点-列表收敛（仅带标签文档）", rowsAfter.length === 1 && rowsAfter[0].includes(docTitle), "rows=" + rowsAfter.length);
        // 清除：点「全部标签」根钮（data-id=""）→ 请求无 tag= + 列表复原
        const m2 = net.mark();
        await clickTagRoot(page);
        const hit2 = await net.wait(/\/api\/docs\?[^]*/, 15000, m2);
        ok("docs-ui:标签-清除-tag= 移除", !!hit2 && !/[?&]tag=/.test(hit2.url), hit2 ? decodeURIComponent(hit2.url) : "no response");
        await page.waitForFunction((n) => document.querySelectorAll("#docsTable tbody tr").length >= n, { timeout: 10000 }, rows0).catch(() => {});
        const rowsRestored = await page.evaluate(() => document.querySelectorAll("#docsTable tbody tr").length);
        ok("docs-ui:标签-清除-列表复原（≥基线行数）", rowsRestored >= rows0, rows0 + " -> " + rowsRestored);
      } finally {
        // 自清理：软删文档→回收站彻底删→删标签→残留验证（API 直连；顺序=先文档后标签，docs-mgmt 同口径）
        try {
          const docsNow = unwrapList(await apiCall(page, "GET", "/api/docs?limit=500"));
          const doc = (docsNow || []).find((d) => d && d.title === docTitle);
          if (doc) {
            await apiCall(page, "DELETE", "/api/docs/" + encodeURIComponent(doc.id));
            await apiCall(page, "DELETE", "/api/docs/trash/" + encodeURIComponent(doc.id));
          }
          await apiCall(page, "DELETE", "/api/docs/tags/tree/" + encodeURIComponent(tagId));
          const treeEnd = unwrapList(await apiCall(page, "GET", "/api/docs/tags/tree"));
          ok("docs-ui:自清理-标签无残留", !(treeEnd || []).some((x) => x && (x.id === tagId || x.name === tagName)));
          const docsEnd = unwrapList(await apiCall(page, "GET", "/api/docs?limit=500"));
          ok("docs-ui:自清理-文档无残留", !(docsEnd || []).some((d) => d && d.title === docTitle));
        } catch (e) { ok("docs-ui:自清理-异常", false, String((e && e.message) || e)); }
        // 现场复原：清标签过滤态（防后续点受染）
        await clickTagRoot(page);
        await ctx.sleep(400);
      }
    }
  },
  {
    name: "docs-ui:bookQuery Enter 检索（键入→Enter→结果更新）",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#books", "#shelfTable tbody tr");
      const books = unwrapList(await apiCall(page, "GET", "/api/books?limit=200"));
      const target = (books || []).find((b) => b && typeof b.title === "string" && b.title.startsWith("SEED-")) || (books || [])[0];
      ok("docs-ui:书-前提-存在目标书", !!target && !!target.title, target ? target.title : "none");
      if (!target || !target.title) return;
      await page.$eval("#bookQuery", (el) => { el.value = ""; });
      await page.type("#bookQuery", target.title);
      const m = net.mark();
      await page.keyboard.press("Enter");
      const hit = await net.wait(/\/api\/books\?[^]*q=/, 15000, m);
      ok("docs-ui:书-Enter-检索请求发出", !!hit && hit.status < 300, hit ? "HTTP " + hit.status + " " + decodeURIComponent(hit.url) : "no response——修复前 Enter 映射死代码（app.js:392 早退）");
      await page.waitForFunction((t) => Array.from(document.querySelectorAll("#shelfTable tbody tr")).some((r) => r.textContent.includes(t)), { timeout: 10000 }, target.title).catch(() => {});
      const hitRows = await page.evaluate((t) => Array.from(document.querySelectorAll("#shelfTable tbody tr")).filter((r) => r.textContent.includes(t)).length, target.title);
      ok("docs-ui:书-Enter-列表命中目标书", hitRows >= 1, "rows=" + hitRows);
      // 复位：清查询 Enter 回全量（防后续点受染）
      await page.$eval("#bookQuery", (el) => { el.value = ""; });
      const m2 = net.mark();
      await page.keyboard.press("Enter");
      await net.wait(/\/api\/books\?[^]*limit=/, 15000, m2).catch(() => {});
      await ctx.sleep(400);
    }
  },
  {
    name: "docs-ui:docQuery Enter 检索（键入→Enter→结果更新）",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#docs", "#docsTable tbody tr");
      // 现场保险：先点「全部标签」清任何残留过滤态（tag 与 q 并存 AND——防他点染污）
      await clickTagRoot(page);
      await ctx.sleep(300);
      const docs = unwrapList(await apiCall(page, "GET", "/api/docs?limit=500"));
      const target = (docs || []).find((d) => d && typeof d.title === "string" && d.title.startsWith("SEED-Doc-")) || (docs || [])[0];
      ok("docs-ui:文-前提-存在目标文档", !!target && !!target.title, target ? target.title : "none");
      if (!target || !target.title) return;
      await page.$eval("#docQuery", (el) => { el.value = ""; });
      await page.type("#docQuery", target.title);
      const m = net.mark();
      await page.keyboard.press("Enter");
      const hit = await net.wait(/\/api\/docs\?[^]*q=/, 15000, m);
      ok("docs-ui:文-Enter-检索请求发出", !!hit && hit.status < 300, hit ? "HTTP " + hit.status + " " + decodeURIComponent(hit.url) : "no response——修复前 Enter 映射死代码（app.js:392 早退）");
      await page.waitForFunction((t) => Array.from(document.querySelectorAll("#docsTable tbody tr")).some((r) => r.textContent.includes(t)), { timeout: 10000 }, target.title).catch(() => {});
      const hitRows = await page.evaluate((t) => Array.from(document.querySelectorAll("#docsTable tbody tr")).filter((r) => r.textContent.includes(t)).length, target.title);
      ok("docs-ui:文-Enter-列表命中目标文档", hitRows >= 1, "rows=" + hitRows);
      // 复位：清查询 Enter 回全量
      await page.$eval("#docQuery", (el) => { el.value = ""; });
      const m2 = net.mark();
      await page.keyboard.press("Enter");
      await net.wait(/\/api\/docs\?[^]*limit=/, 15000, m2).catch(() => {});
      await ctx.sleep(400);
    }
  },
];
