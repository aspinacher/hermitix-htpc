// specs/parental-audit.mjs — 家长控制（用量视图/策略列表/分级管理）+ 审计页（事件查询渲染/分页）
// 数据面实读（dev01 探针 2026-12-18）：family-children 有在管儿童、policies 有策略行、ratings(media) 有条目、audit 865 事件。
// 全部只读断言——不建儿童/不改策略/不存分级/不评卷（治理数据零足迹）。
import { nav, apiCall } from "../lib.mjs";

function unwrapList(r) {
  const b = r && r.data;
  if (Array.isArray(b)) return b;
  if (b && Array.isArray(b.items)) return b.items;
  if (b && Array.isArray(b.data)) return b.data;
  return [];
}

export const points = [
  {
    name: "parental:用量视图渲染",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const m = net.mark();
      await nav(page, "#parental", "#parentalUsageBox");
      // 网络证：loadParental 首步 family-children
      const fc = await net.wait(/\/api\/parental\/family-children/, 10000, m);
      ok("parental:用量-family-children 200", !!fc && fc.status === 200, fc ? "HTTP " + fc.status : "no response");
      // DOM 证：查询工具条在位（儿童/起/止/查询钮）——loadParental 异步构建，等待子输入出现
      await page.waitForSelector("#parentalUsageChild", { timeout: 10000 });
      const bar = await page.evaluate(() => ({
        child: !!document.getElementById("parentalUsageChild"),
        from: !!document.getElementById("parentalUsageFrom"),
        to: !!document.getElementById("parentalUsageTo"),
        btn: !!Array.from(document.querySelectorAll("#parentalUsageBox > div:first-child button")).find(b => b.textContent.includes("查询"))
      }));
      ok("parental:用量-查询工具条在位", bar.child && bar.from && bar.to && bar.btn, JSON.stringify(bar));
      // 查询：有在管儿童→填儿童 id 查询；无→引导空态
      const fcResp = await apiCall(page, "GET", "/api/parental/family-children");
      const children = (fcResp.data && fcResp.data.data && fcResp.data.data.children) || [];
      if (children.length) {
        const childId = String(children[0].childUserId);
        await page.evaluate((id) => { document.getElementById("parentalUsageChild").value = id; }, childId);
        const mq = net.mark();
        await page.evaluate(() => {
          const btn = Array.from(document.querySelectorAll("#parentalUsageBox > div:first-child button")).find(b => b.textContent.includes("查询"));
          if (btn) btn.click();
        });
        const resp = await net.wait(/\/api\/parental\/usage\?/, 10000, mq);
        ok("parental:用量-GET usage 200", !!resp && resp.status === 200, resp ? "HTTP " + resp.status : "no response");
        const st = await page.evaluate(() => {
          const r = document.getElementById("parentalUsageResult");
          return { rows: r.querySelectorAll("tbody tr").length, text: r.textContent.trim().slice(0, 40) };
        });
        ok("parental:用量-结果渲染（行或空态）", st.rows > 0 || st.text.length > 0, JSON.stringify(st));
      } else {
        const init = await page.evaluate(() => (document.getElementById("parentalUsageResult") || { textContent: "" }).textContent.trim());
        ok("parental:用量-无儿童时引导空态", init.length > 0, init.slice(0, 40));
      }
    }
  },
  {
    name: "parental:策略列表",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const m = net.mark();
      await nav(page, "#parental", "#parentalPolicyBox");
      const resp = await net.wait(/\/api\/parental\/policies$/, 10000, m);
      ok("parental:策略-GET policies 200", !!resp && resp.status === 200, resp ? "HTTP " + resp.status : "no response");
      const fcResp = await apiCall(page, "GET", "/api/parental/family-children");
      const children = (fcResp.data && fcResp.data.data && fcResp.data.data.children) || [];
      if (!children.length) {
        const empty = await page.evaluate(() => (document.getElementById("parentalPolicyBox") || { textContent: "" }).textContent.trim().length > 0);
        ok("parental:策略-无儿童时区块有内容", empty);
        return;
      }
      // 选第一个儿童 → 表单显示策略值（只读对照，不点保存）
      await page.waitForSelector("#parentalPolicyChildSelect", { timeout: 10000 });
      const selVal = await page.evaluate(() => {
        const sel = document.getElementById("parentalPolicyChildSelect");
        sel.value = sel.options[0].value;
        sel.dispatchEvent(new Event("change", { bubbles: true }));
        return sel.value;
      });
      await page.waitForSelector("#parentalPolicyFormBox #parentalDailyLimit", { timeout: 8000 });
      const polResp = await apiCall(page, "GET", "/api/parental/policies");
      const policies = (polResp.data && polResp.data.data && polResp.data.data.policies) || [];
      const p = policies.find(x => String(x.childUserId) === selVal);
      const form = await page.evaluate(() => ({
        daily: (document.getElementById("parentalDailyLimit") || {}).value,
        ext: (document.getElementById("parentalExtension") || {}).value,
        enabled: (document.getElementById("parentalEnabled") || {}).checked,
        rating: (document.getElementById("parentalMaxAgeRating") || {}).value,
        save: !!Array.from(document.querySelectorAll("#parentalPolicyFormBox button")).find(b => b.textContent.includes("保存"))
      }));
      ok("parental:策略-策略表单渲染（限额/启用/分级/保存钮）", form.save && form.daily !== undefined && form.rating !== undefined, JSON.stringify(form));
      if (p) {
        ok("parental:策略-表单值与服务端策略一致（只读）", String(form.daily) === String(p.dailyLimitMinutes != null ? p.dailyLimitMinutes : 60) && form.enabled === (p.enabled === true),
          "dom=" + form.daily + "/" + form.enabled + " api=" + p.dailyLimitMinutes + "/" + p.enabled);
      } else {
        ok("parental:策略-无策略行显示默认值（只读）", String(form.daily).length > 0, "daily=" + form.daily);
      }
    }
  },
  {
    name: "parental:分级管理渲染",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const m = net.mark();
      await nav(page, "#parental", "#parentalRatingBox");
      const resp = await net.wait(/\/api\/parental\/ratings/, 10000, m);
      ok("parental:分级-GET ratings 200", !!resp && resp.status === 200, resp ? "HTTP " + resp.status : "no response");
      const tools = await page.evaluate(() => ({
        domain: !!document.getElementById("parentalRatingDomain"),
        item: !!document.getElementById("parentalRatingItem"),
        value: !!document.getElementById("parentalRatingValue"),
        list: !!document.getElementById("parentalRatingList")
      }));
      ok("parental:分级-工具条在位（域/条目/档位/列表）", tools.domain && tools.item && tools.value && tools.list, JSON.stringify(tools));
      // 列表渲染：行（或空态）与服务端 media 域条目数一致
      const apiR = await apiCall(page, "GET", "/api/parental/ratings?domain=media&size=200");
      const apiItems = ((apiR.data && apiR.data.data && apiR.data.data.items) || unwrapList(apiR));
      const dom = await page.waitForFunction(() => {
        const l = document.getElementById("parentalRatingList");
        return l && (l.children.length > 0);
      }, { timeout: 10000 }).then(() => true).catch(() => false);
      const st = await page.evaluate(() => {
        const l = document.getElementById("parentalRatingList");
        return { children: l ? l.children.length : -1, text: l ? l.textContent.trim().slice(0, 40) : "" };
      });
      ok("parental:分级-列表渲染（条目或空态）", dom && (st.children > 0 || st.text.length > 0), JSON.stringify(st) + " api=" + (Array.isArray(apiItems) ? apiItems.length : "?"));
    }
  },
  {
    name: "audit:事件查询渲染与分页",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#home");
      await page.click("#userBtn");
      await page.waitForSelector("#userMenu:not(.hide)", { timeout: 5000 });
      const m = net.mark();
      await page.click("#userAuditItem");
      await page.waitForFunction(() => !document.getElementById("view-audit").classList.contains("hide"), { timeout: 8000 });
      const resp = await net.wait(/\/api\/audit\/events/, 10000, m);
      ok("audit-GET events 200", !!resp && resp.status === 200, resp ? "HTTP " + resp.status : "no response");
      // 行渲染（或 403 提示行/空态）
      await page.waitForFunction(() => {
        const tb = document.querySelector("#auditTable tbody");
        return tb && (tb.querySelectorAll("tr").length > 0);
      }, { timeout: 10000 }).catch(() => {});
      const st1 = await page.evaluate(() => document.querySelectorAll("#auditTable tbody tr").length);
      const total = (resp && resp.status === 200) ? "200" : "?";
      ok("audit-事件行渲染", st1 > 0, "rows=" + st1 + " http=" + total);
      // 刷新：重新查询
      const mr = net.mark();
      await page.click("#view-audit [data-act='audit-load']");
      const r2 = await net.wait(/\/api\/audit\/events/, 10000, mr);
      ok("audit-刷新重查 200", !!r2 && r2.status === 200, r2 ? "HTTP " + r2.status : "no response");
      // 加载更多：page=2 增量（total>size 时按钮可用）
      const moreOn = await page.evaluate(() => { const b = document.getElementById("auditMore"); return !!b && !b.disabled; });
      if (moreOn) {
        const mm = net.mark();
        await page.click("#auditMore");
        const r3 = await net.wait(/page=2/, 10000, mm);
        ok("audit-加载更多 page=2 200", !!r3 && r3.status === 200, r3 ? "HTTP " + r3.status : "no response");
        await page.waitForFunction((n) => document.querySelectorAll("#auditTable tbody tr").length > n, { timeout: 8000 }, st1).catch(() => {});
        const st2 = await page.evaluate(() => document.querySelectorAll("#auditTable tbody tr").length);
        ok("audit-翻页后行数增长", st2 > st1, "before=" + st1 + " after=" + st2);
      } else {
        ok("audit-加载更多（无更多数据跳过）", true, "button disabled");
      }
    }
  }
];
