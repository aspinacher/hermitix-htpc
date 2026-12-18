// seed/seed-gen.mjs — 资产生成器：ffmpeg 照片/音乐/视频 + 书籍（Gutenberg 网络源/本地/EPUB）+ 文档（md/最小合法 pdf）+ LRC。
// 全部确定性（同参数→同字节）：复跑幂等的基础；vision 照片字节唯一性由 seed-plan 色相旋转保障。
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { photoSpec, trackSpec, videoSpec, bookSpec, docSpec, pad } from "./seed-plan.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
export const EPUB_SCRIPT = path.join(HERE, "make_epub.py");

export function runTool(cmd, args, timeoutMs = 180000) {
  const r = spawnSync(cmd, args, { timeout: timeoutMs, encoding: "utf8", windowsHide: true });
  return { ok: r.status === 0, code: r.status, stderr: String(r.stderr || "").slice(-800), signal: r.signal };
}

export function dirSizeBytes(dir) {
  let total = 0;
  if (!fs.existsSync(dir)) return 0;
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    total += e.isDirectory() ? dirSizeBytes(p) : fs.statSync(p).size;
  }
  return total;
}

const mkdirp = (p) => { fs.mkdirSync(p, { recursive: true }); return p; };

/* ===== 照片 ===== */
export function genPhoto(i, assetsDir, ffmpeg = "ffmpeg") {
  const spec = photoSpec(i);
  const out = path.join(mkdirp(path.join(assetsDir, "photos")), spec.file);
  // 第297轮：hue 后追加逐索引亮度 eq（灰度系源唯一字节保障——见 seed-plan photoSpec 注）
  const args = ["-y", "-f", "lavfi", "-i", spec.filter, "-frames:v", "1", "-vf", "hue=h=" + spec.hue + ":s=0.85,eq=brightness=" + spec.bright.toFixed(4)];
  if (spec.fmt === "jpg") args.push("-q:v", String(spec.quality));
  if (spec.fmt === "webp") args.push("-quality", String(spec.quality));
  args.push(out);
  const r = runTool(ffmpeg, args, 120000);
  if (!r.ok || !fs.existsSync(out)) throw new Error("照片生成失败 i=" + i + " " + spec.file + ": " + r.stderr);
  return { file: out, spec };
}

/* ===== 音乐 ===== */
export function genTrack(i, plan, assetsDir, ffmpeg = "ffmpeg") {
  const spec = trackSpec(i, plan);
  const out = path.join(mkdirp(path.join(assetsDir, "music", spec.dir)), spec.file);
  const sin = (f) => ["-f", "lavfi", "-i", "sine=frequency=" + f + ":sample_rate=" + spec.rate + ":duration=" + spec.dur];
  const args = ["-y"].concat(sin(spec.f1), sin(spec.f2));
  if (spec.withNoise) args.push("-f", "lavfi", "-i", "anoisesrc=color=pink:amplitude=0.15:duration=" + spec.dur + ":sample_rate=" + spec.rate);
  args.push("-filter_complex", spec.withNoise ? "[0:a][1:a][2:a]amix=inputs=3:duration=first:normalize=0[a]" : "[0:a][1:a]amix=inputs=2:duration=first:normalize=0[a]");
  args.push("-map", "[a]");
  if (spec.fmt === "flac") args.push("-c:a", "flac");
  else args.push("-c:a", "libmp3lame", "-b:a", "160k");
  args.push(out);
  const r = runTool(ffmpeg, args, 240000);
  if (!r.ok || !fs.existsSync(out)) throw new Error("音乐生成失败 i=" + i + " " + spec.file + ": " + r.stderr);
  return { file: out, spec };
}

