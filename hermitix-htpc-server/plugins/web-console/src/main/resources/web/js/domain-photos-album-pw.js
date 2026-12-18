/* ===== js/domain-photos-album-pw.js — 图片域·相册密码面（解锁模态/令牌/423 重试链）
 * 2026-12-18 第295轮·相册密码模态竞态修复批：自 domain-photos-albums.js（783/800 余量不足＋本批修复增量）拆块——
 * 拆块先例=第290轮 photo-sidebar-tree.js / 第286轮 settings-storage.js；四件套接线=ASSETS 白名单（ConsoleResources）
 * + index.html script 表 + HX.photos 同名注册（app.js 别名表零改动）+ harness probes。本文件承接密码面全部：
 * ALBUM_PW 状态/令牌/openAlbumPw/closeAlbumPw/submitAlbumPw/albumPhotosApi/readAlbumPhotos/启动令牌载入。
 * 2026-12-16 批2（分册1 §4）语义保持：#albumPwModal 并入统一 #modal 体系；X-Space-Unlock 令牌、
 * hermitix_album_tokens 存储、8h 有效期提示文案逐字保持；423 重试链（loadPhotos 预检 + 解锁成功自动重试 +
 * readAlbumPhotos 423→解锁）环节不变；原生 prompt/confirm→Dialog 形态不变。
 *
 * 竞态修复（第295轮·seed-data 实证形态：readAlbumPhotos 423→openAlbumPw 模态重建竞态，E2E 实测 flaky——
 * 重建与输入/提交交错：已输口令被清、msg 被重置为空、错口令 423 网络证偶发丢失）：
 *  R-a 单实例守卫：ALBUM_PW_EPOCH 实例 epoch + ALBUM_PW_LIVE 活实例声明。openAlbumPw：
 *     ① 同 mode＋同目标实例在活 → 复用（仅 focus）不重建（护已输口令）；
 *     ② 异实例重建 → 旧实例声明先销毁，DOM 体由 Modal.open 替换，旧 onClose 经 epoch 校验失效
 *        （shell.js Modal.open 覆写 modalOnClose——孤儿回调永不触发，形态申报）。
 *  R-b 残留零副作用：submitAlbumPw 发起时携实例 epoch；await 归来后 epoch 已变或活实例消失
 *     （模态在网络往返期被重建/关闭）→ 不写 DOM、不存令牌、不重拉（残留调用无痕；用户意图已随模态生命周期终止）。
 *  R-c 解锁确定性串行：解锁成功 → settleAlbumPw()（模态关闭＋settle 点）→ 再 toast/ctx/loadPhotos/loadAlbums；
 *     readAlbumPhotos 423 先查令牌——请求在途令牌到达（并发解锁已成功）→ 携令牌直接重拉，不重建模态
 *     （灭 readAlbumPhotos 423→openAlbumPw 重建竞态窗口）；重拉仍 423（令牌过期/吊销）→ 清旧令牌再走正常解锁。
 *  R-d 失败可见（R2）：密码错/网络错写活实例 msg（写时重取 $("albumPwMsg")，禁孤儿元素）；
 *     ALBUM_PW_BUSY 在途守卫忽略二次提交（Enter＋点击双提交竞态）。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

// 第238轮：模态按钮与回车提交绑定 + 启动时载入已存解锁令牌
/* ===== 第238轮·§3 空间密码：相册解锁/设密（密钥只写不读，对齐 admin-config 口径）===== */
let ALBUM_PW_MODE = "";       // "unlock" | "set" | "clear"
let ALBUM_PW_TARGET = "";     // 目标相册 id
let ALBUM_TOKENS = {};        // albumId -> 解锁令牌（内存态；localStorage 存在 hermitix_album_tokens）

/* ===== 第295轮·竞态修复状态（形态见文件头 R-a/R-b/R-d） ===== */
let ALBUM_PW_EPOCH = 0;       // 实例 epoch：每次真实 open 递增；回调携 epoch 做陈旧校验
let ALBUM_PW_LIVE = null;     // 活实例 {epoch, mode, id}；null=无活实例（重建/关闭复位）
let ALBUM_PW_BUSY = false;    // 提交在途守卫：双提交（Enter＋点击竞态）忽略第二次

