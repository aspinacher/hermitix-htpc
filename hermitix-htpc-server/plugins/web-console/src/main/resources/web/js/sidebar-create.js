/* ===== js/sidebar-create.js — 第281轮·图片域侧栏创建流（相册/分类内联创建）=====
 * 2026-12-17 第282轮·全功能可用性根治批（delivery-flow-gate R2/R3）：①createAlbum 裸调用改 HX.photos.createAlbum
 * 命名空间调用+前置 typeof 守卫（缺失→toast 明确报错，禁静默）；②openEditor/scSubmitCategory/scRefreshSubtree
 * 静默 catch 全部补 toast 反馈；③跨文件域调用（renderCategoryTree/buildCategoryTree/markAlbumActive/
 * refreshPhotoFilters/loadAlbums）核暴露路径后改 HX.photos.* 命名空间；④新增 editorOpen() 状态访问器
 *（流程探针断言「成功关编辑器/失败留框」用）。
 * 用户口径（规则24，第281轮两条）：
 * ①「创建相册应该也是通过左侧的导航栏进行创建」→ 侧栏「相册」组头加 ＋，点击在组头正下方内联出现相册名输入框
 *    （Enter 提交/Esc 取消/失焦取消）→ 复用 createAlbum 链路（POST /api/vision/albums + loadAlbums 刷树 + toast）；
 *    管理页原入口（#albumName + create-album）保留不删（双入口不冲突）。
 * ②「创建分类输入框应该出现在要创建的位置而不是上方」→ 相册行 ＋/分类行 ＋ 改内联：输入框出现在该节点正下方
 *    （深一级缩进；Enter/Esc/失焦同语义）→ 提交=在该节点下建子分类（POST /api/vision/albums/{id}/categories，
 *    parentId 语义同旧顶部表单：相册行＋→null=相册内顶级分类；分类行＋→该分类 id）。
 *    旧 #catNewForm 顶部表单保留但不再触发（休眠兜底；shell.js 冻结，其 cat-new-under 处理器成孤儿无害）。
 * 创建成功后局部刷新该相册子树（data-subtree 定位→重取该相册分类→renderCategoryTree 重渲）；选中态保持
 *（第290轮起树有折叠态：scRefreshSubtree 先 expandAlbum 展开再定位刷新；albumFilter/photoCategoryId 不动，markAlbumActive 恢复高亮）。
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

  /* DOM 摘除：parentNode.removeChild 优先、remove() 兜底——无静默 catch（第282轮；stub DOM 两者皆无则跳过）。 */
  function scRemoveRow(row) {
    if (!row) return;
    if (row.parentNode && typeof row.parentNode.removeChild === "function") { row.parentNode.removeChild(row); return; }
    if (typeof row.remove === "function") row.remove();
  }

  function closeEditor() {
    if (!SC_EDITOR) return;
    const e = SC_EDITOR; SC_EDITOR = null;
    scRemoveRow(e.row);
  }

  /* 内联编辑器：输入行出现在锚点节点正下方（indentPx=深于节点文本一级）。
   * Enter=提交（空名 toast+保持焦点）；Esc=取消；blur=取消（提交 in-flight 期间保持输入、失败恢复焦点）。
   * onSubmit(name) → Promise<boolean>：true=成功（关编辑器）；false=失败（留输入+回焦点，报错由提交链 toast）。
   * 第291轮：opts.extraControls 为可选构建器（相册编辑器存储行用）——向 row 追加控件并返回 {select, prefix} 句柄（null=无附加行）。
   * blur 语义改「焦点离开整个编辑器才取消」（relatedTarget/activeElement 双查）：存储行在位时点 select/前缀 input 焦点在行内移动，
   * 旧口径（名字 input blur=取消）会在用户去选存储时误关；relatedTarget 缺失（桩 DOM）时聚焦落定后查 activeElement 兜底。 */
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
    /* 第291轮：可选附加控件（相册编辑器存储行：profile select + 路径前缀 input）。
     * 构建器向 row 追加控件并返回句柄 {select, prefix}；未返回/异常=无附加行（分类编辑器不受影响）。 */
    let extra = null;
    if (typeof opts.extraControls === "function") {
      try { extra = opts.extraControls(row) || null; } catch (e) { extra = null; }
    }
    const extraEls = extra ? [extra.select, extra.prefix].filter(Boolean) : [];
    const destroy = () => {
      if (destroyed) return;
      destroyed = true;
      if (SC_EDITOR && SC_EDITOR.row === row) SC_EDITOR = null;
      scRemoveRow(row);
    };
    const submit = async () => {
      const name = (input.value || "").trim();
      if (!name) { toast(opts.emptyMsg); input.focus(); return; }
      busy = true; input.disabled = true;
      extraEls.forEach(el => { el.disabled = true; });
      let ok = false;
      try { ok = await opts.onSubmit(name); }
      catch (err) { ok = false; toast(T("操作失败") + "：" + ((err && err.message) || err), false); }
      if (destroyed) return; /* 提交期间已被其它路径关闭（树刷新重建/新编辑器打开） */
      if (ok) { destroy(); return; }
      busy = false; input.disabled = false;
      extraEls.forEach(el => { el.disabled = false; });
      input.focus();
    };
    const onKey = (ev) => {
      if (ev.key === "Enter") { ev.preventDefault(); ev.stopPropagation(); submit(); }
      else if (ev.key === "Escape") { ev.preventDefault(); ev.stopPropagation(); destroy(); }
    };
    input.addEventListener("keydown", onKey);
    extraEls.forEach(el => el.addEventListener("keydown", onKey));
    /* 第291轮：blur 仅当焦点离开整个编辑器才取消（见函数头注）。 */
    const onBlur = (ev) => {
      if (busy || destroyed) return;
      const inside = (el) => !!el && ((typeof row.contains === "function" && row.contains(el)) || extraEls.indexOf(el) >= 0);
      const rt = ev && ev.relatedTarget;
      if (inside(rt)) return;
      setTimeout(() => {
        if (destroyed || busy) return;
        if (inside(document.activeElement)) return;
        destroy();
      }, 0);
    };
    input.addEventListener("blur", onBlur);
    extraEls.forEach(el => el.addEventListener("blur", onBlur));
    row.style.paddingLeft = (opts.indentPx != null ? opts.indentPx : 4) + "px";
    SC_EDITOR = { row: row, input: input, destroy: destroy };
    scInsertAfter(opts.anchor, row);
    input.focus();
    return row;
  }

  /* 第291轮（用户口径「新建相册时应该要配置相册所使用的存储的位置」）——存储行选项标签：类型感知。
   * profile 含 type/local_path（后端新批并行开发中）→「本地:/path」或「对象:bucket」；字段缺失（后端未部署期）→
   * 优雅回落仅 name，不报错。local_path/localPath 两种拼写与 storageType 别名均接受。 */
  function scProfileLabel(p) {
    const name = (p && p.name) || "-";
    const type = String((p && (p.type != null ? p.type : p.storageType)) || "").toUpperCase();
    const localPath = String((p && (p.localPath != null ? p.localPath : p.local_path)) || "");
    const bucket = (p && p.bucket) || "";
    if (type === "LOCAL") return name + "（本地" + (localPath ? ":" + localPath : "") + "）";
    if (type === "S3") return name + "（对象" + (bucket ? ":" + bucket : "") + "）";
    if (localPath) return name + "（本地:" + localPath + "）";
    if (bucket) return name + "（对象:" + bucket + "）";
    return name; /* 优雅回落：type/bucket/local_path 全缺（后端未部署期）→ 仅 name */
  }

  /* ① 相册创建：「相册」组头 ＋ → 组头正下方内联输入 → 复用 createAlbum 链路。
   * createAlbum 读管理页 #albumName（该函数唯一入口）→ 此处桥接内联名后调用；
   * 其返回值（本批新增）=成功标志：成功时 createAlbum 内部已 toast+loadAlbums 刷树，编辑器关闭；失败 toast 且留输入。
   * 披露：管理页若设过存储选项（albumStorage/albumPrefix），随链路一并继承（与管理页入口语义一致）。
   * 第291轮：名字 input 下加可选存储行（extraControls）——profile select（选项源=HX.settingsStorage.loadStorageProfiles
   * 复用，禁新造 fetch；仅 enabled 项可选，与管理页 loadAlbumStorageOptions 同口径）+ 路径前缀 input（placeholder/
   * aria-label 复用管理页 index.html:957-958 文案语义）。提交时桥接管理页 #albumStorage/#albumPrefix → createAlbum 读取
   * → 调用后恢复两控件原值（防泄漏）；默认项=写 "" → createAlbum 不发 storageProfileId = null 继承语义（与管理页默认一致）。
   * 键盘可达：Tab 序=名字→select→前缀；Enter 提交/Esc 关 对三个控件同效（openEditor 共享 handler）。 */
  function openAlbumEditor() {
    const anchor = $("albumGroupTitle");
    if (!anchor) return null;
    let handles = null; /* 存储行控件 {select, prefix}——extraControls 填充，onSubmit 消费 */
    return openEditor({
      anchor: anchor,
      indentPx: 4,
      placeholder: T("新相册名"),
      emptyMsg: T("相册名不能为空"),
      extraControls: (rowEl) => {
        /* 存储行（紧凑单行：select+前缀 input）。row children[0]=名字 input，children[1]=存储 wrap——
         * .cat-inline-create 本为 flex row；改 column 使两行堆叠（inline style，不动全局 CSS——侧栏区域有并发写者）。 */
        rowEl.style.flexDirection = "column";
        const wrap = document.createElement("div");
        wrap.style.cssText = "display:flex;gap:4px;align-items:center;padding-top:2px;";
        const sel = document.createElement("select");
        const optDefault = document.createElement("option");
        optDefault.value = "";
        optDefault.textContent = T("默认存储（继承全局/域配置）");
        sel.appendChild(optDefault);
        sel.setAttribute("aria-label", T("相册使用的对象存储"));
        sel.style.cssText = "flex:1 1 auto;min-width:0;font:inherit;font-size:12px;color:var(--color-ink);background:var(--color-pane);border:1px solid var(--color-border);border-radius:var(--r-ctl);padding:2px 4px;";
        const pf = document.createElement("input");
        pf.type = "text";
        pf.placeholder = T("存储路径（可选，默认 album/相册ID/）");
        pf.setAttribute("aria-label", T("存储路径前缀"));
        pf.style.cssText = "flex:1 1 auto;min-width:0;font:inherit;font-size:12px;color:var(--color-ink);background:var(--color-pane);border:1px solid var(--color-border);border-radius:var(--r-ctl);padding:2px 4px;";
        wrap.appendChild(sel);
        wrap.appendChild(pf);
        rowEl.appendChild(wrap);
        handles = { select: sel, prefix: pf };
        /* 选项异步填充：复用 HX.settingsStorage.loadStorageProfiles（286 轮拆块产物；第291轮起附加返回 profile 列表——
         * 见该文件第291轮注释）。仅 enabled 项可选（!p.enabled 跳过，管理页 loadAlbumStorageOptions 同口径）。
         * 失败/缺失→仅默认项，相册创建不受阻（管理页非管理员路径同口径）。 */
        (async () => {
          let list = [];
          try {
            if (HX.settingsStorage && typeof HX.settingsStorage.loadStorageProfiles === "function") {
              list = await HX.settingsStorage.loadStorageProfiles();
            }
          } catch (e) { list = []; }
          if (!SC_EDITOR || SC_EDITOR.row !== rowEl) return; /* 编辑器已关/已切换——放弃填充 */
          (Array.isArray(list) ? list : []).forEach((p) => {
            if (!p || !p.id || !p.enabled) return;
            const o = document.createElement("option");
            o.value = String(p.id);
            o.textContent = scProfileLabel(p);
            sel.appendChild(o);
          });
        })();
        return handles;
      },
      onSubmit: async (name) => {
        /* 第282轮断点修复（delivery-flow-gate R3 反例同型）：createAlbum 仅定义于 domain-photos-albums.js IIFE 内
         *（暴露为 HX.photos.createAlbum）——裸调用在桩环境看似绿、浏览器为 ReferenceError 且被静默 catch 吞掉
         *（=用户「按 Enter 没反应」）。命名空间调用+前置守卫：缺失→toast 明确报错，不许静默。 */
        const nameEl = $("albumName");
        if (!nameEl) { toast(T("创建相册失败") + " (albumName missing)", false); return false; }
        const spEl = $("albumStorage"), pfEl = $("albumPrefix");
        if (!spEl || !pfEl) { toast(T("创建相册失败") + " (albumStorage/albumPrefix missing)", false); return false; }
        /* 第291轮桥接：快照原值→写侧栏存储配置→createAlbum 读取（domain-photos-albums.js:236-239）→调用后恢复两控件
         *（finally，失败也恢复——防状态泄漏到管理页后续创建）。管理页 select 若缺所选 option（加载时序差）→
         * 临时补 option、恢复时移除——浏览器中赋不在选项里的 value 会静默变空（丢 storageProfileId）。 */
        const origSp = spEl.value, origPf = pfEl.value;
        let tempOpt = null;
        const sel = handles && handles.select, pfIn = handles && handles.prefix;
        const wantSp = sel ? String(sel.value || "") : "";
        const restore = () => {
          spEl.value = origSp;
          pfEl.value = origPf;
          if (tempOpt && typeof spEl.removeChild === "function" && tempOpt.parentNode) spEl.removeChild(tempOpt);
          tempOpt = null;
        };
        if (wantSp) {
          let found = false;
          const kids = spEl.children || [];
          for (let i = 0; i < kids.length; i++) { if (String(kids[i].value) === wantSp) { found = true; break; } }
          if (!found) {
            let label = wantSp;
            const sKids = (sel && sel.children) || [];
            for (let i = 0; i < sKids.length; i++) { if (String(sKids[i].value) === wantSp) { label = sKids[i].textContent || wantSp; break; } }
            tempOpt = document.createElement("option");
            tempOpt.value = wantSp;
            tempOpt.textContent = label;
            spEl.appendChild(tempOpt);
          }
        }
        nameEl.value = name;
        spEl.value = wantSp;
        pfEl.value = pfIn ? String(pfIn.value || "").trim() : "";
        if (!HX.photos || typeof HX.photos.createAlbum !== "function") {
          restore();
          toast(T("创建相册失败") + " (HX.photos.createAlbum missing)", false);
          return false;
        }
        try { return await HX.photos.createAlbum(); }
        finally { restore(); }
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
    /* 第282轮：命名空间调用+静默 catch 清除（刷新失败=独立可见反馈，不阻塞创建成功 toast）。 */
    if (HX.photos && typeof HX.photos.refreshPhotoFilters === "function") {
      try { await HX.photos.refreshPhotoFilters(); }
      catch (e) { toast(T("操作失败") + "：" + ((e && e.message) || e), false); }
    }
    return true;
  }

  /* 局部子树刷新：定位相册子树容器（renderAlbumSidebar 打 data-subtree 标）→ 重取该相册分类 → buildCategoryTree/
   * renderCategoryTree 重渲。找不到容器回落整树 loadAlbums。
   * 第290轮·侧栏折叠批：折叠态下内联建分类仍可用——expandAlbum 先清折叠态并显形（幂等·不懒加载），
   * 创建后子树自动展开（用户预期·申报语义）；albumFilter/photoCategoryId 不动→选中态保持。 */
  async function scRefreshSubtree(albId) {
    if (HX.photoTree && typeof HX.photoTree.expandAlbum === "function") HX.photoTree.expandAlbum(albId);
    let holder = null;
    document.querySelectorAll("#albumTreeBody [data-subtree]").forEach(h => {
      if (String(h.getAttribute("data-subtree")) === String(albId)) holder = h;
    });
    if (!holder) { if (HX.photos && typeof HX.photos.loadAlbums === "function") await HX.photos.loadAlbums(); return; }
    try {
      const { body } = await api("/api/vision/albums/" + encodeURIComponent(albId) + "/categories");
      holder.innerHTML = "";
      HX.photos.renderCategoryTree(holder, HX.photos.buildCategoryTree(body.data || []), 1, albId);
      HX.photos.markAlbumActive();
    } catch (e) {
      /* 第282轮：静默 catch 清除——刷新失败同样给用户可见反馈。 */
      toast(T("操作失败") + "：" + ((e && e.message) || e), false);
    }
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
    /* 第282轮：编辑器开闭状态访问器（流程探针断言「成功关编辑器/失败留框」；只读）。 */
    editorOpen: () => SC_EDITOR !== null,
  });
})();
