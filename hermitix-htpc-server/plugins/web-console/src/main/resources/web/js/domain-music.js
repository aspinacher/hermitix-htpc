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
     * DOM 一致（tr>td.empty[colspan=5]）；文案键「专辑曲目加载失败」已补 en 裸键；状态码拼接格式不变。 */
    tbody.innerHTML = "";
    const trErr = document.createElement("tr");
    const tdErr = document.createElement("td");
    tdErr.setAttribute("colspan", "5");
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
  items.forEach(t => {
    const tr = document.createElement("tr");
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
    items.forEach(t => {
      const tr = document.createElement("tr");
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
      // 第260轮·功能缺口：后端有 favorites / playlist-tracks 端点，前端从未接入口，
      // 而管理页文案却写「在浏览页把曲目加入歌单」——承诺了却做不到。补齐。
      // 初始态来自列表的 favoriteTime（null=未收藏）
      const fav = mkGhostSm(T("收藏"), () => toggleFavorite(t.id, fav));
      if (t.favoriteTime) { fav.setAttribute("data-fav", "1"); fav.textContent = T("已收藏"); }
      tdOp.appendChild(fav);
      const plBtn = mkGhostSm(T("加入歌单 ▾"), () => addToPlaylist(t.id));
      tdOp.appendChild(plBtn);
      tdOp.appendChild(mkGhostSm(T("属性 ▾"), () => openTaxPanel("music", t.id)));
    const mdel = mkGhostSm(T("删除"), () => window.__delTrack(t.id, t.title));
    mdel.style.marginLeft = "6px";
    tdOp.appendChild(mdel);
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
  onShow: (key) => { if (key === "manage") { fillStorageSelect("playlistStorage"); loadPlaylistManage(); loadTrackManage(); } }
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
async function playTrack(id, quiet) {
  const { resp, body } = await api("/api/music/track/" + id + "/stream");
  if (resp.ok && body.data && body.data.url) {
    $("player").src = body.data.url;
    $("player").play();
    const bar = $("musicPlayerBar");
    if (bar) bar.classList.remove("hide");
    $("musicMsg").textContent = "";
    musicQueueIdx = musicQueueIds.indexOf(id);
    musicQueueRender();
    if (!quiet) highlightTrackRow(id);
  } else {
    $("musicMsg").textContent = T("取播放地址失败 (HTTP ") + resp.status + ")";
  }
}
// 第260轮：收藏/取消收藏（后端 POST/DELETE /api/music/favorites，参数 trackId）
async function toggleFavorite(trackId, btn) {
  const isFav = btn && btn.getAttribute("data-fav") === "1";
  const { resp } = isFav
    ? await api("/api/music/favorites/" + encodeURIComponent(trackId), { method: "DELETE" })
    : await api("/api/music/favorites", { method: "POST", body: JSON.stringify({ trackId: trackId }) });
  if (resp.ok) {
    if (btn) { btn.setAttribute("data-fav", isFav ? "0" : "1"); btn.textContent = isFav ? T("收藏") : T("已收藏"); }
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

  HX.music = Object.assign(HX.music || {}, {
    loadArtists, toggleArtistAlbums, scopeAlbumTracks, renderMusicRows,
    musicScopeAll, loadTrackManage, musicSub, musicFacet, loadMusic,
    loadMusicFacets, renderMusicFacetManage, createMusicDimension, musicQueueOpen,
    musicQueueRender, musicQueuePrev, musicQueueNext, highlightTrackRow,
    playTrack, toggleFavorite, addToPlaylist, uploadMusic,
    scanMusic, createPlaylist, loadPlaylistManage, deletePlaylistUi,
    musicPager,
  });
})();
