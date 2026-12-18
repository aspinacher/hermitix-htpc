// seed/seed-run.mjs — 播种批主入口：参数解析 / 模式分发（--seed|--wipe|--force）/ state / dry-run / 磁盘报告 / 资产清理。
// 用法见 seed-testdata.sh --help；失败不静默：任一步异常 → 非零退出 + 日志。
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { SeedApi } from "./seed-api.mjs";
import { buildPlan, SCALES } from "./seed-plan.mjs";
import { dirSizeBytes } from "./seed-gen.mjs";
import { seedVision, seedMusic, seedBooks, seedDocs, seedMedia, seedLearn } from "./seed-domains.mjs";
import { wipeAll, verifyZero, verifyAll, tableText } from "./seed-wipe.mjs";
import { sqlVolumeEnsure, sqlVolumeWipe, sqlVolumeCounts, resolveSeedUserId } from "./seed-sql.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(HERE, "../../..");
const DEFAULT_BASE = process.env.SEED_BASE || "http://10.110.120.10:18082";
const DEFAULT_USER = process.env.SEED_USER || "aspinacher";
const DEFAULT_PASS = process.env.SEED_PASS || "password";

function parseArgs(argv) {
  const o = { mode: "seed", scale: "base", dryRun: false, keepAssets: false, overrides: {}, only: null,
    base: DEFAULT_BASE, user: DEFAULT_USER, pass: DEFAULT_PASS,
    assetsDir: path.join(REPO_ROOT, ".localdata", "seed-assets"),
    stateFile: path.join(REPO_ROOT, ".localdata", "seed-work", "seed-state.json") };
  for (const a of argv) {
    if (a === "--help" || a === "-h") { o.help = true; continue; }
    if (a === "--seed") { o.mode = "seed"; continue; }
    if (a === "--wipe") { o.mode = "wipe"; continue; }
    if (a === "--force") { o.mode = "force"; continue; }
    if (a === "--dry-run") { o.dryRun = true; continue; }
    if (a === "--keep-assets") { o.keepAssets = true; continue; }
    const m = /^--([a-z-]+)=(.*)$/.exec(a);
    if (!m) throw new Error("未知参数: " + a + "（--help 看用法）");
    const [, k, v] = m;
    if (k === "scale") o.scale = v;
    else if (k === "base") o.base = v;
    else if (k === "user") o.user = v;
    else if (k === "pass") o.pass = v;
    else if (k === "assets-dir") o.assetsDir = path.resolve(v);
    else if (k === "state-file") o.stateFile = path.resolve(v);
    else if (k === "only") o.only = v;
    else if (["photos", "music", "videos", "books", "docs", "decks", "courses", "assignments", "albums", "playlists", "tags"].includes(k)) o.overrides[k] = v;
    else throw new Error("未知选项: --" + k);
  }
  return o;
}

function loadState(file) {
  try { return JSON.parse(fs.readFileSync(file, "utf8")); } catch (e) { return { scale: null, domains: {} }; }
}
function saveState(file, state) {
  state.updatedAt = new Date().toISOString();
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, JSON.stringify(state, null, 2), "utf8");
}

const fmtBytes = (n) => n >= 1048576 ? (n / 1048576).toFixed(1) + "MB" : n >= 1024 ? (n / 1024).toFixed(1) + "KB" : n + "B";
const ts = () => new Date().toISOString().slice(11, 19);

// 3y 磁盘预估系数（实测校准前的保守估计；真播 3y 归后续批次）
const EST = { photos: 0.9 * 1048576, musicTracks: 1.1 * 1048576, videos: 3.5 * 1048576, books: 0.8 * 1048576, docs: 0.06 * 1048576 };

