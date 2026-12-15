#!/usr/bin/env node
/**
 * audit-shots.mjs —— 全页面审核截图驱动（第250轮固化，规则14-b：重复动作脚本化）。
 * 前置：Chrome 已带 --remote-debugging-port=9333；.tmp/cbt-token.json 有有效 access token。
 * 用法：node scripts/audit-shots.mjs home photos photos:manage
 * 产物：assets/inputs/<UTC日期>-<view>[-sub].png，并回显该视图可见 section（防白屏）。
 */
import fs from "fs";
import http from "http";

const BASE = "http://10.110.120.10:18082";
const OUT = "D:/WorkSpace/hermitix-htPC/assets/inputs/".replace("HP", "hp");
const TAG = new Date().toISOString().slice(0, 10);

function jget(p) {
  return new Promise((res, rej) => {
    http.get({ host: "127.0.0.1", port: 9333, path: p, timeout: 2500 }, r2 => {
      let d = "";
      r2.on("data", c => d += c);
      r2.on("end", () => { try { res(JSON.parse(d)); } catch (e) { rej(e); } });
    }).on("error", rej);
  });
}

const tgs = await jget("/json/list");
const pg = tgs.find(t => t.type === "page");
const conn = new WebSocket(pg.webSocketDebuggerUrl);
let mid = 0;
const waits = new Map();
conn.onmessage = evt => {
  const m = JSON.parse(evt.data);
  if (m.id && waits.has(m.id)) { waits.get(m.id)(m.result || m); waits.delete(m.id); }
};
await new Promise((res, rej) => { conn.onopen = res; conn.onerror = rej; });
const cmd = (m, p) => new Promise(res => { const i = ++mid; waits.set(i, res); conn.send(JSON.stringify({ id: i, method: m, params: p || {} })); });
async function evaluate(code) {
  const out = await cmd("Runtime.evaluate", { expression: code, returnByValue: true, awaitPromise: true });
  return out.result ? out.result.value : undefined;
}
await cmd("Page.enable");
await cmd("Network.enable");
await cmd("Network.setCacheDisabled", { cacheDisabled: true });
const TK = JSON.parse(fs.readFileSync("D:/WorkSpace/hermitix-htPC/.tmp/cbt-token.json".replace("HP", "hp"), "utf8"));

await cmd("Page.navigate", { url: BASE + "/console" });
await new Promise(r => setTimeout(r, 3000));
await evaluate("localStorage.setItem('hermitix_token'," + JSON.stringify(TK.access) + ");localStorage.setItem('hermitix_user','aspinacher');");

const VIS_EXPR = "JSON.stringify(Array.from(document.querySelectorAll('section')).filter(s => !s.classList.contains('hide')).map(s => s.id))";
const TAB_EXPR = "JSON.stringify(Array.from(document.querySelectorAll('section')).filter(s => !s.classList.contains('hide')).pop().querySelectorAll('button[data-view]')).map ? '' : '')";
const views = process.argv.slice(2);
if (!views.length) { console.error("usage: node audit-shots.mjs <view>[:sub] ..."); process.exit(1); }
for (const spec of views) {
  const parts = spec.split(":");
  const view = parts[0];
  const sub = parts[1];
  await cmd("Page.navigate", { url: BASE + "/console#" + view });
  // 第253轮·判读反馈「统计有数、列表全空」的根因：Page.navigate 到同文档的 #hash
  // 有时不触发 SPA 路由（hash 仍为空 → 页面停在首页，被查的 section 还是隐藏态）。
  // 兜底：显式写 location.hash 并等 hashchange。
  await evaluate("(() => { if (location.hash !== '#" + view + "') { location.hash = '" + view + "'; return 'set'; } return 'same'; })()");
  await new Promise(r => setTimeout(r, 1200));
  const curHash = await evaluate("location.hash");
  if (!curHash || curHash.indexOf(view) < 0) {
    await evaluate("location.hash = '" + view + "';");
    await new Promise(r => setTimeout(r, 1500));
  }
  await new Promise(r => setTimeout(r, 4500));
  if (sub) {
    // 第250轮：tab 点击必须限定在当前可见 section 内。
    // 旧实现全文档找 button[data-view] —— photos 的 manage 按钮在 DOM 中最先出现，
    // 于是 music:manage / books:manage / docs:manage / video:manage 全点到了 photos 的 tab，
    // 四个「管理页」截图实际都是浏览页（字节只差时间戳噪声）。
    const clickExpr = "(() => { const sec = Array.from(document.querySelectorAll('section')).filter(s => !s.classList.contains('hide')).pop(); const b = Array.from((sec || document).querySelectorAll('button[data-view]')).find(x => x.getAttribute('data-view') === " + JSON.stringify(sub) + "); if (b) b.click(); return !!b; })()";
    const clicked = await evaluate(clickExpr);
    // 第253轮·判读反馈：切 tab 后各域是**按需拉数据**（videoLibs()/loadBookCatManage()…），
    // 3s 等待常拍到「列表空白」的中间态。拉长到 6.5s，等表格真的出行再截。
    await new Promise(r => setTimeout(r, 6500));
    if (!clicked) console.log("  (subnav " + sub + " not clicked)");
  }
  const vis = await evaluate(VIS_EXPR);
  const s = await cmd("Page.captureScreenshot", { format: "png" });
  const name = TAG + "-" + view + (sub ? "-" + sub : "") + ".png";
  fs.writeFileSync(OUT + name, Buffer.from(s.data, "base64"));
  console.log(name + "  visible=" + vis);
}
process.exit(0);