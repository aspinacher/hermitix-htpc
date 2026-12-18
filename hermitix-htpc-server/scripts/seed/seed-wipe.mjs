// seed/seed-wipe.mjs — wipe（逐域分页删净 SEED- 项 + 零残留验证）与播后计数验证表。
// 删除顺序纪律：先删引用方/子项再删被引用方；软删域（vision/docs）删后须再清回收站。
// 披露：vision 回收站 DTO 无名称字段——回收站内 SEED- 照片以 state 文件 trashedPhotoIds 为识别依据。
import { isSeed } from "./seed-domains.mjs";
import { trackSpec } from "./seed-plan.mjs";

const tryDel = async (api, path, log, what) => {
  try { await api.del(path); return true; }
  catch (err) { if (err.status === 404) return false; log("wipe", "  删除失败（继续）" + what + ": HTTP " + err.status + " " + path); return false; }
};

/** 存储对象硬清理（admin FM API：softDelete→purge confirmed）。
 *  背景：music 曲目删除/书籍删除均不清 S3 对象（产品既有行为）——残留对象会在下次扫描复活成重复曲目，
 *  故 wipe 必须连对象删净。非 admin 运行 → 403 记录披露不阻断。 */
const deleteObjectHard = async (api, key, log, what) => {
  if (!key) return false;
  try {
    const r = await api.del("/api/file/object", { key });
    const recycleId = r && (r.id || r.recycleId);
    if (recycleId) await api.post("/api/file/purge", { recycleId, confirmed: true });
    return true;
  } catch (err) {
    log("wipe", "  对象清理失败（披露·不阻断）" + what + " " + key + ": HTTP " + err.status);
    return false;
  }
};

