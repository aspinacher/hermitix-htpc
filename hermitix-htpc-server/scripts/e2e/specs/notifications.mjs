// specs/notifications.mjs — 通知中心功能点：面板开 / 标记已读（无未读时按钮态合理）
import { nav, apiCall } from "../lib.mjs";

export const points = [
  {
    name: "notifications:面板开",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#home");
      const m = net.mark();
      await page.click("#notifBtn");
      await page.waitForSelector("#notifMenu:not(.hide)", { timeout: 5000 });
      const resp = await net.wait(/\/api\/notifications/, 10000, m);
      ok("notif:面板-GET /api/notifications 200", !!resp && resp.status === 200, resp ? "HTTP " + resp.status : "no response");
      // 行判据只认真实行出现（空态可见可能是列表加载瞬态）；无行时才认空态
      const gotRows = await page.waitForFunction(() => document.querySelectorAll("#notifMenu .notif-row").length > 0, { timeout: 10000 }).then(() => true).catch(() => false);
      const st = await page.evaluate(() => ({
        rows: document.querySelectorAll("#notifMenu .notif-row").length,
        empty: !!document.querySelector("#notifMenu .empty")
      }));
      ok("notif:面板-通知行渲染（行或空态）", gotRows ? st.rows > 0 : st.empty, "rows=" + st.rows + " empty=" + st.empty);
      // 合：再点铃铛收起
      await page.click("#notifBtn");
      await page.waitForFunction(() => document.getElementById("notifMenu").classList.contains("hide"), { timeout: 5000 });
      ok("notif:面板-再点收起", true);
    }
  },
  {
    name: "notifications:标记已读",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const uc = await apiCall(page, "GET", "/api/notifications/unread-count");
      const unread = (uc.data && uc.data.data && uc.data.data.unreadCount != null) ? uc.data.data.unreadCount
        : (uc.data && uc.data.unreadCount != null) ? uc.data.unreadCount : -1;
      ok("notif:已读-unread-count 接口 200", uc.status === 200 && unread >= 0, "HTTP " + uc.status + " unread=" + unread);
      await nav(page, "#home");
      await page.click("#notifBtn");
      await page.waitForSelector("#notifMenu:not(.hide)", { timeout: 5000 });
      await page.waitForFunction(() => document.querySelectorAll("#notifMenu .notif-row").length > 0 || !!document.querySelector("#notifMenu .empty"), { timeout: 10000 });
      if (unread > 0) {
        // 勾「仅看未读」确保未读行在首页内
        const hasUnreadRow = await page.evaluate(() => {
          const cb = document.querySelector("#notifMenu .notif-unread input[type=checkbox]");
          if (cb && !cb.checked) { cb.click(); return true; }
          return !!document.querySelector("#notifMenu .notif-row.unread");
        });
        if (hasUnreadRow) await page.waitForFunction(() => document.querySelector("#notifMenu .notif-row.unread"), { timeout: 10000 }).catch(() => {});
        const mr = net.mark();
        const clicked = await page.evaluate(() => {
          const row = document.querySelector("#notifMenu .notif-row.unread");
          const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("已读"));
          if (btn) { btn.click(); return true; }
          return false;
        });
        ok("notif:已读-存在未读行及标记按钮", clicked);
        if (clicked) {
          const resp = await net.wait(/\/api\/notifications\/[\w-]+\/read/, 10000, mr);
          ok("notif:已读-POST read 2xx", !!resp && resp.status < 300, resp ? "HTTP " + resp.status : "no response");
          // 断言锚=未读总数减 1（未读很多时「未读行消失」不成立——标记单条后面板仍载其他未读）
          const ucOf = (u) => (u && u.data && u.data.data && u.data.data.unreadCount != null) ? u.data.data.unreadCount
            : (u && u.data && u.data.unreadCount != null) ? u.data.unreadCount : -1;
          let after = -1;
          for (let i = 0; i < 16 && after !== unread - 1; i++) {
            await ctx.sleep(500);
            after = ucOf(await apiCall(page, "GET", "/api/notifications/unread-count"));
          }
          ok("notif:已读-标记后未读数减 1", after === unread - 1, "before=" + unread + " after=" + after);
          // DOM 证：铃铛徽标同步为新未读数（notifMarkRead 成功后 refreshNotifBadge；>99 显示 99+ 封顶）
          const badgeExpect = after > 99 ? "99+" : String(after);
          await page.waitForFunction((n) => { const b = document.getElementById("notifBadge"); return b && !b.classList.contains("hide") && b.textContent === n; }, { timeout: 8000 }, badgeExpect).catch(() => {});
          const badge = await page.evaluate(() => (document.getElementById("notifBadge") || {}).textContent || "");
          ok("notif:已读-徽标与服务端未读数一致", badge === badgeExpect, "badge=" + badge + " expect=" + badgeExpect);
        }
      } else {
        // 无未读：按钮态合理——无未读行、无徽标（或徽标 0 隐藏）
        const st = await page.evaluate(() => ({
          unreadRows: document.querySelectorAll("#notifMenu .notif-row.unread").length,
          badgeHidden: document.getElementById("notifBadge").classList.contains("hide")
        }));
        ok("notif:已读-无未读时行态合理", st.unreadRows === 0, JSON.stringify(st));
        ok("notif:已读-无未读时徽标隐藏", st.badgeHidden);
      }
      await page.click("#notifBtn").catch(() => {});
    }
  },
  {
    name: "notifications:顶栏dropdown-Esc关闭",
    /* D8-5 修复批新增（申报）：域/用户/通知三 dropdown——Esc 关闭+aria-expanded 复位+焦点回触发钮；
     * 既有「面板开」点的再点收起契约零改动。 */
    async fn(ctx) {
      const { page, ok } = ctx;
      await nav(page, "#home");
      for (const [btnId, menuId] of [["domainBtn", "domainMenu"], ["userBtn", "userMenu"], ["notifBtn", "notifMenu"]]) {
        await page.click("#" + btnId);
        await page.waitForSelector("#" + menuId + ":not(.hide)", { timeout: 5000 });
        await page.keyboard.press("Escape");
        await page.waitForFunction((m) => document.getElementById(m).classList.contains("hide"), { timeout: 5000 }, menuId).catch(() => {});
        const st = await page.evaluate((pair) => {
          const menu = document.getElementById(pair[1]);
          const btn = document.getElementById(pair[0]);
          return { closed: menu.classList.contains("hide"), aria: btn.getAttribute("aria-expanded"), focus: document.activeElement === btn };
        }, [btnId, menuId]);
        ok("notif:Esc-" + menuId + " 隐藏+aria复位+焦点回位", st.closed && st.aria === "false" && st.focus, JSON.stringify(st));
      }
    }
  }
];
