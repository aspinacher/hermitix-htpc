/* ===== js/domain-music.js — 音乐域（曲目/艺术家/歌单/播放队列）
 * 2026-12-16 批1：自 app.js（4693 行）拆分——机械移动 + 指定修复（主册 §3/§6；归属见批1 manifest）。
 * 2026-12-16 批2：markMusicSub→makeSubnav；维度管理三胞胎→makeFacetManage；原生 prompt/confirm×3→Dialog。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});


/* ===== 音乐三级树（第 159 轮·IA 各域多级分类：artist-album-track 天然三级前端化）===== */
let musicScope = null; // null=全部曲目（pager 模式）；{albumId,name}=专辑精确模式
async function loadArtists() {
  const box = $("artistTree");
  box.innerHTML = "";
  const { resp, body } = await api("/api/music/artists");
  if (!resp.ok) {
    const e = document.createElement("div");
    e.className = "msg";
    e.textContent = T("艺术家加载失败，请重试");
    box.appendChild(e);
    return;
  }
  const artists = body.data || [];
  if (!artists.length) {
    // 第250轮·审计实证：原实现无空态 → 侧栏整块空白，用户以为页面坏了
    const e = document.createElement("div");
    e.className = "msg";
    e.style.padding = "4px 6px";
    e.textContent = T("暂无艺术家（管理页可扫描音乐库）");
    box.appendChild(e);
    return;
  }
  artists.forEach(a => {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "cat-node";
    b.setAttribute("data-act", "artist-toggle");
    b.setAttribute("data-id", a.id);
    b.textContent = "▸ " + (a.name || "(unnamed)");
    box.appendChild(b);
  });
}
async function toggleArtistAlbums(artistId) {
  const box = $("artistTree");
  const head = Array.from(box.children).find(b => b.getAttribute("data-id") === artistId);
  if (!head) return;
  if (head.getAttribute("data-open") === "1") {
    head.setAttribute("data-open", "0");
    head.textContent = "▸ " + head.textContent.slice(2);
    let nd = head.nextElementSibling;
    while (nd && nd.getAttribute("data-depth") !== null) {
      const nx = nd.nextElementSibling;
      nd.remove();
      nd = nx;
    }
    return;
  }
  head.setAttribute("data-open", "1");
  head.textContent = "▾ " + head.textContent.slice(2);
  const { resp, body } = await api("/api/music/artists/" + encodeURIComponent(artistId) + "/albums");
  if (!resp.ok) { toast(T("专辑加载失败 (HTTP ") + resp.status + ")"); return; }
  const frag = document.createDocumentFragment();
  (body.data || []).forEach(al => {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "cat-node";
    b.style.paddingLeft = "24px";
    b.setAttribute("data-depth", "1");
    b.setAttribute("data-act", "album-scope");
    b.setAttribute("data-id", al.id);
    b.setAttribute("data-name", al.name || "");
    const y = al.year ? " (" + al.year + ")" : "";
    b.textContent = (al.name || "(untitled)") + y;
    frag.appendChild(b);
  });
  head.after(frag);
}
async function scopeAlbumTracks(albumId, name) {
  musicScope = { albumId: albumId, name: name };
  $("musicScopeBar").textContent = T("专辑：") + (name || albumId);
  $("musicScopeAll").classList.remove("hide");
  $("musicMore").classList.add("hide");
  $("musicPageInfo").textContent = "";
  const { resp, body } = await api("/api/music/albums/" + encodeURIComponent(albumId) + "/tracks");
  const tbody = $("musicTable").querySelector("tbody");
  tbody.innerHTML = "";
  if (!resp.ok) {
    /* 批3（反模式清理，主册 §5.2 第4条）：T() HTML 包裹反模式 → 纯文本键 + createElement；
     * DOM 一致（tr>td.empty[colspan=7，X3 酷狗对标批 7 列）；文案键「专辑曲目加载失败」已补 en 裸键；状态码拼接格式不变。 */
    tbody.innerHTML = "";
    const trErr = document.createElement("tr");
    const tdErr = document.createElement("td");
    tdErr.setAttribute("colspan", "7"); /* X3 酷狗对标批：列表 7 列（封面/曲目/艺术家/专辑/时长/收藏/操作） */
    tdErr.className = "empty";
    tdErr.textContent = T("专辑曲目加载失败") + " (HTTP " + resp.status + ")";
    trErr.appendChild(tdErr);
    tbody.appendChild(trErr);
    return;
  }
  renderMusicRows(body.data || []);
  $("musicEmpty").classList.add("hide");
  $("musicZero").classList.toggle("hide", (body.data || []).length > 0);
}
function renderMusicRows(items) {
  const tbody = $("musicTable").querySelector("tbody");
  musicViewIds = items.map(t => t.id);
  /* 第278轮·界面整备批：列表平铺切换——平铺态委托 js/music-tiles.js（本文件 794/800 余量不足，新文件批先例） */
  if (HX.viewMode && HX.viewMode.useFlat("music") && HX.musicTiles) { HX.musicTiles.renderTracks(items, true); return; }
  /* 2026-12-19 X3 酷狗对标批：酷狗歌曲列表式表格行委托 js/music-tiles.js renderTableRows（E2E 行首钮=封面播放钮契约不变） */
  if (HX.musicList && HX.musicList.renderTableRows) { HX.musicList.renderTableRows(items, true); return; }
  items.forEach(t => {
    const tr = document.createElement("tr");
    tr.setAttribute("data-tid", t.id); // 第265轮：highlightTrackRow 的行锚点（缺此属性则播放高亮被清后无法复原）
    const cells = [t.trackNo || "-", "", t.artistName || "-", t.albumName || "-"];
    for (let i = 0; i < 4; i++) {
      const td = document.createElement("td");
      if (i === 1) td.textContent = t.title || "(untitled)";
      else td.textContent = cells[i];
      tr.appendChild(td);
    }
    const tdOp = document.createElement("td");
    const btn = document.createElement("button");
    btn.className = "btn btn-sm";
    btn.textContent = T("播放");
    btn.onclick = () => {
      document.querySelectorAll("#musicTable tr.playing").forEach(r => r.classList.remove("playing"));
      tr.classList.add("playing");
      tr.setAttribute("aria-current", "true");
      musicQueueOpen(musicViewIds, musicViewIds.indexOf(t.id));
      playTrack(t.id);
    };
    tdOp.appendChild(btn);
    tdOp.appendChild(mkGhostSm(T("更多") + " ▾", () => openTrackMore(t)));
    tr.appendChild(tdOp);
    tbody.appendChild(tr);
  });
}
function musicScopeAll() {
  musicScope = null;
  $("musicScopeBar").textContent = "";
  $("musicScopeAll").classList.add("hide");
  $("musicMore").classList.remove("hide");
  loadMusic();
}
/* ===== 音乐（MU-5）===== */
/* usability-audit M1+M2：音乐接统一分页助手（offset 形态）+ 检索（契约 searchVisible 支持 q）。 */
const musicPager = makePager({
  url: () => {
    const q = $("musicQuery").value.trim();
    const facet = $("musicFacetSel") ? $("musicFacetSel").value : "";
    const ps = [];
    if (q) ps.push("q=" + encodeURIComponent(q));
    if (facet) ps.push("node=" + encodeURIComponent(facet));
    return "/api/music/tracks" + (ps.length ? "?" + ps.join("&") : "");
  },
  size: 50, mode: "offset", button: "musicMore", info: "musicPageInfo",
  onError: (resp, body) => { failMsg($("musicMsg"), T("曲目加载失败 (HTTP ") + resp.status + ")", loadMusic); },
  render: (items, reset) => {
    const tbody = $("musicTable").querySelector("tbody");
    if (reset) tbody.innerHTML = "";
    if (HX.viewMode && HX.viewMode.useFlat("music") && HX.musicTiles) HX.musicTiles.renderTracks(items, reset);
    /* 2026-12-19 X3 酷狗对标批：酷狗式表格行委托（music-tiles.js；行渲染契约=renderTableRows(items, reset)） */
    else if (HX.musicList && HX.musicList.renderTableRows) HX.musicList.renderTableRows(items, reset);
    else items.forEach(t => {
      const tr = document.createElement("tr");
      tr.setAttribute("data-tid", t.id); // 第265轮：highlightTrackRow 的行锚点（同 renderMusicRows）
      const cells = [t.trackNo || "-", "", t.artistName || "-", t.albumName || "-"];
      for (let i = 0; i < 4; i++) {
        const td = document.createElement("td");
        if (i === 1) td.textContent = t.title || "(untitled)";
        else td.textContent = cells[i];
        tr.appendChild(td);
      }
      const tdOp = document.createElement("td");
      const btn = document.createElement("button");
      btn.className = "btn btn-sm";
      btn.textContent = T("播放");
      btn.onclick = () => {
        document.querySelectorAll("#musicTable tr.playing").forEach(r => r.classList.remove("playing"));
        tr.classList.add("playing");
        tr.setAttribute("aria-current", "true");
        musicQueueOpen(musicViewIds, musicViewIds.indexOf(t.id));
      playTrack(t.id);
      };
      tdOp.appendChild(btn);
      /* 第280轮·R2 行钮收编：播放+更多▾ 保留行内；收藏/加入歌单/属性/删除并入 openTrackMore 菜单
         （第260轮功能缺口的收藏/歌单接线保留，入口移入菜单；初始态同前取自列表 favoriteTime）。 */
    tdOp.appendChild(mkGhostSm(T("更多") + " ▾", () => openTrackMore(t)));
      tr.appendChild(tdOp);
      tbody.appendChild(tr);
    });
    const q = $("musicQuery").value.trim();
    const empty = musicPager.st.loaded === 0;
    $("musicEmpty").classList.toggle("hide", !empty || !!q);
    $("musicZero").classList.toggle("hide", !empty || !q);
  }
});
// 第258轮：音乐管理页曲目列表（管理页此前只有上传表单+扫描，删除入口只在浏览页——与文档页同款缺口）
async function loadTrackManage() {
  const tb = $("trackManageTable"); if (!tb) return;
  const tbody = tb.querySelector("tbody"); tbody.innerHTML = "";
  const { resp, body } = await api("/api/music/tracks?limit=100");
  if (!resp.ok) return;
  const items = (body.data && body.data.items) || [];
  items.forEach(t => {
    const tr = document.createElement("tr");
    tr.innerHTML = "<td>" + esc(t.title || t.id || "-") + "</td><td>" + esc(t.artistName || "-") + "</td><td>" + esc(t.albumName || "-") + "</td>";
    const td = document.createElement("td");
    const del = mkGhostSm(T("删除"), () => window.__delTrack(t.id, t.title));
    td.appendChild(del);
    tr.appendChild(td);
    tbody.appendChild(tr);
  });
  $("trackManageEmpty").classList.toggle("hide", items.length > 0);
  // 第258轮：表底计数——表格行少时卡内留白有语义（不是「坏了」）
  const foot = $("trackManageCount");
  if (foot) foot.textContent = items.length ? (T("共 ") + items.length + T(" 首（表内可滚动）")) : "";
}

