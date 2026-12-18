// specs/album-manage-hub.mjs — 第292轮：相册管理枢纽（绑定表+内联改绑+运维）+ 设置存储类型化（LOCAL/S3）
// 用户裁决「重构为存储绑定+相册运维枢纽」+「新增 LOCAL 类型」前端面。
// 运行模式：
//  a) 独立·部署前预验（本地前端 override + dev01 后端；books-full override 先例）：node specs/album-manage-hub.mjs
//     默认拦截 /console/* 回本地源文件（E2E_NO_OVERRIDE=1 关闭）；
//  b) run.js 注册：注释态交付（主会话裁决⑤：待主会话部署后启用）。
// 后端契约回落（storage-local-be 并行开发·主会话批准双态断言）：profile.type 缺失按 S3；PUT 绑定未生效→披露 toast。
// 破坏性操作全部自清理（SEED- 前缀建→验→删，含服务端残留验证）。
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { nav, apiCall, confirmDialog, newPage, forceLogin, makeCtx, BASE, RUN_TAG } from "../lib.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const SFX = Date.now().toString(36);

/* 信封解包：apiCall 返回 {status,data}=宿主信封 {code,message,data}——载荷在 data.data。 */
function envPayload(r) { const b = r && r.data; return (b && b.data !== undefined) ? b.data : b; }
function unwrapList(r) { const d = envPayload(r); return Array.isArray(d) ? d : (d && Array.isArray(d.items) ? d.items : []); }
function envProfiles(r) { const d = envPayload(r); return (d && Array.isArray(d.profiles)) ? d.profiles : []; }

/* 方法敏感的网络等待（storage-mgmt.mjs 同款：lib.net.wait 只认 URL）。 */
async function waitMethod(net, re, method, timeoutMs = 15000, sinceMark) {
  const from = sinceMark != null ? sinceMark : net.log.length;
  const found = () => { for (let i = net.log.length - 1; i >= from; i--) { const e = net.log[i]; if (re.test(e.url) && (!method || e.method === method)) return e; } return null; };
  let hit = found();
  const deadline = Date.now() + timeoutMs;
  while (!hit && Date.now() < deadline) { await new Promise(r => setTimeout(r, 120)); hit = found(); }
  return hit;
}

/* ===== 部署前 override：/console/* 回本地源文件（books-full E2E_VIEW_READER_OVERRIDE 先例扩面；路径穿越防护） ===== */
const WEB_ROOT = path.resolve(HERE, "..", "..", "..", "plugins", "web-console", "src", "main", "resources", "web");
async function enableLocalFrontend(page) {
  await page.setRequestInterception(true);
  const ct = (p) => p.endsWith(".js") ? "application/javascript; charset=utf-8" : (p.endsWith(".html") || p.endsWith(".css") ? (p.endsWith(".css") ? "text/css; charset=utf-8" : "text/html; charset=utf-8") : "application/octet-stream");
  page.on("request", (req) => {
    try {
      const u = req.url();
      if (u.startsWith(BASE + "/console/")) {
        let rel = u.slice(BASE.length + "/console/".length).split("?")[0];
        if (rel === "") rel = "index.html";
        const file = path.resolve(WEB_ROOT, rel);
        if (file.startsWith(WEB_ROOT) && fs.existsSync(file) && fs.statSync(file).isFile()) {
          req.respond({ status: 200, contentType: ct(file), body: fs.readFileSync(file, "utf8") }).catch(() => {});
          return;
        }
      }
      req.continue().catch(() => {});
    } catch (e) { try { req.continue().catch(() => {}); } catch (e2) { /* 请求已不可得 */ } }
  });
  console.log("LOCAL-FRONTEND MODE: /console/* <= " + WEB_ROOT);
}

