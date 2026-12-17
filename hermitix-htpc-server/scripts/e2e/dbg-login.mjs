import puppeteer from "puppeteer-core";
const BASE = "http://10.110.120.10:18082";
const browser = await puppeteer.launch({ executablePath: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe", headless: "new", args: ["--no-sandbox","--disable-dev-shm-usage"] });
const page = await browser.newPage();
await page.setViewport({ width: 1440, height: 900 });
page.on("console", m => { if (m.type() === "error") console.log("CONSOLE_ERR:", m.text().slice(0, 200)); });
page.on("pageerror", e => console.log("PAGE_ERR:", String(e).slice(0, 200)));
await page.goto(BASE + "/console/", { waitUntil: "networkidle2", timeout: 30000 });
await page.waitForSelector("#loginForm:not(.hide)", { timeout: 10000 }).catch(() => console.log("NO loginForm visible"));
await page.type("#username", "aspinacher");
await page.type("#password", "password");
await page.click("#loginForm button");
await new Promise(r => setTimeout(r, 3000));
const info = await page.evaluate(() => ({
  loginHidden: document.querySelector("#view-login").classList.contains("hide"),
  msg: (document.querySelector("#loginMsg") || {}).textContent || "",
  homeVisible: !document.querySelector("#view-home").classList.contains("hide")
}));
console.log("INFO:", JSON.stringify(info));
await page.screenshot({ path: "shots/dbg-login.png" });
await browser.close();