/* 批2（分册1 §1）：markMusicSub 收编为 makeSubnav 工厂实例（原函数内 manage 钩子→onShow，语义不变）。 */
const musicSub = makeSubnav({
  domain: "music", subnavId: "musicSubnav",
  panels: [["musicBrowse", "browse"], ["musicManage", "manage"]],
  onShow: (key) => { if (key === "manage") { fillStorageSelect("playlistStorage"); loadPlaylistManage(); loadTrackManage(); loadMusicMetaCard(); } }
});
async function loadMusic() {
  musicSub.select("browse");
  renderDomainStats("musicStats", DOMAIN_STATS.music.specs, DOMAIN_STATS.music.extras);
  loadMusicFacets();
  musicPager.reset();
  musicPager.loadMore();
  if (!musicScope) loadArtists(); // scoped（专辑精确）模式不重拉树，保留用户展开态
}
/* 批2（分册1 §3）：维度管理三胞胎收编为 makeFacetManage；load/render 原名保留为委托（调用点与别名表不变）。
   原空态 HTML-in-i18n 反模式改为 EmptyState 纯文本（文案键不变，en 补裸键）。 */
const musicFacet = makeFacetManage({
  domain: "music", boxId: "musicFacetManage", selId: "musicFacetSel",
  onReload: () => loadMusicFacets(),
  empty: "暂无属性维度，先创建一个（如：曲风 / 语言 / 年代）",
  delConfirm: (n) => T("删除属性值「") + n.name + T("」？关联不删除曲目本身。")
});
async function loadMusicFacets() { return musicFacet.load(); }
function renderMusicFacetManage() { musicFacet.render(); }
async function createMusicDimension() {
  const name = ($("musicDimName") ? $("musicDimName").value : "").trim();
  if (!name) { toast(T("请填写维度名"), false); return; }
  const { resp, body } = await api("/api/tax/music/dimensions", { method: "POST", body: JSON.stringify({ name: name }) });
  if (resp.ok) { if ($("musicDimName")) $("musicDimName").value = ""; toast(T("维度已创建：") + name); loadMusicFacets(); }
  else toast((body.message || T("创建失败")) + " (HTTP " + resp.status + ")", false);
}
let musicQueueIds = [];
let musicQueueIdx = -1;
let musicViewIds = [];
function musicQueueOpen(ids, index) {
  musicQueueIds = ids || [];
  musicQueueIdx = index;
  musicQueueRender();
}
function musicQueueRender() {
  const q2 = $("musicQueue");
  if (!q2) return;
  q2.textContent = musicQueueIds.length && musicQueueIdx >= 0
    ? ("队列 " + (musicQueueIdx + 1) + "/" + musicQueueIds.length)
    : "";
}
async function musicQueuePrev() {
  if (musicQueueIdx <= 0) { const q2 = $("musicQueue"); if (q2) q2.textContent = T("已在队列首"); return; }
  musicQueueIdx -= 1;
  musicQueueRender();
  await playTrack(musicQueueIds[musicQueueIdx], true);
}
async function musicQueueNext() {
  if (musicQueueIdx < 0 || musicQueueIdx + 1 >= musicQueueIds.length) {
    const q2 = $("musicQueue"); if (q2) q2.textContent = musicQueueIds.length ? T("队列播放完毕") : "";
    return;
  }
  musicQueueIdx += 1;
  musicQueueRender();
  await playTrack(musicQueueIds[musicQueueIdx], true);
}
function highlightTrackRow(id) {
  document.querySelectorAll("#musicTable tr.playing").forEach(r => r.classList.remove("playing"));
  const rows = document.querySelectorAll("#musicTable tbody tr");
  rows.forEach(r => { if (r.getAttribute("data-tid") === id) { r.classList.add("playing"); r.setAttribute("aria-current", "true"); } });
}
/* COM-11 续播卡：播放上报（fire-and-forget，失败静默不阻断播放；对齐 media player.js recordPosition 形态——
 * music 于播放发起时上报，位置/时长省略；端点 POST /api/music/playback/record，user 作用域 upsert）。 */