function loadAlbumTokens() {
  try { ALBUM_TOKENS = JSON.parse(localStorage.getItem("hermitix_album_tokens") || "{}") || {}; } catch (e) { ALBUM_TOKENS = {}; }
}

function saveAlbumTokens() {
  try { localStorage.setItem("hermitix_album_tokens", JSON.stringify(ALBUM_TOKENS)); } catch (e) {}
}

function albumToken(id) { return ALBUM_TOKENS[id] || ""; }

/* 批2（分册1 §4）：口令表单动态构建并入统一 #modal——元素 id/类名/data-i18n/文案与原第二模态一致；
   submitAlbumPw 仍经 $("albumPwInput")/$("albumPwMsg") 读写（动态构建后 id 仍在），423 解锁链代码零改动。
   差异披露：标题移入 #modal 头部 modalTitle；确定/取消按钮随表单行（原布局）；Tab 焦点陷阱由统一模态提供（新增，F3 §5.3 口径）。
   第295轮：R-a 单实例守卫＋R-c 残留解锁守卫＋R-d 在途守卫加入（表单构建语义逐字保持）。 */
function openAlbumPw(mode, id, name) {
  /* R-c：目标相册已解锁（令牌在手）且无活实例 → 陈旧 423/预检回调，不重建解锁模态扰 DOM。
     （令牌过期场景由 readAlbumPhotos 在 open 前清旧令牌，本守卫不死锁用户的再解锁路径。） */
  if (mode === "unlock" && albumToken(id) && !ALBUM_PW_LIVE) return;
  /* R-a 单实例守卫：同 mode＋同目标实例在活 → 复用（仅 focus），禁重建——护已输口令（seed-data 竞态实证窗口）。 */
  if (ALBUM_PW_LIVE && ALBUM_PW_LIVE.mode === mode && String(ALBUM_PW_LIVE.id) === String(id)) {
    const inp = $("albumPwInput");
    if (inp && inp.focus) inp.focus();
    return;
  }
  /* 异实例重建：旧实例声明先销毁——其 onClose 经 epoch 校验失效；旧片段与其绑定回调随 Modal.open 体替换消亡。 */
  const epoch = ++ALBUM_PW_EPOCH;
  ALBUM_PW_MODE = mode; ALBUM_PW_TARGET = id;
  const frag = document.createDocumentFragment();
  const hint = document.createElement("div");
  hint.id = "albumPwHint"; hint.className = "msg"; hint.style.marginBottom = "8px";
  frag.appendChild(hint);
  const row = document.createElement("div");
  row.className = "form-row";
  const input = document.createElement("input");
  input.id = "albumPwInput";
  input.type = "password";
  input.placeholder = "口令（6-128 位）";
  input.setAttribute("aria-label", "相册口令");
  input.style.width = "220px";
  const ok = document.createElement("button");
  ok.type = "button"; ok.id = "albumPwOk"; ok.className = "btn btn-sm";
  ok.setAttribute("data-i18n", "确定"); ok.textContent = T("确定");
  ok.onclick = () => submitAlbumPw();
  const cancel = document.createElement("button");
  cancel.type = "button"; cancel.id = "albumPwCancel"; cancel.className = "btn ghost btn-sm";
  cancel.setAttribute("data-i18n", "取消"); cancel.textContent = T("取消");
  cancel.onclick = () => closeAlbumPw();
  row.appendChild(input); row.appendChild(ok); row.appendChild(cancel);
  frag.appendChild(row);
  const msg = document.createElement("div");
  msg.id = "albumPwMsg"; msg.className = "msg"; msg.style.marginTop = "6px";
  frag.appendChild(msg);
  input.value = ""; msg.textContent = "";
  hint.textContent = mode === "unlock"
    ? ("相册「" + (name || id) + "」已加锁，输入口令解锁后查看（本次会话内有效 8 小时）")
    : (mode === "set" ? ("为相册「" + (name || id) + "」设置口令（6-128 位；设密后查看需先解锁）") : ("取消相册「" + (name || id) + "」的口令？取消后无需解锁即可查看"));
  input.addEventListener("keydown", (ev) => { if (ev.key === "Enter") submitAlbumPw(); });
  const titleText = mode === "unlock" ? T("解锁相册") : (mode === "set" ? T("设置相册口令") : T("取消相册口令"));
  Modal.open({
    title: titleText,
    bodyEl: frag,
    onClose: () => {
      /* R-a epoch 校验：仅当前实例可复位状态；孤儿旧回调（被后续 Modal.open 覆写或已触发）无害。 */
      if (ALBUM_PW_EPOCH === epoch) { ALBUM_PW_MODE = ""; ALBUM_PW_TARGET = ""; ALBUM_PW_LIVE = null; }
    }
  });
  ALBUM_PW_LIVE = { epoch: epoch, mode: mode, id: id };
  input.focus();
}

