// specs/tile-flat.mjs — 游戏库风格重设计批·平铺几何断言点（新增 spec，申报；未注册 run.js——注册权不在本任务写范围）
// 独立跑法：E2E_BASE=<代理端口> node specs/tile-flat.mjs（自带 main，import 守卫防 run.js 双跑；points 导出可复用）
// 断言口径（任务书验证节）：①封面宽高比=1.78±0.03 ②视频海报零裁切（显示框比例≈原图比例）④悬停 transform/shadow/辉光
// +播放浮层淡入 ⑤徽章非假（API 元数据真值对照）。⑥持久化往返=探针 .localdata/tile-qa/probe-tile-qa.mjs 覆盖。
// 卫生：每功能点收尾复原列表态（不污染其他 spec「初始列表态」假设）。
import { launch, newPage, forceLogin, nav, makeCtx, BASE, RUN_TAG } from "../lib.mjs";

const GRID = { video: "videoTileGrid", music: "musicTileGrid", books: "bookTileGrid", docs: "docsTileGrid" };
const WRAP = { video: "videoTableWrap", music: "musicTableWrap", books: "shelfTableWrap", docs: "docsTableWrap" };

/* 探针侧独立时长格式化（与被测代码零耦合——真值校验口径）：秒 → m:ss / h:mm:ss */
function fmtDur(sec) {
  const s = Math.max(0, Math.floor(Number(sec) || 0));
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), ss = s % 60;
  return (h ? h + ":" + String(m).padStart(2, "0") : String(m)) + ":" + String(ss).padStart(2, "0");
}

async function toFlat(ctx, dom) {
  const { page } = ctx;
  await nav(page, "#" + dom);
  const stored = await page.evaluate((d) => localStorage.getItem("hermitix_view_" + d), dom);
  if (stored !== "flat") await page.click(".hx-view-toggle[data-domain='" + dom + "'] button[data-viewmode='flat']");
  return page.waitForFunction((g) => {
    const el = document.getElementById(g);
    return el && !el.classList.contains("hide") && el.querySelectorAll(".hx-tile").length > 0;
  }, { timeout: 15000 }, GRID[dom]).then(() => true).catch(() => false);
}
async function toList(ctx, dom) {
  const { page } = ctx;
  await page.click(".hx-view-toggle[data-domain='" + dom + "'] button[data-viewmode='list']").catch(() => {});
  await page.waitForFunction((w) => { const el = document.getElementById(w); return el && !el.classList.contains("hide"); },
    { timeout: 10000 }, WRAP[dom]).catch(() => {});
}
async function coverGeo(ctx, dom) {
  return ctx.page.evaluate((g) => {
    const grid = document.getElementById(g);
    const t = grid && grid.querySelector(".hx-tile");
    if (!t) return null;
    const r = t.getBoundingClientRect();
    const cov = t.querySelector(".hx-tile-cover");
    if (!cov) return null;
    const cr = cov.getBoundingClientRect();
    const img = cov.querySelector("img");
    const badge = cov.querySelector(".hx-tile-badge");
    const ph = cov.querySelector(".hx-tile-cover-ph");
    return {
      cardW: Math.round(r.width), cardH: Math.round(r.height),
      ratio: +(cr.width / cr.height).toFixed(3),
      kind: cov.getAttribute("data-kind") || "",
      hasImg: !!(img && img.naturalWidth),
      natural: img && img.naturalWidth ? img.naturalWidth + "x" + img.naturalHeight : "",
      imgRatio: img && img.naturalWidth ? +(img.getBoundingClientRect().width / img.getBoundingClientRect().height).toFixed(3) : 0,
      natRatio: img && img.naturalWidth ? +(img.naturalWidth / img.naturalHeight).toFixed(3) : 0,
      badge: badge ? (badge.textContent || "").trim() : "",
      placeholder: ph ? (ph.textContent || "").trim() : "",
      ops: t.querySelectorAll(".hx-tile-ops button, .hx-tile-ops a, .hx-tile-ops select").length
    };
  }, GRID[dom]);
}

