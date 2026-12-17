// specs/books-mgmt.mjs — 分类树管理（建→子分类→删·自清理）+ 阅读器目录导航 + 选中高亮→笔记（reader-annotate 流）
// + 阅读状态循环（想读→在读→读完→复原原态）。破坏性数据全自清理+服务端残留验证。
import { nav, apiCall, confirmDialog } from "../lib.mjs";

const SFX = Date.now().toString(36);

function unwrapList(r) {
  const b = r && r.data;
  if (Array.isArray(b)) return b;
  if (b && Array.isArray(b.items)) return b.items;
  if (b && Array.isArray(b.data)) return b.data;
  if (b && b.data && Array.isArray(b.data.items)) return b.data.items;
  return [];
}
function flattenCats(nodes, out) {
  (nodes || []).forEach(c => {
    if (!c) return;
    out.push(c);
    if (Array.isArray(c.children)) flattenCats(c.children, out);
  });
  return out;
}

/* 方法敏感网络等待：lib.net.wait 只认 URL——分类树同路径 POST/GET 混排，须按 method 过滤。 */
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

/* 书架行点击「阅读」：title 可能重复（txt/epub 同名）——按 标题+格式列 EPUB 精确匹配行。 */
async function clickEpubRow(page, title) {
  await page.evaluate((t) => {
    const row = Array.from(document.querySelectorAll("#shelfTable tbody tr")).find(tr => {
      const tds = tr.querySelectorAll("td");
      return tds.length >= 3 && (tds[0].textContent || "").startsWith(t) && (tds[2].textContent || "").toUpperCase() === "EPUB";
    });
    const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("阅读"));
    if (btn) btn.click();
  }, title);
}

/* 打开第一本 epub 书进阅读器（目录/笔记两点共用前置）。返回书目对象或 null。 */
async function openFirstEpub(ctx) {
  const { page } = ctx;
  await nav(page, "#books", "#shelfTable tbody tr");
  const shelf = unwrapList(await apiCall(page, "GET", "/api/books?limit=20"));
  const target = (shelf || []).find(b => b && String(b.format || "").toLowerCase() === "epub");
  if (!target) return null;
  await clickEpubRow(page, target.title || "");
  await page.waitForFunction(() => !document.getElementById("view-reader").classList.contains("hide"), { timeout: 8000 });
  // epub.js 加载完成信号：epubCtl 出现「目录」钮（reader-annotate 挂 book.loaded.navigation）
  await page.waitForFunction(() => {
    const ctl = document.getElementById("epubCtl");
    return ctl && Array.from(ctl.querySelectorAll("button")).some(b => b.textContent.includes("目录"));
  }, { timeout: 25000 }).catch(() => {});
  return target;
}

/* 书架行状态 chip 文案读取（title 定位行）。 */
const rowChip = (page, title) => page.evaluate((t) => {
  const row = Array.from(document.querySelectorAll("#shelfTable tbody tr")).find(tr => (tr.querySelector("td") || {}).textContent.includes(t));
  if (!row) return "no-row";
  const badge = row.querySelector(".badge");
  const btn = Array.from(row.querySelectorAll("button")).find(b => /想读/.test(b.textContent));
  return ((badge && badge.textContent) || "") + "|" + ((btn && btn.textContent.trim()) || "");
}, title);

