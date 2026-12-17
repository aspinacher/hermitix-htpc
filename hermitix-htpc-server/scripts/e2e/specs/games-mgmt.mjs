// specs/games-mgmt.mjs — 联机房间列表/模拟器配置页/设备页渲染（只读断言，不创建房间/不登记设备）
import { nav } from "../lib.mjs";

export const points = [
  {
    name: "games:管理页渲染（模拟器/设备/房间）",
    async fn(ctx) {
      const { page, ok, net } = ctx;
      await nav(page, "#games", "#gamesSubnav");
      const m = net.mark();
      await page.click("#gamesSubnav button[data-view='manage']");
      await page.waitForSelector("#gamesManage:not(.hide)", { timeout: 5000 });
      // loadGameManageAll 四源：模板/模拟器配置/设备/房间
      const tpl = await net.wait(/\/api\/emulators\/templates/, 10000, m);
      ok("games:模板-GET templates 200", !!tpl && tpl.status === 200, tpl ? "HTTP " + tpl.status : "no response");
      const prof = await net.wait(/\/api\/emulator-profiles/, 10000, m);
      ok("games:模拟器-GET profiles 200", !!prof && prof.status === 200, prof ? "HTTP " + prof.status : "no response");
      const dev = await net.wait(/\/api\/devices/, 10000, m);
      ok("games:设备-GET devices 200", !!dev && dev.status === 200, dev ? "HTTP " + dev.status : "no response");
      const room = await net.wait(/\/api\/rooms/, 10000, m);
      ok("games:房间-GET rooms 200", !!room && room.status === 200, room ? "HTTP " + room.status : "no response");
      // DOM：三表渲染判据=行出现或空态出现（异步加载，轮询到任一终态）
      const tableState = async (tableId, emptyId) => {
        return page.waitForFunction((args) => {
          const tb = document.getElementById(args.t);
          const rows = tb ? tb.querySelectorAll("tbody tr").length : -1;
          const emp = args.e ? document.getElementById(args.e) : null;
          const emptyShown = emp ? !emp.classList.contains("hide") : false;
          return rows > 0 || emptyShown;
        }, { timeout: 12000 }, { t: tableId, e: emptyId }).then(() => true).catch(() => false);
      };
      const profOk = await tableState("gameProfTable", "gameProfEmpty");
      const devOk = await tableState("gameDevTable", "gameDevEmpty");
      const roomOk = await tableState("roomTable", "roomEmpty");
      const st = await page.evaluate(() => ({
        prof: document.querySelectorAll("#gameProfTable tbody tr").length,
        dev: document.querySelectorAll("#gameDevTable tbody tr").length,
        room: document.querySelectorAll("#roomTable tbody tr").length,
        tplGroups: document.querySelectorAll("#gameTplGroups > *").length
      }));
      ok("games:模拟器-配置表渲染（行或空态）", profOk, JSON.stringify({ rows: st.prof }));
      ok("games:设备-设备表渲染（行或空态）", devOk, JSON.stringify({ rows: st.dev }));
      ok("games:房间-房间列表渲染（行或空态）", roomOk, JSON.stringify({ rows: st.room }));
      ok("games:模板-模板分组渲染", st.tplGroups > 0, "groups=" + st.tplGroups);
    }
  }
];