export async function wipeAll(api, state, log) {
  // ---------- vision ----------
  let photos = await api.listAll("/api/vision/photos", { limit: 500 });
  let seedPhotos = photos.filter((p) => isSeed(p.objectKey) || /SEED-/.test(p.objectKey || ""));
  for (const p of seedPhotos) await tryDel(api, "/api/vision/photo/" + encodeURIComponent(p.id), log, "照片 " + p.id);
  log("wipe", "vision: 软删 SEED- 照片 " + seedPhotos.length + " 张");
  const trashedState = [...((state.domains.vision && state.domains.vision.trashedPhotoIds) || [])];
  let trashedList = await api.listAll("/api/vision/trash", { limit: 500 });
  const trashedItems = trashedList.items || (Array.isArray(trashedList) ? trashedList : []);
  // 第297轮修订：回收站 DTO 自 296 批起带 name 字段——按名识别 SEED- 彻底删（state 口径只覆盖当轮记录，
  // 历轮残留 SEED 回收站项曾漏清→140 条旧世代残留实证）；state 记录照删（兜底无 name 的形态）。
  const purgeIds = new Set(trashedState);
  for (const t of trashedItems) if (isSeed(t.name) && t.photoId) purgeIds.add(String(t.photoId));
  let purged = 0;
  for (const id of purgeIds) {
    if (await tryDel(api, "/api/vision/trash/" + encodeURIComponent(id), log, "回收站照片 " + id)) purged++;
  }
  // 分类（先于相册）：逐相册列分类删 SEED-；再扫用户级分类面
  const albums0 = await api.listAll("/api/vision/albums", { limit: 500 });
  let catCount = 0;
  for (const a of albums0) {
    const cats = await api.get("/api/vision/albums/" + encodeURIComponent(a.id) + "/categories");
    const catList = Array.isArray(cats) ? cats : (cats && cats.items) || [];
    for (const c of catList.filter((c) => isSeed(c.name))) { if (await tryDel(api, "/api/vision/categories/" + encodeURIComponent(c.id), log, "相册分类 " + c.name)) catCount++; }
  }
  try {
    const userCats = await api.get("/api/vision/categories");
    const ul = Array.isArray(userCats) ? userCats : (userCats && userCats.items) || [];
    for (const c of ul.filter((c) => isSeed(c.name))) { if (await tryDel(api, "/api/vision/categories/" + encodeURIComponent(c.id), log, "用户分类 " + c.name)) catCount++; }
  } catch (err) { log("wipe", "  用户分类面读取失败（跳过）: HTTP " + err.status); }
  let albCount = 0;
  for (const a of albums0.filter((a) => isSeed(a.name))) { if (await tryDel(api, "/api/vision/albums/" + encodeURIComponent(a.id), log, "相册 " + a.name)) albCount++; }
  log("wipe", "vision: 分类 " + catCount + "，相册 " + albCount + "，回收站彻底删 " + purged);

  // ---------- music ----------
  const pls = await api.listAll("/api/music/playlists", { limit: 500 });
  let plCount = 0;
  for (const p of pls.filter((p) => isSeed(p.name))) { if (await tryDel(api, "/api/music/playlists/" + encodeURIComponent(p.id), log, "歌单 " + p.name)) plCount++; }
  let tracks = await api.listAll("/api/music/tracks", { limit: 500 });
  const seedTrackRows = tracks.filter((t) => isSeed(t.title));
  let trCount = 0;
  const trackObjKeys = [];
  for (const t of seedTrackRows) {
    if (t.objectKey) trackObjKeys.push(t.objectKey);
    if (await tryDel(api, "/api/music/tracks/" + encodeURIComponent(t.id), log, "曲目 " + t.title)) trCount++;
  }
  let trackObjCleaned = 0;
  for (const k of trackObjKeys) { if (await deleteObjectHard(api, k, log, "music对象")) trackObjCleaned++; }
  log("wipe", "music: 歌单 " + plCount + "，曲目 " + trCount + "（收藏/歌词/评分随行级联），对象清理 " + trackObjCleaned + "/" + trackObjKeys.length);

  // ---------- books ----------
  let books = await api.listAll("/api/books", { limit: 500 });
  const bookItems = books.items || (Array.isArray(books) ? books : []);
  let bkCount = 0;
  const bookObjKeys = [];
  for (const b of bookItems.filter((b) => isSeed(b.title))) {
    if (b.objectKey) bookObjKeys.push(b.objectKey);
    if (await tryDel(api, "/api/books/" + encodeURIComponent(b.id), log, "书 " + b.title)) bkCount++;
  }
  let bookObjCleaned = 0;
  for (const k of bookObjKeys) { if (await deleteObjectHard(api, k, log, "book对象")) bookObjCleaned++; }
  log("wipe", "books: 对象清理 " + bookObjCleaned + "/" + bookObjKeys.length);
  const tree = await api.get("/api/books/categories/tree");
  const treeList = Array.isArray(tree) ? tree : (tree && tree.items) || [];
  let bcatCount = 0;
  for (const c of treeList.filter((c) => isSeed(c.name))) { if (await tryDel(api, "/api/books/categories/tree/" + encodeURIComponent(c.id), log, "书分类 " + c.name)) bcatCount++; }
  log("wipe", "books: 书 " + bkCount + "，分类 " + bcatCount);

  // ---------- docs ----------
  let docs = await api.listAll("/api/docs", { limit: 500 });
  const docItems = docs.items || (Array.isArray(docs) ? docs : []);
  let dcCount = 0;
  for (const d of docItems.filter((d) => isSeed(d.title))) { if (await tryDel(api, "/api/docs/" + encodeURIComponent(d.id), log, "文档 " + d.title)) dcCount++; }
  const dtrash = await api.listAll("/api/docs/trash", { limit: 500 });
  const dtrashItems = dtrash.items || (Array.isArray(dtrash) ? dtrash : []);
  let dpCount = 0;
  for (const t of dtrashItems.filter((t) => isSeed(t.title))) { if (await tryDel(api, "/api/docs/trash/" + encodeURIComponent(t.id), log, "回收站文档 " + t.title)) dpCount++; }
  const dtags = await api.get("/api/docs/tags/tree");
  const dtagList = Array.isArray(dtags) ? dtags : (dtags && dtags.items) || [];
  let dtCount = 0;
  for (const t of dtagList.filter((t) => isSeed(t.name))) { if (await tryDel(api, "/api/docs/tags/tree/" + encodeURIComponent(t.id), log, "标签 " + t.name)) dtCount++; }
  log("wipe", "docs: 软删 " + dcCount + "，回收站彻底删 " + dpCount + "，标签 " + dtCount);

  // ---------- media ----------
  let items = await api.listAll("/api/media", { pageParam: "page", limit: 500, itemsOf: (d) => (d && d.items) || [] });
  const titleOf = (x) => x.titleRaw || x.title || "";
  let mdCount = 0;
  for (const it of items.filter((x) => isSeed(titleOf(x)))) { if (await tryDel(api, "/api/media/" + encodeURIComponent(it.id) + "?purge_object=true", log, "媒体 " + titleOf(it))) mdCount++; }
  const mcat = await api.get("/api/categories");
  const mcatList = Array.isArray(mcat) ? mcat : (mcat && mcat.items) || [];
  let mcatCount = 0;
  for (const c of mcatList.filter((c) => isSeed(c.name))) { if (await tryDel(api, "/api/categories/" + encodeURIComponent(c.id), log, "媒体分类 " + c.name)) mcatCount++; }
  log("wipe", "media: 条目 " + mdCount + "（purge_object=真删对象），分类 " + mcatCount);

  // ---------- learn ----------
  const decks = await api.get("/api/learn/decks");
  const deckList = Array.isArray(decks) ? decks : (decks && decks.items) || [];
  let dkCount = 0;
  for (const dk of deckList.filter((dk) => isSeed(dk.name))) { if (await tryDel(api, "/api/learn/decks/" + encodeURIComponent(dk.id), log, "卡组 " + dk.name)) dkCount++; }
  const courses = await api.listAll("/api/learn/courses", { limit: 100 });
  const courseList = courses.items || (Array.isArray(courses) ? courses : []);
  let asgTotal = 0, crsTotal = 0;
  for (const cr of courseList.filter((c) => isSeed(c.title))) {
    try {
      const r = await api.get("/api/learn/assignments", { courseId: cr.id });
      const asgs = (r && (r.items || (Array.isArray(r) ? r : r.data))) || [];
      for (const a of (Array.isArray(asgs) ? asgs : []).filter((a) => isSeed(a.title))) {
        if (await tryDel(api, "/api/learn/assignments/" + encodeURIComponent(a.id), log, "作业 " + a.title)) asgTotal++;
      }
    } catch (err) { log("wipe", "  作业列表失败: HTTP " + err.status); }
  }
  for (const cr of courseList.filter((c) => isSeed(c.title))) {
    if (await tryDel(api, "/api/learn/courses/" + encodeURIComponent(cr.id), log, "课程 " + cr.title)) crsTotal++;
  }
  log("wipe", "learn: 卡组 " + dkCount + "（卡片级联），作业 " + asgTotal + "，课程 " + crsTotal + "（软删）");
  // state 归零（wipe 语义：下次播种按全量目标）
  state.domains = {};
}

