// seed/seed-plan.mjs — 体量档位 / 计划构建 / SEED- 命名 / 资产参数表（全部确定性可复跑）。
// 体量事实源=主会话任务书（base）+ 追加指令（3y 预设）；结构面（相册-分类-照片树等）按任务书铺。

export const SCALES = {
  base: {
    photos: 48, albums: 3, categoriesPerAlbum: 2, photosInTrash: 2,
    musicTracks: 36, musicArtists: 4, playlists: 2, favorites: 1, lyricsFiles: 1,
    books: 12, gutenbergBooks: 5, bookCategories: 3,
    docs: 30, docTags: 6,
    videos: 15, videoCategories: 1, videosInCategory: 2,
    decks: 3, cardsPerDeck: [18, 20, 16], courses: 1, assignments: 1, submissionsPerAssignment: 2,
    // 3y 专有（base 不播）：播放历史/通知——API 无创建端点，仅体量面（SQL 直插或事件自然产生·披露）
    playbackHistory: 0, notifications: 0,
  },
  "3y": {
    photos: 300, albums: 10, categoriesPerAlbum: 2, photosInTrash: 10,
    musicTracks: 400, musicArtists: 8, playlists: 6, favorites: 5, lyricsFiles: 5,
    books: 120, gutenbergBooks: 20, bookCategories: 8,
    docs: 600, docTags: 20,
    videos: 60, videoCategories: 4, videosInCategory: 10,
    decks: 10, cardsPerDeck: 20, courses: 5, assignments: 10, submissionsPerAssignment: 2,
    playbackHistory: 5000, notifications: 300,
  },
};

const OVERRIDES = { photos: "photos", music: "musicTracks", videos: "videos", books: "books", docs: "docs", decks: "decks", courses: "courses", assignments: "assignments", albums: "albums", playlists: "playlists", tags: "docTags" };

export function buildPlan(scaleName = "base", overrides = {}) {
  const preset = SCALES[scaleName];
  if (!preset) throw new Error(`未知 scale: ${scaleName}（base|3y）`);
  const p = { ...preset };
  for (const [flag, key] of Object.entries(OVERRIDES)) {
    if (overrides[flag] != null) p[key] = Number(overrides[flag]);
  }
  // 结构一致性夹持：trash ≤ photos；cardsPerDeck 数组补齐到 decks 数（标量→循环填充）
  p.photosInTrash = Math.min(p.photosInTrash, p.photos);
  if (!Array.isArray(p.cardsPerDeck)) p.cardsPerDeck = new Array(p.decks).fill(p.cardsPerDeck);
  while (p.cardsPerDeck.length < p.decks) p.cardsPerDeck.push(p.cardsPerDeck[p.cardsPerDeck.length - 1] || 15);
  p.cardsPerDeck = p.cardsPerDeck.slice(0, p.decks);
  p.scale = scaleName;
  return p;
}

export const pad = (n, w = 2) => String(n).padStart(w, "0");

/* ===== 照片 ===== */
export const PHOTO_SOURCES = ["color", "gradients", "testsrc2", "smptebars", "smptehdbars", "rgbtestsrc", "mandelbrot", "life", "cellauto", "zoneplate", "testsrc"];
const PHOTO_SIZES = [[800, 600], [1024, 768], [1280, 720], [1280, 960], [1440, 1080], [1600, 1200], [1920, 1080], [1920, 1200], [2048, 1536], [2400, 1600]];
const hexFor = (i, salt = 0) => (((i * 2654435761 + salt * 40503) >>> 0) % 0xFFFFFF).toString(16).padStart(6, "0");

export function photoSpec(i) {
  const src = PHOTO_SOURCES[i % PHOTO_SOURCES.length];
  let [w, h] = PHOTO_SIZES[i % PHOTO_SIZES.length];
  if (src === "mandelbrot" && w > 1280) { w = 1280; h = 720; }
  const fmt = i % 10 < 6 ? "jpg" : (i % 10 < 9 ? "png" : "webp");
  const c0 = "#" + hexFor(i, 1), c1 = "#" + hexFor(i, 2);
  let filter;
  switch (src) {
    case "color": filter = `color=c=0x${hexFor(i)}:s=${w}x${h}`; break;
    case "gradients": filter = `gradients=s=${w}x${h}:c0=${c0}:c1=${c1}:speed=0.01`; break;
    case "testsrc2": filter = `testsrc2=size=${w}x${h}`; break;
    case "smptebars": filter = `smptebars=size=${w}x${h}`; break;
    case "smptehdbars": filter = `smptehdbars=size=${w}x${h}`; break;
    case "rgbtestsrc": filter = `rgbtestsrc=size=${w}x${h}`; break;
    case "mandelbrot": filter = `mandelbrot=size=${w}x${h}:rate=2`; break;
    case "life": filter = `life=size=${w}x${h}`; break;
    case "cellauto": filter = `cellauto=size=${w}x${h}`; break;
    case "zoneplate": filter = `zoneplate=size=${w}x${h}`; break;
    default: filter = `testsrc=size=${w}x${h}`; break;
  }
  // 每索引唯一字节保障（第297轮修订·两轮实证）：色相旋转 + 逐索引亮度。色相对灰度系源（zoneplate）免疫——
  // i/i+110/i+220 曾同字节 → 内容哈希去重吞行。亮度乘数 137（mod 97 质数）：同 src+size 需 Δi≡0 mod 110，
  // 而 110×137 mod 97 = 35、220×137 mod 97 = 70 → Δ110/Δ220 对亮度差 ≥35/480（≈19 个 8bit 级），小调色板
  // （zoneplate 带环）取整不可塌缩；37 乘数曾留 Δ=4/480≈2 级塌缩缺口（4 对实证）已补。复跑前 300 哈希全异门禁实证。
  const hue = (i * 37) % 360;
  const bright = (((i * 137) % 97) - 48) / 480;
  const quality = fmt === "jpg" ? (2 + (i % 5)) : (fmt === "webp" ? (40 + (i % 5) * 12) : null);
  return { src, w, h, fmt, filter, hue, bright, quality, file: `SEED-photo-${pad(i + 1, 3)}.${fmt}` };
}

