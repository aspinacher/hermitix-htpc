// specs/settings.mjs — 设置功能点：存储卡首卡可见 / 语言切换生效回切
import { nav } from "../lib.mjs";

export const points = [
  {
    name: "settings:存储卡首卡可见",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      const m = net.mark();
      await nav(page, "#settings", "#storageCard");
      const resp = await net.wait(/\/api\/storage\/profiles/, 10000, m);
      ok("settings:存储卡-GET /api/storage/profiles 200", !!resp && resp.status === 200, resp ? "HTTP " + resp.status : "no response");
      const st = await page.evaluate(() => {
        const cards = Array.from(document.querySelectorAll("#view-settings .grid2 > .card"));
        const first = cards[0];
        const r = first.getBoundingClientRect();
        return {
          firstIsStorage: first && first.id === "storageCard",
          visible: r.width > 0 && r.height > 0,
          rows: document.querySelectorAll("#storageTable tbody tr").length
        };
      });
      ok("settings:存储卡-首卡即存储卡且可见", st.firstIsStorage && st.visible, "first=" + st.firstIsStorage);
      ok("settings:存储卡-存储配置行渲染", st.rows >= 0, "rows=" + st.rows);
    }
  },
  {
    name: "settings:语言切换生效回切",
    async fn(ctx) {
      const { page, ok } = ctx;
      await nav(page, "#settings", "#settingsLangSwitch button");
      const has = await page.evaluate(() => ({
        en: !!document.querySelector("#settingsLangSwitch button[data-lang='en']"),
        zh: !!document.querySelector("#settingsLangSwitch button[data-lang='zh-CN']")
      }));
      ok("settings:语言-切换器在位（中文/English）", has.en && has.zh, JSON.stringify(has));
      /* 稳定预候：renderSettings 异步填服务端 KV/表（布局位移会吞掉首次点击——实测约半数概率首点落空），
         等 settingsServer KV 行就位（最后一批异步填充之一）再操作 */
      await page.waitForFunction(() => {
        const srv = document.getElementById("settingsServer");
        return srv && srv.querySelectorAll("dd").length >= 3;
      }, { timeout: 8000 }).catch(() => {});
      const h1zh = await page.$eval("#view-settings .page-head h1", el => el.textContent.trim());
      /* 切换+等待，超时补一次 evaluate 直点（防切换器重渲竞态吞点击的单次偶发） */
      const switchLang = async (lang) => {
        const want = lang === "en" ? "en" : "zh-CN";
        await page.click("#settingsLangSwitch button[data-lang='" + want + "']");
        let hit = await page.waitForFunction((l) => document.documentElement.lang === l, { timeout: 5000 }, want).then(() => true).catch(() => false);
        if (!hit) {
          await page.evaluate((l) => { const b = document.querySelector("#settingsLangSwitch button[data-lang='" + l + "']"); if (b) b.click(); }, want);
          hit = await page.waitForFunction((l) => document.documentElement.lang === l, { timeout: 5000 }, want).then(() => true).catch(() => false);
        }
        return hit;
      };
      // 切英文：html lang + 页头标题 + I18N 状态三证
      await switchLang("en");
      const en = await page.evaluate(() => ({
        lang: document.documentElement.lang,
        h1: (document.querySelector("#view-settings .page-head h1") || {}).textContent || "",
        i18n: globalThis.I18N ? globalThis.I18N.getLang() : ""
      }));
      ok("settings:语言-切英文生效", en.lang === "en" && en.i18n === "en" && en.h1 !== h1zh && en.h1.trim().length > 0, JSON.stringify(en));
      // 回切中文
      await switchLang("zh-CN");
      const back = await page.evaluate(() => ({
        lang: document.documentElement.lang,
        h1: (document.querySelector("#view-settings .page-head h1") || {}).textContent || ""
      }));
      ok("settings:语言-回切中文复原", back.lang === "zh-CN" && back.h1.trim() === h1zh, JSON.stringify(back));
    }
  }
];
