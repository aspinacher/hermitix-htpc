// specs/files.mjs — 文件管理域（A 版：浏览+下载）功能点：域注册/视图渲染/目录导航/下载/穿越拒绝可见。
// 契约（storage-plugin FsEndpoints 实读）：GET /api/fs/list?path= → data.{path,root,rootMissing,truncated,entries}；
// GET /api/fs/download?path= → 文件流（Content-Disposition attachment）；admin-only（非 admin 401/403）。
// 注：本 spec 需部署含 /api/fs/** 的后端+第 7 域前端后复跑（dev01 旧前端期不适用——lead 部署后执行）。
import { nav, apiCall } from "../lib.mjs";

export const points = [
  {
    name: "files:首页磁贴-注册表含 files 域",
    async fn(ctx) {
      const { page, ok } = ctx;
      await nav(page, "#home");
      await page.waitForSelector("#domainTiles .tile", { timeout: 10000 });
      await page.waitForFunction(() => {
        const tiles = document.querySelectorAll("#domainTiles .tile").length;
        const dom = (globalThis.HX && globalThis.HX.shell && globalThis.HX.shell.DOMAINS || []).length;
        return dom > 0 && tiles === dom;
      }, { timeout: 10000 });
      const t = await page.evaluate(() => {
        const doms = (globalThis.HX && globalThis.HX.shell && globalThis.HX.shell.DOMAINS || []);
        return {
          count: document.querySelectorAll("#domainTiles .tile").length,
          domains: doms.map(d => d.id),
          hasFiles: !!doms.find(d => d.id === "files")
        };
      });
      ok("files:磁贴-注册表含 files（域数=磁贴数）", t.hasFiles && t.count === t.domains.length,
        "tiles=" + t.count + " domains=" + t.domains.join(","));
    }
  },
  {
    name: "files:域视图-列表请求与三态可见",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const m = net.mark();
      await nav(page, "#files");
      const resp = await net.wait(/\/api\/fs\/list/, 10000, m);
      ok("files:视图-GET /api/fs/list 200", !!resp && resp.status === 200, resp ? "HTTP " + resp.status : "no response");
      // DOM 证：行渲染 / 空态可见 / 错误文案可见——三态之一（R2：任何结果都不得空白静默）
      const state = await page.waitForFunction(() => {
        const table = document.getElementById("filesTable");
        const rows = table ? table.querySelectorAll("tbody tr").length : 0;
        const empty = document.getElementById("filesEmpty");
        const emptyVisible = !!empty && !empty.classList.contains("hide");
        const msg = String((document.getElementById("filesMsg") || {}).textContent || "");
        return rows > 0 || emptyVisible || msg.length > 0;
      }, { timeout: 10000 }).then(() => true).catch(() => false);
      ok("files:视图-列表三态可见（行/空态/错误）", state);
      const chrome = await page.evaluate(() => ({
        crumbs: !!document.getElementById("filesCrumbs"),
        up: !!document.getElementById("filesUpBtn"),
        cols: document.querySelectorAll("#filesTable thead th").length
      }));
      ok("files:视图-面包屑+上级按钮+列头（名称/大小/时间/操作）", chrome.crumbs && chrome.up && chrome.cols === 4,
        "cols=" + chrome.cols);
    }
  },
  {
    name: "files:目录导航-进入与上级返回",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const dirName = await page.evaluate(() => {
        const rows = Array.from(document.querySelectorAll("#filesTable tbody tr.files-dir"));
        return rows.length ? rows[0].getAttribute("data-files-name") : null;
      });
      if (!dirName) {
        ok("files:导航-无目录时跳过（根为空或根缺失态已在视图点覆盖）", true, "no dir rows");
        return;
      }
      const m = net.mark();
      await page.evaluate((n) => {
        const rows = Array.from(document.querySelectorAll("#filesTable tbody tr.files-dir"));
        const row = rows.find(r => r.getAttribute("data-files-name") === n);
        if (row) row.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
      }, dirName);
      const resp = await net.wait(/\/api\/fs\/list\?path=/, 10000, m);
      ok("files:导航-双击目录进入（path 参数请求 200）", !!resp && resp.status === 200, resp ? "HTTP " + resp.status : "no response");
      const navState = await page.waitForFunction(() => {
        const crumbs = document.getElementById("filesCrumbs");
        const btns = crumbs ? crumbs.querySelectorAll("button").length : 0;
        const up = document.getElementById("filesUpBtn");
        return btns >= 2 && !!up && !up.disabled;
      }, { timeout: 10000 }).then(() => true).catch(() => false);
      ok("files:导航-面包屑分段+上级按钮可用", navState);
      const m2 = net.mark();
      await page.click("#filesUpBtn");
      const resp2 = await net.wait(/\/api\/fs\/list/, 10000, m2);
      ok("files:导航-上级按钮返回（200）", !!resp2 && resp2.status === 200, resp2 ? "HTTP " + resp2.status : "no response");
      const atRoot = await page.waitForFunction(() => {
        const up = document.getElementById("filesUpBtn");
        return !!up && up.disabled;
      }, { timeout: 10000 }).then(() => true).catch(() => false);
      ok("files:导航-返回根后上级按钮禁用", atRoot);
    }
  },
  {
    name: "files:文件下载-200与attachment头",
    async fn(ctx) {
      const { page, ok } = ctx;
      // 服务端证据：当前目录找文件；无则进首个目录再找；仍无 → 空态可见即通过（数据依赖披露）
      const found = await page.evaluate(async () => {
        const tk = localStorage.getItem("hermitix_token") || localStorage.getItem("hermitix.token") || "";
        const headers = { "Authorization": "Bearer " + tk };
        const j = async (p) => { const r = await fetch(p, { headers }); return r.ok ? (await r.json()).data : null; };
        const firstFile = (d) => d && Array.isArray(d.entries) ? (d.entries.find(x => x && x.type === "file" && x.name) || null) : null;
        let root = await j("/api/fs/list");
        let hit = firstFile(root);
        let rel = hit ? hit.name : null;
        if (!hit && root && Array.isArray(root.entries)) {
          const dir = root.entries.find(x => x && x.type === "dir" && x.name);
          if (dir) {
            const sub = await j("/api/fs/list?path=" + encodeURIComponent(dir.name));
            hit = firstFile(sub);
            rel = hit ? dir.name + "/" + hit.name : null;
          }
        }
        if (!rel) return { rel: null, rootMissing: !!(root && root.rootMissing), rootEmpty: !!(root && !root.rootMissing && Array.isArray(root.entries) && root.entries.length === 0) };
        const dl = await fetch("/api/fs/download?path=" + encodeURIComponent(rel), { headers });
        let cd = dl.headers.get("content-disposition") || "";
        let len = dl.headers.get("content-length");
        return { rel, status: dl.status, cd, len };
      });
      if (!found.rel) {
        // 数据依赖披露：服务端无文件可下时，以「根缺失标记可见」或「根存在且为空」为判据（两者皆前端可见空态）
        ok("files:下载-无文件数据时根状态可判（rootMissing 或空根）", !!found.rootMissing || found.rootEmpty === true,
          found.rootMissing ? "rootMissing" : found.rootEmpty ? "root empty" : "UNDETERMINED");
        return;
      }
      ok("files:下载-GET /api/fs/download 200", found.status === 200, "HTTP " + found.status + " file=" + found.rel);
      ok("files:下载-Content-Disposition attachment", /attachment/i.test(found.cd), found.cd.slice(0, 80));
      ok("files:下载-字节数非零", found.len === null || parseInt(found.len, 10) > 0, "len=" + found.len);
    }
  },
  {
    name: "files:穿越拒绝-可见403（R2 禁静默）",
    async fn(ctx) {
      const { page, ok } = ctx;
      // 红线样例（后端 FsBrowseService 三层防护实证；query 原样传输不被浏览器规范化）：
      const cases = [
        ["上跳 ../", "/api/fs/list?path=../../etc/passwd"],
        ["编码 %2e%2e%2f", "/api/fs/list?path=%2e%2e%2f%2e%2e%2fetc%2fpasswd"],
        ["绝对路径", "/api/fs/list?path=/etc/passwd"],
        ["下载端点同拒", "/api/fs/download?path=../../etc/passwd"]
      ];
      for (const [label, url] of cases) {
        const r = await apiCall(page, "GET", url);
        const msg = (r.data && (r.data.message || (r.data.data && r.data.data.message))) || "";
        ok("files:穿越-" + label + " → 403 且错误可见", r.status === 403 && String(msg).length > 0,
          "HTTP " + r.status + " msg=" + String(msg).slice(0, 60));
      }
    }
  }
];
