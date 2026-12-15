/* ===== js/domain-games-rooms.js — 游戏域·联机房间（房间/信令/心跳/输入测试）
 * 2026-12-16 批1：自 app.js（4693 行）拆分——机械移动 + 指定修复（主册 §3/§6；归属见批1 manifest）。
 * 2026-12-16 批2：邀请链接降级展示的 prompt×2→Dialog.prompt（只读展示语义不变，fire-and-forget）。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

/* ---------- 联机房间（C1-C8） ---------- */
let ROOM_CODE = "", ROOM_ROLE = "", ROOM_WS = null, ROOM_HB = null;
let ROOM_SEQ = 0, ROOM_FRAME = 0, ROOM_INBOX = 0, ME_ID = "";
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
  let rows = [];
  try {
    const r = await api("/api/rooms");
    rows = r.resp.ok ? (r.body.data || []) : [];
  } catch (e) {}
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
    [T("游戏"), room.gameTitle || room.gameId || T("未指定")]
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
  roomWsOpen();
}
function roomWsOpen() {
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
    ws.onclose = () => { if (ROOM_WS === ws) { ROOM_WS = null; roomConn(T("信令已断开"), false); } };
    ws.onerror = () => { /* onclose 跟随 */ };
  } catch (e) { roomConn(T("信令连接失败：") + (e.message || e), false); }
  roomHbStart();
}
function roomWsClose(silent) {
  if (ROOM_HB) { clearInterval(ROOM_HB); ROOM_HB = null; }
  if (ROOM_WS) {
    const ws = ROOM_WS;
    ROOM_WS = null;
    try { ws.onclose = null; ws.onmessage = null; ws.onopen = null; ws.onerror = null; ws.close(); } catch (e) {}
    if (!silent) roomConn(T("信令已断开"), false);
  }
}
function roomHbStart() {
  if (ROOM_HB) clearInterval(ROOM_HB);
  ROOM_HB = setInterval(() => {
    if (ROOM_CODE && ROOM_WS && ROOM_WS.readyState === 1) {
      api("/api/rooms/" + encodeURIComponent(ROOM_CODE) + "/heartbeat", { method: "POST" }).catch(() => {});
    }
  }, 60000);
}
function roomWsHandle(m) {
  if (!m || !m.type) return;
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
  ROOM_SEQ += 1;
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
  const r = await api("/api/rooms/" + encodeURIComponent(ROOM_CODE) + "/leave", { method: "POST" });
  roomWsClose(true);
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

  HX.games = Object.assign(HX.games || {}, {
    roleText, roomStatusText, myUserId, loadRooms,
    roomMsg, roomConn, roomLogAdd, roomKvRender,
    roomCreateUi, roomJoinUi, roomEnter, roomWsOpen,
    roomWsClose, roomHbStart, roomWsHandle, roomReadyToggle,
    roomInputTest, roomStateBeat, roomLeaveUi, roomCopyInvite,
  });
})();
