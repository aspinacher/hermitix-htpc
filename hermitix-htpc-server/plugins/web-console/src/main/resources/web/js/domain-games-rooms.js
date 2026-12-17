/* ===== js/domain-games-rooms.js — 游戏域·联机房间（房间/信令/心跳/输入测试）
 * 2026-12-16 批1：自 app.js（4693 行）拆分——机械移动 + 指定修复（主册 §3/§6；归属见批1 manifest）。
 * 2026-12-16 批2：邀请链接降级展示的 prompt×2→Dialog.prompt（只读展示语义不变，fire-and-forget）。
 * 2026-12-16 games-C-live：房间 live UI 扩展（presence 成员面板/观战视角切换/断线自动重连/房间结束清理/
 *   邀请降级面板 C6/房间状态筛选 B7 前端）——行为冻结：既有房间逻辑零语义变更，新增均为附加调用/新函数/动态 DOM。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

/* ---------- 联机房间（C1-C8） ---------- */
let ROOM_CODE = "", ROOM_ROLE = "", ROOM_WS = null, ROOM_HB = null;
let ROOM_SEQ = 0, ROOM_FRAME = 0, ROOM_INBOX = 0, ME_ID = "";
/* games-C-live 扩展状态（全部新增；既有状态行零改动）。 */
let ROOM_LAST = {}, ROOM_PEERS = {}, ROOM_OUTBOX = 0, ROOM_SIG_RX = 0, ROOM_LAST_STATE_AT = 0;
let ROOM_WS_INTENTIONAL = false, ROOM_RECONNECT_TIMER = null, ROOM_RECONNECT_TRIES = 0;
let ROOM_PEERS_BOX = null, ROOM_CTRL_BOX = null, ROOM_FILTER_SEL = null, ROOM_STATUS_FILTER = "";
const ROOM_RECONNECT_MAX = 5;
function roleText(role) { return ({ host: T("房主"), guest: T("访客"), observer: T("观战") })[role] || role; }
function roomStatusText(s) { return ({ waiting: T("等待中"), ready: T("已准备"), playing: T("进行中"), ended: T("已结束") })[s] || s || "-"; }
async function myUserId() {
  if (ME_ID) return ME_ID;
  try {
    const r = await api("/api/auth/me");
    if (r.resp.ok) {
      // /api/auth/me 形态：data.user.{userId,username,...}（tokenPayload 包装）；防御性兼容裸对象
      const d = r.body.data || r.body || {};
      const u = d.user || d;
      ME_ID = String(u.userId != null ? u.userId : (u.id != null ? u.id : ""));
    }
  } catch (e) {}
  return ME_ID;
}
async function loadRooms() {
  const tb = $("roomTable");
  if (!tb) return;
  const tbody = tb.querySelector("tbody");
  tbody.innerHTML = "";
  roomStatusFilterMount();
  let rows = [];
  try {
    const r = await api("/api/rooms");
    rows = r.resp.ok ? (r.body.data || []) : [];
  } catch (e) { toast(T("加载失败"), false); } /* 第283轮·R2：网络失败补反馈 */
  /* games-C-live（B7 前端）：GET /api/rooms 无状态参数（LobbyEndpoints.roomsList→listMine 实读确认），
     状态字段在每行 roomMap.status——故为纯前端过滤。 */
  if (ROOM_STATUS_FILTER) rows = rows.filter(rm => String((rm && rm.status) || "") === ROOM_STATUS_FILTER);
  const me = await myUserId();
  rows.forEach(rm => {
    const tr = document.createElement("tr");
    const role = String(rm.hostId) === me ? T("房主") : (String(rm.guestId) === me ? T("访客") : T("对端"));
    const tdCode = document.createElement("td"); tdCode.innerHTML = "<b>" + esc(rm.code || "-") + "</b>"; tr.appendChild(tdCode);
    const tdSt = document.createElement("td"); tdSt.textContent = roomStatusText(rm.status); tr.appendChild(tdSt);
    const tdRole = document.createElement("td"); tdRole.textContent = role; tr.appendChild(tdRole);
    const tdOp = document.createElement("td");
    tdOp.appendChild(mkGhostSm(T("进入"), () => roomEnter(rm.code, "")));
    tdOp.appendChild(mkGhostSm(T("观战"), () => roomEnter(rm.code, "observer")));
    tr.appendChild(tdOp);
    tbody.appendChild(tr);
  });
  const emp = $("roomEmpty");
  if (emp) emp.classList.toggle("hide", rows.length > 0);
}
function roomMsg(text, ok) {
  const m = $("roomMsg");
  if (!m) return;
  m.textContent = text || "";
  m.style.color = ok === false ? "var(--color-anno, #c33)" : "";
}
function roomConn(text, ok) {
  const m = $("roomConn");
  if (!m) return;
  m.textContent = text || "";
  m.style.color = ok === false ? "var(--color-anno, #c33)" : (ok === true ? "var(--color-ok, #2a2)" : "");
}
function roomLogAdd(text) {
  const tb = $("roomLogTable");
  if (!tb) return;
  const tbody = tb.querySelector("tbody");
  const tr = document.createElement("tr");
  const ts = new Date();
  const pad = (n) => String(n).padStart(2, "0");
  const td1 = document.createElement("td");
  td1.textContent = pad(ts.getHours()) + ":" + pad(ts.getMinutes()) + ":" + pad(ts.getSeconds());
  const td2 = document.createElement("td");
  td2.textContent = text;
  tr.appendChild(td1); tr.appendChild(td2);
  tbody.insertBefore(tr, tbody.firstChild);
  while (tbody.children.length > 30) tbody.removeChild(tbody.lastChild);
}
function roomKvRender(room) {
  const box = $("roomKv");
  if (!box || !room) return;
  const me = ME_ID;
  const isHost = String(room.hostId) === me;
  const pairs = [
    [T("房间码"), room.code || "-"],
    [T("状态"), roomStatusText(room.status)],
    [T("我的身份"), roleText(ROOM_ROLE)],
    [T("房主"), String(room.hostId || "-")],
    [T("访客"), room.guestId ? String(room.guestId) : T("空缺")],
    [T("准备状态"), (room.hostReady ? "host✓" : "host✗") + " / " + (room.guestReady ? "guest✓" : "guest✗")],
    [T("收到输入帧"), String(ROOM_INBOX)],
    [T("游戏"), room.gameTitle || room.gameId || T("未指定")],
    [T("已发送输入帧"), String(ROOM_OUTBOX)],
    [T("信令帧（收）"), String(ROOM_SIG_RX)],
    [T("最近状态帧"), ROOM_LAST_STATE_AT ? new Date(ROOM_LAST_STATE_AT).toLocaleTimeString() : T("无")]
  ];
  box.innerHTML = pairs.map(p => "<dt>" + esc(p[0]) + "</dt><dd>" + esc(p[1]) + "</dd>").join("");
}
async function roomCreateUi() {
  const r = await api("/api/rooms", { method: "POST", body: JSON.stringify({}) });
  if (!r.resp.ok) { toast(T("建房失败：") + ((r.body && r.body.message) || r.resp.status), false); return; }
  const d = r.body.data || {};
  toast(T("房间已创建：") + (d.code || "?"));
  roomLogAdd(T("创建房间 ") + (d.code || "?"));
  if (d.code) await roomEnter(String(d.code), "");
  loadRooms();
}
async function roomJoinUi() {
  const code = ((($("roomCodeJoin") || {}).value) || "").trim();
  if (!/^\d{6}$/.test(code)) { toast(T("房间码须为 6 位数字")); return; }
  const r = await api("/api/rooms/" + encodeURIComponent(code) + "/join", { method: "POST" });
  if (!r.resp.ok) { toast(T("加入失败：") + ((r.body && r.body.message) || r.resp.status), false); return; }
  toast(T("已加入房间 ") + code);
  await roomEnter(code, "");
  loadRooms();
}
async function roomEnter(code, asObserve) {
  if (!code) return;
  const r = await api("/api/rooms/" + encodeURIComponent(code));
  if (!r.resp.ok) { toast(T("房间不存在或不可用：HTTP ") + r.resp.status, false); return; }
  const room = r.body.data || {};
  ROOM_CODE = String(room.code || code);
  const me = await myUserId();
  if (String(room.hostId) === me) ROOM_ROLE = "host";
  else if (room.guestId != null && String(room.guestId) === me) ROOM_ROLE = "guest";
  else ROOM_ROLE = "observer";
  $("roomDetail").classList.remove("hide");
  const inv = $("roomInvite");
  if (inv) inv.textContent = T("邀请链接：") + location.origin + "/#games（房间码 " + ROOM_CODE + "）";
  roomLogAdd(T("进入房间 ") + ROOM_CODE + T("，身份：") + roleText(ROOM_ROLE));
  roomKvRender(room);
  ROOM_LAST = room || {}; ROOM_OUTBOX = 0; ROOM_SIG_RX = 0; ROOM_LAST_STATE_AT = 0;
  roomLiveMount(); roomPeersSeed(ROOM_LAST);
  roomWsOpen();
}
function roomWsOpen() {
  ROOM_WS_INTENTIONAL = false;
  roomWsClose(true);
  try {
    const proto = location.protocol === "https:" ? "wss:" : "ws:";
    const ws = new WebSocket(proto + "//" + location.host + "/ws/room?token=" + encodeURIComponent(token));
    ROOM_WS = ws;
    ws.onopen = () => {
      ws.send(JSON.stringify({ type: "join-room", code: ROOM_CODE, role: ROOM_ROLE }));
      roomConn(T("信令已连接（") + roleText(ROOM_ROLE) + "）", true);
    };
    ws.onmessage = (ev) => {
      let m = null;
      try { m = JSON.parse(ev.data); } catch (e) { return; }
      roomWsHandle(m);
    };
    ws.onclose = () => { if (ROOM_WS === ws) { ROOM_WS = null; roomConn(T("信令已断开"), false); roomWsScheduleReconnect(); roomLiveControlsRender(); } };
    ws.onerror = () => { /* onclose 跟随 */ };
  } catch (e) { roomConn(T("信令连接失败：") + (e.message || e), false); }
  roomHbStart();
}
function roomWsClose(silent) {
  if (ROOM_RECONNECT_TIMER) { clearTimeout(ROOM_RECONNECT_TIMER); ROOM_RECONNECT_TIMER = null; }
  if (ROOM_HB) { clearInterval(ROOM_HB); ROOM_HB = null; }
  if (ROOM_WS) {
    const ws = ROOM_WS;
    ROOM_WS = null;
    try { ws.onclose = null; ws.onmessage = null; ws.onopen = null; ws.onerror = null; ws.close(); } catch (e) {}
    if (!silent) roomConn(T("信令已断开"), false);
  }
}
/* 第286轮·A1-1：心跳失败计数——连续 2 次失败才给一次可见反馈（状态条一次·禁风暴）；成功即清零。 */
let ROOM_HB_FAILS = 0;
function roomHbFail() {
  ROOM_HB_FAILS += 1;
  if (ROOM_HB_FAILS === 2) roomMsg(T("加载失败"), false); /* 仅一次：同一失败段内后续失败不重复刷屏；恢复成功清零后可再报 */
}
function roomHbStart() {
  if (ROOM_HB) clearInterval(ROOM_HB);
  ROOM_HB_FAILS = 0;
  ROOM_HB = setInterval(() => {
    if (ROOM_CODE && ROOM_WS && ROOM_WS.readyState === 1) {
      /* games-C-live：心跳响应含最新 roomMap（LobbyRoomService.heartbeat 实读）——顺带做房间结束清理探测。 */
      /* 第286轮·A1-1：心跳失败不再静默（原空 catch=房间状态静默冻结无感知）——状态条可见反馈。 */
      api("/api/rooms/" + encodeURIComponent(ROOM_CODE) + "/heartbeat", { method: "POST" })
        .then(rr => {
          if (rr && rr.resp.ok) {
            ROOM_HB_FAILS = 0;
            if (rr.body && rr.body.data && rr.body.data.status === "ended") roomRoomEnded(T("心跳检测"));
          } else roomHbFail();
        })
        .catch(() => roomHbFail());
    }
  }, 60000);
}
function roomWsHandle(m) {
  if (!m || !m.type) return;
  roomLiveObserve(m);
  if (m.type === "joined") {
    if (m.room) { ROOM_CODE = String(m.room.code || ROOM_CODE); roomKvRender(m.room); }
    roomLogAdd(T("已加入信令房间"));
    return;
  }
  if (m.type === "presence") {
    roomLogAdd(T("成员变动：") + (m.event || "?") + " by " + (m.by || "?") + (m.role ? " (" + roleText(m.role) + ")" : ""));
    return;
  }
  if (m.type === "signal") {
    roomLogAdd(T("信令转发：") + (m.from || "?") + " → " + (m.to || "?"));
    return;
  }
  if (m.type === "input") {
    ROOM_INBOX += 1;
    roomLogAdd(T("输入帧 #") + (m.seq != null ? m.seq : "?") + T(" from ") + (m.from || "?"));
    roomKvRender(null);
    api("/api/rooms/" + encodeURIComponent(ROOM_CODE)).then(rr => { if (rr.resp.ok) roomKvRender(rr.body.data || {}); }).catch(() => {});
    return;
  }
  if (m.type === "state") {
    roomLogAdd(T("状态帧 frame=") + (m.frame != null ? m.frame : "?"));
    return;
  }
  if (m.type === "error") {
    roomLogAdd(T("服务端错误：") + (m.message || "?"));
    toast(T("信令错误：") + (m.message || "?"), false);
    return;
  }
  if (m.type === "pong") return;
  roomLogAdd(String(m.type));
}
async function roomReadyToggle() {
  if (!ROOM_CODE) return;
  const r = await api("/api/rooms/" + encodeURIComponent(ROOM_CODE));
  if (!r.resp.ok) return;
  const room = r.body.data || {};
  const me = ME_ID;
  const isHost = String(room.hostId) === me;
  const cur = isHost ? !!room.hostReady : !!room.guestReady;
  const r2 = await api("/api/rooms/" + encodeURIComponent(ROOM_CODE) + "/ready", { method: "POST", body: JSON.stringify({ ready: !cur }) });
  toast(r2.resp.ok ? (!cur ? T("已准备") : T("已取消准备")) : T("操作失败"), r2.resp.ok);
  const r3 = await api("/api/rooms/" + encodeURIComponent(ROOM_CODE));
  if (r3.resp.ok) roomKvRender(r3.body.data || {});
}
function roomInputTest() {
  if (!ROOM_WS || ROOM_WS.readyState !== 1) { toast(T("信令未连接"), false); return; }
  if (ROOM_ROLE === "observer") { toast(T("观战身份不能发送输入"), false); return; }
  ROOM_SEQ += 1; ROOM_OUTBOX += 1;
  ROOM_WS.send(JSON.stringify({ type: "input", seq: ROOM_SEQ, buttons: 1, ts: Date.now() }));
  roomLogAdd(T("已发送测试输入 #") + ROOM_SEQ);
}
function roomStateBeat() {
  if (!ROOM_WS || ROOM_WS.readyState !== 1) { toast(T("信令未连接"), false); return; }
  if (ROOM_ROLE !== "host") { toast(T("仅房主可广播状态帧"), false); return; }
  ROOM_SEQ += 1; ROOM_FRAME += 1;
  ROOM_WS.send(JSON.stringify({ type: "state", frame: ROOM_FRAME, seq: ROOM_SEQ }));
  roomLogAdd(T("已广播状态帧 frame=") + ROOM_FRAME);
}
async function roomLeaveUi() {
  if (!ROOM_CODE) return;
  ROOM_WS_INTENTIONAL = true;
  const r = await api("/api/rooms/" + encodeURIComponent(ROOM_CODE) + "/leave", { method: "POST" });
  roomWsClose(true);
  ROOM_RECONNECT_TRIES = 0; ROOM_PEERS = {}; ROOM_LAST = {};
  roomLogAdd(T("已离开房间"));
  ROOM_CODE = ""; ROOM_ROLE = "";
  const detail = $("roomDetail");
  if (detail) detail.classList.add("hide");
  loadRooms();
  toast(r.resp.ok ? T("已离开房间") : T("离开请求失败（可能房间已结束）"), r.resp.ok);
}
function roomCopyInvite() {
  if (!ROOM_CODE) { toast(T("尚未进入房间")); return; }
  const text = location.origin + "/#games 房间码 " + ROOM_CODE;
  if (navigator.clipboard && navigator.clipboard.writeText) {
    navigator.clipboard.writeText(text).then(() => toast(T("邀请链接已复制"))).catch(() => { Dialog.prompt({ title: T("邀请链接："), value: text }); });
  } else Dialog.prompt({ title: T("邀请链接："), value: text });
}