/* ================= 验证 ================= */

/** wipe 后零残留验证：返回残留明细（空=干净）。 */
export async function verifyZero(api, log) {
  const residues = [];
  const photos = await api.listAll("/api/vision/photos", { limit: 500 });
  if (photos.some((p) => /SEED-/.test(p.objectKey || ""))) residues.push("vision.photos");
  const albums = await api.listAll("/api/vision/albums", { limit: 500 });
  if (albums.some((a) => isSeed(a.name))) residues.push("vision.albums");
  for (const a of albums) {
    try {
      const cats = await api.get("/api/vision/albums/" + encodeURIComponent(a.id) + "/categories");
      const cl = Array.isArray(cats) ? cats : (cats && cats.items) || [];
      if (cl.some((c) => isSeed(c.name))) residues.push("vision.categories(album " + a.id + ")");
    } catch (e) { /* 相册已删 */ }
  }
  const tracks = await api.listAll("/api/music/tracks", { limit: 500 });
  if (tracks.some((t) => isSeed(t.title))) residues.push("music.tracks");
  const pls = await api.listAll("/api/music/playlists", { limit: 500 });
  if (pls.some((p) => isSeed(p.name))) residues.push("music.playlists");
  const artists = await api.listAll("/api/music/artists", { limit: 500 });
  if (artists.some((a) => isSeed(a.name))) residues.push("music.artists");
  const books = await api.listAll("/api/books", { limit: 500 });
  const bookItems = books.items || (Array.isArray(books) ? books : []);
  if (bookItems.some((b) => isSeed(b.title))) residues.push("books");
  const btree = await api.get("/api/books/categories/tree");
  const btList = Array.isArray(btree) ? btree : (btree && btree.items) || [];
  if (btList.some((c) => isSeed(c.name))) residues.push("books.categories");
  const docs = await api.listAll("/api/docs", { limit: 500 });
  const docItems = docs.items || (Array.isArray(docs) ? docs : []);
  if (docItems.some((d) => isSeed(d.title))) residues.push("docs");
  const dtrash = await api.listAll("/api/docs/trash", { limit: 500 });
  const dtItems = dtrash.items || (Array.isArray(dtrash) ? dtrash : []);
  if (dtItems.some((t) => isSeed(t.title))) residues.push("docs.trash");
  const dtags = await api.get("/api/docs/tags/tree");
  const dtList = Array.isArray(dtags) ? dtags : (dtags && dtags.items) || [];
  if (dtList.some((t) => isSeed(t.name))) residues.push("docs.tags");
  const media = await api.listAll("/api/media", { pageParam: "page", limit: 500, itemsOf: (d) => (d && d.items) || [] });
  if (media.some((x) => isSeed(x.titleRaw || x.title))) residues.push("media");
  const mcat = await api.get("/api/categories");
  const mcatList = Array.isArray(mcat) ? mcat : (mcat && mcat.items) || [];
  if (mcatList.some((c) => isSeed(c.name))) residues.push("media.categories");
  const decks = await api.get("/api/learn/decks");
  const deckList = Array.isArray(decks) ? decks : (decks && decks.items) || [];
  if (deckList.some((dk) => isSeed(dk.name))) residues.push("learn.decks");
  const courses = await api.listAll("/api/learn/courses", { limit: 100 });
  const courseList = courses.items || (Array.isArray(courses) ? courses : []);
  if (courseList.some((c) => isSeed(c.title))) residues.push("learn.courses");
  log("verify", residues.length ? "零残留验证 FAIL：" + residues.join(", ") : "零残留验证 OK（六域全部无 SEED- 残留）");
  return residues;
}

