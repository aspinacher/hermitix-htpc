// specs/music.mjs — 音乐域功能点：列表渲染 / 平铺切换（持久化+互斥）/ 播放 audio 状态 / 歌词面板开合 / KTV 入口
import { nav } from "../lib.mjs";

export const points = [
  {
    name: "music:列表渲染",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const m = net.mark();
      await nav(page, "#music", "#musicTable");
      const resp = await net.wait(/\/api\/music\/tracks/, 10000, m);
      ok("music:列表-GET /api/music/tracks 200", !!resp && resp.status === 200, resp ? "HTTP " + resp.status : "no response");
      // 行渲染判据只认真实行出现（空态可见可能是列表 reset 瞬态——实测同型竞态）；无行时才认空态
      const gotRows = await page.waitForFunction(() => document.querySelectorAll("#musicTable tbody tr").length > 0, { timeout: 10000 }).then(() => true).catch(() => false);
      const rows = await page.evaluate(() => document.querySelectorAll("#musicTable tbody tr").length);
      const emptyShown = await page.evaluate(() => !!document.querySelector("#musicEmpty:not(.hide)"));
      ok("music:列表-曲目行渲染", gotRows ? rows > 0 : (emptyShown && rows === 0), "rows=" + rows + " empty=" + emptyShown);
    }
  },
  {
    name: "music:平铺切换持久化互斥",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#music", "#musicTable");
      // 切平铺：容器互斥（网格显/表格包裹隐）+ 持久化键
      await page.click(".hx-view-toggle[data-domain='music'] button[data-viewmode='flat']");
      await page.waitForSelector("#musicTileGrid:not(.hide)", { timeout: 10000 });
      // 平铺卡片随列表拉取异步渲染（reset 空渲染先行）——等真实卡片出现再断言
      await page.waitForFunction(() => document.querySelectorAll("#musicTileGrid .hx-tile").length > 0, { timeout: 10000 }).catch(() => {});
      const st1 = await page.evaluate(() => ({
        gridShown: !document.getElementById("musicTileGrid").classList.contains("hide"),
        wrapHidden: document.getElementById("musicTableWrap").classList.contains("hide"),
        stored: localStorage.getItem("hermitix_view_music"),
        tiles: document.querySelectorAll("#musicTileGrid .hx-tile").length
      }));
      ok("music:平铺-容器互斥（网格显表格隐）", st1.gridShown && st1.wrapHidden);
      ok("music:平铺-持久化键 flat", st1.stored === "flat", "stored=" + st1.stored);
      ok("music:平铺-卡片渲染", st1.tiles > 0, "tiles=" + st1.tiles);
      // 刷新页面：持久化生效（仍是平铺）
      await page.reload({ waitUntil: "networkidle2", timeout: 30000 });
      await page.waitForSelector("#musicTileGrid:not(.hide)", { timeout: 15000 });
      const st2 = await page.evaluate(() => ({
        gridShown: !document.getElementById("musicTileGrid").classList.contains("hide"),
        wrapHidden: document.getElementById("musicTableWrap").classList.contains("hide")
      }));
      ok("music:平铺-刷新后持久生效", st2.gridShown && st2.wrapHidden);
      const resp = net.last(/\/api\/music\/tracks/);
      ok("music:平铺-重载后列表接口 200", !!resp && resp.status === 200, resp ? "HTTP " + resp.status : "no response");
      // 切回列表（复原现场）
      await page.click(".hx-view-toggle[data-domain='music'] button[data-viewmode='list']");
      await page.waitForSelector("#musicTableWrap:not(.hide)", { timeout: 10000 });
      const st3 = await page.evaluate(() => ({
        wrapShown: !document.getElementById("musicTableWrap").classList.contains("hide"),
        gridHidden: document.getElementById("musicTileGrid").classList.contains("hide"),
        stored: localStorage.getItem("hermitix_view_music")
      }));
      ok("music:平铺-切回列表复原", st3.wrapShown && st3.gridHidden && st3.stored === "list", "stored=" + st3.stored);
    }
  },
  {
    name: "music:点播放audio状态",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#music", "#musicTable tbody tr");
      const m = net.mark();
      await page.click("#musicTable tbody tr:first-child button");
      const stream = await net.wait(/\/api\/music\/track\/[\w-]+\/stream/, 10000, m);
      ok("music:播放-GET stream 预检 200", !!stream && stream.status === 200, stream ? "HTTP " + stream.status : "no response");
      await page.waitForSelector("#musicPlayerBar:not(.hide)", { timeout: 5000 });
      const st = await page.evaluate(() => {
        const p = document.getElementById("player");
        return { src: p.currentSrc || p.src || "", rowPlaying: !!document.querySelector("#musicTable tr.playing") };
      });
      ok("music:播放-audio src 指向同源 /audio 代理", /\/api\/music\/track\/[\w-]+\/audio/.test(st.src), st.src.slice(-70));
      ok("music:播放-行高亮 playing", st.rowPlaying);
      // audio 真实状态：起播（headless 已开 autoplay-policy+mute）
      let playing = false;
      for (let i = 0; i < 20 && !playing; i++) {
        await ctx.sleep(300);
        playing = await page.evaluate(() => { const p = document.getElementById("player"); return !p.paused && p.readyState >= 2; });
      }
      ok("music:播放-audio 进入播放态（非暂停且已缓冲）", playing);
      const audio = net.last(/\/api\/music\/track\/[\w-]+\/audio/);
      ok("music:播放-GET audio 2xx", !!audio && audio.status < 300, audio ? "HTTP " + audio.status : "no response");
    }
  },
  {
    name: "music:歌词面板开合",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#music", "#musicTable tbody tr");
      // 更多 ▾ 菜单 → 歌词
      await page.evaluate(() => {
        const btn = Array.from(document.querySelectorAll("#musicTable tbody tr:first-child button")).find(b => b.textContent.includes("更多"));
        if (btn) btn.click();
      });
      await page.waitForSelector("#modal:not(.hide) #modalBody button", { timeout: 5000 });
      const ml = net.mark();
      await page.evaluate(() => {
        const b = Array.from(document.querySelectorAll("#modalBody button")).find(x => x.textContent.trim() === "歌词" || x.textContent.includes("歌词"));
        if (b) b.click();
      });
      const lyr = await net.wait(/\/api\/music\/tracks\/[\w-]+\/lyrics/, 10000, ml);
      ok("music:歌词-lyrics 接口有响应（200 或 404=无歌词）", !!lyr && (lyr.status === 200 || lyr.status === 404), lyr ? "HTTP " + lyr.status : "no response");
      const panel = await page.evaluate(() => {
        const m = document.getElementById("modal");
        return { open: !m.classList.contains("hide"), title: (document.getElementById("modalTitle") || {}).textContent || "", body: document.getElementById("modalBody").textContent.slice(0, 120) };
      });
      ok("music:歌词-面板打开且标题为歌词", panel.open && panel.title.includes("歌词"), panel.title);
      ok("music:歌词-面板有内容（歌词或空态）", panel.body.trim().length > 0, panel.body.slice(0, 40));
      // 合：Esc 关模态
      await page.keyboard.press("Escape");
      await page.waitForFunction(() => document.getElementById("modal").classList.contains("hide"), { timeout: 5000 });
      ok("music:歌词-Esc 关闭面板", true);
    }
  },
  {
    name: "music:KTV入口",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#music");
      // KTV 钮在播放条内——播放条隐藏（前点未播）时先起播一首，保证入口可达
      const barHidden = await page.evaluate(() => document.getElementById("musicPlayerBar").classList.contains("hide"));
      if (barHidden) {
        await page.waitForSelector("#musicTable tbody tr", { timeout: 10000 });
        await page.click("#musicTable tbody tr:first-child button");
        await page.waitForSelector("#musicPlayerBar:not(.hide)", { timeout: 8000 });
      }
      await page.click("#musicKtvBtn");
      await page.waitForSelector("#ktvOverlay", { timeout: 8000 });
      const ktv = await page.evaluate(() => {
        const o = document.getElementById("ktvOverlay");
        const r = o.getBoundingClientRect();
        return { full: r.width >= window.innerWidth * 0.9 && r.height >= window.innerHeight * 0.9, text: o.textContent.slice(0, 60) };
      });
      ok("music:KTV-全屏覆盖层出现", ktv.full, ktv.text);
      const lyr = net.last(/\/api\/music\/tracks\/[\w-]+\/lyrics/);
      ok("music:KTV-歌词请求已发出（200/404 均有效）", !!lyr && (lyr.status === 200 || lyr.status === 404), lyr ? "HTTP " + lyr.status : "no response");
      // 退出：Esc（KTV 头提示「按 Esc 退出」）
      await page.keyboard.press("Escape");
      await page.waitForFunction(() => !document.getElementById("ktvOverlay"), { timeout: 5000 });
      ok("music:KTV-Esc 退出", true);
    }
  }
];