/* ===== 视频 ===== */
export function genVideo(i, assetsDir, ffmpeg = "ffmpeg") {
  const spec = videoSpec(i);
  const out = path.join(mkdirp(path.join(assetsDir, "videos")), spec.file);
  const srcFilter = spec.src === "gradients"
    ? "gradients=s=" + spec.w + "x" + spec.h + ":c0=#" + ((i * 91) % 0xFFFFFF).toString(16).padStart(6, "0") + ":c1=#" + ((i * 57) % 0xFFFFFF).toString(16).padStart(6, "0") + ":speed=0.01"
    : spec.src + "=size=" + spec.w + "x" + spec.h + ":";
  const args = ["-y", "-f", "lavfi", "-i", srcFilter.replace(/:$/, ""), "-f", "lavfi", "-i", "sine=frequency=330:sample_rate=44100:duration=" + spec.dur,
    "-map", "0:v", "-map", "1:a", "-vf", "hue=h=" + spec.hue + ":s=0.9", "-t", String(spec.dur),
    "-c:v", "libx264", "-preset", "veryfast", "-crf", "30", "-pix_fmt", "yuv420p",
    "-c:a", "aac", "-b:a", "96k", "-shortest", "-movflags", "+faststart", out];
  const r = runTool(ffmpeg, args, 600000);
  if (!r.ok || !fs.existsSync(out)) throw new Error("视频生成失败 i=" + i + " " + spec.file + ": " + r.stderr);
  return { file: out, spec };
}

/* ===== 确定性正文（本地书/文档共用） ===== */
function mulberry32(a) { return function () { a |= 0; a = (a + 0x6D2B79F5) | 0; let t = Math.imul(a ^ (a >>> 15), 1 | a); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; }; }
const WORDS = ["system", "data", "tide", "bridge", "map", "season", "river", "ridge", "light", "wind", "seed", "ring", "harbor", "star", "sand", "tundra", "market", "pendulum", "ripple", "cloud", "signal", "valley", "compass", "lantern", "meadow", "frost", "ember", "delta", "summit", "current"];

export function paragraph(rng, sentences) {
  const parts = [];
  for (let s = 0; s < sentences; s++) {
    const words = [];
    const n = 6 + Math.floor(rng() * 8);
    for (let w = 0; w < n; w++) words.push(WORDS[Math.floor(rng() * WORDS.length)]);
    const cap = words.join(" ");
    parts.push(cap.charAt(0).toUpperCase() + cap.slice(1) + ".");
  }
  return parts.join(" ");
}

export function genTextBook(i, title, chapterCount, seedSalt = 0) {
  const rng = mulberry32((i + 1) * 7919 + seedSalt);
  const lines = [title, "=".repeat(Math.min(60, title.length)), "", "SEED test book " + (i + 1) + " — generated placeholder literature (deterministic).", ""];
  for (let c = 1; c <= chapterCount; c++) {
    lines.push("Chapter " + c, "------------");
    for (let p = 0; p < 3; p++) lines.push(paragraph(rng, 5), "");
  }
  return lines.join("\n");
}

/* ===== 书籍 ===== */
export async function genBook(i, plan, assetsDir, opts = {}) {
  const spec = bookSpec(i, plan);
  const dir = mkdirp(path.join(assetsDir, "books"));
  const out = path.join(dir, spec.file);
  const notes = [];
  if (spec.isGutenberg) {
    const urls = ["https://www.gutenberg.org/files/" + spec.gutenbergId + "/" + spec.gutenbergId + "-0.txt",
      "https://www.gutenberg.org/files/" + spec.gutenbergId + "/" + spec.gutenbergId + ".txt"];
    let bytes = null;
    for (const u of urls) {
      try {
        const ctl = new AbortController();
        const timer = setTimeout(() => ctl.abort(), opts.gutenbergTimeoutMs || 30000);
        const res = await fetch(u, { signal: ctl.signal, headers: { "User-Agent": "hermitix-seed/1.0 (test data)" } });
        clearTimeout(timer);
        if (res.ok) { const buf = Buffer.from(await res.arrayBuffer()); if (buf.length > 1000) { bytes = buf; notes.push("gutenberg " + spec.gutenbergId + " OK (" + buf.length + "B)"); break; } }
        notes.push("gutenberg " + u + " -> HTTP " + res.status);
      } catch (err) { notes.push("gutenberg " + u + " -> " + (err && err.message)); }
    }
    if (bytes) { fs.writeFileSync(out, bytes); return { file: out, spec, notes, placeholder: false }; }
    notes.push("gutenberg " + spec.gutenbergId + " 全部失败 -> 占位文本（披露）");
    fs.writeFileSync(out, "SEED placeholder book. Gutenberg fetch failed; deterministic placeholder content follows.\n\n" + genTextBook(i, spec.title, 3, 11), "utf8");
    return { file: out, spec, notes, placeholder: true };
  }
  if (spec.fmt === "epub") {
    const py = process.env.SEED_PYTHON || (process.platform === "win32" ? "python" : "python3");
    const r = runTool(py, [EPUB_SCRIPT, out, spec.title, String(i + 1)], 60000);
    if (!r.ok) throw new Error("EPUB 生成失败（需 python + make_epub.py）: " + r.stderr);
    notes.push("epub 由本地 python zipfile 生成（mimetype 首条目 stored·过服务端嗅探双判）");
    return { file: out, spec, notes, placeholder: false };
  }
  const text = genTextBook(i, spec.title, spec.fmt === "md" ? 4 : 6);
  fs.writeFileSync(out, text, "utf8");
  return { file: out, spec, notes, placeholder: false };
}