const USAGE = [
  "seed-testdata.sh — dev01 测试数据播种批（SEED- 前缀·幂等·可整批 wipe）",
  "",
  "用法: seed-testdata.sh [模式] [选项]",
  "",
  "模式:",
  "  --seed          播种（默认；已播量≥目标的域 skip 并披露）",
  "  --wipe          删除全部 SEED- 前缀项（逐域 API 删 + 零残留验证）",
  "  --force         先 wipe 再重播",
  "",
  "体量:",
  "  --scale=base|3y 体量档（base=任务书体量；3y=三年态预设：照片300/音乐400轨/视频60/书籍120/文档600 等）",
  "  --photos=N --music=N --videos=N --books=N --docs=N --decks=N --courses=N --assignments=N --albums=N --playlists=N --tags=N",
  "  --dry-run       只输出计划+现状计数+磁盘预估，不写任何东西",
  "",
  "连接:",
  "  --base=URL --user=U --pass=P（默认 env SEED_BASE/SEED_USER/SEED_PASS 或 dev01 口径）",
  "  --only=vision,music,books,docs,media,learn  只跑部分域",
  "",
  "路径:",
  "  --assets-dir=DIR  资产生成目录（默认 <repo>/.localdata/seed-assets）",
  "  --state-file=F    state 文件（默认 <repo>/.localdata/seed-work/seed-state.json）",
  "  --keep-assets     播后不删本地资产（默认删）",
  "",
  "退出码: 0=成功且验证表全 OK；1=失败或验证缺口。日志经 stdout（调用方 tee）。",
].join("\n");

