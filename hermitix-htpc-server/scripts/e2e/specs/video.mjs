// specs/video.mjs — 视频域功能点：列表 / 平铺切换 / 点播放新标签直起播 / 播放器抽屉开合 / 按钮行单行
//
/* ===== 本轮（播放器 QQ影音风格重设计）测试改动申报（R0 逐条）=====
 * ① 点「video:播放器按钮行单行」断言口径调整（实现重构，行为契约保留）：
 *    .player-bar 由控制条下方单行按钮排（11 同高子件）改为底部悬浮控制条（10 混合高度子件，
 *    align-items:center）。a) 子件数阈值 n>=10 保留；b)「同一行」判据由「子件 top 差<6」改为
 *    「子件垂直中心差<8」——混合高度下 top 必然不同，中心对齐=无换行的等价判据；
 *    c) barH 容差 +12→+26（悬浮层含内边距 10/12；子件高度契约不变）。
 * ② 新增 5 点（任务书验证口径①-⑤）：右键菜单屏蔽+自绘 / 菜单项接线 / 双击全屏+单击播暂 /
 *    自动隐藏 / ≡钮开菜单+视口夹紧。全部在 ctx.__playerPage（深链受控页）上跑。
 * ③ 既有 4 点（列表/平铺/直起播/抽屉开合）与末位清理点零改动——id 与行为契约保留
 *    （#video/#videoPh/#libOverlay/#btnToggleLib/deepclean）。抽屉点开态钮可点断言改由
 *    几何实现支撑：#libOverlay 下缘让出控制条高度（CSS --bar-zone），替代第284轮 z-45 抬升。
 */