/* ===== 音乐 ===== */
const ARTISTS = ["Alpha", "Beta", "Gamma", "Delta", "Epsilon", "Zeta", "Eta", "Theta", "Iota", "Kappa"];
const MOODS = ["Aurora", "Dawn", "Drift", "Echo", "Flux", "Grove", "Halo", "Iris", "Jade", "Kite", "Lumen", "Mist", "Nadir", "Onyx", "Pine", "Quartz", "Rift", "Sol", "Tide", "Umbra", "Vale", "Wren", "Xylo", "Zephyr"];
export const TRACKS_PER_ALBUM = 5;

export function musicStructure(plan) {
  const perArtist = Math.ceil(plan.musicTracks / plan.musicArtists);
  const albumsPerArtist = Math.max(1, Math.ceil(perArtist / TRACKS_PER_ALBUM));
  return { perArtist, albumsPerArtist };
}

export function trackSpec(i, plan) {
  const { perArtist, albumsPerArtist } = musicStructure(plan);
  const artistIdx = Math.floor(i / perArtist);
  const within = i % perArtist;
  const albumIdx = Math.min(albumsPerArtist - 1, Math.floor(within / TRACKS_PER_ALBUM));
  const aName = ARTISTS[artistIdx % ARTISTS.length];
  const artist = `SEED-Artist-${aName}`;
  const album = `SEED-${aName}-Alb-${pad(albumIdx + 1)}`;
  const title = `SEED-T${pad(i + 1, 3)}-${MOODS[i % MOODS.length]}`;
  const fmt = i % 3 === 0 ? "flac" : "mp3";
  const dur = 30 + ((i * 7) % 61);
  const rate = [44100, 48000, 32000, 22050][i % 4];
  const f1 = Math.round(196 * Math.pow(2, (i % 12) / 12));
  const f2 = Math.round(f1 * 1.4983);
  const withNoise = i % 4 === 0;
  const file = `${pad(within + 1)}-${title}.${fmt}`;
  return { artist, album, title, fmt, dur, rate, f1, f2, withNoise, file, dir: `${artist}/${album}` };
}

/* ===== 视频 ===== */
const VID_SRCS = ["testsrc2", "mandelbrot", "life", "smptebars", "rgbtestsrc", "testsrc", "cellauto", "gradients"];
const VID_SIZES = [[854, 480], [1280, 720], [1920, 1080]];
const VID_DURS = [10, 15, 20, 25, 30];

export function videoSpec(i) {
  const src = VID_SRCS[i % VID_SRCS.length];
  let [w, h] = VID_SIZES[i % VID_SIZES.length];
  let dur = VID_DURS[i % VID_DURS.length];
  if (src === "mandelbrot") { w = 1280; h = 720; dur = Math.min(dur, 15); }
  const hue = (i * 53) % 360;
  return { src, w, h, dur, hue, file: `SEED-video-${pad(i + 1)}.mp4`, title: `SEED-Video-${pad(i + 1)}`, objectKey: `media/SEED-video-${pad(i + 1)}.mp4` };
}

/* ===== 书籍 ===== */
export const GUTENBERG_BOOKS = [
  { id: 1342, slug: "PrideAndPrejudice" },
  { id: 84, slug: "Frankenstein" },
  { id: 11, slug: "AliceInWonderland" },
  { id: 74, slug: "TomSawyer" },
  { id: 1661, slug: "SherlockHolmes" },
  { id: 2701, slug: "MobyDick" },
  { id: 98, slug: "TalesOfTerror" },
  { id: 120, slug: "TreasureIsland" },
  { id: 1400, slug: "GreatExpectations" },
  { id: 158, slug: "Emma" },
  { id: 2600, slug: "WarAndPeace" },
  { id: 2591, slug: "GrimmsFairyTales" },
  { id: 219, slug: "HeartOfDarkness" },
  { id: 345, slug: "Dracula" },
  { id: 730, slug: "OliverTwist" },
  { id: 863, slug: "AdventuresOfHuckFinn" },
  { id: 1080, slug: "ArtOfWar" },
  { id: 6130, slug: "Iliad" },
  { id: 1513, slug: "OriginOfSpecies" },
  { id: 205, slug: "Walden" },
];
const LOCAL_BOOK_TOPICS = ["NotesOnSystems", "FieldJournal", "EssaysOnLight", "MarketAlmanac", "HandbookOfTides", "Playbook", "ShortTales", "AlmanacOfDays", "ReaderOfMaps", "CompendiumOfWeather", "ChronicleOfBridges", "AtlasOfQuiet"];

