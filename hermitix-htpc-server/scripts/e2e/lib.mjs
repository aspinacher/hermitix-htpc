// scripts/e2e/lib.mjs — E2E 公共库（launch/login/nav/断言/网络监听/报告器/截图限额）
// 铁律：每文件 ≤800 行；本文件只放公共件，功能点全部在 specs/ 分文件。
import puppeteer from "puppeteer-core";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
export const SHOTS_DIR = path.join(HERE, "shots");
export const BASE = process.env.E2E_BASE || "http://10.110.120.10:18082";
export const CHROME = process.env.E2E_CHROME || "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe";
export const USER = process.env.E2E_USER || "aspinacher";
export const PASS = process.env.E2E_PASS || "password";
export const RUN_TAG = "E2E" + new Date().toISOString().replace(/[-:T]/g, "").slice(0, 14);
export const SHOT_CAP = 10; // 证据截图限额：仅失败+关键节点，单批 ≤10 张

fs.mkdirSync(SHOTS_DIR, { recursive: true });

/* ===== 启动与页面 ===== */
export async function launch() {
  return puppeteer.launch({
    executablePath: CHROME, headless: "new",
    // 第314轮：--no-proxy-server——E2E 只打 dev01/localhost（内网），必须绕开系统代理；宿主 Privoxy(10.110.110.9:8118) 对内网 dev01(10.110.120.10:18082) 返 502（curl 直连 200、Chrome 经 Privoxy 失败之故）
    args: ["--no-sandbox", "--disable-dev-shm-usage", "--mute-audio", "--autoplay-policy=no-user-gesture-required", "--window-size=1440,900", "--no-proxy-server"]
  });
}
export async function newPage(browser) {
  const page = await browser.newPage();
  await page.setViewport({ width: 1440, height: 900 });
  page.setDefaultTimeout(20000);
  attachNet(page);
  return page;
}

/* ===== 网络监听：page.on(response) 全量记录 + 按正则等待/回查（断言用双证之一） ===== */
export function attachNet(page) {
  const state = { log: [] };
  page.on("response", (res) => {
    /* res.request() 对个别响应（请求对象已释放/重定向链）会抛——try/catch 兜底，绝不让监听器丢条目 */
    let method = "";
    try { method = res.request().method(); } catch (e) { /* 请求对象不可得 */ }
    state.log.push({ url: res.url(), status: res.status(), method, at: Date.now() });
  });
  const api = {
    log: state.log,
    last(re) { for (let i = state.log.length - 1; i >= 0; i--) if (re.test(state.log[i].url)) return state.log[i]; return null; },
    /* 等待新响应：先回看最近 3s 内已记录项（防动作与 wait 之间竞态），再等新项；超时返回 null 不抛。 */
    mark() { return state.log.length; },
    /* 等待响应：sinceMark 起（默认=调用时刻日志尾，杜绝旧响应误配）；动作前先 mark() 传入可消除竞态。超时返回 null 不抛。 */
    async wait(re, timeoutMs = 15000, sinceMark) {
      const from = sinceMark != null ? sinceMark : state.log.length;
      const found = () => {
        for (let i = state.log.length - 1; i >= from; i--) {
          const e = state.log[i];
          if (re.test(e.url)) return e;
        }
        return null;
      };
      let hit = found();
      const deadline = Date.now() + timeoutMs;
      while (!hit && Date.now() < deadline) {
        await new Promise(r => setTimeout(r, 120));
        hit = found();
      }
      return hit;
    },
    countSince(re, mark) { return state.log.filter((e, i) => i >= mark && re.test(e.url)).length; }
  };
  page.__net = api;
  return api;
}
export const net = (page) => page.__net;