function closeAlbumPw() {
  /* R-b 残留防护：无活实例 → 不动共享模态（可能已属其他模态）；有活实例 → closeModal 触发 onClose（epoch 校验复位）。 */
  if (!ALBUM_PW_LIVE) return;
  closeModal();
}

/* R-c settle 点：模态关闭＋一个微任务排空——解锁成功与重拉照片链路的确定性串行边界。
   closeAlbumPw 同步（closeModal→onClose→epoch 校验复位）；await 为调用方/探针提供确定性断言点。 */
async function settleAlbumPw() {
  closeAlbumPw();
  await Promise.resolve();
}

async function submitAlbumPw() {
  if (ALBUM_PW_BUSY) return;   // R-d 在途守卫：双提交（Enter＋点击竞态）忽略第二次
  const input = $("albumPwInput"), msg = $("albumPwMsg");
  const pw = input ? input.value : "";
  /* 发起时快照：mode/target/epoch——await 归来后按 R-b 校验残留与否。 */
  const mode = ALBUM_PW_MODE, id = ALBUM_PW_TARGET, epoch = ALBUM_PW_EPOCH;
  if (!ALBUM_PW_LIVE || ALBUM_PW_LIVE.epoch !== epoch) return;  // 无活实例（模态已关）→ 不进入
  if (mode === "set" && (pw.length < 6 || pw.length > 128)) {
    if (msg) msg.textContent = T("口令长度须 6-128 位"); return;
  }
  if (mode !== "clear" && !pw) { if (msg) msg.textContent = T("请输入口令"); return; }
  ALBUM_PW_BUSY = true;
  try {
    if (mode === "unlock") {
      const { resp, body } = await api("/api/vision/albums/" + id + "/unlock", { method: "POST", body: JSON.stringify({ password: pw }) });
      /* R-b：网络往返期模态被重建/关闭 → 残留零副作用（不写 DOM、不存令牌、不重拉）。 */
      if (epoch !== ALBUM_PW_EPOCH || !ALBUM_PW_LIVE) return;
      if (resp.ok && body.data && body.data.token) {
        ALBUM_TOKENS[id] = body.data.token; saveAlbumTokens();
        /* R-c 确定性串行：模态先 settle，再 DOM 反馈与重拉照片链路。 */
        await settleAlbumPw();
        toast(T("已解锁"));
        const hit = (window.__ALBUMS || []).find(a => String(a.id) === String(id));
        const ctx = $("photoCtxName");
        if (ctx) ctx.textContent = hit ? (T("相册 · ") + hit.name) : T("相册");
        loadPhotos(); loadAlbums();
      } else {
        /* R-d 失败可见：密码错 → 活实例 msg（写时重取元素，禁孤儿——seed-data「msg 被重置为空」的写侧根治）。 */
        const m = $("albumPwMsg");
        if (m) m.textContent = (body && body.message) || T("口令不正确");
      }
    } else if (mode === "set") {
      const { resp, body } = await api("/api/vision/albums/" + id + "/password", { method: "PUT", body: JSON.stringify({ password: pw }) });
      if (epoch !== ALBUM_PW_EPOCH || !ALBUM_PW_LIVE) return;
      if (resp.ok) {
        await settleAlbumPw();
        toast(T("已设置口令（查看需解锁）")); delete ALBUM_TOKENS[id]; saveAlbumTokens(); loadAlbums();
      } else {
        const m = $("albumPwMsg");
        if (m) m.textContent = (body && body.message) || T("设置失败");
      }
    } else if (mode === "clear") {
      const { resp } = await api("/api/vision/albums/" + id + "/password", { method: "DELETE" });
      if (epoch !== ALBUM_PW_EPOCH || !ALBUM_PW_LIVE) return;
      if (resp.ok) {
        await settleAlbumPw();
        delete ALBUM_TOKENS[id]; saveAlbumTokens(); toast(T("已取消口令")); loadPhotos(); loadAlbums();
      } else {
        const m = $("albumPwMsg");
        if (m) m.textContent = T("取消失败");
      }
    }
  } catch (e) {
    /* R-d：网络错误 → 活实例 msg 可见（不静默）；残留（模态已关/重建）按 R-b 静默。 */
    if (epoch === ALBUM_PW_EPOCH && ALBUM_PW_LIVE) {
      const m = $("albumPwMsg");
      if (m) m.textContent = T("网络错误，请重试");
    }
  } finally {
    ALBUM_PW_BUSY = false;
  }
}

