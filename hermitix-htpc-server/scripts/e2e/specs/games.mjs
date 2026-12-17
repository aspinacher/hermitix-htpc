// specs/games.mjs — 游戏域功能点：库墙渲染
import { nav } from "../lib.mjs";

export const points = [
  {
    name: "games:库墙渲染",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const m = net.mark();
      await nav(page, "#games", "#gameLibWall");
      const resp = await net.wait(/\/api\/games/, 10000, m);
      ok("games:库墙-GET /api/games 200", !!resp && resp.status === 200, resp ? "HTTP " + resp.status : "no response");
      // 卡片判据只认真实卡片出现（空态可见可能是列表 reset 瞬态）；无卡时才认空态
      const gotCards = await page.waitForFunction(() => document.querySelectorAll("#gameLibWall .game-card").length > 0, { timeout: 10000 }).then(() => true).catch(() => false);
      const st = await page.evaluate(() => ({
        cards: document.querySelectorAll("#gameLibWall .game-card").length,
        count: (document.getElementById("gameLibCount") || {}).textContent || "",
        empty: !!document.querySelector("#gameLibEmpty:not(.hide)")
      }));
      if (gotCards && st.cards > 0) {
        ok("games:库墙-游戏卡渲染+计数文案", /\d/.test(st.count), "cards=" + st.cards + " count=" + st.count.slice(0, 30));
      } else {
        ok("games:库墙-无游戏时空态", st.empty, "cards=0 no empty");
      }
    }
  }
];