export const points = [
  {
    name: "tile:video-cover-16:9+zero-crop+badge",
    async fn(ctx) {
      const { page, ok } = ctx;
      ok("tile:video-平铺就绪", await toFlat(ctx, "video"));
      await page.waitForFunction(() => document.querySelector("#videoTileGrid .hx-tile-cover img"), { timeout: 15000 }).catch(() => {});
      const geo = await coverGeo(ctx, "video");
      ok("tile:video-封面16:9横版", !!geo && Math.abs(geo.ratio - 16 / 9) <= 0.03, geo ? "ratio=" + geo.ratio + " card=" + geo.cardW + "x" + geo.cardH : "无卡片");
      ok("tile:video-网格加宽≥240", !!geo && geo.cardW >= 238, geo ? "cardW=" + geo.cardW : "");
      ok("tile:video-海报零裁切", !geo || !geo.hasImg || Math.abs(geo.imgRatio - geo.natRatio) <= 0.02,
        geo && geo.hasImg ? "disp=" + geo.imgRatio + " nat=" + geo.natRatio + " (" + geo.natural + ")" : "占位态（取流失败，裁切断言不适用）");
      ok("tile:video-播放浮层钩子", !!geo && geo.kind === "video", geo ? "data-kind=" + (geo.kind || "(无)") : "");
      ok("tile:video-徽章格式", !!geo && (geo.badge === "" || /^\d{1,2}:\d{2}(:\d{2})?$/.test(geo.badge)), geo ? "badge=" + (geo.badge || "(无)") : "");
      // 徽章真值：API duration 对照（null→禁徽章；非 null→=fmtDur(duration)；禁假数据）
      const api = await page.evaluate(async () => {
        const token = localStorage.getItem("hermitix_token") || localStorage.getItem("hermitix.token") || "";
        const resp = await fetch("/api/media?page=1&size=100", { headers: { Authorization: "Bearer " + token } });
        if (!resp.ok) return { error: "HTTP " + resp.status };
        const body = await resp.json();
        const items = Array.isArray(body) ? body : Array.isArray(body.items) ? body.items : (body.data && Array.isArray(body.data.items)) ? body.data.items : Array.isArray(body.data) ? body.data : [];
        return { items: items.map(m => ({ key: m.titleRaw || m.objectKey || m.id, duration: m.duration })) };
      });
      if (api.error) ok("tile:video-徽章真值", false, "API " + api.error);
      else {
        const tiles = await page.evaluate(() => Array.from(document.querySelectorAll("#videoTileGrid .hx-tile")).slice(0, 20).map(t => ({
          title: (t.querySelector(".hx-tile-title") || {}).textContent || "",
          badge: (t.querySelector(".hx-tile-badge") || {}).textContent || "" })));
        const map = new Map(api.items.map(m => [String(m.key), m.duration]));
        let bad = 0, checked = 0, withDur = 0;
        const probs = [];
        for (const t of tiles) {
          if (!map.has(t.title)) continue;
          checked++;
          const dur = map.get(t.title);
          if (dur != null) withDur++;
          const expect = dur == null ? "" : fmtDur(dur);
          if (t.badge !== expect) { bad++; if (probs.length < 4) probs.push(t.title + " badge=" + (t.badge || "(无)") + " expect=" + (expect || "(无)")); }
        }
        ok("tile:video-徽章真值", bad === 0 && checked > 0, "checked=" + checked + " bad=" + bad + " apiWithDuration=" + withDur + (probs.length ? " :: " + probs.join(" | ") : ""));
      }
      await toList(ctx, "video");
    }
  },
  {
    name: "tile:music-cover-16:9-placeholder",
    async fn(ctx) {
      const { ok } = ctx;
      ok("tile:music-平铺就绪", await toFlat(ctx, "music"));
      const geo = await coverGeo(ctx, "music");
      ok("tile:music-封面16:9横版", !!geo && Math.abs(geo.ratio - 16 / 9) <= 0.03, geo ? "ratio=" + geo.ratio + " card=" + geo.cardW + "x" + geo.cardH : "无卡片");
      ok("tile:music-网格加宽≥240", !!geo && geo.cardW >= 238, geo ? "cardW=" + geo.cardW : "");
      ok("tile:music-占位块存在", !!geo && !geo.hasImg && geo.placeholder !== "", geo ? "ph=" + geo.placeholder : "");
      ok("tile:music-操作钮保留", !!geo && geo.ops >= 3, geo ? "ops=" + geo.ops : "");
      ok("tile:music-无假徽章", !!geo && geo.badge === "", geo ? "badge=" + (geo.badge || "(无)") : "");
      await toList(ctx, "music");
    }
  },
  {
    name: "tile:books-cover-16:9+badge",
    async fn(ctx) {
      const { page, ok } = ctx;
      ok("tile:books-平铺就绪", await toFlat(ctx, "books"));
      const geo = await coverGeo(ctx, "books");
      ok("tile:books-封面16:9横版", !!geo && Math.abs(geo.ratio - 16 / 9) <= 0.03, geo ? "ratio=" + geo.ratio + " card=" + geo.cardW + "x" + geo.cardH : "无卡片");
      ok("tile:books-网格加宽≥240", !!geo && geo.cardW >= 238, geo ? "cardW=" + geo.cardW : "");
      ok("tile:books-阅读入口保留", !!geo && geo.ops >= 5, geo ? "ops=" + geo.ops : "");
      // 徽章真值：API format 对照（title→format；徽章=大写 format，format 空→禁徽章）
      const api = await page.evaluate(async () => {
        const token = localStorage.getItem("hermitix_token") || localStorage.getItem("hermitix.token") || "";
        const resp = await fetch("/api/books?offset=0&limit=200", { headers: { Authorization: "Bearer " + token } });
        if (!resp.ok) return { error: "HTTP " + resp.status };
        const body = await resp.json();
        const items = Array.isArray(body) ? body : Array.isArray(body.items) ? body.items : (body.data && Array.isArray(body.data.items)) ? body.data.items : Array.isArray(body.data) ? body.data : [];
        return { items: items.map(m => ({ key: m.title || m.id, format: m.format })) };
      });
      if (api.error) ok("tile:books-徽章真值", false, "API " + api.error);
      else {
        const tiles = await page.evaluate(() => Array.from(document.querySelectorAll("#bookTileGrid .hx-tile")).slice(0, 20).map(t => ({
          title: (t.querySelector(".hx-tile-title") || {}).textContent || "",
          badge: (t.querySelector(".hx-tile-badge") || {}).textContent || "" })));
        const map = new Map(api.items.map(m => [String(m.key), m.format]));
        let bad = 0, checked = 0, withFmt = 0;
        const probs = [];
        for (const t of tiles) {
          if (!map.has(t.title)) continue;
          checked++;
          const fmt = map.get(t.title);
          if (fmt) withFmt++;
          const expect = fmt ? String(fmt).trim().toUpperCase() : "";
          if (t.badge !== expect) { bad++; if (probs.length < 4) probs.push(t.title + " badge=" + (t.badge || "(无)") + " expect=" + (expect || "(无)")); }
        }
        ok("tile:books-徽章真值", bad === 0 && checked > 0 && withFmt > 0, "checked=" + checked + " bad=" + bad + " apiWithFormat=" + withFmt + (probs.length ? " :: " + probs.join(" | ") : ""));
      }
      await toList(ctx, "books");
    }
  },
  {
    name: "tile:docs-cover-16:9-placeholder",
    async fn(ctx) {
      const { ok } = ctx;
      ok("tile:docs-平铺就绪", await toFlat(ctx, "docs"));
      const geo = await coverGeo(ctx, "docs");
      ok("tile:docs-封面16:9横版", !!geo && Math.abs(geo.ratio - 16 / 9) <= 0.03, geo ? "ratio=" + geo.ratio + " card=" + geo.cardW + "x" + geo.cardH : "无卡片");
      ok("tile:docs-网格加宽≥240", !!geo && geo.cardW >= 238, geo ? "cardW=" + geo.cardW : "");
      ok("tile:docs-占位块存在", !!geo && !geo.hasImg && geo.placeholder !== "", geo ? "ph=" + geo.placeholder : "");
      ok("tile:docs-操作钮保留", !!geo && geo.ops >= 3, geo ? "ops=" + geo.ops : "");
      ok("tile:docs-无假徽章", !!geo && geo.badge === "", geo ? "badge=" + (geo.badge || "(无)") : "");
      await toList(ctx, "docs");
    }
  },
  {
    name: "tile:hover-glow+play-overlay",
    async fn(ctx) {
      const { page, ok } = ctx;
      ok("tile:hover-平铺就绪", await toFlat(ctx, "video"));
      await page.waitForFunction(() => document.querySelector("#videoTileGrid .hx-tile-cover img"), { timeout: 15000 }).catch(() => {});
      const tile = await page.$("#videoTileGrid .hx-tile");
      if (!tile) { ok("tile:hover-卡片存在", false, "无卡片"); await toList(ctx, "video"); return; }
      const box = await tile.boundingBox();
      const read = () => page.evaluate(() => {
        const t = document.querySelector("#videoTileGrid .hx-tile");
        const cs = getComputedStyle(t);
        const cov = t.querySelector(".hx-tile-cover");
        const img = cov && cov.querySelector("img");
        return {
          transform: cs.transform, boxShadow: cs.boxShadow, border: cs.borderTopColor,
          imgTransform: img ? getComputedStyle(img).transform : null,
          afterOpacity: cov ? getComputedStyle(cov, "::after").opacity : null
        };
      });
      const before = await read();
      await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
      await new Promise(r => setTimeout(r, 500));
      const after = await read();
      ok("tile:hover-抬升3px", after.transform === "matrix(1, 0, 0, 1, 0, -3)" && before.transform !== after.transform, "before=" + before.transform + " after=" + after.transform);
      ok("tile:hover-accent辉光", /rgba?\(14,\s*165,\s*233/.test(after.boxShadow) && !/rgba?\(14,\s*165,\s*233/.test(before.boxShadow), "after=" + after.boxShadow.slice(0, 90));
      ok("tile:hover-border高亮", after.border === "rgb(14, 165, 233)" && before.border !== after.border, "after=" + after.border);
      ok("tile:hover-封面缓放1.05", after.imgTransform === "matrix(1.05, 0, 0, 1.05, 0, 0)", "after=" + after.imgTransform);
      ok("tile:hover-播放浮层淡入", before.afterOpacity === "0" && after.afterOpacity === "1", "before=" + before.afterOpacity + " after=" + after.afterOpacity);
      await page.mouse.move(0, 0);
      await toList(ctx, "video");
    }
  }
];

/* ===== 独立 main（直接 node 跑本文件时；run.js import 时守卫不触发——points 导出可复用） ===== */
if (process.argv[1] && process.argv[1].replace(/\\/g, "/").endsWith("tile-flat.mjs")) {
  console.log("tile-flat E2E " + RUN_TAG + " target=" + BASE);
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
  // 逐断言 PASS/FAIL 已由 lib.mjs makeCtx.ok 行内打印——此处只收口总判定（防重复打印）
  console.log(fails.length ? "E2E_HAS_FAILURES (" + fails.length + "/" + ctx.results.length + ")" : "E2E_ALL_OK (" + ctx.results.length + "/" + ctx.results.length + ")");
  await browser.close().catch(() => {});
  process.exit(fails.length ? 1 : 0);
}