/* ===== games-C-live：房间 live UI 扩展（presence/观战切换/重连/结束清理/邀请降级/状态筛选） =====
 * 行为冻结：以下全部为新函数；对既有函数的接入点均为附加调用（见各接入行注释与文件头注）。
 * DOM 纪律：动态元素不分配 id（smoke id-refs 机校只认 HTML 静态声明），引用经模块级变量。
 * harness 纪律：stub DOM 无 insertBefore/parentNode/nextSibling——所有 DOM 插入均带 typeof 守卫。 */
/* ---------- presence 成员面板 ---------- */
function roomPeersSeed(room) {
  ROOM_PEERS = {};
  const me = ME_ID;
  if (room && room.hostId != null) ROOM_PEERS[String(room.hostId)] = { role: "host", st: String(room.hostId) === me ? "on" : "?" };
  if (room && room.guestId != null) ROOM_PEERS[String(room.guestId)] = { role: "guest", st: String(room.guestId) === me ? "on" : "?" };
  roomPeersRender();
}
function roomPeersTrack(m) {
  const by = String((m && m.by) || "");
  if (!by) return;
  const ev = String((m && m.event) || "");
  const cur = ROOM_PEERS[by] || { role: String((m && m.role) || "?"), st: "?" };
  if (m.role) cur.role = m.role;
  if (ev === "join" || ev === "ready") cur.st = "on";
  else if (ev === "leave" || ev === "kick") cur.st = "off";
  ROOM_PEERS[by] = cur;
  roomPeersRender();
}
function roomPeersRender() {
  const box = ROOM_PEERS_BOX;
  if (!box) return;
  const stText = { on: T("在线"), off: T("离线"), "?": T("未确认") };
  const rows = Object.keys(ROOM_PEERS).sort().map(uid => {
    const p = ROOM_PEERS[uid];
    return "<div>" + esc(roleText(p.role)) + " #" + esc(uid) + " — <b>" + esc(stText[p.st] || p.st) + "</b></div>";
  });
  box.innerHTML = "<b>" + T("房间成员") + "：</b>" + (rows.length ? rows.join("") : esc(T("暂无成员信息")));
}
/* ---------- live 面板挂载（roomDetail 内幂等动态插入） ---------- */
function roomLiveMount() {
  const detail = $("roomDetail");
  if (!detail) return;
  if (!ROOM_PEERS_BOX) {
    ROOM_PEERS_BOX = document.createElement("div");
    ROOM_PEERS_BOX.className = "msg";
    ROOM_PEERS_BOX.style.marginTop = "6px";
  }
  if (!ROOM_CTRL_BOX) {
    ROOM_CTRL_BOX = document.createElement("div");
    ROOM_CTRL_BOX.className = "form-row";
    ROOM_CTRL_BOX.style.cssText = "margin-top:6px;flex-wrap:wrap";
  }
  if (ROOM_PEERS_BOX.parentNode !== detail) {
    const kv = $("roomKv");
    if (kv && kv.nextSibling && typeof detail.insertBefore === "function") detail.insertBefore(ROOM_PEERS_BOX, kv.nextSibling);
    else if (typeof detail.appendChild === "function") detail.appendChild(ROOM_PEERS_BOX);
  }
  if (ROOM_CTRL_BOX.parentNode !== detail) {
    if (ROOM_PEERS_BOX.nextSibling && typeof detail.insertBefore === "function") detail.insertBefore(ROOM_CTRL_BOX, ROOM_PEERS_BOX.nextSibling);
    else if (typeof detail.appendChild === "function") detail.appendChild(ROOM_CTRL_BOX);
  }
  roomLiveControlsRender();
}
/* ---------- 控制条：观战视角切换/邀请/手动重连 ---------- */
function roomLiveControlsRender() {
  const box = ROOM_CTRL_BOX;
  if (!box || !ROOM_CODE) return;
  box.innerHTML = "";
  if (ROOM_ROLE !== "observer") box.appendChild(mkGhostSm(T("切观战视角"), roomRoleSwitchToObserver));
  else if (roomIsParticipant()) box.appendChild(mkGhostSm(T("恢复参与视角"), roomRoleSwitchBack));
  box.appendChild(mkGhostSm(T("邀请对端…"), roomInviteUi));
  const wsAlive = ROOM_WS && ROOM_WS.readyState === 1;
  if (!wsAlive && ROOM_RECONNECT_TRIES >= ROOM_RECONNECT_MAX) box.appendChild(mkGhostSm(T("立即重连"), roomReconnectNow));
}
function roomIsParticipant() {
  const r = ROOM_LAST || {};
  const me = String(ME_ID || "");
  return String(r.hostId || "") === me || (r.guestId != null && String(r.guestId) === me);
}
function roomRoleSwitchToObserver() {
  if (!ROOM_CODE || ROOM_ROLE === "observer") return;
  ROOM_ROLE = "observer";
  roomLogAdd(T("已切换观战视角（只读）"));
  roomKvRender(ROOM_LAST || null);
  roomLiveControlsRender();
  roomWsOpen();
}
function roomRoleSwitchBack() {
  if (!ROOM_CODE) return;
  const r = ROOM_LAST || {};
  const me = String(ME_ID || "");
  const next = String(r.hostId || "") === me ? "host" : (String(r.guestId || "") === me ? "guest" : "observer");
  if (next === ROOM_ROLE) return;
  ROOM_ROLE = next;
  roomLogAdd(T("已恢复参与视角（") + roleText(ROOM_ROLE) + "）");
  roomKvRender(r);
  roomLiveControlsRender();
  roomWsOpen();
}
/* ---------- 断线自动重连（退避 2/4/8/16/30s，上限 ROOM_RECONNECT_MAX 次） ---------- */
function roomWsScheduleReconnect() {
  if (!ROOM_CODE || ROOM_WS_INTENTIONAL) return;
  if (ROOM_RECONNECT_TRIES >= ROOM_RECONNECT_MAX) {
    roomConn(T("信令断开，自动重连已达上限（") + ROOM_RECONNECT_MAX + T(" 次）——可手动重连"), false);
    return;
  }
  ROOM_RECONNECT_TRIES += 1;
  const delay = Math.min(30000, 2000 * Math.pow(2, ROOM_RECONNECT_TRIES - 1));
  roomConn(T("信令已断开，") + Math.round(delay / 1000) + T(" 秒后自动重连（第 ") + ROOM_RECONNECT_TRIES + T(" 次）…"), false);
  if (ROOM_RECONNECT_TIMER) clearTimeout(ROOM_RECONNECT_TIMER);
  ROOM_RECONNECT_TIMER = setTimeout(() => {
    ROOM_RECONNECT_TIMER = null;
    if (!ROOM_CODE || ROOM_WS_INTENTIONAL) return;
    roomLogAdd(T("自动重连中（第 ") + ROOM_RECONNECT_TRIES + T(" 次）…"));
    roomWsOpen();
  }, delay);
}
function roomReconnectNow() {
  if (!ROOM_CODE) return;
  ROOM_RECONNECT_TRIES = 0;
  if (ROOM_RECONNECT_TIMER) { clearTimeout(ROOM_RECONNECT_TIMER); ROOM_RECONNECT_TIMER = null; }
  roomLogAdd(T("手动重连中…"));
  roomWsOpen();
}
function roomReconnectAbort() {
  ROOM_RECONNECT_TRIES = ROOM_RECONNECT_MAX;
  if (ROOM_RECONNECT_TIMER) { clearTimeout(ROOM_RECONNECT_TIMER); ROOM_RECONNECT_TIMER = null; }
  roomLiveControlsRender();
}
/* ---------- 房间结束/被踢清理 ---------- */
function roomSessionClose(headText, reason) {
  if (!ROOM_CODE && !ROOM_WS) return;
  ROOM_WS_INTENTIONAL = true;
  roomWsClose(true);
  roomLogAdd(headText + (reason ? "：" + reason : ""));
  toast(headText, false);
  ROOM_CODE = ""; ROOM_ROLE = ""; ROOM_PEERS = {}; ROOM_LAST = {}; ROOM_RECONNECT_TRIES = 0;
  if (ROOM_PEERS_BOX) ROOM_PEERS_BOX.innerHTML = "";
  const detail = $("roomDetail");
  if (detail) detail.classList.add("hide");
  loadRooms();
}
function roomRoomEnded(reason) { roomSessionClose(T("房间已结束"), reason); }
/* ---------- WS live 观察器（roomWsHandle 顶部单点接入：presence/计数/终态错误） ---------- */
function roomLiveObserve(m) {
  if (!m || !m.type) return;
  if (m.type === "joined") {
    ROOM_RECONNECT_TRIES = 0;
    ROOM_LAST = m.room || ROOM_LAST || {};
    roomPeersSeed(ROOM_LAST);
    roomLiveControlsRender();
    return;
  }
  if (m.type === "presence") {
    const ev = String(m.event || "");
    if (ev === "end") { if (!ROOM_WS_INTENTIONAL) roomSessionClose(T("房间已结束"), m.by ? "by #" + m.by : ""); return; }
    if (ev === "kick" && ME_ID && String(m.by || "") === String(ME_ID)) { roomSessionClose(T("你已被移出房间"), ""); return; }
    roomPeersTrack(m);
    if (ev === "ready") roomLiveRefreshKv();
    return;
  }
  if (m.type === "signal") { ROOM_SIG_RX += 1; return; }
  if (m.type === "state") { ROOM_LAST_STATE_AT = Date.now(); return; }
  if (m.type === "error") {
    const s = String(m.message || "");
    if (s.indexOf("房间已结束") >= 0 || s.indexOf("房间不存在") >= 0) roomRoomEnded(s);
    else if (s.indexOf("不匹配") >= 0 || s.indexOf("首条消息") >= 0 || s.indexOf("会话身份异常") >= 0) roomReconnectAbort();
  }
}
function roomLiveRefreshKv() {
  if (!ROOM_CODE) return;
  api("/api/rooms/" + encodeURIComponent(ROOM_CODE)).then(rr => {
    if (rr && rr.resp.ok) { ROOM_LAST = rr.body.data || ROOM_LAST; roomKvRender(ROOM_LAST); }
  }).catch(() => {});
}
/* ---------- C6 邀请降级面板（二维码缺口待裁——零依赖纪律；链接复制+房间码降级） ---------- */
function roomInviteUi() {
  if (!ROOM_CODE) { toast(T("尚未进入房间")); return; }
  const link = location.origin + "/#games";
  const body = document.createElement("div");
  const l1 = document.createElement("div");
  l1.className = "msg";
  l1.textContent = T("邀请链接（复制后发给对端；对端在「联机房间」卡输入房间码加入）：");
  const inp = document.createElement("input");
  inp.type = "text"; inp.readOnly = true; inp.value = link; inp.style.width = "100%";
  inp.onfocus = () => { if (inp.select) inp.select(); };
  const l2 = document.createElement("div");
  l2.className = "msg";
  l2.style.marginTop = "8px";
  l2.innerHTML = "<b>" + T("房间码") + "：</b>" + esc(ROOM_CODE);
  /* C6 扫码即入（com-shell 收尾批）：qrcode-generator（MIT，web/qrcode.js，vendor 落点同 epub/jszip）把邀请文本渲染为二维码。
   * QR 内容=roomCopyInvite 同款文本（链接 + 房间码）；库缺失/渲染失败保留原降级文案兜底（行为零回归）。
   * 中文内容需 UTF-8 编码——qrcode.js 默认 stringToBytes 按 0xff 截断，改用内置 UTF-8 函数（官方 qrcode_UTF8.js 同口径）。 */
  const l3 = document.createElement("div");
  l3.className = "msg";
  l3.style.marginTop = "8px";
  let qrRendered = false;
  try {
    const qf = globalThis.qrcode;
    if (typeof qf === "function") {
      if (qf.stringToBytesFuncs && qf.stringToBytesFuncs["UTF-8"]) qf.stringToBytes = qf.stringToBytesFuncs["UTF-8"];
      const qr = qf(0, "M");
      qr.addData(location.origin + "/#games 房间码 " + ROOM_CODE);
      qr.make();
      const qrBox = document.createElement("div");
      qrBox.className = "qr-box";
      const qrImg = document.createElement("img");
      qrImg.src = qr.createDataURL(4, 4);
      qrImg.alt = T("邀请二维码");
      qrBox.appendChild(qrImg);
      body.appendChild(qrBox);
      l3.textContent = T("对端扫码即得邀请链接与房间码（在「联机房间」卡输入房间码加入）。");
      qrRendered = true;
    }
  } catch (e) { qrRendered = false; }
  if (!qrRendered) {
    l3.textContent = T("二维码生成依赖第三方库，按零依赖纪律暂不引入；当前以「链接复制 + 房间码」降级展示（扫码即入待库引入后补齐）。");
  }
  body.appendChild(l1); body.appendChild(inp); body.appendChild(l2); body.appendChild(l3);
  Modal.open({
    title: T("邀请对端…"),
    bodyEl: body,
    actions: [
      { label: T("复制邀请链接"), kind: "primary", onClick: () => { Modal.close(); roomCopyInvite(); } },
      { label: T("act.cancel"), kind: "ghost", onClick: () => Modal.close() }
    ]
  });
}
/* ---------- 房间状态筛选（B7 前端；GET /api/rooms 无状态参数→纯前端过滤） ---------- */
function roomStatusFilterMount() {
  const tb = $("roomTable");
  if (!tb || ROOM_FILTER_SEL) return;
  const wrap = tb.parentNode;
  const card = wrap ? wrap.parentNode : null;
  if (!card || typeof card.insertBefore !== "function") return;
  const row = document.createElement("div");
  row.className = "form-row";
  row.style.cssText = "margin-bottom:8px;flex-wrap:wrap";
  const lab = document.createElement("span");
  lab.className = "msg";
  lab.textContent = T("按状态筛选房间") + "：";
  ROOM_FILTER_SEL = document.createElement("select");
  ROOM_FILTER_SEL.setAttribute("aria-label", T("按状态筛选房间"));
  [["", T("全部状态")], ["waiting", T("等待中")], ["playing", T("进行中")]].forEach(pair => {
    const o = document.createElement("option");
    o.value = pair[0]; o.textContent = pair[1];
    ROOM_FILTER_SEL.appendChild(o);
  });
  ROOM_FILTER_SEL.value = ROOM_STATUS_FILTER;
  ROOM_FILTER_SEL.onchange = () => { ROOM_STATUS_FILTER = ROOM_FILTER_SEL.value; loadRooms(); };
  row.appendChild(lab);
  row.appendChild(ROOM_FILTER_SEL);
  card.insertBefore(row, wrap);
}

  HX.games = Object.assign(HX.games || {}, {
    roleText, roomStatusText, myUserId, loadRooms,
    roomMsg, roomConn, roomLogAdd, roomKvRender,
    roomCreateUi, roomJoinUi, roomEnter, roomWsOpen,
    roomWsClose, roomHbStart, roomWsHandle, roomReadyToggle,
    roomInputTest, roomStateBeat, roomLeaveUi, roomCopyInvite,
    /* games-C-live 扩展导出（app.js 别名表冻结未收编——无跨文件引用需求，仅 HX 面可达） */
    roomLiveObserve, roomLiveMount, roomLiveControlsRender,
    roomPeersSeed, roomPeersTrack, roomPeersRender,
    roomRoleSwitchToObserver, roomRoleSwitchBack,
    roomWsScheduleReconnect, roomReconnectNow, roomReconnectAbort,
    roomRoomEnded, roomSessionClose, roomInviteUi, roomStatusFilterMount,
  });
})();