function reportMusicPlay(trackId) {
  api("/api/music/playback/record", { method: "POST", body: JSON.stringify({ trackId: trackId }) })
    .catch(() => { /* 上报失败不阻断播放 */ });
}
/* 第265轮：音频加载失败必须可见——原实现无 error 监听，解码/网络失败完全静默（「点播放没反应」根因之一）。
 * MEDIA_ERR_ABORTED(1)=换曲时旧加载被新 src 中止的正常信号，忽略；仅上报 code 2/3/4。 */
(function bindPlayerError() {
  const pl = $("player");
  if (!pl || pl.getAttribute("data-err-bound")) return;
  pl.setAttribute("data-err-bound", "1");
  pl.addEventListener("error", () => {
    const cur = $("player");
    if (!cur || !cur.error || cur.error.code === 1) return;
    const msg = $("musicMsg");
    if (msg) msg.textContent = T("播放失败：音频无法加载或解码");
  });
})();

async function playTrack(id, quiet) {
  // 第265轮：/stream 预检保留（可见性校验 + 「取播放地址失败」错误路径不变），但播放改走同源 /audio Range 代理——
  // 宿主页 CSP default-src 'self'（无 media-src）拦跨域预签名直链（MEDIA_ELEMENT_ERROR code=4，无声且原实现无错误提示），
  // 对齐 vision thumb 与 media stream 代理先例。音频元素无法附 Authorization 头 → ?token= 鉴权（MusicGuard 支持）。
  const { resp, body } = await api("/api/music/track/" + id + "/stream");
  if (resp.ok && body.data && body.data.url) {
    const tk = token ? "?token=" + encodeURIComponent(token) : "";
    $("player").src = "/api/music/track/" + encodeURIComponent(id) + "/audio" + tk;
    $("player").play();
    const bar = $("musicPlayerBar");
    if (bar) bar.classList.remove("hide");
    $("musicMsg").textContent = "";
    musicQueueIdx = musicQueueIds.indexOf(id);
    musicQueueRender();
    musicCurrentId = id; // 歌词面板同步定位（music-lyrics 批增量：仅本曲目播放时高亮歌词行）
    if (!quiet) highlightTrackRow(id);
    reportMusicPlay(id); // COM-11 续播卡：播放上报（fire-and-forget）
  } else {
    $("musicMsg").textContent = T("取播放地址失败 (HTTP ") + resp.status + ")";
  }
}
// 第260轮：收藏/取消收藏（后端 POST/DELETE /api/music/favorites，参数 trackId）
async function toggleFavorite(trackId, btn, favHint) {
  /* E2E 扩面批修复（申报）：原实现仅凭 btn.dataset.fav 判态——openTrackMore 传 null（行内收藏钮已收编移除），
     致「取消收藏」菜单项点击恒走 POST（取消收藏 UI 不可达）。增第三参 favHint（菜单按 t.favoriteTime 传入），
     btn 路径保留兼容既有调用方。 */
  const isFav = favHint != null ? !!favHint : (btn && btn.getAttribute("data-fav") === "1");
  const { resp } = isFav
    ? await api("/api/music/favorites/" + encodeURIComponent(trackId), { method: "DELETE" })
    : await api("/api/music/favorites", { method: "POST", body: JSON.stringify({ trackId: trackId }) });
  if (resp.ok) {
    /* X3 酷狗对标批：心形钮（.kg-fav-glyph 子节点）只换字形不换文案；文本钮路径不变 */
    if (btn) { btn.setAttribute("data-fav", isFav ? "0" : "1"); const gl = btn.querySelector ? btn.querySelector(".kg-fav-glyph") : null; if (gl) gl.textContent = isFav ? "♡" : "♥"; else btn.textContent = isFav ? T("收藏") : T("已收藏"); }
    toast(isFav ? T("已取消收藏") : T("已收藏"));
  } else { toast(T("操作失败 (HTTP ") + resp.status + ")", false); }
}
// 第260轮：把曲目加入歌单（列出用户歌单供选择）
async function addToPlaylist(trackId) {
  const { resp, body } = await api("/api/music/playlists");
  if (!resp.ok) { toast(T("歌单加载失败"), false); return; }
  const pls = (body.data || []);
  if (!pls.length) { toast(T("还没有歌单，请先到音乐管理页创建"), false); return; }
  const names = pls.map(p => p.name).join("\n");
  /* 批2：原生 prompt 消息=「标题行\n歌单列表」——Dialog.prompt 以 title+label(pre-line) 承接，文本字节不变。 */
  const pick = await Dialog.prompt({ title: T("选择要加入的歌单（输入名称）："), label: names, value: pls[0].name });
  if (pick == null) return;
  const hit = pls.find(p => p.name === pick.trim());
  if (!hit) { toast(T("歌单不存在"), false); return; }
  const r2 = await api("/api/music/playlists/" + hit.id + "/tracks", { method: "POST", body: JSON.stringify({ trackId: trackId }) });
  toast(r2.resp.ok ? T("已加入歌单「") + hit.name + T("」") : T("加入失败 (HTTP ") + r2.resp.status + ")", r2.resp.ok);
  if (r2.resp.ok) loadPlaylistManage();
}

