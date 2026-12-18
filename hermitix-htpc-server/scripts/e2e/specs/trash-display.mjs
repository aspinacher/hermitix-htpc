// specs/trash-display.mjs — 2026-12-18 第296轮·trash-dto-name 配方落地批：回收站行展示（名称主标签+相册/分类挂链徽章）。
// 1 点：建（相册×2+分类×2+唯一 PNG 上传→双挂链）→ 软删 → 验（行主标签=文件名；FORMAT/SIZE/taken 降副信息；
// 相册/分类徽章=;; 聚合首值+title 全量；daysLeft 倒计时队尾）→ 彻底删自清理（服务端零残留，finally 兜底）。
// 徽章=名称即数据（cat-cnt 节点·textContent=首值·title=;; 聚合原值）；聚合序非契约 → 断言按名称内容定位、与序无关。
//
// 注册态（主会话裁决⑤·注释态交付）：第296轮时点 dev01 未部署后端 trash-dto-name 批——
// 2026-12-18 live GET /api/vision/trash items 无 name/albumName/categoryName（实测），现在启用必红。
// 主会话部署后端名称批后，在 run.js SPEC_FILES 增加下一行启用：
// ["trash-display", "./specs/trash-display.mjs"],
import { nav, apiCall, writeUniquePng, RUN_TAG } from "../lib.mjs";

const SFX = Date.now().toString(36);
function unwrap(r) {
  const b = r && r.data;
  if (Array.isArray(b)) return b;
  if (b && Array.isArray(b.items)) return b.items;
  if (b && b.data && Array.isArray(b.data)) return b.data;
  if (b && b.data && Array.isArray(b.data.items)) return b.data.items;
  return [];
}

