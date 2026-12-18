// specs/seed-3y-scale.mjs — 第297轮·三年态规模化探针（注册态=注释·不入 92 点基线套件；
// 独立跑法：node ../../.localdata/seed-3y/run-scale-spec.mjs 或临时取消 run.js 注释）。
// 数据前提：dev01 在体 3y 播种（照片300/音乐400/书籍120/文档600/视频60/播放历史~5000/通知~300）。
// 口径：浏览器级 DOM 证 + API 双证；只读为主（唯一写动作=查看器导航/分页点击，不产生服务端数据）。
import { nav, apiCall } from "../lib.mjs";

const isSeed = (s) => typeof s === "string" && s.startsWith("SEED-");
function unwrap(r) {
  const b = r && r.data;
  if (Array.isArray(b)) return b;
  if (b && Array.isArray(b.items)) return b.items;
  if (b && Array.isArray(b.data)) return b.data;
  if (b && b.data && Array.isArray(b.data.items)) return b.data.items;
  return [];
}

export const points = [
  {
    name: "seed-3y:照片网格300分页与加载更多",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#photos");
      await page.waitForSelector("#photoGrid .photo-cell img", { timeout: 20000 });
      const first = await page.evaluate(() => document.querySelectorAll("#photoGrid .photo-cell").length);
      // 规模化形态：首屏=分页器页大小 24，而非 300 全量渲染
      ok("seed-3y:照片首屏分页（cells≤24 非全量）", first > 0 && first <= 24, "cells=" + first);
      // API 双证：时间线总数=290（300−回收站10）——端点无 total 字段（分页器亦不显总数），分页计数实证
      let tlCount = 0, tlStatus = 0;
      for (let off = 0; off < 1000; off += 500) {
        const tl = await apiCall(page, "GET", "/api/vision/photos?limit=500&offset=" + off);
        tlStatus = tl.status;
        const items = (tl.data && tl.data.data && tl.data.data.items) || (tl.data && tl.data.items) || [];
        // 只计 SEED-（时间线另有 3 张历轮 E2E 非 SEED 测试照片——293=290+3 实证）
        tlCount += items.filter((p) => /SEED-/.test(p.objectKey || "")).length;
        if (items.length < 500) break;
      }
      ok("seed-3y:照片时间线 API 计数=290", tlCount === 290, "count=" + tlCount + " HTTP " + tlStatus);
      // 加载更多：点 #photoMore → 增一页（+24）
      await page.click("#photoMore");
      await page.waitForFunction((n) => document.querySelectorAll("#photoGrid .photo-cell").length > n, { timeout: 20000 }, first);
      const after = await page.evaluate(() => document.querySelectorAll("#photoGrid .photo-cell").length);
      ok("seed-3y:加载更多增一页（+" + 24 + "）", after === first + 24, first + " -> " + after);
      const info = await page.$eval("#photoPageInfo", (el) => el.textContent);
      ok("seed-3y:分页信息条反映已加载量", /已加载/.test(info), info);
    }
  },
  {
    name: "seed-3y:照片查看器大数据集导航",
    async fn(ctx) {
      const { page, ok } = ctx;
      await nav(page, "#photos");
      await page.waitForSelector("#photoGrid .photo-cell img", { timeout: 20000 });
      // 点击打开查看器（网格可能被在途 loadPhotos 重渲——真实点击重试 + evaluate 兜底，photos.mjs 同款）
      let clicked = false;
      for (let i = 0; i < 3 && !clicked; i++) {
        try { await page.click("#photoGrid .photo-cell img"); clicked = true; }
        catch (e) {
          if (i === 2) clicked = await page.evaluate(() => { const img = document.querySelector("#photoGrid .photo-cell img"); if (!img) return false; img.click(); return true; });
          else await ctx.sleep(500);
        }
      }
      ok("seed-3y:查看器-点击打开", clicked);
      await page.waitForFunction(() => !document.getElementById("photoViewer").classList.contains("hide"), { timeout: 8000 });
      await page.waitForSelector("#pvStage img, #pvStage .pv-loading", { timeout: 15000 });
      const pos0 = await page.$eval("#pvPos", (el) => el.textContent);
      ok("seed-3y:查看器-计数格式（n / 总数）", /\d+ \/ \d+/.test(pos0), pos0);
      // 大数据集导航：→ 三次计数连续变化（列表=已加载网格集，跨页导航可用）
      let p = pos0, moved = 0;
      for (let k = 0; k < 3; k++) {
        await page.keyboard.press("ArrowRight");
        await page.waitForFunction((p0) => document.getElementById("pvPos").textContent !== p0, { timeout: 10000 }, p).catch(() => {});
        const p1 = await page.$eval("#pvPos", (el) => el.textContent);
        if (p1 !== p) moved++;
        p = p1;
      }
      ok("seed-3y:查看器-→ 导航连续可用（3次中≥2次计数变化）", moved >= 2, moved + "/3 pos=" + p);
      await page.keyboard.press("Escape");
      await page.waitForFunction(() => document.getElementById("photoViewer").classList.contains("hide"), { timeout: 5000 });
      ok("seed-3y:查看器-Esc 关闭", true);
    }
  },
  {
    name: "seed-3y:音乐400轨列表与检索响应",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#music");
      await page.waitForSelector("#musicTable tbody tr", { timeout: 20000 });
      const rows0 = await page.evaluate(() => document.querySelectorAll("#musicTable tbody tr").length);
      ok("seed-3y:音乐首屏列表非空（分页器页）", rows0 > 0 && rows0 <= 50, "rows=" + rows0);
      // API 双证：SEED 曲目=400
      const tracks = unwrap(await apiCall(page, "GET", "/api/music/tracks?limit=500"));
      const seedTracks = tracks.filter((t) => isSeed(t.title));
      ok("seed-3y:音乐 API SEED 曲目=400", seedTracks.length === 400, "count=" + seedTracks.length);
      // 检索响应：SEED-T001 → 命中 1 轨（浏览器+API 双证）
      await page.$eval("#musicQuery", (el) => { el.value = ""; });
      await page.type("#musicQuery", "SEED-T001");
      const m = net.mark();
      await page.click("#music [data-act='music-search'], [data-act='music-search']");
      const hit = await net.wait(/\/api\/music\/tracks\?[^]*q=/, 15000, m);
      ok("seed-3y:音乐检索-q 请求发出且 2xx", !!hit && hit.status < 300, hit ? "HTTP " + hit.status : "no response");
      await page.waitForFunction(() => Array.from(document.querySelectorAll("#musicTable tbody tr")).some((r) => r.textContent.includes("SEED-T001")), { timeout: 10000 }).catch(() => {});
      const hitRows = await page.evaluate(() => Array.from(document.querySelectorAll("#musicTable tbody tr")).filter((r) => r.textContent.includes("SEED-T001")).length);
      ok("seed-3y:音乐检索-列表命中 SEED-T001", hitRows >= 1, "rows=" + hitRows);
      const apiHit = unwrap(await apiCall(page, "GET", "/api/music/tracks?limit=50&q=SEED-T001"));
      ok("seed-3y:音乐检索-API 命中=1", apiHit.filter((t) => t.title === "SEED-T001-Aurora").length === 1, "count=" + apiHit.length);
      // 复位（防后续点受检索态影响）
      await page.$eval("#musicQuery", (el) => { el.value = ""; });
      await page.click("#music [data-act='music-search'], [data-act='music-search']");
      await ctx.sleep(500);
    }
  },
  {
    name: "seed-3y:书籍120本分类过滤",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#books");
      await page.waitForSelector("#shelfTable tbody tr", { timeout: 20000 });
      // API 双证：SEED 书=120
      const books = unwrap(await apiCall(page, "GET", "/api/books?limit=200"));
      const seedBooks = books.filter((b) => isSeed(b.title));
      ok("seed-3y:书籍 API SEED=120", seedBooks.length === 120, "count=" + seedBooks.length);
      // 分类树取一个 SEED-BookCat → 点击过滤
      const tree = unwrap(await apiCall(page, "GET", "/api/books/categories/tree"));
      const seedCat = tree.find((c) => isSeed(c.name));
      ok("seed-3y:书籍分类树含 SEED 分类", !!seedCat, seedCat ? seedCat.name : "none");
      if (!seedCat) return;
      await page.waitForSelector("#bookCatTreeBody .cat-node", { timeout: 10000 });
      const m = net.mark();
      await page.evaluate((id) => {
        const b = Array.from(document.querySelectorAll("#bookCatTreeBody .cat-node, #bookCatTree .cat-node")).find((x) => x.getAttribute("data-id") === id);
        if (b) b.click();
      }, seedCat.id);
      const hit = await net.wait(/\/api\/books\?[^]*category_id=/, 15000, m);
      ok("seed-3y:分类过滤-category_id 请求 2xx", !!hit && hit.status < 300, hit ? "HTTP " + hit.status : "no response");
      await ctx.sleep(800);
      const rows = await page.evaluate(() => Array.from(document.querySelectorAll("#shelfTable tbody tr")).length);
      ok("seed-3y:分类过滤后列表非空", rows > 0, "rows=" + rows);
      const apiCat = unwrap(await apiCall(page, "GET", "/api/books?limit=200&category_id=" + encodeURIComponent(seedCat.id)));
      const allSeed = apiCat.every((b) => isSeed(b.title));
      ok("seed-3y:分类过滤-API 全为 SEED 且非空", apiCat.length > 0 && allSeed, "count=" + apiCat.length);
      // 复位：回「全部分类」
      await page.evaluate(() => {
        const b = Array.from(document.querySelectorAll("#bookCatTreeBody .cat-node, #bookCatTree .cat-node")).find((x) => !x.getAttribute("data-id"));
        if (b) b.click();
      });
      await ctx.sleep(500);
    }
  },
  {
    // 本点三探针映射三缺陷（产品缺陷→回报不修·裁决归主会话）：
    // D1=q 检索 ngram MATCH 噪声淹没精确 LIKE（在体标题 pad(2) 形态 SEED-Doc-01..99/100..600；q=SEED-Doc-07 修复前 limit=500 仍 position=-1·第298轮 docs-search-fix 修复后恰 1 命中）；
    // D2=标签过滤 UI 未接线（loadDocs 仅传 q；API 按名可用）；
    // D3=Enter 映射死代码（app.js:392 早退杀 403-412 对 INPUT；视图重入路径可触发）。
    name: "seed-3y:文档600搜索与标签过滤实证",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#docs");
      await page.waitForSelector("#docsTable tbody tr", { timeout: 20000 });
      // 现状披露面：文档浏览页 limit=100 无分页器——600 篇时首屏只渲染前 100（实况记录，非断言红绿）
      const rows0 = await page.evaluate(() => document.querySelectorAll("#docsTable tbody tr").length);
      ok("seed-3y:文档首屏=100（limit 上限实况）", rows0 === 100, "rows=" + rows0);
      // 搜索：SEED-Doc-07 → 命中（浏览器+API 双证）
      await page.$eval("#docQuery", (el) => { el.value = ""; });
      await page.type("#docQuery", "SEED-Doc-07");
      const m = net.mark();
      await page.focus("#docQuery");
      await page.keyboard.press("Enter");
      const hit = await net.wait(/\/api\/docs\?[^]*q=/, 15000, m);
      ok("seed-3y:文档搜索-Enter 触发 loadDocs（q 请求）", !!hit && hit.status < 300, hit ? "HTTP " + hit.status : "no response——app.js:392 早退杀 Enter 映射(403-412)对 INPUT（缺陷 D3）；视图重入路径 shell.js:50 方可触发 loadDocs");
      await page.waitForFunction(() => Array.from(document.querySelectorAll("#docsTable tbody tr")).some((r) => r.textContent.includes("SEED-Doc-07")), { timeout: 10000 }).catch(() => {});
      const hitRows = await page.evaluate(() => Array.from(document.querySelectorAll("#docsTable tbody tr")).filter((r) => r.textContent.includes("SEED-Doc-07")).length);
      ok("seed-3y:文档搜索-列表命中 SEED-Doc-07", hitRows === 1, "rows=" + hitRows);
      const apiHit = unwrap(await apiCall(page, "GET", "/api/docs?limit=100&q=SEED-Doc-07"));
      ok("seed-3y:文档搜索-API 命中=1", apiHit.length === 1, "count=" + apiHit.length);
      // 标签过滤实证（缺陷 D2 探针）：点 SEED-Tag → 观察是否发 tag= 请求。
      // 代码实证：domain-docs.js loadDocs 仅传 q；API 侧 tag= 按名过滤可用（docs_doc_tag.tag 存名）——缺陷=UI 未接线。
      await page.$eval("#docQuery", (el) => { el.value = ""; });
      await page.keyboard.press("Enter");
      await ctx.sleep(800);
      const tagTree = unwrap(await apiCall(page, "GET", "/api/docs/tags/tree"));
      const flatTags = [];
      const walk = (ns) => (ns || []).forEach((t) => { flatTags.push(t); if (t.children) walk(t.children); });
      walk(tagTree);
      const seedTag = flatTags.find((t) => isSeed(t.name));
      ok("seed-3y:标签树含 SEED 标签", !!seedTag, seedTag ? seedTag.name : "none");
      if (seedTag) {
        const m2 = net.mark();
        await page.evaluate((id) => {
          const b = Array.from(document.querySelectorAll("#docTagTree .cat-node")).find((x) => x.getAttribute("data-id") === id);
          if (b) b.click();
        }, seedTag.id);
        await ctx.sleep(1500);
        const reqs = net.log.slice(m2).filter((e) => /\/api\/docs\?/.test(e.url) && !/tags/.test(e.url));
        const withTag = reqs.filter((e) => /[?&]tag=/.test(e.url));
        if (withTag.length) {
          const rows = await page.evaluate(() => Array.from(document.querySelectorAll("#docsTable tbody tr")).length);
          ok("seed-3y:标签过滤-已接线且列表收敛", rows > 0 && rows < 100, "rows=" + rows);
        } else {
          // 实况=产品缺陷 D2：标签点击不触发带 tag= 的列表请求（loadDocs 未传 tag）——红点报缺陷，证据=请求清单
          ok("seed-3y:标签过滤-接线实证（点击后应发 tag= 查询）", false, "标签点击后无 tag= 请求（reqs=" + reqs.length + "）·loadDocs 仅传 q（domain-docs.js:117）——产品缺陷 D2，证据链见运行报告");
        }
        // API 侧 tag= 按名过滤可用性对照（窄化 D2 至 UI 层）
        const tagApi = unwrap(await apiCall(page, "GET", "/api/docs?limit=5&tag=" + encodeURIComponent(seedTag.name)));
        ok("seed-3y:标签过滤-API 按名可用（对照·非 UI 路径）", tagApi.length > 0, "tag=" + seedTag.name + " n=" + tagApi.length);
      }
    }
  },
  {
    name: "seed-3y:播放历史5000条视图分页与上限",
    async fn(ctx) {
      const { page, ok } = ctx;
      await nav(page, "#history");
      await page.waitForSelector("#historyTable tbody tr", { timeout: 20000 });
      const rows0 = await page.evaluate(() => document.querySelectorAll("#historyTable tbody tr").length);
      ok("seed-3y:历史首屏=50（分页器页）", rows0 > 0 && rows0 <= 50, "rows=" + rows0);
      // API 双证：limit 钳制 500（PlaybackService.history 闭集）——5000 行在 DB，单请求上限 500
      const h500 = await apiCall(page, "GET", "/api/playback/history?limit=500");
      const h600 = await apiCall(page, "GET", "/api/playback/history?limit=600");
      const n500 = unwrap(h500).length, n600 = unwrap(h600).length;
      ok("seed-3y:历史 API limit=500 返回 500", n500 === 500, "n=" + n500);
      ok("seed-3y:历史 API limit=600 仍钳 500（上限语义）", n600 === 500, "n=" + n600);
      // UI 分页累加至上限：连点 #historyMore 直至「已全部加载」（500/页大小50=10 次；上限 12 次保险）
      let clicks = 0;
      for (let k = 0; k < 12; k++) {
        const state = await page.evaluate(() => {
          const b = document.getElementById("historyMore");
          return { text: b ? b.textContent : "", disabled: b ? b.disabled : true, rows: document.querySelectorAll("#historyTable tbody tr").length };
        });
        if (state.disabled || /已全部加载/.test(state.text)) break;
        await page.click("#historyMore");
        await page.waitForFunction((n) => document.querySelectorAll("#historyTable tbody tr").length > n || (document.getElementById("historyMore") || {}).disabled === true, { timeout: 20000 }, state.rows).catch(() => {});
        clicks++;
      }
      const fin = await page.evaluate(() => ({
        rows: document.querySelectorAll("#historyTable tbody tr").length,
        text: (document.getElementById("historyMore") || {}).textContent || "",
        info: (document.getElementById("historyPageInfo") || {}).textContent || "",
      }));
      ok("seed-3y:历史分页累加至 500 上限（点击 " + clicks + " 次）", fin.rows === 500, "rows=" + fin.rows + " btn=" + fin.text + " info=" + fin.info);
    }
  },
  {
    name: "seed-3y:回收站列表形态与30天保留",
    async fn(ctx) {
      const { page, ok } = ctx;
      await nav(page, "#photos");
      await page.click("#photoSubnav button[data-view='trash']");
      await page.waitForSelector("#photoTrash:not(.hide)", { timeout: 10000 });
      // 等行渲染在位（.empty 空态先渲染会造成 rows=0 竞态——run 4 实证）；真空态由断言显式暴露
      await page.waitForFunction(() => document.querySelectorAll("#trashList .cm-row").length > 0, { timeout: 15000 }).catch(() => {});
      // API 双证：SEED 软删项在列 + daysLeft=30（保留机制·3y 数据下复核）
      const trash = unwrap(await apiCall(page, "GET", "/api/vision/trash?limit=500"));
      const seedTrash = trash.filter((t) => isSeed(t.name));
      ok("seed-3y:回收站 SEED 项=10", seedTrash.length === 10, "count=" + seedTrash.length + " / 总 " + trash.length);
      const daysOk = seedTrash.every((t) => typeof t.daysLeft === "number" && t.daysLeft > 0 && t.daysLeft <= 30);
      ok("seed-3y:回收站 daysLeft∈(0,30]（30天保留）", daysOk && seedTrash.length > 0, JSON.stringify(seedTrash.slice(0, 2).map((t) => ({ name: t.name, daysLeft: t.daysLeft, purgeAfter: t.purgeAfter }))));
      // UI 形态：首页 60 条 → 加载更多至全量
      const rows0 = await page.evaluate(() => document.querySelectorAll("#trashList .cm-row").length);
      ok("seed-3y:回收站首屏≤60（分页器页）", rows0 > 0 && rows0 <= 60, "rows=" + rows0);
      const more = await page.evaluate(() => { const b = document.getElementById("trashMore"); return b ? { disabled: b.disabled, text: b.textContent } : null; });
      if (more && !more.disabled) {
        await page.click("#trashMore");
        await page.waitForFunction((n) => document.querySelectorAll("#trashList .cm-row").length > n, { timeout: 15000 }, rows0).catch(() => {});
      }
      const rows1 = await page.evaluate(() => document.querySelectorAll("#trashList .cm-row").length);
      ok("seed-3y:回收站全量加载=API 总数", rows1 === trash.length, "rows=" + rows1 + " api=" + trash.length);
      const seedVisible = await page.evaluate(() => Array.from(document.querySelectorAll("#trashList .cm-row")).filter((r) => r.textContent.includes("SEED-photo")).length);
      ok("seed-3y:回收站列表可见 SEED 项", seedVisible > 0, "seedRows=" + seedVisible);
      await page.click("#photoSubnav button[data-view='browse']");
    }
  },
];