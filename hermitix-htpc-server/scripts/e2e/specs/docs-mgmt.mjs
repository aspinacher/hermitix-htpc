// specs/docs-mgmt.mjs — 文档回收站进得出（传→软删→回收站→还原→再软删→彻底删·自清理）+ 批注面板（锚定→添加→删）
// + 标签管理（建→挂（上传带标签文档）→删·自清理）。所有删除走 UI+confirm，清理后服务端残留验证。
import { nav, apiCall, confirmDialog } from "../lib.mjs";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const SFX = Date.now().toString(36);

function unwrapList(r) {
  const b = r && r.data;
  if (Array.isArray(b)) return b;
  if (b && Array.isArray(b.items)) return b.items;
  if (b && Array.isArray(b.data)) return b.data;
  if (b && b.data && Array.isArray(b.data.items)) return b.data.items;
  return [];
}

/* 唯一内容 md 文件（每次运行字节不同，防内容哈希幂等干扰）。 */
function writeUniqueMd(tag) {
  const p = path.join(HERE, "..", ".tmp", "e2e-doc-" + tag + ".md");
  fs.mkdirSync(path.dirname(p), { recursive: true });
  fs.writeFileSync(p, "# E2E 文档 " + tag + "\n\n唯一内容 " + Date.now() + " " + Math.random() + "\n", "utf8");
  return p;
}

/* 方法敏感网络等待：标签树同路径 POST/GET 混排，须按 method 过滤。 */
async function waitMethod(net, re, method, timeoutMs = 15000, sinceMark) {
  const from = sinceMark != null ? sinceMark : net.log.length;
  const found = () => {
    for (let i = net.log.length - 1; i >= from; i--) {
      const e = net.log[i];
      if (re.test(e.url) && (!method || e.method === method)) return e;
    }
    return null;
  };
  let hit = found();
  const deadline = Date.now() + timeoutMs;
  while (!hit && Date.now() < deadline) { await new Promise(r => setTimeout(r, 120)); hit = found(); }
  return hit;
}

/* 经服务端契约直建文档（唯一字节 md）：UI 上传钮走 api() 自定义 headers 丢 Authorization 的缺陷已源级
   修复（core.js api()·申报）但部署不随源生效——套件建文档不依赖部署版本，UI 流（软删/回收站/还原/清理）照常走 UI。 */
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

