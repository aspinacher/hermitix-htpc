// seed/seed-domains.mjs — 逐域播种：vision / music / books / docs / media / learn。
// 幂等纪律：先列服务端现状（SEED- 前缀/名称匹配），只补缺额；命名实体先查后建；
// vision 照片靠内容哈希去重 + 对象键索引识别；music 靠对象键（文件名）去重；books 409=已存在。
import fs from "node:fs";
import { pad, cardFor, DECK_TOPICS, trackSpec, videoSpec, bookSpec, docSpec, photoSpec } from "./seed-plan.mjs";
import { genPhoto, genTrack, genVideo, genBook, genDoc, genLyrics } from "./seed-gen.mjs";

export const isSeed = (s) => typeof s === "string" && s.startsWith("SEED-");
const IMG_CT = { jpg: "image/jpeg", png: "image/png", webp: "image/webp" };
const BOOK_CT = { txt: "text/plain; charset=utf-8", md: "text/markdown; charset=utf-8", epub: "application/epub+zip", pdf: "application/pdf", html: "text/html; charset=utf-8" };

async function ensureNamed(api, listPath, name, createFn, log, domain) {
  const items = await api.listAll(listPath, { limit: 500 });
  const found = items.find((x) => x && x.name === name);
  if (found) return { item: found, created: false };
  const created = await createFn();
  log(domain, "创建 " + name + " id=" + created.id);
  return { item: created, created: true };
}

/* ================= vision（照片域） ================= */
export async function seedVision(api, plan, assetsDir, state, log) {
  const dom = state.domains.vision || (state.domains.vision = {});
  dom.photoIds ||= []; dom.trashedPhotoIds ||= []; dom.trashedIdx ||= [];
  const target = plan.photos;
  const trashedIdx = plan.scale === state.scale ? (dom.trashedIdx || []) : [];
  const photosNow = await api.listAll("/api/vision/photos", { limit: 500 });
  const existingIdx = new Set();
  const idByKey = new Map();
  for (const p of photosNow) {
    if (p.objectKey) idByKey.set(p.objectKey, p.id);
    const m = /SEED-photo-(\d{3})\./.exec(p.objectKey || "");
    if (m) existingIdx.add(parseInt(m[1], 10) - 1);
  }
  const trashedSet = new Set(trashedIdx);
  const have = existingIdx.size + trashedSet.size;
  if (have >= target) {
    log("vision", "已播 " + have + " ≥ 目标 " + target + " → skip（时间线 " + existingIdx.size + " + 回收站 " + trashedSet.size + "）");
    return;
  }
  log("vision", "已播 " + have + " / 目标 " + target + " → 补 " + (target - have) + " 张");
  // 1) 相册
  const albumIds = [];
  for (let i = 0; i < plan.albums; i++) {
    const name = "SEED-Album-" + pad(i + 1);
    const { item } = await ensureNamed(api, "/api/vision/albums", name, () => api.post("/api/vision/albums", { name }), log, "vision");
    albumIds.push(item.id);
  }
  // 2) 相册分类（每相册 categoriesPerAlbum 个）
  const catIds = [];
  for (let ai = 0; ai < plan.albums; ai++) {
    const cats = await api.get("/api/vision/albums/" + encodeURIComponent(albumIds[ai]) + "/categories");
    const catList = Array.isArray(cats) ? cats : (cats && cats.items) || [];
    for (let ci = 0; ci < plan.categoriesPerAlbum; ci++) {
      const name = "SEED-Album" + pad(ai + 1) + "-Cat" + pad(ci + 1);
      const found = catList.find((c) => c.name === name);
      if (found) { catIds.push(found.id); continue; }
      const cat = await api.post("/api/vision/albums/" + encodeURIComponent(albumIds[ai]) + "/categories", { name });
      log("vision", "创建分类 " + name);
      catIds.push(cat.id);
    }
  }
  // 3) 照片：缺额索引 → 生成 → 上传（带 categoryId 落分类）
  const perAlbum = Math.ceil(target / plan.albums);
  const perCat = Math.ceil(perAlbum / plan.categoriesPerAlbum);
  const catOf = (i) => {
    const albumIdx = Math.min(plan.albums - 1, Math.floor(i / perAlbum));
    const withinAlbum = i - albumIdx * perAlbum;
    const catIdx = Math.min(plan.categoriesPerAlbum - 1, Math.floor(withinAlbum / perCat));
    return { albumIdx, catId: catIds[albumIdx * plan.categoriesPerAlbum + catIdx] };
  };
  const missing = [];
  for (let i = 0; i < target; i++) if (!existingIdx.has(i) && !trashedSet.has(i)) missing.push(i);
  const todo = missing.slice(0, target - have);
  let added = 0;
  for (const i of todo) {
    const spec = photoSpec(i);
    const file = assetsDir + "/photos/" + spec.file;
    if (!fs.existsSync(file)) genPhoto(i, assetsDir);
    const { catId } = catOf(i);
    const bytes = fs.readFileSync(file);
    const photo = await api.postRaw("/api/vision/upload", { filename: spec.file, categoryId: catId }, bytes, IMG_CT[spec.fmt] || "application/octet-stream");
    if (photo && photo.id) { dom.photoIds.push(photo.id); if (photo.objectKey) idByKey.set(photo.objectKey, photo.id); added++; }
    log("vision", "上传 " + spec.file + (photo && photo.reused ? "（去重复用）" : ""));
  }
  // 4) 相册-照片挂接（服务端幂等：已挂接回 alreadyLinked）
  const rows = await api.listAll("/api/vision/photos", { limit: 500 });
  for (const p of rows) if (p.objectKey) idByKey.set(p.objectKey, p.id);
  const idOf = (specFile) => {
    for (const [key, id] of idByKey) if (key.endsWith(specFile)) return id;
    return null;
  };
  for (let i = 0; i < target; i++) {
    if (trashedSet.has(i) || (dom.trashedIdx || []).includes(i)) continue;
    const spec = photoSpec(i);
    const pid = idOf(spec.file);
    if (!pid) continue;
    const { albumIdx } = catOf(i);
    await api.post("/api/vision/albums/" + encodeURIComponent(albumIds[albumIdx]) + "/photos", { photoId: pid });
  }
  // 5) 回收站：末 photosInTrash 张软删（state.trashedIdx 已记录则跳过）
  const domTrashed = new Set(dom.trashedIdx || []);
  let toTrash = Math.max(0, plan.photosInTrash - domTrashed.size);
  for (let i = target - 1; i >= 0 && toTrash > 0; i--) {
    if (domTrashed.has(i)) continue;
    const spec = photoSpec(i);
    const pid = idOf(spec.file);
    if (!pid) continue;
    await api.del("/api/vision/photo/" + encodeURIComponent(pid));
    dom.trashedIdx.push(i); dom.trashedPhotoIds.push(pid); domTrashed.add(i); toTrash--;
    log("vision", "软删入回收站 " + spec.file);
  }
  log("vision", "完成：新增上传 " + added + "，相册 " + albumIds.length + "，分类 " + catIds.length + "，回收站 " + dom.trashedIdx.length + " 张");
}