async function uploadMusic() {
  const input = $("musicFile");
  const files = Array.from((input && input.files) || []);
  if (!files.length) { $("musicUpMsg").textContent = T("请先选择音频文件"); return; }
  const artist = $("musicArtist").value.trim();
  const album = $("musicAlbum").value.trim();
  let ok = 0, fail = 0;
  for (let i = 0; i < files.length; i++) {
    const f = files[i];
    $("musicUpMsg").textContent = T("上传中 ") + (i + 1) + "/" + files.length + "：" + f.name;
    try {
      const bytes = new Uint8Array(await f.arrayBuffer());
      const resp = await fetch("/api/music/upload?filename=" + encodeURIComponent(f.name)
        + (artist ? "&artist=" + encodeURIComponent(artist) : "")
        + (album ? "&album=" + encodeURIComponent(album) : ""),
        { method: "POST", headers: { "Content-Type": "application/octet-stream", "Authorization": "Bearer " + token }, body: bytes });
      resp.ok ? ok++ : fail++;
    } catch (e) { fail++; }
  }
  $("musicUpMsg").textContent = T("上传完成：") + ok + T(" 成功") + (fail ? "，" + fail + T(" 失败") : "");
  toast(T("曲目上传完成：") + ok + T(" 个成功"), fail === 0);
  if (ok) { input.value = ""; loadMusic(); }
}

async function scanMusic() {
  $("musicMsg").textContent = T("扫描中…");
  const { resp, body } = await api("/api/music/scan", { method: "POST" });
  if (resp.ok) {
    const added = body.data && body.data.added || 0, refreshed = body.data && body.data.refreshed || 0;
    $("musicMsg").textContent = T("扫描完成：新增 ") + added + T(" / 刷新 ") + refreshed;
    toast(T("音乐库扫描完成：新增 ") + added);
    loadMusic();
  } else {
    $("musicMsg").textContent = T("扫描失败 (HTTP ") + resp.status + ")";
    toast(T("音乐库扫描失败"), false);
  }
}
/* ===== 第235轮：歌单（music 域补 UI；后端 API 早有而界面缺失）===== */
async function createPlaylist() {
  const nameEl = $("playlistName");
  const name = nameEl ? nameEl.value.trim() : "";
  if (!name) { toast(T("请填写歌单名"), false); return; }
  const spEl = $("playlistStorage"), pfEl = $("playlistPrefix");
  const payload = { name };
  if (spEl && spEl.value) payload.storageProfileId = spEl.value;
  if (pfEl && pfEl.value.trim()) payload.storagePrefix = pfEl.value.trim();
  const { resp, body } = await api("/api/music/playlists", { method: "POST", body: JSON.stringify(payload) });
  if (resp.ok) { nameEl.value = ""; if (pfEl) pfEl.value = ""; toast(T("歌单已创建：") + name); loadPlaylistManage(); }
  else toast(T("创建歌单失败：") + (body.message || resp.status), false);
}

async function loadPlaylistManage() {
  const list = $("playlistManageList");
  if (!list) return;
  list.innerHTML = "";
  let res;
  try { res = await api("/api/music/playlists"); }
  /* 批3（反模式清理）：裸 HTML 空态改 EmptyState（DOM 一致 div.empty）；文案键「歌单加载失败」经 T()（en 词典已有键）。 */
  catch (e) { EmptyState.show(list, { kind: "error", text: T("歌单加载失败") }); return; }
  const items = (res.body && (res.body.data || res.body.items)) || [];
  /* 批3（分册1 §3/§6）：手写歌单 cm-row 收编 renderManageRows——行 DOM 一致（div.cm-row > span.cm-name + span.cm-ops）；
   * 「· 已指定存储」徽标为 cm-name 尾部 cat-cnt 节点（extras）；空态走 EmptyState（T("暂无歌单")，en 裸键已补）。 */
  renderManageRows(list, items, {
    label: (p) => p.name || "-",
    extras: (p) => {
      if (!p.storageProfileId) return [];
      const st = document.createElement("span");
      st.className = "cat-cnt"; st.title = "存储配置 ID：" + p.storageProfileId;
      st.textContent = T(" · 已指定存储");
      return [st];
    },
    ops: (p) => [mkGhostSm(T("删除"), () => deletePlaylistUi(p.id, p.name))],
    empty: "暂无歌单"
  });
}

