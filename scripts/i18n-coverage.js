#!/usr/bin/env node
/** i18n-coverage.js —— 核对 i18n.js 的 en 词典是否覆盖控制台全部 T() 与 index.html 的 data-i18n。
 * 退出码 0=全覆盖；3=有遗漏（打印 MISSING 列表）；4=原生 confirm/prompt/alert 未归零（批2 守卫）。
 * 用法：node scripts/i18n-coverage.js
 * 2026-12-16 批2 扩扫（页面重构批2 任务书）：app.js 拆分后 T() 调用分布于 web/js/*.js——扫描面由 app.js 单文件
 * 扩为 web/app.js + web/js/*.js + web/i18n.js（missing=0 守卫效力不变）；另按分册1 §5「守卫监控原生 prompt/confirm
 * 计数归零」口径，新增原生对话框静态计数（Dialog 工厂自身的 confirm(opts)/prompt(opts) 方法定义行除外）。 */
"use strict";
const fs = require("fs");
const path = require("path");
const CWD = "D:/WorkSpace/hermitix-htpc";
const P = (p) => CWD + "/" + p;
const WEB = "hermitix-htpc-server/plugins/web-console/src/main/resources/web";
const DICT = P(WEB + "/i18n.js");
const APP = P(WEB + "/app.js");
const HTML = P(WEB + "/index.html");
const JS_DIR = P(WEB + "/js");
const PLAYER = P("hermitix-htpc-server/plugins/media/src/main/resources/web/index.html");

const d = fs.readFileSync(DICT, "utf8");
const i = d.indexOf('"en": {');
if (i < 0) { console.error("en block not found"); process.exit(1); }
const NL = String.fromCharCode(10);
const en = d.slice(i, d.indexOf(NL + "    }", i));
const keys = new Set();
for (const m of en.matchAll(/^\s{6}"((?:[^"\\]|\\.)*)"\s*:/gm)) keys.add(JSON.parse('"' + m[1] + '"'));

/* 批2 扩扫：控制台全部 JS（app.js + js/*.js + i18n.js）的 T() 引用键。 */
const jsDirFiles = fs.readdirSync(JS_DIR).filter((f) => f.endsWith(".js")).map((f) => P(WEB + "/js/" + f));
const jsFiles = [APP].concat(jsDirFiles, [DICT]);
let jkAll = [];
for (const f of jsFiles) {
  const js = fs.readFileSync(f, "utf8");
  jkAll = jkAll.concat([...js.matchAll(/\bT\("([^"]+)"\)/g)].map((m) => m[1]));
}
const jk = [...new Set(jkAll)];
const html = fs.readFileSync(HTML, "utf8");
const hk = [...new Set([...html.matchAll(/data-i18n="#?([^"]+)"/g)].map((m) => m[1]))];
// 2026-12-15 加固：data-i18n-attr="placeholder:key,..." 的 key 也纳入覆盖核对（263 轮前漏检，游戏域占位符即漏网）
const ak = [...new Set([...html.matchAll(/data-i18n-attr="([^"]+)"/g)].flatMap((m) => m[1].split(",").map((p) => p.split(":")[1]).filter(Boolean)))];
let pk = [];
let playerTk = [];
try {
  const pl = fs.readFileSync(PLAYER, "utf8");
  pk = [...new Set([...pl.matchAll(/data-i18n="([^"]+)"/g)].map((m) => m[1]))];
  playerTk = [...new Set([...pl.matchAll(/T\("([^"]+)"\)/g)].map((m) => m[1]))];
} catch (e) {}
const all = [...jk, ...hk, ...ak, ...pk, ...playerTk];
const miss = all.filter((k) => !keys.has(k));
console.log("js=" + jk.length + " html=" + hk.length + " playerHtml=" + pk.length + " playerJs=" + playerTk.length + " en=" + keys.size + " missing=" + miss.length);
if (miss.length) {
  console.log("MISSING: " + miss.map((x) => "[" + x + "]").join(" "));
  process.exit(3);
}

/* 批2 守卫：原生 confirm/prompt/alert 计数归零（分册1 §5）。排除：属性访问形态（Dialog.confirm 等带点前缀不匹配）；
 * Dialog 工厂自身的方法定义行（confirm(opts) { / prompt(opts) {）。 */
let nativeCount = 0;
const nativeHits = [];
const DEF_RE = /^\s*(async\s+)?(confirm|prompt)\s*\(opts\)\s*\{/;
for (const f of jsFiles) {
  const src = fs.readFileSync(f, "utf8");
  src.split(NL).forEach((line, idx) => {
    if (DEF_RE.test(line)) return;
    const bare = line.match(/(^|[^.\w$])(confirm|prompt|alert)\s*\(/g);
    const viaWindow = line.match(/window\.(confirm|prompt|alert)\s*\(/g);
    const n = (bare ? bare.length : 0) + (viaWindow ? viaWindow.length : 0);
    if (n > 0) { nativeCount += n; nativeHits.push(path.basename(f) + ":" + (idx + 1) + " x" + n); }
  });
}
console.log("nativeDialogs=" + nativeCount);
if (nativeCount > 0) {
  console.log("NATIVE: " + nativeHits.join(" "));
  process.exit(4);
}
