// specs/photos-storage.mjs — 第291轮·侧栏相册存储批（用户口径「新建相册时应该要配置相册所使用的存储的位置」）：
// 相册内联编辑器存储行（profile select + 路径前缀 input）→ 桥接管理页 #albumStorage/#albumPrefix → createAlbum 读取 →
// 创建后恢复两控件原值（防状态泄漏）。DOM+网络+服务端状态三证；建的数据全部自清理（相册必删；SEED- 临时 profile 必删回）。
// 披露1：dev01 无 enabled 存储 profile 时第一点先经设置页建 SEED- 临时 profile（死端点 http://127.0.0.1:9，不触发测试连接；
//   创建走真实设置页路径）再测，测后 API 删回——创建/删除链路全程披露于断言名。
// 披露2：管理页 #albumStorage 选项填充存在既有信封读取缺陷（domain-photos-albums.js loadAlbumStorageOptions 读
//   res.body.profiles，真实信封=Envelope 包 data.profiles——HttpResponseImpl 统一包装实读）→ 第三点只断言管理页表单存在
//   与默认值创建路径可用，选项填充现状仅 INFO 记录不计红（该文件本批只读，修复归主会话另行裁决）。
// 披露3：页面 CSP=script-src 'self'（NettyHttpServer 安全头，无 unsafe-eval）→ 页内操作一律走 page.evaluate 自含函数
// 派发器（edOp），不经 new Function/eval 路径。
import { nav, apiCall, confirmDialog } from "../lib.mjs";

const SFX = Date.now().toString(36);

function albumsOf(r) { const b = r && r.data; if (Array.isArray(b)) return b; if (b && Array.isArray(b.data)) return b.data; return []; }
function profilesOf(r) { const b = r && r.data; const d = (b && b.data) || b || {}; return Array.isArray(d.profiles) ? d.profiles : []; }

/* 方法敏感的网络等待（lib.net.wait 只认 URL；同 storage-mgmt.mjs 先例）。 */
async function waitMethod(net, re, method, timeoutMs = 15000, sinceMark) {
  const from = sinceMark != null ? sinceMark : net.log.length;
  const found = () => {
    for (let i = net.log.length - 1; i >= from; i--) {
      const e = net.log[i];
      if (re.test(e.url) && (!method || e.method === method)) return e;
    }
    return null;
  };
  let hit = found();
  const deadline = Date.now() + timeoutMs;
  while (!hit && Date.now() < deadline) { await new Promise(r => setTimeout(r, 120)); hit = found(); }
  return hit;
}

/* 侧栏相册编辑器行操作派发器（children[0]=名字 input，children[1]=存储 wrap{select,input}）。
 * CSP script-src 'self' 无 unsafe-eval → 禁用 new Function；op 自含 switch 全部在 page.evaluate 内。 */
const ED_SEL = "#catSide .cat-inline-create, .cat-side .cat-inline-create, .cat-inline-create";
async function edOp(page, op, arg) {
  return page.evaluate((opName, sel, a) => {
    const ed = document.querySelector(sel);
    if (!ed) throw new Error("editor row not found");
    const wrap = ed.children[1];
    const selCtl = wrap && wrap.querySelector("select");
    const pf = wrap && wrap.querySelector("input");
    switch (opName) {
      case "rowInfo": {
        const title = document.getElementById("albumGroupTitle");
        const opts = selCtl ? Array.from(selCtl.options) : [];
        return { anchored: !!(title && ed.previousElementSibling === title), hasControls: !!(selCtl && pf), defVal: opts.length ? opts[0].value : null, optCount: opts.length };
      }
      case "selectValue": selCtl.value = a; break;
      case "prefixSet": pf.value = a; break;
      case "focusName": ed.children[0].focus(); break;
      case "focusPrefix": pf.focus(); break;
      case "selectDefault": return selCtl ? selCtl.value : null;
      default: throw new Error("unknown op " + opName);
    }
    return null;
  }, op, ED_SEL, arg);
}

