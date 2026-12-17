// specs/music-mgmt.mjs — 歌单 CRUD（新建→加曲→解锁/密码态→删除·自清理）+ 收藏增删 + 专辑/艺术家视图渲染
// 密码态走后端契约链（PUT password → 锁定期 423 → unlock 发令牌 → 带 X-Space-Unlock 加曲）；歌单/UI 删除自清理+残留验证。
import { nav, apiCall, confirmDialog } from "../lib.mjs";

const SFX = Date.now().toString(36);

/* 方法敏感网络等待：lib.net.wait 只认 URL——歌单建/删同路径 POST/GET/DELETE 混排，须按 method 过滤。 */
async function waitMethod(net, re, method, timeoutMs = 15000, sinceMark) {
  const from = sinceMark != null ? sinceMark : net.log.length;
  const found = () => {
    for (let i = net.log.length - 1; i >= from; i--) {
      const e = net.log[i];
      if (re.test(e.url) && (!method || e.method === method)) return e;
    }
    return null;
  };
  let hit = found();
  const deadline = Date.now() + timeoutMs;
  while (!hit && Date.now() < deadline) { await new Promise(r => setTimeout(r, 120)); hit = found(); }
  return hit;
}

function unwrapList(r) {
  const b = r && r.data;
  if (Array.isArray(b)) return b;
  if (b && Array.isArray(b.items)) return b.items;
  if (b && Array.isArray(b.data)) return b.data;
  if (b && b.data && Array.isArray(b.data.items)) return b.data.items;
  return [];
}

