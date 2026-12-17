/* ===== web/player-audio-derive.js — MED-14 音轨派生（路径A·转码派生单音轨产物；2026-12-17 自 player-features.js 拆分）=====
 * 拆分原因：两批特性叠加后 player-features.js 超 800 行铁律（830 行，node LF 口径）→ 按「超限须新建文件」
 * 惯例拆出本文件（先例：player.js→player-features.js、domain-music.js→music-ktv.js）。
 * 加载序：index.html 中必须位于 /static/player.js 与 /static/player-features.js 之后
 *（运行时依赖 player.js 的 api/selected/currentProfile/setStatus 与 T() 包装；
 *  player-features.js 的 renderAudioList 渲染每行时调用 appendDeriveButton）。
 * 铁律不变：只加控件不改播链——本文件只做「派生提交 + 进度轮询」，与 attach/retry/proxy/record 零交互。
 */

// ---------------- MED-14 音轨派生（路径A·转码链复用）----------------
// 派生 = POST /api/transcode {item_id, profile, audio_track_index}（服务端 -map 0:v:0 -map 0:a:<n>，
// 产物落独立前缀 transcode/{item}/{profile}@a{n}/）；完成后 play 端点按当前用户偏好自动指向派生产物。
// 轮询与左侧「转码选中」同口径（2s 间隔），但独立计时器——不触碰 transcodeSelected 既有逻辑。

// 派生控件：按当前所选 HLS profile 生成该音轨的单音轨产物；由 renderAudioList（player-features.js）每行调用。
function appendDeriveButton(row, tr) {
  const drv = document.createElement("button");
  drv.className = "ghost"; drv.type = "button";
  drv.textContent = T("派生");
  const canDerive = tr.trackIndex != null;
  drv.disabled = !canDerive;
  drv.title = canDerive
    ? T("按当前所选 HLS profile 派生该音轨的单音轨产物")
    : T("该音轨未登记轨道序号，无法派生");
  drv.onclick = () => deriveAudioTrack(tr);
  row.appendChild(drv);
}

function pollAudioDerive(taskId) {
  const started = Date.now();
  const timer = setInterval(async () => {
    try {
      const t = await api("GET", "/api/transcode/" + taskId);
      if (t.status === "done") {
        clearInterval(timer);
        setStatus(T("音轨派生完成，点「播放选中」即以该音轨播放"));
      } else if (t.status === "failed" || t.status === "cancelled") {
        clearInterval(timer);
        setStatus(T("音轨派生失败：") + (t.errorMsg || T("未知原因")), true);
      } else if (Date.now() - started > 10 * 60 * 1000) {
        clearInterval(timer);
        setStatus(T("音轨派生超时，请稍后刷新查看"), true);
      } else {
        setStatus(T("音轨派生中… ") + (t.progress || 0) + "%");
      }
    } catch (e) {
      clearInterval(timer);
      setStatus(T("查询派生进度失败：") + e.message, true);
    }
  }, 2000);
}

async function deriveAudioTrack(tr) {
  const it = selected();
  if (!it) return;
  // 客户端守卫镜像服务端校验（MediaEndpoints.submitTranscode：非负整数 + hls 类型）
  if (tr.trackIndex == null) { setStatus(T("该音轨未登记轨道序号，无法派生"), true); return; }
  const prof = currentProfile();
  if (!prof) { setStatus(T("请先选择转码 profile"), true); return; }
  if (String(prof.type || "").toLowerCase() !== "hls") { setStatus(T("音轨派生仅支持 hls 类型 profile"), true); return; }
  try {
    const r = await api("POST", "/api/transcode", { item_id: it.id, profile: prof.id, audio_track_index: tr.trackIndex });
    setStatus(T("音轨派生任务已提交：") + r.task_id);
    pollAudioDerive(r.task_id);
  } catch (e) { setStatus(T("音轨派生提交失败：") + e.message, true); }
}