export const points = [
  {
    name: "books:分类树管理",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const name = "E2E书分类" + SFX;
      const subName = "E2E子分类" + SFX;
      await nav(page, "#books", "#booksSubnav");
      await page.click("#booksSubnav button[data-view='manage']");
      await page.waitForSelector("#booksManage:not(.hide)", { timeout: 5000 });
      // 建顶级分类
      const m = net.mark();
      await page.type("#bookCatName", name);
      const preName = await page.$eval("#bookCatName", el => el.value);
      ok("books:分类-预置名校验", preName === name, preName);
      await page.click("#booksManage [data-act='bcat-create']");
      // 点击落空瞬态（实测偶发）→ 无 POST 则重试一次
      let create = await waitMethod(net, /\/api\/books\/categories\/tree$/, "POST", 5000, m);
      if (!create) {
        await page.click("#booksManage [data-act='bcat-create']");
        create = await waitMethod(net, /\/api\/books\/categories\/tree$/, "POST", 8000, m);
      }
      ok("books:分类-建-POST 2xx", !!create && create.status < 300, create ? "HTTP " + create.status + " " + create.method : "no response");
      await page.waitForFunction((n) => Array.from(document.querySelectorAll("#bookCatTable tbody tr")).some(r => r.textContent.includes(n)), { timeout: 10000 }, name);
      ok("books:分类-建-管理表出现新行", true);
      const tree1 = flattenCats(unwrapList(await apiCall(page, "GET", "/api/books/categories/tree")), []);
      const cat = tree1.find(c => c.name === name);
      ok("books:分类-建-服务端可查到", !!cat, cat ? "id=" + cat.id : "not found");
      if (!cat) return;
      // 建子分类（父级=刚建分类）
      await page.select("#bookCatParent", String(cat.id));
      const m2 = net.mark();
      await page.type("#bookCatName", subName);
      await page.click("#booksManage [data-act='bcat-create']");
      const create2 = await waitMethod(net, /\/api\/books\/categories\/tree$/, "POST", 10000, m2);
      ok("books:分类-建子-POST 2xx", !!create2 && create2.status < 300, create2 ? "HTTP " + create2.status : "no response");
      await page.waitForFunction((n) => Array.from(document.querySelectorAll("#bookCatTable tbody tr")).some(r => r.textContent.includes(n)), { timeout: 10000 }, subName);
      ok("books:分类-建子-管理表出现新行", true);
      const tree2 = flattenCats(unwrapList(await apiCall(page, "GET", "/api/books/categories/tree")), []);
      const sub = tree2.find(c => c.name === subName);
      ok("books:分类-建子-parentId 归属正确", !!sub && String(sub.parentId) === String(cat.id), sub ? "parentId=" + JSON.stringify(sub.parentId) : "not found");
      // 删（子→父）：行内「删除」直删（无 confirm）→ DELETE → 服务端无残留
      for (const pair of [["子分类", sub], ["父分类", cat]]) {
        const label = pair[0], target = pair[1];
        if (!target) continue;
        const md = net.mark();
        await page.evaluate((n) => {
          const row = Array.from(document.querySelectorAll("#bookCatTable tbody tr")).find(r => r.textContent.includes(n));
          const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("删除"));
          if (btn) btn.click();
        }, target.name);
        await confirmDialog(page);
        const del = await waitMethod(net, new RegExp("/api/books/categories/tree/[\\w-]+$"), "DELETE", 10000, md);
        ok("books:分类-删" + label + "-DELETE 2xx", !!del && del.status < 300, del ? "HTTP " + del.status : "no response");
      }
      await page.waitForFunction((n) => !Array.from(document.querySelectorAll("#bookCatTable tbody tr")).some(r => r.textContent.includes(n)), { timeout: 10000 }, name).catch(() => {});
      const treeEnd = flattenCats(unwrapList(await apiCall(page, "GET", "/api/books/categories/tree")), []);
      ok("books:分类-删后服务端无残留", !treeEnd.some(c => c.id === cat.id || c.id === (sub && sub.id)), "remain=" + treeEnd.length);
      // 浏览侧过滤树容器在位
      await page.click("#booksSubnav button[data-view='browse']");
      await page.waitForSelector("#bookCatTreeBody", { timeout: 8000 });
      ok("books:分类-浏览侧过滤树在位", true);
    }
  },
  {
    name: "books:阅读器目录导航",
    async fn(ctx) {
      const { page, ok } = ctx;
      const target = await openFirstEpub(ctx);
      if (!target) { ok("books:目录-无 epub 书目跳过", true, "no epub"); return; }
      const hasBtn = await page.evaluate(() => {
        const ctl = document.getElementById("epubCtl");
        return !!(ctl && Array.from(ctl.querySelectorAll("button")).some(b => b.textContent.includes("目录")));
      });
      ok("books:目录-目录钮在位", hasBtn);
      if (!hasBtn) return;
      // 目录钮点击 → 抽屉开（偶发连击/重渲吞点击 → 重试至抽屉稳定打开）
      let drawer = { shown: false, items: 0, text: "" };
      for (let i = 0; i < 3 && !drawer.shown; i++) {
        await page.evaluate(() => {
          const ctl = document.getElementById("epubCtl");
          const btn = ctl && Array.from(ctl.querySelectorAll("button")).find(b => b.textContent.includes("目录"));
          if (btn) btn.click();
        });
        await page.waitForSelector("#readerTocDrawer", { timeout: 5000 }).catch(() => {});
        drawer = await page.evaluate(() => {
          const dr = document.getElementById("readerTocDrawer");
          const list = document.getElementById("readerTocList");
          return { shown: !!dr && dr.style.display !== "none", items: list ? list.querySelectorAll("button").length : 0, text: list ? list.textContent.trim().slice(0, 50) : "" };
        });
        if (!drawer.shown) await ctx.sleep(600);
      }
      ok("books:目录-抽屉打开", drawer.shown, JSON.stringify({ shown: drawer.shown }));
      if (drawer.items === 0) {
        ok("books:目录-无目录时显示空态", /目录/.test(drawer.text), drawer.text);
      } else {
        ok("books:目录-目录条目渲染", drawer.items > 0, "items=" + drawer.items);
        // 点首条目 → 面板收起（rendition.display 跳转；失败会 toast 不静默）
        await page.evaluate(() => { const b = document.querySelector("#readerTocList button"); if (b) b.click(); });
        await page.waitForFunction(() => document.getElementById("readerTocDrawer").style.display === "none", { timeout: 5000 }).catch(() => {});
        const closed = await page.evaluate(() => document.getElementById("readerTocDrawer").style.display === "none");
        ok("books:目录-点条目后面板收起（跳转）", closed);
        const errToast = await page.evaluate(() => /目录跳转失败/.test(document.body.textContent));
        ok("books:目录-跳转无失败提示", !errToast);
      }
    }
  },
  {
    name: "books:选中高亮笔记",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      let target = null;
      let iframeOk = await page.evaluate(() => !!document.querySelector("#epubViewer iframe")).catch(() => false);
      if (!iframeOk) {
        // 阅读器非 EPUB 态（前点状态不可靠/开错书）→ 重新打开 EPUB 书
        await nav(page, "#books", "#shelfTable tbody tr");
        target = await openFirstEpub(ctx);
        iframeOk = await page.waitForFunction(() => !!document.querySelector("#epubViewer iframe"), { timeout: 20000 }).then(() => true).catch(() => false);
      } else {
        const shelf = unwrapList(await apiCall(page, "GET", "/api/books?limit=20"));
        target = (shelf || []).find(b => b && String(b.format || "").toLowerCase() === "epub") || null;
      }
      if (!target) { ok("books:笔记-无 epub 书目跳过", true, "no epub"); return; }
      if (!iframeOk) { ok("books:笔记-epub iframe 未挂载", false, "no iframe after reopen"); return; }
      // epub 首屏=封面（纯 SVG 图无文本）——经目录跳正文章节，选区才有文本可扫
      const tocJump = await page.evaluate(() => {
        const ctl = document.getElementById("epubCtl");
        const b = ctl && Array.from(ctl.querySelectorAll("button")).find(x => x.textContent.includes("目录"));
        if (b) { b.click(); return true; }
        return false;
      });
      if (tocJump) {
        await page.waitForSelector("#readerTocList button", { timeout: 8000 }).catch(() => {});
        await page.evaluate(() => { const b = document.querySelector("#readerTocList button"); if (b) b.click(); });
        await page.waitForFunction(() => document.getElementById("readerTocDrawer").style.display === "none", { timeout: 5000 }).catch(() => {});
        await ctx.sleep(800);
      }
      // 模拟 iframe 内选区（epub.js Contents selectionchange → rendition "selected"）
      // epub 章节异步渲染——iframe 就位后正文文本可能后到：重试扫描长文本节点
      const trySelect = () => page.evaluate(() => {
        const ifr = document.querySelector("#epubViewer iframe");
        if (!ifr || !ifr.contentDocument) return "no-iframe";
        const doc = ifr.contentDocument;
        if (!doc.body) return "no-body";
        const walker = doc.createTreeWalker(doc.body, NodeFilter.SHOW_TEXT);
        let node = null;
        while (walker.nextNode()) { const t = walker.currentNode.textContent.trim(); if (t.length > 12) { node = walker.currentNode; break; } }
        if (!node) return "no-text";
        const range = doc.createRange();
        range.setStart(node, 0);
        range.setEnd(node, Math.min(8, node.textContent.length));
        const sel = ifr.contentWindow.getSelection();
        sel.removeAllRanges();
        sel.addRange(range);
        return "ok";
      });
      let selOk = "no-iframe";
      for (let i = 0; i < 12 && selOk !== "ok"; i++) {
        selOk = await trySelect();
        if (selOk !== "ok") await ctx.sleep(500);
      }
      ok("books:笔记-iframe 选区模拟", selOk === "ok", selOk);
      if (selOk !== "ok") return;
      // 选区动作条（250ms 防抖 → chip「高亮笔记」钮）
      const chipOk = await page.waitForFunction(() => {
        const area = document.getElementById("epubArea");
        return area && Array.from(area.querySelectorAll("button")).some(b => b.textContent.includes("高亮笔记"));
      }, { timeout: 10000 }).then(() => true).catch(() => false);
      ok("books:笔记-选区动作条出现", chipOk);
      if (!chipOk) return;
      await page.evaluate(() => {
        const area = document.getElementById("epubArea");
        const b = Array.from(area.querySelectorAll("button")).find(x => x.textContent.includes("高亮笔记"));
        if (b) b.click();
      });
      await page.waitForSelector("#modal:not(.hide) #modalBody textarea", { timeout: 5000 });
      const mTitle = await page.$eval("#modalTitle", el => el.textContent);
      ok("books:笔记-笔记模态打开", mTitle.includes("高亮笔记"), mTitle.slice(0, 40));
      const noteText = "E2E笔记" + SFX;
      await page.evaluate((t) => { document.querySelector("#modalBody textarea").value = t; }, noteText);
      const mn = net.mark();
      await page.evaluate(() => {
        const b = Array.from(document.querySelectorAll("#modalBody button")).find(x => x.textContent.trim() === "保存");
        if (b) b.click();
      });
      const note = await net.wait(/\/api\/books\/[\w-]+\/notes$/, 10000, mn);
      ok("books:笔记-POST notes 2xx", !!note && note.status < 300, note ? "HTTP " + note.status : "no response");
      // 选中区即刻高亮 <mark.hx-note-hl>
      // 高亮 mark 在 epub iframe 的 contentDocument 内（applyHighlight 操作 rendition contents）
      const marked = await page.waitForFunction(() => {
        const ifr = document.querySelector("#epubViewer iframe");
        const doc = ifr && ifr.contentDocument;
        return !!(doc && doc.querySelector("mark.hx-note-hl"));
      }, { timeout: 8000 }).then(() => true).catch(() => false);
      ok("books:笔记-选中即刻高亮 mark", marked);
      // 清理：GET notes 定位 → DELETE → 无残留
      const notes = unwrapList(await apiCall(page, "GET", "/api/books/" + encodeURIComponent(target.id) + "/notes"));
      const mine = (notes || []).find(n => (n.text || "").includes(noteText));
      ok("books:笔记-服务端可查到", !!mine, mine ? "id=" + mine.id : "not found");
      if (mine) {
        const del = await apiCall(page, "DELETE", "/api/books/" + encodeURIComponent(target.id) + "/notes/" + encodeURIComponent(mine.id));
        ok("books:笔记-DELETE 清理 2xx", del.status < 300, "HTTP " + del.status);
        const after = unwrapList(await apiCall(page, "GET", "/api/books/" + encodeURIComponent(target.id) + "/notes"));
        ok("books:笔记-删后无残留", !(after || []).some(n => n.id === mine.id));
      }
      await page.keyboard.press("Escape");
    }
  },
  {
    name: "books:阅读状态循环",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#books", "#shelfTable tbody tr");
      const shelf = unwrapList(await apiCall(page, "GET", "/api/books?limit=20"));
      if (!shelf || !shelf.length) { ok("books:状态-无书目跳过", true, "no books"); return; }
      // 循环前置=想读或无态（闭集 want→reading→finished；reading/finished 起始的书菜单路径不同，选无态/想读的书）
      const target = shelf.find(b => b.readStatus == null) || shelf.find(b => b.readStatus === "want") || null;
      if (!target) { ok("books:状态-无可循环书目跳过", true, "statuses=" + shelf.map(b => b.readStatus).join(",")); return; }
      const targetStatus = target.readStatus == null ? null : String(target.readStatus);
      const title = target.title || "";
      const openMore = () => page.evaluate((t) => {
        const row = Array.from(document.querySelectorAll("#shelfTable tbody tr")).find(tr => (tr.querySelector("td") || {}).textContent.includes(t));
        const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("更多"));
        if (btn) btn.click();
      }, title);
      const clickStatusItem = (frag) => page.evaluate((f) => {
        const b = Array.from(document.querySelectorAll("#modalBody button")).find(x => x.textContent.includes(f));
        if (b) b.click();
      }, frag);
      // 1) 想读：行内「想读」钮 → POST /wants → chip 想读
      if (targetStatus !== "want") {
        const mw = net.mark();
        await page.evaluate((t) => {
          const row = Array.from(document.querySelectorAll("#shelfTable tbody tr")).find(tr => (tr.querySelector("td") || {}).textContent.includes(t));
          const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.trim() === "想读");
          if (btn) btn.click();
        }, title);
        const w = await net.wait(/\/api\/books\/wants$/, 10000, mw);
        ok("books:状态-想读-POST wants 2xx", !!w && (w.status === 200 || w.status === 201), w ? "HTTP " + w.status : "no response");
      } else {
        ok("books:状态-想读-原态即 want（免 POST）", true, "skip");
      }
      await page.waitForFunction((t) => {
        const row = Array.from(document.querySelectorAll("#shelfTable tbody tr")).find(tr => (tr.querySelector("td") || {}).textContent.includes(t));
        const badge = row && row.querySelector(".badge");
        return badge && badge.textContent.includes("想读");
      }, { timeout: 8000 }, title).catch(() => {});
      const chip1 = await rowChip(page, title);
      ok("books:状态-想读-chip 更新", chip1.startsWith("想读"), "chip=" + chip1);
      // 2) 更多菜单 →「状态 → 在读」→ PUT reading
      await openMore();
      await page.waitForSelector("#modal:not(.hide) #modalBody button", { timeout: 5000 });
      const m1 = net.mark();
      await clickStatusItem("状态 → 在读");
      const r1 = await net.wait(/\/api\/books\/[\w-]+\/status$/, 10000, m1);
      ok("books:状态-在读-PUT status 2xx", !!r1 && r1.status < 300, r1 ? "HTTP " + r1.status : "no response");
      await page.waitForFunction((t) => {
        const row = Array.from(document.querySelectorAll("#shelfTable tbody tr")).find(tr => (tr.querySelector("td") || {}).textContent.includes(t));
        const badge = row && row.querySelector(".badge");
        return badge && badge.textContent.includes("在读");
      }, { timeout: 8000 }, title).catch(() => {});
      const chip2 = await rowChip(page, title);
      ok("books:状态-在读-chip 更新", chip2.startsWith("在读"), "chip=" + chip2);
      // 3) 更多菜单 →「状态 → 读完」→ PUT finished（闭集终态）
      await openMore();
      await page.waitForSelector("#modal:not(.hide) #modalBody button", { timeout: 5000 });
      const m2 = net.mark();
      await clickStatusItem("状态 → 读完");
      const r2 = await net.wait(/\/api\/books\/[\w-]+\/status$/, 10000, m2);
      ok("books:状态-读完-PUT status 2xx", !!r2 && r2.status < 300, r2 ? "HTTP " + r2.status : "no response");
      await page.waitForFunction((t) => {
        const row = Array.from(document.querySelectorAll("#shelfTable tbody tr")).find(tr => (tr.querySelector("td") || {}).textContent.includes(t));
        const badge = row && row.querySelector(".badge");
        return badge && badge.textContent.includes("读完");
      }, { timeout: 8000 }, title).catch(() => {});
      const chip3 = await rowChip(page, title);
      ok("books:状态-读完-chip 更新", chip3.startsWith("读完"), "chip=" + chip3);
      // 4) 复原原态：PUT want（闭集内任意态可设）→ 原态 null 再 DELETE wants 清 null
      const rs1 = await apiCall(page, "PUT", "/api/books/" + encodeURIComponent(target.id) + "/status", { status: "want" });
      ok("books:状态-复原-PUT want 2xx", rs1.status < 300, "HTTP " + rs1.status);
      if (targetStatus === null) {
        const rw = await apiCall(page, "DELETE", "/api/books/wants/" + encodeURIComponent(target.id));
        ok("books:状态-复原-移出想读清 null 2xx", rw.status < 300 || rw.status === 204, "HTTP " + rw.status);
      }
      // 重导航验证服务端+DOM 复原
      await nav(page, "#books", "#shelfTable tbody tr");
      const shelfEnd = unwrapList(await apiCall(page, "GET", "/api/books?limit=20"));
      const endBook = (shelfEnd || []).find(b => b.id === target.id);
      const endStatus = endBook && endBook.readStatus == null ? null : String(endBook && endBook.readStatus);
      ok("books:状态-复原-服务端回原态", endStatus === targetStatus, "orig=" + String(targetStatus) + " now=" + String(endStatus));
      const chipEnd = await rowChip(page, title);
      ok("books:状态-复原-chip/钮复原", targetStatus === null ? chipEnd === "|想读" : chipEnd.startsWith("想读") || chipEnd.startsWith("在读") || chipEnd.startsWith("读完"), chipEnd.slice(0, 40));
    }
  }
];
