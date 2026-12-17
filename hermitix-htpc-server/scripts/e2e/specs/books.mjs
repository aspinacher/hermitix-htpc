// specs/books.mjs — 书籍域功能点：书架渲染 / 开书阅读器渲染 / 回列表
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
    name: "books:书架渲染",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const m = net.mark();
      await nav(page, "#books", "#shelfTable");
      const resp = await net.wait(/\/api\/books/, 10000, m);
      ok("books:书架-GET /api/books 200", !!resp && resp.status === 200, resp ? "HTTP " + resp.status : "no response");
      // 行渲染判据只认真实行出现（空态可见可能是列表 reset 瞬态——实测 books 撞过此竞态）；无行时才认空态
      const gotRows = await page.waitForFunction(() => document.querySelectorAll("#shelfTable tbody tr").length > 0, { timeout: 10000 }).then(() => true).catch(() => false);
      const rows = await page.evaluate(() => document.querySelectorAll("#shelfTable tbody tr").length);
      const emptyShown = await page.evaluate(() => !!document.querySelector("#shelfEmpty:not(.hide)"));
      ok("books:书架-书目行渲染", gotRows ? rows > 0 : (emptyShown && rows === 0), "rows=" + rows + " empty=" + emptyShown);
    }
  },
  {
    name: "books:开书阅读器渲染",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#books", "#shelfTable tbody tr");
      const rows = await page.evaluate(() => document.querySelectorAll("#shelfTable tbody tr").length);
      if (!rows) { ok("books:开书-无书目跳过", true, "empty shelf"); return; }
      // 阅读器支持 pdf/epub/cbz/音频；选第一本 epub/pdf 书（TXT 等不支持格式开书为空白，另行回报）
      const shelf = unwrap(await apiCall(page, "GET", "/api/books?limit=20"));
      const target = shelf.find(b => b && ["epub", "pdf", "cbz"].includes(String(b.format || "").toLowerCase()));
      if (!target) { ok("books:开书-无 epub/pdf/cbz 书目跳过", true, "formats=" + shelf.map(b => b.format).join(",")); return; }
      const m = net.mark();
      await page.evaluate((title) => {
        const row = Array.from(document.querySelectorAll("#shelfTable tbody tr")).find(tr => (tr.querySelector("td") || {}).textContent === title);
        const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("阅读"));
        if (btn) btn.click();
      }, target.title || "");
      await page.waitForFunction(() => !document.getElementById("view-reader").classList.contains("hide"), { timeout: 8000 });
      const content = await net.wait(/\/api\/books\/[\w-]+\/content/, 15000, m);
      ok("books:开书-GET content 200", !!content && content.status === 200, content ? "HTTP " + content.status : "no response");
      const st = await page.evaluate(() => ({
        title: (document.getElementById("readerTitle") || {}).textContent || "",
        pdf: !document.getElementById("pdfArea").classList.contains("hide"),
        epub: !document.getElementById("epubArea").classList.contains("hide"),
        msg: (document.getElementById("readerMsg") || {}).textContent || ""
      }));
      ok("books:开书-阅读视图与标题", st.title.trim().length > 0, st.title);
      ok("books:开书-内容区可见（pdf 或 epub）", st.pdf || st.epub, "pdf=" + st.pdf + " epub=" + st.epub + " msg=" + st.msg.slice(0, 40));
      // 渲染实证：epub 出现 iframe 或 pdf frame src 挂载
      const rendered = await page.evaluate(() => {
        const fr = document.getElementById("pdfFrame");
        const epubIfr = document.querySelector("#epubViewer iframe");
        return !!(fr && fr.src) || !!epubIfr;
      });
      if (!rendered) {
        await page.waitForFunction(() => {
          const fr = document.getElementById("pdfFrame");
          const epubIfr = document.querySelector("#epubViewer iframe");
          return (fr && fr.src) || !!epubIfr;
        }, { timeout: 15000 }).catch(() => {});
      }
      const rendered2 = await page.evaluate(() => {
        const fr = document.getElementById("pdfFrame");
        const epubIfr = document.querySelector("#epubViewer iframe");
        return !!(fr && fr.src) || !!epubIfr;
      });
      ok("books:开书-阅读容器挂载（pdfFrame src / epub iframe）", rendered2);
    }
  },
  {
    name: "books:回列表",
    async fn(ctx) {
      const { page, ok } = ctx;
      // 前点未达阅读视图时先补开第一本书，保证本点独立可跑
      const readerOpen = await page.evaluate(() => !document.getElementById("view-reader").classList.contains("hide"));
      if (!readerOpen) {
        await nav(page, "#books", "#shelfTable tbody tr");
        await page.evaluate(() => {
          const btn = Array.from(document.querySelectorAll("#shelfTable tbody tr:first-child button")).find(b => b.textContent.includes("阅读"));
          if (btn) btn.click();
        });
      }
      await page.waitForSelector("#view-reader:not(.hide) [data-act='goto-books']", { timeout: 10000 });
      await page.click("#view-reader [data-act='goto-books']");
      await page.waitForFunction(() => !document.getElementById("view-books").classList.contains("hide"), { timeout: 8000 });
      const st = await page.evaluate(() => ({
        hash: location.hash,
        readerHidden: document.getElementById("view-reader").classList.contains("hide"),
        rows: document.querySelectorAll("#shelfTable tbody tr").length
      }));
      ok("books:回列表-回到书架视图", st.hash === "#books" && st.readerHidden && st.rows > 0, "hash=" + st.hash + " rows=" + st.rows);
    }
  }
];