async function deletePlaylistUi(id, name) {
  if (!(await Dialog.confirm({ message: T("确认删除歌单「") + (name || id) + T("」？（曲目不会被删）"), danger: true }))) return;
  const { resp } = await api("/api/music/playlists/" + id, { method: "DELETE" });
  toast(resp.ok ? T("歌单已删除") : T("删除失败"), resp.ok);
  if (resp.ok) loadPlaylistManage();
}

/* ===== fe-batches/music-lyrics 批（2026-12-16）：歌词时间轴面板 + 曲目评分 + 曲目标签 + 元数据完整率 =====
 * 后端契约（plugins/music live）：lyrics GET/PUT/DELETE /api/music/tracks/{id}/lyrics（+POST .../lyrics/upload；
 * 404=无歌词=EmptyState 兜底）；rating GET/PUT（0-5，0=清除）；tags POST/DELETE（MusicTagEndpoints 实测无读面
 * → 盲加+凭名称删除最小形态，读面缺口已回报主会话）；stats GET /api/music/metadata/stats + enrich POST
 * （权限=任何登录用户可见集，无 admin 门槛，MusicMetadataEndpoints 实测）。
 * 全部收编本文件：index.html script 表与 ConsoleResources.ASSETS 均为固定白名单，子模块无从接线（写范围铁律）。
 * 既有逻辑零回归，增量触点仅三处：playTrack 记 musicCurrentId（歌词同步定位）；两处曲目行渲染加「更多 ▾」入口；
 * DOMAIN_STATS.music.extras 加一枚完整率 chip（renderDomainStats 单项失败不阻断）。 */
let musicCurrentId = ""; // 当前播放曲目 id（歌词面板同步高亮仅在该曲目播放时生效）
let lyricSyncId = ""; // 歌词面板归属曲目（空=面板未开）
let lyricLines = []; // [{timeMs, el}]（服务端 lines[] 解析结果）
let lyricOffsetMs = 0; // 校准偏移（正值=歌词延后显示；行命中条件 timeMs+offset<=now）
let lyricActiveIdx = -1;
const LYRICS_FOLLOW_KEY = "hermitix_lyrics_follow";
function musicKtvHooks() { const tr = document.querySelector("#musicTable tr.playing"); return { currentId: musicCurrentId, title: (tr && tr.cells && tr.cells[1] && tr.cells[1].textContent) || "" }; } // KTV 批触点：music-ktv.js 读当前曲目 id+播放行标题（勿重造播放状态）

/* —— 更多入口（曲目行共享）：歌词 / 评分 / 标签 —— */
function openTrackMore(t) {
  const id = t && t.id;
  if (!id) return;
  const title = (t && t.title) || "";
  const body = document.createElement("div");
  const mk = (label, fn) => {
    const row = document.createElement("div");
    row.className = "form-row"; row.style.marginBottom = "6px";
    row.appendChild(mkGhostSm(label, fn));
    body.appendChild(row);
  };
  /* 第280轮·R2 行钮收编：收藏/加入歌单/属性/删除并入本菜单（行保留 播放+更多▾；
     toggleFavorite 传 null——行内收藏钮已随收编移除，菜单态每次开启按 t.favoriteTime 重建）。 */
  mk(t.favoriteTime ? T("取消收藏") : T("收藏"), () => toggleFavorite(id, null, !!t.favoriteTime));
  mk(T("加入歌单"), () => addToPlaylist(id));
  mk(T("属性"), () => openTaxPanel("music", id));
  mk(T("删除"), () => window.__delTrack(id, title));
  mk(T("歌词"), () => openLyrics(id, title));
  mk(T("曲目评分"), () => openRating(id, title));
  mk(T("标签"), () => openTags(id, title));
  Modal.open({ title: title || String(id), bodyEl: body,
    actions: [{ label: T("关闭"), kind: "ghost", onClick: () => Modal.close() }] });
}

