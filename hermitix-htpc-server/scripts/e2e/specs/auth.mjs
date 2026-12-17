// specs/auth.mjs — 认证功能点：登出 / 错误密码报错不静默 / 登录成功
// 顺序即依赖：登出（从已登录态）→ 错误密码（登录页上试错）→ 登录成功（恢复会话供后续 spec 使用）。
import { nav, apiCall, logout, fillLoginForm, USER, PASS } from "../lib.mjs";

export const points = [
  {
    name: "auth:登出",
    async fn(ctx) {
      const { page, ok } = ctx;
      await nav(page, "#photos", "#albumTreeBody");
      await logout(page);
      // DOM 证：登录视图可见 + 顶栏徽标隐藏 + body 去 authed
      const dom = await page.evaluate(() => ({
        loginVisible: !document.querySelector("#view-login").classList.contains("hide"),
        badgeHidden: document.querySelector("#userBadge").classList.contains("hide"),
        authed: document.body.classList.contains("authed"),
        tokenGone: !localStorage.getItem("hermitix_token") && !localStorage.getItem("hermitix.token")
      }));
      ok("auth:登出-视图回到登录页", dom.loginVisible);
      ok("auth:登出-徽标隐藏且会话清除", dom.badgeHidden && !dom.authed && dom.tokenGone);
      // 网络证：无 token 直接打受保护端点 → 401（会话确已失效，非仅界面切换）
      const r = await apiCall(page, "GET", "/api/vision/albums");
      ok("auth:登出-受保护端点 401", r.status === 401, "HTTP " + r.status);
    }
  },
  {
    name: "auth:错误密码报错不静默",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await page.waitForSelector("#view-login:not(.hide)", { timeout: 10000 });
      await fillLoginForm(page, USER, "wrong-password-" + Date.now());
      const m = net.mark();
      await page.click("#loginForm button");
      const resp = await net.wait(/\/api\/auth\/login/, 10000, m);
      ok("auth:错误密码-POST /api/auth/login 401", !!resp && resp.status === 401, resp ? "HTTP " + resp.status : "no response");
      // DOM 证：报错文案落在 #loginMsg（含状态码），登录页保持可见——不静默
      await page.waitForFunction(() => document.querySelector("#loginMsg").textContent.trim().length > 0, { timeout: 5000 });
      const msg = await page.$eval("#loginMsg", el => el.textContent.trim());
      ok("auth:错误密码-报错文案可见", msg.length > 0 && /401|失败|错误|密码/i.test(msg), msg.slice(0, 80));
      const stillLogin = await page.evaluate(() => !document.querySelector("#view-login").classList.contains("hide"));
      ok("auth:错误密码-停留在登录页", stillLogin);
    }
  },
  {
    name: "auth:登录成功",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await fillLoginForm(page, USER, PASS);
      const m = net.mark();
      await page.click("#loginForm button");
      const resp = await net.wait(/\/api\/auth\/login/, 10000, m);
      ok("auth:登录成功-POST /api/auth/login 200", !!resp && resp.status === 200, resp ? "HTTP " + resp.status : "no response");
      await page.waitForFunction(() => { const v = document.querySelector("#view-login"); return v && v.classList.contains("hide"); }, { timeout: 15000 });
      const dom = await page.evaluate(() => ({
        authed: document.body.classList.contains("authed"),
        token: !!(localStorage.getItem("hermitix_token") || localStorage.getItem("hermitix.token")),
        view: Array.from(document.querySelectorAll("section[id^=view-]")).filter(s => !s.classList.contains("hide")).map(s => s.id)
      }));
      ok("auth:登录成功-view-login 隐藏且会话建立", dom.authed && dom.token && dom.view.length === 1, dom.view.join(","));
    }
  }
];