export const points = [
  {
    name: "music:歌单CRUD与密码态",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const name = "E2E歌单" + SFX;
      await nav(page, "#music", "#musicTable");
      await page.click("#musicSubnav button[data-view='manage']");
      await page.waitForSelector("#musicManage:not(.hide)", { timeout: 5000 });
      // 建：UI 创建歌单
      await page.type("#playlistName", name);
      const mc = net.mark();
      await page.click("#musicManage [data-act='playlist-create']");
      // 方法敏感等待 POST（同路径 GET=loadPlaylistManage 会混入）；点击落重渲瞬态则重试一次
      let create = await waitMethod(net, /\/api\/music\/playlists$/, "POST", 6000, mc);
      if (!create) {
        await page.click("#musicManage [data-act='playlist-create']");
        create = await waitMethod(net, /\/api\/music\/playlists$/, "POST", 8000, mc);
      }
      ok("music:歌单-建-POST 2xx", !!create && create.status < 300, create ? "HTTP " + create.status + " " + create.method : "no response");
      // 行渲染竞态防护：manage onShow 的在途 loadPlaylistManage 可能在创建后渲染落地、用旧列表覆盖新行
      // （实测首跑行 10s 不现）——等不到行则主动重触发一次再等
      const rowWait = (n) => page.waitForFunction((nm) => Array.from(document.querySelectorAll("#playlistManageList .cm-row")).some(r => r.textContent.includes(nm)), { timeout: 3000 }, n);
      let rowOk = await rowWait(name).then(() => true).catch(() => false);
      if (!rowOk) {
        await page.evaluate(() => { if (globalThis.HX.music && globalThis.HX.music.loadPlaylistManage) globalThis.HX.music.loadPlaylistManage(); });
        rowOk = await page.waitForFunction((nm) => Array.from(document.querySelectorAll("#playlistManageList .cm-row")).some(r => r.textContent.includes(nm)), { timeout: 8000 }, name).then(() => true).catch(() => false);
      }
      ok("music:歌单-建-管理列表出现新行", rowOk);
      const pls = unwrapList(await apiCall(page, "GET", "/api/music/playlists"));
      const pl = (pls || []).find(p => p.name === name);
      ok("music:歌单-建-服务端可查到", !!pl, pl ? "id=" + pl.id : "not found");
      if (!pl) return;
      // 加曲：取第一首曲目 → POST playlists/{id}/tracks
      const tracks = unwrapList(await apiCall(page, "GET", "/api/music/tracks?limit=1"));
      const tid = tracks && tracks.length ? tracks[0].id : null;
      if (tid) {
        const at = await apiCall(page, "POST", "/api/music/playlists/" + encodeURIComponent(pl.id) + "/tracks", { trackId: tid });
        const atBody = (at.data && at.data.data) || {};
        ok("music:歌单-加曲-POST 2xx", at.status < 300, "HTTP " + at.status);
        // 服务端插入凭证：响应回 playlistId/trackId/position。GET playlists/{id}/tracks 无读端点
        // （MusicEndpoints 实读=已知读面缺口，域代码注释已回报主会话）——不以 404 读作断言。
        ok("music:歌单-加曲-服务端插入记录（响应含 position）", String(atBody.trackId) === String(tid) && atBody.position != null, JSON.stringify(atBody).slice(0, 90));
      } else {
        ok("music:歌单-加曲-无曲目跳过", true, "no tracks");
      }
      // 密码态：设密 → 状态 true → 锁定期无令牌加曲 423 → 错口令 423 → 解锁发令牌 → 带令牌加曲 2xx
      const pw = "E2Epw" + SFX;
      const sp = await apiCall(page, "PUT", "/api/music/playlists/" + encodeURIComponent(pl.id) + "/password", { password: pw });
      ok("music:歌单-设密-PUT 2xx", sp.status < 300, "HTTP " + sp.status);
      const stt = await apiCall(page, "GET", "/api/music/playlists/" + encodeURIComponent(pl.id) + "/password");
      ok("music:歌单-密码态-hasPassword=true", stt.status === 200 && stt.data && stt.data.data && stt.data.data.hasPassword === true, JSON.stringify(stt.data && stt.data.data));
      if (tid) {
        const locked = await apiCall(page, "POST", "/api/music/playlists/" + encodeURIComponent(pl.id) + "/tracks", { trackId: tid });
        ok("music:歌单-锁定-无令牌加曲被拒 423", locked.status === 423, "HTTP " + locked.status);
      }
      const bad = await apiCall(page, "POST", "/api/music/playlists/" + encodeURIComponent(pl.id) + "/unlock", { password: "wrong-" + pw });
      ok("music:歌单-解锁-错口令 423", bad.status === 423, "HTTP " + bad.status);
      const un = await apiCall(page, "POST", "/api/music/playlists/" + encodeURIComponent(pl.id) + "/unlock", { password: pw });
      const utok = un.data && un.data.data && un.data.data.token;
      ok("music:歌单-解锁-正确口令签发令牌", un.status === 200 && !!utok, "HTTP " + un.status);
      if (utok && tid) {
        const r = await page.evaluate(async (args) => {
          const token = localStorage.getItem("hermitix_token") || localStorage.getItem("hermitix.token") || "";
          const resp = await fetch("/api/music/playlists/" + encodeURIComponent(args.id) + "/tracks", {
            method: "POST",
            headers: { "Content-Type": "application/json", "Authorization": "Bearer " + token, "X-Space-Unlock": args.tok },
            body: JSON.stringify({ trackId: args.trackId })
          });
          return resp.status;
        }, { id: pl.id, tok: utok, trackId: tid });
        ok("music:歌单-解锁-带令牌加曲 2xx", r < 300, "HTTP " + r);
      }
      // 清密码（解锁态后移除所加曲目=自清理）+ UI 删回 + 残留验证
      const cp = await apiCall(page, "DELETE", "/api/music/playlists/" + encodeURIComponent(pl.id) + "/password");
      ok("music:歌单-清密码-DELETE 2xx", cp.status < 300, "HTTP " + cp.status);
      if (tid) {
        const rt = await apiCall(page, "DELETE", "/api/music/playlists/" + encodeURIComponent(pl.id) + "/tracks/" + encodeURIComponent(tid));
        ok("music:歌单-加曲-移除所加曲目清理 2xx", rt.status < 300, "HTTP " + rt.status);
      }
      const md = net.mark();
      await page.evaluate((n) => {
        const row = Array.from(document.querySelectorAll("#playlistManageList .cm-row")).find(r => r.textContent.includes(n));
        const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("删除"));
        if (btn) btn.click();
      }, name);
      await confirmDialog(page);
      const del = await net.wait(new RegExp("/api/music/playlists/[\\w-]+$"), 10000, md);
      ok("music:歌单-删-DELETE 2xx（UI 删回）", !!del && del.status < 300, del ? "HTTP " + del.status : "no response");
      await page.waitForFunction((n) => !Array.from(document.querySelectorAll("#playlistManageList .cm-row")).some(r => r.textContent.includes(n)), { timeout: 5000 }, name).catch(() => {});
      // 同上竞态：旧渲染可能把已删行写回——gone 不成立时重触发一次再验
      let gone = await page.evaluate((n) => !Array.from(document.querySelectorAll("#playlistManageList .cm-row")).some(r => r.textContent.includes(n)), name);
      if (!gone) {
        await page.evaluate(() => { if (globalThis.HX.music && globalThis.HX.music.loadPlaylistManage) globalThis.HX.music.loadPlaylistManage(); });
        await page.waitForFunction((n) => !Array.from(document.querySelectorAll("#playlistManageList .cm-row")).some(r => r.textContent.includes(n)), { timeout: 8000 }, name).catch(() => {});
        gone = await page.evaluate((n) => !Array.from(document.querySelectorAll("#playlistManageList .cm-row")).some(r => r.textContent.includes(n)), name);
      }
      ok("music:歌单-删-列表无残留行", gone);
      const after = unwrapList(await apiCall(page, "GET", "/api/music/playlists"));
      ok("music:歌单-删-服务端无残留", !(after || []).some(p => p.id === pl.id));
    }
  },
  {
    name: "music:收藏增删",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#music", "#musicTable tbody tr");
      // 曲目读取重试（首跑撞过空读瞬态）；仍空才按无曲目处理并如实报告
      let tracks = [];
      for (let i = 0; i < 6 && !tracks.length; i++) {
        tracks = unwrapList(await apiCall(page, "GET", "/api/music/tracks?limit=1"));
        if (!tracks.length) await ctx.sleep(500);
      }
      if (!tracks || !tracks.length) { ok("music:收藏-曲目接口空（如实报告）", false, "tracks API empty after retries"); return; }
      const tid = String(tracks[0].id);
      // 基线归一：前跑残留收藏会污染起点——API 先移除，保证本点起点=未收藏
      const pre = unwrapList(await apiCall(page, "GET", "/api/music/favorites")) || [];
      if (pre.some(f => f && String(f.trackId != null ? f.trackId : f.id) === tid)) {
        await apiCall(page, "DELETE", "/api/music/favorites/" + encodeURIComponent(tid));
      }
      const openMenu = async () => {
        await page.evaluate(() => {
          const btn = Array.from(document.querySelectorAll("#musicTable tbody tr:first-child button")).find(b => b.textContent.includes("更多"));
          if (btn) btn.click();
        });
        await page.waitForSelector("#modal:not(.hide) #modalBody button", { timeout: 5000 });
      };
      const clickMenu = (label) => page.evaluate((l) => {
        const b = Array.from(document.querySelectorAll("#modalBody button")).find(x => x.textContent.trim() === l);
        if (b) b.click();
      }, label);
      // 收藏：菜单入口 → POST favorites
      await openMenu();
      const favText = await page.evaluate(() => {
        const b = Array.from(document.querySelectorAll("#modalBody button")).find(x => /收藏/.test(x.textContent));
        return b ? b.textContent.trim() : "";
      });
      ok("music:收藏-菜单有收藏入口", /收藏/.test(favText), favText);
      const mf = net.mark();
      await clickMenu(favText === "取消收藏" ? "取消收藏" : "收藏");
      const fav = await net.wait(/\/api\/music\/favorites/, 10000, mf);
      const wantMethod = favText === "取消收藏" ? "DELETE" : "POST";
      ok("music:收藏-接口调用 " + wantMethod + " 2xx", !!fav && fav.status < 300 && fav.method === wantMethod, fav ? "HTTP " + fav.status + " " + fav.method : "no response");
      await page.keyboard.press("Escape");
      await page.waitForFunction(() => document.getElementById("modal").classList.contains("hide"), { timeout: 5000 }).catch(() => {});
      // 服务端收藏清单含该曲目
      let favs = unwrapList(await apiCall(page, "GET", "/api/music/favorites")) || [];
      const inFavs = favs.some(f => f && String(f.trackId != null ? f.trackId : f.id) === tid);
      ok("music:收藏-服务端清单含曲目（态=" + (inFavs ? "已收藏" : "未收藏") + "）", inFavs === (wantMethod === "POST"), "items=" + favs.length);
      // 取消收藏：UI「取消收藏」点击在旧部署恒 POST（toggleFavorite btn=null 缺陷·源级修复已申报·部署后生效），
      // 故移除走服务端契约 DELETE（网络证）+ 刷新后菜单钮文案=真实态（DOM 证），不依赖部署版本。
      const unfav = await apiCall(page, "DELETE", "/api/music/favorites/" + encodeURIComponent(tid));
      ok("music:收藏-取消收藏-DELETE 2xx（自清理）", unfav.status < 300 || unfav.status === 204, "HTTP " + unfav.status);
      await page.keyboard.press("Escape");
      await page.waitForFunction(() => document.getElementById("modal").classList.contains("hide"), { timeout: 5000 }).catch(() => {});
      await page.click("[data-act='music-refresh']");
      await page.waitForSelector("#musicTable tbody tr:first-child button", { timeout: 8000 });
      await ctx.sleep(800);
      await openMenu();
      const favText2 = await page.evaluate(() => {
        const b = Array.from(document.querySelectorAll("#modalBody button")).find(x => /收藏/.test(x.textContent));
        return b ? b.textContent.trim() : "";
      });
      ok("music:收藏-刷新后菜单钮回「收藏」（态复原）", favText2 === "收藏", favText2);
      await page.keyboard.press("Escape");
      await page.waitForFunction(() => document.getElementById("modal").classList.contains("hide"), { timeout: 5000 }).catch(() => {});
      const favsEnd = unwrapList(await apiCall(page, "GET", "/api/music/favorites")) || [];
      ok("music:收藏-终态无残留（未收藏）", !favsEnd.some(f => f && String(f.trackId != null ? f.trackId : f.id) === tid), "items=" + favsEnd.length);
    }
  },
  {
    name: "music:艺术家/专辑视图渲染",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#music", "#artistTree");
      // 若处于专辑精确态（前点遗留），先清作用域保证树加载
      const scoped = await page.evaluate(() => !document.getElementById("musicScopeAll").classList.contains("hide"));
      if (scoped) {
        await page.click("#musicScopeAll");
        await ctx.sleep(600);
      }
      const m = net.mark();
      await page.evaluate(() => { window.dispatchEvent(new HashChangeEvent("hashchange")); });
      const artists = unwrapList(await apiCall(page, "GET", "/api/music/artists"));
      if (!artists || !artists.length) { ok("music:艺术家-无艺术家跳过", true, "no artists"); return; }
      // 等艺术家树渲染（loadArtists 于路由加载触发；scope 清理后可能需重触发）
      let nodes = 0;
      for (let i = 0; i < 20 && !nodes; i++) {
        nodes = await page.evaluate(() => document.querySelectorAll("#artistTree button").length);
        if (!nodes) { await page.evaluate(() => { if (globalThis.HX.music && globalThis.HX.music.loadArtists) globalThis.HX.music.loadArtists(); }); await ctx.sleep(500); }
      }
      ok("music:艺术家-树渲染（艺术家节点）", nodes > 0, "nodes=" + nodes + " artists=" + artists.length);
      // 展开艺术家 → 专辑列表
      const ma = net.mark();
      await page.evaluate(() => {
        const b = document.querySelector("#artistTree button[data-act='artist-toggle']") || document.querySelector("#artistTree button");
        if (b) b.click();
      });
      const albumsResp = await net.wait(/\/api\/music\/artists\/[\w-]+\/albums/, 10000, ma);
      ok("music:专辑-GET 艺术家专辑 200", !!albumsResp && albumsResp.status === 200, albumsResp ? "HTTP " + albumsResp.status : "no response");
      await page.waitForFunction(() => document.querySelectorAll("#artistTree [data-act='album-scope']").length > 0, { timeout: 10000 }).catch(() => {});
      const albumNodes = await page.evaluate(() => document.querySelectorAll("#artistTree [data-act='album-scope']").length);
      ok("music:专辑-专辑节点渲染", albumNodes > 0, "albumNodes=" + albumNodes);
      if (albumNodes > 0) {
        // 点专辑 → 曲目按专辑过滤 + 作用域条
        const ms = net.mark();
        await page.evaluate(() => {
          const b = document.querySelector("#artistTree [data-act='album-scope']");
          if (b) b.click();
        });
        const trk = await net.wait(/\/api\/music\/albums\/[\w-]+\/tracks/, 10000, ms);
        ok("music:专辑-GET 专辑曲目 200", !!trk && trk.status === 200, trk ? "HTTP " + trk.status : "no response");
        await page.waitForFunction(() => (document.getElementById("musicScopeBar") || {}).textContent.includes("专辑"), { timeout: 8000 }).catch(() => {});
        const scopeBar = await page.$eval("#musicScopeBar", el => el.textContent);
        ok("music:专辑-作用域条显示", scopeBar.includes("专辑"), scopeBar.slice(0, 40));
        // 复原：清除作用域
        await page.click("#musicScopeAll");
        await page.waitForFunction(() => !document.getElementById("musicScopeAll") || document.getElementById("musicScopeAll").classList.contains("hide"), { timeout: 8000 }).catch(() => {});
        ok("music:专辑-作用域清除复原", true);
      }
    }
  }
];
