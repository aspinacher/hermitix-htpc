/* ===== js/docs-tiles.js — 文档域平铺卡片（第278轮·界面整备批）=====
 * domain-docs.js 763/800 行余量不足 → 新文件批（先例=music-tiles）；域文件仅 1 行委托触点（loadDocs 平铺分支）。
 * 文档无封面端点 → 封面=首字/域图标占位块；操作与行形态对齐（预览/阅读、批注、删除——软删进回收站契约同域文件）。
 * IIFE + window.HX 命名空间；行内直连事件（HX.docs.* 导出面调用）。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  /* 平铺文档列表（items=doc 行；tags 数组/逗号串双形态兼容——与 loadDocs 行渲染同口径） */
  function renderDocs(items) {
    const grid = $("docsTileGrid");
    if (!grid) return;
    grid.innerHTML = "";
    const list = Array.isArray(items) ? items : [];
    list.forEach(d => {
      const tagText = Array.isArray(d.tags) ? d.tags.join(" / ")
        : (typeof d.tags === "string" ? d.tags.split(",").filter(Boolean).join(" / ") : "");
      const meta = [String(d.format || "-").toUpperCase()];
      if (tagText) meta.push(tagText);
      const ops = [
        mkGhostSm(d.format === "pdf" ? T("预览") : T("阅读"), () => HX.docs.previewDoc(d)),
        mkGhostSm(T("批注"), () => HX.docs.openDocAnnot(d)),
        mkGhostSm(T("删除"), () => HX.docs.delDocSoft(d.id, d.title))
      ];
      grid.appendChild(HX.viewMode.tile({
        cover: HX.viewMode.cover({ title: d.title, glyph: "📄" }),
        title: d.title || d.id || "-",
        meta: meta,
        ops: ops
      }));
    });
  }

  HX.docsTiles = { renderDocs };
})();