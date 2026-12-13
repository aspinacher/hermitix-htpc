#!/usr/bin/env node
/**
 * i18n-dict-append.js —— 往 i18n.js 的 en 词典安全追加翻译（第245轮固化）。
 *
 * 背景：243/244 轮连续三次踩同一个坑——新条目插在「原最后一条（无逗号）」之后，
 * 导致 i18n.js 整体语法错 → I18N 未定义 → 全站中文 + 裸 key 显示。
 * 本脚本把「插入 + 自动补逗号 + node --check + 覆盖率核对」固化为一步。
 *
 * 用法（stdin 传 JSON，避开 shell 引号地狱）：
 *   node scripts/i18n-dict-append.js < .tmp/entries.json
 */
"use strict";
const fs = require("fs");
const { execSync } = require("child_process");

const CWD = "D:/WorkSpace/hermitix-htpc";
const DICT_FILE = "hermitix-htpc-server/plugins/web-console/src/main/resources/web/i18n.js";
const J = (p) => CWD + "/" + p;

let raw = "";
try { raw = fs.readFileSync(0, "utf8"); } catch (e) { /* stdin 不可读 */ }
if (!raw || !raw.trim()) {
  console.error("stdin 为空：需要 JSON 对象，例如 {\"删除\":\"Delete\"}");
  process.exit(1);
}
let entries;
try { entries = Object.entries(JSON.parse(raw)); }
catch (e) { console.error("stdin 不是合法 JSON: " + e.message); process.exit(1); }
if (!entries.length) { console.log("empty object, nothing to do"); process.exit(0); }

const lines = fs.readFileSync(J(DICT_FILE), "utf8").split("\n");
const enStart = lines.findIndex((l) => /"en":\s*\{/.test(l));
if (enStart < 0) { console.error("en block not found"); process.exit(1); }

// en 块内已有 key（幂等）
const existing = new Set();
for (let i = enStart; i < lines.length; i++) {
  const m = lines[i].match(/^\s{6}"((?:[^"\\]|\\.)*)"\s*:/);
  if (m) existing.add(JSON.parse('"' + m[1] + '"'));
  if (/^\s{4}\}/.test(lines[i])) break;
}
const fresh = entries.filter(([k]) => !existing.has(k));
if (!fresh.length) { console.log("all " + entries.length + " keys already present, nothing to do"); process.exit(0); }

// en 块最后一条条目的行号
let last = -1;
for (let i = enStart; i < lines.length; i++) {
  if (/^\s{6}"[^"]+"\s*:/.test(lines[i])) last = i;
  if (/^\s{4}\}/.test(lines[i])) break;
}
if (last < 0) { console.error("no entries found in en block"); process.exit(1); }

// 关键修复：给原最后一条补逗号（正是 243/244 轮三次踩的坑的根源）
if (!/,\s*$/.test(lines[last])) lines[last] = lines[last].replace(/\s*$/, "") + ",";
const added = fresh.map(([k, v]) => "      " + JSON.stringify(k) + ": " + JSON.stringify(v) + ",");
lines.splice(last + 1, 0, ...added);
fs.writeFileSync(J(DICT_FILE), lines.join("\n"));
console.log("appended " + added.length + " entries (en total now " + (existing.size + added.length) + ")");

// 固化自检 1：语法
try {
  execSync("node --check " + JSON.stringify(J(DICT_FILE)), { stdio: "pipe" });
  console.log("syntax OK");
} catch (e) {
  console.error("!! SYNTAX ERROR after append:\n" + String(e.stderr || e.message).split("\n").slice(0, 4).join("\n"));
  process.exit(2);
}

// 固化自检 2：覆盖率（独立脚本，避免嵌套转义）
try {
  const out = execSync("node " + JSON.stringify(CWD + "/scripts/i18n-coverage.js"),
    { cwd: CWD, encoding: "utf8" });
  console.log("coverage: " + out.trim());
} catch (e) {
  console.error("!! COVERAGE GAP after append:\n" + String(e.stdout || e.message).trim().slice(0, 600));
  process.exit(3);
}
