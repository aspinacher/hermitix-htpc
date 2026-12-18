// seed/seed-sql.mjs — 体量面 SQL 直插模块（第297轮·3y 批）：播放历史/通知无 API 创建端点 →
// 经 dev01 MySQL（docker exec -i hermitix-run-mysql-1）直插 SEED- 体量行。
// 披露：绕过应用写路径·仅体量面；全部行 SEED- 可识别可整批清除（wipe 语义覆盖）。
// 通道：本地 ssh（BatchMode 密钥）→ stdin 喂 SQL（嵌套引号必翻车纪律：一律不走内联 -e）。
// 幂等：先 COUNT 现状→只补缺额；确定性编号（SEED-HIST-#####/SEED-NOTIF-###）复跑不叠行。
import { spawn } from "node:child_process";

const SSH = process.env.SEED_SSH || (process.platform === "win32" ? "D:/SoftWare/Git/usr/bin/ssh.exe" : "ssh");
const SSH_TARGET = process.env.SEED_SSH_TARGET || "root@10.110.120.10";
const MYSQL_CONTAINER = process.env.SEED_MYSQL_CONTAINER || "hermitix-run-mysql-1";
const MYSQL_USER = process.env.SEED_MYSQL_USER || "hermitix";
const MYSQL_PASS = process.env.SEED_MYSQL_PASS || "hermitix";
const MYSQL_DB = process.env.SEED_MYSQL_DB || "hermitix_server";

