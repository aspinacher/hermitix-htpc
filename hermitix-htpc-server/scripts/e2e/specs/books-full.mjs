// specs/books-full.mjs — 第289轮·书籍功能全量实装验证批（用户口径「书籍的功能还没有实装验证」·规则24 先验证取证）
// 覆盖：上传入库/拒收双判 · 六格式开阅读（epub/pdf/txt/html/md/cbz；txt=284轮回归）· 书签/笔记抽屉 · 进度同步 · 想读面板+平铺 · 分类挂接/过滤/重命名 · 检索 · 维度打标/过滤 · 元数据/OPF · 删除+级联 · 平铺切换 · 残留安全网。
// 破坏性数据全自清理+服务端残留验证（SFX 唯一标记；安全网兜底）。写权：本文件新文件；lib/run/既有 spec 零改动（run.js 增补条目归主会话）。独立跑：node specs/books-full.mjs；E2E_VIEW_READER_OVERRIDE=<path> 拦截 view-reader.js 回本地（不部署验源级修复）。
// 第293轮更新（书籍前端残量批）：PDF 挂载检查双态兼容（直连 content?token=/回落 blob:；严格双态断言移 books-full2.mjs·触顶拆批先例）；共享助手加 export 供复用；余点逻辑冻结。
import { nav, apiCall, confirmDialog } from "../lib.mjs"; import fs from "node:fs"; import path from "node:path"; import zlib from "node:zlib"; import { fileURLToPath } from "node:url";
const HERE = path.dirname(fileURLToPath(import.meta.url));
const TMP = path.join(HERE, ".tmp", "books-full");
fs.mkdirSync(TMP, { recursive: true });
const SFX = Date.now().toString(36);
const PREFIX = "E2E书";
const createdBooks = []; // 安全网清理依据（仅本批 SFX 标记书；播种智能体数据零交集）
/* ===== 样本生成器（自产·唯一字节防 dedup 409；结构自检不过=fixture 红，不假绿） ===== */
const CRC_TABLE = (() => { const t = new Int32Array(256); for (let n = 0; n < 256; n++) { let c = n; for (let k = 0; k < 8; k++) c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1); t[n] = c; } return t; })();
function crc32(buf) { let c = 0xffffffff; for (let i = 0; i < buf.length; i++) c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; }
function pngBytes(w, h, rgb) {
  const chunk = (type, data) => { const len = Buffer.alloc(4); len.writeUInt32BE(data.length); const td = Buffer.concat([Buffer.from(type, "ascii"), data]); const cr = Buffer.alloc(4); cr.writeUInt32BE(crc32(td)); return Buffer.concat([len, td, cr]); };
  const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(w, 0); ihdr.writeUInt32BE(h, 4); ihdr[8] = 8; ihdr[9] = 6;
  const raw = Buffer.alloc(h * (1 + w * 4));
  for (let y = 0; y < h; y++) { const off = y * (1 + w * 4); for (let x = 0; x < w; x++) { raw[off + 1 + x * 4] = rgb[0]; raw[off + 2 + x * 4] = rgb[1]; raw[off + 3 + x * 4] = rgb[2]; raw[off + 4 + x * 4] = 255; } }
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk("IHDR", ihdr), chunk("IDAT", zlib.deflateSync(raw, { level: 9 })), chunk("IEND", Buffer.alloc(0))]);
}
export function makePdfBytes(text) {
  const content = "BT /F1 24 Tf 72 720 Td (" + text + ") Tj ET";
  const objs = ["<< /Type /Catalog /Pages 2 0 R >>", "<< /Type /Pages /Kids [3 0 R] /Count 1 >>", "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>", "<< /Length " + content.length + " >>\nstream\n" + content + "\nendstream", "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"];
  let head = "%PDF-1.4\n"; const offsets = [];
  for (let i = 0; i < objs.length; i++) { offsets.push(Buffer.byteLength(head, "latin1")); head += (i + 1) + " 0 obj\n" + objs[i] + "\nendobj\n"; }
  let xref = "xref\n0 " + (objs.length + 1) + "\n0000000000 65535 f \n";
  for (const off of offsets) xref += String(off).padStart(10, "0") + " 00000 n \n";
  const startxref = Buffer.byteLength(head, "latin1");
  head += xref + "trailer\n<< /Size " + (objs.length + 1) + " /Root 1 0 R >>\nstartxref\n" + startxref + "\n%%EOF\n";
  const buf = Buffer.from(head, "latin1");
  for (let i = 0; i < offsets.length; i++) { const want = (i + 1) + " 0 obj\n"; if (buf.slice(offsets[i], offsets[i] + want.length).toString("latin1") !== want) throw new Error("pdf fixture self-check fail obj" + (i + 1)); }
  if (buf.slice(startxref, startxref + 4).toString("latin1") !== "xref") throw new Error("pdf fixture self-check fail startxref");
  return buf;
}
function makeZipBytes(entries) { // stored（method 0）——JSZip/Java ZipInputStream 双兼容
  const locals = []; const centrals = []; let offset = 0;
  for (const e of entries) {
    const name = Buffer.from(e.name, "utf8"); const crc = crc32(e.buf);
    const lh = Buffer.alloc(30); lh.writeUInt32LE(0x04034b50, 0); lh.writeUInt16LE(20, 4); lh.writeUInt16LE(0x2821, 12); lh.writeUInt32LE(crc, 14); lh.writeUInt32LE(e.buf.length, 18); lh.writeUInt32LE(e.buf.length, 22); lh.writeUInt16LE(name.length, 26);
    locals.push(lh, name, e.buf);
    const ch = Buffer.alloc(46); ch.writeUInt32LE(0x02014b50, 0); ch.writeUInt16LE(20, 4); ch.writeUInt16LE(20, 6); ch.writeUInt16LE(0x2821, 14); ch.writeUInt32LE(crc, 16); ch.writeUInt32LE(e.buf.length, 20); ch.writeUInt32LE(e.buf.length, 24); ch.writeUInt16LE(name.length, 28); ch.writeUInt32LE(offset, 42);
    centrals.push(ch, name); offset += lh.length + name.length + e.buf.length;
  }
  const cdBuf = Buffer.concat(centrals);
  const eocd = Buffer.alloc(22); eocd.writeUInt32LE(0x06054b50, 0); eocd.writeUInt16LE(entries.length, 8); eocd.writeUInt16LE(entries.length, 10); eocd.writeUInt32LE(cdBuf.length, 12); eocd.writeUInt32LE(offset, 16);
  return Buffer.concat([...locals, cdBuf, eocd]);
}
function makeCbzBytes() {
  const zip = makeZipBytes([{ name: "page-01.png", buf: pngBytes(16, 16, [220, 60, 60]) }, { name: "page-02.png", buf: pngBytes(16, 16, [60, 90, 220]) }]);
  if (!(zip[0] === 0x50 && zip[1] === 0x4b && zip[3] === 0x04 && zip.slice(zip.length - 22).readUInt32LE(0) === 0x06054b50)) throw new Error("cbz fixture self-check fail");
  return zip;
}
export function writeSample(name, data) { const p = path.join(TMP, name); fs.writeFileSync(p, data); return p; }
const sampleTxt = () => writeSample("main-" + SFX + ".txt", Buffer.from(PREFIX + "主样本 " + SFX + "\n\n" + ("Alice was beginning to get very tired of sitting by her sister on the bank. ".repeat(12)) + "\nE2E-MARKER-" + SFX + "\n", "utf8"));
const sampleHtml = () => writeSample("html-" + SFX + ".html", Buffer.from("<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>" + PREFIX + "HTML样本 " + SFX + "</title></head><body><h1>E2E HTML 标题 " + SFX + "</h1><p>正文段落：这本书籍功能验证批自产样本。</p></body></html>\n", "utf8"));
const sampleMd = () => writeSample("md-" + SFX + ".md", Buffer.from("# E2E MD 标题 " + SFX + "\n\n- 列表项一\n- 列表项二\n\n正文：书籍功能验证批自产 markdown 样本，标记 E2E-MD-" + SFX + "。\n", "utf8"));
/* ===== 通用助手 ===== */
export function unwrapList(r) { const b = r && r.data; if (Array.isArray(b)) return b; if (b && Array.isArray(b.items)) return b.items; if (b && b.data && Array.isArray(b.data.items)) return b.data.items; return []; }
export const flatTree = (tree) => { const out = []; (function walk(ns) { (ns || []).forEach(n => { out.push(n); walk(n && n.children); }); })(tree); return out; };
export const envData = async (ctx, p) => ((await apiCall(ctx.page, "GET", p)).data || {}).data;
export async function waitMethod(net, re, method, timeoutMs = 15000, sinceMark) {
  const from = sinceMark != null ? sinceMark : net.log.length;
  const found = () => { for (let i = net.log.length - 1; i >= from; i--) { const e = net.log[i]; if (re.test(e.url) && (!method || e.method === method)) return e; } return null; };
  let hit = found(); const deadline = Date.now() + timeoutMs;
  while (!hit && Date.now() < deadline) { await new Promise(r => setTimeout(r, 120)); hit = found(); } return hit;
}
async function clearAndType(page, sel, text) {
  await page.waitForSelector(sel, { timeout: 8000 });
  await page.$eval(sel, el => { el.value = ""; });
  if (text) await page.type(sel, text);
}
const bookById = async (ctx, id) => ((await apiCall(ctx.page, "GET", "/api/books/" + encodeURIComponent(id))).data || {}).data || null; // 信封解包：apiCall.data={code,data,traceId}，书实体在 .data
export async function findBookByTitle(ctx, title) { return unwrapList(await apiCall(ctx.page, "GET", "/api/books?limit=200")).find(b => b && b.title === title) || null; }
export async function deleteBookApi(ctx, id) { const r = await apiCall(ctx.page, "DELETE", "/api/books/" + encodeURIComponent(id)); return r.status < 300 || r.status === 204; }
/* 通用按钮点击：scope 内找含 label 的按钮；opts.idx 选第几个 scope，opts.row 先取子行，opts.inRow 限定行文本。 */
export async function clickBtn(ctx, scopeSel, label, opts = {}) {
  return ctx.page.evaluate((s, lb, o) => {
    const scopes = Array.from(document.querySelectorAll(s));
    const list = o.idx != null ? [scopes[o.idx]].filter(Boolean) : scopes;
    for (const sc of list) {
      const rows = o.row ? Array.from(sc.querySelectorAll(o.row)) : [sc];
      for (const r of rows) {
        if (o.inRow && !(r.textContent || "").includes(o.inRow)) continue;
        const b = Array.from(r.querySelectorAll("button")).find(x => x.textContent.includes(lb));
        if (b) { b.click(); return true; }
      }
    } return false;
  }, scopeSel, label, opts);
}
const clickRowBtn = (ctx, scopeSel, rowName, btnLabel) => clickBtn(ctx, scopeSel, btnLabel, { inRow: rowName });
const waitText = (ctx, sel, text, timeout = 10000) => ctx.page.waitForFunction((s, t) => { const el = document.querySelector(s); return !!el && (el.textContent || "").includes(t); }, { timeout }, sel, text).then(() => true).catch(() => false);
/* 书架行点击「阅读」：标题前缀+格式列双匹配（Alice TXT/EPUB 同名不同格式不串）。
 * 第297轮规模化适配（申报）：书架首屏=50 行——3y 规模下旧基线书可能出首屏（Alice TXT index=120/123 实证红）。
 * 改「翻页定位」：#shelfMore 逐页累加载至目标行在位（纯 UI 交互·任意规模可定位；不用 bookQuery 检索——
 * app.js Enter 映射对 INPUT 死代码（392 行早退·D3 缺陷实证）检索触发无效）。 */
