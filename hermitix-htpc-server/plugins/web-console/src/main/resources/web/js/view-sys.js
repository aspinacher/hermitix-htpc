/* ===== js/view-sys.js — 系统视图（登录/注册/登出/审计）
 * 2026-12-16 批1：自 app.js（4693 行）拆分——机械移动 + 指定修复（主册 §3/§6；归属见批1 manifest）。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});


/* ===== 认证（FP-C101）===== */
function toggleReg() {
  const toReg = $("regForm").classList.contains("hide");
  $("regForm").classList.toggle("hide", !toReg);
  $("loginForm").classList.toggle("hide", toReg);
  $("regToggle").textContent = toReg ? T("已有账号？返回登录") : T("没有账号？注册新账号");
  $("loginMsg").textContent = "";
  $("regMsg").textContent = "";
}
async function login() {
  $("loginMsg").textContent = "";
  const btn = document.querySelector("#loginForm button");
  if (btn && btn.disabled) return;
  if (btn) { btn.disabled = true; btn.textContent = T("登录中…"); }
  const { resp, body } = await api("/api/auth/login", {
    method: "POST",
    body: JSON.stringify({ username: $("username").value, password: $("password").value })
  });
  if (btn) { btn.disabled = false; btn.textContent = T("登录"); }
  if (resp.ok && body.data && body.data.access) {
    token = body.data.access;
    localStorage.setItem("hermitix_user", $("username").value || "?");
    localStorage.setItem("hermitix_token", token);
    localStorage.setItem("hermitix.token", token);
   if (body.data.refresh) localStorage.setItem("hermitix_refresh", body.data.refresh);
    /* 批3（尾 init 去重，主册 §7 批3）：此处原困入灯箱 keydown / player ended / picker click 注册块——
     * 已收编为 app.js wireGlobalListeners() 一次性接线（此前每次登录都重复注册，灯箱方向键/连播 next 可能双触发）。
     * 此处仅保留登录后导航（原尾部语义：renderDomainMenu/syncUserMenu/route）。 */
    afterLogin();
  } else {
    $("loginMsg").textContent = (body.message || T("登录失败")) + " (HTTP " + resp.status + ")";
  }
}

/* ===== 批3：登录后导航（自 login 成功分支原尾 init 块提取；一次性全局接线已移出至 app.js wireGlobalListeners）===== */
function afterLogin() {
  renderDomainMenu(); // 幂等（引导层加载期已渲染；保持原尾部语义）
  syncUserMenu();
  route();
}
async function register() {
  $("regMsg").textContent = "";
  const btn = document.querySelector("#regForm button");
  if (btn && btn.disabled) return;
  if (btn) { btn.disabled = true; btn.textContent = T("注册中…"); }
  const restore = () => { if (btn) { btn.disabled = false; btn.textContent = T("注册"); } };
  const { resp, body } = await api("/api/auth/register", {
    method: "POST",
    body: JSON.stringify({ username: $("regUsername").value, password: $("regPassword").value })
  });
  if (resp.ok) {
    toast(T("注册成功，请登录"));
    $("username").value = $("regUsername").value;
    toggleReg();
  } else {
    $("regMsg").textContent = (body.message || T("注册失败")) + " (HTTP " + resp.status + ")";
  }
  restore();
}
function logout() {
  token = "";
  localStorage.removeItem("hermitix_token");
  localStorage.removeItem("hermitix.token");
  localStorage.removeItem("hermitix_refresh");
  localStorage.removeItem("hermitix_user");
  show("login");
}

/* ===== 审计 ===== */
/* usability-audit A4：审计接统一分页助手（page 形态；服务端给 total，直接显示「已加载 X / 共 N」）。
   403 友好提示经 onError 钩子保留（管理端能力提示不随分页丢失）；A1 的「禁裸 JSON」同样在钩子里。 */
const auditPager = makePager({
  url: "/api/audit/events", size: 20, mode: "page", button: "auditMore", info: "auditPageInfo",
  onError: (resp, body) => {
    if (resp.status === 403) {
      /* 批3（反模式清理）：裸 HTML 字符串改 createElement + T()——DOM 一致（tr>td.empty[colspan=4]），
       * 文案接既有 en 词典键（原为死条目，此处恢复引用）；403 语义与后续逻辑不变。 */
      const tbody403 = $("auditTable").querySelector("tbody");
      tbody403.innerHTML = "";
      const tr403 = document.createElement("tr");
      const td403 = document.createElement("td");
      td403.setAttribute("colspan", "4");
      td403.className = "empty";
      td403.textContent = T("审计查询需要管理员权限（当前账号无 audit:read）");
      tr403.appendChild(td403);
      tbody403.appendChild(tr403);
      // 第251轮·审计实证：原代码只写空态行就返回，paint() 随后的 btn.disabled = st.done||st.busy
      // 会把 HTML 上的 disabled 摘掉 → 无权限时「加载更多」仍可点，每点一次再发一次 403。
      const more = $("auditMore");
      if (more) { more.disabled = true; more.textContent = T("无权限"); }
      const raw = $("auditRaw");
      const rawBox = raw ? raw.closest("details") : null;
      if (rawBox) rawBox.classList.add("hide");
      return;
    }
    $("auditRaw").classList.remove("hide");
    $("auditRaw").textContent = JSON.stringify(body);
    failMsg($("auditMsg"), "加载失败 (HTTP " + resp.status + ")" + (body.message ? "：" + body.message : ""), loadAudit);
  },
  render: (events, reset) => {
    const tbody = $("auditTable").querySelector("tbody");
    if (reset) tbody.innerHTML = "";
    events.forEach(ev => {
      const tr = document.createElement("tr");
      const when = (ev.occurredAt || "").replace("T", " ").slice(0, 16);
      tr.innerHTML = "<td>" + esc(when || "-") + "</td><td>" + esc(ev.eventType) + "</td><td>" +
        esc(ev.actorUserId || "-") + "</td><td><pre class='pre-in'>" + esc(ev.detailJson || "{}") + "</pre></td>";
      tbody.appendChild(tr);
    });
    /* 批3（反模式清理，主册 §5.2 第4条）：T() HTML 包裹反模式 → 纯文本键 + createElement；
     * DOM 一致（tr>td.empty[colspan=4]）；文案键「暂无审计事件」已补 en 裸键。 */
    if (auditPager.st.loaded === 0) {
      tbody.innerHTML = "";
      const tr = document.createElement("tr");
      const td = document.createElement("td");
      td.setAttribute("colspan", "4");
      td.className = "empty";
      td.textContent = T("暂无审计事件");
      tr.appendChild(td);
      tbody.appendChild(tr);
    }
  }
});
async function loadAudit() {
  auditPager.reset();
  auditPager.loadMore();
}

  HX.sys = Object.assign(HX.sys || {}, {
    toggleReg, login, register, logout, afterLogin,
    loadAudit, auditPager,
  });
})();
