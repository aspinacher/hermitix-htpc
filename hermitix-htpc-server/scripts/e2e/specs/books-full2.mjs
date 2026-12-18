// specs/books-full2.mjs — 第293轮·书籍前端残量批新点（books-full.mjs 798/800 行触顶，按「触顶拆批」先例拆分）
// 三点：① PDF 直连通道双态——部署态 pdfFrame.src 含 content?token=（同源 ?token= 通道，CSP 'self' 合规，修复 blob iframe 被拦静默空白）；
//   未就绪态回落 blob 通道 + toast「PDF 直连通道未就绪」可见（禁静默）。E2E_SIMULATE_FALLBACK=1 拦截 /content?token= 回 401 模拟旧后端实测回落路径
//   （现 dev01 后端 BookGuard 已支持 ?token=，实测 200=直连态；回落态由本模拟覆盖）。
//   ② 分类摘除 UI 流——挂接(API fixture)→更多菜单「摘除分类」→子列表枚举现挂分类→点击 DELETE→过滤刷新（分类过滤后行消失）+服务端无链接残留；自清理。
//   ③ 残留安全网——SFX2 标记书籍/分类零残留。
// run.js 注册行保持注释态（裁决⑤）。独立跑：node specs/books-full2.mjs；
//   E2E_VIEW_READER_OVERRIDE / E2E_DOMAIN_BOOKS_OVERRIDE 拦截对应 JS 回本地（不部署源级预验）；E2E_SIMULATE_FALLBACK=1 模拟后端 ?token= 未就绪。
import fs from "node:fs"; import path from "node:path"; import { fileURLToPath } from "node:url";
import { apiCall } from "../lib.mjs";
import { rawUpload, findBookByTitle, deleteBookApi, openBookRow, clickMenuItem, openMoreMenu, gotoBrowse, waitMethod, unwrapList, flatTree, envData, makePdfBytes, writeSample } from "./books-full.mjs";
const HERE = path.dirname(fileURLToPath(import.meta.url));
const TMP = path.join(HERE, ".tmp", "books-full2");
fs.mkdirSync(TMP, { recursive: true });
const SFX2 = Date.now().toString(36) + "b2";
const PREFIX2 = "E2E书2";
const createdBooks2 = []; // 安全网清理依据（仅本批 SFX2 标记书）
/* toast 观察器：toast 3.2s 自隐——动作前装 MutationObserver 记录全文防漏检（每点重置 __toastLog）。 */
async function watchToasts(ctx) {
  await ctx.page.evaluate(() => {
    window.__toastLog = [];
    const box = document.getElementById("toastBox");
    if (box && !box.__watch293) {
      box.__watch293 = true;
      new MutationObserver(() => { box.querySelectorAll(".toast").forEach(t => { const s = t.textContent || ""; if (window.__toastLog.indexOf(s) < 0) window.__toastLog.push(s); }); }).observe(box, { childList: true, subtree: true });
    }
  });
}
export const points = [
  {
    name: "books-full2:PDF 直连通道双态",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await watchToasts(ctx);
      const title = PREFIX2 + "PDF直连" + SFX2;
      const resp = await rawUpload(ctx, title, "pdf", fs.readFileSync(writeSample("pdf2-" + SFX2 + ".pdf", makePdfBytes("E2E PDF2 " + SFX2))));
      ok("books-full2:pdf2-上传 2xx", !!resp && resp.status < 300, resp ? "HTTP " + resp.status : "no response");
      const b = await findBookByTitle(ctx, title);
      ok("books-full2:pdf2-服务端可查到", !!b, b ? "id=" + b.id : "not found");
      if (!b) return;
      createdBooks2.push({ id: b.id, title });
      try {
        const m = net.mark();
        await openBookRow(ctx, title, "pdf");
        /* 双态判据：src 含 /content?token= = 直连态（部署后口径）；src blob: = 回落态（后端未就绪）。 */
        const src = await page.waitForFunction(() => {
          const fr = document.getElementById("pdfFrame");
          const s = String((fr && fr.src) || "");
          return (s.includes("/content?token=") || s.startsWith("blob:")) ? s : null;
        }, { timeout: 15000 }).then(h => h.jsonValue()).catch(() => "");
        await ctx.sleep(400); // 等 MutationObserver 落账 toast
        const toasts = await page.evaluate(() => window.__toastLog || []);
        const msg = await page.$eval("#readerMsg", el => el.textContent).catch(() => "");
        const direct = src.includes("/content?token=");
        const fallbackToast = toasts.some(t => t.includes("PDF 直连通道未就绪"));
        if (direct) {
          ok("books-full2:pdf2-直连态-src 含 content?token=", true, src.slice(0, 90) + " msg=" + msg.slice(0, 40));
          ok("books-full2:pdf2-直连态-无回落 toast", !fallbackToast, "toasts=" + JSON.stringify(toasts).slice(0, 80));
          const content = await net.wait(/\/api\/books\/[\w-]+\/content\?token=/, 8000, m);
          ok("books-full2:pdf2-content?token= 请求 2xx", !!content && content.status < 300, content ? "HTTP " + content.status : "no response");
        } else if (src.startsWith("blob:")) {
          ok("books-full2:pdf2-回落态-toast 可见(未就绪披露)", fallbackToast, "src=" + src.slice(0, 40) + " toasts=" + JSON.stringify(toasts).slice(0, 60));
          const content = await net.wait(/\/api\/books\/[\w-]+\/content$/, 8000, m);
          ok("books-full2:pdf2-回落态-Bearer fetch 200(blob 通道保留)", !!content && content.status === 200, content ? "HTTP " + content.status : "no response");
        } else {
          ok("books-full2:pdf2-通道判定", false, "src=" + src.slice(0, 60) + " — 期望 content?token=(直连)或 blob:(回落)；查第293轮 view-reader 部署/override");
        }
      } finally {
        await gotoBrowse(ctx);
        ok("books-full2:pdf2-删书清理", await deleteBookApi(ctx, b.id));
      }
    }
  },
  {
    name: "books-full2:分类摘除 UI 流",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await watchToasts(ctx);
      /* fixture：书(raw 上传)+分类(API 建)+挂接(API POST——挂接 UI 已由 books-full「分类挂接过滤重命名」点覆盖，本点聚焦摘除入口)。 */
      const title = PREFIX2 + "摘除" + SFX2;
      const resp = await rawUpload(ctx, title, "txt", Buffer.from("E2E unlink fixture " + SFX2 + "\n", "utf8"));
      ok("books-full2:unlink-上传 2xx", !!resp && resp.status < 300, resp ? "HTTP " + resp.status : "no response");
      const b = await findBookByTitle(ctx, title);
      ok("books-full2:unlink-服务端可查到", !!b, b ? "id=" + b.id : "not found");
      if (!b) return;
      createdBooks2.push({ id: b.id, title });
      /* 分类名禁含「摘除分类」子串——行更多菜单同时有「挂分类：<名>」与「摘除分类」项，子串歧义会点错项（293 首轮实证）。 */
      const catName = "E2E摘除目标" + SFX2;
      const mk = await apiCall(page, "POST", "/api/books/categories/tree", { name: catName, parentId: null });
      const cat = (mk.data && mk.data.data) || mk.data || {};
      ok("books-full2:unlink-建分类 2xx", mk.status < 300 && !!cat.id, "HTTP " + mk.status + " id=" + (cat.id || "-"));
      if (!cat.id) { await deleteBookApi(ctx, b.id); return; }
      const lk = await apiCall(page, "POST", "/api/books/" + encodeURIComponent(b.id) + "/categories/" + encodeURIComponent(cat.id));
      ok("books-full2:unlink-挂接 2xx", lk.status < 300, "HTTP " + lk.status);
      try {
        /* 过滤前置：点分类树节点→category_id 筛选→目标行可见（摘除后「行消失」判据的前提）。 */
        await gotoBrowse(ctx);
        const nodeOk = await page.waitForFunction((cid) => !!document.querySelector('#bookCatTreeBody .cat-node[data-id="' + cid + '"]'), { timeout: 10000 }, cat.id).then(() => true).catch(() => false);
        ok("books-full2:unlink-过滤树节点在位", nodeOk);
        if (nodeOk) {
          await page.evaluate((cid) => { const el = document.querySelector('#bookCatTreeBody .cat-node[data-id="' + cid + '"]'); if (el) el.click(); }, cat.id);
          ok("books-full2:unlink-摘除前过滤列表含目标行", await page.waitForFunction((t) => Array.from(document.querySelectorAll("#shelfTable tbody tr")).some(tr => (tr.querySelector("td") || {}).textContent.includes(t)), { timeout: 10000 }, title).then(() => true).catch(() => false));
        }
        /* UI 摘除：更多菜单→「摘除分类」→子列表枚举现挂分类→点击→DELETE。 */
        await openMoreMenu(ctx, title);
        const entryOk = await clickMenuItem(ctx, "摘除分类");
        ok("books-full2:unlink-更多菜单入口在位", entryOk);
        /* 注：子列表钮文案=「摘除分类：」+名（i18n zh 值全角冒号无尾空格）——匹配串禁加空格（293 首轮实证）。 */
        const subOk = await page.waitForFunction((n) => Array.from(document.querySelectorAll("#modalBody button")).some(x => (x.textContent || "").includes("摘除分类：" + n)), { timeout: 8000 }, catName).then(() => true).catch(() => false);
        ok("books-full2:unlink-子列表枚举现挂分类", subOk);
        const mUn = net.mark();
        await clickMenuItem(ctx, "摘除分类：" + catName);
        const un = await waitMethod(net, /\/api\/books\/[\w-]+\/categories\/[\w-]+$/, "DELETE", 10000, mUn);
        ok("books-full2:unlink-DELETE 2xx", !!un && un.status < 300, un ? "HTTP " + un.status : "no response");
        await ctx.sleep(400);
        const toasts = await page.evaluate(() => window.__toastLog || []);
        ok("books-full2:unlink-成功 toast 可见", toasts.some(t => t.includes("已摘除分类：")), "toasts=" + JSON.stringify(toasts).slice(0, 80));
        /* 过滤刷新：分类过滤仍生效，书已不属该分类→行从过滤列表消失（shelfPager reset+loadMore）。 */
        ok("books-full2:unlink-过滤刷新-行从过滤列表消失", await page.waitForFunction((t) => !Array.from(document.querySelectorAll("#shelfTable tbody tr")).some(tr => (tr.querySelector("td") || {}).textContent.includes(t)), { timeout: 12000 }, title).then(() => true).catch(() => false));
        const links = unwrapList(await apiCall(page, "GET", "/api/books/" + encodeURIComponent(b.id) + "/categories"));
        ok("books-full2:unlink-服务端无链接残留", !(links || []).some(x => String(x.categoryId) === String(cat.id)), "links=" + JSON.stringify(links).slice(0, 80));
      } finally {
        /* 清理：重置过滤→删分类(API)→回浏览（书由安全网点兜底）。 */
        await page.evaluate(() => { const el = document.querySelector("#bookCatTree .cat-root"); if (el) el.click(); });
        await ctx.sleep(600);
        const dc = await apiCall(page, "DELETE", "/api/books/categories/tree/" + encodeURIComponent(cat.id));
        ok("books-full2:unlink-删分类清理", dc.status < 300, "HTTP " + dc.status);
        await gotoBrowse(ctx);
      }
    }
  },
  {
    name: "books-full2:残留安全网",
    async fn(ctx) {
      const { page, ok } = ctx;
      const shelf = unwrapList(await apiCall(page, "GET", "/api/books?limit=500"));
      const leftover = (shelf || []).filter(b => b && String(b.title || "").includes(SFX2));
      for (const b of leftover) await deleteBookApi(ctx, b.id);
      const shelf2 = unwrapList(await apiCall(page, "GET", "/api/books?limit=500"));
      ok("books-full2:安全网-书籍零残留", !(shelf2 || []).some(b => String(b.title || "").includes(SFX2)), "cleaned=" + leftover.length);
      const cats = flatTree((await envData(ctx, "/api/books/categories/tree")) || []).filter(c => String(c.name || "").includes(SFX2));
      for (const c of cats) await apiCall(page, "DELETE", "/api/books/categories/tree/" + encodeURIComponent(c.id));
      ok("books-full2:安全网-分类零残留", !flatTree((await envData(ctx, "/api/books/categories/tree")) || []).some(c => String(c.name || "").includes(SFX2)), "cleaned=" + cats.length);
    }
  }
];
/* ===== 独立运行模式（run.js 注册行保持注释态·裁决⑤）=====
 * 用法：node specs/books-full2.mjs；E2E_VIEW_READER_OVERRIDE=<path> / E2E_DOMAIN_BOOKS_OVERRIDE=<path> 拦截对应 JS 回本地；
 * E2E_SIMULATE_FALLBACK=1 拦截 /api/books/{id}/content?token= 回 401（模拟后端 ?token= 未就绪，实测回落路径）。 */
