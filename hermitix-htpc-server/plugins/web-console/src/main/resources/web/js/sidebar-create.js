/* ===== js/sidebar-create.js — 第281轮·图片域侧栏创建流（相册/分类内联创建）=====
 * 用户口径（规则24，第281轮两条）：
 * ①「创建相册应该也是通过左侧的导航栏进行创建」→ 侧栏「相册」组头加 ＋，点击在组头正下方内联出现相册名输入框
 *    （Enter 提交/Esc 取消/失焦取消）→ 复用 createAlbum 链路（POST /api/vision/albums + loadAlbums 刷树 + toast）；
 *    管理页原入口（#albumName + create-album）保留不删（双入口不冲突）。
 * ②「创建分类输入框应该出现在要创建的位置而不是上方」→ 相册行 ＋/分类行 ＋ 改内联：输入框出现在该节点正下方
 *    （深一级缩进；Enter/Esc/失焦同语义）→ 提交=在该节点下建子分类（POST /api/vision/albums/{id}/categories，
 *    parentId 语义同旧顶部表单：相册行＋→null=相册内顶级分类；分类行＋→该分类 id）。
 *    旧 #catNewForm 顶部表单保留但不再触发（休眠兜底；shell.js 冻结，其 cat-new-under 处理器成孤儿无害）。
 * 创建成功后局部刷新该相册子树（data-subtree 定位→重取该相册分类→renderCategoryTree 重渲）；选中态保持
 *（树无折叠态；albumFilter/photoCategoryId 不动，markAlbumActive 恢复高亮）。
 * shell.js 冻结（800/800）→ 新按钮不走 data-act/ACTIONS：#albumGroupAdd 静态 addEventListener 直连
 *（music-history.js wireMusicHistory 先例），树行 ＋ 由 renderAlbumSidebar/renderCategoryTree 闭包直连
 * HX.sidebarCreate（stopPropagation 防随行 cat-pick/album-pick 委托连带触发）。
 * domain-photos.js 716/800 余量不足→新文件批；四件套接线先例=photo-viewer 批：ASSETS + script 表 + app.js 别名 + harness probes。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  let SC_EDITOR = null; /* 当前内联编辑器 { row, input, destroy }（单实例：开新自动关旧） */

  /* 插入助手：insertAdjacentElement 优先，parentNode.insertBefore 兜底；stub DOM（render-harness）两者皆无→
   * 返回 false 跳过挂载（入口函数仍安全：仅构建状态，不触真实 DOM 树）。 */
  function scInsertAfter(anchor, row) {
    if (!anchor) return false;
    if (typeof anchor.insertAdjacentElement === "function") { anchor.insertAdjacentElement("afterend", row); return true; }
    const p = anchor.parentNode;
    if (p && typeof p.insertBefore === "function") { p.insertBefore(row, anchor.nextSibling || null); return true; }
    return false;
  }

  function closeEditor() {
    if (!SC_EDITOR) return;
    const e = SC_EDITOR; SC_EDITOR = null;
    try { e.row.remove(); } catch (err) {}
  }

  /* 内联编辑器：输入行出现在锚点节点正下方（indentPx=深于节点文本一级）。
   * Enter=提交（空名 toast+保持焦点）；Esc=取消；blur=取消（提交 in-flight 期间保持输入、失败恢复焦点）。
   * onSubmit(name) → Promise<boolean>：true=成功（关编辑器）；false=失败（留输入+回焦点，报错由提交链 toast）。 */
  function openEditor(opts) {
    closeEditor();
    const row = document.createElement("div");
    row.className = "cat-inline-create";
    const input = document.createElement("input");
    input.type = "text";
    input.placeholder = opts.placeholder;
    input.setAttribute("aria-label", opts.placeholder);
    row.appendChild(input);
    let destroyed = false;
    let busy = false;
    const destroy = () => {
      if (destroyed) return;
      destroyed = true;
      if (SC_EDITOR && SC_EDITOR.row === row) SC_EDITOR = null;
      try { row.remove(); } catch (err) {}
    };
    const submit = async () => {
      const name = (input.value || "").trim();
      if (!name) { toast(opts.emptyMsg); input.focus(); return; }
      busy = true; input.disabled = true;
      let ok = false;
      try { ok = await opts.onSubmit(name); } catch (err) { ok = false; }
      if (destroyed) return; /* 提交期间已被其它路径关闭（树刷新重建/新编辑器打开） */
      if (ok) { destroy(); return; }
      busy = false; input.disabled = false; input.focus();
    };
    input.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter") { ev.preventDefault(); ev.stopPropagation(); submit(); }
      else if (ev.key === "Escape") { ev.preventDefault(); ev.stopPropagation(); destroy(); }
    });
    input.addEventListener("blur", () => { if (!busy && !destroyed) destroy(); });
    row.style.paddingLeft = (opts.indentPx != null ? opts.indentPx : 4) + "px";
    SC_EDITOR = { row: row, input: input, destroy: destroy };
    scInsertAfter(opts.anchor, row);
    input.focus();
    return row;
  }

  /* ① 相册创建：「相册」组头 ＋ → 组头正下方内联输入 → 复用 createAlbum 链路。
   * createAlbum 读管理页 #albumName（该函数唯一入口）→ 此处桥接内联名后调用；
   * 其返回值（本批新增）=成功标志：成功时 createAlbum 内部已 toast+loadAlbums 刷树，编辑器关闭；失败 toast 且留输入。
   * 披露：管理页若设过存储选项（albumStorage/albumPrefix），随链路一并继承（与管理页入口语义一致）。 */
  function openAlbumEditor() {
    const anchor = $("albumGroupTitle");
    if (!anchor) return null;
    return openEditor({
      anchor: anchor,
      indentPx: 4,
      placeholder: T("新相册名"),
      emptyMsg: T("相册名不能为空"),
      onSubmit: async (name) => {
        const nameEl = $("albumName");
        if (!nameEl) return false;
        nameEl.value = name;
        return await createAlbum();
      }
    });
  }

  /* 分类创建端点 = createCategoryQuick 同源（POST /api/vision/albums/{id}/categories；parentId 语义同旧顶部表单）。
   * 成功：toast + 局部刷新该相册子树 + refreshPhotoFilters 同步 photoCatFlat（ctx 标题/移动选择器同源）；选中态不变。 */
  async function scSubmitCategory(albId, parentId, name) {
    const { resp, body } = await api("/api/vision/albums/" + encodeURIComponent(albId) + "/categories",
      { method: "POST", body: JSON.stringify({ name: name, parentId: parentId }) });
    if (!resp.ok) {
      toast(((body && body.message) || T("创建失败")) + " (HTTP " + resp.status + ")", false);
      return false;
    }
    toast(T("分类已创建：") + name);
    await scRefreshSubtree(albId);
    try { if (typeof refreshPhotoFilters === "function") await refreshPhotoFilters(); } catch (e) {}
    return true;
  }

  /* 局部子树刷新：定位相册子树容器（renderAlbumSidebar 打 data-subtree 标）→ 重取该相册分类 → buildCategoryTree/
   * renderCategoryTree 重渲。找不到容器回落整树 loadAlbums。树无折叠态；albumFilter/photoCategoryId 不动→选中态保持。 */
  async function scRefreshSubtree(albId) {
    let holder = null;
    document.querySelectorAll("#albumTreeBody [data-subtree]").forEach(h => {
      if (String(h.getAttribute("data-subtree")) === String(albId)) holder = h;
    });
    if (!holder) { if (typeof loadAlbums === "function") await loadAlbums(); return; }
    try {
      const { body } = await api("/api/vision/albums/" + encodeURIComponent(albId) + "/categories");
      holder.innerHTML = "";
      renderCategoryTree(holder, buildCategoryTree(body.data || []), 1, albId);
      markAlbumActive();
    } catch (e) { /* 刷新失败不阻塞创建成功 toast */ }
  }

  function openCatEditor(albId, parentId, indentPx, anchorRow) {
    if (!albId) { toast(T("请先选择一个相册，再建它的下级分类")); return null; }
    return openEditor({
      anchor: anchorRow,
      indentPx: indentPx,
      placeholder: T("新分类名"),
      emptyMsg: T("请填写分类名"),
      onSubmit: async (name) => scSubmitCategory(albId, parentId, name)
    });
  }

  /* ②a 相册内建顶级分类：相册行 ＋ → 相册行正下方输入（24px=8+16，深于相册文本一级）→ parentId=null。 */
  function openCatUnderAlbum(albumId, anchorRow) {
    if (!anchorRow) return null;
    return openCatEditor(String(albumId || ""), null, 24, anchorRow);
  }

  /* ②b 建子分类：分类行 ＋ → 该分类行正下方输入（8+(depth+1)*16，深于该分类文本一级）→ parentId=该分类。 */
  function openCatUnderCategory(catId, albumId, depth, anchorRow) {
    if (!catId || !anchorRow) return null;
    return openCatEditor(String(albumId || ""), String(catId), 8 + ((Number(depth) || 1) + 1) * 16, anchorRow);
  }

  /* —— 接线（加载期一次；defer 保证 DOM 就绪——music-history.js wireMusicHistory 同款先例）—— */
  (function wireSidebarCreate() {
    const btn = $("albumGroupAdd");
    if (btn && !btn.getAttribute("data-sidebar-create-bound")) {
      btn.setAttribute("data-sidebar-create-bound", "1");
      btn.addEventListener("click", (ev) => { ev.stopPropagation(); ev.preventDefault(); openAlbumEditor(); });
    }
  })();

  HX.sidebarCreate = Object.assign(HX.sidebarCreate || {}, {
    openAlbumEditor, openCatUnderAlbum, openCatUnderCategory, closeEditor,
  });
})();