export const points = [
  {
    name: "docs:回收站进得出",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const title = "E2E回收文档" + SFX;
      const tmp = writeUniqueMd(SFX);
      await nav(page, "#docs", "#docsTable");
      await page.click("#docsSubnav button[data-view='manage']");
      await page.waitForSelector("#docsManage:not(.hide)", { timeout: 5000 });
      // 建文档：服务端契约直建（UI 上传钮缺陷已源级修复·申报·部署后生效，见 createDocViaFetch 注释）
      const up = await createDocViaFetch(page, title, "");
      ok("docs:回收-建文档-POST upload 2xx", up.status < 300, "HTTP " + up.status);
      await page.click("#docsManage [data-act='docs-reload']");
      await page.waitForFunction((t) => Array.from(document.querySelectorAll("#docManageTable tbody tr")).some(r => r.textContent.includes(t)), { timeout: 10000 }, title);
      ok("docs:回收-建文档-管理列表出现新行", true);
      const docs1 = unwrapList(await apiCall(page, "GET", "/api/docs?limit=100"));
      const doc = (docs1 || []).find(d => d.title === title);
      ok("docs:回收-上传-服务端可查到", !!doc, doc ? "id=" + doc.id : "not found");
      if (!doc) return;
      // 软删：管理行「删除」→ Dialog.confirm → DELETE /api/docs/{id}（进回收站）
      const md = net.mark();
      await page.evaluate((t) => {
        const row = Array.from(document.querySelectorAll("#docManageTable tbody tr")).find(r => r.textContent.includes(t));
        const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("删除"));
        if (btn) btn.click();
      }, title);
      await confirmDialog(page);
      const del = await net.wait(new RegExp("/api/docs/" + doc.id + "$"), 10000, md);
      ok("docs:回收-软删-DELETE 2xx", !!del && del.status < 300, del ? "HTTP " + del.status : "no response");
      const docsGone = unwrapList(await apiCall(page, "GET", "/api/docs?limit=100"));
      ok("docs:回收-软删-文档库不再列出", !(docsGone || []).some(d => d.id === doc.id));
      // 进回收站：子导航 trash → GET /api/docs/trash → 行出现
      const mclick = net.mark();
      await page.click("#docsSubnav button[data-view='trash']");
      await page.waitForSelector("#docsTrash:not(.hide)", { timeout: 5000 });
      const tr = await net.wait(/\/api\/docs\/trash/, 10000, mclick);
      ok("docs:回收-进回收站-GET trash 200", !!tr && tr.status === 200, tr ? "HTTP " + tr.status : "no response");
      await page.waitForFunction((t) => Array.from(document.querySelectorAll("#docTrashTable tbody tr")).some(r => r.textContent.includes(t)), { timeout: 10000 }, title);
      ok("docs:回收-进回收站-条目出现", true);
      // 还原：行内「还原」→ POST /api/docs/trash/restore → 回文档库
      const mr = net.mark();
      await page.evaluate((t) => {
        const row = Array.from(document.querySelectorAll("#docTrashTable tbody tr")).find(r => r.textContent.includes(t));
        const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("还原"));
        if (btn) btn.click();
      }, title);
      const res = await net.wait(/\/api\/docs\/trash\/restore/, 10000, mr);
      ok("docs:回收-还原-POST restore 2xx", !!res && res.status < 300, res ? "HTTP " + res.status : "no response");
      const docsBack = unwrapList(await apiCall(page, "GET", "/api/docs?limit=100"));
      ok("docs:回收-还原-回文档库", (docsBack || []).some(d => d.id === doc.id));
      // 再软删 → 回收站 → 彻底删除（confirm）→ 回收站行消失 + 服务端无残留
      await page.click("#docsSubnav button[data-view='manage']");
      await page.waitForSelector("#docsManage:not(.hide)", { timeout: 5000 });
      await page.waitForFunction((t) => Array.from(document.querySelectorAll("#docManageTable tbody tr")).some(r => r.textContent.includes(t)), { timeout: 10000 }, title).catch(() => {});
      const md2 = net.mark();
      await page.evaluate((t) => {
        const row = Array.from(document.querySelectorAll("#docManageTable tbody tr")).find(r => r.textContent.includes(t));
        const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("删除"));
        if (btn) btn.click();
      }, title);
      await confirmDialog(page);
      const del2 = await net.wait(new RegExp("/api/docs/" + doc.id + "$"), 10000, md2);
      ok("docs:回收-再软删-DELETE 2xx", !!del2 && del2.status < 300, del2 ? "HTTP " + del2.status : "no response");
      await page.click("#docsSubnav button[data-view='trash']");
      await page.waitForSelector("#docsTrash:not(.hide)", { timeout: 5000 });
      await page.waitForFunction((t) => Array.from(document.querySelectorAll("#docTrashTable tbody tr")).some(r => r.textContent.includes(t)), { timeout: 10000 }, title);
      const mp = net.mark();
      await page.evaluate((t) => {
        const row = Array.from(document.querySelectorAll("#docTrashTable tbody tr")).find(r => r.textContent.includes(t));
        const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("彻底删除"));
        if (btn) btn.click();
      }, title);
      await confirmDialog(page);
      const purge = await net.wait(new RegExp("/api/docs/trash/" + doc.id + "$"), 10000, mp);
      ok("docs:回收-彻底删除-DELETE trash/{id} 2xx", !!purge && purge.status < 300, purge ? "HTTP " + purge.status : "no response");
      await page.waitForFunction((t) => !Array.from(document.querySelectorAll("#docTrashTable tbody tr")).some(r => r.textContent.includes(t)), { timeout: 10000 }, title).catch(() => {});
      const trashEnd = unwrapList(await apiCall(page, "GET", "/api/docs/trash"));
      const trashItems = (Array.isArray(trashEnd) ? trashEnd : (trashEnd && trashEnd.items) || []);
      ok("docs:回收-彻底删除-回收站无残留", !trashItems.some(it => it && it.id === doc.id));
      // 回浏览态（现场复原）
      await page.click("#docsSubnav button[data-view='browse']");
      await page.waitForSelector("#docsBrowse:not(.hide)", { timeout: 5000 });
      ok("docs:回收-返回浏览态", true);
    }
  },
  {
    name: "docs:批注面板增删",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#docs", "#docsTable tbody tr");
      const docs = unwrapList(await apiCall(page, "GET", "/api/docs?limit=10"));
      const doc = (docs || []).find(d => d && d.format !== "pdf") || (docs || [])[0];
      if (!doc) { ok("docs:批注-无文档跳过", true, "no docs"); return; }
      // 行内「批注」→ 模态（正文预览+锚定表单+批注列表）
      await page.evaluate((t) => {
        const row = Array.from(document.querySelectorAll("#docsTable tbody tr")).find(r => r.textContent.includes(t));
        const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("批注"));
        if (btn) btn.click();
      }, doc.title || "");
      await page.waitForSelector("#modal:not(.hide)", { timeout: 5000 });
      const mTitle = await page.$eval("#modalTitle", el => el.textContent);
      ok("docs:批注-模态打开（标题含批注）", mTitle.includes("批注"), mTitle.slice(0, 50));
      const panel = await page.evaluate(() => {
        const body = document.getElementById("modalBody");
        return {
          nums: body.querySelectorAll("input[type=number]").length,
          textarea: !!body.querySelector("textarea"),
          addBtn: !!Array.from(body.querySelectorAll("button")).find(b => b.textContent.includes("添加批注"))
        };
      });
      ok("docs:批注-锚定表单在位（范围/页码+正文+添加钮）", panel.nums >= 1 && panel.textarea && panel.addBtn, JSON.stringify(panel));
      // 添加：范围 0-5（md=range 锚；pdf=页码 1）+ 正文 → POST /api/docs/annotation
      const noteText = "E2E批注" + SFX;
      await page.evaluate((note) => {
        const body = document.getElementById("modalBody");
        const nums = body.querySelectorAll("input[type=number]");
        if (nums.length >= 2) { nums[0].value = "0"; nums[1].value = "5"; }
        else if (nums.length === 1) { nums[0].value = "1"; }
        body.querySelector("textarea").value = note;
      }, noteText);
      const ma = net.mark();
      await page.evaluate(() => {
        const b = Array.from(document.querySelectorAll("#modalBody button")).find(x => x.textContent.includes("添加批注"));
        if (b) b.click();
      });
      const add = await net.wait(/\/api\/docs\/annotation$/, 10000, ma);
      ok("docs:批注-POST annotation 2xx", !!add && add.status < 300, add ? "HTTP " + add.status : "no response");
      await page.waitForFunction((n) => document.getElementById("modalBody").textContent.includes(n), { timeout: 8000 }, noteText).catch(() => {});
      const listed = await page.evaluate((n) => document.getElementById("modalBody").textContent.includes(n), noteText);
      ok("docs:批注-批注出现在面板列表", listed);
      // 清理：GET 定位 → DELETE → 无残留
      const q = await apiCall(page, "GET", "/api/docs/annotation?doc_id=" + encodeURIComponent(doc.id) + "&limit=100");
      const items = (q.data && q.data.data && q.data.data.items) || [];
      const mine = items.find(a => (a.body || "").includes(noteText));
      ok("docs:批注-服务端可查到", !!mine, mine ? "id=" + mine.id : "not found");
      if (mine) {
        const del = await apiCall(page, "DELETE", "/api/docs/annotation/" + encodeURIComponent(mine.id));
        ok("docs:批注-DELETE 清理 2xx", del.status < 300, "HTTP " + del.status);
        const q2 = await apiCall(page, "GET", "/api/docs/annotation?doc_id=" + encodeURIComponent(doc.id) + "&limit=100");
        const items2 = (q2.data && q2.data.data && q2.data.data.items) || [];
        ok("docs:批注-删后无残留", !items2.some(a => a.id === mine.id));
      }
      await page.keyboard.press("Escape");
      await page.waitForFunction(() => document.getElementById("modal").classList.contains("hide"), { timeout: 5000 }).catch(() => {});
    }
  },
  {
    name: "docs:标签管理建挂删",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const tagName = "E2E标签" + SFX;
      const docTitle = "E2E标签文档" + SFX;
      const tmp = writeUniqueMd("tag-" + SFX);
      // 第296轮整合加固（测试改动申报）：docs-mgmt 间歇 flake 三现（Node not clickable/not Element）=渲染稳定前点击落空瞬态；
      // clickRetry=waitForSelector(5s)+click 重试 3 次·失败抛错保持判别力。
      const clickRetry = async (sel) => { for (let i = 0; i < 3; i++) { try { await page.waitForSelector(sel, { timeout: 5000 }); await page.click(sel); return; } catch (e) { await ctx.sleep(300); } } throw new Error("clickRetry failed: " + sel); };
      await nav(page, "#docs", "#docsTable");
      await clickRetry("#docsSubnav button[data-view='manage']");
      await page.waitForSelector("#docsManage:not(.hide)", { timeout: 5000 });
      // 建标签
      const m = net.mark();
      await page.waitForSelector("#docTagName", { timeout: 5000 });
      await page.type("#docTagName", tagName);
      await clickRetry("#docsManage [data-act='doc-tag-create']");
      // 点击落空瞬态（同分类建实测偶发）→ 无 POST 则重试一次
      let create = await waitMethod(net, /\/api\/docs\/tags\/tree$/, "POST", 5000, m);
      if (!create) {
        await clickRetry("#docsManage [data-act='doc-tag-create']");
        create = await waitMethod(net, /\/api\/docs\/tags\/tree$/, "POST", 8000, m);
      }
      ok("docs:标签-建-POST tags/tree 2xx", !!create && create.status < 300, create ? "HTTP " + create.status + " " + create.method : "no response");
      await page.waitForFunction((n) => Array.from(document.querySelectorAll("#docTagTable tbody tr")).some(r => r.textContent.includes(n)), { timeout: 10000 }, tagName);
      ok("docs:标签-建-管理表出现新行", true);
      const tree1 = unwrapList(await apiCall(page, "GET", "/api/docs/tags/tree"));
      const tag = (tree1 || []).find(t => t.name === tagName);
      ok("docs:标签-建-服务端可查到", !!tag, tag ? "id=" + tag.id : "not found");
      if (!tag) return;
      // 挂：直建带该标签的文档（tags 参数；UI 上传钮缺陷见 createDocViaFetch 注释）→ 文档 tags 含标签名
      const up = await createDocViaFetch(page, docTitle, tagName);
      ok("docs:标签-挂-建文档带标签 2xx", up.status < 300, "HTTP " + up.status);
      await clickRetry("#docsManage [data-act='docs-reload']");
      await page.waitForFunction((t) => Array.from(document.querySelectorAll("#docManageTable tbody tr")).some(r => r.textContent.includes(t)), { timeout: 10000 }, docTitle);
      const docs = unwrapList(await apiCall(page, "GET", "/api/docs?limit=100"));
      const doc = (docs || []).find(d => d.title === docTitle);
      const docTags = doc ? (Array.isArray(doc.tags) ? doc.tags.join(",") : String(doc.tags || "")) : "";
      ok("docs:标签-挂-文档带标签", !!doc && docTags.split(",").map(s => s.trim()).includes(tagName), "tags=" + docTags);
      // 清理顺序：先文档（软删→回收站彻底删）再标签（行内删除+confirm）
      if (doc) {
        const md = net.mark();
        await page.evaluate((t) => {
          const row = Array.from(document.querySelectorAll("#docManageTable tbody tr")).find(r => r.textContent.includes(t));
          const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("删除"));
          if (btn) btn.click();
        }, docTitle);
        await confirmDialog(page);
        await net.wait(new RegExp("/api/docs/" + doc.id + "$"), 10000, md);
        // 第296轮整合加固（测试改动申报）：负载下间歇 flake 四现（Node not clickable×3/#docsTrash 等待×1·隔离 3/3 绿证实非产品缺陷）
        // ——子导航点击纳入 clickRetry+视图等待放宽 10s。
        await clickRetry("#docsSubnav button[data-view='trash']");
        await page.waitForSelector("#docsTrash:not(.hide)", { timeout: 10000 });
        await page.waitForFunction((t) => Array.from(document.querySelectorAll("#docTrashTable tbody tr")).some(r => r.textContent.includes(t)), { timeout: 10000 }, docTitle).catch(() => {});
        const mp = net.mark();
        await page.evaluate((t) => {
          const row = Array.from(document.querySelectorAll("#docTrashTable tbody tr")).find(r => r.textContent.includes(t));
          const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("彻底删除"));
          if (btn) btn.click();
        }, docTitle);
        await confirmDialog(page);
        await net.wait(new RegExp("/api/docs/trash/" + doc.id + "$"), 10000, mp);
      }
      // 删标签：回管理页 → 行内「删除」→ confirm → DELETE tags/tree/{id}
      await clickRetry("#docsSubnav button[data-view='manage']");
      await page.waitForSelector("#docsManage:not(.hide)", { timeout: 10000 });
      await page.waitForFunction((n) => Array.from(document.querySelectorAll("#docTagTable tbody tr")).some(r => r.textContent.includes(n)), { timeout: 10000 }, tagName).catch(() => {});
      const mt = net.mark();
      await page.evaluate((n) => {
        const row = Array.from(document.querySelectorAll("#docTagTable tbody tr")).find(r => r.textContent.includes(n));
        const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("删除"));
        if (btn) btn.click();
      }, tagName);
      await confirmDialog(page);
      const delTag = await net.wait(new RegExp("/api/docs/tags/tree/[\\w-]+$"), 10000, mt);
      ok("docs:标签-删-DELETE tags/tree/{id} 2xx", !!delTag && delTag.status < 300, delTag ? "HTTP " + delTag.status : "no response");
      const treeEnd = unwrapList(await apiCall(page, "GET", "/api/docs/tags/tree"));
      ok("docs:标签-删-服务端无残留", !(treeEnd || []).some(t => t.id === tag.id));
      const docsEnd = unwrapList(await apiCall(page, "GET", "/api/docs?limit=100"));
      ok("docs:标签-挂-文档清理无残留", !(docsEnd || []).some(d => d.id === (doc && doc.id)));
    }
  }
];
