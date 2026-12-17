// specs/docs.mjs — 文档域功能点：列表 / 开文档内容渲染 / 回
import { nav, apiCall } from "../lib.mjs";

function unwrap(r) {
  const b = r && r.data;
  if (Array.isArray(b)) return b;
  if (b && Array.isArray(b.items)) return b.items;
  if (b && b.data && Array.isArray(b.data.items)) return b.data.items;
  return [];
}

export const points = [
  {
    name: "docs:列表",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const m = net.mark();
      await nav(page, "#docs", "#docsTable");
      const resp = await net.wait(/\/api\/docs/, 10000, m);
      ok("docs:列表-GET /api/docs 200", !!resp && resp.status === 200, resp ? "HTTP " + resp.status : "no response");
      // 行渲染判据只认真实行出现（空态可见可能是列表 reset 瞬态）；无行时才认空态
      const gotRows = await page.waitForFunction(() => document.querySelectorAll("#docsTable tbody tr").length > 0, { timeout: 10000 }).then(() => true).catch(() => false);
      const rows = await page.evaluate(() => document.querySelectorAll("#docsTable tbody tr").length);
      const emptyShown = await page.evaluate(() => !!document.querySelector("#docsEmpty:not(.hide)"));
      ok("docs:列表-文档行渲染", gotRows ? rows > 0 : (emptyShown && rows === 0), "rows=" + rows + " empty=" + emptyShown);
    }
  },
  {
    name: "docs:开文档内容渲染",
    async fn(ctx) {
      const { page, ok, net, browser } = ctx;
      await nav(page, "#docs", "#docsTable tbody tr");
      const list = unwrap(await apiCall(page, "GET", "/api/docs?limit=10"));
      const first = list[0];
      ok("docs:开文档-存在文档条目", !!first, first ? "format=" + first.format : "empty");
      if (!first) return;
      ctx.__docFirst = first;
      const mOpen = net.mark();
      if (String(first.format).toLowerCase() === "pdf") {
        // pdf：预览=新标签打开预签名直链
        const popupPromise = new Promise(resolve => { page.once("popup", resolve); });
        await page.evaluate(() => {
          const btn = Array.from(document.querySelectorAll("#docsTable tbody tr:first-child button")).find(b => b.textContent.includes("预览"));
          if (btn) btn.click();
        });
        const prev = await net.wait(/\/api\/docs\/[\w-]+\/preview/, 10000, mOpen);
        ok("docs:开文档-pdf GET preview 200", !!prev && prev.status === 200, prev ? "HTTP " + prev.status : "no response");
        const popup = await Promise.race([popupPromise, ctx.sleep(8000).then(() => null)]);
        ok("docs:开文档-pdf 新标签打开", !!popup, popup ? popup.url().slice(0, 60) : "no popup");
        if (popup) { await popup.close().catch(() => {}); ctx.__docPopupClosed = true; }
      } else {
        // md：页内预览——mdView 显 + 正文渲染
        await page.evaluate(() => {
          const btn = Array.from(document.querySelectorAll("#docsTable tbody tr:first-child button")).find(b => b.textContent.includes("阅读"));
          if (btn) btn.click();
        });
        const pv = await net.wait(/\/api\/docs\/[\w-]+\/preview/, 10000, mOpen);
        ok("docs:开文档-md GET preview 200", !!pv && pv.status === 200, pv ? "HTTP " + pv.status : "no response");
        const ct = await net.wait(/\/api\/docs\/[\w-]+\/content/, 10000, mOpen);
        ok("docs:开文档-md GET content 200", !!ct && ct.status === 200, ct ? "HTTP " + ct.status : "no response");
        await page.waitForSelector("#mdView:not(.hide)", { timeout: 8000 });
        const text = await page.$eval("#mdRender", el => el.textContent.trim());
        ok("docs:开文档-mdView 可见且正文非空", text.length > 0, "len=" + text.length);
      }
    }
  },
  {
    name: "docs:回",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const first = ctx.__docFirst || {};
      if (String(first.format).toLowerCase() === "pdf") {
        // pdf 回：新标签已关，主页面列表仍在
        const st = await page.evaluate(() => ({
          hash: location.hash,
          rows: document.querySelectorAll("#docsTable tbody tr").length,
          docsVisible: !document.getElementById("view-docs").classList.contains("hide")
        }));
        ok("docs:回-pdf 关标签后列表完好", st.docsVisible && st.hash === "#docs" && st.rows > 0, JSON.stringify(st));
      } else {
        // md 回：刷新（docs-refresh）收掉 mdView 回列表态
        const mr = net.mark();
        await page.click("#docsBrowse [data-act='docs-refresh']");
        const resp = await net.wait(/\/api\/docs/, 10000, mr);
        ok("docs:回-md GET /api/docs 200", !!resp && resp.status === 200, resp ? "HTTP " + resp.status : "no response");
        await page.waitForFunction(() => document.getElementById("mdView").classList.contains("hide"), { timeout: 8000 });
        const st = await page.evaluate(() => ({
          mdHidden: document.getElementById("mdView").classList.contains("hide"),
          rows: document.querySelectorAll("#docsTable tbody tr").length
        }));
        ok("docs:回-md 回列表态（mdView 收起+行在）", st.mdHidden && st.rows > 0, JSON.stringify(st));
      }
    }
  }
];