export async function openBookRow(ctx, title, fmt) {
  const { page } = ctx;
  await nav(page, "#books", "#shelfTable tbody tr");
  const rowFound = () => page.evaluate((t, f) => Array.from(document.querySelectorAll("#shelfTable tbody tr")).some(tr => {
    const tds = tr.querySelectorAll("td");
    return tds.length >= 3 && (tds[0].textContent || "").startsWith(t) && (tds[2].textContent || "").toUpperCase() === f;
  }), title, String(fmt).toUpperCase());
  for (let k = 0; k < 6 && !(await rowFound()); k++) {
    const more = await page.evaluate(() => { const b = document.getElementById("shelfMore"); return b ? { disabled: b.disabled } : null; });
    if (!more || more.disabled) break;
    await page.click("#shelfMore");
    await page.waitForFunction((t, f) => Array.from(document.querySelectorAll("#shelfTable tbody tr")).some(tr => {
      const tds = tr.querySelectorAll("td");
      return tds.length >= 3 && (tds[0].textContent || "").startsWith(t) && (tds[2].textContent || "").toUpperCase() === f;
    }), { timeout: 10000 }, title, String(fmt).toUpperCase()).catch(() => {});
  }
  const clicked = await page.evaluate((t, f) => {
    const row = Array.from(document.querySelectorAll("#shelfTable tbody tr")).find(tr => { const tds = tr.querySelectorAll("td"); return tds.length >= 3 && (tds[0].textContent || "").startsWith(t) && (tds[2].textContent || "").toUpperCase() === f; });
    const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("阅读"));
    if (btn) { btn.click(); return true; } return false;
  }, title, String(fmt).toUpperCase());
  await page.waitForFunction(() => !document.getElementById("view-reader").classList.contains("hide"), { timeout: 8000 });
  return clicked;
}
const rowHasText = (ctx, title, timeout = 10000) => ctx.page.waitForFunction((t) => Array.from(document.querySelectorAll("#shelfTable tbody tr")).some(tr => (tr.querySelector("td") || {}).textContent.includes(t)), { timeout }, title).then(() => true).catch(() => false);
const shelfChip = (ctx, title) => ctx.page.evaluate((t) => { const row = Array.from(document.querySelectorAll("#shelfTable tbody tr")).find(tr => (tr.querySelector("td") || {}).textContent.includes(t)); const badge = row && row.querySelector(".badge"); return badge ? badge.textContent : ""; }, title);
export async function openMoreMenu(ctx, title) {
  await ctx.page.evaluate((t) => { const row = Array.from(document.querySelectorAll("#shelfTable tbody tr")).find(tr => (tr.querySelector("td") || {}).textContent.includes(t)); const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("更多")); if (btn) btn.click(); }, title);
  await ctx.page.waitForSelector("#modal:not(.hide) #modalBody button", { timeout: 6000 });
}
export const clickMenuItem = (ctx, fragment) => clickBtn(ctx, "#modalBody", fragment);
/* Dialog.prompt 填写+确定（输入框=#modalBody input[type=text]；确定=.form-row 首个非 ghost 钮）。 */
async function fillPrompt(ctx, text) {
  const { page } = ctx;
  await page.waitForSelector("#modal:not(.hide) #modalBody input[type=text]", { timeout: 6000 });
  await page.evaluate((t) => { document.querySelector("#modalBody input[type=text]").value = t; }, text);
  await page.evaluate(() => { const btns = Array.from(document.querySelectorAll("#modalBody .form-row button")); const ok = btns.find(b => !b.classList.contains("ghost")) || btns[0]; if (ok) ok.click(); });
  await page.waitForFunction(() => document.getElementById("modal").classList.contains("hide"), { timeout: 6000 });
}
async function gotoManage(ctx) {
  await nav(ctx.page, "#books", "#booksSubnav");
  await ctx.page.click("#booksSubnav button[data-view='manage']");
  await ctx.page.waitForSelector("#booksManage:not(.hide)", { timeout: 6000 });
}
export const gotoBrowse = async (ctx) => { await nav(ctx.page, "#books", "#booksSubnav"); await ctx.page.click("#booksSubnav button[data-view='browse']"); await ctx.page.waitForSelector("#booksBrowse:not(.hide)", { timeout: 6000 }); };
/* UI 上传：manage 页填书名/作者 + file input 直塞（accept 属性不影响 uploadFile）+ 点上传。 */
async function uploadViaUI(ctx, title, author, filePath) {
  const { page, net } = ctx;
  await gotoManage(ctx);
  await clearAndType(page, "#bookTitle", title);
  await clearAndType(page, "#bookAuthor", author || "");
  const input = await page.$("#bookFile");
  await input.uploadFile(filePath);
  const m = net.mark();
  await page.click("#booksManage [data-act='book-upload']");
  return net.wait(/\/api\/books\/upload/, 25000, m);
}
/* 服务端双判/白名单对照（raw octet-stream，page 内 fetch 带会话 token）。 */
export async function rawUpload(ctx, title, format, buf) {
  return ctx.page.evaluate(async (title, format, b64) => {
    const token = localStorage.getItem("hermitix_token") || localStorage.getItem("hermitix.token") || "";
    const bin = atob(b64); const u8 = new Uint8Array(bin.length); for (let i = 0; i < bin.length; i++) u8[i] = bin.charCodeAt(i);
    const resp = await fetch("/api/books/upload?title=" + encodeURIComponent(title) + "&format=" + encodeURIComponent(format), { method: "POST", headers: { "Content-Type": "application/octet-stream", Authorization: "Bearer " + token }, body: u8 });
    let data = null; try { data = await resp.json(); } catch (e) { /* 非 JSON 体 */ }
    return { status: resp.status, data };
  }, title, format, buf.toString("base64"));
}
/* EPUB 载体助手：打开书架第一本 epub 进阅读器（抽屉/进度两点共用）。 */
async function openFirstEpub(ctx) {
  const { page } = ctx;
  await nav(page, "#books", "#shelfTable tbody tr");
  const target = unwrapList(await apiCall(page, "GET", "/api/books?limit=50")).find(b => b && String(b.format || "").toLowerCase() === "epub");
  if (!target || !await openBookRow(ctx, target.title || "", "epub")) return null;
  await page.waitForFunction(() => { const ctl = document.getElementById("epubCtl"); return ctl && !ctl.classList.contains("hide"); }, { timeout: 25000 }).catch(() => {});
  return target;
}
const backToBooks = async (ctx) => { await ctx.page.click("#view-reader [data-act='goto-books']"); await ctx.page.waitForFunction(() => !document.getElementById("view-books").classList.contains("hide"), { timeout: 8000 }); };
export const points = [
  {
    name: "books-full:上传入库与拒收双判",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      // ① 主样本 TXT 入库（UI 上传链；后续生命周期点共用）
      const title = PREFIX + "主样本" + SFX;
      const m = net.mark();
      const resp = await uploadViaUI(ctx, title, "E2E作者", sampleTxt());
      ok("books-full:上传-POST upload 2xx", !!resp && resp.status < 300, resp ? "HTTP " + resp.status : "no response");
      await ctx.sleep(800);
      const msg = await page.$eval("#bookMsg", el => el.textContent);
      ok("books-full:上传-入库成功提示", msg.includes("入库成功"), msg.slice(0, 40));
      const b = await findBookByTitle(ctx, title);
      ok("books-full:上传-服务端可查到", !!b && b.format === "txt", b ? "id=" + b.id + " fmt=" + b.format : "not found");
      if (b) createdBooks.push({ id: b.id, title });
      ctx.mainBook = b || null;
      // ② 客户端扩展名拒收：.exe 不在 BOOK_UPLOAD_FORMATS → 可见提示且零 POST（回管理页：①成功后 loadShelf 已切浏览页）
      await gotoManage(ctx);
      const exePath = writeSample("bad-" + SFX + ".exe", Buffer.from("MZ-fake-exe-bytes-" + SFX));
      await clearAndType(page, "#bookTitle", PREFIX + "拒收" + SFX);
      const input = await page.$("#bookFile");
      await input.uploadFile(exePath);
      const m2 = net.mark();
      await page.click("#booksManage [data-act='book-upload']");
      await ctx.sleep(700);
      const msg2 = await page.$eval("#bookMsg", el => el.textContent);
      ok("books-full:拒收-客户端扩展名拒收提示", msg2.includes("不支持的文件格式"), msg2.slice(0, 50));
      ok("books-full:拒收-零网络POST", net.countSince(/\/api\/books\/upload/, m2) === 0, "count=" + net.countSince(/\/api\/books\/upload/, m2));
      // ③ 服务端双判/白名单（raw）：声明 pdf 实文本 422；mobi 白名单外 400
      const r422 = await rawUpload(ctx, PREFIX + "双判" + SFX, "pdf", Buffer.from("plain text body " + SFX, "utf8"));
      ok("books-full:拒收-声明pdf实文本 422", r422.status === 422, "HTTP " + r422.status);
      const r400 = await rawUpload(ctx, PREFIX + "白名单" + SFX, "mobi", Buffer.from("text " + SFX, "utf8"));
      ok("books-full:拒收-mobi 白名单外 400", r400.status === 400, "HTTP " + r400.status);
    }
  },
  {
    name: "books-full:开阅读TXT回归284",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const title = "Alice's Adventures in Wonderland TXT";
      const b = await findBookByTitle(ctx, title);
      if (!b) { ok("books-full:txt-无Alice TXT书目跳过", true, "missing baseline"); return; }
      const m = net.mark(); /* D8 批申报：mark 前移至动作之前（lib.mjs net.wait 纪律）——原 mark 在 openBookRow 后，与 /content 响应毫秒级竞态（量测差 4–5ms，负载下 wait 必 miss） */
      const opened = await openBookRow(ctx, title, "txt");
      ok("books-full:txt-阅读行点击", opened, "row btn");
      if (!opened) return;
      const content = await net.wait(/\/api\/books\/[\w-]+\/content/, 15000, m);
      ok("books-full:txt-GET content 200", !!content && content.status === 200, content ? "HTTP " + content.status : "no response");
      await page.waitForFunction(() => { const pre = document.querySelector("#epubViewer pre"); return pre && pre.textContent.length > 200; }, { timeout: 10000 }).catch(() => {}); /* D8 批申报：响应到达≠渲染完成——reader 正文渲染异步，原代码靠 15s 超时掩盖此竞态；判据不变（超时后 preLen=0 仍红） */
      const st = await page.evaluate(() => ({ epubArea: !document.getElementById("epubArea").classList.contains("hide"), preLen: (() => { const pre = document.querySelector("#epubViewer pre"); return pre ? pre.textContent.length : 0; })(), msg: (document.getElementById("readerMsg") || {}).textContent || "" }));
      ok("books-full:txt-epubArea容器复用可见", st.epubArea, JSON.stringify(st).slice(0, 60));
      ok("books-full:txt-正文渲染非空(284回归判据)", st.preLen > 200, "preLen=" + st.preLen);
      ok("books-full:txt-无失败提示", !/失败/.test(st.msg), st.msg.slice(0, 50));
      const prog = await apiCall(page, "GET", "/api/books/" + encodeURIComponent(b.id) + "/progress");
      ok("books-full:txt-GET progress 200", prog.status === 200, "HTTP " + prog.status);
      await backToBooks(ctx);
    }
  },
  {
    name: "books-full:开阅读PDF与CBZ生成样本",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const cases = [
        { fmt: "pdf", title: PREFIX + "PDF" + SFX, file: writeSample("pdf-" + SFX + ".pdf", makePdfBytes("E2E PDF " + SFX)), check: async () => {
          /* 第293轮·双态兼容：直连 src=content?token= 或回落 src=blob:（严格双态断言见 books-full2.mjs）。 */
          const mounted = await page.waitForFunction(() => {
            const area = document.getElementById("pdfArea"); const fr = document.getElementById("pdfFrame"); const src = String((fr && fr.src) || "");
            return !!(area && !area.classList.contains("hide") && fr && (src.startsWith("blob:") || src.includes("/content?token=")));
          }, { timeout: 12000 }).then(() => true).catch(() => false);
          ok("books-full:pdf-pdfArea+pdfFrame挂载(双态)", mounted);
        } },
        { fmt: "cbz", title: PREFIX + "CBZ" + SFX, file: writeSample("cbz-" + SFX + ".cbz", makeCbzBytes()), check: async (m) => {
          const pages = await net.wait(/\/api\/books\/[\w-]+\/pages$/, 15000, m);
          ok("books-full:cbz-GET pages 200", !!pages && pages.status === 200, pages ? "HTTP " + pages.status : "no response");
          const ready = await page.waitForFunction(() => {
            const area = document.getElementById("cbzArea"); const info = document.getElementById("cbzPageInfo"); const img = document.getElementById("cbzImage");
            return !!(area && !area.classList.contains("hide") && info && info.textContent.includes("第 1 / 2 页") && img && String(img.src || "").startsWith("blob:"));
          }, { timeout: 15000 }).then(() => true).catch(() => false);
          ok("books-full:cbz-首页渲染(页码+img blob)", ready);
          if (!ready) return;
          const zipOk = await page.evaluate(async (id) => {
            const token = localStorage.getItem("hermitix_token") || localStorage.getItem("hermitix.token") || "";
            const resp = await fetch("/api/books/" + encodeURIComponent(id) + "/content", { headers: { Authorization: "Bearer " + token } });
            if (!resp.ok) return "content HTTP " + resp.status;
            if (!window.JSZip) return "no JSZip";
            const zip = await window.JSZip.loadAsync(await resp.blob());
            let n = 0; zip.forEach(rel => { if (/\.png$/i.test(rel)) n++; });
            return n >= 2 ? "ok(" + n + ")" : "png-entries=" + n;
          }, ctx.__cbzBookId);
          ok("books-full:cbz-fixture自检JSZip可解", typeof zipOk === "string" && zipOk.startsWith("ok"), String(zipOk));
          const m2 = net.mark();
          await clickBtn(ctx, "#cbzArea", "下一页");
          ok("books-full:cbz-翻页到第2页", await page.waitForFunction(() => { const info = document.getElementById("cbzPageInfo"); return info && info.textContent.includes("第 2 / 2 页"); }, { timeout: 8000 }).then(() => true).catch(() => false));
          const put = await waitMethod(net, /\/api\/books\/[\w-]+\/progress$/, "PUT", 10000, m2);
          ok("books-full:cbz-翻页PUT progress 2xx", !!put && put.status < 300, put ? "HTTP " + put.status : "no response");
        } }
      ];
      for (const cs of cases) {
        const resp = await uploadViaUI(ctx, cs.title, "E2E", cs.file);
        ok("books-full:" + cs.fmt + "-上传 2xx", !!resp && resp.status < 300, resp ? "HTTP " + resp.status : "no response");
        const b = await findBookByTitle(ctx, cs.title);
        ok("books-full:" + cs.fmt + "-服务端可查到", !!b, b ? "id=" + b.id : "not found");
        if (!b) continue;
        createdBooks.push({ id: b.id, title: cs.title });
        if (cs.fmt === "cbz") ctx.__cbzBookId = b.id;
        try {
          const m = net.mark();
          await openBookRow(ctx, cs.title, cs.fmt);
          const content = await net.wait(/\/api\/books\/[\w-]+\/content/, 15000, m);
          ok("books-full:" + cs.fmt + "-GET content 200", !!content && content.status === 200, content ? "HTTP " + content.status : "no response");
          await cs.check(m);
          const msg = await page.$eval("#readerMsg", el => el.textContent);
          ok("books-full:" + cs.fmt + "-无失败提示", !/失败/.test(msg), msg.slice(0, 50));
        } finally {
          await gotoBrowse(ctx);
          ok("books-full:" + cs.fmt + "-删书清理", await deleteBookApi(ctx, b.id));
        }
      }
    }
  },
  {
    name: "books-full:开阅读HTML与MD自产样本",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const cases = [
        { fmt: "html", title: PREFIX + "HTML" + SFX, file: sampleHtml(), check: async () => {
          const rendered = await page.waitForFunction(() => {
            const area = document.getElementById("htmlArea"); const fr = document.getElementById("htmlFrame");
            return !!(area && !area.classList.contains("hide") && fr && (fr.getAttribute("srcdoc") || String(fr.src || "").startsWith("blob:")));
          }, { timeout: 12000 }).then(() => true).catch(() => false);
          ok("books-full:html-渲染容器挂载(htmlArea+iframe blob)", rendered);
          if (!rendered) return;
          const bodyTxt = await page.waitForFunction((sfx) => { const fr = document.getElementById("htmlFrame"); try { const t = (fr.contentDocument && fr.contentDocument.body) ? fr.contentDocument.body.textContent : ""; return (t.includes("E2E HTML 标题") && t.includes(sfx)) ? t.slice(0, 50) : null; } catch (e) { return null; } }, { timeout: 8000, polling: 300 }, SFX).then(h => h.jsonValue()).catch(() => "");
          ok("books-full:html-正文含标记", !!bodyTxt, String(bodyTxt).slice(0, 50));
        } },
        { fmt: "md", title: PREFIX + "MD" + SFX, file: sampleMd(), check: async () => {
          const st = await page.waitForFunction(() => {
            const area = document.getElementById("epubArea"); const pre = document.querySelector("#epubViewer pre");
            return !!(area && !area.classList.contains("hide") && pre && pre.textContent.length > 20);
          }, { timeout: 12000 }).then(() => true).catch(() => false);
          ok("books-full:md-可见渲染(md复用文本通道)", st);
          const preTxt = await page.evaluate(() => { const pre = document.querySelector("#epubViewer pre"); return pre ? pre.textContent : ""; });
          ok("books-full:md-正文含标记", preTxt.includes("E2E-MD-" + SFX), preTxt.slice(0, 50));
        } }
      ];
      for (const cs of cases) {
        const resp = await uploadViaUI(ctx, cs.title, "E2E", cs.file);
        ok("books-full:" + cs.fmt + "-上传 2xx", !!resp && resp.status < 300, resp ? "HTTP " + resp.status : "no response");
        const b = await findBookByTitle(ctx, cs.title);
        ok("books-full:" + cs.fmt + "-服务端可查到", !!b, b ? "id=" + b.id : "not found");
        if (!b) continue;
        createdBooks.push({ id: b.id, title: cs.title });
        try {
          const m = net.mark();
          await openBookRow(ctx, cs.title, cs.fmt);
          const content = await net.wait(/\/api\/books\/[\w-]+\/content/, 15000, m);
          ok("books-full:" + cs.fmt + "-GET content 200", !!content && content.status === 200, content ? "HTTP " + content.status : "no response");
          await cs.check();
          const msg = await page.$eval("#readerMsg", el => el.textContent);
          ok("books-full:" + cs.fmt + "-无失败提示", !/失败/.test(msg), msg.slice(0, 50));
        } finally {
          await gotoBrowse(ctx);
          ok("books-full:" + cs.fmt + "-删书清理", await deleteBookApi(ctx, b.id));
        }
      }
    }
  },
  {
    name: "books-full:书签笔记抽屉全流程与进度同步",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const bmLabel = "E2E书签" + SFX;
      const ntText = "E2E笔记-抽屉" + SFX;
      const ntText2 = "E2E笔记-改" + SFX;
      const DR = "#readerMarksDrawer .cat-manage-tree";
      const mOpen = net.mark();
      const target = await openFirstEpub(ctx);
      if (!target) { ok("books-full:抽屉-无epub书目跳过", true, "no epub"); return; }
      // 进度同步判据①：relocated → PUT progress；GET 回查 percent 落库 + readerMsg 文案
      const put0 = await waitMethod(net, /\/api\/books\/[\w-]+\/progress$/, "PUT", 25000, mOpen);
      ok("books-full:进度-relocated PUT progress 2xx", !!put0 && put0.status < 300, put0 ? "HTTP " + put0.status : "no PUT(relocated未到)");
      await ctx.sleep(1200);
      const prog = await apiCall(page, "GET", "/api/books/" + encodeURIComponent(target.id) + "/progress");
      const pd = (prog.data && prog.data.data) || prog.data || {};
      ok("books-full:进度-GET progress 200", prog.status === 200, "HTTP " + prog.status);
      ok("books-full:进度-percent已落库", typeof pd.percent === "number" && pd.percent >= 0, "percent=" + JSON.stringify(pd.percent));
      ok("books-full:进度-进度文案在位", /进度/.test(await page.$eval("#readerMsg", el => el.textContent)), (await page.$eval("#readerMsg", el => el.textContent)).slice(0, 40));
      // 抽屉打开
      await clickBtn(ctx, "#view-reader .page-actions", "书签/笔记");
      const drawerOpen = await page.waitForFunction(() => { const dr = document.getElementById("readerMarksDrawer"); return dr && dr.style.display === "block"; }, { timeout: 6000 }).then(() => true).catch(() => false);
      ok("books-full:抽屉-抽屉打开", drawerOpen);
      if (!drawerOpen) return;
      // ＋书签 → Dialog.prompt → POST bookmarks 201 → 行渲染 → 跳转无失败
      const mBm = net.mark();
      await clickBtn(ctx, "#readerMarksDrawer", "＋书签");
      await fillPrompt(ctx, bmLabel);
      const bmResp = await net.wait(/\/api\/books\/[\w-]+\/bookmarks$/, 10000, mBm);
      ok("books-full:抽屉-POST bookmarks 201", !!bmResp && (bmResp.status === 200 || bmResp.status === 201), bmResp ? "HTTP " + bmResp.status : "no response");
      ok("books-full:抽屉-书签行渲染", await waitText(ctx, "#readerMarksDrawer", bmLabel, 8000));
      await page.evaluate(() => { const lists = document.querySelectorAll("#readerMarksDrawer .cat-manage-tree"); const btn = lists[0] && Array.from(lists[0].querySelectorAll("button"))[0]; if (btn) btn.click(); });
      await ctx.sleep(800);
      ok("books-full:抽屉-书签跳转无失败提示", !(await page.evaluate(() => document.body.textContent.includes("无法跳转"))));
      // ＋笔记（锚定当前位置）→ POST notes 201 → 编辑 PUT（预填实证）
      const mNt = net.mark();
      await clickBtn(ctx, "#readerMarksDrawer", "＋笔记");
      await page.waitForSelector("#modal:not(.hide) #modalBody textarea", { timeout: 6000 });
      ok("books-full:抽屉-笔记模态打开", (await page.$eval("#modalTitle", el => el.textContent)).includes("添加笔记"));
      await page.evaluate((t) => { document.querySelector("#modalBody textarea").value = t; }, ntText);
      await clickBtn(ctx, "#modalBody .form-row", "保存");
      const ntResp = await net.wait(/\/api\/books\/[\w-]+\/notes$/, 10000, mNt);
      ok("books-full:抽屉-POST notes 201", !!ntResp && (ntResp.status === 200 || ntResp.status === 201), ntResp ? "HTTP " + ntResp.status : "no response");
      const mNt2 = net.mark();
      await clickBtn(ctx, DR, "编辑", { idx: 1, row: ".cm-row" });
      await page.waitForSelector("#modal:not(.hide) #modalBody textarea", { timeout: 6000 });
      const pre = await page.$eval("#modalBody textarea", el => el.value);
      ok("books-full:抽屉-编辑模态预填原文", pre.includes(ntText), pre.slice(0, 30));
      await page.evaluate((t) => { document.querySelector("#modalBody textarea").value = t; }, ntText2);
      await clickBtn(ctx, "#modalBody .form-row", "保存");
      const ntResp2 = await waitMethod(net, /\/api\/books\/[\w-]+\/notes\/[\w-]+$/, "PUT", 10000, mNt2);
      ok("books-full:抽屉-PUT note 2xx", !!ntResp2 && ntResp2.status < 300, ntResp2 ? "HTTP " + ntResp2.status : "no response");
      // 删书签/笔记（行内删除 → Dialog.confirm → DELETE 204 → 服务端无残留）
      for (const [kind, idx, seg] of [["书签", 0, "bookmarks"], ["笔记", 1, "notes"]]) {
        const mDel = net.mark();
        await clickBtn(ctx, DR, "删除", { idx, row: ".cm-row" });
        await confirmDialog(ctx.page);
        const del = await waitMethod(net, new RegExp("/api/books/[\\w-]+/" + seg + "/[\\w-]+$"), "DELETE", 10000, mDel);
        ok("books-full:抽屉-DELETE " + kind + " 2xx", !!del && del.status < 300, del ? "HTTP " + del.status : "no response");
      }
      await ctx.sleep(500);
      const bms = unwrapList(await apiCall(page, "GET", "/api/books/" + encodeURIComponent(target.id) + "/bookmarks"));
      const nts = unwrapList(await apiCall(page, "GET", "/api/books/" + encodeURIComponent(target.id) + "/notes"));
      ok("books-full:抽屉-服务端无残留", !(bms || []).some(x => (x.label || "").includes(bmLabel)) && !(nts || []).some(x => (x.text || "").includes("E2E笔记-")), "bm=" + (bms || []).length + " nt=" + (nts || []).length);
      await clickBtn(ctx, "#readerMarksDrawer", "关闭");
      await backToBooks(ctx);
    }
  },
  {
    name: "books-full:想读清单面板与平铺切换",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const main = ctx.mainBook;
      if (!main) { ok("books-full:想读-无主样本跳过", true, "no main book"); return; }
      const title = main.title;
      await gotoBrowse(ctx);
      ok("books-full:想读-主样本行在位", await rowHasText(ctx, title));
      const mW = net.mark();
      await page.evaluate((t) => {
        const row = Array.from(document.querySelectorAll("#shelfTable tbody tr")).find(tr => (tr.querySelector("td") || {}).textContent.includes(t));
        const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.trim() === "想读");
        if (btn) btn.click();
      }, title);
      const w = await net.wait(/\/api\/books\/wants$/, 10000, mW);
      ok("books-full:想读-POST wants 201", !!w && (w.status === 200 || w.status === 201), w ? "HTTP " + w.status : "no response");
      await page.waitForFunction((t) => { const row = Array.from(document.querySelectorAll("#shelfTable tbody tr")).find(tr => (tr.querySelector("td") || {}).textContent.includes(t)); const badge = row && row.querySelector(".badge"); return badge && badge.textContent.includes("想读"); }, { timeout: 8000 }, title).catch(() => {});
      await page.click("#booksWantsSubBtn");
      ok("books-full:想读-面板打开", await page.waitForFunction(() => { const p = document.getElementById("booksWants"); return p && !p.classList.contains("hide"); }, { timeout: 6000 }).then(() => true).catch(() => false));
      ok("books-full:想读-清单行渲染", await page.waitForFunction((t) => {
        const list = document.getElementById("booksWantsList");
        return list && Array.from(list.querySelectorAll(".cm-row")).some(r => (r.textContent || "").includes(t));
      }, { timeout: 10000 }, title).then(() => true).catch(() => false));
      // 平铺切换（data-listflat=wants；默认平铺=卡片化现状）
      const flatOn = await page.evaluate(() => {
        const btn = document.querySelector('.layout-toggle[data-listflat="wants"] button[data-flatmode="flat"]');
        if (btn) btn.click();
        const list = document.getElementById("booksWantsList");
        return list ? list.classList.contains("flat") : false;
      });
      ok("books-full:想读-平铺态切换", flatOn === true, "flat=" + flatOn);
      await page.evaluate(() => { const btn = document.querySelector('.layout-toggle[data-listflat="wants"] button[data-flatmode="list"]'); if (btn) btn.click(); });
      ok("books-full:想读-列表态切回", await page.evaluate(() => { const list = document.getElementById("booksWantsList"); return list ? !list.classList.contains("flat") : false; }));
      // 开始阅读 → reading → 行移出想读清单（状态闭集）
      const mSt = net.mark();
      await clickRowBtn(ctx, "#booksWantsList .cm-row", title, "开始阅读");
      const st = await net.wait(/\/api\/books\/[\w-]+\/status$/, 10000, mSt);
      ok("books-full:想读-开始阅读 PUT status 2xx", !!st && st.status < 300, st ? "HTTP " + st.status : "no response");
      ok("books-full:想读-reading后移出行", await page.waitForFunction((t) => {
        const list = document.getElementById("booksWantsList");
        return list && !Array.from(list.querySelectorAll(".cm-row")).some(r => (r.textContent || "").includes(t));
      }, { timeout: 10000 }, title).then(() => true).catch(() => false));
      // 返回浏览 → chip 在读
      await clickBtn(ctx, "#booksWants .page-actions", "返回浏览");
      await nav(page, "#books", "#shelfTable tbody tr"); // 重渲染取服务端最新态（hideWantsView 不重渲染书架）
      const chip = await shelfChip(ctx, title);
      ok("books-full:想读-浏览侧chip在读", chip.includes("在读"), "chip=" + chip.slice(0, 30));
      // 复原：want → 移出想读（null）
      const rs1 = await apiCall(page, "PUT", "/api/books/" + encodeURIComponent(main.id) + "/status", { status: "want" });
      ok("books-full:想读-复原PUT want 2xx", rs1.status < 300, "HTTP " + rs1.status);
      const rw = await apiCall(page, "DELETE", "/api/books/wants/" + encodeURIComponent(main.id));
      ok("books-full:想读-复原移出想读 2xx", rw.status < 300 || rw.status === 204, "HTTP " + rw.status);
      await nav(page, "#books", "#shelfTable tbody tr");
      const end = await findBookByTitle(ctx, title);
      ok("books-full:想读-服务端复原null态", !!end && end.readStatus == null, "readStatus=" + JSON.stringify(end && end.readStatus));
    }
  },
  {
    name: "books-full:分类挂接过滤重命名",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const main = ctx.mainBook;
      if (!main) { ok("books-full:分类-无主样本跳过", true, "no main book"); return; }
      const catName = "E2E分类" + SFX;
      const newCatName = "E2E分类改" + SFX;
      const mk = await apiCall(page, "POST", "/api/books/categories/tree", { name: catName, parentId: null });
      const cat = (mk.data && mk.data.data) || mk.data || {};
      ok("books-full:分类-建分类 2xx", mk.status < 300 && !!cat.id, "HTTP " + mk.status + " id=" + cat.id);
      if (!cat.id) return;
      try {
        await gotoBrowse(ctx);
        await openMoreMenu(ctx, main.title);
        const mLink = net.mark();
        await clickMenuItem(ctx, "挂分类：" + catName);
        const link = await net.wait(new RegExp("/api/books/[\\w-]+/categories/[\\w-]+$"), 10000, mLink);
        const linked = !!link && link.status < 300;
        ok("books-full:分类-挂接 POST 2xx", linked, link ? "HTTP " + link.status : "no response");
        // 浏览侧过滤树点击 → category_id 筛选（仅主样本）
        await nav(page, "#books", "#shelfTable tbody tr");
        const nodeOk = await page.waitForFunction((cid) => !!document.querySelector('#bookCatTreeBody .cat-node[data-id="' + cid + '"]'), { timeout: 10000 }, cat.id).then(() => true).catch(() => false);
        ok("books-full:分类-过滤树节点在位", nodeOk);
        if (nodeOk) {
          const mF = net.mark();
          await page.evaluate((cid) => { const b = document.querySelector('#bookCatTreeBody .cat-node[data-id="' + cid + '"]'); if (b) b.click(); }, cat.id);
          const f = await waitMethod(net, /\/api\/books\?.*category_id=/, "GET", 10000, mF);
          ok("books-full:分类-筛选 GET category_id 200", !!f && f.status === 200, f ? "HTTP " + f.status : "no request");
          const rowsTxt = await page.waitForFunction((t) => { const rows = Array.from(document.querySelectorAll("#shelfTable tbody tr")); return (rows.length > 0 && rows.every(tr => (tr.querySelector("td") || {}).textContent.includes(t))) ? rows.length : null; }, { timeout: 10000, polling: 300 }, main.title).then(h => h.jsonValue()).catch(() => -1);
          ok("books-full:分类-筛选后仅主样本行", rowsTxt > 0, "rows=" + rowsTxt);
          await page.evaluate(() => { const b = document.querySelector("#bookCatTree .cat-root"); if (b) b.click(); });
          await ctx.sleep(800);
        }
        // 摘除（UI 无摘除入口=死路由面，清理走 API；后端端点在役验证）
        if (linked) {
          const ul = await apiCall(page, "DELETE", "/api/books/" + encodeURIComponent(main.id) + "/categories/" + encodeURIComponent(cat.id));
          ok("books-full:分类-摘除 DELETE 2xx", ul.status < 300, "HTTP " + ul.status);
          const links = unwrapList(await apiCall(page, "GET", "/api/books/" + encodeURIComponent(main.id) + "/categories"));
          ok("books-full:分类-摘除后无链接残留", !(links || []).some(x => String(x.categoryId) === String(cat.id)), "links=" + JSON.stringify(links).slice(0, 80));
        }
        // 重命名（管理页行内 重命名 → Dialog.prompt → PUT）
        await gotoManage(ctx);
        await page.waitForFunction((n) => Array.from(document.querySelectorAll("#bookCatTable tbody tr")).some(r => r.textContent.includes(n)), { timeout: 10000 }, catName).catch(() => {});
        const mRen = net.mark();
        await clickRowBtn(ctx, "#bookCatTable tbody tr", catName, "重命名");
        await fillPrompt(ctx, newCatName);
        const ren = await waitMethod(net, /\/api\/books\/categories\/tree\/[\w-]+$/, "PUT", 10000, mRen);
        ok("books-full:分类-重命名 PUT 2xx", !!ren && ren.status < 300, ren ? "HTTP " + ren.status : "no response");
        ok("books-full:分类-重命名表格更新", await page.waitForFunction((n) => Array.from(document.querySelectorAll("#bookCatTable tbody tr")).some(r => r.textContent.includes(n)), { timeout: 10000 }, newCatName).then(() => true).catch(() => false));
      } finally {
        await gotoManage(ctx);
        const rowExists = await page.waitForFunction((n) => Array.from(document.querySelectorAll("#bookCatTable tbody tr")).some(r => r.textContent.includes(n)), { timeout: 8000 }, newCatName).then(() => true).catch(() => false);
        const mDel = net.mark();
        if (rowExists) {
          await clickRowBtn(ctx, "#bookCatTable tbody tr", newCatName, "删除");
          await confirmDialog(ctx.page);
        }
        const del = await waitMethod(net, /\/api\/books\/categories\/tree\/[\w-]+$/, "DELETE", 10000, mDel);
        ok("books-full:分类-删 DELETE 2xx", !!del && del.status < 300, del ? "HTTP " + del.status : "no response");
        const treeEnd = flatTree((await envData(ctx, "/api/books/categories/tree")) || []);
        ok("books-full:分类-服务端无残留", !treeEnd.some(c => c.id === cat.id), "remain=" + treeEnd.length);
      }
    }
  },
  {
    name: "books-full:书架内检索",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const main = ctx.mainBook;
      if (!main) { ok("books-full:检索-无主样本跳过", true, "no main book"); return; }
      await gotoBrowse(ctx);
      await page.waitForSelector("#shelfTable tbody tr", { timeout: 10000 });
      const m = net.mark();
      await clearAndType(page, "#bookQuery", SFX);
      await page.click("#booksBrowse [data-act='shelf-load']");
      const q = await waitMethod(net, /\/api\/books\?.*q=/, "GET", 10000, m);
      ok("books-full:检索-GET q= 200", !!q && q.status === 200, q ? "HTTP " + q.status : "no request");
      ok("books-full:检索-仅命中主样本行", await page.waitForFunction((t) => {
        const rows = Array.from(document.querySelectorAll("#shelfTable tbody tr"));
        return rows.length === 1 && (rows[0].querySelector("td") || {}).textContent.includes(t);
      }, { timeout: 10000 }, main.title).then(() => true).catch(() => false));
      await clearAndType(page, "#bookQuery", "");
      await page.click("#booksBrowse [data-act='shelf-load']");
      ok("books-full:检索-清空后恢复多行", await page.waitForFunction(() => document.querySelectorAll("#shelfTable tbody tr").length > 1, { timeout: 10000 }).then(() => true).catch(() => false));
    }
  },
  {
    name: "books-full:属性维度打标过滤",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const main = ctx.mainBook;
      if (!main) { ok("books-full:维度-无主样本跳过", true, "no main book"); return; }
      const dimName = "E2E维度" + SFX;
      const nodeName = "E2E值" + SFX;
      let tagged = false;
      let node = null; // 提升声明：finally 清理段引用（块级 const 在 finally 不可见——首跑 THREW 实证）
      await gotoManage(ctx);
      const mD = net.mark();
      await clearAndType(page, "#bookDimName", dimName);
      await page.click("#booksManage [data-act='book-dim-create']");
      const dimResp = await waitMethod(net, /\/api\/tax\/book\/dimensions$/, "POST", 10000, mD);
      ok("books-full:维度-建维度 POST 2xx", !!dimResp && dimResp.status < 300, dimResp ? "HTTP " + dimResp.status : "no response");
      const dims = unwrapList((await apiCall(page, "GET", "/api/tax/book/dimensions")).data);
      const dim = (dims || []).find(d => d && d.name === dimName);
      ok("books-full:维度-服务端可查到", !!dim, dim ? "id=" + dim.id : "not found");
      if (!dim) return;
      try {
        await page.waitForFunction((n) => Array.from(document.querySelectorAll("#bookFacetManage .cm-row")).some(r => r.textContent.includes(n)), { timeout: 10000 }, dimName).catch(() => {});
        const mN = net.mark();
        await clickRowBtn(ctx, "#bookFacetManage .cm-row", dimName, "＋值");
        await fillPrompt(ctx, nodeName);
        const nodeResp = await waitMethod(net, /\/api\/tax\/book\/dimensions\/[\w-]+\/nodes$/, "POST", 10000, mN);
        ok("books-full:维度-建值 POST 2xx", !!nodeResp && nodeResp.status < 300, nodeResp ? "HTTP " + nodeResp.status : "no response");
        const nodes = unwrapList((await apiCall(page, "GET", "/api/tax/book/dimensions/" + encodeURIComponent(dim.id) + "/nodes")).data);
        node = (nodes || []).find(x => x && x.name === nodeName);
        ok("books-full:维度-值可查到", !!node, node ? "id=" + node.id : "not found");
        if (!node) return;
        // 打标：浏览页行「更多」→ 属性 → 勾选 → 保存 → POST items/nodes
        await gotoBrowse(ctx);
        await page.waitForSelector("#shelfTable tbody tr", { timeout: 10000 });
        await openMoreMenu(ctx, main.title);
        await clickMenuItem(ctx, "属性");
        const cbOk = await page.waitForSelector("#modal:not(.hide) #modalBody input[type=checkbox]", { timeout: 8000 }).then(() => true).catch(() => false);
        ok("books-full:维度-打标面板复选框在位", cbOk);
        if (!cbOk) return;
        const mTag = net.mark();
        await page.evaluate((nid) => { const cb = Array.from(document.querySelectorAll("#modalBody input[type=checkbox]")).find(x => x.value === nid); if (cb) cb.checked = true; }, node.id);
        await clickBtn(ctx, "#modalBody", "保存");
        const tag = await net.wait(new RegExp("/api/tax/book/items/[\\w-]+/nodes$"), 10000, mTag);
        tagged = !!tag && tag.status < 300;
        ok("books-full:维度-打标 POST 2xx", tagged, tag ? "HTTP " + tag.status + " " + tag.method : "no response");
        // 过滤实证：#bookFacetSel 选值 → node= 请求（page.select 仅 change；再对照合成 click 区分接线缺陷与事件模型）
        const optOk = await page.waitForFunction((nid) => { const sel = document.getElementById("bookFacetSel"); return sel && Array.from(sel.options).some(o => o.value === nid); }, { timeout: 10000 }, node.id).then(() => true).catch(() => false);
        ok("books-full:维度-筛选下拉含新值", optOk);
        if (optOk) {
          const mF1 = net.mark();
          await page.select("#bookFacetSel", String(node.id));
          await ctx.sleep(1200);
          let f = await waitMethod(net, /\/api\/books\?.*node=/, "GET", 2000, mF1);
          let viaClick = false;
          if (!f) { await page.evaluate(() => { const sel = document.getElementById("bookFacetSel"); if (sel) sel.click(); }); f = await waitMethod(net, /\/api\/books\?.*node=/, "GET", 5000, mF1); viaClick = !!f; }
          ok("books-full:维度-筛选触发 node= 请求", !!f && f.status === 200, f ? "HTTP " + f.status + (viaClick ? " (仅click触发,change委托缺dispatch)" : " (change即触发)") : "无请求: 下拉变更未触发重载");
          if (f) {
            const rowsTxt = await page.evaluate(() => Array.from(document.querySelectorAll("#shelfTable tbody tr")).map(tr => (tr.querySelector("td") || {}).textContent));
            ok("books-full:维度-筛选后仅主样本行", rowsTxt.length > 0 && rowsTxt.every(x => x.includes(main.title)), "rows=" + rowsTxt.length);
          }
          await page.select("#bookFacetSel", "");
          await ctx.sleep(600);
        }
      } finally {
        const nid = node ? node.id : "";
        if (tagged) {
          const ut = await apiCall(page, "DELETE", "/api/tax/book/items/" + encodeURIComponent(main.id) + "/nodes/" + encodeURIComponent(nid));
          ok("books-full:维度-摘标 DELETE 2xx", ut.status < 300 || ut.status === 204, "HTTP " + ut.status);
        }
        const dn = await apiCall(page, "DELETE", "/api/tax/book/dimensions/" + encodeURIComponent(dim.id) + "/nodes/" + encodeURIComponent(nid));
        ok("books-full:维度-删值 DELETE 2xx", dn.status < 300 || dn.status === 204, "HTTP " + dn.status);
        const dd = await apiCall(page, "DELETE", "/api/tax/book/dimensions/" + encodeURIComponent(dim.id));
        ok("books-full:维度-删维度 DELETE 2xx", dd.status < 300 || dd.status === 204, "HTTP " + dd.status);
        const dims2 = unwrapList((await apiCall(page, "GET", "/api/tax/book/dimensions")).data);
        ok("books-full:维度-服务端无残留", !(dims2 || []).some(d => d.id === dim.id), "remain=" + (dims2 || []).length);
      }
    }
  },
  {
    name: "books-full:元数据录入清除与OPF提取",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const main = ctx.mainBook;
      if (!main) { ok("books-full:元数据-无主样本跳过", true, "no main book"); return; }
      const pub = "E2E出版社" + SFX;
      const sum = "E2E简介" + SFX;
      const saveMeta = () => clickBtn(ctx, "#modalBody .form-row", "保存");
      const closeMeta = () => clickBtn(ctx, "#modalBody .form-row", "取消");
      await gotoBrowse(ctx);
      await page.waitForSelector("#shelfTable tbody tr", { timeout: 10000 });
      // 非法 ISBN 拒存
      await openMoreMenu(ctx, main.title);
      await clickMenuItem(ctx, "元数据");
      await page.waitForSelector("#modal:not(.hide) #modalBody input[type=text]", { timeout: 6000 });
      const mBad = net.mark();
      await page.evaluate(() => { document.querySelectorAll("#modalBody input[type=text]")[0].value = "abc"; });
      await saveMeta();
      await ctx.sleep(500);
      const errMsg = await page.$eval("#modalBody .msg", el => el.textContent).catch(() => "");
      ok("books-full:元数据-非法ISBN拒存提示", errMsg.includes("ISBN 非法"), errMsg.slice(0, 40));
      ok("books-full:元数据-非法时零PUT", net.countSince(/\/api\/books\/[\w-]+\/metadata$/, mBad) === 0, "count=" + net.countSince(/\/api\/books\/[\w-]+\/metadata$/, mBad));
      // 合法四字段 → PUT → 服务端落库
      const mPut = net.mark();
      await page.evaluate((v) => { const ins = document.querySelectorAll("#modalBody input[type=text]"); ins[0].value = "9781111167897"; ins[1].value = v.pub; ins[2].value = "2020"; document.querySelector("#modalBody textarea").value = v.sum; }, { pub, sum });
      await saveMeta();
      const put = await net.wait(/\/api\/books\/[\w-]+\/metadata$/, 10000, mPut);
      ok("books-full:元数据-PUT metadata 2xx", !!put && put.status < 300, put ? "HTTP " + put.status : "no response");
      const b1 = await bookById(ctx, main.id);
      ok("books-full:元数据-服务端落库", !!b1 && b1.isbn === "9781111167897" && b1.publisher === pub && String(b1.publishedYear) === "2020" && (b1.summary || "").includes(SFX), JSON.stringify({ isbn: b1 && b1.isbn, pub: b1 && b1.publisher, yr: b1 && b1.publishedYear }).slice(0, 80));
      // 重开预填 → 全清 → null
      await openMoreMenu(ctx, main.title);
      await clickMenuItem(ctx, "元数据");
      await page.waitForSelector("#modal:not(.hide) #modalBody input[type=text]", { timeout: 6000 });
      const prefill = await page.evaluate(() => Array.from(document.querySelectorAll("#modalBody input[type=text]")).map(i => i.value));
      ok("books-full:元数据-重开预填", prefill[0] === "9781111167897" && prefill[1] === pub && prefill[2] === "2020", JSON.stringify(prefill));
      const mClr = net.mark();
      await page.evaluate(() => { document.querySelectorAll("#modalBody input[type=text]").forEach(i => { i.value = ""; }); const ta = document.querySelector("#modalBody textarea"); if (ta) ta.value = ""; });
      await saveMeta();
      const clr = await net.wait(/\/api\/books\/[\w-]+\/metadata$/, 10000, mClr);
      ok("books-full:元数据-清除 PUT 2xx", !!clr && clr.status < 300, clr ? "HTTP " + clr.status : "no response");
      const b2 = await bookById(ctx, main.id);
      ok("books-full:元数据-清除后null态", !!b2 && !b2.isbn && !b2.publisher && b2.publishedYear == null && !b2.summary, JSON.stringify({ isbn: b2 && b2.isbn, pub: b2 && b2.publisher }).slice(0, 60));
      // OPF 提取（epub 限定；Sherlock 无同名 TXT 行不歧义）
      const sher = unwrapList(await apiCall(page, "GET", "/api/books?limit=50")).find(b => String(b.title || "").startsWith("The Adventures of Sherlock"));
      if (sher) {
        await openMoreMenu(ctx, sher.title);
        await clickMenuItem(ctx, "元数据");
        await page.waitForSelector("#modal:not(.hide) #modalBody input[type=text]", { timeout: 6000 });
        const mEx = net.mark();
        await clickBtn(ctx, "#modalBody .form-row", "从 OPF 提取");
        const ex = await net.wait(/\/api\/books\/[\w-]+\/metadata\/extract$/, 10000, mEx);
        ok("books-full:元数据-OPF提取 GET 2xx", !!ex && ex.status < 300, ex ? "HTTP " + ex.status : "no response");
      } else ok("books-full:元数据-无sherlock跳过OPF提取", true, "skip");
      await closeMeta();
    }
  },
  {
    name: "books-full:删除书籍与级联",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const main = ctx.mainBook;
      if (!main) { ok("books-full:删除-无主样本跳过", true, "no main book"); return; }
      const title = main.title; const id = main.id;
      // 预置级联面：分类链接 + 书签 + 笔记 + 进度（API 造数，删后验证级联清理）
      const catName = "E2E删前分类" + SFX;
      const mk = await apiCall(page, "POST", "/api/books/categories/tree", { name: catName, parentId: null });
      const cat = (mk.data && mk.data.data) || mk.data || {};
      ok("books-full:删除-预置分类 2xx", mk.status < 300 && !!cat.id, "HTTP " + mk.status);
      if (cat.id) {
        const preset = [["POST", "/api/books/" + id + "/categories/" + cat.id, null, "挂分类"], ["POST", "/api/books/" + id + "/bookmarks", { position: "e2e-probe-pos", label: "E2E书签-删前" }, "书签"], ["POST", "/api/books/" + id + "/notes", { position: "e2e-probe-pos", text: "E2E笔记-删前" + SFX }, "笔记"], ["PUT", "/api/books/" + id + "/progress", { position: "e2e-prog", percent: 5 }, "进度"]];
        for (const [m, p, body, label] of preset) { const r = await apiCall(page, m, p, body); ok("books-full:删除-预置" + label + " 2xx", r.status < 300, "HTTP " + r.status); }
      }
      const totalBefore = (((await apiCall(page, "GET", "/api/books/stats")).data || {}).data || {}).totalBooks;
      // UI 删除：行「更多」→ 删除（danger）→ Dialog.confirm → DELETE 204
      await gotoBrowse(ctx);
      await rowHasText(ctx, title);
      await openMoreMenu(ctx, title);
      const mDel = net.mark();
      await clickMenuItem(ctx, "删除");
      await confirmDialog(ctx.page);
      const del = await waitMethod(net, new RegExp("/api/books/[\\w-]+$"), "DELETE", 10000, mDel);
      ok("books-full:删除-DELETE book 204", !!del && del.status < 300, del ? "HTTP " + del.status : "no response");
      ok("books-full:删除-行消失", await page.waitForFunction((t) => !Array.from(document.querySelectorAll("#shelfTable tbody tr")).some(tr => (tr.querySelector("td") || {}).textContent.includes(t)), { timeout: 10000 }, title).then(() => true).catch(() => false));
      // 服务端验证：书 404 / 链接级联 / 计数 -1 / 分类本体保留
      const gb = await apiCall(page, "GET", "/api/books/" + encodeURIComponent(id));
      ok("books-full:删除-GET book 404", gb.status === 404, "HTTP " + gb.status);
      const gc = await apiCall(page, "GET", "/api/books/" + encodeURIComponent(id) + "/categories");
      ok("books-full:删除-链接级联(404/空)", gc.status === 404 || unwrapList(gc).length === 0, "HTTP " + gc.status);
      const totalAfter = (((await apiCall(page, "GET", "/api/books/stats")).data || {}).data || {}).totalBooks;
      ok("books-full:删除-stats计数-1", typeof totalBefore === "number" && totalAfter === totalBefore - 1, "before=" + totalBefore + " after=" + totalAfter);
      ok("books-full:删除-分类本体保留", flatTree((await envData(ctx, "/api/books/categories/tree")) || []).some(c => c.id === cat.id), "cat kept");
      if (cat.id) await apiCall(page, "DELETE", "/api/books/categories/tree/" + encodeURIComponent(cat.id));
      ctx.mainBook = null;
    }
  },
  {
    name: "books-full:列表平铺切换",
    async fn(ctx) {
      const { page, ok } = ctx;
      const layout = () => page.evaluate(() => ({ wrapShown: !document.getElementById("shelfTableWrap").classList.contains("hide"), gridShown: !document.getElementById("bookTileGrid").classList.contains("hide"), tiles: document.querySelectorAll("#bookTileGrid .hx-tile").length }));
      await gotoBrowse(ctx);
      await page.waitForSelector("#shelfTable tbody tr", { timeout: 10000 });
      let st = await layout();
      ok("books-full:平铺-初始列表态", st.wrapShown && !st.gridShown, JSON.stringify(st));
      await page.click('.hx-view-toggle[data-domain="books"] button[data-viewmode="flat"]');
      ok("books-full:平铺-切平铺(网格+卡片)", await page.waitForFunction(() => { const wrap = document.getElementById("shelfTableWrap"); const grid = document.getElementById("bookTileGrid"); return (wrap.classList.contains("hide") && !grid.classList.contains("hide") && grid.querySelectorAll(".hx-tile").length > 0) ? true : null; }, { timeout: 10000, polling: 300 }).then(() => true).catch(() => false));
      const tileInfo = await page.evaluate(() => { const tile = document.querySelector("#bookTileGrid .hx-tile"); if (!tile) return null; const title = tile.querySelector(".hx-tile-title"); return { title: title ? title.textContent : "", ops: Array.from(tile.querySelectorAll(".hx-tile-ops button")).map(b => b.textContent.trim()) }; });
      ok("books-full:平铺-卡片标题与操作行", !!tileInfo && tileInfo.title.length > 0 && tileInfo.ops.some(o => o.includes("阅读")), JSON.stringify(tileInfo || {}).slice(0, 80));
      await clickBtn(ctx, "#bookTileGrid .hx-tile", "阅读");
      const readerOpen = await page.waitForFunction(() => !document.getElementById("view-reader").classList.contains("hide"), { timeout: 8000 }).then(() => true).catch(() => false);
      ok("books-full:平铺-卡片阅读入口进阅读器", readerOpen);
      if (readerOpen) await backToBooks(ctx);
      await page.click('.hx-view-toggle[data-domain="books"] button[data-viewmode="list"]');
      st = await layout();
      ok("books-full:平铺-切回列表态", st.wrapShown && !st.gridShown, JSON.stringify(st));
      ok("books-full:平铺-持久化回落list", (await page.evaluate(() => localStorage.getItem("hermitix_view_books"))) === "list");
    }
  },
  {
    name: "books-full:残留安全网",
    async fn(ctx) {
      const { page, ok } = ctx;
      const shelf = unwrapList(await apiCall(page, "GET", "/api/books?limit=500"));
      const leftover = (shelf || []).filter(b => b && (String(b.title || "").includes(SFX) || String(b.title || "").startsWith(PREFIX)));
      for (const b of leftover) await deleteBookApi(ctx, b.id);
      const shelf2 = unwrapList(await apiCall(page, "GET", "/api/books?limit=500"));
      ok("books-full:安全网-书籍零残留", !(shelf2 || []).some(b => String(b.title || "").includes(SFX)), "cleaned=" + leftover.length);
      const delCats = async () => { const cs = flatTree((await envData(ctx, "/api/books/categories/tree")) || []).filter(c => String(c.name || "").includes(SFX)); for (const c of cs) await apiCall(page, "DELETE", "/api/books/categories/tree/" + encodeURIComponent(c.id)); return cs.length; };
      const nCats = await delCats();
      ok("books-full:安全网-分类零残留", !flatTree((await envData(ctx, "/api/books/categories/tree")) || []).some(c => String(c.name || "").includes(SFX)), "cleaned=" + nCats);
      const dims = unwrapList((await apiCall(page, "GET", "/api/tax/book/dimensions")).data);
      const leftoverDims = (dims || []).filter(d => String(d.name || "").includes(SFX));
      for (const d of leftoverDims) await apiCall(page, "DELETE", "/api/tax/book/dimensions/" + encodeURIComponent(d.id));
      const dims2 = unwrapList((await apiCall(page, "GET", "/api/tax/book/dimensions")).data);
      ok("books-full:安全网-维度零残留", !(dims2 || []).some(d => String(d.name || "").includes(SFX)), "cleaned=" + leftoverDims.length);
    }
  }
];
/* ===== 独立运行模式（run.js SPEC_FILES 冻结，本批不改 run——全量控制需主会话增补 books-full 条目，回报披露） =====
 * 用法：node specs/books-full.mjs；E2E_VIEW_READER_OVERRIDE=<path> 拦截 /console/js/view-reader.js 回本地文件（不部署前提下的源级修复预验）。 */