/* —— 歌词面板（MUS-15）—— */
function lyricFollowOn() {
  try { return localStorage.getItem(LYRICS_FOLLOW_KEY) !== "0"; } catch (e) { return true; }
}
function lyricTimeUpdate() {
  if (!lyricSyncId || !lyricLines.length || lyricSyncId !== musicCurrentId) return; // 仅本曲目播放时同步
  const pl = $("player");
  if (!pl) return;
  const nowMs = Math.round((Number(pl.currentTime) || 0) * 1000);
  let idx = -1;
  for (let i = 0; i < lyricLines.length; i++) { if (lyricLines[i].timeMs + lyricOffsetMs <= nowMs) idx = i; }
  if (idx === lyricActiveIdx) return;
  const prev = lyricActiveIdx >= 0 ? lyricLines[lyricActiveIdx] : null;
  if (prev && prev.el) { prev.el.style.fontWeight = ""; prev.el.style.color = ""; }
  lyricActiveIdx = idx;
  if (idx < 0) return;
  const el = lyricLines[idx].el;
  el.style.fontWeight = "700"; el.style.color = "var(--color-ink1, #16181d)";
  if (lyricFollowOn() && typeof el.scrollIntoView === "function") {
    try { el.scrollIntoView({ block: "center" }); } catch (e) { /* 无滚动容器时忽略 */ }
  }
}
async function openLyrics(trackId, title) {
  if (HX.musicLyrics && HX.musicLyrics.openLyricsMulti) return HX.musicLyrics.openLyricsMulti(trackId, title); // 媒体域批·歌词 1:N 触点：多版本面板在新文件 music-lyrics.js（本文件 793/800 余量不足；未加载=回退下方旧面板）
  const box = document.createElement("div");
  Modal.open({ title: T("歌词") + (title ? " · " + title : ""), bodyEl: box,
    onClose: () => { lyricSyncId = ""; lyricLines = []; lyricActiveIdx = -1; } });
  const loading = document.createElement("div");
  loading.className = "msg"; loading.textContent = T("加载中…");
  box.appendChild(loading);
  const { resp, body } = await api("/api/music/tracks/" + encodeURIComponent(trackId) + "/lyrics");
  if (resp.status === 404) { // 无歌词=兜底信号：EmptyState + 粘贴/上传/删除动作
    EmptyState.show(box, { text: T("暂无歌词") });
    appendLyricsActions(box, trackId, title, null);
    return;
  }
  if (!resp.ok) {
    box.innerHTML = "";
    failMsg(box, T("歌词加载失败") + " (HTTP " + resp.status + ")", () => openLyrics(trackId, title));
    return;
  }
  renderLyricsPanel(box, trackId, title, body.data || {});
}
function renderLyricsPanel(box, trackId, title, data) {
  box.innerHTML = "";
  const isLrc = (data.format || "lrc") === "lrc";
  const lines = isLrc && Array.isArray(data.lines) ? data.lines : [];
  lyricSyncId = trackId; lyricOffsetMs = Number(data.offsetMs) || 0; lyricLines = []; lyricActiveIdx = -1;
  if (lines.length) {
    const wrap = document.createElement("div");
    wrap.style.cssText = "max-height:46vh;overflow:auto;border:1px solid var(--color-line, #ddd);border-radius:6px;padding:8px 10px";
    lines.forEach(ln => {
      const ms = Number(ln && ln.timeMs) || 0;
      const d = document.createElement("div");
      d.style.cssText = "padding:3px 4px;border-radius:4px;cursor:pointer";
      d.textContent = ln && ln.text != null ? String(ln.text) : "";
      d.title = Math.floor(ms / 60000) + ":" + String(Math.floor((ms % 60000) / 1000)).padStart(2, "0");
      d.onclick = () => { const pl = $("player"); if (pl) pl.currentTime = Math.max(0, (ms + lyricOffsetMs) / 1000); };
      wrap.appendChild(d);
      lyricLines.push({ timeMs: ms, el: d });
    });
    box.appendChild(wrap);
    const fr = document.createElement("label");
    fr.className = "msg"; fr.style.cssText = "display:flex;gap:6px;align-items:center;margin-top:6px";
    const cb = document.createElement("input");
    cb.type = "checkbox"; cb.checked = lyricFollowOn();
    cb.onchange = () => { try { localStorage.setItem(LYRICS_FOLLOW_KEY, cb.checked ? "1" : "0"); } catch (e) { /* 忽略 */ } };
    fr.appendChild(cb); fr.appendChild(document.createTextNode(T("跟随滚动")));
    box.appendChild(fr);
    box.appendChild(buildLyricOffsetRow(trackId));
    const pl = $("player");
    if (pl) pl.addEventListener("timeupdate", lyricTimeUpdate);
  } else {
    const pre = document.createElement("pre");
    pre.style.cssText = "white-space:pre-wrap;max-height:46vh;overflow:auto;margin:0";
    pre.textContent = data.lyrics != null ? String(data.lyrics) : "";
    box.appendChild(pre);
  }
  appendLyricsActions(box, trackId, title, data);
}
function buildLyricOffsetRow(trackId) {
  const row = document.createElement("div");
  row.className = "form-row"; row.style.cssText = "margin-top:6px;gap:8px;align-items:center";
  const lab = document.createElement("span");
  lab.className = "msg"; lab.textContent = T("校准偏移"); lab.title = T("正值=歌词延后显示");
  const rng = document.createElement("input");
  rng.type = "range"; rng.min = "-3600000"; rng.max = "3600000"; rng.step = "100";
  rng.value = String(lyricOffsetMs); rng.style.flex = "1";
  const num = document.createElement("input");
  num.type = "number"; num.min = "-3600000"; num.max = "3600000"; num.step = "10";
  num.value = String(lyricOffsetMs); num.style.width = "110px";
  num.setAttribute("aria-label", T("校准偏移") + " ms");
  const val = document.createElement("span");
  val.className = "msg"; val.textContent = lyricOffsetMs + " ms";
  const apply = async (v) => {
    const n = Math.max(-3600000, Math.min(3600000, Math.round(Number(v) || 0)));
    const { resp, body } = await api("/api/music/tracks/" + encodeURIComponent(trackId) + "/lyrics", { method: "PUT", body: JSON.stringify({ offsetMs: n }) });
    if (!resp.ok) { toast(T("操作失败 (HTTP ") + resp.status + ")", false); return; }
    const d = (body && body.data) || {};
    lyricOffsetMs = d.offsetMs != null ? Number(d.offsetMs) || 0 : n;
    rng.value = String(lyricOffsetMs); num.value = String(lyricOffsetMs); val.textContent = lyricOffsetMs + " ms";
    lyricActiveIdx = -1; lyricTimeUpdate();
  };
  rng.onchange = () => apply(rng.value);
  num.onchange = () => apply(num.value);
  row.appendChild(lab); row.appendChild(rng); row.appendChild(num); row.appendChild(val);
  return row;
}
function appendLyricsActions(box, trackId, title, data) {
  const row = document.createElement("div");
  row.className = "form-row"; row.style.cssText = "margin-top:8px;gap:6px";
  row.appendChild(mkGhostSm(T("粘贴歌词"), () => openLyricsEdit(trackId, title, data)));
  row.appendChild(mkGhostSm(T("上传歌词"), () => pickLyricsFile(trackId, title)));
  row.appendChild(mkGhostSm(T("删除歌词"), () => deleteLyricsUi(trackId, title)));
  row.appendChild(mkGhostSm(T("KTV 模式"), () => { if (HX.musicKtv) HX.musicKtv.openKtv(trackId, title); else toast(T("歌词加载失败"), false); })); // KTV 批触点：music-ktv.js 未加载（理论不可达，白名单有测试守卫）=错误提示，不静默
  box.appendChild(row);
}
function openLyricsEdit(trackId, title, data) {
  const body = document.createElement("div");
  const ta = document.createElement("textarea");
  ta.rows = 12; ta.style.width = "100%";
  ta.value = data && data.lyrics != null ? String(data.lyrics) : "";
  ta.setAttribute("aria-label", T("歌词"));
  body.appendChild(ta);
  Modal.open({ title: T("粘贴歌词"), bodyEl: body, actions: [
    { label: T("保存"), onClick: async () => {
      const payload = { content: ta.value };
      if (data && data.format === "plain") payload.format = "plain";
      const { resp, body: b2 } = await api("/api/music/tracks/" + encodeURIComponent(trackId) + "/lyrics", { method: "PUT", body: JSON.stringify(payload) });
      if (resp.ok) { toast(T("歌词已保存")); openLyrics(trackId, title); }
      else { const em = (b2 && b2.message) || ""; toast((em ? em + " " : "") + T("操作失败 (HTTP ") + resp.status + ")", false); }
    } },
    { label: T("取消"), kind: "ghost", onClick: () => Modal.close() } ] });
}
function pickLyricsFile(trackId, title) {
  const input = document.createElement("input");
  input.type = "file"; input.accept = ".lrc,.txt"; input.style.display = "none";
  document.body.appendChild(input);
  input.onchange = async () => {
    const f = input.files && input.files[0];
    if (f) {
      try {
        const bytes = new Uint8Array(await f.arrayBuffer());
        const resp = await fetch("/api/music/tracks/" + encodeURIComponent(trackId) + "/lyrics/upload?filename=" + encodeURIComponent(f.name),
          { method: "POST", headers: { "Content-Type": "application/octet-stream", "Authorization": "Bearer " + token }, body: bytes });
        if (resp.ok) { toast(T("歌词已保存")); openLyrics(trackId, title); }
        else toast(T("操作失败 (HTTP ") + resp.status + ")", false);
      } catch (e) { toast(T("操作失败"), false); }
    }
    input.remove();
  };
  input.click();
}
async function deleteLyricsUi(trackId, title) {
  if (!(await Dialog.confirm({ message: T("确认删除该曲目的歌词？"), danger: true }))) return;
  const { resp } = await api("/api/music/tracks/" + encodeURIComponent(trackId) + "/lyrics", { method: "DELETE" });
  toast(resp.ok ? T("歌词已删除") : T("操作失败 (HTTP ") + resp.status + ")", resp.ok);
  if (resp.ok) openLyrics(trackId, title);
}

