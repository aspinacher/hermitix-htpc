// specs/sidebar-collapse.mjs — 第290轮·侧栏折叠批功能点（用户口径「左侧导航栏的相册不能折叠」）：
// ① 相册级折叠（chevron）+ 折叠态持久化跨刷新 ② 展开懒加载子树（折叠态零拉取、展开才拉）
// ③ 组级折叠（只藏相册列表·不动侧栏框架）+ 持久化 ④ 折叠态内联建分类自动展开 ⑤ 键盘可达（Enter/Space）
// 自清理：专属测试相册（建→验→删）+ 折叠态 localStorage 键用毕即清；对既有相册无副作用。
// 部署依赖：本 spec 验证第290轮新功能——部署到目标环境之前必红，故 run.js SPEC_FILES 注册行为注释态
//（主会话裁决⑤：待主会话部署后启用，避免部署前全量复跑被红点干扰）。
import { nav, apiCall } from "../lib.mjs";

const SFX = Date.now().toString(36);
function unwrap(r) {
  const b = r && r.data;
  if (Array.isArray(b)) return b;
  if (b && Array.isArray(b.items)) return b.items;
  if (b && Array.isArray(b.data)) return b.data;
  if (b && b.data && Array.isArray(b.data.items)) return b.data.items;
  return [];
}
const reId = (id) => String(id).replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/* ===== 助手：专属相册/分类建删（自清理）+ 侧栏行状态读取 + chevron 点击 ===== */
async function createAlbum(page, name) {
  const r = await apiCall(page, "POST", "/api/vision/albums", { name });
  if (r.status >= 300) return null;
  const list = unwrap(await apiCall(page, "GET", "/api/vision/albums"));
  const alb = list.find(a => a && a.name === name);
  return alb ? alb.id : null;
}
async function createCategory(page, albId, name) {
  const r = await apiCall(page, "POST", "/api/vision/albums/" + encodeURIComponent(albId) + "/categories", { name, parentId: null });
  if (r.status >= 300) return null;
  const list = unwrap(await apiCall(page, "GET", "/api/vision/albums/" + encodeURIComponent(albId) + "/categories"));
  const cat = list.find(c => c && c.name === name);
  return cat ? cat.id : null;
}
async function cleanupAlbum(page, albId) {
  try { await apiCall(page, "DELETE", "/api/vision/albums/" + encodeURIComponent(albId)); } catch (e) { /* 清理尽力而为 */ }
  try { await page.evaluate((id) => { localStorage.removeItem("hermitix_photo_collapse_" + id); }, albId); } catch (e) { /* 同上 */ }
}
async function waitForRow(page, name, timeout = 10000) {
  await page.waitForFunction((n) => Array.from(document.querySelectorAll("#albumTreeBody .cat-album")).some(b => b.textContent.includes(n)), { timeout }, name);
}
export const points = [
  {
    name: "photos:相册级折叠-折叠 chevron+持久化跨刷新",
    async fn(ctx) {
      const { page, ok } = ctx;
      const name = "E2E折叠相册" + SFX;
      const albId = await createAlbum(page, name);
      ok("photos:相册级折叠-建专属相册", !!albId, "id=" + albId);
      if (!albId) return;
      try {
        await nav(page, "#photos", "#catSide");
        await page.waitForSelector("#albumTreeBody", { timeout: 10000 });
        await page.evaluate(() => globalThis.HX.photos.loadAlbums());
        await waitForRow(page, name);
        const st = await page.evaluate((n) => {
          const rows = Array.from(document.querySelectorAll("#albumTreeBody .cat-album"));
          const row = rows.find(b => (b.textContent || "").includes(n));
          if (!row) return null;
          const id = row.getAttribute("data-id");
          const holder = document.querySelector('#albumTreeBody [data-subtree="' + id + '"]');
          const chev = row.querySelector("[data-tree-chev]");
          return { id, holderHidden: holder ? holder.classList.contains("hide") : null, key: localStorage.getItem("hermitix_photo_collapse_" + id),
            chev: chev ? { tag: chev.tagName, type: chev.getAttribute("type"), aria: chev.getAttribute("aria-label"), collapsed: chev.classList.contains("collapsed") } : null };
        }, name);
        ok("photos:相册级折叠-chevron 控件在位（原生 button+aria-label 语义自明）", !!(st && st.chev && st.chev.tag === "BUTTON" && st.chev.type === "button" && st.chev.aria), JSON.stringify(st && st.chev));
        ok("photos:相册级折叠-默认展开态", !!(st && st.holderHidden === false && st.chev && st.chev.collapsed === false));
        // 折叠：点 chevron → 子树隐藏 + 持久化键「1」+ chevron collapsed 态
        await page.evaluate((n) => {
          const rows = Array.from(document.querySelectorAll("#albumTreeBody .cat-album"));
          const row = rows.find(b => (b.textContent || "").includes(n));
          const chev = row && row.querySelector("[data-tree-chev]");
          if (chev) chev.click();
        }, name);
        await ctx.sleep(200);
        const c1 = await page.evaluate((n) => {
          const rows = Array.from(document.querySelectorAll("#albumTreeBody .cat-album"));
          const row = rows.find(b => (b.textContent || "").includes(n));
          if (!row) return null;
          const id = row.getAttribute("data-id");
          const holder = document.querySelector('#albumTreeBody [data-subtree="' + id + '"]');
          const chev = row.querySelector("[data-tree-chev]");
          return { holderHidden: holder ? holder.classList.contains("hide") : null, key: localStorage.getItem("hermitix_photo_collapse_" + id), collapsed: chev ? chev.classList.contains("collapsed") : null };
        }, name);
        ok("photos:相册级折叠-点击后子树隐藏", !!(c1 && c1.holderHidden === true), JSON.stringify(c1));
        ok("photos:相册级折叠-持久化键=1", !!(c1 && c1.key === "1"), "key=" + (c1 && c1.key));
        ok("photos:相册级折叠-chevron collapsed 态", !!(c1 && c1.collapsed === true));
        // 刷新页面：持久化生效（仍是折叠态）
        await page.reload({ waitUntil: "networkidle2", timeout: 30000 });
        await nav(page, "#photos");
        await page.waitForFunction((n) => Array.from(document.querySelectorAll("#albumTreeBody .cat-album")).some(b => b.textContent.includes(n)), { timeout: 15000 }, name);
        const c2 = await page.evaluate((n) => {
          const rows = Array.from(document.querySelectorAll("#albumTreeBody .cat-album"));
          const row = rows.find(b => (b.textContent || "").includes(n));
          if (!row) return null;
          const id = row.getAttribute("data-id");
          const holder = document.querySelector('#albumTreeBody [data-subtree="' + id + '"]');
          return { holderHidden: holder ? holder.classList.contains("hide") : null, key: localStorage.getItem("hermitix_photo_collapse_" + id) };
        }, name);
        ok("photos:相册级折叠-刷新后仍折叠（持久化跨刷新）", !!(c2 && c2.holderHidden === true && c2.key === "1"), JSON.stringify(c2));
        // 展开复原：再点 → 可见 + 键「0」
        await page.evaluate((n) => {
          const rows = Array.from(document.querySelectorAll("#albumTreeBody .cat-album"));
          const row = rows.find(b => (b.textContent || "").includes(n));
          const chev = row && row.querySelector("[data-tree-chev]");
          if (chev) chev.click();
        }, name);
        await ctx.sleep(200);
        const c3 = await page.evaluate((n) => {
          const rows = Array.from(document.querySelectorAll("#albumTreeBody .cat-album"));
          const row = rows.find(b => (b.textContent || "").includes(n));
          if (!row) return null;
          const id = row.getAttribute("data-id");
          const holder = document.querySelector('#albumTreeBody [data-subtree="' + id + '"]');
          return { holderHidden: holder ? holder.classList.contains("hide") : null, key: localStorage.getItem("hermitix_photo_collapse_" + id) };
        }, name);
        ok("photos:相册级折叠-再点展开复原", !!(c3 && c3.holderHidden === false && c3.key === "0"), JSON.stringify(c3));
      } finally {
        await cleanupAlbum(page, albId);
      }
    }
  },
  {
    name: "photos:相册级折叠-展开懒加载子树",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const name = "E2E懒载相册" + SFX;
      const albId = await createAlbum(page, name);
      ok("photos:相册级折叠-懒载批建专属相册", !!albId, "id=" + albId);
      if (!albId) return;
      const catName = "E2E懒载分类" + SFX;
      const catId = await createCategory(page, albId, catName);
      ok("photos:相册级折叠-懒载批建专属分类", !!catId, "cat=" + catId);
      try {
        await nav(page, "#photos", "#catSide");
        await page.waitForSelector("#albumTreeBody", { timeout: 10000 });
        await page.evaluate(() => globalThis.HX.photos.loadAlbums());
        await waitForRow(page, name);
        // 默认展开：子树已拉取（分类节点出现=展开态 fetch 证据）
        await page.waitForFunction((args) => {
          const h = document.querySelector('#albumTreeBody [data-subtree="' + args.id + '"]');
          return h && h.textContent.includes(args.cat);
        }, { timeout: 10000 }, { id: albId, cat: catName });
        ok("photos:相册级折叠-默认展开子树已拉取（含分类）", true);
        // 折叠
        await page.evaluate((n) => {
          const rows = Array.from(document.querySelectorAll("#albumTreeBody .cat-album"));
          const row = rows.find(b => (b.textContent || "").includes(n));
          const chev = row && row.querySelector("[data-tree-chev]");
          if (chev) chev.click();
        }, name);
        await ctx.sleep(200);
        // 刷新：折叠态子树必须零拉取（懒加载网络证：reload 后无该相册 categories GET）
        const mark = net.mark();
        await page.reload({ waitUntil: "networkidle2", timeout: 30000 });
        await nav(page, "#photos");
        await page.waitForFunction((n) => Array.from(document.querySelectorAll("#albumTreeBody .cat-album")).some(b => b.textContent.includes(n)), { timeout: 15000 }, name);
        await ctx.sleep(1500); // 全树渲染完毕再计数，防竞态误判
        const lazyHits = net.countSince(new RegExp("/api/vision/albums/" + reId(albId) + "/categories"), mark);
        ok("photos:相册级折叠-刷新后折叠态零拉取（懒加载网络证）", lazyHits === 0, "hits=" + lazyHits);
        const stillHidden = await page.evaluate((n) => {
          const rows = Array.from(document.querySelectorAll("#albumTreeBody .cat-album"));
          const row = rows.find(b => (b.textContent || "").includes(n));
          if (!row) return null;
          const id = row.getAttribute("data-id");
          const holder = document.querySelector('#albumTreeBody [data-subtree="' + id + '"]');
          return { holderHidden: holder ? holder.classList.contains("hide") : null, key: localStorage.getItem("hermitix_photo_collapse_" + id) };
        }, name);
        ok("photos:相册级折叠-刷新后仍折叠", !!(stillHidden && stillHidden.holderHidden === true && stillHidden.key === "1"), JSON.stringify(stillHidden));
        // 展开：子树懒加载（GET 2xx + 分类节点出现 + 容器显形）
        const mark2 = net.mark();
        await page.evaluate((n) => {
          const rows = Array.from(document.querySelectorAll("#albumTreeBody .cat-album"));
          const row = rows.find(b => (b.textContent || "").includes(n));
          const chev = row && row.querySelector("[data-tree-chev]");
          if (chev) chev.click();
        }, name);
        const fetch = await net.wait(new RegExp("/api/vision/albums/" + reId(albId) + "/categories"), 10000, mark2);
        ok("photos:相册级折叠-展开触发子树拉取 2xx（懒加载触发网络证）", !!fetch && fetch.status < 300, fetch ? "HTTP " + fetch.status : "no response");
        await page.waitForFunction((args) => {
          const h = document.querySelector('#albumTreeBody [data-subtree="' + args.id + '"]');
          return h && !h.classList.contains("hide") && h.textContent.includes(args.cat);
        }, { timeout: 10000 }, { id: albId, cat: catName });
        ok("photos:相册级折叠-展开后子树可见含分类", true);
      } finally {
        if (catId) { try { await apiCall(page, "DELETE", "/api/vision/categories/" + encodeURIComponent(catId)); } catch (e) { /* 清理尽力而为 */ } }
        await cleanupAlbum(page, albId);
      }
    }
  },
  {
    name: "photos:组级折叠-只藏相册列表+持久化",
    async fn(ctx) {
      const { page, ok } = ctx;
      await nav(page, "#photos", "#catSide");
      await page.waitForSelector("#albumTreeBody .cat-album", { timeout: 10000 });
      const btn = await page.evaluate(() => {
        const b = document.getElementById("albumGroupCollapse");
        return b ? { tag: b.tagName, type: b.getAttribute("type"), aria: b.getAttribute("aria-label") } : null;
      });
      ok("photos:组级折叠-组头折叠钮在位（原生 button+aria-label）", !!(btn && btn.tag === "BUTTON" && btn.type === "button" && btn.aria), JSON.stringify(btn));
      // 折叠：只藏相册列表（#albumTreeBody），侧栏框架/组头保留（photoSideHidden 语义区分）
      await page.click("#albumGroupCollapse");
      await ctx.sleep(200);
      const g1 = await page.evaluate(() => ({
        treeHidden: document.getElementById("albumTreeBody").classList.contains("hide"),
        sideVisible: !document.getElementById("catSide").classList.contains("hide"),
        headVisible: !document.getElementById("albumGroupTitle").classList.contains("hide"),
        key: localStorage.getItem("hermitix_photo_group"),
        chevCollapsed: document.getElementById("albumGroupCollapse").classList.contains("collapsed")
      }));
      ok("photos:组级折叠-仅相册列表隐藏（侧栏框架/组头保留）", !!(g1.treeHidden && g1.sideVisible && g1.headVisible), JSON.stringify(g1));
      ok("photos:组级折叠-持久化键=1+chevron collapsed 态", !!(g1.key === "1" && g1.chevCollapsed), "key=" + g1.key);
      // 组折叠态下建相册入口仍可用（内联编辑器出现在组头正下方）
      await page.click("#albumGroupAdd");
      await page.waitForSelector(".cat-inline-create", { timeout: 5000 });
      ok("photos:组级折叠-折叠态建相册入口仍可用", true);
      await page.evaluate(() => globalThis.HX.sidebarCreate.closeEditor());
      // 刷新：仍折叠
      await page.reload({ waitUntil: "networkidle2", timeout: 30000 });
      await nav(page, "#photos");
      await page.waitForFunction(() => !!document.getElementById("albumTreeBody"), { timeout: 15000 });
      const g2 = await page.evaluate(() => ({ treeHidden: document.getElementById("albumTreeBody").classList.contains("hide"), key: localStorage.getItem("hermitix_photo_group") }));
      ok("photos:组级折叠-刷新后仍折叠（持久化跨刷新）", !!(g2.treeHidden && g2.key === "1"), JSON.stringify(g2));
      // 展开复原
      await page.click("#albumGroupCollapse");
      await ctx.sleep(200);
      const g3 = await page.evaluate(() => ({ treeHidden: document.getElementById("albumTreeBody").classList.contains("hide"), key: localStorage.getItem("hermitix_photo_group") }));
      ok("photos:组级折叠-再点展开复原", !!(g3.treeHidden === false && g3.key === "0"), JSON.stringify(g3));
    }
  },
  {
    name: "photos:折叠态内联建分类自动展开",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const name = "E2E折叠建类相册" + SFX;
      const albId = await createAlbum(page, name);
      ok("photos:折叠态内联建分类-建专属相册", !!albId, "id=" + albId);
      if (!albId) return;
      const catName = "E2E折叠分类" + SFX;
      let catId = null;
      try {
        await nav(page, "#photos", "#catSide");
        await page.waitForSelector("#albumTreeBody", { timeout: 10000 });
        await page.evaluate(() => globalThis.HX.photos.loadAlbums());
        await waitForRow(page, name);
        // 前置折叠
        await page.evaluate((n) => {
          const rows = Array.from(document.querySelectorAll("#albumTreeBody .cat-album"));
          const row = rows.find(b => (b.textContent || "").includes(n));
          const chev = row && row.querySelector("[data-tree-chev]");
          if (chev) chev.click();
        }, name);
        await ctx.sleep(200);
        const pre = await page.evaluate((n) => {
          const rows = Array.from(document.querySelectorAll("#albumTreeBody .cat-album"));
          const row = rows.find(b => (b.textContent || "").includes(n));
          if (!row) return null;
          const id = row.getAttribute("data-id");
          const holder = document.querySelector('#albumTreeBody [data-subtree="' + id + '"]');
          return { holderHidden: holder ? holder.classList.contains("hide") : null };
        }, name);
        ok("photos:折叠态内联建分类-前置折叠", !!(pre && pre.holderHidden === true), JSON.stringify(pre));
        // 折叠态下相册行 ＋：内联输入仍可用（创建入口不随折叠失效）
        await page.evaluate((id) => {
          const row = document.querySelector('#albumTreeBody .cat-album[data-id="' + id + '"]');
          const plus = row && row.querySelector(".cat-node-add");
          if (plus) plus.click();
        }, albId);
        await page.waitForSelector(".cat-inline-create", { timeout: 5000 });
        ok("photos:折叠态内联建分类-折叠态 ＋ 可用（内联输入出现）", true);
        await page.keyboard.type(catName);
        const m = net.mark();
        await page.keyboard.press("Enter");
        const resp = await net.wait(new RegExp("/api/vision/albums/[\\w-]+/categories$"), 10000, m);
        ok("photos:折叠态内联建分类-POST 2xx", !!resp && resp.status < 300, resp ? "HTTP " + resp.status : "no response");
        // 自动展开（用户预期·申报语义）：子树显形 + 新分类出现
        await page.waitForFunction((args) => {
          const h = document.querySelector('#albumTreeBody [data-subtree="' + args.id + '"]');
          return h && !h.classList.contains("hide") && h.textContent.includes(args.cat);
        }, { timeout: 10000 }, { id: albId, cat: catName });
        ok("photos:折叠态内联建分类-子树自动展开含新分类（DOM 证）", true);
        const post = await page.evaluate((n) => {
          const rows = Array.from(document.querySelectorAll("#albumTreeBody .cat-album"));
          const row = rows.find(b => (b.textContent || "").includes(n));
          if (!row) return null;
          const id = row.getAttribute("data-id");
          return { key: localStorage.getItem("hermitix_photo_collapse_" + id) };
        }, name);
        ok("photos:折叠态内联建分类-折叠键已清（展开态）", !!(post && post.key === "0"), "key=" + (post && post.key));
        // 删回：分类 → 相册
        const cats = unwrap(await apiCall(page, "GET", "/api/vision/albums/" + encodeURIComponent(albId) + "/categories"));
        const cat = cats.find(c => c && c.name === catName);
        ok("photos:折叠态内联建分类-服务端可查到新分类", !!cat, cat ? "id=" + cat.id : "not found");
        if (cat) {
          catId = cat.id;
          const del = await apiCall(page, "DELETE", "/api/vision/categories/" + encodeURIComponent(cat.id));
          ok("photos:折叠态内联建分类-DELETE 2xx（删回）", del.status < 300, "HTTP " + del.status);
          const after = unwrap(await apiCall(page, "GET", "/api/vision/albums/" + encodeURIComponent(albId) + "/categories"));
          ok("photos:折叠态内联建分类-删回后服务端无残留", !after.some(c => c && c.id === cat.id));
        }
      } finally {
        await cleanupAlbum(page, albId);
      }
    }
  },
  {
    name: "photos:相册级折叠-键盘可达",
    async fn(ctx) {
      const { page, ok } = ctx;
      // 第296轮整合健壮化（测试改动申报）：原点取「侧栏首行」——前序点删相册后 DOM 残留/晚到重渲染致
      // holder 缺失（before=null）或按钮替换失焦（Space 被吞·全套件跑红两形态实证）；独立调试证产品键盘语义正确
      //（焦点保持+Enter/Space 双 toggle·.tmp/dbg-space.mjs）。改与点①-④同款「专属相册」模式根治顺序污染。
      const name = "E2E键盘相册" + SFX;
      const albId = await createAlbum(page, name);
      ok("photos:相册级折叠-键盘点建专属相册", !!albId, "id=" + albId);
      if (!albId) return;
      try {
        await nav(page, "#photos", "#catSide");
        await page.waitForSelector("#albumTreeBody", { timeout: 10000 });
        await page.evaluate(() => globalThis.HX.photos.loadAlbums());
        await waitForRow(page, name);
        const locate = (n) => Array.from(document.querySelectorAll("#albumTreeBody .cat-album")).find(b => (b.textContent || "").includes(n));
        const info = await page.evaluate((n) => {
          const rows = Array.from(document.querySelectorAll("#albumTreeBody .cat-album"));
          const row = rows.find(b => (b.textContent || "").includes(n));
          if (!row) return null;
          const id = row.getAttribute("data-id");
          const holder = document.querySelector('#albumTreeBody [data-subtree="' + id + '"]');
          const chev = row.querySelector("[data-tree-chev]");
          if (chev) chev.focus();
          return { id, hasHolder: !!holder, focused: document.activeElement === chev };
        }, name);
        ok("photos:相册级折叠-chevron 可聚焦（键盘可达前提）", !!(info && info.focused && info.hasHolder), JSON.stringify(info));
        if (!info || !info.focused || !info.hasHolder) return;
        const read = () => page.evaluate((id) => {
          const row = document.querySelector('#albumTreeBody .cat-album[data-id="' + id + '"]');
          const holder = row && document.querySelector('#albumTreeBody [data-subtree="' + id + '"]');
          return { holderHidden: holder ? holder.classList.contains("hide") : null, key: localStorage.getItem("hermitix_photo_collapse_" + id) };
        }, info.id);
        const focusChev = () => page.evaluate((n) => {
          const rows = Array.from(document.querySelectorAll("#albumTreeBody .cat-album"));
          const row = rows.find(b => (b.textContent || "").includes(n));
          const chev = row && row.querySelector("[data-tree-chev]");
          if (chev) chev.focus();
          return !!(chev && document.activeElement === chev);
        }, name);
        const before = await read();
        if (!(await focusChev(name))) { ok("photos:相册级折叠-Enter 前重聚焦", false, "refocus failed"); return; }
        await page.keyboard.press("Enter");
        await ctx.sleep(200);
        const after = await read();
        ok("photos:相册级折叠-Enter 切换折叠态（原生 button 语义）", before.holderHidden !== null && after.holderHidden !== null && after.holderHidden !== before.holderHidden, "before=" + before.holderHidden + " after=" + after.holderHidden);
        if (!(await focusChev(name))) { ok("photos:相册级折叠-Space 复原", false, "refocus failed (async re-render stole the button)"); return; }
        await page.keyboard.press(" ");
        await ctx.sleep(200);
        const after2 = await read();
        ok("photos:相册级折叠-Space 复原", after2.holderHidden === before.holderHidden, "after2=" + after2.holderHidden);
      } finally {
        await cleanupAlbum(page, albId);
      }
    }
  }
];