export const points = [
  {
    name: "album-hub:绑定列渲染（默认继承态）+表结构",
    async fn(ctx) {
      const { page, ok } = ctx;
      await nav(page, "#photos");
      await page.click("#photoSubnav button[data-view='manage']");
      await page.waitForSelector("#photoManage:not(.hide)", { timeout: 5000 });
      await page.waitForSelector("#albumManageTable thead", { timeout: 5000 });
      const heads = await page.evaluate(() => Array.from(document.querySelectorAll("#albumManageTable thead th")).map(th => th.textContent.trim()));
      ok("album-hub:绑定列渲染-表头五列（相册|绑定|照片数|创建时间|操作）", JSON.stringify(heads) === JSON.stringify(["相册", "绑定", "照片数", "创建时间", "操作"]), heads.join("|"));
      const list = unwrapList(await apiCall(page, "GET", "/api/vision/albums"));
      let rows = -1;
      for (let i = 0; i < 40; i++) {
        await ctx.sleep(300);
        rows = await page.evaluate(() => document.querySelectorAll("#albumManageBody tr").length);
        if (rows === (list.length === 0 ? 1 : list.length)) break;
      }
      ok("album-hub:绑定列渲染-行数与服务端一致", rows === (list.length === 0 ? 1 : list.length), "rows=" + rows + " server=" + list.length);
      const bad = await page.evaluate((albums) => {
        const trs = Array.from(document.querySelectorAll("#albumManageBody tr"));
        const byName = {};
        (albums || []).forEach(a => { if (a && a.name) byName[String(a.name)] = a; });
        const errs = [];
        trs.forEach(tr => {
          const tds = tr.querySelectorAll("td");
          if (tds.length < 5) return;
          const name = (tds[0].textContent || "").trim();
          const cell = tds[1].textContent || "";
          const alb = byName[name];
          if (!alb) return;
          if (!alb.storageProfileId && cell.indexOf("默认继承") < 0) errs.push(name + "→未绑但列=" + cell);
          if (alb.storageProfileId && cell.indexOf("默认继承") >= 0) errs.push(name + "→已绑却显默认继承");
        });
        return errs;
      }, list);
      ok("album-hub:绑定列渲染-绑定列与服务端绑定态一致", bad.length === 0, bad.join("; "));
      const bridge = await page.evaluate(() => {
        const b = document.getElementById("albumCreateBridge");
        if (!b) return { exists: false };
        return { exists: true, display: getComputedStyle(b).display, hasName: !!document.getElementById("albumName") };
      });
      ok("album-hub:创建表单移出管理页-桥接容器隐藏且三元素保留", bridge.exists && bridge.display === "none" && bridge.hasName, JSON.stringify(bridge));
      ok("album-hub:创建表单移出管理页-侧栏创建入口在位", await page.evaluate(() => !!document.getElementById("albumGroupAdd")));
    }
  },
  {
    name: "album-hub:内联改绑（SEED-profile→改绑→验证→删回）",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const pname = "SEED-hub-profile-" + SFX;
      const aname = "SEED-hub-album-" + SFX;
      const prof = await apiCall(page, "POST", "/api/storage/profiles", { name: pname, scope: "domain:vision", endpoint: "http://127.0.0.1:9", bucket: "seed-rebind", pathStyle: true, enabled: true });
      const pid = prof.data && prof.data.data && prof.data.data.id;
      ok("album-hub:内联改绑-SE-profile 创建 POST 2xx", prof.status < 300 && !!pid, "HTTP " + prof.status);
      if (!pid) return;
      const alb = await apiCall(page, "POST", "/api/vision/albums", { name: aname });
      const aid = alb.data && alb.data.data && alb.data.data.id;
      ok("album-hub:内联改绑-SE-相册创建 POST 2xx", alb.status < 300 && !!aid, "HTTP " + alb.status);
      if (!aid) { await apiCall(page, "DELETE", "/api/storage/profiles/" + pid); return; }
      const reqLog = [];
      const onReq = (req) => { try { reqLog.push({ url: req.url(), method: req.method(), body: req.postData() || null }); } catch (e) { /* 请求对象不可得 */ } };
      try {
        page.on("request", onReq);
        /* 缓存刷新：profile 缓存重载（改绑下拉含 SE-profile）+ 表格重渲 */
        await page.evaluate(() => globalThis.HX.photos.loadAlbumStorageOptions());
        await page.evaluate(() => globalThis.HX.photos.loadAlbums());
        await nav(page, "#photos");
        await page.click("#photoSubnav button[data-view='manage']");
        await page.waitForSelector("#photoManage:not(.hide)", { timeout: 5000 });
        await page.waitForFunction((n) => Array.from(document.querySelectorAll("#albumManageBody tr")).some(tr => tr.textContent.includes(n)), { timeout: 10000 }, aname);
        ok("album-hub:内联改绑-SE-相册行出现", true);
        await page.evaluate((n) => {
          const row = Array.from(document.querySelectorAll("#albumManageBody tr")).find(tr => tr.textContent.includes(n));
          const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("改绑"));
          if (btn) btn.click();
        }, aname);
        await page.waitForSelector("#albumManageBody tr.album-rebind-row", { timeout: 5000 });
        const editor = await page.evaluate(() => {
          const ed = document.querySelector("#albumManageBody tr.album-rebind-row");
          const sel = ed && ed.querySelector("select");
          const inp = ed && ed.querySelector("input");
          const btns = ed ? Array.from(ed.querySelectorAll("button")).map(b => b.textContent.trim()) : [];
          return { hasSel: !!sel, hasInput: !!inp, btns: btns };
        });
        ok("album-hub:内联改绑-编辑器行出现（select+前缀+保存/取消）", editor.hasSel && editor.hasInput && editor.btns.length === 2, editor.btns.join("|"));
        const pm = net.mark();
        await page.evaluate((pidv) => {
          const ed = document.querySelector("#albumManageBody tr.album-rebind-row");
          const sel = ed.querySelector("select");
          sel.value = pidv;
          sel.dispatchEvent(new Event("change", { bubbles: true }));
          ed.querySelector("input").value = "seed-hub/";
        }, pid);
        await page.evaluate(() => {
          const ed = document.querySelector("#albumManageBody tr.album-rebind-row");
          const save = Array.from(ed.querySelectorAll("button")).find(b => b.textContent.includes("保存"));
          if (save) save.click();
        });
        const put = await waitMethod(net, /\/api\/vision\/albums\/[\w-]+$/, "PUT", 15000, pm);
        ok("album-hub:内联改绑-PUT 相册 2xx", !!put && put.status < 300, put ? "HTTP " + put.status : "no response");
        const putReq = reqLog.find(r => r.method === "PUT" && /\/api\/vision\/albums\/[\w-]+$/.test(r.url));
        let putBody = null; try { putBody = putReq ? JSON.parse(putReq.body) : null; } catch (e) { /* 非 JSON */ }
        ok("album-hub:内联改绑-请求体全量（name+storageProfileId+storagePrefix）", !!putBody && putBody.storageProfileId === pid && putBody.storagePrefix === "seed-hub/" && typeof putBody.name === "string", JSON.stringify(putBody));
        /* 保存反馈可见（禁静默）：生效 toast 或未生效披露 toast 二者其一 */
        await page.waitForFunction(() => { const tb = document.getElementById("toastBox"); return tb && (tb.textContent.includes("已改绑") || tb.textContent.includes("改绑未生效")); }, { timeout: 8000 }).catch(() => {});
        const toastTxt = await page.evaluate(() => (document.getElementById("toastBox") || {}).textContent || "");
        ok("album-hub:内联改绑-保存反馈可见（生效或披露 toast）", /已改绑|改绑未生效/.test(toastTxt), toastTxt.slice(0, 60));
        /* 服务端真值双态断言：已生效→绑定列对象徽标+bucket；未生效（后端未更新）→披露 toast 已验（上条），分支状态报 extra */
        const back = unwrapList(await apiCall(page, "GET", "/api/vision/albums"));
        const backAlb = back.find(a => a && a.id === aid);
        if (backAlb && backAlb.storageProfileId === pid) {
          await page.waitForFunction((n) => { const row = Array.from(document.querySelectorAll("#albumManageBody tr")).find(tr => tr.textContent.includes(n)); return row && (row.textContent.includes("对象") || row.textContent.includes("本地")); }, { timeout: 10000 }, aname).catch(() => {});
          const cellOk = await page.evaluate((n) => {
            const row = Array.from(document.querySelectorAll("#albumManageBody tr")).find(tr => tr.textContent.includes(n));
            if (!row) return false;
            const tds = row.querySelectorAll("td");
            return tds.length >= 2 && (tds[1].textContent || "").includes("seed-rebind");
          }, aname);
          ok("album-hub:内联改绑-生效分支-绑定列显对象:bucket", cellOk, "backend applied");
        } else {
          ok("album-hub:内联改绑-回落分支-服务端未生效已披露（待 storage-local-be 部署走生效分支）", true, "server storageProfileId=" + JSON.stringify(backAlb && backAlb.storageProfileId));
        }
      } finally {
        page.off("request", onReq);
        const delA = await apiCall(page, "DELETE", "/api/vision/albums/" + encodeURIComponent(aid)).catch(() => ({ status: -1 }));
        ok("album-hub:内联改绑-删回-相册 DELETE 2xx", delA.status < 300, "HTTP " + delA.status);
        const delP = await apiCall(page, "DELETE", "/api/storage/profiles/" + encodeURIComponent(pid)).catch(() => ({ status: -1 }));
        ok("album-hub:内联改绑-删回-profile DELETE 2xx", delP.status < 300, "HTTP " + delP.status);
        const afterP = envProfiles(await apiCall(page, "GET", "/api/storage/profiles"));
        ok("album-hub:内联改绑-删回-服务端无残留", !afterP.some(p => p.id === pid), "residue=" + afterP.filter(p => p.id === pid).length);
        const afterA = unwrapList(await apiCall(page, "GET", "/api/vision/albums"));
        ok("album-hub:内联改绑-删回-相册无残留", !afterA.some(a => a && a.id === aid));
      }
    }
  },
  {
    name: "album-hub:运维钮可达（改名一点·自清理）",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const aname = "SEED-hub-rename-" + SFX;
      const newName = "SEED-hub-renamed-" + SFX;
      const alb = await apiCall(page, "POST", "/api/vision/albums", { name: aname });
      const aid = alb.data && alb.data.data && alb.data.data.id;
      ok("album-hub:运维钮改名-SE-相册创建", alb.status < 300 && !!aid, "HTTP " + alb.status);
      if (!aid) return;
      const reqLog = [];
      const onReq = (req) => { try { reqLog.push({ url: req.url(), method: req.method(), body: req.postData() || null }); } catch (e) { /* 请求对象不可得 */ } };
      try {
        page.on("request", onReq);
        await nav(page, "#photos");
        await page.click("#photoSubnav button[data-view='manage']");
        await page.waitForSelector("#photoManage:not(.hide)", { timeout: 5000 });
        await page.evaluate(() => globalThis.HX.photos.loadAlbums());
        await page.waitForFunction((n) => Array.from(document.querySelectorAll("#albumManageBody tr")).some(tr => tr.textContent.includes(n)), { timeout: 10000 }, aname);
        const ops = await page.evaluate((n) => {
          const row = Array.from(document.querySelectorAll("#albumManageBody tr")).find(tr => tr.textContent.includes(n));
          return row ? Array.from(row.querySelectorAll("button")).map(b => b.textContent.trim()) : [];
        }, aname);
        ok("album-hub:运维钮可达-查看/改名/改绑/放映/密码/删除齐备", ["查看", "改名", "改绑", "放映", "设密", "删除"].every(t => ops.includes(t)), ops.join("|"));
        const m = net.mark();
        await page.evaluate((n) => {
          const row = Array.from(document.querySelectorAll("#albumManageBody tr")).find(tr => tr.textContent.includes(n));
          const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("改名"));
          if (btn) btn.click();
        }, aname);
        await page.waitForSelector("#modal:not(.hide) #modalBody input", { timeout: 5000 });
        await page.evaluate((nn) => { document.querySelector("#modalBody input").value = nn; }, newName);
        await confirmDialog(page);
        const put = await waitMethod(net, /\/api\/vision\/albums\/[\w-]+$/, "PUT", 10000, m);
        ok("album-hub:运维钮改名-PUT 2xx", !!put && put.status < 300, put ? "HTTP " + put.status : "no response");
        const putReq = reqLog.find(r => r.method === "PUT" && /\/api\/vision\/albums\/[\w-]+$/.test(r.url));
        let putBody = null; try { putBody = putReq ? JSON.parse(putReq.body) : null; } catch (e) { /* 非 JSON */ }
        ok("album-hub:运维钮改名-PUT 全量语义（绑定字段随 name 同送）", !!putBody && putBody.name === newName && ("storageProfileId" in putBody) && ("storagePrefix" in putBody), JSON.stringify(putBody));
        await page.waitForFunction((n) => Array.from(document.querySelectorAll("#albumManageBody tr")).some(tr => tr.textContent.includes(n)), { timeout: 10000 }, newName);
        ok("album-hub:运维钮改名-行名更新", true);
        const md = net.mark();
        await page.evaluate((n) => {
          const row = Array.from(document.querySelectorAll("#albumManageBody tr")).find(tr => tr.textContent.includes(n));
          const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("删除"));
          if (btn) btn.click();
        }, newName);
        await confirmDialog(page);
        const del = await waitMethod(net, /\/api\/vision\/albums\/[\w-]+$/, "DELETE", 10000, md);
        ok("album-hub:运维钮改名-删回 DELETE 2xx", !!del && del.status < 300, del ? "HTTP " + del.status : "no response");
        await page.waitForFunction((n) => !Array.from(document.querySelectorAll("#albumManageBody tr")).some(tr => tr.textContent.includes(n)), { timeout: 10000 }, newName).catch(() => {});
        const gone = await page.evaluate((n) => !Array.from(document.querySelectorAll("#albumManageBody tr")).some(tr => tr.textContent.includes(n)), newName);
        ok("album-hub:运维钮改名-删回后列表无残留", gone);
        const back = unwrapList(await apiCall(page, "GET", "/api/vision/albums"));
        ok("album-hub:运维钮改名-服务端无残留", !back.some(a => a && (a.name === newName || a.id === aid)));
      } finally {
        page.off("request", onReq);
        await apiCall(page, "DELETE", "/api/vision/albums/" + encodeURIComponent(aid)).catch(() => {});
      }
    }
  },
  {
    name: "album-hub:settings 类型切换条件字段（DOM+网络双证）",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const pname = "SEED-hub-local-" + SFX;
      await nav(page, "#settings", "#storageCard");
      const init = await page.evaluate(() => ({
        local: !!document.getElementById("spTypeLocal"),
        s3: !!document.getElementById("spTypeS3"),
        s3Checked: !!(document.getElementById("spTypeS3") || {}).checked,
        lpHidden: !!(document.getElementById("spLocalPath") || {}).classList.contains("hide"),
        epVisible: !!(document.getElementById("spEndpoint") || {}).offsetParent
      }));
      ok("album-hub:settings 类型-单选在位（S3 默认+本地路径初始隐藏）", init.local && init.s3 && init.s3Checked && init.lpHidden, JSON.stringify(init));
      await page.click("#spTypeLocal");
      const localState = await page.evaluate(() => ({
        lpVisible: !!(document.getElementById("spLocalPath") || {}).offsetParent,
        epHidden: !(document.getElementById("spEndpoint") || {}).offsetParent,
        bkHidden: !(document.getElementById("spBucket") || {}).offsetParent
      }));
      ok("album-hub:settings 类型-LOCAL 本地路径可见+S3 字段隐藏（DOM 证）", localState.lpVisible && localState.epHidden && localState.bkHidden, JSON.stringify(localState));
      /* scope 选 domain:vision（global 位已被既有配置占用——storage-mgmt 实测口径） */
      await page.evaluate(() => {
        const sel = document.getElementById("spScope");
        const opt = Array.from(sel.options).find(o => o.value.includes("vision"));
        if (opt) { sel.value = opt.value; sel.dispatchEvent(new Event("change", { bubbles: true })); }
      });
      const reqLog = [];
      const onReq = (req) => { try { reqLog.push({ url: req.url(), method: req.method(), body: req.postData() || null }); } catch (e) { /* 请求对象不可得 */ } };
      page.on("request", onReq);
      try {
        await page.type("#spName", pname);
        await page.type("#spLocalPath", "/tmp/" + pname);
        const mc = net.mark();
        await page.click("#storageCard [data-act='sp-create']");
        const post = await waitMethod(net, /\/api\/storage\/profiles$/, "POST", 15000, mc);
        ok("album-hub:settings 类型-LOCAL 创建 POST 有响应", !!post, post ? "HTTP " + post.status : "no response");
        const postReq = reqLog.find(r => r.method === "POST" && /\/api\/storage\/profiles$/.test(r.url));
        let postBody = null; try { postBody = postReq ? JSON.parse(postReq.body) : null; } catch (e) { /* 非 JSON */ }
        ok("album-hub:settings 类型-LOCAL 请求体携 type=LOCAL+localPath（网络证）", !!postBody && postBody.type === "LOCAL" && !!postBody.localPath, JSON.stringify(postBody && { type: postBody.type, localPath: postBody.localPath }));
        let created = false;
        if (post && post.status < 300) {
          await page.waitForFunction((n) => Array.from(document.querySelectorAll("#storageTable tbody tr")).some(r => r.textContent.includes(n)), { timeout: 10000 }, pname).catch(() => {});
          const rowTxt = await page.evaluate((n) => {
            const row = Array.from(document.querySelectorAll("#storageTable tbody tr")).find(r => r.textContent.includes(n));
            return row ? row.textContent : "";
          }, pname);
          ok("album-hub:settings 类型-LOCAL 行出现（类型列徽标可见）", /本地目录|对象存储/.test(rowTxt), rowTxt.slice(0, 80));
          created = true;
        } else {
          /* 后端未部署期回落：服务端校验消息可见（endpoint 与 bucket 必填）——禁静默 */
          await page.waitForFunction(() => { const m = document.getElementById("spMsg"); return m && m.textContent.length > 0; }, { timeout: 8000 }).catch(() => {});
          const msg = await page.$eval("#spMsg", el => el.textContent);
          ok("album-hub:settings 类型-LOCAL 后端未部署回落-服务端消息可见（禁静默）", msg.length > 0, msg.slice(0, 80));
        }
        await page.click("#spTypeS3");
        const backState = await page.evaluate(() => ({
          lpHidden: !(document.getElementById("spLocalPath") || {}).offsetParent,
          epVisible: !!(document.getElementById("spEndpoint") || {}).offsetParent
        }));
        ok("album-hub:settings 类型-S3 回切本地路径隐藏+S3 字段可见（DOM 证）", backState.lpHidden && backState.epVisible, JSON.stringify(backState));
        if (created) {
          const prof = envProfiles(await apiCall(page, "GET", "/api/storage/profiles")).find(p => p.name === pname);
          if (prof) {
            const del = await apiCall(page, "DELETE", "/api/storage/profiles/" + encodeURIComponent(prof.id));
            ok("album-hub:settings 类型-清理 DELETE 2xx", del.status < 300, "HTTP " + del.status);
          }
        }
      } finally {
        page.off("request", onReq);
        await page.evaluate(() => { if (globalThis.HX.settingsStorage && globalThis.HX.settingsStorage.storageFormReset) globalThis.HX.settingsStorage.storageFormReset(); });
      }
    }
  },
  {
    name: "album-hub:下拉填充+零丢失锚点（信封修复实证）",
    async fn(ctx) {
      const { page, ok } = ctx;
      await nav(page, "#photos");
      await page.click("#photoSubnav button[data-view='manage']");
      await page.waitForSelector("#photoManage:not(.hide)", { timeout: 5000 });
      const optCount = await page.evaluate(() => {
        const sel = document.getElementById("albumStorage");
        return sel ? sel.options.length : -1;
      });
      ok("album-hub:下拉填充-桥接下拉含 profile 选项（信封修复实证）", optCount > 1, "options=" + optCount);
      const anchors = await page.evaluate(() => ({
        catTree: !!document.getElementById("catManageTree"),
        scan: !!document.querySelector("#photoManage [data-act='scanPhotos']"),
        uploadMsg: !!document.getElementById("uploadMsg"),
        sidebarTree: !!document.getElementById("albumTreeBody"),
        trash: !!document.getElementById("photoTrash") || !!document.querySelector("#photoSubnav button[data-view='trash']")
      }));
      ok("album-hub:零丢失锚点-分类树+扫描+相册树+回收站入口", anchors.catTree && anchors.scan && anchors.sidebarTree && anchors.trash, JSON.stringify(anchors));
    }
  }
];

