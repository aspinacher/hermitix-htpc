// specs/learn.mjs — 学习域功能点：课程列表卡（LMS）/ 卡组列表
import { nav } from "../lib.mjs";

export const points = [
  {
    name: "learn:课程列表卡",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#learn", "#learnSubnav");
      // LMS「课程」子导航按钮由 view-lms.js 加载期动态生成（#learnSubnavLms）
      await page.waitForSelector("#learnSubnavLms", { timeout: 8000 });
      const m = net.mark();
      await page.click("#learnSubnavLms");
      await page.waitForSelector("#learnLms:not(.hide)", { timeout: 5000 });
      const resp = await net.wait(/\/api\/learn\/courses/, 10000, m);
      ok("learn:课程-GET /api/learn/courses 200", !!resp && resp.status === 200, resp ? "HTTP " + resp.status : "no response");
      // 卡片判据只认真实卡片出现（空态可见可能是列表 reset 瞬态）；无卡时才认空态
      const gotCards = await page.waitForFunction(() => document.querySelectorAll("#lmsList .card").length > 0, { timeout: 10000 }).then(() => true).catch(() => false);
      const st = await page.evaluate(() => ({
        cards: document.querySelectorAll("#lmsList .card").length,
        empty: !!document.querySelector("#lmsList .empty")
      }));
      if (gotCards && st.cards > 0) {
        const title = await page.evaluate(() => (document.querySelector("#lmsList .card b") || {}).textContent || "");
        ok("learn:课程-课程卡渲染（含标题）", title.trim().length > 0, "cards=" + st.cards + " title=" + title.slice(0, 30));
      } else {
        ok("learn:课程-无课程时空态", st.empty, "no cards, no empty");
      }
    }
  },
  {
    name: "learn:卡组列表",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#learn");
      const m = net.mark();
      await page.click("#learnSubnav button[data-view='manage']");
      await page.waitForSelector("#learnManage:not(.hide)", { timeout: 5000 });
      const resp = await net.wait(/\/api\/learn\/decks/, 10000, m);
      ok("learn:卡组-GET /api/learn/decks 200", !!resp && resp.status === 200, resp ? "HTTP " + resp.status : "no response");
      // 行渲染判据只认真实行出现（空态可见可能是列表 reset 瞬态）；无行时才认空态
      const gotRows = await page.waitForFunction(() => document.querySelectorAll("#deckTable tbody tr").length > 0, { timeout: 10000 }).then(() => true).catch(() => false);
      const rows = await page.evaluate(() => document.querySelectorAll("#deckTable tbody tr").length);
      const emptyShown = await page.evaluate(() => !!document.querySelector("#deckEmpty:not(.hide)"));
      ok("learn:卡组-卡组行渲染", gotRows ? rows > 0 : (emptyShown && rows === 0), "rows=" + rows + " empty=" + emptyShown);
    }
  }
];