// 带解锁令牌请求相册内容（无令牌时直接请求，服务端 423 由调用方处理）
async function albumPhotosApi(id) {
  const tok = albumToken(id);
  const opts = {};
  if (tok) opts.headers = { "X-Space-Unlock": tok };
  return api("/api/vision/albums/" + id + "/photos", opts);
}

/* 读相册内容：423 → 弹解锁框（解锁成功后自动重试）
   第295轮 R-c：423 先查令牌——请求在途令牌到达（并发解锁已成功）→ 携令牌直接重拉，不重建模态
   （灭 readAlbumPhotos 423→openAlbumPw 重建竞态窗口——seed-data 实证竞态的代码行级根治点）；
   重拉仍 423（令牌过期/吊销）→ 清旧令牌再走正常解锁流程（openAlbumPw 的 unlock 守卫不因旧令牌死锁）。 */
async function readAlbumPhotos(id) {
  let r = await albumPhotosApi(id);
  if (r.resp.status === 423) {
    if (albumToken(id)) {
      r = await albumPhotosApi(id);
      if (r.resp.status !== 423) return r;
      delete ALBUM_TOKENS[id]; saveAlbumTokens(); /* 陈旧令牌清理：保证 openAlbumPw 可重建解锁框 */
    }
    const hit = (window.__ALBUMS || []).find(a => String(a.id) === String(id));
    openAlbumPw("unlock", id, hit ? hit.name : "");
    return null;
  }
  return r;
}
/* 批2：静态接线（ok/cancel/Enter/遮罩/Esc）随第二模态 DOM 删除——ok/cancel/Enter 移入 openAlbumPw 每次动态构建时绑定；
   遮罩点击/Esc 由统一模态既有路径承接（#modal 遮罩 data-act="close-modal" + app.js Esc→closeModal→onClose 复位）。
   启动时载入已存解锁令牌（hermitix_album_tokens）保持不变。 */
(function bindAlbumPwModal() {
  function ready(fn) {
    if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", fn);
    else fn();
  }
  ready(function () {
    loadAlbumTokens();
  });
})()

  HX.photos = Object.assign(HX.photos || {}, {
    /* 第295轮拆块：相册密码面注册归属不变（HX.photos；app.js 别名表零改动——同名） */
    loadAlbumTokens, saveAlbumTokens, albumToken,
    openAlbumPw, closeAlbumPw, submitAlbumPw, albumPhotosApi,
    readAlbumPhotos, settleAlbumPw,
  });
})()