if (process.argv[1] && process.argv[1].replace(/\\/g, "/").endsWith("books-full.mjs")) {
  const { launch, newPage, forceLogin, makeCtx } = await import("../lib.mjs");
  const overrideFile = process.env.E2E_VIEW_READER_OVERRIDE || "";
  const browser = await launch();
  const page = await newPage(browser);
  if (overrideFile) {
    await page.setRequestInterception(true);
    const fixed = fs.readFileSync(overrideFile, "utf8");
    page.on("request", (req) => {
      if (req.url().includes("/console/js/view-reader.js")) req.respond({ status: 200, contentType: "application/javascript; charset=utf-8", body: fixed }).catch(() => {});
      else req.continue().catch(() => {});
    });
    console.log("FIX-VERIFY MODE: /console/js/view-reader.js <= " + overrideFile);
  }
  const ctx = makeCtx(page, browser);
  const reportLines = ["books-full standalone " + new Date().toISOString() + "  target=" + (process.env.E2E_BASE || "http://10.110.120.10:18082") + (overrideFile ? "  FIX-VERIFY" : "")];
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
  reportLines.push(failed ? "BOOKS_FULL_HAS_FAILURES (" + failed + "/" + points.length + ")" : "BOOKS_FULL_ALL_OK (" + points.length + "/" + points.length + ")");
  fs.writeFileSync(path.join(TMP, "last-run.txt"), reportLines.join("\n") + "\n", "utf8");
  console.log("");
  console.log(reportLines.join("\n"));
  console.log("\nreport: " + path.join(TMP, "last-run.txt"));
  await browser.close().catch(() => {});
  process.exit(failed ? 1 : 0);
}
