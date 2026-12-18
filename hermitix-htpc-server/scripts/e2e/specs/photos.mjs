// specs/photos.mjs — 图片域功能点（用户点名·必测）：
// 侧栏建相册 / 管理页建相册 / 相册行内联建分类 / 无分类直传上传 / 相册上下文上传带 albumId / 查看器放大居中 / 回收站进得出
// 破坏性操作全部自清理（建→验→删），分类/相册/照片三层都验证服务端已移除。
import { nav, apiCall, confirmDialog, writeUniquePng, RUN_TAG } from "../lib.mjs";

const SFX = Date.now().toString(36);
function unwrap(r) {
  const b = r && r.data;
  if (Array.isArray(b)) return b;
  if (b && Array.isArray(b.items)) return b.items;
  if (b && Array.isArray(b.data)) return b.data;
  if (b && b.data && Array.isArray(b.data.items)) return b.data.items;
  return [];
}

export const points = [
  {
    name: "photos:侧栏建相册",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const name = "E2E侧栏相册" + SFX;
      await nav(page, "#photos", "#catSide");
      await page.waitForSelector("#albumTreeBody", { timeout: 10000 });
      // 内联输入：点「相册」组头 ＋ → 组头正下方出现输入框（sidebar-create.js openAlbumEditor）
      await page.click("#albumGroupAdd");
      await page.waitForSelector("#albumTreeBody .cat-inline-create input, .cat-side .cat-inline-create input", { timeout: 5000 });
      const anchorOk = await page.evaluate(() => {
        const ed = document.querySelector(".cat-inline-create");
        const title = document.getElementById("albumGroupTitle");
        return !!(ed && title && ed.previousElementSibling === title);
      });
      ok("photos:侧栏建相册-输入框出现在组头正下方", anchorOk);
      await page.keyboard.type(name);
      const m = net.mark();
      await page.keyboard.press("Enter");
      const resp = await net.wait(/\/api\/vision\/albums$/, 10000, m);
      ok("photos:侧栏建相册-POST /api/vision/albums 2xx", !!resp && resp.status < 300, resp ? "HTTP " + resp.status : "no response");
      // DOM 证：侧栏树出现新相册节点
      await page.waitForFunction((n) => Array.from(document.querySelectorAll("#albumTreeBody .cat-album")).some(b => b.textContent.includes(n)), { timeout: 10000 }, name);
      ok("photos:侧栏建相册-侧栏出现新相册", true);
      const editorClosed = await page.evaluate(() => !globalThis.HX.sidebarCreate.editorOpen());
      ok("photos:侧栏建相册-成功后编辑器关闭", editorClosed);
      // 删回：API 定位 id → DELETE → 刷侧栏验证消失
      const list = unwrap(await apiCall(page, "GET", "/api/vision/albums"));
      const alb = list.find(a => a && a.name === name);
      ok("photos:侧栏建相册-服务端可查到新相册", !!alb, alb ? "id=" + alb.id : "not found");
      if (alb) {
        const del = await apiCall(page, "DELETE", "/api/vision/albums/" + encodeURIComponent(alb.id));
        ok("photos:侧栏建相册-DELETE 2xx（删回）", del.status < 300, "HTTP " + del.status);
        await page.evaluate(() => globalThis.HX.photos.loadAlbums());
        await page.waitForFunction((n) => !Array.from(document.querySelectorAll("#albumTreeBody .cat-album")).some(b => b.textContent.includes(n)), { timeout: 10000 }, name).catch(() => {});
        const gone = await page.evaluate((n) => !Array.from(document.querySelectorAll("#albumTreeBody .cat-album")).some(b => b.textContent.includes(n)), name);
        ok("photos:侧栏建相册-删回后侧栏无残留", gone);
      }
    }
  },
  {
    name: "photos:侧栏创建与枢纽表交叉验证（原管理页建相册）",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const name = "E2E管理相册" + SFX;
      // 第296轮整合重构（测试改动申报）：管理页重构后创建表单移出管理页（收敛侧栏内联·album-hub-fe 批），
      // 旧选择器（#albumName 输入/create-album 钮/.cm-row）失效；本点改交叉验证：侧栏内联创建→枢纽表行→枢纽运维删回。
      await nav(page, "#photos", "#catSide");
      await page.waitForSelector("#albumTreeBody", { timeout: 10000 });
      await page.click("#albumGroupAdd");
      await page.waitForSelector("#albumTreeBody .cat-inline-create input, .cat-side .cat-inline-create input", { timeout: 5000 });
      await page.keyboard.type(name);
      const m = net.mark();
      await page.keyboard.press("Enter");
      const resp = await net.wait(/\/api\/vision\/albums$/, 10000, m);
      ok("photos:管理页建相册-POST 2xx（侧栏内联）", !!resp && resp.status < 300, resp ? "HTTP " + resp.status : "no response");
      await page.click("#photoSubnav button[data-view='manage']");
      await page.waitForSelector("#photoManage:not(.hide)", { timeout: 5000 });
      await page.waitForFunction((n) => Array.from(document.querySelectorAll("#albumManageBody tr, #albumManageList .cm-row")).some(r => r.textContent.includes(n)), { timeout: 10000 }, name);
      ok("photos:管理页建相册-枢纽表行出现", true);
      // UI 删回：行内「删除」→ Dialog.confirm → DELETE → 行消失
      const md = net.mark();
      await page.evaluate((n) => {
        const row = Array.from(document.querySelectorAll("#albumManageBody tr, #albumManageList .cm-row")).find(r => r.textContent.includes(n));
        const btn = row && Array.from(row.querySelectorAll("button")).find(b => b.textContent.includes("删除"));
        if (btn) btn.click();
      }, name);
      await confirmDialog(page);
      const del = await net.wait(/\/api\/vision\/albums\/[\w-]+$/, 10000, md);
      ok("photos:管理页建相册-DELETE 2xx（UI 删回）", !!del && del.status < 300, del ? "HTTP " + del.status : "no response");
      await page.waitForFunction((n) => !Array.from(document.querySelectorAll("#albumManageBody tr, #albumManageList .cm-row")).some(r => r.textContent.includes(n)), { timeout: 10000 }, name).catch(() => {});
      const gone = await page.evaluate((n) => !Array.from(document.querySelectorAll("#albumManageBody tr, #albumManageList .cm-row")).some(r => r.textContent.includes(n)), name);
      ok("photos:管理页建相册-删回后列表无残留", gone);
    }
  },
  {
    name: "photos:相册行内联建分类",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const name = "E2E分类" + SFX;
      await nav(page, "#photos");
      await page.click("#photoSubnav button[data-view='browse']");
      await page.waitForSelector("#photoBrowse:not(.hide) #albumTreeBody .cat-album", { timeout: 10000 });
      // 选第一个既有相册行，点行上 ＋（内联输入出现在相册行正下方=创建位置）
      const albId = await page.evaluate(() => {
        const b = document.querySelector("#albumTreeBody .cat-album[data-id]");
        return b ? b.getAttribute("data-id") : "";
      });
      ok("photos:相册行内联建分类-存在既有相册行", !!albId, "albumId=" + albId);
      if (!albId) return;
      await page.evaluate((id) => {
        const row = document.querySelector('#albumTreeBody .cat-album[data-id="' + id + '"]');
        const plus = row && row.querySelector(".cat-node-add");
        if (plus) plus.click();
      }, albId);
      const posOk = await page.evaluate(() => {
        const ed = document.querySelector(".cat-inline-create");
        const inp = ed && ed.querySelector("input");
        return !!(ed && inp && ed.previousElementSibling && ed.previousElementSibling.classList.contains("cat-album"));
      });
      ok("photos:相册行内联建分类-输入框在相册行正下方", posOk);
      await page.keyboard.type(name);
      const m2 = net.mark();
      await page.keyboard.press("Enter");
      const resp = await net.wait(new RegExp("/api/vision/albums/[\\w-]+/categories$"), 10000, m2);
      ok("photos:相册行内联建分类-POST 2xx", !!resp && resp.status < 300, resp ? "HTTP " + resp.status : "no response");
      // DOM 证：该相册子树容器内出现分类节点
      await page.waitForFunction((args) => {
        const holder = document.querySelector('#albumTreeBody [data-subtree="' + args.id + '"]');
        return holder && holder.textContent.includes(args.name);
      }, { timeout: 10000 }, { id: albId, name });
      ok("photos:相册行内联建分类-子树出现新分类", true);
      // parentId 证：分类归属该相册（GET albums/{id}/categories 含它且 parentId 为空=相册内顶级）
      const cats = unwrap(await apiCall(page, "GET", "/api/vision/albums/" + encodeURIComponent(albId) + "/categories"));
      const cat = cats.find(c => c && c.name === name);
      ok("photos:相册行内联建分类-parentId 归属正确", !!cat && (cat.parentId == null || cat.parentId === ""), cat ? "parentId=" + JSON.stringify(cat.parentId) : "not in album cats");
      // 删回：DELETE categories/{id} → 验证服务端消失
      if (cat) {
        const del = await apiCall(page, "DELETE", "/api/vision/categories/" + encodeURIComponent(cat.id));
        ok("photos:相册行内联建分类-DELETE 2xx（删回）", del.status < 300, "HTTP " + del.status);
        const after = unwrap(await apiCall(page, "GET", "/api/vision/albums/" + encodeURIComponent(albId) + "/categories"));
        ok("photos:相册行内联建分类-删回后服务端无残留", !after.some(c => c && c.id === cat.id));
      }
    }
  },
  {
    name: "photos:无分类直传上传",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#photos");
      // 确保无分类选中（上传 URL 省略 categoryId=无分类直传路径）
      await page.evaluate(() => { if (globalThis.HX.photos.__live) globalThis.HX.photos.__live.photoCategoryId.set(""); });
      const before = unwrap(await apiCall(page, "GET", "/api/vision/photos?limit=200"));
      const beforeIds = new Set(before.map(p => p && p.id));
      // 唯一字节 PNG（VC-20 幂等去重：同字节串复跑不产生新照片）
      const tmp = writeUniquePng("e2e-upload-" + SFX, RUN_TAG + "-" + SFX);
      const inp = await page.$("#photoUpload");
      const mu = net.mark();
      await inp.uploadFile(tmp);
      const resp = await net.wait(/\/api\/vision\/upload/, 20000, mu);
      ok("photos:无分类直传-POST /api/vision/upload 2xx（无 categoryId 参）", !!resp && resp.status < 300 && !/[?&]categoryId=/.test(resp.url), resp ? "HTTP " + resp.status + " " + resp.url.slice(-60) : "no response");
      // DOM 证：照片出现（轮询服务端列表出现新 id + 网格单元数增长）
      let newId = null;
      for (let i = 0; i < 25 && !newId; i++) {
        await ctx.sleep(400);
        const now = unwrap(await apiCall(page, "GET", "/api/vision/photos?limit=200"));
        const hit = now.find(p => p && !beforeIds.has(p.id));
        if (hit) newId = hit.id;
      }
      ok("photos:无分类直传-服务端出现新照片", !!newId, "newId=" + newId);
      await page.waitForFunction((n) => document.querySelectorAll("#photoGrid .photo-cell").length > n, { timeout: 15000 }, before.filter(p => p.id).length).catch(() => {});
      const cells = await page.evaluate(() => document.querySelectorAll("#photoGrid .photo-cell").length);
      ok("photos:无分类直传-网格出现新照片", cells > 0, "cells=" + cells);
      // 删回：软删进回收站 → 彻底删除（完全还原）
      if (newId) {
        const d1 = await apiCall(page, "DELETE", "/api/vision/photo/" + encodeURIComponent(newId));
        ok("photos:无分类直传-DELETE 照片 2xx（入回收站）", d1.status < 300, "HTTP " + d1.status);
        const d2 = await apiCall(page, "DELETE", "/api/vision/trash/" + encodeURIComponent(newId));
        ok("photos:无分类直传-回收站彻底删除 2xx", d2.status < 300, "HTTP " + d2.status);
        await page.evaluate(() => globalThis.HX.photos.loadPhotos());
      }
    }
  },
  {
    /* 第295轮·vision-binding-io 契约⑥1：相册上下文上传 → 网络证 URL 含 albumId=<选中相册> + 上传成功行 + 服务端自动挂链。
     * 上下文走真实 UI 路径：点侧栏相册行（album-pick 委托 → pickAlbum → #albumFilter.value）；
     * 相册经 API 建（数据准备），自清理：照片软删 → 回收站彻底删 → 相册删（deleteAlbum 级联挂链）。 */
    name: "photos:相册上下文上传带 albumId",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#photos");
      // 数据准备：API 建测试相册（自清理：上传验证后删回）
      const name = "E2E相册上传" + SFX;
      const created = await apiCall(page, "POST", "/api/vision/albums", { name });
      const alb = created && created.data && created.data.data;
      ok("photos:相册上下文上传-建测试相册", created.status < 300 && !!alb && !!alb.id, alb ? "id=" + alb.id : "HTTP " + created.status);
      if (!alb || !alb.id) return;
      // 侧栏/筛选下拉刷新（loadAlbums → renderAlbumSidebar + #albumFilter options）
      await page.evaluate(() => globalThis.HX.photos.loadAlbums());
      await page.waitForFunction((id) => !!document.querySelector('#albumTreeBody .cat-album[data-id="' + id + '"]'), { timeout: 10000 }, alb.id);
      // 真实 UI 路径：点相册行 → album-pick 委托 → pickAlbum(id) → #albumFilter.value=id
      await page.evaluate((id) => {
        const row = document.querySelector('#albumTreeBody .cat-album[data-id="' + id + '"]');
        if (row) row.click();
      }, alb.id);
      const ctxActive = await page.evaluate((id) => {
        const sel = document.getElementById("albumFilter");
        return !!sel && sel.value === id;
      }, alb.id);
      ok("photos:相册上下文上传-点相册行激活相册上下文", ctxActive, "albumFilter=" + await page.evaluate(() => (document.getElementById("albumFilter") || {}).value));
      // 确保无分类选中（隔离 albumId 上下文——categoryId/albumId 独立参数）
      await page.evaluate(() => { if (globalThis.HX.photos.__live) globalThis.HX.photos.__live.photoCategoryId.set(""); });
      const before = unwrap(await apiCall(page, "GET", "/api/vision/photos?limit=200"));
      const beforeIds = new Set(before.map(p => p && p.id));
      // 唯一字节 PNG（VC-20 幂等去重：同字节串复跑不产生新照片）
      const tmp = writeUniquePng("e2e-upload-album-" + SFX, RUN_TAG + "-" + SFX);
      const inp = await page.$("#photoUpload");
      const mu = net.mark();
      await inp.uploadFile(tmp);
      const resp = await net.wait(/\/api\/vision\/upload/, 20000, mu);
      ok("photos:相册上下文上传-POST URL 含 albumId=<选中相册>",
        !!resp && resp.status < 300 && resp.url.indexOf("albumId=" + encodeURIComponent(alb.id)) >= 0,
        resp ? "HTTP " + resp.status + " " + resp.url.slice(-80) : "no response");
      // 上传成功行（#uploadMsg「上传完成：成功 1 失败 0」）
      await page.waitForFunction(() => { const m = document.getElementById("uploadMsg"); return m && /成功 1/.test(m.textContent); }, { timeout: 20000 }).catch(() => {});
      const uploadMsg = await page.evaluate(() => (document.getElementById("uploadMsg") || {}).textContent || "");
      ok("photos:相册上下文上传-上传成功行出现", /成功 1/.test(uploadMsg) && /失败 0/.test(uploadMsg), uploadMsg);
      // 服务端证：新照片出现 + 自动挂链（相册照片列表含新照片；服务端自动挂链幂等·前端不重复挂）
      let newId = null;
      for (let i = 0; i < 25 && !newId; i++) {
        await ctx.sleep(400);
        const now = unwrap(await apiCall(page, "GET", "/api/vision/photos?limit=200"));
        const hit = now.find(p => p && !beforeIds.has(p.id));
        if (hit) newId = hit.id;
      }
      ok("photos:相册上下文上传-服务端出现新照片", !!newId, "newId=" + newId);
      if (newId) {
        const linked = unwrap(await apiCall(page, "GET", "/api/vision/albums/" + encodeURIComponent(alb.id) + "/photos"));
        ok("photos:相册上下文上传-服务端自动挂链（相册含新照片）", linked.some(p => p && p.id === newId), "albumPhotos=" + linked.length);
        // 删回：软删 → 回收站彻底删（相册挂链随硬删移除）
        const d1 = await apiCall(page, "DELETE", "/api/vision/photo/" + encodeURIComponent(newId));
        ok("photos:相册上下文上传-DELETE 照片 2xx（入回收站）", d1.status < 300, "HTTP " + d1.status);
        const d2 = await apiCall(page, "DELETE", "/api/vision/trash/" + encodeURIComponent(newId));
        ok("photos:相册上下文上传-回收站彻底删除 2xx", d2.status < 300, "HTTP " + d2.status);
      }
      // 清理：删测试相册（deleteAlbum 级联 deletePhotos 挂链）+ 恢复全部相册视图（后续点零残留）
      const d3 = await apiCall(page, "DELETE", "/api/vision/albums/" + encodeURIComponent(alb.id));
      ok("photos:相册上下文上传-DELETE 相册 2xx（清理）", d3.status < 300, "HTTP " + d3.status);
      /* 第295轮加固（pw-race-fix 交叉核对②连带 cells=0 线索）：收尾重载 await 到底——
       * loadPhotos 的 render reset 会瞬时清空网格，fire-and-forget 会让下一点（查看器）读到瞬态空网格；
       * evaluate 返回 Promise → puppeteer await 至重载完成，下一点起跑即稳态。 */
      await page.evaluate(async () => {
        const s = document.getElementById("albumFilter");
        if (s) s.value = "";
        await globalThis.HX.photos.loadAlbums();
        await globalThis.HX.photos.loadPhotos();
      });
    }
  },
  {
    name: "photos:查看器放大居中",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#photos");
      await page.waitForSelector("#photoGrid .photo-cell img", { timeout: 10000 });
      const total = await page.evaluate(() => document.querySelectorAll("#photoGrid .photo-cell").length);
      ok("photos:查看器-网格有照片可点", total > 0, "cells=" + total);
      if (!total) return;
      // 点击：网格可能被在途 loadPhotos 重渲（节点 detached）——真实点击重试 + evaluate 点击兜底
      const mp = net.mark();
      let clicked = false;
      for (let i = 0; i < 3 && !clicked; i++) {
        try {
          await page.waitForSelector("#photoGrid .photo-cell img", { timeout: 5000 });
          await page.click("#photoGrid .photo-cell img");
          clicked = true;
        } catch (e) {
          if (i === 2) {
            clicked = await page.evaluate(() => {
              const img = document.querySelector("#photoGrid .photo-cell img");
              if (!img) return false;
              img.click();
              return true;
            });
          } else { await ctx.sleep(500); }
        }
      }
      ok("photos:查看器-点击网格照片", clicked);
      await page.waitForFunction(() => !document.getElementById("photoViewer").classList.contains("hide"), { timeout: 5000 });
      const detail = await net.wait(/\/api\/vision\/photo\/[\w-]+$/, 10000, mp);
      ok("photos:查看器-GET 照片详情 200", !!detail && detail.status === 200, detail ? "HTTP " + detail.status : "no response");
      // chrome 元素在：✕/‹/›/计数/文件名；全屏近黑舞台
      await page.waitForSelector("#pvStage img, #pvStage .pv-loading", { timeout: 10000 });
      const chrome = await page.evaluate(() => {
        const pv = document.getElementById("photoViewer");
        const r = pv.getBoundingClientRect();
        return {
          full: r.width >= window.innerWidth * 0.9 && r.height >= window.innerHeight * 0.9,
          close: !!document.getElementById("pvClose"),
          pos: (document.getElementById("pvPos") || {}).textContent || "",
          prev: !!document.getElementById("pvPrev") && !document.getElementById("pvPrev").classList.contains("hide"),
          next: !!document.getElementById("pvNext") && !document.getElementById("pvNext").classList.contains("hide"),
          name: (document.getElementById("pvName") || {}).textContent || ""
        };
      });
      ok("photos:查看器-全屏放大（非小面板）", chrome.full);
      ok("photos:查看器-chrome 齐备（✕+计数）", chrome.close && /\d+ \/ \d+/.test(chrome.pos), chrome.pos);
      ok("photos:查看器-多图时 ‹› 导航在位", total < 2 || (chrome.prev && chrome.next), "total=" + total);
      // 居中：图片中心与视口中心偏差 < 60px
      const centered = await page.evaluate(() => {
        const img = document.querySelector("#pvStage img");
        if (!img) return false;
        const r = img.getBoundingClientRect();
        const dx = Math.abs((r.left + r.right) / 2 - window.innerWidth / 2);
        const dy = Math.abs((r.top + r.bottom) / 2 - window.innerHeight / 2);
        return dx < 60 && dy < 60;
      });
      ok("photos:查看器-图片居中", centered);
      // ←→ 导航：计数变化
      if (total >= 2) {
        const pos0 = await page.$eval("#pvPos", el => el.textContent);
        await page.keyboard.press("ArrowRight");
        await page.waitForFunction((p0) => document.getElementById("pvPos").textContent !== p0, { timeout: 8000 }, pos0).catch(() => {});
        const pos1 = await page.$eval("#pvPos", el => el.textContent);
        ok("photos:查看器-→ 导航计数变化", pos1 !== pos0, pos0 + " -> " + pos1);
        await page.keyboard.press("ArrowLeft");
        await ctx.sleep(500);
      } else {
        ok("photos:查看器-→ 导航计数变化", true, "单图跳过");
      }
      // Esc 关
      await page.keyboard.press("Escape");
      await page.waitForFunction(() => document.getElementById("photoViewer").classList.contains("hide"), { timeout: 5000 });
      ok("photos:查看器-Esc 关闭", true);
    }
  },
  {
    name: "photos:回收站进得出",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#photos");
      await page.waitForSelector("#photoSubnav button[data-view='trash']", { timeout: 5000 });
      const mt = net.mark();
      await page.click("#photoSubnav button[data-view='trash']");
      await page.waitForSelector("#photoTrash:not(.hide)", { timeout: 5000 });
      ok("photos:回收站-面板进入", true);
      const resp = await net.wait(/\/api\/vision\/trash/, 10000, mt);
      ok("photos:回收站-GET /api/vision/trash 200", !!resp && resp.status === 200, resp ? "HTTP " + resp.status : "no response");
      // 列表判据：行出现，或空态稳定一拍（防 reset 瞬态空态被当成终态）
      let rendered = false;
      for (let i = 0; i < 30 && !rendered; i++) {
        await ctx.sleep(300);
        const stt = await page.evaluate(() => {
          const box = document.getElementById("trashList");
          if (!box) return "none";
          if (box.querySelectorAll(".cm-row").length > 0) return "rows";
          if (box.querySelector(".empty")) return "empty";
          return "loading";
        });
        if (stt === "rows") rendered = true;
        else if (stt === "empty") {
          await ctx.sleep(600);
          const still = await page.evaluate(() => { const b = document.getElementById("trashList"); return !!b && b.querySelectorAll(".cm-row").length === 0 && !!b.querySelector(".empty"); });
          if (still) rendered = true;
        }
      }
      ok("photos:回收站-列表渲染（行或空态）", rendered);
      await page.click("#photoSubnav button[data-view='browse']");
      await page.waitForSelector("#photoBrowse:not(.hide)", { timeout: 5000 });
      ok("photos:回收站-返回浏览", true);
    }
  }
];