/* ================= music（音乐域） ================= */
export async function seedMusic(api, plan, assetsDir, state, log) {
  const dom = state.domains.music || (state.domains.music = {});
  dom.trackTitles ||= []; dom.playlistIds ||= []; dom.favoriteTrackIds ||= []; dom.lyricsTrackIds ||= [];
  const target = plan.musicTracks;
  let tracks = await api.listAll("/api/music/tracks", { limit: 500 });
  const seedTracksNow = tracks.filter((t) => isSeed(t.title));
  const existingTitles = new Set(seedTracksNow.map((t) => t.title));
  if (existingTitles.size >= target) {
    log("music", "已播 " + existingTitles.size + " ≥ 目标 " + target + " → 曲目 skip；歌单/收藏/歌词仍核对");
  } else {
    log("music", "已播 " + existingTitles.size + " / 目标 " + target + " → 补 " + (target - existingTitles.size) + " 轨");
    for (let i = 0; i < target; i++) {
      const spec = trackSpec(i, plan);
      if (existingTitles.has(spec.title)) continue;
      const file = assetsDir + "/music/" + spec.dir + "/" + spec.file;
      if (!fs.existsSync(file)) genTrack(i, plan, assetsDir);
      const bytes = fs.readFileSync(file);
      const r = await api.postRaw("/api/music/upload", { filename: spec.file, artist: spec.artist, album: spec.album }, bytes, "application/octet-stream");
      dom.trackTitles.push(spec.title);
      log("music", "上传 " + spec.dir + "/" + spec.file + "（added=" + (r && r.added) + "）");
    }
  }
  tracks = await api.listAll("/api/music/tracks", { limit: 500 });
  const seedTracks = tracks.filter((t) => isSeed(t.title));
  // 歌单：先查后建；曲目只在「新建歌单」时挂入（playlist tracks 无读端点——重复挂会叠行·幂等口径披露）
  for (let pi = 0; pi < plan.playlists; pi++) {
    const name = "SEED-Playlist-" + pad(pi + 1);
    const { item, created } = await ensureNamed(api, "/api/music/playlists", name, () => api.post("/api/music/playlists", { name }), log, "music");
    if (!dom.playlistIds.includes(item.id)) dom.playlistIds.push(item.id);
    if (!created) continue;
    const slice = seedTracks.slice(pi * 10, pi * 10 + 10);
    for (const t of slice) {
      await api.post("/api/music/playlists/" + encodeURIComponent(item.id) + "/tracks", { trackId: t.id });
    }
    log("music", "歌单 " + name + " 挂入 " + slice.length + " 轨");
  }
  // 收藏：目标 plan.favorites（state 记录优先，不足再补 SEED- 曲目）
  let favs = await api.get("/api/music/favorites");
  let favList = Array.isArray(favs) ? favs : (favs && favs.items) || [];
  // favorites 端点直接返回曲目对象（id=曲目id/title=曲目名）；兼容 trackId 形态
  const favTrackIds = new Set(favList.map((f) => f.trackId || f.id).filter(Boolean));
  let favCount = favList.filter((f) => isSeed(f.title) || seedTracks.some((x) => x.id === (f.trackId || f.id))).length;
  for (const t of seedTracks) {
    if (favCount >= plan.favorites) break;
    if (favTrackIds.has(t.id)) continue;
    await api.post("/api/music/favorites", { trackId: t.id });
    favCount++; dom.favoriteTrackIds.push(t.id); favTrackIds.add(t.id);
    log("music", "收藏曲目 " + t.title);
  }
  // 歌词：目标 plan.lyricsFiles（前 N 个 SEED- 曲目各一份 LRC）
  let lyricsFile = assetsDir + "/lyrics/SEED-lyrics.lrc";
  if (!fs.existsSync(lyricsFile)) genLyrics(assetsDir);
  const lyricsBytes = fs.readFileSync(lyricsFile);
  for (let li = 0; li < Math.min(plan.lyricsFiles, seedTracks.length); li++) {
    const t = seedTracks[li];
    if ((dom.lyricsTrackIds || []).includes(t.id)) continue;
    const has = await api.raw("GET", "/api/music/tracks/" + encodeURIComponent(t.id) + "/lyrics");
    if (has.status === 200 && has.data) { dom.lyricsTrackIds.push(t.id); continue; }
    await api.postRaw("/api/music/tracks/" + encodeURIComponent(t.id) + "/lyrics/upload", { filename: "SEED-lyrics.lrc" }, lyricsBytes, "text/plain; charset=utf-8");
    dom.lyricsTrackIds.push(t.id);
    log("music", "歌词上传 → " + t.title);
  }
  log("music", "完成：曲目 " + seedTracks.length + "，歌单 " + dom.playlistIds.length + "，收藏 " + favCount + "，歌词 " + dom.lyricsTrackIds.length);
}

