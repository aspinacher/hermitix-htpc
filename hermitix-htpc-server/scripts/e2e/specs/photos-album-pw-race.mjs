// specs/photos-album-pw-race.mjs — 相册密码模态竞态修复验证（第295轮·seed-data 实证真竞态）
// 竞态形态（seed-data 披露）：readAlbumPhotos 遇 423 → openAlbumPw 模态重建与输入/提交交错——
// 已输口令被清、msg 被重置为空、错口令 423 网络证偶发丢失（E2E 实测 flaky；search-misc「相册密码流」以提交重试适配）。
// 本 spec 连跑 5 次 423→解锁→照片加载全链，每次全链绿=竞态消除统计证（单次过不采信）。
// 每轮链（SEED- 前缀建相册·自清理）：客户端令牌复位 → 点相册弹解锁框（预检链）→ 错口令 423＋错误文案可见（R2）
// → 竞态窗口重放（模态在活时再发 readAlbumPhotos→423：单实例守卫须复用不重建·已输口令保留）
// → 正确口令解锁 200＋令牌落盘 → 模态 settle → readAlbumPhotos 携令牌重拉 200 且无二次解锁框 → 清理（清密+删相册）。
// 注册行注释态（裁决⑤）：待主会话部署含 js/domain-photos-album-pw.js 的版本后启用。
import { nav, apiCall } from "../lib.mjs";

const ROUNDS = 5;
const SFX = Date.now().toString(36);

function unwrapList(r) {
  const b = r && r.data;
  if (Array.isArray(b)) return b;
  if (b && Array.isArray(b.items)) return b.items;
  if (b && Array.isArray(b.data)) return b.data;
  if (b && b.data && Array.isArray(b.data.items)) return b.data.items;
  return [];
}