/** 播后计数验证表：域→目标→实有（含关系面抽查）。返回行数组。 */
export async function verifyAll(api, plan, state, log) {
  const rows = [];
  const row = (domain, item, target, actual, okOverride) => {
    const ok = okOverride != null ? okOverride : actual === target;
    rows.push({ domain, item, target, actual, ok });
  };
  // vision
  const photos = await api.listAll("/api/vision/photos", { limit: 500 });
  const seedPhotos = photos.filter((p) => /SEED-/.test(p.objectKey || ""));
  const trashedState = ((state.domains.vision && state.domains.vision.trashedPhotoIds) || []);
  const trash = await api.listAll("/api/vision/trash", { limit: 500 });
  const trashItems = (trash.items || (Array.isArray(trash) ? trash : [])).filter((t) => trashedState.includes(t.photoId));
  const albums = await api.listAll("/api/vision/albums", { limit: 500 });
  const seedAlbums = albums.filter((a) => isSeed(a.name));
  let seedCats = 0, catsWithPhotos = 0;
  for (const a of seedAlbums) {
    try {
      const cats = await api.get("/api/vision/albums/" + encodeURIComponent(a.id) + "/categories");
      const cl = Array.isArray(cats) ? cats : (cats && cats.items) || [];
      const sc = cl.filter((c) => isSeed(c.name));
      seedCats += sc.length;
      for (const c of sc) {
        try {
          const cp = await api.get("/api/vision/photos", { limit: 1, categoryId: c.id });
          const cpl = cp.items || [];
          if (cpl.length > 0) catsWithPhotos++;
        } catch (e) { /* 过滤参数差异忽略 */ }
      }
    } catch (e) { /* ignore */ }
  }
  row("vision", "照片(时间线)", plan.photos - plan.photosInTrash, seedPhotos.length);
  row("vision", "照片(回收站)", plan.photosInTrash, trashItems.length);
  row("vision", "相册", plan.albums, seedAlbums.length);
  row("vision", "相册分类", plan.albums * plan.categoriesPerAlbum, seedCats);
  row("vision", "分类挂照片(抽查>0)", 1, catsWithPhotos > 0 ? 1 : 0);
  // music
  const tracks = await api.listAll("/api/music/tracks", { limit: 500 });
  const seedTracks = tracks.filter((t) => isSeed(t.title));
  const artists = await api.listAll("/api/music/artists", { limit: 500 });
  const seedArtists = artists.filter((a) => isSeed(a.name));
  const pls = await api.listAll("/api/music/playlists", { limit: 500 });
  const seedPls = pls.filter((p) => isSeed(p.name));
  const favs = await api.get("/api/music/favorites");
  const favList = Array.isArray(favs) ? favs : (favs && favs.items) || [];
  const seedFavs = favList.filter((f) => {
    // favorites 端点直接返回曲目对象（title=曲目名）；兼容 trackId 形态
    const id = f.trackId || (f.track && f.track.id);
    const t = seedTracks.find((x) => x.id === id);
    return !!t || isSeed(f.title);
  });
  let lyricsCount = 0;
  for (let i = 0; i < Math.min(plan.lyricsFiles, seedTracks.length); i++) {
    try {
      const r = await api.raw("GET", "/api/music/tracks/" + encodeURIComponent(seedTracks[i].id) + "/lyrics");
      if (r.status === 200 && r.data) lyricsCount++;
    } catch (e) { /* ignore */ }
  }
  const expectedArtists = new Set(Array.from({ length: plan.musicTracks }, (_, i) => trackSpec(i, plan).artist)).size;
  row("music", "曲目", plan.musicTracks, seedTracks.length);
  row("music", "艺术家", Math.min(plan.musicArtists, expectedArtists), seedArtists.length);
  row("music", "歌单", plan.playlists, seedPls.length);
  row("music", "收藏", plan.favorites, seedFavs.length);
  row("music", "歌词", plan.lyricsFiles, lyricsCount);
  // books
  const books = await api.listAll("/api/books", { limit: 500 });
  const bookItems = books.items || (Array.isArray(books) ? books : []);
  const seedBooks = bookItems.filter((b) => isSeed(b.title));
  const btree = await api.get("/api/books/categories/tree");
  const btList = Array.isArray(btree) ? btree : (btree && btree.items) || [];
  const seedBCats = btList.filter((c) => isSeed(c.name));
  let linkedBooks = 0;
  for (const b of seedBooks.slice(0, 3)) {
    try {
      const lc = await api.get("/api/books/" + encodeURIComponent(b.id) + "/categories");
      const lcl = Array.isArray(lc) ? lc : (lc && lc.items) || [];
      if (lcl.length > 0) linkedBooks++;
    } catch (e) { /* ignore */ }
  }
  row("books", "书籍", plan.books, seedBooks.length);
  row("books", "分类", plan.bookCategories, seedBCats.length);
  row("books", "分类挂接(抽3本>0)", Math.min(3, seedBooks.length), linkedBooks);
  // docs
  const docs = await api.listAll("/api/docs", { limit: 500 });
  const docItems = docs.items || (Array.isArray(docs) ? docs : []);
  const seedDocs = docItems.filter((d) => isSeed(d.title));
  const dtags = await api.get("/api/docs/tags/tree");
  const dtList = Array.isArray(dtags) ? dtags : (dtags && dtags.items) || [];
  const seedDTags = dtList.filter((t) => isSeed(t.name));
  let taggedDocs = 0;
  for (const d of seedDocs.slice(0, 5)) {
    const tg = Array.isArray(d.tags) ? d.tags : String(d.tags || "").split(/[;,]/).map(s => s.trim()).filter(Boolean);
    if (tg.some((t) => isSeed(t))) taggedDocs++;
  }
  row("docs", "文档", plan.docs, seedDocs.length);
  row("docs", "标签", plan.docTags, seedDTags.length);
  row("docs", "标签挂接(抽5篇≥1)", Math.min(5, seedDocs.length), taggedDocs);
  // media
  const media = await api.listAll("/api/media", { pageParam: "page", limit: 500, itemsOf: (d) => (d && d.items) || [] });
  const seedMedia = media.filter((x) => isSeed(x.titleRaw || x.title));
  const mcat = await api.get("/api/categories");
  const mcatList = Array.isArray(mcat) ? mcat : (mcat && mcat.items) || [];
  const seedMCats = mcatList.filter((c) => isSeed(c.name));
  let inCat = 0;
  // 第297轮修订：多分类时 seedMCats[0] 与播种挂接目标（catIds[0]）无列表序对应——曾致挂分类核查误报 0（base 单分类不暴露）。
  // 改口径：全量条目里 SEED 且 categoryId ∈ SEED 分类集 即计入（与挂接目标序无关）。
  if (seedMCats.length) {
    try {
      const q = await api.get("/api/media", { size: 500 });
      const seedCatIds = new Set(seedMCats.map((c) => c.id));
      inCat = ((q && q.items) || []).filter((x) => isSeed(x.titleRaw || x.title) && seedCatIds.has(x.categoryId)).length;
    } catch (e) { inCat = -1; }
  }
  row("media", "条目", plan.videos, seedMedia.length);
  row("media", "分类", plan.videoCategories, seedMCats.length);
  row("media", "挂分类条目", plan.videosInCategory, inCat < 0 ? "?" : inCat, inCat < 0 ? null : inCat === plan.videosInCategory);
  // learn
  const decks = await api.get("/api/learn/decks");
  const deckList = Array.isArray(decks) ? decks : (decks && decks.items) || [];
  const seedDecks = deckList.filter((dk) => isSeed(dk.name));
  let cardTotal = 0;
  for (const dk of seedDecks) {
    try {
      const cards = await api.get("/api/learn/decks/" + encodeURIComponent(dk.id) + "/cards");
      cardTotal += (Array.isArray(cards) ? cards : (cards && cards.items) || []).length;
    } catch (e) { /* ignore */ }
  }
  const cardTarget = plan.cardsPerDeck.reduce((a, b) => a + b, 0);
  const courses = await api.listAll("/api/learn/courses", { limit: 100 });
  const courseList = courses.items || (Array.isArray(courses) ? courses : []);
  const seedCourses = courseList.filter((c) => isSeed(c.title));
  let asgTotal = 0, subTotal = 0;
  for (const cr of seedCourses) {
    try {
      const r = await api.get("/api/learn/assignments", { courseId: cr.id });
      const asgs = (r && (r.items || (Array.isArray(r) ? r : r.data))) || [];
      for (const a of (Array.isArray(asgs) ? asgs : []).filter((a) => isSeed(a.title))) {
        asgTotal++;
        try {
          const subs = await api.get("/api/learn/assignments/" + encodeURIComponent(a.id) + "/submissions");
          const sl = subs.items || (Array.isArray(subs) ? subs : []);
          subTotal += sl.length;
        } catch (e) { /* ignore */ }
      }
    } catch (e) { /* ignore */ }
  }
  row("learn", "卡组", plan.decks, seedDecks.length);
  row("learn", "卡片", cardTarget, cardTotal);
  row("learn", "课程", plan.courses, seedCourses.length);
  row("learn", "作业", plan.assignments, asgTotal);
  row("learn", "提交(≤目标)", plan.assignments * plan.submissionsPerAssignment, subTotal, subTotal <= plan.assignments * plan.submissionsPerAssignment);
  return rows;
}

export function tableText(rows) {
  const lines = [];
  lines.push("域".padEnd(8) + "| 项".padEnd(22) + "| 目标".padEnd(6) + "| 实有".padEnd(6) + "| 判定");
  lines.push("-".repeat(64));
  for (const r of rows) {
    lines.push(String(r.domain).padEnd(8) + "| " + String(r.item).padEnd(20) + " | " + String(r.target).padEnd(6) + " | " + String(r.actual).padEnd(6) + " | " + (r.ok ? "OK" : "MISS"));
  }
  return lines.join("\n");
}