if (process.argv[1] && process.argv[1].replace(/\\/g, "/").endsWith("books-full2.mjs")) {
  const { launch, newPage, forceLogin, makeCtx } = await import("../lib.mjs");
  const vrFile = process.env.E2E_VIEW_READER_OVERRIDE || "";
  const dbFile = process.env.E2E_DOMAIN_BOOKS_OVERRIDE || "";
  const simFallback = process.env.E2E_SIMULATE_FALLBACK === "1";
  const browser = await launch();
  const page = await newPage(browser);
  if (vrFile || dbFile || simFallback) {
    await page.setRequestInterception(true);
    const vrFixed = vrFile ? fs.readFileSync(vrFile, "utf8") : null;
    const dbFixed = dbFile ? fs.readFileSync(dbFile, "utf8") : null;
    page.on("request", (req) => {
      const u = req.url();
      if (simFallback && /\/api\/books\/[^/]+\/content\?token=/.test(u)) {
        req.respond({ status: 401, contentType: "application/json; charset=utf-8", body: JSON.stringify({ code: "unauthorized", message: "simulated legacy backend (no ?token= support)", data: null, traceId: "sim293" }) }).catch(() => {});
        return;
      }
      if (vrFixed && u.includes("/console/js/view-reader.js")) { req.respond({ status: 200, contentType: "application/javascript; charset=utf-8", body: vrFixed }).catch(() => {}); return; }
      if (dbFixed && u.includes("/console/js/domain-books.js")) { req.respond({ status: 200, contentType: "application/javascript; charset=utf-8", body: dbFixed }).catch(() => {}); return; }
      req.continue().catch(() => {});
    });
    console.log("FIX-VERIFY MODE:", vrFile ? "view-reader<=" + vrFile : "-", dbFile ? "domain-books<=" + dbFile : "-", simFallback ? "SIM-FALLBACK(?token=→401)" : "");
  }
  const ctx = makeCtx(page, browser);
  const reportLines = ["books-full2 standalone " + new Date().toISOString() + "  target=" + (process.env.E2E_BASE || "http://10.110.120.10:18082") + (vrFile || dbFile || simFallback ? "  FIX-VERIFY" : "")];
  let loginErr = null;
  try { await forceLogin(page); console.log("bootstrap login OK"); } catch (e) { loginErr = e; console.error("bootstrap login FAILED: " + (e && e.message)); }
  if (loginErr) reportLines.push("FAIL bootstrap:login :: " + (loginErr.message || loginErr));
  let failed = loginErr ? 1 : 0;
  for (const p of (loginErr ? [] : points)) {
    const mark = ctx.results.length;
    const t0 = Date.now();
    let err = null;
    try { await p.fn(ctx); } catch (e) { err = e; }
    const ms = Date.now() - t0;
    const asserts = ctx.results.slice(mark);
    const bad = asserts.filter(a => !a.pass);
    const pass = !err && bad.length === 0;
    if (!pass) failed++;
    const line = (pass ? "PASS " : "FAIL ") + p.name + "  (" + ms + "ms, assertions=" + asserts.length + ")" + (err ? "  THREW: " + (err.message || err) : bad.length ? "  FAILED_ASSERTS: " + bad.map(a => a.name).join("; ") : "");
    console.log(line);
    reportLines.push(line);
  }
  reportLines.push(failed ? "BOOKS_FULL2_HAS_FAILURES (" + failed + "/" + points.length + ")" : "BOOKS_FULL2_ALL_OK (" + points.length + "/" + points.length + ")");
  fs.writeFileSync(path.join(TMP, "last-run.txt"), reportLines.join("\n") + "\n", "utf8");
  console.log("");
  console.log(reportLines.join("\n"));
  console.log("\nreport: " + path.join(TMP, "last-run.txt"));
  await browser.close().catch(() => {});
  process.exit(failed ? 1 : 0);
}