/* ================= books（书籍域） ================= */
export async function seedBooks(api, plan, assetsDir, state, log) {
  const dom = state.domains.books || (state.domains.books = {});
  dom.bookTitles ||= []; dom.categoryIds ||= [];
  const target = plan.books;
  let books = await api.listAll("/api/books", { limit: 500 });
  const bookItems = books.items || (Array.isArray(books) ? books : []);
  const existingTitles = new Set(bookItems.filter((b) => isSeed(b.title)).map((b) => b.title));
  if (existingTitles.size >= target) {
    log("books", "已播 " + existingTitles.size + " ≥ 目标 " + target + " → skip（分类挂接仍核对）");
  } else {
    log("books", "已播 " + existingTitles.size + " / 目标 " + target + " → 补 " + (target - existingTitles.size) + " 本");
    for (let i = 0; i < target; i++) {
      const spec = bookSpec(i, plan);
      if (existingTitles.has(spec.title)) continue;
      const file = assetsDir + "/books/" + spec.file;
      let notes = [];
      if (!fs.existsSync(file)) { const g = await genBook(i, plan, assetsDir); notes = (g && g.notes) || []; }
      for (const n of notes) log("books", "  " + n);
      const bytes = fs.readFileSync(file);
      try {
        const b = await api.postRaw("/api/books/upload", { title: spec.title, format: spec.fmt, author: spec.author }, bytes, BOOK_CT[spec.fmt] || "application/octet-stream");
        dom.bookTitles.push(spec.title);
        log("books", "上传 " + spec.title + " [" + spec.fmt + "]" + (b && b.fileSize ? " " + b.fileSize + "B" : ""));
      } catch (err) {
        if (err.status === 409) { dom.bookTitles.push(spec.title); log("books", "  409 已存在（同名同大小去重）：" + spec.title); }
        else throw err;
      }
    }
  }
  // 分类：先查后建（bookCategories 个），再逐书挂接
  const catNames = [];
  const catBase = ["Literature", "Science", "History", "Art", "Philosophy", "Travel", "Cooking", "Nature"];
  for (let c = 0; c < plan.bookCategories; c++) catNames.push("SEED-BookCat-" + catBase[c % catBase.length] + (c >= catBase.length ? "-" + Math.floor(c / catBase.length) : ""));
  const catIds = [];
  const tree = await api.get("/api/books/categories/tree");
  const treeList = Array.isArray(tree) ? tree : (tree && tree.items) || [];
  for (const name of catNames) {
    const found = treeList.find((t) => t.name === name);
    if (found) { catIds.push(found.id); continue; }
    const cat = await api.post("/api/books/categories/tree", { name });
    catIds.push(cat.id);
    log("books", "创建分类 " + name);
  }
  dom.categoryIds = catIds;
  books = await api.listAll("/api/books", { limit: 500 });
  const bookItems2 = books.items || (Array.isArray(books) ? books : []);
  const seedBooks = bookItems2.filter((b) => isSeed(b.title));
  for (let i = 0; i < seedBooks.length; i++) {
    const b = seedBooks[i];
    const catId = catIds[i % catIds.length];
    try {
      await api.post("/api/books/" + encodeURIComponent(b.id) + "/categories/" + encodeURIComponent(catId), {});
    } catch (err) {
      if (err.status === 409 || err.status === 400) continue;
      log("books", "  挂接分类失败（跳过）：" + b.title + " HTTP " + err.status);
    }
  }
  log("books", "完成：书籍 " + seedBooks.length + "，分类 " + catIds.length);
}

