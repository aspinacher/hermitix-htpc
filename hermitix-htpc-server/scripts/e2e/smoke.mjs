// scripts/e2e/smoke.mjs — E2E 工具链冒烟：无头 Chrome + 系统 Chrome 可驱动 + dev01 登录真流程
import puppeteer from "puppeteer-core";
const BASE = process.env.E2E_BASE || "http://10.110.120.10:18082";
const CHROME = "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe";
const out = [];
const ok = (name, cond, extra = "") => { out.push(`${cond ? "PASS" : "FAIL"} ${name}${extra ? " — " + extra : ""}`); if (!cond) process.exitCode = 1; };
const browser = await puppeteer.launch({ executablePath: CHROME, headless: "new", args: ["--no-sandbox", "--disable-dev-shm-usage", "--window-size=1440,900"] });
try {
  const page = await browser.newPage();
  await page.setViewport({ width: 1440, height: 900 });
  await page.goto(BASE + "/console/", { waitUntil: "networkidle2", timeout: 30000 });
  const hasLogin = await page.evaluate(() => !!document.querySelector("#view-login:not(.hide), #loginForm, input[type=password]"));
  ok("console loads + login surface", hasLogin);
  await page.screenshot({ path: new URL("./shots/smoke-login.png", import.meta.url).pathname.replace(/^\//, "") });
  // 登录真流程
  const userSel = await page.evaluate(() => { const v = document.querySelector("#view-login:not(.hide)"); return v ? (v.querySelector("input:not([type=password])") ? true : false) : false; });
  ok("login form has user input", userSel);
  await page.type("#view-login input:not([type=password])", "aspinacher");
  await page.type("#view-login input[type=password]", "password");
  await page.click("#view-login button[type=submit], #view-login .btn");
  await page.waitForFunction(() => { const v = document.querySelector("#view-login"); return v && v.classList.contains("hide"); }, { timeout: 15000 }).catch(() => {});
  const authed = await page.evaluate(() => !document.querySelector("#view-login:not(.hide)"));
  ok("login succeeds (view-login hidden)", authed);
  await page.screenshot({ path: "shots/smoke-authed.png" });
} finally { await browser.close(); }
console.log(out.join("\n"));
console.log(process.exitCode ? "SMOKE_FAIL" : "SMOKE_OK");