export function bookSpec(i, plan) {
  const gutenbergCount = Math.min(plan.gutenbergBooks, plan.books);
  const isG = i < gutenbergCount;
  const fmt = isG ? "txt" : (i === plan.books - 1 && plan.books >= 7 ? "epub" : (i % 5 === 4 ? "md" : "txt"));
  const localIdx = i - gutenbergCount;
  const topic = isG ? GUTENBERG_BOOKS[i % GUTENBERG_BOOKS.length].slug : LOCAL_BOOK_TOPICS[localIdx % LOCAL_BOOK_TOPICS.length];
  return {
    isGutenberg: isG,
    gutenbergId: isG ? GUTENBERG_BOOKS[i % GUTENBERG_BOOKS.length].id : null,
    title: `SEED-Book-${pad(i + 1)}-${topic}`,
    author: `SEED-Author-${pad(i + 1)}`,
    fmt,
    file: `SEED-Book-${pad(i + 1)}-${topic}.${fmt}`,
  };
}

/* ===== 文档 ===== */
export function docSpec(i, plan) {
  const isPdf = i === plan.docs - 1 && plan.docs >= 2; // 末篇 pdf（docs 白名单仅 pdf/md——html 不在列·披露）
  return { title: `SEED-Doc-${pad(i + 1)}`, fmt: isPdf ? "pdf" : "md", file: `SEED-Doc-${pad(i + 1)}.${isPdf ? "pdf" : "md"}` };
}

/* ===== 学习（卡组卡面内容·确定性生成） ===== */
export const EN_PAIRS = [
  ["apple", "苹果"], ["book", "书"], ["cat", "猫"], ["dog", "狗"], ["egg", "蛋"], ["fish", "鱼"],
  ["green", "绿色"], ["hand", "手"], ["island", "岛屿"], ["journey", "旅程"], ["knowledge", "知识"], ["lamp", "灯"],
  ["moon", "月亮"], ["night", "夜晚"], ["open", "打开"], ["paper", "纸"], ["question", "问题"], ["river", "河流"],
  ["sun", "太阳"], ["tree", "树"], ["window", "窗户"], ["yellow", "黄色"],
];
export const GK_PAIRS = [
  ["标准大气压下水的沸点是？", "100°C"],
  ["光在真空中的速度约为？", "3×10^8 m/s"],
  ["地球绕太阳公转一周约需？", "365.25 天"],
  ["水的化学式是？", "H2O"],
  ["人体最大的器官是？", "皮肤"],
  ["植物光合作用的场所是？", "叶绿体"],
  ["声音在空气中的速度约为？", "340 m/s"],
  ["月球是地球的？", "唯一的天然卫星"],
  ["一年中天数最少的月份是？", "二月"],
  ["冰的密度比水？", "小"],
  ["彩虹主要由光的什么现象形成？", "折射与反射"],
  ["电流的单位是？", "安培"],
  ["力的单位是？", "牛顿"],
  ["地球自转一周约需？", "24 小时"],
  ["蜂蜜的主要酿造者是？", "蜜蜂"],
  ["哺乳动物典型的繁殖方式是？", "胎生"],
  ["一年有 28 天的月份至少有？", "1 个（二月）"],
  ["光速比声速？", "快得多"],
  ["水的化学式是？（复）", "H2O"],
  ["太阳从哪个方向升起？", "东方"],
];
export function mathPair(j) {
  const a = (j * 3 + 7) % 17 + 2;
  const b = (j * 5 + 4) % 13 + 2;
  return [`SEED-Math-${pad(j + 1)}: ${a} × ${b} = ?`, String(a * b)];
}

export const DECK_TOPICS = [["Math", "数学"], ["English", "英语"], ["Science", "常识科学"], ["History", "历史"], ["Geography", "地理"], ["Music", "音乐"], ["Art", "艺术"], ["Sport", "体育"], ["Cooking", "烹饪"], ["Garden", "园艺"]];

export function cardFor(deckIdx, j) {
  if (deckIdx % 3 === 0) return mathPair(j);
  if (deckIdx % 3 === 1) { const p = EN_PAIRS[j % EN_PAIRS.length]; return [`SEED-EN-${pad(j + 1)}: "${p[0]}" 的中文是？`, p[1]]; }
  const p = GK_PAIRS[j % GK_PAIRS.length];
  return [`SEED-GK-${pad(j + 1)}: ${p[0]}`, p[1]];
}