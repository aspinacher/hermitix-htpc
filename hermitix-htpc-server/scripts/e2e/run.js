// run.js — E2E 总控：串行跑全 specs；单点失败不阻断后续；
// 报告写 e2e-report-<ts>.txt + shots/；末行 E2E_ALL_OK / E2E_HAS_FAILURES；exit 0/1。
// 用法：node run.js [--only=photos,video] [--point=关键词] [--headed]
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { launch, newPage, forceLogin, makeCtx, Reporter, BASE, RUN_TAG } from "./lib.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const args = process.argv.slice(2);
const argOf = (k) => { const a = args.find(x => x.startsWith("--" + k + "=")); return a ? a.slice(k.length + 3) : null; };
const onlySpecs = (argOf("only") || "").split(",").map(s => s.trim()).filter(Boolean);
const pointFilter = argOf("point") || "";
const POINT_TIMEOUT_MS = 240000;

const SPEC_FILES = [
  ["auth", "./specs/auth.mjs"],
  ["home", "./specs/home.mjs"],
  ["photos", "./specs/photos.mjs"],
  // 第291轮·侧栏相册存储批——第296轮整合启用（部署后全量复跑口径）
  ["photos-storage", "./specs/photos-storage.mjs"],
  ["music", "./specs/music.mjs"],
  ["books", "./specs/books.mjs"],
  ["docs", "./specs/docs.mjs"],
  ["games", "./specs/games.mjs"],
  // 2026-12-19 文件管理域批（A 版：浏览+下载）：第 7 域功能点（注册/视图/导航/下载/穿越拒绝）——部署后复跑
  ["files", "./specs/files.mjs"],
  ["notifications", "./specs/notifications.mjs"],
  ["settings", "./specs/settings.mjs"],
  ["video", "./specs/video.mjs"],
  // 扩面批（质量闭环 goal「对所有的功能点进行测试」）：未覆盖功能点 8 spec
  ["parental-audit", "./specs/parental-audit.mjs"],
  ["storage-mgmt", "./specs/storage-mgmt.mjs"],
  ["music-mgmt", "./specs/music-mgmt.mjs"],
  ["books-mgmt", "./specs/books-mgmt.mjs"],
  // 第289轮·书籍功能全量实装验证批——第296轮整合启用（部署后全量复跑口径）
  ["books-full", "./specs/books-full.mjs"],
  // 第293轮·书籍残量批（PDF 直连+摘除）——第296轮整合启用（直连态默认模式·部署后转绿）
  ["books-full2", "./specs/books-full2.mjs"],
  ["docs-mgmt", "./specs/docs-mgmt.mjs"],
  ["games-mgmt", "./specs/games-mgmt.mjs"],
  ["search-misc", "./specs/search-misc.mjs"],
  // 第298轮·D2/D3 修复批 docs-search-ui（标签过滤接线+Enter 检索）——启用（部署后转绿·seed-3y D2/D3 判别）
  ["docs-search-ui", "./specs/docs-search-ui.mjs"],
  // 第299轮·文档管理全流程修复批 docs-full（行点击=阅读/管理态留位/列对齐/诚实计数/规模语义）——启用（部署后转绿）
  ["docs-full", "./specs/docs-full.mjs"],
  // 第290轮·侧栏折叠批——第296轮整合启用（部署后全量复跑口径）
  ["sidebar-collapse", "./specs/sidebar-collapse.mjs"],
  // 第292轮·相册管理枢纽+存储类型化批——第296轮整合启用
  ["album-manage-hub", "./specs/album-manage-hub.mjs"],
  // 第295轮·相册密码模态竞态修复批——第296轮整合启用（部署含 domain-photos-album-pw.js 版本）
  ["photos-album-pw-race", "./specs/photos-album-pw-race.mjs"],
  // 第296轮·回收站展示批——整合启用（部署后端名称批+前端后转绿）
  ["trash-display", "./specs/trash-display.mjs"],
  // 第297轮·三年态规模化探针批——注释态注册（不入 92 点基线套件；独立跑法：node ../../.localdata/seed-3y/run-scale-spec.mjs）
  // ["seed-3y-scale", "./specs/seed-3y-scale.mjs"],
  // 第302轮·四域平铺游戏库风格批（16:9 零裁切/悬停五信号/徽章真值）——整合启用
  ["tile-flat", "./specs/tile-flat.mjs"],
  // 第310轮·未点名界面打磨批 history-flat（视频播放历史平铺→封面网格 16:9，polish-js 排序11/D1-4）——整合启用（R5 独立复跑）
  ["history-flat", "./specs/history-flat.mjs"],
];