/* ===== 登录/登出（#username/#password/#loginForm button → view-login hide） ===== */
export async function openConsole(page) {
  await page.goto(BASE + "/console/", { waitUntil: "networkidle2", timeout: 30000 });
}
export async function forceLogin(page, user = USER, pass = PASS) {
  await openConsole(page);
  await page.evaluate(() => { localStorage.removeItem("hermitix_token"); localStorage.removeItem("hermitix.token"); localStorage.removeItem("hermitix_refresh"); localStorage.removeItem("hermitix_user"); });
  await page.goto(BASE + "/console/", { waitUntil: "networkidle2", timeout: 30000 });
  await page.waitForSelector("#view-login:not(.hide)", { timeout: 10000 });
  await login(page, user, pass);
}
/* 登录表单填写：先清空两输入框再输入（视图隐藏不销毁 DOM，残留值会造成用户名/密码叠加）。 */
export async function fillLoginForm(page, user, pass) {
  await page.waitForSelector("#loginForm:not(.hide)", { timeout: 10000 });
  await page.$eval("#username", el => { el.value = ""; });
  await page.$eval("#password", el => { el.value = ""; });
  await page.type("#username", user);
  await page.type("#password", pass);
}
export async function login(page, user = USER, pass = PASS) {
  await fillLoginForm(page, user, pass);
  await page.click("#loginForm button");
  await page.waitForFunction(() => { const v = document.querySelector("#view-login"); return v && v.classList.contains("hide"); }, { timeout: 15000 });
}
export async function logout(page) {
  await page.click("#userBtn");
  await page.waitForSelector("#userMenu:not(.hide)", { timeout: 5000 });
  await page.click("#userLogoutItem");
  await page.waitForFunction(() => { const v = document.querySelector("#view-login"); return v && !v.classList.contains("hide"); }, { timeout: 5000 });
}