export const points = [
  {
    name: "trash-display:回收站行名称主标签+相册/分类徽章",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#photos");
      const alb1 = "E2ETrashAlbumA" + SFX, alb2 = "E2ETrashAlbumB" + SFX;
      const cat1 = "E2ETrashCatA" + SFX, cat2 = "E2ETrashCatB" + SFX;
      const fname = "e2e-trash-display-" + SFX + ".png";
      let newId = null, a1 = null, a2 = null, k1 = null, k2 = null;
      try {
        // 数据准备：API 建测试相册×2/分类×2（id 记录供 finally 清理）
        const c1 = await apiCall(page, "POST", "/api/vision/albums", { name: alb1 });
        a1 = c1 && c1.data && c1.data.data;
        ok("trash-display:建测试相册A", c1.status < 300 && !!a1 && !!a1.id, a1 ? "id=" + a1.id : "HTTP " + c1.status);
        const c2 = await apiCall(page, "POST", "/api/vision/albums", { name: alb2 });
        a2 = c2 && c2.data && c2.data.data;
        ok("trash-display:建测试相册B", c2.status < 300 && !!a2 && !!a2.id, a2 ? "id=" + a2.id : "HTTP " + c2.status);
        const c3 = await apiCall(page, "POST", "/api/vision/categories", { name: cat1 });
        k1 = c3 && c3.data && c3.data.data;
        ok("trash-display:建测试分类A", c3.status < 300 && !!k1 && !!k1.id, k1 ? "id=" + k1.id : "HTTP " + c3.status);
        const c4 = await apiCall(page, "POST", "/api/vision/categories", { name: cat2 });
        k2 = c4 && c4.data && c4.data.data;
        ok("trash-display:建测试分类B", c4.status < 300 && !!k2 && !!k2.id, k2 ? "id=" + k2.id : "HTTP " + c4.status);
        if (!a1 || !a1.id || !a2 || !a2.id || !k1 || !k1.id || !k2 || !k2.id) return;
        // 隔离上传上下文（相册筛选=全部·无分类）——挂链随后经 API 建立，断言源单一
        await page.evaluate(() => {
          const s = document.getElementById("albumFilter");
          if (s) s.value = "";
          if (globalThis.HX.photos.__live) globalThis.HX.photos.__live.photoCategoryId.set("");
        });
        const before = unwrap(await apiCall(page, "GET", "/api/vision/photos?limit=200"));
        const beforeIds = new Set(before.map(p => p && p.id));
        // 唯一字节 PNG（VC-20 幂等去重：复跑不产生新照片）；文件名=回收站行名称主标签判据
        const tmp = writeUniquePng("e2e-trash-display-" + SFX, RUN_TAG + "-" + SFX);
        const inp = await page.$("#photoUpload");
        const mu = net.mark();
        await inp.uploadFile(tmp);
        const resp = await net.wait(/\/api\/vision\/upload/, 20000, mu);
        ok("trash-display:上传 2xx", !!resp && resp.status < 300, resp ? "HTTP " + resp.status : "no response");
        for (let i = 0; i < 25 && !newId; i++) {
          await ctx.sleep(400);
          const now = unwrap(await apiCall(page, "GET", "/api/vision/photos?limit=200"));
          const hit = now.find(p => p && !beforeIds.has(p.id));
          if (hit) newId = hit.id;
        }
        ok("trash-display:服务端出现新照片", !!newId, "newId=" + newId);
        if (!newId) return;
        // 双挂链：相册A/B（POST albums/{id}/photos 幂等）+ 分类A/B（POST categories/{id}/photos photoIds）
        const l1 = await apiCall(page, "POST", "/api/vision/albums/" + encodeURIComponent(a1.id) + "/photos", { photoId: newId });
        const l2 = await apiCall(page, "POST", "/api/vision/albums/" + encodeURIComponent(a2.id) + "/photos", { photoId: newId });
        const l3 = await apiCall(page, "POST", "/api/vision/categories/" + encodeURIComponent(k1.id) + "/photos", { photoIds: [newId] });
        const l4 = await apiCall(page, "POST", "/api/vision/categories/" + encodeURIComponent(k2.id) + "/photos", { photoIds: [newId] });
        ok("trash-display:双相册挂链 2xx", l1.status < 300 && l2.status < 300, "A=" + l1.status + " B=" + l2.status);
        ok("trash-display:双分类挂链 2xx", l3.status < 300 && l4.status < 300, "A=" + l3.status + " B=" + l4.status);
        // 软删 → 进回收站
        const d1 = await apiCall(page, "DELETE", "/api/vision/photo/" + encodeURIComponent(newId));
        ok("trash-display:软删 2xx（入回收站）", d1.status < 300, "HTTP " + d1.status);
        // 服务端双证：回收站 DTO 携带 name/albumName/categoryName（第295轮名称批契约）
        const trApi = await apiCall(page, "GET", "/api/vision/trash?limit=500&offset=0");
        const tItem = unwrap(trApi).find(x => x && x.photoId === newId);
        ok("trash-display:DTO 携带 name（原文件名）", !!tItem && tItem.name === fname, tItem ? "name=" + tItem.name : "item not found");
        ok("trash-display:DTO albumName 聚合（;;）", !!tItem && typeof tItem.albumName === "string" && tItem.albumName.indexOf(alb1) >= 0 && tItem.albumName.indexOf(alb2) >= 0, tItem ? JSON.stringify(tItem.albumName) : "-");
        ok("trash-display:DTO categoryName 聚合（;;）", !!tItem && typeof tItem.categoryName === "string" && tItem.categoryName.indexOf(cat1) >= 0 && tItem.categoryName.indexOf(cat2) >= 0, tItem ? JSON.stringify(tItem.categoryName) : "-");
        // 进回收站子视图（真实 UI 路径：子导航 trash 按钮）
        await page.waitForSelector("#photoSubnav button[data-view='trash']", { timeout: 5000 });
        const mt = net.mark();
        await page.click("#photoSubnav button[data-view='trash']");
        await page.waitForSelector("#photoTrash:not(.hide)", { timeout: 5000 });
        const tr = await net.wait(/\/api\/vision\/trash/, 10000, mt);
        ok("trash-display:GET /api/vision/trash 200", !!tr && tr.status === 200, tr ? "HTTP " + tr.status : "no response");
        // 行定位：行文本含文件名（名称主标签）；结构断言经 cm-name 子树（主/副/徽章）
        await page.waitForFunction((n) => Array.from(document.querySelectorAll("#trashList .cm-row")).some(r => r.textContent.includes(n)), { timeout: 15000 }, fname).catch(() => {});
        const rowInfo = await page.evaluate((n) => {
          const rows = Array.from(document.querySelectorAll("#trashList .cm-row"));
          const row = rows.find(r => r.textContent.includes(n));
          if (!row) return null;
          const nm = row.querySelector(".cm-name");
          if (!nm) return { rowFound: true };
          const wrap = nm.children[0];
          return {
            rowFound: true,
            primary: wrap && wrap.children[0] ? wrap.children[0].textContent : null,
            secondary: wrap && wrap.children[1] ? wrap.children[1].textContent : null,
            badges: Array.from(nm.querySelectorAll(".cat-cnt")).map(b => ({ text: b.textContent, title: b.title }))
          };
        }, fname);
        ok("trash-display:行出现·主标签=名称", !!(rowInfo && rowInfo.primary === fname), rowInfo && rowInfo.rowFound ? "primary=" + rowInfo.primary : "row not found");
        ok("trash-display:FORMAT/SIZE/taken 降副信息", !!(rowInfo && rowInfo.secondary && /PNG/.test(rowInfo.secondary) && /·/.test(rowInfo.secondary)), rowInfo ? JSON.stringify(rowInfo.secondary) : "-");
        const bAlb = rowInfo && rowInfo.badges ? rowInfo.badges.find(b => b.text === alb1 || b.text === alb2) : null;
        ok("trash-display:相册徽章（首值·title 全量）", !!bAlb && bAlb.title.indexOf(alb1) >= 0 && bAlb.title.indexOf(alb2) >= 0, bAlb ? JSON.stringify(bAlb) : "album badge not found");
        const bCat = rowInfo && rowInfo.badges ? rowInfo.badges.find(b => b.text === cat1 || b.text === cat2) : null;
        ok("trash-display:分类徽章（首值·title 全量）", !!bCat && bCat.title.indexOf(cat1) >= 0 && bCat.title.indexOf(cat2) >= 0, bCat ? JSON.stringify(bCat) : "category badge not found");
        const bDays = rowInfo && rowInfo.badges ? rowInfo.badges.find(b => /剩余|Left/.test(b.text)) : null;
        ok("trash-display:daysLeft 倒计时徽章队尾", !!bDays && /30/.test(bDays.text), bDays ? bDays.text : "days badge not found");
        // 彻底删（自清理）→ 服务端回收站无残留
        const d2 = await apiCall(page, "DELETE", "/api/vision/trash/" + encodeURIComponent(newId));
        ok("trash-display:彻底删除 2xx（自清理）", d2.status < 300, "HTTP " + d2.status);
      } finally {
        // 零残留兜底（主流程中途抛出仍执行；已删目标重复删 404 忽略）：彻底删照片 → 删相册 → 删分类 → UI 状态复位
        try {
          if (newId) await apiCall(page, "DELETE", "/api/vision/trash/" + encodeURIComponent(newId));
          if (a1 && a1.id) await apiCall(page, "DELETE", "/api/vision/albums/" + encodeURIComponent(a1.id));
          if (a2 && a2.id) await apiCall(page, "DELETE", "/api/vision/albums/" + encodeURIComponent(a2.id));
          if (k1 && k1.id) await apiCall(page, "DELETE", "/api/vision/categories/" + encodeURIComponent(k1.id));
          if (k2 && k2.id) await apiCall(page, "DELETE", "/api/vision/categories/" + encodeURIComponent(k2.id));
          await page.evaluate(() => {
            const s = document.getElementById("albumFilter");
            if (s) s.value = "";
            if (globalThis.HX.photos.__live) globalThis.HX.photos.__live.photoCategoryId.set("");
            const b = document.querySelector("#photoSubnav button[data-view='browse']");
            if (b) b.click();
          });
        } catch (e) { /* 清理失败不掩盖主流程判定——报告如实呈现 */ }
      }
    }
  }
];