async function main() {
  console.log("E2E run " + RUN_TAG + "  target=" + BASE);
  const browser = await launch();
  const page = await newPage(browser);
  const ctx = makeCtx(page, browser);
  const reporter = new Reporter();
  let bootstrapErr = null;
  try {
    await forceLogin(page);
    console.log("bootstrap login OK");
  } catch (e) {
    bootstrapErr = e;
    console.log("bootstrap login FAILED: " + (e && e.message));
  }
  if (!bootstrapErr) {
    for (const [specId, modPath] of SPEC_FILES) {
      if (onlySpecs.length && !onlySpecs.includes(specId)) continue;
      const mod = await import(modPath);
      for (const p of (mod.points || [])) {
        if (pointFilter && !p.name.includes(pointFilter)) continue;
        const mark = ctx.results.length;
        // 注：超时计时器必须在 finally 清除——否则 240s 悬挂 setTimeout 拖住事件循环，进程退出被拖满超时时长。
        const t0 = Date.now();
        let err = null;
        let guard = null;
        try {
          await Promise.race([
            p.fn(ctx),
            new Promise((_, rej) => { guard = setTimeout(() => rej(new Error("point timeout " + POINT_TIMEOUT_MS + "ms")), POINT_TIMEOUT_MS); })
          ]);
        } catch (e) { err = e; }
        finally { if (guard) clearTimeout(guard); }
        const ms = Date.now() - t0;
        const asserts = ctx.results.slice(mark);
        const failedAsserts = asserts.filter(a => !a.pass);
        const pass = !err && failedAsserts.length === 0;
        reporter.rows.push({ name: p.name, ms, err: err ? String((err && err.message) || err) : (failedAsserts.length ? failedAsserts.map(a => a.name).join("; ") : null), asserts: asserts.length });
        console.log((pass ? "PASS " : "FAIL ") + "[" + specId + "] " + p.name + "  (" + ms + "ms, assertions=" + asserts.length + ")" + (err ? "  THREW: " + (err.message || err) : failedAsserts.length ? "  FAILED_ASSERTS: " + failedAsserts.map(a => a.name).join("; ") : ""));
      }
    }
  }
  // 报告：每功能点一行 + 断言明细（仅失败点）+ 末行总判定
  const lines = [];
  lines.push("E2E report " + RUN_TAG + "  target=" + BASE + "  spec=" + (onlySpecs.length ? onlySpecs.join(",") : "all") + (pointFilter ? "  point~" + pointFilter : ""));
  lines.push("=".repeat(72));
  if (bootstrapErr) lines.push("FAIL  bootstrap:login  :: " + (bootstrapErr.message || bootstrapErr));
  for (const r of reporter.rows) {
    lines.push((r.err ? "FAIL" : "PASS") + "  " + r.name + "  (" + r.ms + "ms, assertions=" + (r.asserts || 0) + ")" + (r.err ? "  :: " + r.err : ""));
  }
  const failDetail = ctx.results.filter(a => !a.pass);
  if (failDetail.length) {
    lines.push("-".repeat(72));
    lines.push("failed assertions:");
    failDetail.forEach(a => lines.push("  FAIL " + a.name + (a.extra ? "  — " + a.extra : "")));
  }
  const shots = (ctx.shotList || []).filter(Boolean);
  if (shots.length) { lines.push("-".repeat(72)); lines.push("screenshots (" + shots.length + "):"); shots.forEach(s => lines.push("  shots/" + s)); }
  const allOk = !bootstrapErr && reporter.rows.length > 0 && reporter.rows.every(r => !r.err);
  lines.push("=".repeat(72));
  lines.push(allOk ? "E2E_ALL_OK (" + reporter.rows.length + "/" + reporter.rows.length + ")" : "E2E_HAS_FAILURES (" + reporter.rows.filter(r => r.err).length + "/" + reporter.rows.length + (bootstrapErr ? " + bootstrap" : "") + ")");
  const reportText = lines.join("\n");
  const reportFile = path.join(HERE, "e2e-report-" + RUN_TAG + ".txt");
  fs.writeFileSync(reportFile, reportText + "\n", "utf8");
  console.log("");
  console.log(reportText);
  console.log("\nreport: " + reportFile);
  await browser.close().catch(() => {});
  process.exit(allOk ? 0 : 1); // 显式退出：防任何悬挂句柄拖住进程
}

main().catch(e => { console.error("RUNNER FATAL:", e); process.exitCode = 1; });