/* ===== 独立运行模式（run.js 注册行注释态——主会话裁决⑤；books-full 独立模式先例）=====
 * 用法：node specs/album-manage-hub.mjs；默认 /console/* 拦截回本地源文件（部署前源级预验）；E2E_NO_OVERRIDE=1 关闭拦截。
 * Chrome 启动 flag（实证 Chrome 158）：拦截模式 + 非安全上下文（http 私网 origin）→ Private Network Access 拦截私网 fetch
 *（「not a secure context...more-private address space」）——--unsafely-treat-insecure-origin-as-secure 解除；run.js 模式不受影响（无拦截基线正常）。 */
if (process.argv[1] && process.argv[1].replace(/\\/g, "/").endsWith("album-manage-hub.mjs")) {
  const puppeteer = (await import("puppeteer-core")).default;
  const browser = await puppeteer.launch({
    executablePath: process.env.E2E_CHROME || "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
    headless: "new",
    args: ["--no-sandbox", "--disable-dev-shm-usage", "--mute-audio", "--autoplay-policy=no-user-gesture-required", "--window-size=1440,900",
      "--unsafely-treat-insecure-origin-as-secure=" + BASE]
  });
  const page = await newPage(browser);
  if (!process.env.E2E_NO_OVERRIDE) await enableLocalFrontend(page);
  const ctx = makeCtx(page, browser);
  const reportLines = ["album-manage-hub standalone " + new Date().toISOString() + "  target=" + BASE + (process.env.E2E_NO_OVERRIDE ? "" : "  LOCAL-FRONTEND") + "  " + RUN_TAG];
  let loginErr = null;
  try { await forceLogin(page); console.log("bootstrap login OK"); } catch (e) { loginErr = e; console.error("bootstrap login FAILED: " + (e && e.message)); }
  if (loginErr) reportLines.push("FAIL bootstrap:login :: " + (loginErr.message || loginErr));
  let failed = loginErr ? 1 : 0;
  for (const p of (loginErr ? [] : points)) {
    const mark = ctx.results.length;
    const t0 = Date.now();
    let err = null;
    try { await p.fn(ctx); } catch (e) { err = e; }
    const ms = Date.now() - t0;
    const asserts = ctx.results.slice(mark);
    const bad = asserts.filter(a => !a.pass);
    const pass = !err && bad.length === 0;
    if (!pass) failed++;
    const line = (pass ? "PASS " : "FAIL ") + p.name + "  (" + ms + "ms, assertions=" + asserts.length + ")" + (err ? "  THREW: " + (err.message || err) : bad.length ? "  FAILED_ASSERTS: " + bad.map(a => a.name).join("; ") : "");
    console.log(line);
    reportLines.push(line);
  }
  reportLines.push(failed ? "ALBUM_HUB_HAS_FAILURES (" + failed + "/" + points.length + ")" : "ALBUM_HUB_ALL_OK (" + points.length + "/" + points.length + ")");
  const tmpDir = path.join(HERE, ".tmp", "album-manage-hub");
  fs.mkdirSync(tmpDir, { recursive: true });
  fs.writeFileSync(path.join(tmpDir, "last-run.txt"), reportLines.join("\n") + "\n", "utf8");
  console.log("");
  console.log(reportLines.join("\n"));
  console.log("\nreport: " + path.join(tmpDir, "last-run.txt"));
  await browser.close().catch(() => {});
  process.exit(failed ? 1 : 0);
}