/* ================= docs（文档域） ================= */
export async function seedDocs(api, plan, assetsDir, state, log) {
  const dom = state.domains.docs || (state.domains.docs = {});
  dom.docTitles ||= []; dom.tagIds ||= [];
  const target = plan.docs;
  let docs = await api.listAll("/api/docs", { limit: 500 });
  const docItems = docs.items || (Array.isArray(docs) ? docs : []);
  const existingTitles = new Set(docItems.filter((d) => isSeed(d.title)).map((d) => d.title));
  // 标签树：先查后建（docTags 个）
  const tagNames = [];
  for (let k = 0; k < plan.docTags; k++) tagNames.push("SEED-Tag-" + pad(k + 1));
  let tagTree = await api.get("/api/docs/tags/tree");
  let tagList = Array.isArray(tagTree) ? tagTree : (tagTree && tagTree.items) || [];
  const tagIds = [];
  for (const name of tagNames) {
    const found = tagList.find((t) => t.name === name);
    if (found) { tagIds.push(found.id); continue; }
    const t = await api.post("/api/docs/tags/tree", { name });
    tagIds.push(t.id);
    log("docs", "创建标签 " + name);
  }
  dom.tagIds = tagIds;
  if (existingTitles.size >= target) {
    log("docs", "已播 " + existingTitles.size + " ≥ 目标 " + target + " → skip");
  } else {
    log("docs", "已播 " + existingTitles.size + " / 目标 " + target + " → 补 " + (target - existingTitles.size) + " 篇");
    for (let i = 0; i < target; i++) {
      const spec = docSpec(i, plan);
      if (existingTitles.has(spec.title)) continue;
      const file = assetsDir + "/docs/" + spec.file;
      if (!fs.existsSync(file)) genDoc(i, plan, assetsDir);
      const bytes = fs.readFileSync(file);
      const myTags = [tagNames[i % tagNames.length]];
      if (i % 2 === 0 && tagNames.length > 1) {
        const second = tagNames[(i + 2) % tagNames.length];
        if (!myTags.includes(second)) myTags.push(second);
      }
      await api.postRaw("/api/docs/upload", { title: spec.title, format: spec.fmt, tags: myTags.join(",") }, bytes, spec.fmt === "pdf" ? "application/pdf" : "text/markdown; charset=utf-8");
      dom.docTitles.push(spec.title);
      log("docs", "上传 " + spec.title + " [" + spec.fmt + "] tags=" + myTags.join("|"));
    }
  }
  log("docs", "完成：文档 " + target + "，标签 " + tagIds.length);
}