/* ===== D8-1 修复批测试改动申报（R0 逐条）=====
 * 新增 1 点「video:海报点击新标签直起播」：列表海报（.vpost）点击=起播（深链 /player?item= 新标签，
 * 与行末「播放」链接同语义）+ cursor:pointer 断言；插入在末位清理点之前。
 * 既有全部点（含「点播放新标签直起播」行末链接契约）零改动。
 */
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
      ok("video:直起播-video src 已挂载", st.src.length > 0, st.src.slice(0, 70));
      ok("video:直起播-占位隐藏（非空状态）", st.phHidden);
      ok("video:直起播-deepclean 纯净视图", st.deepclean);
      ok("video:直起播-起播链已发起（play 调用后状态）", st.src.length > 0 && st.phHidden, "errCode=" + st.err + " paused=" + st.paused + " readyState=" + st.readyState);
      // 媒体流请求：直链被浏览器 URL 安全检查拦时不产生网络请求——代理回落轮询等待
      let mediaGet = null;
      for (let i = 0; i < 30 && !mediaGet; i++) {
        mediaGet = pnet.log.find(e => /\/api\/media\/[\w-]+\/(stream|file)|\/stream\?/.test(e.url) || /:19000\//.test(e.url) || /\.(mp4|mkv|webm|m3u8)/.test(e.url));
        if (!mediaGet) await ctx.sleep(500);
      }
      ok("video:直起播-媒体流请求已发出", !!mediaGet, mediaGet ? mediaGet.status + " " + mediaGet.url.slice(0, 60) : "none seen");
    }
  },  {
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
      /* 第284轮 C 裁决断言保留（本轮支撑方式变化，见文件头申报③）：开态钮不被抽屉/遮罩覆盖
         → elementFromPoint 命中钮本体 → 点钮关闭 = toggle 语义两态成立；遮罩关闭保留为第二路径。 */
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
      /* 本轮申报①：悬浮控制条混合高度子件——「同一行」判据=垂直中心对齐；容差见文件头 */
      const st = await popup.evaluate(() => {
        const bar = document.querySelector(".player-bar");
        if (!bar) return { found: false };
        const kids = Array.from(bar.children).filter(k => k.offsetParent !== null || getComputedStyle(k).position !== "static");
        const rects = kids.map(k => k.getBoundingClientRect());
        const centers = rects.map(r => r.top + r.height / 2);
        return {
          found: true,
          n: kids.length,
          sameRow: centers.length > 0 && (Math.max(...centers) - Math.min(...centers)) < 8,
          barH: Math.round(bar.getBoundingClientRect().height),
          maxKidH: Math.max(...(rects.length ? rects.map(r => r.height) : [0]))
        };
      });
      ok("video:按钮行-player-bar 存在且子件齐", st.found && st.n >= 10, "kids=" + st.n);
      ok("video:按钮行-全部子件同一行（无换行）", st.sameRow && st.barH <= st.maxKidH + 26, "barH=" + st.barH + " maxKidH=" + st.maxKidH);
    }
  },
  {
    // ===== 本轮新增①（任务书验证口径①）：contextmenu 屏蔽 + 自绘菜单（含菜单项清单断言） =====
    name: "video:右键菜单屏蔽+自绘",
    async fn(ctx) {
      const { ok } = ctx;
      const pp = ctx.__playerPage;
      if (!pp || pp.isClosed()) { ok("video:右键菜单-播放器页不可用跳过", true, "no player page"); return; }
      // 归一：关抽屉、关菜单（深链页此时为纯净播放态）
      await pp.evaluate(() => {
        if (window.PM && PM.close) PM.close();
        document.body.classList.add("deepclean");
      });
      await ctx.sleep(120);
      // contextmenu preventDefault：cancelable 事件派发后 defaultPrevented 必须为真（浏览器菜单零出现）
      const prevented = await pp.evaluate(() => {
        const ev = new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 420, clientY: 300 });
        document.getElementById("video").dispatchEvent(ev);
        return ev.defaultPrevented;
      });
      ok("video:右键菜单-contextmenu preventDefault", prevented === true, "defaultPrevented=" + prevented);
      await ctx.sleep(150);
      const menu = await pp.evaluate(() => {
        const m = document.querySelector(".pm-root");
        if (!m) return { found: false };
        const r = m.getBoundingClientRect();
        return {
          found: true,
          labels: Array.prototype.map.call(m.querySelectorAll(":scope > .pm-item .pm-label"), e => e.textContent),
          inViewport: r.left >= 0 && r.top >= 0 && r.right <= window.innerWidth && r.bottom <= window.innerHeight
        };
      });
      ok("video:右键菜单-自绘菜单出现", menu.found);
      const need = ["声音", "画面", "字幕", "音轨", "片头片尾", "倍速", "影院模式", "播完自动连播", "下载", "媒体库", "返回"];
      const missing = menu.found ? need.filter(n => !menu.labels.some(l => l.indexOf(n) >= 0)) : need;
      ok("video:右键菜单-菜单项清单齐全", menu.found && missing.length === 0, missing.length ? "missing=" + missing.join(",") : "labels=" + JSON.stringify(menu.labels));
      ok("video:右键菜单-首项播放/暂停", menu.found && /^(播放|暂停)$/.test(menu.labels[0] || ""), (menu.labels || [])[0] || "");
      ok("video:右键菜单-菜单在视口内", menu.found && menu.inViewport);
      // Esc 关闭
      await pp.keyboard.press("Escape");
      await ctx.sleep(120);
      ok("video:右键菜单-Esc 关闭", await pp.evaluate(() => !document.querySelector(".pm-root")));
    }
  },
  {
    // ===== 本轮新增②（任务书验证口径②）：菜单项接线——倍速/字幕面板/勾选态 =====
    name: "video:菜单项接线",
    async fn(ctx) {
      const { ok } = ctx;
      const pp = ctx.__playerPage;
      if (!pp || pp.isClosed()) { ok("video:菜单接线-播放器页不可用跳过", true, "no player page"); return; }
      await pp.click("#btnMenu");
      await ctx.sleep(150);
      ok("video:菜单接线-≡钮开菜单", await pp.evaluate(() => !!document.querySelector(".pm-root")));
      // 倍速：点父项展开子菜单 → 点 1.5x → playbackRate 落地 + 持久化 + 选后关闭
      const rateRes = await pp.evaluate(() => {
        const root = document.querySelector(".pm-root");
        if (!root) return { err: "no root" };
        const row = Array.from(root.querySelectorAll(":scope > .pm-item")).find(r => (r.querySelector(".pm-label") || {}).textContent === "倍速");
        if (!row) return { err: "no rate row" };
        row.click();
        const sub = document.querySelector(".pm-sub");
        if (!sub) return { err: "no submenu" };
        const labels = Array.from(sub.querySelectorAll(":scope > .pm-item .pm-label")).map(e => e.textContent);
        const item = Array.from(sub.querySelectorAll(":scope > .pm-item")).find(r => (r.querySelector(".pm-label") || {}).textContent === "1.5x");
        if (!item) return { err: "no 1.5x item", labels };
        item.click();
        return { ok: true, labels };
      });
      ok("video:菜单接线-倍速子菜单 6 档", rateRes.ok === true && rateRes.labels.length === 6, JSON.stringify(rateRes).slice(0, 220));
      await ctx.sleep(200);
      const stRate = await pp.evaluate(() => ({
        rate: document.getElementById("video").playbackRate,
        stored: localStorage.getItem("hermitix.rate"),
        selRate: document.getElementById("selRate").value,
        menuClosed: !document.querySelector(".pm-root")
      }));
      ok("video:菜单接线-倍速设 playbackRate", stRate.rate === 1.5 && stRate.selRate === "1.5", JSON.stringify(stRate));
      ok("video:菜单接线-倍速持久化+选后关闭", stRate.stored === "1.5" && stRate.menuClosed);
      // 字幕项 → 字幕面板开（接既有 togglePanel/subPanel）
      await pp.click("#btnMenu");
      await ctx.sleep(150);
      const subRes = await pp.evaluate(() => {
        const root = document.querySelector(".pm-root");
        if (!root) return { err: "no root" };
        const row = Array.from(root.querySelectorAll(":scope > .pm-item")).find(r => (r.querySelector(".pm-label") || {}).textContent === "字幕");
        if (!row) return { err: "no sub row" };
        row.click();
        const sub = document.querySelector(".pm-sub");
        if (!sub) return { err: "no submenu" };
        const labels = Array.from(sub.querySelectorAll(":scope > .pm-item .pm-label")).map(e => e.textContent);
        const item = Array.from(sub.querySelectorAll(":scope > .pm-item")).find(r => (r.querySelector(".pm-label") || {}).textContent.indexOf("字幕面板") >= 0);
        if (!item) return { err: "no panel item", labels };
        item.click();
        return { ok: true, labels };
      });
      ok("video:菜单接线-字幕子菜单含面板项", subRes.ok === true, JSON.stringify(subRes).slice(0, 220));
      await ctx.sleep(250);
      ok("video:菜单接线-字幕项开字幕面板", await pp.evaluate(() => document.getElementById("subPanel").classList.contains("open")));
      // 复原：关面板（既有 btnSubs toggle 路径）
      await pp.evaluate(() => { const b = document.getElementById("btnSubs"); if (b) b.click(); });
      await ctx.sleep(150);
      // 勾选态：播完自动连播——点击翻转 + 重开菜单 ✓ 同步
      const chkRes = await pp.evaluate(async () => {
        const before = document.getElementById("chkAutoNext").checked;
        document.getElementById("btnMenu").click();
        await new Promise(r => setTimeout(r, 120));
        const root = document.querySelector(".pm-root");
        const row = root && Array.from(root.querySelectorAll(":scope > .pm-item")).find(r => (r.querySelector(".pm-label") || {}).textContent === "播完自动连播");
        if (!row) return { err: "no row" };
        row.click();
        await new Promise(r => setTimeout(r, 120));
        const after = document.getElementById("chkAutoNext").checked;
        document.getElementById("btnMenu").click();
        await new Promise(r => setTimeout(r, 120));
        const root2 = document.querySelector(".pm-root");
        const row2 = root2 && Array.from(root2.querySelectorAll(":scope > .pm-item")).find(r => (r.querySelector(".pm-label") || {}).textContent === "播完自动连播");
        const chkMark = row2 ? ((row2.querySelector(".pm-chk") || {}).textContent || "").trim() : "";
        if (window.PM && PM.close) PM.close();
        return { before, after, chkMark };
      });
      ok("video:菜单接线-连播勾选翻转+✓同步", chkRes.before !== undefined && chkRes.after === !chkRes.before && chkRes.chkMark === (chkRes.after ? "✓" : ""), JSON.stringify(chkRes));
      // 复原勾选态
      await pp.evaluate(() => { const c = document.getElementById("chkAutoNext"); c.checked = !c.checked; });
    }
  },
  {
    // ===== 本轮新增③（任务书验证口径③）：双击全屏（headless 实测；不可行给替代断言）+ 单击播暂 =====
    name: "video:双击全屏+单击播暂",
    async fn(ctx) {
      const { ok } = ctx;
      const pp = ctx.__playerPage;
      if (!pp || pp.isClosed()) { ok("video:双击-播放器页不可用跳过", true, "no player page"); return; }
      await pp.evaluate(() => { if (window.PM && PM.close) PM.close(); });
      const before = await pp.evaluate(() => ({ clicks: PM.stats.clicks, dbl: PM.stats.dblclicks, toggles: PM.stats.toggles }));
      const box = await pp.evaluate(() => {
        const r = document.getElementById("video").getBoundingClientRect();
        return { cx: Math.round(r.left + r.width / 2), cy: Math.round(r.top + r.height / 2) };
      });
      // 单击（250ms 消歧后=播放/暂停）
      await pp.mouse.click(box.cx, box.cy);
      await ctx.sleep(420);
      const afterClick = await pp.evaluate(() => ({ clicks: PM.stats.clicks, toggles: PM.stats.toggles }));
      ok("video:双击-单击识别为播放/暂停意图", afterClick.clicks > before.clicks && afterClick.toggles > before.toggles, JSON.stringify({ before, afterClick }));
      // 双击（QQ影音：全屏切换）——真实鼠标事件（含用户激活）
      await pp.mouse.click(box.cx, box.cy, { clickCount: 2 });
      await ctx.sleep(700);
      const st = await pp.evaluate(() => ({
        dbl: PM.stats.dblclicks,
        fs: !!(document.fullscreenElement || document.webkitFullscreenElement),
        fsEl: (document.fullscreenElement || document.webkitFullscreenElement || {}).id || ""
      }));
      ok("video:双击-dblclick 处理已执行", st.dbl > before.dbl, "dbl=" + st.dbl + " before=" + before.dbl);
      if (st.fs) {
        ok("video:双击-进入全屏影院", st.fsEl === "theaterWrap", st.fsEl);
        /* 退出双路径（本轮申报）：① Esc（浏览器原生快捷键——headless 无浏览器 UI 层，可能不生效）；
           ② 页内 theaterExit 钮（产品内退出契约，:fullscreen CSS 使其仅全屏态可见）。
           先试 Esc；未退出则走 theaterExit，extra 记录实际生效路径。 */
        await pp.keyboard.press("Escape");
        await ctx.sleep(450);
        let exited = await pp.evaluate(() => !(document.fullscreenElement || document.webkitFullscreenElement));
        let path = "Escape";
        if (!exited) {
          const btnVisible = await pp.evaluate(() => {
            const b = document.getElementById("theaterExit");
            return !!b && getComputedStyle(b).display !== "none";
          });
          ok("video:双击-全屏态影院退出钮可见", btnVisible);
          await pp.click("#theaterExit");
          await ctx.sleep(450);
          exited = await pp.evaluate(() => !(document.fullscreenElement || document.webkitFullscreenElement));
          path = "theaterExit";
        }
        ok("video:双击-退出全屏（" + path + " 路径生效）", exited, "path=" + path);
      } else {
        // headless 全屏请求被拒时的替代断言（申报）：处理已执行（dbl 计数+无未捕获异常）；
        // 全屏行为契约由 syncTheaterState/fullscreenchange 既有链承接，部署后 headed 可复核
        ok("video:双击-headless 全屏不可用（替代断言：处理已执行）", true, "fullscreen rejected in headless; handler ran, no crash");
      }
    }
  },
  {
    // ===== 本轮新增④（任务书验证口径④）：自动隐藏（静止隐藏 / mousemove 恢复 / 暂停不隐藏） =====
    name: "video:自动隐藏",
    async fn(ctx) {
      const { ok } = ctx;
      const pp = ctx.__playerPage;
      if (!pp || pp.isClosed()) { ok("video:自动隐藏-播放器页不可用跳过", true, "no player page"); return; }
      // 前置归一：deepclean（关抽屉）、无菜单、无面板——隐藏谓词的全部排除项清零
      await pp.evaluate(() => {
        if (window.PM && PM.close) PM.close();
        document.body.classList.add("deepclean");
        Array.from(document.querySelectorAll(".player-panel.open")).forEach(p => p.classList.remove("open"));
      });
      // 播放分支：未播放则尝试 play()；headless 媒体流不可用时 stub paused/readyState（申报）——
      // 控制器逻辑（谓词/计时器/恢复）全真实，仅媒体状态位为桩；真实播放环境下走真值分支
      const branch = await pp.evaluate(async () => {
        const v = document.getElementById("video");
        if (v.paused) { const p = v.play(); if (p && p.catch) p.catch(() => {}); }
        await new Promise(r => setTimeout(r, 1200));
        if (!v.paused && v.readyState >= 2) return { stub: false };
        Object.defineProperty(v, "paused", { configurable: true, get: () => false });
        Object.defineProperty(v, "readyState", { configurable: true, get: () => 3 });
        return { stub: true, note: "headless media not playing; paused/readyState stubbed" };
      });
      // mousemove → 可见（wakeUI）
      await pp.mouse.move(700, 400);
      await ctx.sleep(150);
      const shown = await pp.evaluate(() => ({
        idle: document.body.classList.contains("ui-idle"),
        barPE: getComputedStyle(document.querySelector(".player-bar")).pointerEvents
      }));
      ok("video:自动隐藏-mousemove 后可见", !shown.idle && shown.barPE !== "none", JSON.stringify(shown));
      // 静止 3.4s（> idleMs 3s + 过渡 .25s）→ 顶/底条+光标隐藏
      await ctx.sleep(3400);
      const hidden = await pp.evaluate(() => ({
        idle: document.body.classList.contains("ui-idle"),
        barPE: getComputedStyle(document.querySelector(".player-bar")).pointerEvents,
        barOp: getComputedStyle(document.querySelector(".player-bar")).opacity,
        topOp: getComputedStyle(document.querySelector(".float-top")).opacity,
        cursor: getComputedStyle(document.getElementById("theaterWrap")).cursor
      }));
      ok("video:自动隐藏-静止后顶底条+光标隐藏", hidden.idle && hidden.barPE === "none" && hidden.barOp === "0" && hidden.topOp === "0" && hidden.cursor === "none", JSON.stringify(hidden) + (branch.stub ? " [stub]" : ""));
      // mousemove → 恢复
      await pp.mouse.move(720, 420);
      await ctx.sleep(180);
      const restored = await pp.evaluate(() => ({
        idle: document.body.classList.contains("ui-idle"),
        barPE: getComputedStyle(document.querySelector(".player-bar")).pointerEvents
      }));
      ok("video:自动隐藏-mousemove 恢复", !restored.idle && restored.barPE !== "none", JSON.stringify(restored));
      // stub 复原（若用了桩）
      if (branch.stub) {
        await pp.evaluate(() => { const v = document.getElementById("video"); delete v.paused; delete v.readyState; });
      }
      // 负分支：暂停态不隐藏（真实状态；播放中的环境跳过）
      const pausedHold = await pp.evaluate(async () => {
        const v = document.getElementById("video");
        if (!v.paused) return { skipped: true };
        document.body.classList.remove("ui-idle");
        await new Promise(r => setTimeout(r, 3400));
        return { skipped: false, idle: document.body.classList.contains("ui-idle") };
      });
      if (pausedHold.skipped) {
        ok("video:自动隐藏-暂停不隐藏（本环境播放中跳过）", true, "video playing; paused-branch not applicable");
      } else {
        ok("video:自动隐藏-暂停态不隐藏", pausedHold.idle === false);
      }
    }
  },
  {
    // ===== 本轮新增⑤（任务书验证口径⑤）：≡钮开菜单（锚定）+ 右键菜单视口夹紧 =====
    name: "video:≡钮开菜单+视口夹紧",
    async fn(ctx) {
      const { ok } = ctx;
      const pp = ctx.__playerPage;
      if (!pp || pp.isClosed()) { ok("video:≡钮-播放器页不可用跳过", true, "no player page"); return; }
      await pp.evaluate(() => { if (window.PM && PM.close) PM.close(); });
      await pp.click("#btnMenu");
      await ctx.sleep(150);
      const anchored = await pp.evaluate(() => {
        const m = document.querySelector(".pm-root");
        const b = document.getElementById("btnMenu");
        if (!m || !b) return { found: false };
        const mr = m.getBoundingClientRect();
        const br = b.getBoundingClientRect();
        return {
          found: true,
          aboveOrBelow: mr.bottom <= br.top + 2 || mr.top >= br.bottom - 2,
          inViewport: mr.left >= 0 && mr.top >= 0 && mr.right <= window.innerWidth && mr.bottom <= window.innerHeight
        };
      });
      ok("video:≡钮-菜单锚定钮旁（不压钮）", anchored.found && anchored.aboveOrBelow, JSON.stringify(anchored));
      ok("video:≡钮-菜单在视口内", anchored.found && anchored.inViewport);
      // 再点 ≡ → 关闭（toggle）
      await pp.click("#btnMenu");
      await ctx.sleep(150);
      ok("video:≡钮-再点关闭", await pp.evaluate(() => !document.querySelector(".pm-root")));
      // 右下角右键 → 菜单夹紧视口内
      const clampRes = await pp.evaluate(() => {
        const ev = new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: window.innerWidth - 6, clientY: window.innerHeight - 6 });
        document.body.dispatchEvent(ev);
        const m = document.querySelector(".pm-root");
        if (!m) return { found: false };
        const r = m.getBoundingClientRect();
        return {
          found: true,
          inViewport: r.left >= 0 && r.top >= 0 && r.right <= window.innerWidth + 1 && r.bottom <= window.innerHeight + 1,
          right: Math.round(r.right), bottom: Math.round(r.bottom), iw: window.innerWidth, ih: window.innerHeight
        };
      });
      ok("video:≡钮-右下角右键菜单夹紧视口内", clampRes.found && clampRes.inViewport, JSON.stringify(clampRes));
      await pp.evaluate(() => { if (window.PM && PM.close) PM.close(); });
    }
  },
  {
    name: "video:海报点击新标签直起播",
    /* D8-1 修复批新增（文件头申报）：海报=最直觉播放目标；断言=cursor:pointer + 点击后新标签 /player?item= */
    async fn(ctx) {
      const { page, ok } = ctx;
      await nav(page, "#video", "#videoItemTable");
      /* 列表态归一（平铺残留时切回；与「点播放」点同一前置假设） */
      await page.evaluate(() => { const b = document.querySelector(".hx-view-toggle[data-domain='video'] button[data-viewmode='list']"); if (b) b.click(); });
      await page.waitForFunction(() => document.querySelectorAll("#videoItemTable tbody tr .vpost").length > 0 || !!document.querySelector("#videoItemEmpty:not(.hide)"), { timeout: 10000 }).catch(() => {});
      const rows = await page.evaluate(() => document.querySelectorAll("#videoItemTable tbody tr .vpost").length);
      if (!rows) { ok("video:海报点击-无条目跳过", true, "empty"); return; }
      const cursor = await page.evaluate(() => getComputedStyle(document.querySelector("#videoItemTable tbody tr .vpost")).cursor);
      ok("video:海报点击-cursor:pointer", cursor === "pointer", "cursor=" + cursor);
      const popupPromise = new Promise(resolve => { page.once("popup", resolve); });
      await page.evaluate(() => { const p = document.querySelector("#videoItemTable tbody tr .vpost"); if (p) p.click(); });
      const popup = await Promise.race([popupPromise, ctx.sleep(10000).then(() => null)]);
      ok("video:海报点击-海报点击新标签打开", !!popup, popup ? popup.url() : "no popup");
      if (popup) {
        ok("video:海报点击-URL 为 /player?item=", /\/player\?item=/.test(popup.url()), popup.url());
        await popup.close().catch(() => {});
      }
    }
  },
  {
    // E2E 扩面批新增（申报）：播放器页残留清理——headless 下坏流 video（readyState=0/paused=false）
    // 重试循环使该页 renderer 泄漏（实测 CPU 风暴+WorkingSet 5.8GB），整机内存压力诱发
    // 全 suite 间歇性 180s CDP 挂起（protocolTimeout）。依赖它的点（抽屉/按钮行/菜单/自动隐藏）均已跑完，末位关闭。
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
