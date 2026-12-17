/* ===== js/row-overflow.js — 第280轮·全局chrome修复批 R2：行「更多 ▾」溢出菜单助手 =====
 * books/video 无 openTrackMore 雏形（domain-music.js 799/800 触顶）→ 新文件批（四件套接线先例=view-mode/music-tiles 批：
 * ASSETS 白名单 + index.html script 表 + app.js 别名 + render-harness fns/probes）。
 * 形态=domain-music.js openTrackMore 同款：「更多 ▾」ghost 钮 → Modal 内逐行动作钮；点动作先关模态再执行
 * （动作自身可再开模态，如 openTaxPanel/openBookMetaDialog/Dialog.confirm，无堆叠）。
 * items 懒生成（getItems 回调）：收藏/状态/移入库等带态项在每次开菜单时按当前数据重建，标签不过期。
 * item: { label, fn, danger? }；danger=红态钮（.btn.danger 既有 CSS）。IIFE + window.HX 命名空间。 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  /* 溢出菜单：items=[{label,fn,danger?}]（null 项安全跳过——hostile 口径与其余渲染器一致） */
  function openRowOverflow(items) {
    const body = document.createElement("div");
    (items || []).forEach(it => {
      if (!it) return;
      const row = document.createElement("div");
      row.className = "form-row"; row.style.marginBottom = "6px";
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "btn ghost btn-sm" + (it.danger ? " danger" : "");
      btn.textContent = it.label;
      btn.onclick = () => { Modal.close(); if (typeof it.fn === "function") it.fn(); };
      row.appendChild(btn);
      body.appendChild(row);
    });
    Modal.open({ title: T("更多操作"), bodyEl: body,
      actions: [{ label: T("关闭"), kind: "ghost", onClick: () => Modal.close() }] });
  }

  /* 「更多 ▾」钮工厂：点击=openRowOverflow(getItems())（懒生成，每次开启重建菜单项） */
  function mkRowMoreBtn(getItems) {
    const b = document.createElement("button");
    b.type = "button"; b.className = "btn ghost btn-sm";
    b.textContent = T("更多") + " ▾";
    b.onclick = () => openRowOverflow(getItems());
    return b;
  }

  HX.rowOverflow = { mkRowMoreBtn, openRowOverflow };
})();