async function roundChain(ctx, i) {
  const { page, ok, net } = ctx;
  const tag = "pw-race-r" + i;
  const albumName = "SEED-pw-race-" + SFX + "-r" + i;
  const pw = "PwR" + SFX + "p" + i;
  // 1. 建密码相册（API 直建，减少 UI 噪声面）
  const albCreate = await apiCall(page, "POST", "/api/vision/albums", { name: albumName });
  const albums = unwrapList(await apiCall(page, "GET", "/api/vision/albums"));
  const alb = (albums || []).find(a => a.name === albumName);
  ok(tag + ":建相册 2xx", albCreate.status < 300 && !!alb, "HTTP " + albCreate.status);
  if (!alb) return;
  const sp = await apiCall(page, "PUT", "/api/vision/albums/" + encodeURIComponent(alb.id) + "/password", { password: pw });
  ok(tag + ":设密 2xx", sp.status < 300, "HTTP " + sp.status);
  try {
    // 2. 客户端状态复位（解锁令牌清空 → 本轮走完整 423 链）＋导航图片域
    await page.evaluate(() => { localStorage.removeItem("hermitix_album_tokens"); });
    await nav(page, "#photos", "#albumTreeBody");
    await page.evaluate(() => { if (globalThis.HX && globalThis.HX.photos && globalThis.HX.photos.loadAlbums) globalThis.HX.photos.loadAlbums(); });
    await page.waitForFunction((n) => Array.from(document.querySelectorAll("#albumTreeBody .cat-album")).some(b => b.textContent.includes(n)), { timeout: 10000 }, albumName);
    // 3. 点相册 → 解锁模态（预检链：无令牌 → GET /password → hasPassword → openAlbumPw）
    const mu = net.mark();
    await page.evaluate((n) => {
      const b = Array.from(document.querySelectorAll("#albumTreeBody .cat-album")).find(x => x.textContent.includes(n));
      if (b) b.click();
    }, albumName);
    await page.waitForSelector("#modal:not(.hide) #albumPwInput", { timeout: 8000 });
    ok(tag + ":点相册弹解锁框", true);
    const pwState = await net.wait(/\/api\/vision\/albums\/[\w-]+\/password/, 8000, mu);
    ok(tag + ":密码态探测请求发出", !!pwState, pwState ? "HTTP " + pwState.status : "no response");
    // 4. 错口令 → 423＋错误文案可见（R2 失败可见，不静默）
    await page.type("#albumPwInput", "wrong-" + pw);
    const mw = net.mark();
    await page.evaluate(() => { const b = document.getElementById("albumPwOk"); if (b) b.click(); });
    const wr = await net.wait(/\/api\/vision\/albums\/[\w-]+\/unlock/, 10000, mw);
    ok(tag + ":错口令 423", !!wr && wr.status === 423, wr ? "HTTP " + wr.status : "no response");
    let msg = "";
    for (let j = 0; j < 20 && !msg.trim(); j++) {
      msg = await page.evaluate(() => (document.getElementById("albumPwMsg") || { textContent: "" }).textContent);
      if (!msg.trim()) await ctx.sleep(250);
    }
    ok(tag + ":错口令文案可见（不静默）", msg.trim().length > 0, msg.trim().slice(0, 40));
    // 5. 竞态窗口重放（seed-data 实证形态）：模态在活时再发 readAlbumPhotos(423)——
    //    旧码重建模态（已输口令被清＋Modal.open 重发），新码单实例守卫复用（口令保留＋零 open）。
    const modalWrap = await page.evaluate(() => {
      const M = window.Modal;
      if (!M || typeof M.open !== "function") return false;
      if (!M.__pwRaceWrapped) { const real = M.open; M.open = function (o) { window.__pwRaceOpens = (window.__pwRaceOpens || 0) + 1; return real.call(M, o); }; M.__pwRaceWrapped = true; }
      return true;
    });
    const opensBefore = await page.evaluate(() => window.__pwRaceOpens || 0);
    const beforeVal = await page.evaluate(() => (document.getElementById("albumPwInput") || { value: "" }).value);
    await page.evaluate((id) => { if (globalThis.HX && globalThis.HX.photos && globalThis.HX.photos.readAlbumPhotos) globalThis.HX.photos.readAlbumPhotos(id); }, alb.id);
    // 重放窗口轮询 4s：open 计数一旦增长=旧码重建实锤（即判负）；恒零=新码单实例守卫（窗口满判过）。
    // 双态确定性：423 往返 <4s 时旧码必被捕获；新码无 open 不依赖时序。
    let opensAfter = opensBefore;
    for (let j = 0; j < 16; j++) {
      opensAfter = await page.evaluate(() => window.__pwRaceOpens || 0);
      if (opensAfter > opensBefore) break;
      await ctx.sleep(250);
    }
    await ctx.sleep(400);
    const raceState = await page.evaluate(() => ({
      modalVisible: !document.getElementById("modal").classList.contains("hide"),
      inputs: document.querySelectorAll("#modalBody #albumPwInput").length,
      inputVal: (document.getElementById("albumPwInput") || { value: "" }).value,
    }));
    ok(tag + ":竞态重放零 Modal.open（单实例守卫）", modalWrap && opensAfter === opensBefore, "opens " + opensBefore + "→" + opensAfter);
    ok(tag + ":竞态重放模态在活单输入", raceState.modalVisible && raceState.inputs === 1, JSON.stringify(raceState).slice(0, 80));
    ok(tag + ":竞态重放已输口令保留", raceState.inputVal === beforeVal && beforeVal.length > 0, "val=" + JSON.stringify(String(raceState.inputVal).slice(0, 20)) + " before=" + JSON.stringify(String(beforeVal).slice(0, 20)));
    // 6. 正确口令解锁 → 200＋令牌落盘＋模态 settle
    const mw2 = net.mark();
    await page.evaluate(() => { const i = document.getElementById("albumPwInput"); if (i) i.value = ""; });
    await page.type("#albumPwInput", pw);
    await page.evaluate(() => { const b = document.getElementById("albumPwOk"); if (b) b.click(); });
    const ur = await net.wait(/\/api\/vision\/albums\/[\w-]+\/unlock/, 10000, mw2);
    ok(tag + ":正确口令解锁 200", !!ur && ur.status === 200, ur ? "HTTP " + ur.status : "no response");
    await page.waitForFunction(() => document.getElementById("modal").classList.contains("hide"), { timeout: 5000 }).catch(() => {});
    const settled = await page.evaluate(() => document.getElementById("modal").classList.contains("hide"));
    ok(tag + ":解锁后模态 settle（关闭）", settled);
    const toks = await page.evaluate(() => JSON.parse(localStorage.getItem("hermitix_album_tokens") || "{}"));
    ok(tag + ":解锁令牌落盘（本轮相册 id 为键）", !!(toks && toks[alb.id]), "keys=" + JSON.stringify(Object.keys(toks || {})).slice(0, 80));
    // 7. 照片加载链路：readAlbumPhotos 携令牌重拉 200（无二次解锁框=竞态消除终证）
    const rp = await page.evaluate(async (id) => {
      if (!globalThis.HX || !globalThis.HX.photos || !globalThis.HX.photos.readAlbumPhotos) return { err: "no readAlbumPhotos" };
      const r = await globalThis.HX.photos.readAlbumPhotos(id);
      if (!r) return { status: 0, note: "null" };
      const b = r.body || {};
      return { status: r.resp.status, isArr: Array.isArray(b.data) };
    }, alb.id);
    ok(tag + ":携令牌重拉照片 200", rp && rp.status === 200 && rp.isArr === true, JSON.stringify(rp).slice(0, 80));
    await ctx.sleep(400);
    const repop = await page.evaluate(() => !!document.querySelector("#modal:not(.hide) #albumPwInput"));
    ok(tag + ":重拉后无二次解锁框", !repop);
  } finally {
    // 8. 自清理：清密码＋删相册＋客户端令牌复位（失败路径也尽力清理）
    await apiCall(page, "DELETE", "/api/vision/albums/" + encodeURIComponent(alb.id) + "/password").catch(() => {});
    await apiCall(page, "DELETE", "/api/vision/albums/" + encodeURIComponent(alb.id)).catch(() => {});
    await page.evaluate(() => { localStorage.removeItem("hermitix_album_tokens"); }).catch(() => {});
  }
}

export const points = [
  {
    name: "photos:相册密码竞态×5连跑全链",
    async fn(ctx) {
      for (let i = 1; i <= ROUNDS; i++) await roundChain(ctx, i);
    }
  }
];