async function main() {
  const o = parseArgs(process.argv.slice(2));
  if (o.help) { console.log(USAGE); return 0; }
  const log = (domain, msg) => console.log("[" + ts() + "] [" + domain + "] " + msg);
  const state = loadState(o.stateFile);
  const api = new SeedApi(o.base, o.user, o.pass);
  await api.login();
  log("auth", "登录 OK base=" + o.base + " user=" + o.user);

  if (o.mode === "wipe") {
    log("sql", "wipe：体量面清理（SQL 直插行·API wipe 前执行——SEED 视频行还在→可识别）");
    const uidWipe = await resolveSeedUserId(o.user, log);
    await sqlVolumeWipe(uidWipe, log);
    await wipeAll(api, state, log);
    saveState(o.stateFile, state);
    const residues = await verifyZero(api, log);
    return residues.length ? 1 : 0;
  }

  const plan = buildPlan(o.scale, o.overrides);
  if (state.scale && state.scale !== o.scale) {
    log("scale", "体量档切换 " + state.scale + " → " + o.scale + "：域状态重置（体量转换幂等口径·防 trashedIdx 跨档误用）");
    state.scale = o.scale;
    state.domains = {};
  }
  state.scale ||= o.scale;

  if (o.mode === "force") {
    log("force", "--force：先 wipe 再重播");
    await wipeAll(api, state, log);
    saveState(o.stateFile, state);
  }

  if (o.dryRun) {
    console.log("");
    console.log("=== DRY-RUN 计划（scale=" + o.scale + "·不写任何东西） ===");
    console.log(JSON.stringify(plan, null, 2));
    const counts = {};
    try {
      const photos = await api.listAll("/api/vision/photos", { limit: 500 });
      counts.visionPhotos = photos.filter((p) => /SEED-/.test(p.objectKey || "")).length;
      const albums = await api.listAll("/api/vision/albums", { limit: 500 });
      counts.visionAlbums = albums.filter((a) => a.name.startsWith("SEED-")).length;
      const tracks = await api.listAll("/api/music/tracks", { limit: 500 });
      counts.musicTracks = tracks.filter((t) => (t.title || "").startsWith("SEED-")).length;
      const books = await api.listAll("/api/books", { limit: 500 });
      const bi = books.items || (Array.isArray(books) ? books : []);
      counts.books = bi.filter((b) => (b.title || "").startsWith("SEED-")).length;
      const docs = await api.listAll("/api/docs", { limit: 500 });
      const di = docs.items || (Array.isArray(docs) ? docs : []);
      counts.docs = di.filter((d) => (d.title || "").startsWith("SEED-")).length;
      const media = await api.listAll("/api/media", { pageParam: "page", limit: 500, itemsOf: (d) => (d && d.items) || [] });
      counts.media = media.filter((x) => ((x.titleRaw || x.title) || "").startsWith("SEED-")).length;
      const decks = await api.get("/api/learn/decks");
      counts.learnDecks = (Array.isArray(decks) ? decks : []).filter((d) => (d.name || "").startsWith("SEED-")).length;
    } catch (e) { log("dry", "现状计数部分失败: " + e.message); }
    console.log("现状 SEED- 计数: " + JSON.stringify(counts));
    const est = plan.photos * EST.photos + plan.musicTracks * EST.musicTracks + plan.videos * EST.videos + plan.books * EST.books + plan.docs * EST.docs;
    console.log("磁盘预估（生成资产·保守系数）: " + fmtBytes(est));
    if (o.scale === "3y") {
      const reuseNote = "①播放历史~" + plan.playbackHistory + "/通知~" + plan.notifications + " 无 API 创建端点——SQL 直插（绕过应用写路径·仅体量面）或播种事件自然产生；";
      const dedupNote = "②资产去重口径：vision 照片按内容哈希去重→必须逐张唯一字节（生成器色相旋转保障，300 索引内不重复）；音乐/书籍/文档按名/键去重→理论可基础资产×变体字节复用，本实现仍逐索引唯一生成（" + fmtBytes(est) + " ≤ 2GB 预算内·无需复用）；";
      console.log("3y 披露: " + reuseNote + dedupNote + "③真播 3y 归后续批次。");
    }
    console.log("=== DRY-RUN 结束 ===");
    return 0;
  }

  fs.mkdirSync(o.assetsDir, { recursive: true });
  const domains = o.only ? o.only.split(",").map((s) => s.trim()).filter(Boolean) : ["vision", "music", "books", "docs", "media", "learn"];
  const t0 = Date.now();
  for (const d of domains) {
    const td = Date.now();
    log("domain", "── " + d + " 开始");
    if (d === "vision") await seedVision(api, plan, o.assetsDir, state, log);
    else if (d === "music") await seedMusic(api, plan, o.assetsDir, state, log);
    else if (d === "books") await seedBooks(api, plan, o.assetsDir, state, log);
    else if (d === "docs") await seedDocs(api, plan, o.assetsDir, state, log);
    else if (d === "media") await seedMedia(api, plan, o.assetsDir, state, log);
    else if (d === "learn") await seedLearn(api, plan, o.assetsDir, state, log);
    else throw new Error("未知域: " + d);
    saveState(o.stateFile, state);
    log("domain", "── " + d + " 完成（" + ((Date.now() - td) / 1000).toFixed(1) + "s）");
  }

  let sqlVol = null;
  if (plan.playbackHistory > 0 || plan.notifications > 0) {
    sqlVol = await sqlVolumeEnsure(api, plan, log, o.user);
    saveState(o.stateFile, state);
  }

  console.log("");
  console.log("=== 播后验证表（scale=" + o.scale + "） ===");
  const rows = await verifyAll(api, plan, state, log);
  if (sqlVol) {
    const c = await sqlVolumeCounts(sqlVol.uid);
    rows.push({ domain: "volume", item: "播放历史(用户行)", target: plan.playbackHistory, actual: c.historyUserTotal, ok: c.historyUserTotal === plan.playbackHistory });
    rows.push({ domain: "volume", item: "通知(SEED行)", target: plan.notifications, actual: c.notifSeed, ok: c.notifSeed === plan.notifications });
  }
  console.log(tableText(rows));
  const misses = rows.filter((r) => !r.ok);
  console.log(misses.length ? "验证缺口: " + misses.length + " 项" : "验证表全部 OK");

  const assetBytes = dirSizeBytes(o.assetsDir);
  log("disk", "生成资产占用: " + fmtBytes(assetBytes) + "（" + o.assetsDir + "）");
  if (!o.keepAssets) {
    fs.rmSync(o.assetsDir, { recursive: true, force: true });
    log("disk", "本地资产已清理（用毕即删）；服务端存储占用≈各域 file_size 合计（见验证表体量）");
  }
  saveState(o.stateFile, state);
  log("done", "总耗时 " + ((Date.now() - t0) / 1000).toFixed(1) + "s");
  return misses.length ? 1 : 0;
}

main().then((code) => process.exit(code)).catch((err) => {
  console.error("[FATAL] " + (err && err.stack || err));
  process.exit(1);
});