/* ===== hash 路由导航：切视图 + 等视图 section 可见（可选等数据渲染选择器） ===== */
const VIEW_OF = { transcode: "video", history: "video" };
export async function nav(page, hash, waitSel) {
  await page.evaluate((h) => { if (location.hash === h) window.dispatchEvent(new HashChangeEvent("hashchange")); else location.hash = h; }, hash);
  const view = VIEW_OF[hash.replace(/^#/, "")] || hash.replace(/^#/, "") || "home";
  await page.waitForFunction((v) => { const el = document.getElementById("view-" + v); return el && !el.classList.contains("hide"); }, { timeout: 15000 }, view);
  if (waitSel) await page.waitForSelector(waitSel, { timeout: 15000 });
}

/* ===== 页内 API 调用（带会话 token；清理/对照数据用） ===== */
export async function apiCall(page, method, apiPath, body) {
  return page.evaluate(async (m, p, b) => {
    const token = localStorage.getItem("hermitix_token") || localStorage.getItem("hermitix.token") || "";
    const headers = { "Content-Type": "application/json" };
    if (token) headers["Authorization"] = "Bearer " + token;
    const resp = await fetch(p, { method: m, headers, body: b != null ? JSON.stringify(b) : undefined });
    let data = null; try { data = await resp.json(); } catch (e) { /* 非 JSON 体 */ }
    return { status: resp.status, data };
  }, method, apiPath, body != null ? body : null);
}

/* ===== Dialog.confirm 代点（#modalBody 首个非 ghost 按钮=确认） ===== */
export async function confirmDialog(page) {
  await page.waitForSelector("#modal:not(.hide) #modalBody button", { timeout: 5000 });
  await page.evaluate(() => {
    const btns = Array.from(document.querySelectorAll("#modalBody .form-row button"));
    const okBtn = btns.find(b => !b.classList.contains("ghost")) || btns[0];
    if (okBtn) okBtn.click();
  });
  await page.waitForFunction(() => document.getElementById("modal").classList.contains("hide"), { timeout: 5000 });
}

/* ===== 断言收集器：ok(name, cond, extra)；失败截图 shots/<name>-fail.png（限额 SHOT_CAP） ===== */
export function makeCtx(page, browser) {
  const ctx = {
    page, browser, shotsUsed: 0, results: [], shotList: [],
    net: page.__net || attachNet(page),
    async shot(name) {
      if (ctx.shotsUsed >= SHOT_CAP) return null;
      ctx.shotsUsed++;
      const p = path.join(SHOTS_DIR, name.replace(/[^\w\u4e00-\u9fff.-]+/g, "_") + ".png");
      try { await page.screenshot({ path: p }); ctx.shotList.push(path.basename(p)); return p; } catch (e) { return null; }
    },
    ok(name, cond, extra = "") {
      ctx.results.push({ name, pass: !!cond, extra: String(extra || "") });
      const line = (cond ? "PASS " : "FAIL ") + name + (extra ? " — " + extra : "");
      console.log(line);
      if (!cond) ctx.shot(name + "-fail");
      return !!cond;
    },
    async sleep(ms) { await new Promise(r => setTimeout(r, ms)); }
  };
  return ctx;
}

/* ===== 报告器：每功能点一行 PASS/FAIL+耗时；末行 E2E_ALL_OK / E2E_HAS_FAILURES ===== */
export class Reporter {
  constructor() { this.rows = []; this.startedAt = new Date(); }
  async point(name, fn) {
    const t0 = Date.now();
    let err = null;
    try { await fn(); } catch (e) { err = e; }
    const ms = Date.now() - t0;
    this.rows.push({ name, ms, err: err ? String((err && err.message) || err) : null });
    console.log("[" + ms + "ms] " + name + (err ? " THREW: " + (err.message || err) : ""));
  }
  text() {
    const fails = this.rows.filter(r => r.err);
    const lines = this.rows.map(r => (r.err ? "FAIL" : "PASS") + "  " + r.name + "  (" + r.ms + "ms)" + (r.err ? "  :: " + r.err : ""));
    lines.push("");
    lines.push(fails.length ? "E2E_HAS_FAILURES (" + fails.length + "/" + this.rows.length + ")" : "E2E_ALL_OK (" + this.rows.length + "/" + this.rows.length + ")");
    return { text: lines.join("\n"), ok: fails.length === 0 };
  }
}

/* ===== 唯一小 PNG 构造（无分类直传上传用）=====
 * 后端 VC-20=内容哈希幂等去重（同字节串上传返回既有照片不新建）——套件每次运行须产生
 * 唯一字节的图片，否则复跑时「服务端出现新照片」必红。1x1 RGBA，像素色由 seed 派生。 */
import zlib from "node:zlib";
const CRC_TABLE = (() => {
  const t = new Int32Array(256);
  for (let n = 0; n < 256; n++) { let c = n; for (let k = 0; k < 8; k++) c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1); t[n] = c; }
  return t;
})();
function crc32(buf) { let c = 0xffffffff; for (let i = 0; i < buf.length; i++) c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; }
function pngChunk(type, data) {
  const len = Buffer.alloc(4); len.writeUInt32BE(data.length, 0);
  const td = Buffer.concat([Buffer.from(type, "ascii"), data]);
  const crc = Buffer.alloc(4); crc.writeUInt32BE(crc32(td), 0);
  return Buffer.concat([len, td, crc]);
}
export function writeUniquePng(fileBase, seed) {
  const s = String(seed);
  let h = 5381;
  for (let i = 0; i < s.length; i++) h = ((h * 33) ^ s.charCodeAt(i)) >>> 0;
  const r = h & 0xff, g = (h >>> 8) & 0xff, b = (h >>> 16) & 0xff;
  const sig = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(1, 0); ihdr.writeUInt32BE(1, 4);
  ihdr[8] = 8; ihdr[9] = 6; // 8-bit RGBA
  const raw = Buffer.from([0, r, g, b, 255]); // filter 0 + 像素
  const idat = zlib.deflateSync(raw, { level: 9 });
  const png = Buffer.concat([sig, pngChunk("IHDR", ihdr), pngChunk("IDAT", idat), pngChunk("IEND", Buffer.alloc(0))]);
  const p = path.join(HERE, ".tmp", fileBase + ".png");
  fs.mkdirSync(path.dirname(p), { recursive: true });
  fs.writeFileSync(p, png);
  return p;
}
