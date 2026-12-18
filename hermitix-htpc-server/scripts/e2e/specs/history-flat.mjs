// specs/history-flat.mjs — JS 打磨批（设计盘点排序11/D1-4）：播放历史平铺卡形态统一断言点（新增 spec，申报；未注册 run.js——注册权在 lead）
// 独立跑法：E2E_BASE=http://127.0.0.1:18118 node specs/history-flat.mjs（自带 main，import 守卫防 run.js 双跑；points 导出可复用）
// 断言口径（任务书验证节）：①平铺卡几何量测（卡高/封面区存在性——修前 261.2×75.3 纯文本横扁条 29 处）
// ②封面 16:9+占位两态（有海报显封面/无海报域图标占位 ▶=302 轮口径，禁假图）③行语义零丢失（列表四列/切换持久化/容器互斥/切回复原）
// ④数据面申报固化：播放历史 API 无封面字段（首记录键集断言）→ 封面=itemId 复用 /api/media/{id}/poster 端点。
// 卫生：收尾复原列表态（不污染其他 spec「初始列表态」假设）。
import { launch, newPage, forceLogin, nav, makeCtx, BASE, RUN_TAG } from "../lib.mjs";

const FLAT_BTN = ".layout-toggle[data-listflat='history'] button[data-flatmode='flat']";
const LIST_BTN = ".layout-toggle[data-listflat='history'] button[data-flatmode='list']";

async function toHistory(ctx) {
  const { page } = ctx;
  await nav(page, "#video");
  await page.waitForSelector("#videoSubnav button[data-view='history']", { timeout: 10000 });
  const m = ctx.net.mark();
  await page.click("#videoSubnav button[data-view='history']");
  await page.waitForSelector("#videoHistory:not(.hide)", { timeout: 10000 });
  await ctx.net.wait(/\/api\/playback\/history\?limit=50/, 15000, m);
  await page.waitForFunction(() => document.querySelectorAll("#historyTable tbody tr").length > 0 || !document.getElementById("historyEmpty").classList.contains("hide"), { timeout: 15000 }).catch(() => {});
}

