// specs/docs-full.mjs — 第299轮·文档管理全流程核验+修复批（用户口径「文档管理不能正常工作」）。
// 复现取证（修复前 dev01 实证，.localdata/docs-299/repro-evidence.json）六缺陷的修复判别点：
//   D1 行点击零响应（浏览+管理）→ 修：行点击=阅读钮行为（裁决=用户直觉口径；钮点击守卫不双触）
//   D2 管理态阅读零可见响应（mdView 在隐藏浏览面板）→ 修：管理态阅读先切浏览再显正文
//   D3 管理态上传后视图跳变+管理表未刷新 → 修：管理态留位刷新双表
//   D4 管理态软删后视图跳变+管理表未刷新 → 修：同 D3 形态
//   D6 管理表「大小」表头下渲染标签文本 → 修：第3列=fileSize（index.html 表头只读，数据对齐表头）
//   D7 表底「共 100 篇」不真（服务端 605 篇·API 无 total）→ 修：「表内 N 篇（可滚动；超出部分请用检索）」
// 注册态=注释（裁决⑤·同 docs-search-ui 先例——本批断言新前端行为，部署前旧前端必红；部署批/主会话追加）：
//   run.js SPEC_FILES 注册行（本批写权外）：
//     ["docs-full", "./specs/docs-full.mjs"],
// 部署前实测形态：E2E_DOCS_LOCAL_JS=<web 目录> 时 setup() 开启请求拦截，用本地已修 domain-docs.js/i18n.js
//   直供 /console/js/domain-docs.js 与 /console/i18n.js（dev01 服务端零改动）；未设环境变量=零拦截（部署后默认态）。
// 自清理：唯一字节 md（内容哈希幂等干扰防护）；建文档 API 直建循 docs-mgmt createDocViaFetch 先例；
//   收尾软删+彻底删+残留核对（docs-search-ui finally 同款）。
import { nav, apiCall, confirmDialog } from "../lib.mjs";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const SFX = Date.now().toString(36);
const LOCAL_WEB = process.env.E2E_DOCS_LOCAL_JS || "";

function unwrapList(r) {
  const b = r && r.data;
  if (Array.isArray(b)) return b;
  if (b && Array.isArray(b.items)) return b.items;
  if (b && b.data && Array.isArray(b.data.items)) return b.data.items;
  return [];
}
/* 唯一字节 md 内容（上传用）。 */
function uniqueMdBody(tag) { return "# E2E 文档 " + tag + "\n唯一内容 " + Date.now() + " " + Math.random() + "\n"; }
/* 服务端契约直建文档（docs-mgmt 同款）。 */
async function createDocViaFetch(page, title, tags) {
  return page.evaluate(async (args) => {
    const token = localStorage.getItem("hermitix_token") || localStorage.getItem("hermitix.token") || "";
    const buf = new TextEncoder().encode("# E2E 文档 " + args.title + "\n唯一内容 " + Date.now() + " " + Math.random() + "\n");
    const r = await fetch("/api/docs/upload?title=" + encodeURIComponent(args.title) + "&tags=" + encodeURIComponent(args.tags || "") + "&format=md", { method: "POST", headers: { "Content-Type": "application/octet-stream", Authorization: "Bearer " + token }, body: buf });
    return { status: r.status, body: await r.json().catch(() => null) };
  }, { title, tags });
}
/* 残留清理：在体→软删→彻底删（幂等）。 */
async function purgeDocByTitle(page, title) {
  const docs = unwrapList(await apiCall(page, "GET", "/api/docs?limit=500"));
  const d = (docs || []).find(x => x && x.title === title);
  if (!d) return null;
  await apiCall(page, "DELETE", "/api/docs/" + encodeURIComponent(d.id));
  await apiCall(page, "DELETE", "/api/docs/trash/" + encodeURIComponent(d.id));
  return d.id;
}
async function ensureManage(page) {
  await page.click("#docsSubnav button[data-view='manage']");
  await page.waitForSelector("#docsManage:not(.hide)", { timeout: 8000 });
}
/* 取一个 md 文档（保证正文可读）。 */
async function pickMdDoc(page) {
  const docs = unwrapList(await apiCall(page, "GET", "/api/docs?limit=500"));
  return (docs || []).find(d => d && String(d.format).toLowerCase() === "md" && d.title) || null;
}