/* ================= media（视频域） ================= */
export async function seedMedia(api, plan, assetsDir, state, log) {
  const dom = state.domains.media || (state.domains.media = {});
  dom.itemIds ||= []; dom.categoryIds ||= []; dom.assignedIds ||= [];
  const target = plan.videos;
  let items = await api.listAll("/api/media", { pageParam: "page", limit: 500, itemsOf: (d) => (d && d.items) || [] });
  const titleOf = (x) => x.titleRaw || x.title || "";
  const existingTitles = new Set(items.filter((x) => isSeed(titleOf(x))).map(titleOf));
  if (existingTitles.size >= target) {
    log("media", "已播 " + existingTitles.size + " ≥ 目标 " + target + " → 条目 skip；分类挂接仍核对");
  } else {
    log("media", "已播 " + existingTitles.size + " / 目标 " + target + " → 补 " + (target - existingTitles.size) + " 条");
    for (let i = 0; i < target; i++) {
      const spec = videoSpec(i);
      if (existingTitles.has(spec.title)) continue;
      const file = assetsDir + "/videos/" + spec.file;
      if (!fs.existsSync(file)) genVideo(i, assetsDir);
      const bytes = fs.readFileSync(file);
      try {
        const item = await api.postRaw("/api/media/upload", { object_key: spec.objectKey, title: spec.title, content_type: "video/mp4" }, bytes, "video/mp4");
        if (item && item.id) dom.itemIds.push(item.id);
        log("media", "上传 " + spec.title + " " + spec.w + "x" + spec.h + " " + spec.dur + "s");
      } catch (err) {
        if (err.status === 409) log("media", "  409 对象已存在（跳过）：" + spec.objectKey);
        else throw err;
      }
    }
  }
  // 分类：先查后建；前 videosInCategory 条挂入首个分类（PUT 幂等 set）
  const catNames = [];
  for (let c = 0; c < plan.videoCategories; c++) catNames.push(c === 0 ? "SEED-VideoCat-Featured" : "SEED-VideoCat-" + pad(c + 1));
  let cats = await api.get("/api/categories");
  let catList = Array.isArray(cats) ? cats : (cats && cats.items) || [];
  const catIds = [];
  for (const name of catNames) {
    const found = catList.find((t) => t.name === name);
    if (found) { catIds.push(found.id); continue; }
    const cat = await api.post("/api/categories", { name });
    catIds.push(cat.id);
    log("media", "创建分类 " + name);
  }
  dom.categoryIds = catIds;
  items = await api.listAll("/api/media", { pageParam: "page", limit: 500, itemsOf: (d) => (d && d.items) || [] });
  const seedItems = items.filter((x) => isSeed(titleOf(x)));
  const assignTo = catIds[0];
  for (let i = 0; i < Math.min(plan.videosInCategory, seedItems.length); i++) {
    const it = seedItems[i];
    await api.put("/api/media/" + encodeURIComponent(it.id), { category_id: assignTo });
    if (!dom.assignedIds.includes(it.id)) dom.assignedIds.push(it.id);
  }
  log("media", "完成：条目 " + seedItems.length + "，分类 " + catIds.length + "，挂分类 " + Math.min(plan.videosInCategory, seedItems.length) + " 条");
}

