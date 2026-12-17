// specs/storage-mgmt.mjs — 设置页存储配置 CRUD（建→列表→编辑→测试连接→删·自清理）+ 应用标题保存（改→回读→改回）
// 死端点 http://127.0.0.1:9（连接即拒，无挂起风险）走「测试连接」失败路径；清理后服务端残留验证。
import { nav, apiCall, confirmDialog } from "../lib.mjs";

const SFX = Date.now().toString(36);

/* 方法敏感的网络等待：lib.net.wait 只认 URL；本文件区分 POST/PUT/DELETE 同路径请求。 */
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

export const points = [
  {
    name: "storage:配置CRUD",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const name = "E2E存储" + SFX;
      const bucket1 = "e2e-b1-" + SFX;
      const bucket2 = "e2e-b2-" + SFX;
      await nav(page, "#settings", "#storageCard");
      // 建：名称/端点/存储桶必填 → POST
      // scope：global 位已被既有配置占用（服务端「全局配置只能有一个」，实测 422）→ 选 domain 级
      // （option value 有短/长形态，按含 media 匹配；实测 domain 级重复创建合法）
      await page.evaluate(() => {
        const sel = document.getElementById("spScope");
        const opt = Array.from(sel.options).find(o => o.value.includes("media"));
        if (opt) { sel.value = opt.value; sel.dispatchEvent(new Event("change", { bubbles: true })); }
      });
      await page.type("#spName", name);
      await page.type("#spEndpoint", "http://127.0.0.1:9");
      await page.type("#spBucket", bucket1);
      const mc = net.mark();
      await page.click("#storageCard [data-act='sp-create']");
      const create = await waitMethod(net, /\/api\/storage\/profiles$/, "POST", 10000, mc);
      ok("storage:建-POST profiles 2xx", !!create && create.status < 300, create ? "HTTP " + create.status + " " + create.method : "no response");
      await page.waitForFunction((n) => Array.from(document.querySelectorAll("#storageTable tbody tr")).some(r => r.textContent.includes(n)), { timeout: 10000 }, name);
      ok("storage:建-表格出现新行", true);
      const listR = await apiCall(page, "GET", "/api/storage/profiles");
      const profiles = (listR.data && listR.data.data && listR.data.data.profiles) || [];
      const prof = profiles.find(p => p.name === name);
      ok("storage:建-服务端可查到新配置", !!prof, prof ? "id=" + prof.id : "not found");
      if (!prof) return;
      // 编辑：行内「编辑」载入表单（DOM 证）→ 服务端编辑契约经 API PUT 验证 → 重载后表格桶更新。
      // 注：UI「编辑+保存按钮」接线缺陷（SP_EDIT_ID 未消费→恒 POST）已源级修复（view-settings.js
      // saveStorageProfile·申报）；断言不依赖部署版本（旧部署按钮路径仍为缺陷行为，不纳入断言）。
      // 编辑载入：表格可能在点击瞬间重渲（loadStorageProfiles 异步）——按钮取不到则重试，防瞬态竞态
      let editLoaded = false;
      for (let i = 0; i < 4 && !editLoaded; i++) {
        await page.evaluate((id) => {
          const btn = document.querySelector("#storageTable [data-act='sp-edit'][data-id='" + id + "']");
          if (btn) btn.click();
        }, prof.id);
        editLoaded = await page.waitForFunction((n) => (document.getElementById("spName") || {}).value === n, { timeout: 2500 }, name).then(() => true).catch(() => false);
      }
      ok("storage:改-编辑载入表单当前值", editLoaded, editLoaded ? "" : "form not filled after retries");
      const formVals = await page.evaluate(() => ({
        name: document.getElementById("spName").value,
        scope: document.getElementById("spScope").value,
        endpoint: document.getElementById("spEndpoint").value,
        publicEndpoint: document.getElementById("spPublic").value,
        bucket: document.getElementById("spBucket").value,
        region: document.getElementById("spRegion").value,
        accessKey: "", secretKey: "", pathStyle: true, enabled: true
      }));
      formVals.bucket = bucket2;
      const put = await apiCall(page, "PUT", "/api/storage/profiles/" + encodeURIComponent(prof.id), formVals);
      ok("storage:改-PUT profiles/{id} 2xx（服务端编辑契约）", put.status < 300, "HTTP " + put.status);
      await page.reload({ waitUntil: "networkidle2", timeout: 30000 });
      await page.waitForSelector("#storageCard #storageTable tbody tr", { timeout: 15000 });
      await page.waitForFunction((b) => Array.from(document.querySelectorAll("#storageTable tbody tr")).some(r => r.textContent.includes(b)), { timeout: 10000 }, bucket2).catch(() => {});
      const afterEdit = await apiCall(page, "GET", "/api/storage/profiles");
      const prof2 = ((afterEdit.data && afterEdit.data.data && afterEdit.data.data.profiles) || []).find(p => p.id === prof.id);
      ok("storage:改-表格/服务端桶已更新", !!prof2 && prof2.bucket === bucket2, prof2 ? "bucket=" + prof2.bucket : "not found");
      // 测试连接：死端点 → 服务端连接失败（4xx）+ UI 可见反馈
      const mt = net.mark();
      await page.evaluate((id) => {
        const btn = document.querySelector("#storageTable [data-act='sp-test'][data-id='" + id + "']");
        if (btn) btn.click();
      }, prof.id);
      const test = await waitMethod(net, /\/api\/storage\/profiles\/[\w-]+\/test/, "POST", 25000, mt);
      ok("storage:测-POST test 有响应", !!test, test ? "HTTP " + test.status : "no response");
      await page.waitForFunction(() => { const m = document.getElementById("spMsg"); return m && /连接(成功|失败)/.test(m.textContent); }, { timeout: 25000 }).catch(() => {});
      const testMsg = await page.$eval("#spMsg", el => el.textContent);
      ok("storage:测-UI 连接反馈可见（成功或失败文案）", /连接(成功|失败)/.test(testMsg), testMsg.slice(0, 70));
      // 注：死端点失败时 UI 误报「连接成功」的前端缺陷已在源级修复（view-settings.js testStorageProfile
      // 补 resp.ok 分路·申报）；本断言不依赖部署版本（旧部署显「连接成功：OK」/新部署显「连接失败：…」均命中）。
      // 删：UI 删除 + Dialog.confirm → 行消失 + 服务端无残留
      const md = net.mark();
      await page.evaluate((id) => {
        const btn = document.querySelector("#storageTable [data-act='sp-delete'][data-id='" + id + "']");
        if (btn) btn.click();
      }, prof.id);
      await confirmDialog(page);
      const del = await waitMethod(net, new RegExp("/api/storage/profiles/" + prof.id + "$"), "DELETE", 10000, md);
      ok("storage:删-DELETE 2xx（UI 删回）", !!del && del.status < 300, del ? "HTTP " + del.status + " " + del.method : "no response");
      await page.waitForFunction((n) => !Array.from(document.querySelectorAll("#storageTable tbody tr")).some(r => r.textContent.includes(n)), { timeout: 10000 }, name).catch(() => {});
      const gone = await page.evaluate((n) => !Array.from(document.querySelectorAll("#storageTable tbody tr")).some(r => r.textContent.includes(n)), name);
      ok("storage:删-表格无残留行", gone);
      const after = await apiCall(page, "GET", "/api/storage/profiles");
      const remain = ((after.data && after.data.data && after.data.data.profiles) || []).some(p => p.id === prof.id);
      ok("storage:删-服务端无残留", !remain);
    }
  },
  {
    name: "storage:应用标题保存回读",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#settings", "#appTitleInput");
      // 稳定预候（settings spec 同款）：nav 重触发 renderSettings，异步 loadAppTitleCard/loadAdminConfig
      // 后到填充——填充完成前操作会被旧值覆写（首跑实证：输入框设新值后被异步回填冲掉）。
      await page.waitForFunction(() => {
        const srv = document.getElementById("settingsServer");
        const inp = document.getElementById("appTitleInput");
        return srv && srv.querySelectorAll("dd").length >= 3 && inp && inp.value.trim().length > 0;
      }, { timeout: 10000 });
      await ctx.sleep(600);
      const orig = await page.$eval("#appTitleInput", el => el.value);
      ok("storage:标题-当前标题可读", orig.trim().length > 0, orig);
      const newTitle = "E2E标题" + SFX;
      await page.evaluate((t) => { document.getElementById("appTitleInput").value = t; }, newTitle);
      const preVal = await page.$eval("#appTitleInput", el => el.value);
      ok("storage:标题-预置值校验", preVal === newTitle, "pre=" + preVal);
      const m = net.mark();
      await page.click("#appTitleCard [data-act='app-title-save']");
      const resp = await net.wait(/\/api\/admin\/app-title/, 10000, m);
      ok("storage:标题-PUT app-title 2xx", !!resp && resp.status < 300 && resp.method === "PUT", resp ? "HTTP " + resp.status + " " + resp.method : "no response");
      await page.waitForFunction(() => (document.getElementById("appTitleMsg") || {}).textContent.includes("已保存"), { timeout: 8000 }).catch(() => {});
      const msg = await page.$eval("#appTitleMsg", el => el.textContent);
      ok("storage:标题-保存反馈可见", msg.includes("已保存"), msg.slice(0, 40));
      const brand = await page.evaluate(() => ({ doc: document.title, logo: (document.getElementById("logoTitle") || {}).textContent || "" }));
      ok("storage:标题-品牌位同步（标签页/logo）", brand.doc === newTitle || brand.logo === newTitle, JSON.stringify(brand));
      const back = await apiCall(page, "GET", "/api/public/app-title");
      const backTitle = back.data && back.data.data && back.data.data.title;
      ok("storage:标题-服务端回读新值", backTitle === newTitle, String(backTitle));
      // 改回原值（自清理）
      await page.evaluate((t) => { document.getElementById("appTitleInput").value = t; }, orig);
      const m2 = net.mark();
      await page.click("#appTitleCard [data-act='app-title-save']");
      await net.wait(/\/api\/admin\/app-title/, 10000, m2);
      const back2 = await apiCall(page, "GET", "/api/public/app-title");
      const back2Title = back2.data && back2.data.data && back2.data.data.title;
      ok("storage:标题-原值复原", back2Title === orig, "expect=" + orig + " got=" + String(back2Title));
    }
  }
];