export async function setup(ctx) {
  if (!LOCAL_WEB) return; // 部署后默认态：零拦截
  const { page } = ctx;
  const docsJs = fs.readFileSync(path.join(LOCAL_WEB, "js", "domain-docs.js"), "utf8");
  const i18nJs = fs.readFileSync(path.join(LOCAL_WEB, "i18n.js"), "utf8");
  await page.setRequestInterception(true);
  page.on("request", (req) => {
    try {
      const u = req.url();
      if (u.endsWith("/console/js/domain-docs.js")) req.respond({ status: 200, contentType: "text/javascript; charset=utf-8", body: docsJs });
      else if (u.endsWith("/console/i18n.js")) req.respond({ status: 200, contentType: "text/javascript; charset=utf-8", body: i18nJs });
      else req.continue();
    } catch (e) { try { req.continue(); } catch (e2) { /* 请求已释放 */ } }
  });
}

export const points = [
  {
    name: "docs-full:浏览行点击=阅读（D1 修复判别）",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#docs", "#docsTable tbody tr");
      const doc = await pickMdDoc(page);
      ok("docs-full:行点击-前提-存在 md 文档", !!doc, doc ? doc.title.slice(0, 30) : "none");
      if (!doc) return;
      ctx.__fullMd = doc;
      const m = net.mark();
      const td = await page.evaluateHandle((t) => {
        const row = Array.from(document.querySelectorAll("#docsTable tbody tr")).find(r => r.textContent.includes(t));
        return row && row.children[0];
      }, doc.title);
      const el = td.asElement();
      ok("docs-full:行点击-行在位", !!el);
      if (!el) return;
      await el.click();
      const pv = await net.wait(new RegExp("/api/docs/" + doc.id + "/preview"), 10000, m);
      ok("docs-full:行点击-preview 请求发出", !!pv && pv.status === 200, pv ? "HTTP " + pv.status : "no response——修复前行点击零响应（D1）");
      const ct = await net.wait(new RegExp("/api/docs/" + doc.id + "/content"), 10000, m);
      ok("docs-full:行点击-content 请求发出", !!ct && ct.status === 200, ct ? "HTTP " + ct.status : "no response");
      const seen = await page.waitForSelector("#mdView:not(.hide)", { timeout: 8000 }).then(() => true).catch(() => false);
      ok("docs-full:行点击-mdView 可见", seen);
      const textLen = seen ? await page.$eval("#mdRender", el2 => el2.textContent.trim().length) : 0;
      ok("docs-full:行点击-正文非空", textLen > 0, "len=" + textLen);
      // 现场复原：回列表态
      await page.click("#docsBrowse [data-act='docs-refresh']");
      await page.waitForFunction(() => document.getElementById("mdView").classList.contains("hide"), { timeout: 8000 }).catch(() => {});
    }
  },
  {
    name: "docs-full:管理态行点击=阅读可见（D1+D2 修复判别）",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const doc = ctx.__fullMd;
      if (!doc) { ok("docs-full:管理行点击-前提缺失", false, "前点未取到 md 文档"); return; }
      await ensureManage(page);
      await page.click("#docsManage [data-act='docs-reload']");
      await page.waitForFunction((t) => Array.from(document.querySelectorAll("#docManageTable tbody tr")).some(r => r.textContent.includes(t)), { timeout: 10000 }, doc.title).catch(() => {});
      const m = net.mark();
      const td = await page.evaluateHandle((t) => {
        const row = Array.from(document.querySelectorAll("#docManageTable tbody tr")).find(r => r.textContent.includes(t));
        return row && row.children[0];
      }, doc.title);
      const el = td.asElement();
      ok("docs-full:管理行点击-行在位", !!el);
      if (!el) return;
      await el.click();
      const pv = await net.wait(new RegExp("/api/docs/" + doc.id + "/preview"), 10000, m);
      ok("docs-full:管理行点击-preview 请求发出", !!pv && pv.status === 200, pv ? "HTTP " + pv.status : "no response");
      const st = await page.waitForFunction(() => {
        const el2 = document.getElementById("mdView");
        const rect = el2.getBoundingClientRect();
        return (!el2.classList.contains("hide") && rect.width > 0 && rect.height > 0) || null;
      }, { timeout: 8000, polling: 200 }).then(() => true).catch(() => false);
      ok("docs-full:管理行点击-mdView 真可见（D2 修复判据）", st, st ? "" : "修复前：mdView 在隐藏浏览面板=零可见响应");
      const panels = await page.evaluate(() => ({
        browseVisible: !document.getElementById("docsBrowse").classList.contains("hide"),
        manageHidden: document.getElementById("docsManage").classList.contains("hide")
      }));
      ok("docs-full:管理行点击-切回浏览态承载正文", panels.browseVisible && panels.manageHidden, JSON.stringify(panels));
      const textLen = await page.$eval("#mdRender", el2 => el2.textContent.trim().length).catch(() => 0);
      ok("docs-full:管理行点击-正文非空", textLen > 0, "len=" + textLen);
      // 现场复原
      await page.click("#docsSubnav button[data-view='browse']");
      await page.click("#docsBrowse [data-act='docs-refresh']");
      await ctx.sleep(500);
    }
  },
  {
    name: "docs-full:管理态上传留位刷新（D3 修复判别·唯一字节自清理）",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const title = "E2E299F上传" + SFX;
      await ensureManage(page);
      await page.$eval("#docTitle", el => { el.value = ""; });
      await page.type("#docTitle", title);
      await page.$eval("#docTags", el => { el.value = ""; });
      await page.type("#docTags", "E2E299F标签" + SFX);
      const tmpDir = path.join(HERE, "..", ".tmp"); fs.mkdirSync(tmpDir, { recursive: true });
      const mdFile = path.join(tmpDir, "e2e299f-" + SFX + ".md");
      fs.writeFileSync(mdFile, uniqueMdBody(title), "utf8");
      const input = await page.$("#docFile");
      await input.uploadFile(mdFile);
      const m = net.mark();
      await page.click("#docsManage [data-act='doc-upload']");
      const up = await net.wait(/\/api\/docs\/upload/, 15000, m);
      ok("docs-full:上传-POST upload 2xx", !!up && up.status < 300, up ? "HTTP " + up.status : "no response");
      const toastSeen = await page.waitForFunction(() => Array.from(document.querySelectorAll("#toastBox .toast")).some(t => t.textContent.includes("入库成功")), { timeout: 8000 }).then(() => true).catch(() => false);
      ok("docs-full:上传-入库成功 toast", toastSeen);
      await ctx.sleep(800);
      const after = await page.evaluate((t) => ({
        manageVisible: !document.getElementById("docsManage").classList.contains("hide"),
        manageHasNew: Array.from(document.querySelectorAll("#docManageTable tbody tr")).some(r => r.textContent.includes(t)),
        browseHasNew: Array.from(document.querySelectorAll("#docsTable tbody tr")).some(r => r.textContent.includes(t))
      }), title);
      ok("docs-full:上传-留在管理态（D3 修复判据）", after.manageVisible, after.manageVisible ? "" : "视图跳变=缺陷实况");
      ok("docs-full:上传-管理表出现新行（D3 修复判据）", after.manageHasNew);
      ok("docs-full:上传-浏览表同步刷新", after.browseHasNew);
      // 自清理
      const cleaned = await purgeDocByTitle(page, title);
      ok("docs-full:上传-自清理无残留", !!cleaned, cleaned ? "id=" + cleaned : "not found");
      fs.rmSync(mdFile, { force: true });
    }
  },
  {
    name: "docs-full:管理态软删留位+回收站还原（D4 修复判别·自清理）",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const title = "E2E299F删除" + SFX;
      const mk = await createDocViaFetch(page, title, "");
      ok("docs-full:软删-前提-建文档 2xx", mk.status < 300, "HTTP " + mk.status);
      await ensureManage(page);
      await page.click("#docsManage [data-act='docs-reload']");
      await page.waitForFunction((t) => Array.from(document.querySelectorAll("#docManageTable tbody tr")).some(r => r.textContent.includes(t)), { timeout: 10000 }, title).catch(() => {});
      const m = net.mark();
      await page.evaluate((t) => {
        const row = Array.from(document.querySelectorAll("#docManageTable tbody tr")).find(r => r.textContent.includes(t));
        const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("删除"));
        if (btn) btn.click();
      }, title);
      await confirmDialog(page);
      const del = await net.wait(/\/api\/docs\/[\w-]+$/, 15000, m);
      ok("docs-full:软删-DELETE 2xx", !!del && del.status < 300, del ? "HTTP " + del.status : "no response");
      await ctx.sleep(800);
      const after = await page.evaluate((t) => ({
        manageVisible: !document.getElementById("docsManage").classList.contains("hide"),
        manageStillHas: Array.from(document.querySelectorAll("#docManageTable tbody tr")).some(r => r.textContent.includes(t))
      }), title);
      ok("docs-full:软删-留在管理态（D4 修复判据）", after.manageVisible, after.manageVisible ? "" : "视图跳变=缺陷实况");
      ok("docs-full:软删-管理表已刷新无该行（D4 修复判据）", !after.manageStillHas);
      // 回收站：行出现 → 还原 → 回文档库
      await page.click("#docsSubnav button[data-view='trash']");
      await page.waitForSelector("#docsTrash:not(.hide)", { timeout: 8000 });
      await page.waitForFunction((t) => Array.from(document.querySelectorAll("#docTrashTable tbody tr")).some(r => r.textContent.includes(t)), { timeout: 10000 }, title).catch(() => {});
      const mr = net.mark();
      await page.evaluate((t) => {
        const row = Array.from(document.querySelectorAll("#docTrashTable tbody tr")).find(r => r.textContent.includes(t));
        const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("还原"));
        if (btn) btn.click();
      }, title);
      const res = await net.wait(/\/api\/docs\/trash\/restore/, 15000, mr);
      ok("docs-full:回收站-还原 POST 2xx", !!res && res.status < 300, res ? "HTTP " + res.status : "no response");
      const docsBack = unwrapList(await apiCall(page, "GET", "/api/docs?limit=500"));
      ok("docs-full:回收站-还原后回文档库", (docsBack || []).some(d => d.title === title));
      // 自清理：软删+彻底删
      const cleaned = await purgeDocByTitle(page, title);
      ok("docs-full:软删-自清理无残留", !!cleaned, cleaned ? "id=" + cleaned : "not found");
      const trashEnd = unwrapList(await apiCall(page, "GET", "/api/docs/trash"));
      ok("docs-full:软删-回收站无残留", !(trashEnd || []).some(it => it && it.title === title));
      // 现场复原
      await page.click("#docsSubnav button[data-view='manage']");
      await ctx.sleep(400);
    }
  },
  {
    name: "docs-full:管理表列对齐+表底计数诚实（D6+D7 修复判别）",
    async fn(ctx) {
      const { page, ok } = ctx;
      await ensureManage(page);
      await page.click("#docsManage [data-act='docs-reload']");
      await page.waitForFunction(() => document.querySelectorAll("#docManageTable tbody tr").length > 0, { timeout: 10000 }).catch(() => {});
      const st = await page.evaluate(() => ({
        headers: Array.from(document.querySelectorAll("#docManageTable thead th")).map(th => th.textContent.trim()),
        thirdCells: Array.from(document.querySelectorAll("#docManageTable tbody tr")).slice(0, 20).map(r => (r.children[2] || {}).textContent || ""),
        footer: (document.getElementById("docManageCount") || {}).textContent || ""
      }));
      ok("docs-full:列对齐-表头=标题/格式/大小/操作", JSON.stringify(st.headers) === JSON.stringify(["标题", "格式", "大小", "操作"]), JSON.stringify(st.headers));
      const sizeRe = /^(\d+(\.\d+)? (B|KB|MB|GB)|-)$/;
      const badCells = st.thirdCells.filter(c => !sizeRe.test(c.trim()));
      ok("docs-full:列对齐-第3列=大小形态（D6 修复判据）", badCells.length === 0, "bad=" + JSON.stringify(badCells.slice(0, 3)) + " sample=" + JSON.stringify(st.thirdCells.slice(0, 3)));
      ok("docs-full:计数-表底含「表内」（D7 修复判据）", st.footer.includes("表内"), st.footer);
      ok("docs-full:计数-表底无「共 N 篇」假总数", !/^共 /.test(st.footer.trim()), st.footer);
    }
  },
  {
    name: "docs-full:605 篇规模 limit 语义+检索收敛（规模判别）",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      try {
        const p1 = unwrapList(await apiCall(page, "GET", "/api/docs?limit=500"));
        const p2 = unwrapList(await apiCall(page, "GET", "/api/docs?limit=500&offset=500"));
        const total = (p1 || []).length + (p2 || []).length;
        ok("docs-full:规模-服务端总量>500（600 篇级在体）", total > 500, "limit500=" + (p1 || []).length + " offset500=" + (p2 || []).length + " total=" + total);
        await nav(page, "#docs", "#docsTable tbody tr");
        await page.waitForFunction(() => document.querySelectorAll("#docsTable tbody tr").length > 0, { timeout: 10000 }).catch(() => {});
        const browseRows = await page.evaluate(() => document.querySelectorAll("#docsTable tbody tr").length);
        ok("docs-full:规模-浏览表 limit=100 截断语义", browseRows <= 100, "rows=" + browseRows);
        await ensureManage(page);
        await page.waitForFunction(() => document.querySelectorAll("#docManageTable tbody tr").length > 0, { timeout: 10000 }).catch(() => {});
        const manageRows = await page.evaluate(() => document.querySelectorAll("#docManageTable tbody tr").length);
        ok("docs-full:规模-管理表 limit=100 截断语义", manageRows <= 100, "rows=" + manageRows);
        // 检索收敛（规模下的可用路径；Enter 接线判别由 docs-search-ui 基线覆盖）
        await page.click("#docsSubnav button[data-view='browse']");
        await page.waitForSelector("#docsBrowse:not(.hide)", { timeout: 8000 });
        const docs = unwrapList(await apiCall(page, "GET", "/api/docs?limit=500"));
        const target = (docs || []).find(d => d && (d.title || "").startsWith("SEED-Doc-"));
        if (target) {
          await page.$eval("#docQuery", el => { el.value = ""; });
          await page.type("#docQuery", target.title);
          const m = net.mark();
          await page.keyboard.press("Enter");
          const hit = await net.wait(/\/api\/docs\?[^]*q=/, 15000, m);
          ok("docs-full:规模-检索 q= 请求发出", !!hit && hit.status === 200, hit ? "HTTP " + hit.status : "no response");
          await page.waitForFunction((t) => Array.from(document.querySelectorAll("#docsTable tbody tr")).some(r => r.textContent.includes(t)), { timeout: 10000 }, target.title).catch(() => {});
          const rowsQ = await page.evaluate((t) => Array.from(document.querySelectorAll("#docsTable tbody tr")).filter(r => r.textContent.includes(t)).length, target.title);
          ok("docs-full:规模-检索命中目标", rowsQ >= 1, "hits=" + rowsQ);
          await page.$eval("#docQuery", el => { el.value = ""; });
          await page.keyboard.press("Enter");
          await ctx.sleep(400);
        } else ok("docs-full:规模-检索前提", false, "无 SEED-Doc 目标");
      } finally {
        // 现场复原：清标签过滤态 + 关拦截（部署前实测形态收尾）
        try {
          await page.evaluate(() => { const b = Array.from(document.querySelectorAll("#docTagTree .cat-node")).find(x => !x.getAttribute("data-id")); if (b) b.click(); });
        } catch (e) { /* 复原尽力而为 */ }
        // 拦截收尾：默认关闭；ctx.__keepIntercept=true 时保留（验证跑批跨 spec 复用已修前端）
        if (LOCAL_WEB && !ctx.__keepIntercept) { try { await page.setRequestInterception(false); } catch (e) { /* 已关 */ } }
      }
    }
  }
];