/* ================= learn（学习域：卡组/卡片/课程/作业/提交） ================= */
export async function seedLearn(api, plan, assetsDir, state, log) {
  const dom = state.domains.learn || (state.domains.learn = {});
  dom.deckIds ||= []; dom.courseIds ||= []; dom.assignmentIds ||= []; dom.submissionDone ||= false;
  // 卡组 + 卡片（SM-2 字段 ease/interval/dueAt 由服务端置——卡面只交 front/back）
  let decks = await api.get("/api/learn/decks");
  let deckList = Array.isArray(decks) ? decks : (decks && decks.items) || [];
  for (let d = 0; d < plan.decks; d++) {
    const topic = DECK_TOPICS[d % DECK_TOPICS.length][0];
    const name = "SEED-Deck-" + pad(d + 1) + "-" + topic;
    const found = deckList.find((x) => x.name === name);
    let deck = found;
    if (!deck) { deck = await api.post("/api/learn/decks", { name }); log("learn", "创建卡组 " + name); }
    if (!dom.deckIds.includes(deck.id)) dom.deckIds.push(deck.id);
    const target = plan.cardsPerDeck[d];
    const cards = await api.get("/api/learn/decks/" + encodeURIComponent(deck.id) + "/cards");
    const cardList = Array.isArray(cards) ? cards : (cards && cards.items) || [];
    const fronts = new Set(cardList.map((c) => c.front));
    let added = 0;
    for (let j = 0; j < target; j++) {
      const [front, back] = cardFor(d, j);
      if (fronts.has(front)) continue;
      await api.post("/api/learn/decks/" + encodeURIComponent(deck.id) + "/cards", { front, back });
      added++;
    }
    log("learn", "卡组 " + name + "：卡 " + cardList.length + " → 目标 " + target + "（新增 " + added + "）");
  }
  // 课程（作业载体）：先查后建 + 自报名（提交需报名有效）
  let courses = await api.listAll("/api/learn/courses", { limit: 100 });
  const courseList = courses.items || (Array.isArray(courses) ? courses : []);
  const courseIds = [];
  for (let c = 0; c < plan.courses; c++) {
    const title = "SEED-Course-" + pad(c + 1);
    const found = courseList.find((x) => x.title === title);
    let course = found;
    if (!course) {
      course = await api.post("/api/learn/courses", {
        title, visibility: "private",
        description: "SEED 测试课程（播种批）——承载作业与提交体量。",
        subject: "SEED", difficulty: "beginner", estimatedMinutes: 120, category: "SEED", tags: ["seed"],
      });
      log("learn", "创建课程 " + title);
    }
    courseIds.push(course.id);
    try { await api.post("/api/learn/courses/" + encodeURIComponent(course.id) + "/enroll", {}); } catch (err) { log("learn", "  报名失败（提交可能受限·披露）: HTTP " + err.status); }
  }
  dom.courseIds = courseIds;
  // 作业 + 提交（提交仅随「新建作业」播种——重复提交会叠版本·幂等口径披露）
  const dueAt = new Date(Date.now() + 7 * 86400 * 1000).toISOString();
  for (let a = 0; a < plan.assignments; a++) {
    const courseId = courseIds[a % courseIds.length];
    const title = "SEED-Assignment-" + pad(a + 1);
    let asgList = [];
    try {
      const r = await api.get("/api/learn/assignments", { courseId });
      asgList = (r && (r.items || (Array.isArray(r) ? r : r.data))) || [];
      if (!Array.isArray(asgList)) asgList = [];
    } catch (err) { log("learn", "  作业列表失败: HTTP " + err.status); }
    const found = asgList.find((x) => x.title === title);
    let assignment = found;
    let created = false;
    if (!assignment) {
      assignment = await api.post("/api/learn/assignments", {
        courseId, title, submissionType: "text",
        description: "SEED 测试作业（播种批）——文本提交形态。",
        maxScore: 100, dueAt, allowLate: 1,
      });
      created = true;
      log("learn", "创建作业 " + title);
    }
    if (!dom.assignmentIds.includes(assignment.id)) dom.assignmentIds.push(assignment.id);
    if (created && !dom.submissionDone) {
      for (let s = 1; s <= plan.submissionsPerAssignment; s++) {
        try {
          await api.post("/api/learn/assignments/" + encodeURIComponent(assignment.id) + "/submissions", { contentText: "SEED 提交 " + s + " — 播种批测试提交（确定性文本 v" + s + "）。" });
          log("learn", "  提交 v" + s + " → " + title);
        } catch (err) {
          log("learn", "  提交失败（披露·不阻断）: HTTP " + err.status + " " + (err.body || ""));
        }
      }
      dom.submissionDone = true;
    } else if (!created) {
      log("learn", "  作业已存在 → 提交跳过（避免版本叠加）");
    }
  }
  log("learn", "完成：卡组 " + dom.deckIds.length + "，课程 " + courseIds.length + "，作业 " + dom.assignmentIds.length);
}