const q = (s) => String(s).replace(/'/g, "''");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** 经 ssh stdin 向 dev01 MySQL 执行 SQL（多语句·逐行输出）。返回 {rows: string[][], stdout}。 */
export async function mysqlRun(sql, { timeoutMs = 300000 } = {}) {
  const remote = ["docker", "exec", "-i", MYSQL_CONTAINER, "mysql", "-u" + MYSQL_USER, "-p" + MYSQL_PASS,
    "--default-character-set=utf8mb4", "-N", "-B", MYSQL_DB].join(" ");
  return new Promise((resolve, reject) => {
    const child = spawn(SSH, ["-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=12", "-o", "StrictHostKeyChecking=no", SSH_TARGET, remote], { windowsHide: true });
    let out = "", err = "", settled = false;
    const timer = setTimeout(() => { if (!settled) { settled = true; child.kill(); reject(new Error("mysqlRun 超时 " + timeoutMs + "ms")); } }, timeoutMs);
    child.stdout.on("data", (d) => { out += d; });
    child.stderr.on("data", (d) => { err += d; });
    child.on("error", (e) => { if (!settled) { settled = true; clearTimeout(timer); reject(new Error("ssh 启动失败: " + e.message)); } });
    child.on("close", (code) => {
      if (settled) return;
      settled = true; clearTimeout(timer);
      const errLines = err.split("\n").filter((l) => l && !/Using a password/i.test(l));
      if (code !== 0) return reject(new Error("mysql 退出码 " + code + ": " + errLines.slice(-3).join(" | ")));
      const rows = out.split("\n").filter((l) => l.length > 0).map((l) => l.split("\t"));
      resolve({ rows, stdout: out });
    });
    child.stdin.write(sql);
    child.stdin.end();
  });
}

/** 解析播种用户 id（users.id 字符串形态·music_play_history/media_item 实证 user_id=字符串 id）。 */
export async function resolveSeedUserId(username, log) {
  const { rows } = await mysqlRun("SELECT id FROM users WHERE username='" + q(username) + "';");
  if (!rows.length) throw new Error("用户不存在: " + username);
  const uid = rows[0][0];
  log("sql", "播种用户 " + username + " → user_id=" + uid);
  return uid;
}

/** 播放历史体量：真实 SEED 视频行（item_id=media_item SEED 行）+ 合成行 SEED-HIST-##### 补足 target。
 *  唯一键 uk_playback_user_item(user_id,item_id) 之下单用户行数=不同 item 数——合成行是体量面的必要形态（披露）。
 *  last_played_at 以 NOW() 为锚按索引确定性回布（≈2.4 年跨度·三年态语义）。 */
/** 播放历史体量：真实 SEED 视频行（item_id=media_item SEED 行·行 id=item_id UUID 天然唯一）+ 合成行 SEED-HIST-#####
 *  补足 target（行 id=SEED-H##### 全局编号·与 item_id 同序）。唯一键 uk_playback_user_item(user_id,item_id) 之下
 *  单用户行数=不同 item 数——合成行是体量面的必要形态（披露）。last_played_at 以 NOW() 为锚按索引确定性回布（≈2.4 年跨度）。
 *  第297轮三修：①真实行基=在播 SEED 视频全数（原误以「已有行」为基→真实行恒 0）②行 id 全局编号（原 chunk 相对→复跑主键撞）
 *  ③synNeeded=target−真实行−现存合成行（原 target−真实行→有底行时双插）。 */
export async function sqlHistoryEnsure(uid, target, log) {
  const real = (await mysqlRun("SELECT id FROM media_item WHERE title_raw LIKE 'SEED-%';")).rows.map((r) => r[0]);
  const existing = new Set((await mysqlRun("SELECT item_id FROM playback_record WHERE user_id='" + q(uid) + "';")).rows.map((r) => r[0]));
  // ① 真实视频行：缺哪条补哪条（行 id=item_id）
  const missingReal = real.filter((id) => !existing.has(id));
  for (let c = 0; c < missingReal.length; c += 250) {
    const chunk = missingReal.slice(c, c + 250);
    const values = chunk.map((id) => {
      // 行 id=item_id（UUID 天然唯一·免编号撞）
      return "(('" + q(id) + "'), '" + q(uid) + "', '" + q(id) + "', NULL, NULL, DATE_SUB(NOW(), INTERVAL 7200 SECOND))";
    });
    await mysqlRun("INSERT INTO playback_record (id, user_id, item_id, position_seconds, duration_seconds, last_played_at) VALUES " + values.join(",") + ";");
    log("sql", "播放历史真实视频行补插 " + Math.min(c + 250, missingReal.length) + "/" + missingReal.length);
  }
  // ② 合成行：现存数与目标核算（id 扫描跳过现存·SEED-H##### 与 item_id 同序全局唯一）
  const existingSyn = (await mysqlRun("SELECT COUNT(*) FROM playback_record WHERE user_id='" + q(uid) + "' AND item_id LIKE 'SEED-HIST-%';")).rows[0][0];
  const synNeeded = Math.max(0, target - real.length - Number(existingSyn));
  const existingNow = new Set((await mysqlRun("SELECT item_id FROM playback_record WHERE user_id='" + q(uid) + "';")).rows.map((r) => r[0]));
  const missingSyn = [];
  for (let i = 1; missingSyn.length < synNeeded && i <= 99999; i++) {
    const id = "SEED-HIST-" + String(i).padStart(5, "0");
    if (!existingNow.has(id)) missingSyn.push(i);
  }
  if (missingSyn.length < synNeeded) throw new Error("合成历史编号不足: 需 " + synNeeded + " 仅 " + missingSyn.length);
  let inserted = 0;
  for (let c = 0; c < missingSyn.length; c += 250) {
    const chunk = missingSyn.slice(c, c + 250);
    const values = chunk.map((i) => {
      const id = "SEED-HIST-" + String(i).padStart(5, "0");
      const pos = i % 11 === 0 ? "NULL" : String((i * 37) % 1800);
      const dur = String(600 + ((i * 97) % 1800));
      const ago = i * 15000 + (i % 7) * 137;
      return "('SEED-H" + String(i).padStart(5, "0") + "', '" + q(uid) + "', '" + q(id) + "', " + pos + ", " + dur + ", DATE_SUB(NOW(), INTERVAL " + ago + " SECOND))";
    });
    await mysqlRun("INSERT INTO playback_record (id, user_id, item_id, position_seconds, duration_seconds, last_played_at) VALUES " + values.join(",") + ";");
    inserted += chunk.length;
    log("sql", "播放历史补插 " + inserted + "/" + missingSyn.length);
  }
  const total = (await mysqlRun("SELECT COUNT(*) FROM playback_record WHERE user_id='" + q(uid) + "';")).rows[0][0];
  const realNow = Number(total) - Number(existingSyn) - inserted;
  log("sql", "播放历史完成：真实视频行 " + realNow + " + 合成 " + (Number(existingSyn) + inserted) + " → 用户行合计 " + total + "（目标 " + target + "）");
  return { realRows: realNow, syntheticTotal: Number(existingSyn) + inserted, userTotal: Number(total) };
}
/** 通知体量：SEED-NOTIF-### dedup_key 编号·severity/category 轮转· occurred_at 回布≈2 年·每3条留1未读。 */
export async function sqlNotifEnsure(uid, target, log) {
  const existing = new Set((await mysqlRun("SELECT dedup_key FROM notification WHERE dedup_key LIKE 'SEED-NOTIF-%';")).rows.map((r) => r[0]));
  const missing = [];
  for (let i = 1; missing.length < Math.max(0, target - existing.size) && i <= 9999; i++) {
    const k = "SEED-NOTIF-" + String(i).padStart(3, "0");
    if (!existing.has(k)) missing.push(i);
  }
  const SEV = ["info", "normal", "warning"];
  const CAT = ["system", "vision", "music", "books", "docs", "media", "learn", "storage"];
  let inserted = 0;
  for (let c = 0; c < missing.length; c += 100) {
    const chunk = missing.slice(c, c + 100);
    const values = chunk.map((i) => {
      const k = "SEED-NOTIF-" + String(i).padStart(3, "0");
      const sev = SEV[i % 3], cat = CAT[i % CAT.length];
      const ago = i * 219000;
      const readAt = i % 3 === 0 ? "NULL" : "DATE_SUB(NOW(), INTERVAL " + (ago - 3600) + " SECOND)";
      const title = "SEED-Notif-" + String(i).padStart(3, "0") + " 三年态体量通知";
      const body = "SQL 直插体量行（绕过应用写路径·仅体量面·批次297）";
      return "((NULL), '" + q(uid) + "', '" + sev + "', '" + cat + "', 'SeedVolumeEvent', '" + q(title) + "', '" + q(body) + "', NULL, '" + q(k) + "', " + readAt + ", DATE_SUB(NOW(), INTERVAL " + ago + " SECOND), NULL)";
    });
    await mysqlRun("INSERT INTO notification (id, user_id, severity, category, event_type, title, body, payload_json, dedup_key, read_at, occurred_at, expires_at) VALUES " + values.join(",") + ";");
    inserted += chunk.length;
    log("sql", "通知补插 " + inserted + "/" + missing.length);
  }
  const total = (await mysqlRun("SELECT COUNT(*) FROM notification WHERE dedup_key LIKE 'SEED-NOTIF-%';")).rows[0][0];
  log("sql", "通知完成：SEED 行合计 " + total + "（目标 " + target + "）");
  return { inserted, seedTotal: Number(total) };
}

/** 播后计数（验证表用）：{historyUserTotal, historySeedSynthetic, notifSeed}。 */
export async function sqlVolumeCounts(uid) {
  const h = Number((await mysqlRun("SELECT COUNT(*) FROM playback_record WHERE user_id='" + q(uid) + "';")).rows[0][0]);
  const hs = Number((await mysqlRun("SELECT COUNT(*) FROM playback_record WHERE user_id='" + q(uid) + "' AND item_id LIKE 'SEED-HIST-%';")).rows[0][0]);
  const n = Number((await mysqlRun("SELECT COUNT(*) FROM notification WHERE dedup_key LIKE 'SEED-NOTIF-%';")).rows[0][0]);
  return { historyUserTotal: h, historySeedSynthetic: hs, notifSeed: n };
}

/** wipe 语义覆盖：清 SEED 体量行（合成历史+SEED 视频引用行+SEED 通知）。在 API wipe 之前调用（SEED 视频行还在→可识别）。 */
export async function sqlVolumeWipe(uid, log) {
  const r1 = (await mysqlRun("DELETE FROM playback_record WHERE user_id='" + q(uid) + "' AND (item_id LIKE 'SEED-HIST-%' OR item_id IN (SELECT id FROM (SELECT id FROM media_item WHERE title_raw LIKE 'SEED-%') t));")).stdout;
  const r2 = (await mysqlRun("DELETE FROM notification WHERE dedup_key LIKE 'SEED-NOTIF-%';")).stdout;
  const left = await sqlVolumeCounts(uid);
  log("sql", "体量面清理完成：剩余 用户历史行=" + left.historyUserTotal + " SEED通知=" + left.notifSeed + "（期望 0/0）");
  if (left.historyUserTotal !== 0 || left.notifSeed !== 0) throw new Error("体量面清理不净: " + JSON.stringify(left));
  return left;
}

/** 总入口（seed-run 集成）：uid 解析→历史→通知。 */
export async function sqlVolumeEnsure(api, plan, log, username) {
  const uid = await resolveSeedUserId(username || "aspinacher", log);
  log("sql", "披露：播放历史/通知无 API 创建端点 → SQL 直插（绕过应用写路径·仅体量面·dev01 MySQL）");
  const hist = plan.playbackHistory > 0 ? await sqlHistoryEnsure(uid, plan.playbackHistory, log) : null;
  const notif = plan.notifications > 0 ? await sqlNotifEnsure(uid, plan.notifications, log) : null;
  return { uid, hist, notif };
}