export const points = [
  {
    name: "history-flat:数据面-历史 API 无封面字段（申报固化）",
    async fn(ctx) {
      const { page, ok } = ctx;
      await toHistory(ctx);
      const rec = await page.evaluate(async () => {
        const token = localStorage.getItem("hermitix_token") || localStorage.getItem("hermitix.token") || "";
        const resp = await fetch("/api/playback/history?limit=1", { headers: { Authorization: "Bearer " + token } });
        if (!resp.ok) return { error: "HTTP " + resp.status };
        const body = await resp.json();
        const d = (body && body.data !== undefined) ? body.data : body;
        const rows = Array.isArray(d) ? d : (Array.isArray(d.items) ? d.items : []);
        return { count: rows.length, keys: rows[0] ? Object.keys(rows[0]) : [] };
      });
      if (rec.error) { ok("history-flat:数据面-历史 API 可读", false, rec.error); return; }
      if (!rec.count) { ok("history-flat:数据面-历史 API 无封面字段（封面走 itemId→/api/media/{id}/poster 复用）", true, "空库：键集断言不适用（有数据环境断言 keys）"); return; }
      const coverKeys = rec.keys.filter(k => /cover|poster|thumb|image|img/i.test(k));
      ok("history-flat:数据面-历史 API 无封面字段（封面走 itemId→/api/media/{id}/poster 复用）",
        coverKeys.length === 0 && rec.keys.includes("itemId"),
        "keys=" + rec.keys.join(","));
    }
  },
  {
    name: "history-flat:列表行语义基线（四列零丢失）",
    async fn(ctx) {
      const { page, ok } = ctx;
      await toHistory(ctx);
      const st = await page.evaluate(() => {
        const heads = Array.from(document.querySelectorAll("#historyTable thead th")).map(th => th.textContent.trim());
        const rows = document.querySelectorAll("#historyTable tbody tr");
        const first = rows[0] ? Array.from(rows[0].querySelectorAll("td")) : [];
        return { heads, rows: rows.length, cells: first.length, firstCell: first[0] ? (first[0].textContent || "").trim() : "" };
      });
      ok("history-flat:列表-表头四列（条目|已播位置|总时长|最后播放）",
        JSON.stringify(st.heads) === JSON.stringify(["条目", "已播位置", "总时长", "最后播放"]), st.heads.join("|"));
      ok("history-flat:列表-行渲染且每行四列", st.rows > 0 && st.cells === 4, "rows=" + st.rows + " cells=" + st.cells);
      ok("history-flat:列表-条目格非空（行语义=条目 ID）", st.firstCell.length > 0, "first=" + st.firstCell.slice(0, 30));
    }
  },
  {
    name: "history-flat:平铺卡几何统一（封面网格）",
    async fn(ctx) {
      const { page, ok } = ctx;
      await toHistory(ctx);
      await page.click(FLAT_BTN);
      await page.waitForSelector("#historyTileGrid:not(.hide)", { timeout: 10000 });
      await page.waitForFunction(() => document.querySelectorAll("#historyTileGrid .hx-tile").length > 0 || !!document.querySelector("#historyTileGrid .empty"), { timeout: 15000 }).catch(() => {});
      await ctx.sleep(2500); // 海报 fetch+blob 异步落地宽限
      const geo = await page.evaluate(() => {
        const grid = document.getElementById("historyTileGrid");
        const tiles = Array.from(grid.querySelectorAll(".hx-tile"));
        if (!tiles.length) return { tiles: 0 };
        const noCover = tiles.filter(t => !t.querySelector(".hx-tile-cover")).length;
        const ratios = tiles.map(t => {
          const cov = t.querySelector(".hx-tile-cover");
          const cr = cov.getBoundingClientRect();
          return cr.height ? cr.width / cr.height : 0;
        });
        const r0 = tiles[0].getBoundingClientRect();
        const cov0 = tiles[0].querySelector(".hx-tile-cover").getBoundingClientRect();
        const kinds = tiles.map(t => (t.querySelector(".hx-tile-cover") || {}).getAttribute ? t.querySelector(".hx-tile-cover").getAttribute("data-kind") : "");
        const titles = tiles.map(t => (t.querySelector(".hx-tile-title") || {}).textContent || "");
        const metas = tiles.map(t => t.querySelectorAll(".hx-tile-meta").length);
        return {
          tiles: tiles.length, noCover,
          ratioMin: +Math.min.apply(null, ratios).toFixed(3), ratioMax: +Math.max.apply(null, ratios).toFixed(3),
          cardW: Math.round(r0.width), cardH: Math.round(r0.height), coverH: Math.round(cov0.height),
          kindBad: kinds.filter(k => k !== "video").length,
          titleEmpty: titles.filter(x => !x.trim()).length,
          metaMin: Math.min.apply(null, metas)
        };
      });
      ok("history-flat:平铺-卡片渲染", geo.tiles > 0, "tiles=" + (geo.tiles || 0));
      ok("history-flat:平铺-全卡封面区存在（修前 29 处纯文本无封面）", geo.tiles > 0 && geo.noCover === 0, "noCover=" + geo.noCover + "/" + geo.tiles);
      ok("history-flat:平铺-封面 16:9（±0.03）", geo.tiles > 0 && Math.abs(geo.ratioMin - 16 / 9) <= 0.03 && Math.abs(geo.ratioMax - 16 / 9) <= 0.03, "ratio=" + geo.ratioMin + "~" + geo.ratioMax);
      ok("history-flat:平铺-网格≥240+卡高随封面（修前 261.2×75.3 扁条）", geo.cardW >= 238 && geo.cardH > 120, "card=" + geo.cardW + "x" + geo.cardH + " coverH=" + geo.coverH);
      ok("history-flat:平铺-kind=video 钩子统一", geo.kindBad === 0, "kindBad=" + geo.kindBad);
      ok("history-flat:平铺-标题/元数据行语义保留（全量 ID+位置时长+相对时间）", geo.titleEmpty === 0 && geo.metaMin >= 1, "titleEmpty=" + geo.titleEmpty + " metaMin=" + geo.metaMin);
    }
  },
  {
    name: "history-flat:封面/占位两态（禁假图）",
    async fn(ctx) {
      const { page, ok } = ctx;
      await toHistory(ctx);
      // 平铺态残留时直接续测；列表态则切换
      const inFlat = await page.evaluate(() => !document.getElementById("historyTileGrid").classList.contains("hide"));
      if (!inFlat) {
        await page.click(FLAT_BTN);
        await page.waitForSelector("#historyTileGrid:not(.hide)", { timeout: 10000 });
      }
      await page.waitForFunction(() => document.querySelectorAll("#historyTileGrid .hx-tile").length > 0, { timeout: 15000 }).catch(() => {});
      await ctx.sleep(2500);
      const st = await page.evaluate(() => {
        const tiles = Array.from(document.querySelectorAll("#historyTileGrid .hx-tile"));
        let withImg = 0, withPh = 0, bad = 0;
        const phTexts = [];
        tiles.forEach(t => {
          const cov = t.querySelector(".hx-tile-cover");
          if (!cov) { bad++; return; }
          const img = cov.querySelector("img");
          const ph = cov.querySelector(".hx-tile-cover-ph");
          const phTxt = ph ? (ph.textContent || "").trim() : "";
          if (img && img.naturalWidth > 0) withImg++;
          else if (phTxt.length > 0) { withPh++; phTexts.push(phTxt); }
          else bad++;
        });
        return { tiles: tiles.length, withImg, withPh, bad, phTexts: Array.from(new Set(phTexts)) };
      });
      ok("history-flat:两态-每卡必居其一（海报 img 或占位字符）", st.tiles > 0 && st.bad === 0, JSON.stringify(st));
      ok("history-flat:两态-占位=域图标 ▶（302 轮口径，禁假图）", st.withPh === 0 || st.phTexts.every(x => x === "▶"), "withImg=" + st.withImg + " withPh=" + st.withPh + " phTexts=" + JSON.stringify(st.phTexts));
    }
  },
  {
    name: "history-flat:切换持久化+互斥+切回复原（收尾列表态）",
    async fn(ctx) {
      const { page, ok } = ctx;
      await toHistory(ctx);
      await page.click(FLAT_BTN);
      await page.waitForSelector("#historyTileGrid:not(.hide)", { timeout: 10000 });
      const stFlat = await page.evaluate(() => ({
        stored: localStorage.getItem("hermitix_view_history"),
        wrapHidden: document.getElementById("historyTableWrap").classList.contains("hide"),
        gridShown: !document.getElementById("historyTileGrid").classList.contains("hide"),
        flatActive: !!document.querySelector(".layout-toggle[data-listflat='history'] button[data-flatmode='flat'].active"),
        listActive: !!document.querySelector(".layout-toggle[data-listflat='history'] button[data-flatmode='list'].active")
      }));
      ok("history-flat:切换-平铺态持久化+容器互斥+单选 active（D8-3 口径）",
        stFlat.stored === "flat" && stFlat.wrapHidden && stFlat.gridShown && stFlat.flatActive && !stFlat.listActive, JSON.stringify(stFlat));
      const mL = ctx.net.mark();
      await page.click(LIST_BTN);
      await page.waitForSelector("#historyTableWrap:not(.hide)", { timeout: 10000 });
      await ctx.net.wait(/\/api\/playback\/history\?limit=50/, 15000, mL);
      await page.waitForFunction(() => document.querySelectorAll("#historyTable tbody tr").length > 0, { timeout: 10000 }).catch(() => {});
      const stList = await page.evaluate(() => ({
        stored: localStorage.getItem("hermitix_view_history"),
        rows: document.querySelectorAll("#historyTable tbody tr").length,
        wrapShown: !document.getElementById("historyTableWrap").classList.contains("hide"),
        gridHidden: document.getElementById("historyTileGrid").classList.contains("hide"),
        listActive: !!document.querySelector(".layout-toggle[data-listflat='history'] button[data-flatmode='list'].active")
      }));
      ok("history-flat:切换-切回列表复原（行重渲+容器互斥+持久化）",
        stList.stored === "list" && stList.rows > 0 && stList.wrapShown && stList.gridHidden && stList.listActive, JSON.stringify(stList));
    }
  }
];

/* ===== 独立 main（直接 node 跑本文件时；run.js import 时守卫不触发——points 导出可复用） ===== */
if (process.argv[1] && process.argv[1].replace(/\\/g, "/").endsWith("history-flat.mjs")) {
  console.log("history-flat E2E " + RUN_TAG + " target=" + BASE);
  const browser = await launch();
  const page = await newPage(browser);
  const ctx = makeCtx(page, browser);
  await forceLogin(page);
  console.log("bootstrap login OK");
  for (const p of points) {
    try { await p.fn(ctx); } catch (e) {
      ctx.results.push({ name: p.name + "（THREW）", pass: false, extra: String((e && e.message) || e) });
      console.log("FAIL " + p.name + " THREW: " + ((e && e.message) || e));
    }
  }
  const fails = ctx.results.filter(r => !r.pass);
  console.log(fails.length ? "E2E_HAS_FAILURES (" + fails.length + "/" + ctx.results.length + ")" : "E2E_ALL_OK (" + ctx.results.length + "/" + ctx.results.length + ")");
  await browser.close().catch(() => {});
  process.exit(fails.length ? 1 : 0);
}
