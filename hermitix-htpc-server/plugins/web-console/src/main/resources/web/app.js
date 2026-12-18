/* ===== app.js — 控制台引导（2026-12-16 批1：app.js 模块化拆分后收敛为引导层） =====
 * 脚本顺序（index.html）：i18n.js → js/core.js → js/shell.js → js/domain-*.js → js/view-*.js → app.js（全 defer；i18n 阻塞式保持原样）。
 * core.js/shell.js 加载期自暴露（依赖链首两脚本：分页器实例创建需要 makePager，即时接线需要 $/T）；
 * 其余命名空间经下方别名表暴露为全局（别名表=唯一事实源；函数→文件归属见批1 manifest）。
 * 行为冻结：除主册 §6 指定修复（6.2 死分支/6.3 嵌套定义/6.4 域注册表/6.5 两语句一行）外无任何行为变化。
 */
(function bootstrap() {
  const HX = globalThis.HX;
  const A = globalThis;

  /* ===== 别名表（唯一事实源）：HX.<ns>.<export> → 全局（harness 28 fns 与 ACTIONS 引用全经此） ===== */
  // HX.shell (js/shell.js)
  A.show = HX.shell.show;
  A.renderDomainMenu = HX.shell.renderDomainMenu;
  A.closePickers = HX.shell.closePickers;
  A.syncUserMenu = HX.shell.syncUserMenu;
  A.modalFocusables = HX.shell.modalFocusables;
  A.openModal = HX.shell.openModal;
  A.makePager = HX.shell.makePager;
  A.closeModal = HX.shell.closeModal;
  A.isModalArrowBlocked = HX.shell.isModalArrowBlocked;
  A.toggleTableEmpty = HX.shell.toggleTableEmpty;
  // 批2（分册1 六组件）：统一组件全局别名
  A.makeSubnav = HX.shell.makeSubnav;
  A.SUBNAV = HX.shell.SUBNAV;
  A.Modal = HX.shell.Modal;
  A.Dialog = HX.shell.Dialog;
  A.EmptyState = HX.shell.EmptyState;
  A.renderManageRows = HX.shell.renderManageRows;
  A.makeFacetManage = HX.shell.makeFacetManage;
  A.route = HX.shell.route;
  A.DOMAINS = HX.shell.DOMAINS;
  A.DOM_BY_ID = HX.shell.DOM_BY_ID;
  A.ACTIONS = HX.shell.ACTIONS;
  // HX.video (js/domain-video.js)
  A.videoSub = HX.video.videoSub;
  A.videoPager = HX.video.videoPager;
  A.videoFacet = HX.video.videoFacet;
  A.buildLibraryTree = HX.video.buildLibraryTree;
  A.renderLibraryTree = HX.video.renderLibraryTree;
  A.markLibraryActive = HX.video.markLibraryActive;
  A.videoLibs = HX.video.videoLibs;
  A.loadVideoFacets = HX.video.loadVideoFacets;
  A.renderVideoFacetManage = HX.video.renderVideoFacetManage;
  A.createVideoDimension = HX.video.createVideoDimension;
  A.loadVideoItems = HX.video.loadVideoItems;
  A.assignMediaItem = HX.video.assignMediaItem;
  A.loadVideo = HX.video.loadVideo;
  A.createVideoLibrary = HX.video.createVideoLibrary;
  A.scanVideoLibrary = HX.video.scanVideoLibrary;
  A.uploadVideos = HX.video.uploadVideos;
  A.loadTranscode = HX.video.loadTranscode;
  A.pollTranscodeTask = HX.video.pollTranscodeTask;
  A.submitTranscode = HX.video.submitTranscode;
  A.renderTranscodeStatus = HX.video.renderTranscodeStatus;
  A.queryTranscode = HX.video.queryTranscode;
  A.cancelTranscodeTask = HX.video.cancelTranscodeTask;
  A.historyProgress = HX.video.historyProgress;
  A.loadPlaybackHistory = HX.video.loadPlaybackHistory;
  A.statusBadge = HX.video.statusBadge;
  A.loadMyTranscodeTasks = HX.video.loadMyTranscodeTasks;
  A.historyPager = HX.video.historyPager;
  // HX.photos (js/domain-photos.js)
  A.loadThumb = HX.photos.loadThumb;
  A.syncLayoutToggle = HX.photos.syncLayoutToggle;
  A.syncPhotoSide = HX.photos.syncPhotoSide;
  A.syncPhotoCtx = HX.photos.syncPhotoCtx;
  A.renameCategoryQuick = HX.photos.renameCategoryQuick;
  A.deleteCategoryQuick = HX.photos.deleteCategoryQuick;
  A.createCategoryQuick = HX.photos.createCategoryQuick;
  A.renderPhotoStatusBar = HX.photos.renderPhotoStatusBar;
  A.photoSelSyncBar = HX.photos.photoSelSyncBar;
  A.photoSelSetMode = HX.photos.photoSelSetMode;
  A.photoSelPromptAlbum = HX.photos.photoSelPromptAlbum;
  A.photoSelPromptMove = HX.photos.photoSelPromptMove;
  A.photoSelDelete = HX.photos.photoSelDelete;
  A.loadPhotos = HX.photos.loadPhotos;
  A.buildCategoryTree = HX.photos.buildCategoryTree;
  A.renderCategoryTree = HX.photos.renderCategoryTree;
  A.renderAlbumSidebar = HX.photos.renderAlbumSidebar;
  A.markAlbumActive = HX.photos.markAlbumActive;
  A.photoCtxCompose = HX.photos.photoCtxCompose;
  A.photoCtxRefresh = HX.photos.photoCtxRefresh;
  A.pickAlbum = HX.photos.pickAlbum;
  A.markCategoryActive = HX.photos.markCategoryActive;
  A.loadCategoryManage = HX.photos.loadCategoryManage;
  A.createSubCategory = HX.photos.createSubCategory;
  A.createCategory = HX.photos.createCategory;
  A.renameCategory = HX.photos.renameCategory;
  A.deleteCategory = HX.photos.deleteCategory;
  A.photoSub = HX.photos.photoSub;
  A.refreshPhotoFilters = HX.photos.refreshPhotoFilters;
  A.lbOpen = HX.photos.lbOpen;
  A.lbUpdatePos = HX.photos.lbUpdatePos;
  A.lbGo = HX.photos.lbGo;
  A.showDetail = HX.photos.showDetail;
  A.uploadPhotos = HX.photos.uploadPhotos;
  A.scanPhotos = HX.photos.scanPhotos;
  A.photoPager = HX.photos.photoPager;
  A.photoSelSet = HX.photos.photoSelSet;
  // HX.photoViewer (js/photo-viewer.js) — 第281轮照片查看器（showDetail 改接专用查看器层；四件套接线=row-overflow 批先例）
  A.pvShow = HX.photoViewer.show;
  A.pvClose = HX.photoViewer.close;
  // HX.sidebarCreate (js/sidebar-create.js) — 第281轮侧栏创建流（组头＋建相册/节点＋内联建分类；树渲染触点直连 HX，别名供 harness probes 解析）
  A.scOpenAlbumEditor = HX.sidebarCreate.openAlbumEditor;
  A.scOpenCatUnderAlbum = HX.sidebarCreate.openCatUnderAlbum;
  A.scOpenCatUnderCategory = HX.sidebarCreate.openCatUnderCategory;
  // HX.photos (js/domain-photos-albums.js)
  A.loadAlbums = HX.photos.loadAlbums;
  A.loadAlbumTokens = HX.photos.loadAlbumTokens;
  A.saveAlbumTokens = HX.photos.saveAlbumTokens;
  A.albumToken = HX.photos.albumToken;
  A.openAlbumPw = HX.photos.openAlbumPw;
  A.closeAlbumPw = HX.photos.closeAlbumPw;
  A.submitAlbumPw = HX.photos.submitAlbumPw;
  A.albumPhotosApi = HX.photos.albumPhotosApi;
  A.readAlbumPhotos = HX.photos.readAlbumPhotos;
  A.viewAlbum = HX.photos.viewAlbum;
  A.renameAlbumUi = HX.photos.renameAlbumUi;
  A.deleteAlbumUi = HX.photos.deleteAlbumUi;
  A.createAlbum = HX.photos.createAlbum;
  A.loadAlbumStorageOptions = HX.photos.loadAlbumStorageOptions;
  A.addToAlbum = HX.photos.addToAlbum;
  // HX.music (js/domain-music.js)
  A.loadArtists = HX.music.loadArtists;
  A.toggleArtistAlbums = HX.music.toggleArtistAlbums;
  A.scopeAlbumTracks = HX.music.scopeAlbumTracks;
  A.renderMusicRows = HX.music.renderMusicRows;
  A.musicScopeAll = HX.music.musicScopeAll;
  A.loadTrackManage = HX.music.loadTrackManage;
  A.musicSub = HX.music.musicSub;
  A.musicFacet = HX.music.musicFacet;
  A.loadMusic = HX.music.loadMusic;
  A.loadMusicFacets = HX.music.loadMusicFacets;
  A.renderMusicFacetManage = HX.music.renderMusicFacetManage;
  A.createMusicDimension = HX.music.createMusicDimension;
  A.musicQueueOpen = HX.music.musicQueueOpen;
  A.musicQueueRender = HX.music.musicQueueRender;
  A.musicQueuePrev = HX.music.musicQueuePrev;
  A.musicQueueNext = HX.music.musicQueueNext;
  A.highlightTrackRow = HX.music.highlightTrackRow;
  A.playTrack = HX.music.playTrack;
  A.toggleFavorite = HX.music.toggleFavorite;
  A.addToPlaylist = HX.music.addToPlaylist;
  A.uploadMusic = HX.music.uploadMusic;
  A.scanMusic = HX.music.scanMusic;
  A.createPlaylist = HX.music.createPlaylist;
  A.loadPlaylistManage = HX.music.loadPlaylistManage;
  A.deletePlaylistUi = HX.music.deletePlaylistUi;
  A.musicPager = HX.music.musicPager;
  // HX.books (js/domain-books.js)
  A.renderBookCatTree = HX.books.renderBookCatTree;
  A.flattenBookCats = HX.books.flattenBookCats;
  A.loadBookCatManage = HX.books.loadBookCatManage;
  A.createBookCat = HX.books.createBookCat;
  A.renameBookCat = HX.books.renameBookCat;
  A.deleteBookCat = HX.books.deleteBookCat;
  A.renderBookCatFilter = HX.books.renderBookCatFilter;
  A.progressBar = HX.books.progressBar;
  A.booksSub = HX.books.booksSub;
  A.bookFacet = HX.books.bookFacet;
  A.uploadBook = HX.books.uploadBook;
  A.loadBookFacets = HX.books.loadBookFacets;
  A.renderBookFacetManage = HX.books.renderBookFacetManage;
  A.createBookDimension = HX.books.createBookDimension;
  A.loadShelf = HX.books.loadShelf;
  A.shelfPager = HX.books.shelfPager;
  // HX.learn (js/domain-learn.js)
  A.renderDeckSidebar = HX.learn.renderDeckSidebar;
  A.pickDeck = HX.learn.pickDeck;
  A.renderDue = HX.learn.renderDue;
  A.learnSub = HX.learn.learnSub;
  A.loadLearn = HX.learn.loadLearn;
  A.nextDueCard = HX.learn.nextDueCard;
  A.gradeCard = HX.learn.gradeCard;
  A.createDeck = HX.learn.createDeck;
  // HX.docs (js/domain-docs.js)
  A.docsSub = HX.docs.docsSub;
  A.renderDocTagTree = HX.docs.renderDocTagTree;
  A.loadDocTagManage = HX.docs.loadDocTagManage;
  A.createDocTag = HX.docs.createDocTag;
  A.renameDocTag = HX.docs.renameDocTag;
  A.deleteDocTag = HX.docs.deleteDocTag;
  A.renderDocTagFilter = HX.docs.renderDocTagFilter;
  A.loadDocs = HX.docs.loadDocs;
  A.loadDocManage = HX.docs.loadDocManage;
  A.uploadDoc = HX.docs.uploadDoc;
  A.previewDoc = HX.docs.previewDoc;
  /* 2026-12-17 第278轮·界面整备批（列表平铺切换）：四域平铺渲染入口——harness fns/probes 解析经别名表（同 KTV 批/其他域 P0 批形态） */
  A.renderVideoTiles = HX.video.renderVideoTiles;
  A.renderMusicTracks = HX.musicTiles.renderTracks;
  A.renderBookTiles = HX.books.renderBookTiles;
  A.renderDocsTiles = HX.docsTiles.renderDocs;
  /* 2026-12-17 第280轮·全局chrome修复批（R2 行钮收编）：js/row-overflow.js 溢出菜单助手——books/video 行「更多 ▾」经此别名调用 */
  A.mkRowMoreBtn = HX.rowOverflow.mkRowMoreBtn;
  A.openRowOverflow = HX.rowOverflow.openRowOverflow;
  // HX.games (js/domain-games.js)
  A.gamesSub = HX.games.gamesSub;
  A.clientOsArch = HX.games.clientOsArch;
  A.loadGames = HX.games.loadGames;
  A.loadGameManageAll = HX.games.loadGameManageAll;
  A.unwrapList = HX.games.unwrapList;
  A.gameStatusText = HX.games.gameStatusText;
  A.loadGameLibrary = HX.games.loadGameLibrary;
  A.gameCard = HX.games.gameCard;
  A.gameDetailMsg = HX.games.gameDetailMsg;
  A.openGameDetail = HX.games.openGameDetail;
  A.closeGameDetail = HX.games.closeGameDetail;
  A.renderGameDetail = HX.games.renderGameDetail;
  A.toggleGameFav = HX.games.toggleGameFav;
  A.setGameStatus = HX.games.setGameStatus;
  A.recordGamePlay = HX.games.recordGamePlay;
  A.addGameTag = HX.games.addGameTag;
  A.delGameTag = HX.games.delGameTag;
  A.addGameUi = HX.games.addGameUi;
  A.delGameUi = HX.games.delGameUi;
  A.loadGameTemplates = HX.games.loadGameTemplates;
  A.loadGameProfiles = HX.games.loadGameProfiles;
  A.gameProfMsg = HX.games.gameProfMsg;
  A.enableTplToProfile = HX.games.enableTplToProfile;
  A.registerGameProfile = HX.games.registerGameProfile;
  A.editGameProfilePath = HX.games.editGameProfilePath;
  A.dryRunGameProfile = HX.games.dryRunGameProfile;
  A.delGameProfile = HX.games.delGameProfile;
  A.steamMsg = HX.games.steamMsg;
  A.steamImportOne = HX.games.steamImportOne;
  A.steamImportBatch = HX.games.steamImportBatch;
  A.romMsg = HX.games.romMsg;
  A.fillRomGameSelect = HX.games.fillRomGameSelect;
  A.sha256HexBuf = HX.games.sha256HexBuf;
  A.uploadRom = HX.games.uploadRom;
  A.romDownloadFor = HX.games.romDownloadFor;
  A.romDownloadUi = HX.games.romDownloadUi;
  A.romVerifyFor = HX.games.romVerifyFor;
  A.romVerifyUi = HX.games.romVerifyUi;
  A.romDeleteFor = HX.games.romDeleteFor;
  A.romDeleteUi = HX.games.romDeleteUi;
  A.loadGameDevices = HX.games.loadGameDevices;
  A.registerMyDevice = HX.games.registerMyDevice;
  A.revokeGameDevice = HX.games.revokeGameDevice;
  A.gameSyncPull = HX.games.gameSyncPull;
  A.gameSyncPush = HX.games.gameSyncPush;
  // HX.games (js/domain-games-rooms.js)
  A.roleText = HX.games.roleText;
  A.roomStatusText = HX.games.roomStatusText;
  A.myUserId = HX.games.myUserId;
  A.loadRooms = HX.games.loadRooms;
  A.roomMsg = HX.games.roomMsg;
  A.roomConn = HX.games.roomConn;
  A.roomLogAdd = HX.games.roomLogAdd;
  A.roomKvRender = HX.games.roomKvRender;
  A.roomCreateUi = HX.games.roomCreateUi;
  A.roomJoinUi = HX.games.roomJoinUi;
  A.roomEnter = HX.games.roomEnter;
  A.roomWsOpen = HX.games.roomWsOpen;
  A.roomWsClose = HX.games.roomWsClose;
  A.roomHbStart = HX.games.roomHbStart;
  A.roomWsHandle = HX.games.roomWsHandle;
  A.roomReadyToggle = HX.games.roomReadyToggle;
  A.roomInputTest = HX.games.roomInputTest;
  A.roomStateBeat = HX.games.roomStateBeat;
  A.roomLeaveUi = HX.games.roomLeaveUi;
  A.roomCopyInvite = HX.games.roomCopyInvite;
  // HX.home (js/view-home.js)
  A.renderDomainTiles = HX.home.renderDomainTiles;
  A.refresh = HX.home.refresh;
  // com-shell 收尾批（COM-04 全局搜索 / COM-11 续播卡；js/view-home-search.js / js/view-home-continue.js）
  A.mountGlobalSearch = HX.homeSearch.mountGlobalSearch;
  A.runGlobalSearch = HX.homeSearch.runGlobalSearch;
  A.renderHomeContinue = HX.homeContinue.renderHomeContinue;
  // COM-05 B4（通知中心；js/view-notifications.js）
  A.loadNotifications = HX.notif.loadNotifications;
  A.refreshNotifBadge = HX.notif.refreshNotifBadge;
  A.openNotifPanel = HX.notif.openNotifPanel;
  A.startNotifPolling = HX.notif.startNotifPolling;
  // G6 B5（LMS 课程子导航；js/view-lms.js）——harness fns/probes 解析经别名表（同 COM-05 B4 形态）
  A.loadLmsCourses = HX.lms.loadLmsCourses;
  A.openLmsCourse = HX.lms.openLmsCourse;
  A.renderLmsCourseCard = HX.lms.renderLmsCourseCard;
  A.renderLmsOutline = HX.lms.renderLmsOutline;
  // G6 B5b（LMS 深化批；js/view-lms-edit.js 结构编辑+作业批改 / js/view-lms-exam.js 考试尝试）——同 B5 别名形态
  A.openLmsStructure = HX.lmsEdit.openLmsStructure;
  A.renderLmsEditOutline = HX.lmsEdit.renderLmsEditOutline;
  A.openLmsSubmissions = HX.lmsEdit.openLmsSubmissions;
  A.renderLmsSubmissionRows = HX.lmsEdit.renderLmsSubmissionRows;
  A.openLmsExam = HX.lmsExam.openLmsExam;
  A.renderLmsExamQuestions = HX.lmsExam.renderLmsExamQuestions;
  // COM-12 B4（家长控制治理 UI；js/view-parental.js）——harness fns/probes 解析经别名表（同 COM-05 B4 / G6 B5 形态）
  A.loadParental = HX.parental.loadParental;
  A.loadParentalUsage = HX.parental.loadParentalUsage;
  A.renderParentalUsageRows = HX.parental.renderParentalUsageRows;
  A.renderParentalRatingRows = HX.parental.renderParentalRatingRows;
  // LRN-10 L3（学习督导区块五；js/view-supervision.js）——harness fns/probes 解析经别名表（同 COM-12 B4 形态）
  A.loadSupervision = HX.supervision.loadSupervision;
  A.renderSupervisionPanels = HX.supervision.renderSupervisionPanels;
  A.renderSupervisionUsage = HX.supervision.renderSupervisionUsage;
  A.renderSupervisionLessons = HX.supervision.renderSupervisionLessons;
  A.renderSupervisionAssignments = HX.supervision.renderSupervisionAssignments;
  A.renderSupervisionExams = HX.supervision.renderSupervisionExams;
  // LRN-09 成绩簿（区块六；js/view-supervision.js 同文件）——harness fns/probes 解析经别名表（同 LRN-10 L3 形态）
  A.loadGradebook = HX.supervision.loadGradebook;
  A.renderGradebookPanels = HX.supervision.renderGradebookPanels;
  A.renderGradebookCourse = HX.supervision.renderGradebookCourse;
  A.renderGradebookTrend = HX.supervision.renderGradebookTrend;
  A.renderGradebookTotals = HX.supervision.renderGradebookTotals;
  // HX.settings (js/view-settings.js)
  /* 2026-12-18 第286轮审计修复批（C1-1 拆块）：存储配置管理七函数改指 HX.settingsStorage（js/settings-storage.js 新文件批） */
  A.loadStorageProfiles = HX.settingsStorage.loadStorageProfiles;
  A.storageFormValues = HX.settingsStorage.storageFormValues;
  A.storageFormReset = HX.settingsStorage.storageFormReset;
  A.saveStorageProfile = HX.settingsStorage.saveStorageProfile;
  A.editStorageProfile = HX.settingsStorage.editStorageProfile;
  A.deleteStorageProfile = HX.settingsStorage.deleteStorageProfile;
  A.testStorageProfile = HX.settingsStorage.testStorageProfile;
  A.loadAdminConfig = HX.settings.loadAdminConfig;
  A.saveAdminConfig = HX.settings.saveAdminConfig;
  // 应用标题函数（loadAppTitle/loadAppTitleCard/saveAppTitle）归属 js/core.js（HX.core 加载期自暴露全局），此处不得别名（HX.settings 已无此项，别名会以 undefined 覆盖全局）。
  A.renderSettings = HX.settings.renderSettings;
  A.kvRow = HX.settings.kvRow;
  A.fillStorageSelect = HX.settings.fillStorageSelect;
  // HX.reader (js/view-reader.js)
  A.epubFontApply = HX.reader.epubFontApply;
  A.epubFontStep = HX.reader.epubFontStep;
  A.epubPage = HX.reader.epubPage;
  A.openReader = HX.reader.openReader;
  A.renderEpub = HX.reader.renderEpub;
  A.reportProgress = HX.reader.reportProgress;
  // 2026-12-17 其他域 P0 批（音乐最近播放 js/music-history.js + 阅读器目录/高亮 js/reader-annotate.js）——harness fns/probes 解析经别名表（同 KTV 批形态）
  A.loadMusicHistory = HX.musicHistory.loadMusicHistory;
  A.renderMusicHistoryRows = HX.musicHistory.renderMusicHistoryRows;
  A.renderReaderToc = HX.readerAnnotate.renderReaderToc;
  A.restoreReaderHighlights = HX.readerAnnotate.restoreReaderHighlights;
  // HX.sys (js/view-sys.js)
  A.toggleReg = HX.sys.toggleReg;
  A.login = HX.sys.login;
  A.register = HX.sys.register;
  A.logout = HX.sys.logout;
  A.loadAudit = HX.sys.loadAudit;
  A.auditPager = HX.sys.auditPager;
  // HX.listFlat (js/list-flat.js) — 第283轮列表平铺覆盖补全（harness fns/probes 解析经别名表；与 view-mode 无别名先例并列，renderHistory 为 fns 入口须全局可达）
  A.renderHistory = HX.listFlat.renderHistory;
  A.listFlat = HX.listFlat;

  /* ===== 活绑定别名：跨文件可变状态（声明在各域文件 IIFE 闭包；全局读写穿透到闭包变量） ===== */
  /* 批2：videoPage 随 makePager pageNav 收编删除（页码状态移入 videoPager.st）。 */
  Object.defineProperty(A, 'videoLibFilterId', { get: HX.video.__live.videoLibFilterId.get, set: HX.video.__live.videoLibFilterId.set, configurable: true });
  Object.defineProperty(A, 'photoCategoryId', { get: HX.photos.__live.photoCategoryId.get, set: HX.photos.__live.photoCategoryId.set, configurable: true });
  Object.defineProperty(A, 'photoLayout', { get: HX.photos.__live.photoLayout.get, set: HX.photos.__live.photoLayout.set, configurable: true });
  Object.defineProperty(A, 'photoSideHidden', { get: HX.photos.__live.photoSideHidden.get, set: HX.photos.__live.photoSideHidden.set, configurable: true });
  Object.defineProperty(A, 'photoSelMode', { get: HX.photos.__live.photoSelMode.get, set: HX.photos.__live.photoSelMode.set, configurable: true });
  Object.defineProperty(A, 'photoViewIds', { get: HX.photos.__live.photoViewIds.get, set: HX.photos.__live.photoViewIds.set, configurable: true });
  Object.defineProperty(A, 'bookCatFilterId', { get: HX.books.__live.bookCatFilterId.get, set: HX.books.__live.bookCatFilterId.set, configurable: true });
  Object.defineProperty(A, 'docTagFilterId', { get: HX.docs.__live.docTagFilterId.get, set: HX.docs.__live.docTagFilterId.set, configurable: true });

  /* ===== 静态事件委托（ACTIONS 表本体在 js/shell.js；第155轮 CSP 外置形态不变） ===== */
  (function bindActions() {
    const ACTIONS = HX.shell.ACTIONS;
  document.addEventListener("click", ev => {
    const el = ev.target && ev.target.closest ? ev.target.closest("[data-act]") : null;
    if (!el) return;
    const parts = el.getAttribute("data-act").split(" ");
    const name = parts[0], arg = parts[1];
    const fn = ACTIONS[name];
    if (!fn) return;
    if (name === "photo-upload" || name === "video-upload") {
      fn(arg === "self" ? el : document.getElementById(arg));
    } else if (name === "grade") {
      fn(arg);
    } else {
      fn(el);
    }
  });
  document.addEventListener("change", ev => {
    const el = ev.target && ev.target.closest ? ev.target.closest("[data-act]") : null;
    if (!el) return;
    const parts = el.getAttribute("data-act").split(" ");
    const name = parts[0], arg = parts[1];
    if (name === "loadPhotos") { ev.preventDefault(); loadPhotos(); return; }
    if (name === "game-lib-filter") { ev.preventDefault(); loadGameLibrary(); return; }
    if (name === "game-tpl-filter") { ev.preventDefault(); loadGameTemplates(); return; }
    if (name === "photo-upload" || name === "video-upload") {
      const fn = ACTIONS[name];
      if (fn) fn(arg === "self" ? el : document.getElementById(arg));
    }
  });
  })();

window.addEventListener("hashchange", route);
window.addEventListener("keydown", e => { if (e.key === "Escape") closeModal(); });

/* 第298轮 D3 修复：原 INPUT/SELECT 早退使下方 Enter 映射表对输入元素永不可达（bookQuery/docQuery Enter 检索无响应）。
 * 重构=字段判定分置：评分键（1-4/空格）保持原「非 INPUT/SELECT」条件（行为冻结，reviewArea 1-4 与空格语义不变）；
 * Enter 映射表对 INPUT/SELECT 可达。login/username/password：index.html 无 <form> 元素（登录/注册钮=data-act 委托），
 * 映射生效恰触发一次 login()/register()——无原生 submit 叠加，无双提交；handler 内 preventDefault 亦阻断隐式提交（双保险）。 */
document.addEventListener("keydown", e => {
  const t = e.target;
  const inField = !!(t && (t.tagName === "INPUT" || t.tagName === "SELECT"));
  if (!inField && !$("reviewArea").classList.contains("hide") && ["1", "2", "3", "4"].includes(e.key)) {
    e.preventDefault();
    gradeCard(Number(e.key) - 1);
    return;
  }
  if (!inField && e.key === " " && !$("reviewArea").classList.contains("hide")) {
    e.preventDefault();
    gradeCard(2);
    return;
  }
  if (e.key !== "Enter") return;
  if (!inField) return;
  const id = t.id;
  const map = { username: login, password: login, regUsername: register, regPassword: register,
    bookQuery: loadShelf, docQuery: loadDocs, tcTaskId: queryTranscode, videoLibName: createVideoLibrary,
    gameLibQuery: loadGameLibrary, roomCodeJoin: roomJoinUi, steamInput: steamImportOne };
  const fn = map[id];
  if (fn) { e.preventDefault(); fn(); }
  else if (id === "videoTitle") { e.preventDefault(); document.getElementById("videoFile").click(); }
});

document.addEventListener("keydown", e => {
  if (e.key !== "Tab") return;
  const modal = $("modal");
  if (!modal || modal.classList.contains("hide")) return;
  const nodes = modalFocusables();
  if (!nodes.length) return;
  const first = nodes[0], last = nodes[nodes.length - 1];
  if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
  else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
});

/* ===== 批3（尾 init 去重，主册 §7 批3）：一次性全局接线 =====
 * 灯箱 keydown（含批2 isModalArrowBlocked 守卫）/player ended/picker click 监听器在此模块加载期注册一次。
 * 此前这些监听器在 domain-menu 动作（shell.js）、login 成功分支（view-sys.js）与引导层尾部三处重复困入，
 * 每次登录/每次打开域菜单都重复注册累积（灯箱方向键与连播 next 可能双触发）。批3 收编为唯一一次接线；
 * domain-menu 与 login 分支内的重复副本已移除（行为=原单次注册语义）。 */
let globalWired = false;
function wireGlobalListeners() {
  if (globalWired) return;
  globalWired = true;
  /* 第177轮：灯箱键盘导航（模态打开时左右键翻页；Esc 既有路径关闭）。 */
  document.addEventListener("keydown", ev => {
    const modal = $("modal");
    if (!modal || modal.classList.contains("hide")) return;
    if (typeof isModalArrowBlocked === "function" && isModalArrowBlocked()) return; // 批2：统一模态用途（口令/确认/输入）不响应灯箱方向键
    if (ev.key === "ArrowLeft") { lbGo(-1); }
    else if (ev.key === "ArrowRight") { lbGo(1); }
  });
  const pl = $("player");
  if (pl) pl.addEventListener("ended", () => musicQueueNext());
  document.addEventListener("click", ev => { const p = ev.target && ev.target.closest ? ev.target.closest(".picker") : null; if (!p) closePickers(null); });
}
wireGlobalListeners();
/* 批3（分册1 §6）：静态 empty/zero div 收编——26 处注册于 shell.js EMPTY_STATES，
 * 引导层在此一次性生成挂载（route() 之前，域代码 classList 切换按 id 可达）。 */
if (HX.shell.EmptyState && HX.shell.EmptyState.mountStatic) HX.shell.EmptyState.mountStatic();
renderDomainMenu();
syncUserMenu();
/* 可配置应用标题：引导期拉取 public 端点刷新品牌位（失败静默回落静态默认；loadAppTitle 在 core.js 自暴露全局）。 */
loadAppTitle();
/* COM-05 B4（通知中心）：30s unread-count 轮询（独立 setInterval，设计 §6.2；typeof 守卫=模块缺失不影响基线）。 */
if (typeof startNotifPolling === "function") startNotifPolling();
route();
})();
