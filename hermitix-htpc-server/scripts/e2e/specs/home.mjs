// specs/home.mjs — 首页功能点：磁贴渲染计数 / 续播卡（有数据时）
import { nav, apiCall } from "../lib.mjs";

/* 信封解包：服务端形态有裸数组 / {data:[...]} / {data:{items}} 三种，统一取出行数组。 */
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
    name: "home:磁贴渲染计数",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const mh = net.mark();
      await nav(page, "#home");
      // 网络证：首页健康探针 /health 200（磁贴计数与首页状态的数据源）
      const h = await net.wait(/\/health/, 10000, mh);
      ok("home:磁贴-/health 200", !!h && h.status === 200, h ? "HTTP " + h.status : "no response");
      // DOM 证：域注册表 7 域 → 7 张磁贴，每张有名称与计数节点
      // 第284轮套件时序修正（测试改动申报·反博弈条款）：磁贴随各域计数异步增量渲染，
      // 首 tile 到达即读数必漏后到者（部署后复跑实测 tiles=5 后补齐 7）——改等待 count==domains 再读。
      await page.waitForSelector("#domainTiles .tile", { timeout: 10000 });
      await page.waitForFunction(() => {
        const tiles = document.querySelectorAll("#domainTiles .tile").length;
        const dom = (globalThis.HX && globalThis.HX.shell && globalThis.HX.shell.DOMAINS || []).length;
        return dom > 0 && tiles === dom;
      }, { timeout: 10000 });
      const t = await page.evaluate(() => {
        const tiles = Array.from(document.querySelectorAll("#domainTiles .tile"));
        return {
          count: tiles.length,
          names: tiles.map(x => (x.querySelector(".t-name") || {}).textContent || ""),
          nums: tiles.every(x => !!x.querySelector(".t-num")),
          domains: (globalThis.HX && HX.shell && HX.shell.DOMAINS || []).map(d => d.id)
        };
      });
      ok("home:磁贴-数量与域注册表一致", t.count === t.domains.length && t.count >= 6, "tiles=" + t.count + " domains=" + t.domains.join(","));
      ok("home:磁贴-每卡含名称与计数", t.nums && t.names.every(n => n.trim().length > 0), t.names.join("/"));
    }
  },
  {
    name: "home:续播卡",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const md = net.mark();
      await nav(page, "#home");
      // 网络证：续播四源至少一次成功响应（docs 源恒有数据：/api/docs 200）
      const d = await net.wait(/\/api\/docs/, 10000, md);
      ok("home:续播-/api/docs 200（续播源之一）", !!d && d.status === 200, d ? "HTTP " + d.status : "no response");
      // 期望行数=按前端同源口径用 API 实算（video 历史/books 在读/docs/music 历史 各 top3）
      const [vid, books, docs, music] = await Promise.all([
        apiCall(page, "GET", "/api/playback/history?limit=10"),
        apiCall(page, "GET", "/api/books?limit=20"),
        apiCall(page, "GET", "/api/docs?limit=10"),
        apiCall(page, "GET", "/api/music/playback/history?limit=10")
      ]);
      const expect = Math.min(3, unwrap(vid).filter(r => r && r.itemId).length)
        + Math.min(3, unwrap(books).filter(b => b && b.readStatus === "reading").length)
        + Math.min(3, unwrap(docs).length)
        + Math.min(3, unwrap(music).filter(r => r && r.trackId).length);
      // DOM 证：等待渲染完成（非「加载中…」）后行数与 API 实算一致
      await page.waitForFunction(() => {
        const box = document.getElementById("homeContinueList");
        return box && !box.textContent.includes("加载中");
      }, { timeout: 15000 });
      const rows = await page.evaluate(() => document.querySelectorAll("#homeContinueList .cont-row").length);
      if (expect > 0) {
        ok("home:续播-有数据时行数与四源实算一致", rows === expect, "dom=" + rows + " expect=" + expect);
      } else {
        const empty = await page.evaluate(() => !!document.querySelector("#homeContinueList .empty"));
        ok("home:续播-无数据时显示空态", empty && rows === 0, "rows=" + rows);
      }
    }
  }
];