/* —— 曲目评分（MUS-04）：PUT 即存；0=清除（删行幂等）—— */
async function openRating(trackId, title) {
  const box = document.createElement("div");
  Modal.open({ title: T("曲目评分") + (title ? " · " + title : ""), bodyEl: box });
  const loading = document.createElement("div");
  loading.className = "msg"; loading.textContent = T("加载中…");
  box.appendChild(loading);
  const { resp, body } = await api("/api/music/tracks/" + encodeURIComponent(trackId) + "/rating");
  if (!resp.ok) {
    box.innerHTML = "";
    failMsg(box, T("操作失败 (HTTP ") + resp.status + ")", () => openRating(trackId, title));
    return;
  }
  renderRatingBox(box, trackId, title, Number((body.data || {}).rating) || 0);
}
function renderRatingBox(box, trackId, title, rating) {
  box.innerHTML = "";
  const stars = document.createElement("div");
  stars.style.cssText = "display:flex;gap:4px;align-items:center;flex-wrap:wrap";
  for (let k = 1; k <= 5; k++) {
    const b = document.createElement("button");
    b.type = "button"; b.className = "btn ghost btn-sm";
    b.style.cssText = "font-size:18px;line-height:1.2;padding:2px 7px";
    b.textContent = k <= rating ? "★" : "☆"; b.title = k + "/5";
    b.onclick = () => setRating(trackId, title, k, box);
    stars.appendChild(b);
  }
  const val = document.createElement("span");
  val.className = "msg"; val.textContent = rating > 0 ? rating + "/5" : T("未评分");
  stars.appendChild(val);
  box.appendChild(stars);
  const clr = mkGhostSm(T("清除评分"), () => setRating(trackId, title, 0, box));
  clr.style.marginTop = "8px";
  box.appendChild(clr);
}
async function setRating(trackId, title, rating, box) {
  const { resp, body } = await api("/api/music/tracks/" + encodeURIComponent(trackId) + "/rating", { method: "PUT", body: JSON.stringify({ rating: rating }) });
  if (!resp.ok) { toast(T("操作失败 (HTTP ") + resp.status + ")", false); return; }
  renderRatingBox(box, trackId, title, Number((body.data || {}).rating) || 0);
}

