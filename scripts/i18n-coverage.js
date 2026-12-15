#!/usr/bin/env node
/** i18n-coverage.js —— 核对 i18n.js 的 en 词典是否覆盖 app.js 的 T() 与 index.html 的 data-i18n。
 * 退出码 0=全覆盖；3=有遗漏（打印 MISSING 列表）。第245轮由 i18n-dict-append.js 固化自带。
 * 用法：node scripts/i18n-coverage.js
 */
"use strict";
const fs = require("fs");
const path = require("path");
const CWD = "D:/WorkSpace/hermitix-htpc";
const P = (p) => CWD + "/" + p;
const DICT = P("hermitix-htpc-server/plugins/web-console/src/main/resources/web/i18n.js");
const APP = P("hermitix-htpc-server/plugins/web-console/src/main/resources/web/app.js");
const HTML = P("hermitix-htpc-server/plugins/web-console/src/main/resources/web/index.html");
const PLAYER = P("hermitix-htpc-server/plugins/media/src/main/resources/web/index.html");

const d = fs.readFileSync(DICT, "utf8");
const i = d.indexOf('"en": {');
if (i < 0) { console.error("en block not found"); process.exit(1); }
const NL = String.fromCharCode(10);
const en = d.slice(i, d.indexOf(NL + "    }", i));
const keys = new Set();
for (const m of en.matchAll(/^\s{6}"((?:[^"\\]|\\.)*)"\s*:/gm)) keys.add(JSON.parse('"' + m[1] + '"'));

const js = fs.readFileSync(APP, "utf8");
const html = fs.readFileSync(HTML, "utf8");
const jk = [...new Set([...js.matchAll(/\bT\("([^"]+)"\)/g)].map((m) => m[1]))];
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
