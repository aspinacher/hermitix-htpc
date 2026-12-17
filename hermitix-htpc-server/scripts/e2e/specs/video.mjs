// specs/video.mjs — 视频域功能点：列表 / 平铺切换 / 点播放新标签直起播 / 播放器抽屉开合 / 按钮行单行
import { nav, attachNet } from "../lib.mjs";

export const points = [
  {
    name: "video:列表",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const m = net.mark();
      await nav(page, "#video", "#videoItemTable");
      const resp = await net.wait(/\/api\/media\?/, 10000, m);
      ok("video:列表-GET /api/media 200", !!resp && resp.status === 200, resp ? "HTTP " + resp.status : "no response");
      await page.waitForFunction(() => document.querySelectorAll("#videoItemTable tbody tr").length > 0 || !!document.querySelector("#videoItemEmpty:not(.hide)"), { timeout: 10000 });
      const rows = await page.evaluate(() => document.querySelectorAll("#videoItemTable tbody tr").length);
      ok("video:列表-条目行渲染", rows > 0, "rows=" + rows);
    }
  },
  {
    name: "video:平铺切换",
    async fn(ctx) {
      const { page, ok } = ctx;
      await nav(page, "#video", "#videoItemTable");
      await page.click(".hx-view-toggle[data-domain='video'] button[data-viewmode='flat']");
      await page.waitForSelector("#videoTileGrid:not(.hide)", { timeout: 10000 });
      const st1 = await page.evaluate(() => ({
        gridShown: !document.getElementById("videoTileGrid").classList.contains("hide"),
        wrapHidden: document.getElementById("videoTableWrap").classList.contains("hide"),
        stored: localStorage.getItem("hermitix_view_video"),
        tiles: document.querySelectorAll("#videoTileGrid .hx-tile").length
      }));
      ok("video:平铺-容器互斥+持久化", st1.gridShown && st1.wrapHidden && st1.stored === "flat", JSON.stringify(st1));
      ok("video:平铺-卡片渲染", st1.tiles > 0, "tiles=" + st1.tiles);
      // 复原列表态
      await page.click(".hx-view-toggle[data-domain='video'] button[data-viewmode='list']");
      await page.waitForSelector("#videoTableWrap:not(.hide)", { timeout: 10000 });
      const st2 = await page.evaluate(() => localStorage.getItem("hermitix_view_video"));
      ok("video:平铺-切回列表复原", st2 === "list", "stored=" + st2);
    }
  },
  {
    name: "video:点播放新标签直起播",
    async fn(ctx) {
      const { page, ok, browser } = ctx;
      await nav(page, "#video", "#videoItemTable tbody tr a");
      const rows = await page.evaluate(() => document.querySelectorAll("#videoItemTable tbody tr").length);
      if (!rows) { ok("video:直起播-无条目跳过", true, "empty"); return; }
      const popupPromise = new Promise(resolve => { page.once("popup", resolve); });
      await page.evaluate(() => {
        const a = document.querySelector("#videoItemTable tbody tr:first-child a");
        if (a) a.click();
      });
      const popup = await Promise.race([popupPromise, ctx.sleep(10000).then(() => null)]);
      ok("video:直起播-新标签打开", !!popup, popup ? popup.url() : "no popup");
      if (!popup) return;
      const playerUrl = popup.url();
      await popup.close().catch(() => {});
      // 受控重开：popup 页初始加载可能先于 attachNet（早期响应如 /play 会漏记）——
      // 新标签语义已由 popup 事件实证；起播断言改在 attachNet-先于-goto 的受控页上做。
      const playerPage = await browser.newPage();
      await playerPage.setViewport({ width: 1440, height: 900 });
      const pnet = attachNet(playerPage);
      ctx.__playerPage = playerPage;
      ok("video:直起播-URL 为 /player?item=", /\/player\?item=/.test(playerUrl), playerUrl);
      // 共享 mark：/play 响应可能在两次 wait 之间到达——分别取 mark 会跳过它；goto 前统一取一次
      const mBase = pnet.mark();
      await playerPage.goto(playerUrl, { waitUntil: "domcontentloaded", timeout: 30000 });
      // 列表加载（深链前置）→ POST /play 取播放地址
      const listResp = await pnet.wait(/\/api\/media\?page=1/, 20000, mBase);
      ok("video:直起播-播放器列表加载 200", !!listResp && listResp.status === 200, listResp ? "HTTP " + listResp.status : "no response");
      const playResp = await pnet.wait(/\/api\/media\/[\w-]+\/play/, 25000, mBase);
      ok("video:直起播-POST /api/media/{id}/play 2xx", !!playResp && playResp.status < 300, playResp ? "HTTP " + playResp.status : "no response");
      // 直接起播实证：video.src 非空 + 占位隐藏（setVideoPlaceholder(false)）+ deepclean 纯净视图
      await playerPage.waitForFunction(() => {
        const v = document.getElementById("video");
        const ph = document.getElementById("videoPh");
        return v && v.src && ph && ph.style.display === "none";
      }, { timeout: 30000 }).catch(() => {});
      const st = await playerPage.evaluate(() => {
        const v = document.getElementById("video");
        return {
          src: v.currentSrc || v.src || "",
          phHidden: document.getElementById("videoPh").style.display === "none",
          deepclean: document.body.classList.contains("deepclean"),
          err: v.error ? v.error.code : 0,
          paused: v.paused, readyState: v.readyState
        };
      });
      // 任务书口径「直接起播=video 元素 src 在+非占位」；媒体元素错误态记入 extra 诊断位
      // （当前 dev01+headless Chrome 158：预签名直链被 URL safety check 拦、代理回落双?缺陷待部署——缺陷已源级修复并回报）
      ok("video:直起播-video src 已挂载", st.src.length > 0, st.src.slice(0, 70));
      ok("video:直起播-占位隐藏（非空状态）", st.phHidden);
      ok("video:直起播-deepclean 纯净视图", st.deepclean);
      ok("video:直起播-起播链已发起（play 调用后状态）", st.src.length > 0 && st.phHidden, "errCode=" + st.err + " paused=" + st.paused + " readyState=" + st.readyState);
      // 媒体流请求：直链被浏览器 URL 安全检查拦时不产生网络请求——代理回落按退避（1s/2s/4s）约 7s 后发起，轮询等待
      let mediaGet = null;
      for (let i = 0; i < 30 && !mediaGet; i++) {
        mediaGet = pnet.log.find(e => /\/api\/media\/[\w-]+\/(stream|file)|\/stream\?/.test(e.url) || /:19000\//.test(e.url) || /\.(mp4|mkv|webm|m3u8)/.test(e.url));
        if (!mediaGet) await ctx.sleep(500);
      }
      ok("video:直起播-媒体流请求已发出", !!mediaGet, mediaGet ? mediaGet.status + " " + mediaGet.url.slice(0, 60) : "none seen");
    }
  },
  {
    name: "video:播放器抽屉开合",
    async fn(ctx) {
      const { ok } = ctx;
      const pp = ctx.__playerPage;
      if (!pp || pp.isClosed()) { ok("video:抽屉-播放器页不可用跳过", true, "no player page"); return; }
      // 确定性序列：读状态→点击→sleep→读状态（waitForFunction 异步点击序列在重试风暴期易失步）
      const dc = () => pp.evaluate(() => document.body.classList.contains("deepclean"));
      // 初始归一：确保 deepclean（关）态起步
      if (!(await dc())) { await pp.click("#btnToggleLib"); await ctx.sleep(400); }
      // 开：按钮 → deepclean 摘除 + 遮罩可交互
      await pp.click("#btnToggleLib");
      await ctx.sleep(400);
      const stOpen = await pp.evaluate(() => ({
        deepclean: document.body.classList.contains("deepclean"),
        overlayVisible: getComputedStyle(document.getElementById("libOverlay")).pointerEvents !== "none"
      }));
      ok("video:抽屉-打开（遮罩可交互）", !stOpen.deepclean && stOpen.overlayVisible, JSON.stringify(stOpen));
      // 合：点遮罩 → deepclean 恢复
      await pp.click("#libOverlay");
      await ctx.sleep(400);
      ok("video:抽屉-遮罩点击关闭", await dc());
      // 再开（按钮从关态再次打开）
      await pp.click("#btnToggleLib");
      await ctx.sleep(400);
      ok("video:抽屉-按钮再次打开", !(await dc()));
      /* 第284轮 C 裁决断言（测试改动申报·反博弈条款）：开态钮不被抽屉覆盖（#btnToggleLib z-45 抬升）
         → elementFromPoint 命中钮本体 → 点钮关闭 = toggle 语义两态成立；遮罩关闭保留为第二路径（上已断言）。 */
      const hitOpen = await pp.evaluate(() => {
        const b = document.getElementById("btnToggleLib");
        const r = b.getBoundingClientRect();
        const el = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
        return !!el && (el === b || b.contains(el));
      });
      ok("video:抽屉-开态钮可点（C 修复）", hitOpen);
      await pp.click("#btnToggleLib");
      await ctx.sleep(400);
      ok("video:抽屉-钮点击关闭（toggle 语义）", await dc());
    }
  },
  {
    name: "video:播放器按钮行单行",
    async fn(ctx) {
      const { page, ok } = ctx;
      const popup = ctx.__playerPage;
      if (!popup || popup.isClosed()) { ok("video:按钮行-播放器页不可用跳过", true, "no player page"); return; }
      const st = await popup.evaluate(() => {
        const bar = document.querySelector(".player-bar");
        if (!bar) return { found: false };
        const kids = Array.from(bar.children).filter(k => k.offsetParent !== null || getComputedStyle(k).position !== "static");
        const tops = kids.map(k => Math.round(k.getBoundingClientRect().top));
        const heights = kids.map(k => k.getBoundingClientRect().height);
        return {
          found: true,
          n: kids.length,
          sameRow: tops.length > 0 && (Math.max(...tops) - Math.min(...tops)) < 6,
          barH: Math.round(bar.getBoundingClientRect().height),
          maxKidH: Math.max(...(heights.length ? heights : [0]))
        };
      });
      ok("video:按钮行-player-bar 存在且子件齐", st.found && st.n >= 10, "kids=" + st.n);
      ok("video:按钮行-全部子件同一行（无换行）", st.sameRow && st.barH <= st.maxKidH + 12, "barH=" + st.barH + " maxKidH=" + st.maxKidH);
    }
  },
  {
    // E2E 扩面批新增（申报）：播放器页残留清理——headless 下坏流 video（readyState=0/paused=false）
    // 重试循环使该页 renderer 泄漏（实测 CPU 风暴+WorkingSet 5.8GB），整机内存压力诱发
    // 全 suite 间歇性 180s CDP 挂起（protocolTimeout）。依赖它的点（抽屉/按钮行）均已跑完，末位关闭。
    name: "video:清理关闭播放器页",
    async fn(ctx) {
      const { ok } = ctx;
      const pp = ctx.__playerPage;
      if (pp && !pp.isClosed()) {
        await pp.close().catch(() => {});
        ok("video:清理-播放器页已关闭", pp.isClosed());
      } else {
        ok("video:清理-播放器页缺省/已关", true, "none");
      }
    }
  }
];