/* ===== 文档 ===== */
export function genDoc(i, plan, assetsDir) {
  const spec = docSpec(i, plan);
  const dir = mkdirp(path.join(assetsDir, "docs"));
  const out = path.join(dir, spec.file);
  if (spec.fmt === "md") {
    const rng = mulberry32((i + 1) * 104729);
    const lines = ["# " + spec.title, "", "> SEED test document " + (i + 1) + " — deterministic markdown placeholder.", ""];
    for (let s = 1; s <= 4; s++) lines.push("## Section " + s, "", paragraph(rng, 6), "");
    fs.writeFileSync(out, lines.join("\n"), "utf8");
    return { file: out, spec };
  }
  fs.writeFileSync(out, buildMinimalPdf(spec.title, ["SEED test document " + (i + 1) + " (pdf).", "Generated by seed-testdata; minimal valid PDF.", "Offset marker: " + (i + 1) + "."]));
  return { file: out, spec };
}

function pdfEsc(s) {
  let out = "";
  for (const ch of String(s)) {
    if (ch === "\\" || ch === "(" || ch === ")") out += "\\" + ch;
    else out += ch;
  }
  return out;
}

export function buildMinimalPdf(title, bodyLines) {
  const streamLines = ["BT", "/F1 14 Tf", "72 720 Td", "(" + pdfEsc(title) + ") Tj", "0 -28 Td"];
  for (const l of bodyLines) { streamLines.push("(" + pdfEsc(l) + ") Tj", "0 -18 Td"); }
  streamLines.push("ET");
  const stream = streamLines.join("\n");
  const objs = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>",
    "<< /Length " + Buffer.byteLength(stream, "latin1") + " >>\nstream\n" + stream + "\nendstream",
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
  ];
  let out = "%PDF-1.4\n";
  const offsets = [];
  objs.forEach((o, idx) => { offsets.push(Buffer.byteLength(out, "latin1")); out += (idx + 1) + " 0 obj\n" + o + "\nendobj\n"; });
  const xref = Buffer.byteLength(out, "latin1");
  out += "xref\n0 " + (objs.length + 1) + "\n0000000000 65535 f \n" + offsets.map((o) => String(o).padStart(10, "0") + " 00000 n \n").join("");
  out += "trailer\n<< /Size " + (objs.length + 1) + " /Root 1 0 R >>\nstartxref\n" + xref + "\n%%EOF\n";
  return Buffer.from(out, "latin1");
}

/* ===== 歌词 ===== */
export function genLyrics(assetsDir) {
  const dir = mkdirp(path.join(assetsDir, "lyrics"));
  const out = path.join(dir, "SEED-lyrics.lrc");
  const lines = ["[00:00.00]SEED 歌词文件 — 播种测试数据", "[00:04.50]第二行：LRC 时间轴测试", "[00:09.00]第三行：hermitix music lyrics", "[00:13.50]第四行：seed data verified", "[00:18.00]第五行：end of seeded lyrics"];
  fs.writeFileSync(out, lines.join("\n") + "\n", "utf8");
  return out;
}