export const points = [
  {
    name: "photos-storage:侧栏建相册带存储profile",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      // ① 确保存在 enabled 存储 profile；无则经设置页建 SEED- 临时（披露：真实设置页创建路径，测后删回）
      let profiles = profilesOf(await apiCall(page, "GET", "/api/storage/profiles"));
      let seeded = null;
      if (!profiles.some(p => p && p.enabled)) {
        await nav(page, "#settings", "#storageCard");
        const seedName = "SEED-存储-" + SFX;
        await page.evaluate(() => {
          const sel = document.getElementById("spScope");
          const opt = Array.from(sel.options).find(o => o.value.includes("media"));
          if (opt) { sel.value = opt.value; sel.dispatchEvent(new Event("change", { bubbles: true })); }
        });
        await page.type("#spName", seedName);
        await page.type("#spEndpoint", "http://127.0.0.1:9");
        await page.type("#spBucket", "seed-b-" + SFX);
        const mc = net.mark();
        await page.click("#storageCard [data-act='sp-create']");
        const hit = await waitMethod(net, /\/api\/storage\/profiles$/, "POST", 10000, mc);
        ok("photos-storage:SEED-profile-设置页创建 POST 2xx", !!hit && hit.status < 300, hit ? "HTTP " + hit.status : "no response");
        await ctx.sleep(800);
        profiles = profilesOf(await apiCall(page, "GET", "/api/storage/profiles"));
        seeded = profiles.find(p => p && p.name === seedName) || null;
        ok("photos-storage:SEED-profile-服务端可查到", !!seeded, seeded ? "id=" + seeded.id : "not found");
      }
      const target = seeded || profiles.filter(p => p && p.enabled)[0];
      if (!target) { ok("photos-storage:存储 profile 前置条件", false, "无 enabled profile 且 SEED 创建失败"); return; }
      // ② 侧栏编辑器：存储行在位（DOM 证：组头正下方 + select + 前缀 input + 选项填充）
      await nav(page, "#photos", "#catSide");
      await page.waitForSelector("#albumTreeBody", { timeout: 10000 });
      const orig = await page.evaluate(() => ({ sp: document.getElementById("albumStorage").value, pf: document.getElementById("albumPrefix").value }));
      await page.click("#albumGroupAdd");
      await page.waitForSelector("#catSide .cat-inline-create select, .cat-side .cat-inline-create select", { timeout: 5000 });
      const rowOk = await edOp(page, "rowInfo");
      ok("photos-storage:存储行在组头正下方且控件齐备", rowOk.anchored && rowOk.hasControls, JSON.stringify(rowOk));
      // 选项异步填充（loadStorageProfiles 复用链路）——等目标 profile 选项出现
      await page.waitForFunction((pid) => {
        const ed = document.querySelector("#catSide .cat-inline-create, .cat-side .cat-inline-create, .cat-inline-create");
        const sel = ed && ed.children[1] && ed.querySelector("select");
        return sel && Array.from(sel.options).some(o => o.value === pid);
      }, { timeout: 10000 }, target.id);
      ok("photos-storage:select 选项含目标 profile（enabled 填充）", true);
      // ③ 选中目标 profile + 前缀输入 → Enter 创建
      const name = "E2E存储相册" + SFX;
      const prefix = "e2e/sp-" + SFX;
      await edOp(page, "selectValue", target.id);
      await edOp(page, "prefixSet", "");
      await edOp(page, "focusPrefix");
      await page.keyboard.type(prefix);
      await edOp(page, "focusName");
      await page.keyboard.type(name);
      const m = net.mark();
      await page.keyboard.press("Enter");
      const resp = await waitMethod(net, /\/api\/vision\/albums$/, "POST", 10000, m);
      ok("photos-storage:POST /api/vision/albums 2xx", !!resp && resp.status < 300, resp ? "HTTP " + resp.status : "no response");
      // 服务端状态证：列表查得 + storageProfileId=选中值 + storagePrefix=输入值（原样存储，mapper 无变换）
      const list = albumsOf(await apiCall(page, "GET", "/api/vision/albums"));
      const alb = list.find(a => a && a.name === name);
      ok("photos-storage:服务端可查到新相册", !!alb, alb ? "id=" + alb.id : "not found");
      ok("photos-storage:storageProfileId=选中 profile", !!alb && alb.storageProfileId === target.id, alb ? "got=" + JSON.stringify(alb.storageProfileId) : "no album");
      ok("photos-storage:storagePrefix=输入值", !!alb && alb.storagePrefix === prefix, alb ? "got=" + JSON.stringify(alb.storagePrefix) : "no album");
      // 恢复语义证：管理页两控件回原值（防状态泄漏到管理页后续创建）+ 编辑器关闭
      const after = await page.evaluate(() => ({ sp: document.getElementById("albumStorage").value, pf: document.getElementById("albumPrefix").value }));
      ok("photos-storage:创建后管理页控件恢复原值", after.sp === orig.sp && after.pf === orig.pf, JSON.stringify(after) + " vs " + JSON.stringify(orig));
      const editorClosed = await page.evaluate(() => !globalThis.HX.sidebarCreate.editorOpen());
      ok("photos-storage:成功后编辑器关闭", editorClosed);
      // 自清理：相册必删；SEED- profile 测后删回
      if (alb) {
        const del = await apiCall(page, "DELETE", "/api/vision/albums/" + encodeURIComponent(alb.id));
        ok("photos-storage:DELETE 相册 2xx（删回）", del.status < 300, "HTTP " + del.status);
      }
      if (seeded) {
        const dp = await apiCall(page, "DELETE", "/api/storage/profiles/" + encodeURIComponent(seeded.id));
        ok("photos-storage:SEED-profile 删回 2xx", dp.status < 300, "HTTP " + dp.status);
        const left = profilesOf(await apiCall(page, "GET", "/api/storage/profiles"));
        ok("photos-storage:SEED-profile 服务端无残留", !left.some(p => p && p.id === seeded.id));
      }
    }
  },
  {
    name: "photos-storage:侧栏默认项创建（null继承）+键盘可达",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const name = "E2E默认存储相册" + SFX;
      await nav(page, "#photos", "#catSide");
      await page.waitForSelector("#albumTreeBody", { timeout: 10000 });
      const orig = await page.evaluate(() => ({ sp: document.getElementById("albumStorage").value, pf: document.getElementById("albumPrefix").value }));
      await page.click("#albumGroupAdd");
      await page.waitForSelector("#catSide .cat-inline-create select, .cat-side .cat-inline-create select", { timeout: 5000 });
      // 键盘可达：Tab 序=名字→select→前缀；Esc 关编辑器（三控件共享 handler 语义）
      await edOp(page, "focusName");
      await page.keyboard.press("Tab");
      const focus1 = await page.evaluate(() => (document.activeElement || {}).tagName);
      await page.keyboard.press("Tab");
      const focus2 = await page.evaluate(() => (document.activeElement || {}).tagName);
      ok("photos-storage:Tab 可达 名字→select→前缀", focus1 === "SELECT" && focus2 === "INPUT", "focus1=" + focus1 + " focus2=" + focus2);
      await page.keyboard.press("Escape");
      const escClosed = await page.evaluate(() => !globalThis.HX.sidebarCreate.editorOpen());
      ok("photos-storage:Esc 关闭编辑器", escClosed);
      // 默认项（select 空值=「默认存储（继承全局/域配置）」）直接创建
      await page.click("#albumGroupAdd");
      await page.waitForSelector("#catSide .cat-inline-create select, .cat-side .cat-inline-create select", { timeout: 5000 });
      const defVal = await edOp(page, "selectDefault");
      ok("photos-storage:select 默认值=默认项（空值）", defVal === "", "value=" + JSON.stringify(defVal));
      await edOp(page, "focusName");
      await page.keyboard.type(name);
      const m = net.mark();
      await page.keyboard.press("Enter");
      const resp = await waitMethod(net, /\/api\/vision\/albums$/, "POST", 10000, m);
      ok("photos-storage:默认项-POST 2xx", !!resp && resp.status < 300, resp ? "HTTP " + resp.status : "no response");
      const list = albumsOf(await apiCall(page, "GET", "/api/vision/albums"));
      const alb = list.find(a => a && a.name === name);
      ok("photos-storage:默认项相册服务端可查", !!alb, alb ? "id=" + alb.id : "not found");
      ok("photos-storage:storageProfileId=null（继承语义）", !!alb && !alb.storageProfileId, alb ? "got=" + JSON.stringify(alb.storageProfileId) : "no album");
      const after = await page.evaluate(() => ({ sp: document.getElementById("albumStorage").value, pf: document.getElementById("albumPrefix").value }));
      ok("photos-storage:管理页控件恢复原值", after.sp === orig.sp && after.pf === orig.pf, JSON.stringify(after));
      if (alb) {
        const del = await apiCall(page, "DELETE", "/api/vision/albums/" + encodeURIComponent(alb.id));
        ok("photos-storage:默认项-DELETE 2xx（删回）", del.status < 300, "HTTP " + del.status);
      }
    }
  },
  {
    name: "photos-storage:管理页创建入口已收敛（隐藏桥接契约保留）",
    async fn(ctx) {
      // 第296轮整合重构（测试改动申报）：管理页重构后创建表单移出管理页（用户裁决「创建配置收敛侧栏内联」），
      // #albumName/#albumStorage/#albumPrefix 保留为隐藏桥接容器 #albumCreateBridge（sidebar-create 桥接契约零破坏）。
      // 原点断言「管理页创建入口可点击」前提过时（点击隐藏钮必 not clickable）；重写为收敛语义守护：
      // ①桥接容器在位且隐藏 ②三元素+默认项文案契约保留 ③管理页无可见重复创建入口。
      // 默认值创建流（null 继承）由第 2 点「侧栏默认项创建」覆盖，此处不重复。
      const { page, ok } = ctx;
      await nav(page, "#photos");
      await page.click("#photoSubnav button[data-view='manage']");
      await page.waitForSelector("#photoManage:not(.hide)", { timeout: 5000 });
      const bridge = await page.evaluate(() => {
        const b = document.getElementById("albumCreateBridge");
        const n = document.getElementById("albumName"), s = document.getElementById("albumStorage"), p = document.getElementById("albumPrefix");
        if (!b || !n || !s || !p) return { ok: false };
        const hidden = b.classList.contains("hide") || getComputedStyle(b).display === "none";
        return { ok: true, hidden, optCount: s.options.length, defText: s.options[0] ? s.options[0].textContent : "" };
      });
      ok("photos-storage:桥接容器在位且隐藏（创建收敛侧栏·契约保留）", bridge.ok && bridge.hidden, JSON.stringify({ ok: bridge.ok, hidden: bridge.hidden }));
      ok("photos-storage:桥接三元素+默认项文案契约在位", bridge.ok && bridge.defText.indexOf("默认存储") >= 0, "optCount=" + (bridge.optCount || -1) + " def=" + (bridge.defText || ""));
      const visibleCreate = await page.evaluate(() => {
        const btn = document.querySelector("#photoManage [data-act='create-album']");
        if (!btn) return false;
        const r = btn.getBoundingClientRect();
        return !!(r.width > 0 && r.height > 0 && getComputedStyle(btn).visibility !== "hidden");
      });
      ok("photos-storage:管理页无可见重复创建入口", !visibleCreate, "visibleCreate=" + visibleCreate);
    }
  }
];