/* —— 曲目标签（T-MUS-05 最小形态）：契约无读面（无 GET 列表/无 Track.tags 字段）→ 盲加+凭名称删除 —— */
function openTags(trackId, title) {
  const box = document.createElement("div");
  const note = document.createElement("div");
  note.className = "msg"; note.style.marginBottom = "8px";
  note.textContent = T("契约未提供标签列表读取面：添加后需凭名称删除");
  box.appendChild(note);
  const mkRow = (btnLabel, onGo) => {
    const row = document.createElement("div");
    row.className = "form-row"; row.style.cssText = "gap:6px;margin-bottom:8px";
    const inp = document.createElement("input");
    inp.type = "text"; inp.maxLength = 64; inp.style.width = "220px";
    inp.setAttribute("aria-label", T("标签"));
    const btn = mkGhostSm(btnLabel, () => onGo(inp));
    inp.addEventListener("keydown", ev => { if (ev.key === "Enter") { ev.preventDefault(); btn.click(); } });
    row.appendChild(inp); row.appendChild(btn);
    box.appendChild(row);
    return inp;
  };
  mkRow(T("添加"), async (inp) => {
    const tag = (inp.value || "").trim();
    if (!tag) { toast(T("标签不能为空"), false); return; }
    const { resp, body } = await api("/api/music/tracks/" + encodeURIComponent(trackId) + "/tags", { method: "POST", body: JSON.stringify({ tag: tag }) });
    if (resp.ok) { toast(T("已新增：") + tag); inp.value = ""; }
    else { const em = (body && body.message) || ""; toast((em ? em + " " : "") + T("操作失败 (HTTP ") + resp.status + ")", false); }
  });
  mkRow(T("删除"), async (inp) => {
    const tag = (inp.value || "").trim();
    if (!tag) { toast(T("标签不能为空"), false); return; }
    const { resp } = await api("/api/music/tracks/" + encodeURIComponent(trackId) + "/tags?tag=" + encodeURIComponent(tag), { method: "DELETE" });
    if (resp.ok) { toast(T("已删除：") + tag); inp.value = ""; }
    else toast(T("操作失败 (HTTP ") + resp.status + ")", false);
  });
  Modal.open({ title: T("标签") + (title ? " · " + title : ""), bodyEl: box,
    actions: [{ label: T("关闭"), kind: "ghost", onClick: () => Modal.close() }] });
}

/* —— 元数据完整率（MUS-02）：统计条 chip + 管理页卡（含补全时长运维入口）—— */
function metaRatePct(r) { return (Math.round((Number(r) || 0) * 1000) / 10) + "%"; }
if (DOMAIN_STATS && DOMAIN_STATS.music && !DOMAIN_STATS.music.metaChipAdded) {
  DOMAIN_STATS.music.metaChipAdded = true;
  DOMAIN_STATS.music.extras.push({ label: T("完整率"), load: async () => {
    const { resp, body } = await api("/api/music/metadata/stats");
    if (!resp.ok) return null;
    const tr = (body.data || {}).tracks;
    if (!tr || tr.total == null) return null;
    return metaRatePct(tr.headlineRate);
  } });
}
function loadMusicMetaCard() {
  const panel = $("musicManage");
  const grid = panel && panel.querySelector ? panel.querySelector(".grid2") : null;
  if (!grid) return;
  let card = $("musicMetaCard");
  if (!card) {
    card = document.createElement("div");
    card.className = "card"; card.id = "musicMetaCard";
    if (grid.insertBefore) grid.insertBefore(card, grid.firstChild); else grid.appendChild(card);
  }
  card.innerHTML = "";
  const h = document.createElement("h2"); h.textContent = T("元数据完整率");
  card.appendChild(h);
  const bodyBox = document.createElement("div");
  card.appendChild(bodyBox);
  const btn = mkGhostSm(T("补全时长"), async () => { btn.disabled = true; await enrichMusicDurations(); btn.disabled = false; });
  btn.style.marginTop = "8px";
  card.appendChild(btn);
  (async () => {
    const { resp, body } = await api("/api/music/metadata/stats");
    if (!resp.ok) {
      bodyBox.innerHTML = "";
      const em = document.createElement("div");
      em.className = "msg"; em.textContent = T("完整率统计加载失败") + " (HTTP " + resp.status + ")";
      bodyBox.appendChild(em);
      return;
    }
    const d = (body && body.data) || {};
    const tr = d.tracks || {};
    const fields = tr.fields || {};
    const total = tr.total != null ? Number(tr.total) || 0 : 0;
    bodyBox.innerHTML = "";
    const head = document.createElement("div");
    head.style.cssText = "font-weight:600;margin:4px 0";
    head.textContent = T("完整率") + " " + metaRatePct(tr.headlineRate) + "（" + T("曲目") + " " + total + "）";
    bodyBox.appendChild(head);
    [["title", T("标题")], ["album", T("专辑")], ["artist", T("艺术家")], ["trackNo", T("曲目号")],
     ["format", T("格式")], ["fileSize", T("文件大小")], ["duration", T("时长")]].forEach(pair => {
      const f = fields[pair[0]] || {};
      const row = document.createElement("div");
      row.className = "msg";
      row.textContent = pair[1] + " " + (f.filled != null ? Number(f.filled) || 0 : 0) + "/" + total + " · " + metaRatePct(f.rate);
      bodyBox.appendChild(row);
    });
  })();
}
async function enrichMusicDurations() {
  const { resp, body } = await api("/api/music/metadata/enrich", { method: "POST", body: JSON.stringify({ limit: 20 }) });
  if (!resp.ok) { toast(T("操作失败 (HTTP ") + resp.status + ")", false); return; }
  const d = (body && body.data) || {};
  const scanned = d.scanned != null ? Number(d.scanned) || 0 : 0;
  const updated = d.updated != null ? Number(d.updated) || 0 : 0;
  const failed = d.failed != null ? Number(d.failed) || 0 : 0;
  toast(T("时长补全完成") + "：" + updated + "/" + scanned + (failed ? T("，失败 ") + failed : ""), failed === 0);
  loadMusicMetaCard();
}

  HX.music = Object.assign(HX.music || {}, {
    loadArtists, toggleArtistAlbums, scopeAlbumTracks, renderMusicRows,
    musicScopeAll, loadTrackManage, musicSub, musicFacet, loadMusic,
    loadMusicFacets, renderMusicFacetManage, createMusicDimension, musicQueueOpen,
    musicQueueRender, musicQueuePrev, musicQueueNext, highlightTrackRow,
    playTrack, toggleFavorite, addToPlaylist, uploadMusic,
    scanMusic, createPlaylist, loadPlaylistManage, deletePlaylistUi,
    musicPager,
    openTrackMore, openLyrics, openRating, openTags, musicKtvHooks,
    loadMusicMetaCard, enrichMusicDurations,
    /* 第278轮：平铺切换重载判专辑 scope（musicScope 闭包态；js/view-mode.js RELOAD.music 消费） */
    musicScopeGet: () => musicScope,
  });
})();
