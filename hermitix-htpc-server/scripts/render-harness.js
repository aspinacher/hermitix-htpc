#!/usr/bin/env node
/* Render-path harness (promoted from one-shot .tmp use at round 136, per the
 * "repeatable verification must be promoted" discipline).
 *
 * Executes every load/render function of the console SPA against stubbed DOM + fetch,
 * catching ReferenceError/TypeError that node --check (syntax-only) and the endpoint
 * smoke (never executes render) structurally cannot see.
 *
 * Usage: node scripts/render-harness.js [console|media] [path-to-index.html]
 * Exit: 0 = all render paths clean, 1 = any runtime error found (or load failure).
 */
const fs = require("fs");
const path = require("path");
const vm = require("vm");

/* Page configs: each SPA carries its own verified endpoint shapes (dev01) and its
 * load/render entry points. A new SPA or view gets a new entry here. */
const PAGES = {
  console: {
    html: path.join(__dirname, "..", "plugins", "web-console", "src", "main", "resources", "web", "index.html"),
    canned: "CONSOLE",
    fns: ["refresh", "videoLibs", "loadVideo", "loadVideoItems", "loadMyTranscodeTasks",
      "loadTranscode", "loadPlaybackHistory", "loadMusic", "loadPhotos", "loadAlbums",
      "loadShelf", "loadDocs", "loadLearn", "loadAudit", "scanPhotos", "scanVideoLibrary",
      "loadGames", "loadGameLibrary", "loadGameTemplates", "loadGameManageAll",
      "loadGameProfiles", "loadGameDevices", "loadRooms",
      "scanMusic", "showDetail", "renderTranscodeStatus", "queryTranscode", "nextDueCard",
      /* 2026-12-16 G6 B5（LMS 课程子导航前端批）：view-lms.js 渲染入口（hostile=降级 /api/learn/courses 列表形状）。 */
      /* 2026-12-16 G6 B5b（LMS 深化批）：view-lms-edit/view-lms-exam 渲染入口（无参回退 HX.lms 状态访问器；
         hostile=降级形状——assignments/exams 无有效 id 时安全空转，render 路径由 probes 覆盖）。 */
      "loadLmsCourses", "openLmsCourse", "openLmsStructure", "openLmsSubmissions", "openLmsExam",
      /* 2026-12-16 COM-12 B4（家长控制治理 UI 批）：view-parental.js 渲染入口（hostile=降级 policies/children/usage/ratings 形状；
         loadParental 总装载四区块，loadParentalUsage 独立重跑覆盖工具条重建路径）。 */
      "loadParental", "loadParentalUsage",
      /* 2026-12-16 LRN-10 L3（学习督导区块五批）：view-supervision.js 渲染入口（child stub 由 probes 预填；
         happy=空儿童降级路径，hostile 阶段经预填 stub 走 fetch+render 全路径）。 */
      "loadSupervision",
      /* 2026-12-16 LRN-09（成绩簿区块六批）：view-supervision.js 同文件渲染入口（child stub 由 probes 预填；
         happy=空儿童降级路径，hostile 阶段经预填 stub 走 fetch+render 全路径——同 LRN-10 L3 形态）。 */
      "loadGradebook",
      /* 2026-12-16 KTV 批（音乐 KTV 模式）：music-ktv.js 渲染入口——openKtv 无参=当前曲目回退路径
         （无当前曲目=toast 返回，happy+hostile 两阶段安全空转）；render/sync 全路径由下方 probes 覆盖。 */
      "openKtv",
      /* 2026-12-17 其他域 P0 批：music-history.js 最近播放入口（模态+GET /api/music/playback/history；
         happy+hostile 两阶段安全空转）+ reader-annotate.js 高亮恢复（无 rendition=即返；
         目录渲染/onEpubReady null 防护全路径由下方 probes 覆盖）。 */
      "loadMusicHistory", "restoreReaderHighlights",
      /* 2026-12-17 媒体域批（歌词 1:N）：music-lyrics.js 入口——openLyricsMulti 无参=不可达入口守卫
         （happy+hostile 两阶段安全空转）；版本下拉/行渲染/KTV 双语全路径由下方 probes 覆盖。 */
      "openLyricsMulti",
      /* 2026-12-17 第278轮·界面整备批（列表平铺切换）：四域平铺渲染入口——无参=空网格安全空转；
         字面量渲染路径由下方 probes 覆盖；load 路径的平铺分支由 probes 末行预填 localStorage →
         hostile 阶段 loadVideo/loadMusic/loadShelf/loadDocs 全走平铺渲染。 */
      "renderVideoTiles", "renderMusicTracks", "renderBookTiles", "renderDocsTiles",
      /* 2026-12-17 第282轮·全功能可用性根治批：各域管理页/设置页/通知入口 fns 扩容——
         loadCategoryManage extras 未定义变量断点（x.photoCount）此前恰在 fns 覆盖之外（资产 grep 全绿、运行必红）；
         本批起全部无参安全入口双阶段（happy+hostile）实跑。 */
      "loadCategoryManage", "loadTrackManage", "loadPlaylistManage", "loadBookCatManage",
      "loadDocTagManage", "loadNotifications", "loadAdminConfig", "renderSettings",
      /* 2026-12-18 第283轮·全页清扫批（列表平铺覆盖补全）：播放历史平铺渲染入口（无参=安全空转；
         平铺分支由下方 probes 字面量 + hostile 阶段 hermitix_view_history=flat 预填覆盖）。 */
      "renderHistory",
      /* 2026-12-18 第286轮审计修复批（C1-1 拆块）：settings-storage.js 存储配置管理装载入口（无参=空集降级安全空转；
         表单/守卫/测试连接/编辑缺失回退字面量由下方 probes 覆盖）。 */
      "loadStorageProfiles"],
    probes: [
      ['renderTranscodeStatus({id:"t",status:"done",progress:100})', "renderTranscodeStatus(arg)"],
      ['showDetail("ph1")', "showDetail(arg)"],
      ['openLmsCourse("c1")', "openLmsCourse(arg)"],
      ['renderLmsCourseCard({id:null,title:null,subtitle:null,subject:null,gradeLevel:null,status:null,visibility:null,ownerUserId:null,totalLessons:null,completedLessons:null,progressPercent:null,category:null,tags:null,difficulty:null})', "renderLmsCourseCard(hostile literal)"],
      /* ---- 2026-12-17 LRN-01 浏览批（课程列表分类/标签/难度）：课程卡三字段 happy 字面量 + 筛选工具条控件数断言 ---- */
      ['renderLmsCourseCard({id:"c1",title:"课程一",category:"编程",tags:["python","项目"],difficulty:"beginner",status:"published",visibility:"family",subject:"数学",gradeLevel:"G7",totalLessons:2,completedLessons:1,progressPercent:50})', "renderLmsCourseCard taxonomy literal"],
      ['(function(){ var a = document.createElement("div"); HX.lmsList.buildLmsListControls(a); if (a.children.length !== 5) throw new Error("filter controls=" + a.children.length); })()', "buildLmsListControls builds 5 controls"],
      ['renderLmsOutline([{id:null,title:null,lessons:null}],{progressMap:{},enrolled:true})', "renderLmsOutline(hostile literal)"],
      /* 2026-12-16 G6 B5b：B5b 两新视图渲染函数 hostile 字面量（结构编辑树/提交行/考题控件）。 */
      ['renderLmsEditOutline([{id:null,title:null,sortIndex:null,lessons:[{id:null,title:null,kind:null,required:null,durationMinutes:null,sortIndex:null}]}],{canEdit:true})', "renderLmsEditOutline(hostile literal)"],
      ['renderLmsSubmissionRows([{id:null,userId:null,version:null,status:null,submittedAt:null,score:null,contentText:null,fileKey:null,url:null,feedback:null}],{canGrade:true,me:"3",maxScore:100})', "renderLmsSubmissionRows(hostile literal)"],
      ['renderLmsExamQuestions([{id:null,kind:null,stem:null,optionsJson:null,score:null,answerJson:null}],{},{editable:true})', "renderLmsExamQuestions(hostile literal)"],
      ['(function(){ const w = document.getElementById("gameLibWall"); if (!w || !w.children.length) throw new Error("gameLibWall empty"); })()', "gameLibWall renders"],
      ['(function(){ const g = document.getElementById("gameTplGroups"); if (!g || !g.children.length) throw new Error("gameTplGroups empty"); })()', "gameTplGroups renders"],
      ['(function(){ const t = document.getElementById("domainTiles"); const tiles = ((t && t.children) || []).filter(function(c){ return c.className === "tile"; }); if (tiles.length !== 7) throw new Error("tiles=" + tiles.length); const dash = tiles.filter(function(c){ return c.children[0] && c.children[0].textContent === "-"; }); if (dash.length) throw new Error(dash.length + " of 7 tiles show dash (envelope misread)"); })()', "domainTiles counts real (no dash)"],
      /* 2026-12-16 COM-12 B4（家长控制治理 UI 批）：view-parental 渲染函数 hostile 字面量（使用行/分级行降级）。 */
      ['renderParentalUsageRows([{date:null,domain:null,seconds:null}], document.createElement("div"))', "renderParentalUsageRows(hostile literal)"],
      ['renderParentalUsageRows(null, document.createElement("div"))', "renderParentalUsageRows(null)"],
      ['renderParentalRatingRows([{itemId:null,ageRating:null,updatedAt:null}], document.createElement("div"), "media")', "renderParentalRatingRows(hostile literal)"],
      ['renderParentalRatingRows(undefined, document.createElement("div"), null)', "renderParentalRatingRows(undefined)"],
      /* 2026-12-16 LRN-10 L3（学习督导区块五批）：child stub 预填（hostile 阶段 loadSupervision 走 fetch+render 全路径）+ 渲染函数 hostile 字面量。 */
      ['(function(){ document.getElementById("parentalSupervisionChild").value = "kid1"; })()', "supervision child stub prime"],
      ['renderSupervisionPanels(null, document.createElement("div"))', "renderSupervisionPanels(null)"],
      ['renderSupervisionUsage({totalSeconds:null,days:[{date:null,seconds:null}]}, document.createElement("div"))', "renderSupervisionUsage(hostile literal)"],
      ['renderSupervisionUsage(null, document.createElement("div"))', "renderSupervisionUsage(null)"],
      ['renderSupervisionLessons({items:[{courseId:null,title:null,totalLessons:null,completedLessons:null,progressPercent:null}],totalCompleted:null}, document.createElement("div"))', "renderSupervisionLessons(hostile literal)"],
      ['renderSupervisionAssignments({items:[{assignmentId:null,courseId:null,title:null,dueAt:null,status:null,score:null,maxScore:null,submittedAt:null,overdue:null}],counts:null}, document.createElement("div"))', "renderSupervisionAssignments(hostile literal)"],
      ['renderSupervisionAssignments(null, document.createElement("div"))', "renderSupervisionAssignments(null)"],
      ['renderSupervisionExams({items:[{examId:null,courseId:null,title:null,bestScore:null,attempts:[{attemptNo:null,status:null,score:null,submittedAt:null}]}]}, document.createElement("div"))', "renderSupervisionExams(hostile literal)"],
      /* 2026-12-16 LRN-09（成绩簿区块六批）：child stub 预填（hostile 阶段 loadGradebook 走 fetch+render 全路径）+ 渲染函数 hostile 字面量。 */
      ['(function(){ document.getElementById("parentalGradebookChild").value = "kid1"; })()', "gradebook child stub prime"],
      ['renderGradebookPanels(null, document.createElement("div"))', "renderGradebookPanels(null)"],
      ['renderGradebookPanels({childUserId:null,courseId:null,from:null,to:null,scoringCriteria:null,courses:[{courseId:null,title:null,assignments:[{assignmentId:null,title:null,status:null,score:null,maxScore:null,submittedAt:null,gradedAt:null}],exams:[{examId:null,title:null,bestScore:null,maxScore:null,attemptsCount:null,gradedAt:null}],trend:[{date:null,at:null,kind:null,itemId:null,title:null,score:null,attemptNo:null}]}],totals:null}, document.createElement("div"))', "renderGradebookPanels(hostile literal)"],
      ['renderGradebookCourse({courseId:null,title:null,assignments:[{assignmentId:null,title:null,status:null,score:null,maxScore:null,submittedAt:null,gradedAt:null}],exams:[{examId:null,title:null,bestScore:null,maxScore:null,attemptsCount:null,gradedAt:null}],trend:[{date:null,at:null,kind:null,itemId:null,title:null,score:null,attemptNo:null}]}, document.createElement("div"))', "renderGradebookCourse(hostile literal)"],
      ['renderGradebookTrend([{date:null,at:null,kind:null,itemId:null,title:null,score:null,attemptNo:null}], document.createElement("div"))', "renderGradebookTrend(hostile literal)"],
      ['renderGradebookTrend(null, document.createElement("div"))', "renderGradebookTrend(null)"],
      ['renderGradebookTotals({assignments:null,gradedAssignments:null,exams:null,gradedExams:null,avgAssignmentScore:null,avgExamBestScore:null}, document.createElement("div"))', "renderGradebookTotals(hostile literal)"],
      ['renderGradebookTotals(null, document.createElement("div"))', "renderGradebookTotals(null)"],
      /* ---- 2026-12-16 KTV 批（音乐 KTV 模式；lyrics 形状=MusicLyricsEndpoints.view 实读：lines[{timeMs,text}]+offsetMs+lyrics raw）---- */
      ['(function(){ const n0 = document.body.children.length; openKtv("t1","S"); if (document.body.children.length !== n0 + 1) throw new Error("ktv overlay not appended to body"); })()', "openKtv builds overlay"],
      ['(function(){ const box = document.createElement("div"); renderKtvLyrics(box, [{timeMs:1000,text:"第一句"},{timeMs:5000,text:"第二句"}], 200); if (box.children.length !== 2) throw new Error("ktv lines=" + box.children.length); ktvPaint(1); })()', "renderKtvLyrics happy literal"],
      ['renderKtvLyrics(document.createElement("div"), [{timeMs:null,text:null},{timeMs:"x",text:"y"}], null)', "renderKtvLyrics hostile literal"],
      ['(function(){ ktvTimeUpdate(); ktvSyncProgress(); closeKtv(); })()', "ktv sync/close (gate: non-current track)"],
      /* ---- 2026-12-17 其他域 P0 批（音乐最近播放 + 阅读器目录/高亮；形状=MusicPlaybackService.recent 行 / Navigation.toc 树实读） ---- */
      ['(function(){ const box = document.createElement("div"); renderMusicHistoryRows(box, [{trackId:"t1",title:"S",artistName:"A",albumName:"B",positionSeconds:30,durationSeconds:200,lastPlayedAt:"2026-12-16T10:00:00"}]); if (box.children.length !== 1) throw new Error("history rows=" + box.children.length); })()', "renderMusicHistoryRows happy literal"],
      ['renderMusicHistoryRows(document.createElement("div"), [{trackId:null,title:null,artistName:null,albumName:null,positionSeconds:null,durationSeconds:null,lastPlayedAt:null}])', "renderMusicHistoryRows hostile literal"],
      ['renderMusicHistoryRows(document.createElement("div"), null)', "renderMusicHistoryRows(null)"],
      ['(function(){ const box = document.createElement("div"); renderReaderToc(box, [{label:"第一章",href:"c1.xhtml",subitems:[{label:"1.1",href:"c1.xhtml#s1",subitems:[]}]}]); if (box.children.length !== 2) throw new Error("toc rows=" + box.children.length); })()', "renderReaderToc happy nested literal"],
      ['renderReaderToc(document.createElement("div"), [{label:null,href:null,subitems:null}])', "renderReaderToc hostile literal"],
      ['renderReaderToc(document.createElement("div"), null)', "renderReaderToc(null)"],
      ['HX.readerAnnotate.onEpubReady(null, null, null)', "onEpubReady null guard"],
      /* ---- 2026-12-17 媒体域批（歌词 1:N；形状=MusicLyricsEndpoints listLyrics/view 实读：data.items[] 主版本在前）---- */
      ['(function(){ const box = document.createElement("div"); renderLyricLinesBox(box, [{timeMs:1000,text:"第一句"},{timeMs:5000,text:"第二句"}], 200); if (box.children.length !== 1) throw new Error("lines wrap=" + box.children.length); if (box.children[0].children.length !== 2) throw new Error("line rows=" + box.children[0].children.length); })()', "renderLyricLinesBox happy literal"],
      ['renderLyricLinesBox(document.createElement("div"), [{timeMs:null,text:null},{text:"x"}], null)', "renderLyricLinesBox hostile literal"],
      ['(function(){ const sel = buildLyricVersionSelect([{lang:null,format:"lrc"},{lang:"en",format:"lrc"}], "en", function(){}); if (sel.children.length !== 2) throw new Error("version options=" + sel.children.length); if (sel.value !== "1") throw new Error("pref restore value=" + sel.value); })()', "buildLyricVersionSelect happy literal"],
      ['(function(){ const sel = buildLyricVersionSelect(null, null, null); if (sel.children.length !== 0) throw new Error("hostile options=" + sel.children.length); })()', "buildLyricVersionSelect hostile literal"],
      ['(function(){ if (versionLabel({lang:"en"}) !== "en") throw new Error("en label"); if (!versionLabel({lang:null})) throw new Error("original label"); })()', "versionLabel original/translation literal"],
      ['(function(){ const box = document.createElement("div"); renderKtvBilingual(box, [{timeMs:1000,text:"第一句"}], 200, [{text:"First line"}]); if (box.children.length !== 1) throw new Error("bilingual rows=" + box.children.length); const wrap = box.children[0]; if (wrap.children.length !== 2) throw new Error("bilingual pair=" + wrap.children.length); })()', "renderKtvBilingual happy literal"],
      ['renderKtvBilingual(document.createElement("div"), [{timeMs:null}], null, [{text:null},null])', "renderKtvBilingual hostile literal"],
      /* ---- 2026-12-17 第279轮 FE-01（relTime 轮子替换）：新实现（Intl.RelativeTimeFormat）行为探针——
         null/空串/不可解析直通/未来钳制等义/分钟桶（harness 语言=zh-CN）；hostile 覆盖由既有渲染探针（null 时间戳经 relTime）承担 ---- */
      ['(function(){ if (relTime(null) !== "-") throw new Error("null=" + relTime(null)); if (relTime("") !== "-") throw new Error("empty"); if (relTime("###") !== "###") throw new Error("unparseable=" + relTime("###")); if (relTime(new Date(Date.now()).toISOString()) !== relTime(new Date(Date.now() + 86400000).toISOString())) throw new Error("future clamp"); var p = relTime(new Date(Date.now() - 3 * 60000 - 500).toISOString()); if (!/分钟/.test(p)) throw new Error("minute bucket=" + p); })()', "relTime edges (FE-01 Intl)"],
      /* ---- 2026-12-17 第278轮·界面整备批（列表平铺切换）：四域平铺渲染器字面量 probes（happy/hostile/null 三形态） ---- */
      ['renderVideoTiles([{id:"v1",titleRaw:"T",objectKey:"a.mp4",libraryId:"L1",fileSize:1048576}])', "renderVideoTiles happy literal"],
      ['renderVideoTiles([{id:null,titleRaw:null,objectKey:null,libraryId:null,fileSize:null}])', "renderVideoTiles hostile literal"],
      ['renderVideoTiles(null)', "renderVideoTiles(null)"],
      ['renderMusicTracks([{id:"t1",title:"S",artistName:"A",albumName:"B",trackNo:1,favoriteTime:null}])', "renderMusicTracks happy literal"],
      ['renderMusicTracks([{id:null,title:null,artistName:null,albumName:null,trackNo:null,favoriteTime:"x"}])', "renderMusicTracks hostile literal"],
      ['renderMusicTracks(null)', "renderMusicTracks(null)"],
      ['renderBookTiles([{id:"b1",title:"T",author:"AU",format:"pdf",readStatus:"want"}])', "renderBookTiles happy literal"],
      ['renderBookTiles([{id:null,title:null,author:null,format:null,readStatus:null}])', "renderBookTiles hostile literal"],
      ['renderBookTiles(null)', "renderBookTiles(null)"],
      ['renderDocsTiles([{id:"d1",title:"D",format:"md",tags:["x"]}])', "renderDocsTiles happy literal"],
      ['renderDocsTiles([{id:null,title:null,format:null,tags:null}])', "renderDocsTiles hostile literal"],
      ['renderDocsTiles(null)', "renderDocsTiles(null)"],
      /* ---- 2026-12-17 第280轮·全局chrome修复批（R2 行钮收编）：row-overflow.js 溢出菜单助手 probes（新文件四件套接线；
         行钮收编后的行渲染由既有 loadMusic/loadShelf/loadVideoItems fns 双阶段覆盖） ---- */
      ['(function(){ var b = mkRowMoreBtn(function(){ return [{label:"x",fn:function(){}}]; }); if (!b) throw new Error("no btn"); if (b.textContent.indexOf("更多") !== 0) throw new Error("label=" + b.textContent); })()', "mkRowMoreBtn builds more button"],
      ['openRowOverflow([{label:"y",fn:null},{label:null},null])', "openRowOverflow mixed null-safe"],
      /* ---- 2026-12-17 第281轮·照片查看器批（js/photo-viewer.js 新文件四件套接线；showDetail 已改接查看器层，
         开启/拉取/关闭全路径由既有 showDetail fn 双阶段覆盖；以下为查看器渲染核字面量 probes——
         stub children 累积语义 → 增量断言）---- */
      ['(function(){ var st = document.getElementById("pvStage"); HX.photoViewer.renderDetail({photo:{objectKey:"a/k.jpg"},categories:[{name:"c"}],annotations:[{body:"n",regionX:0.5,regionY:0.5}]}); if (st.children.length !== 1) throw new Error("stage children=" + st.children.length); HX.photoViewer.renderMeta({photo:{objectKey:"a/k.jpg"},categories:[{name:"c"}],annotations:[{body:"n",regionX:0.2,regionY:0.3}]}, "ph1"); var nm = document.getElementById("pvName"); if (String(nm.textContent).indexOf("k.jpg") < 0) throw new Error("pvName=" + nm.textContent); })()', "pvRenderDetail/renderMeta happy literal"],
      ['HX.photoViewer.renderDetail({photo:{objectKey:"a.jxl",format:"jxl"},categories:null,annotations:null})', "pvRenderDetail jxl fallback literal"],
      ['HX.photoViewer.renderDetail({photo:{format:"heic"},categories:null,annotations:null})', "pvRenderDetail heic literal"],
      ['HX.photoViewer.renderDetail(null)', "pvRenderDetail(null)"],
      ['HX.photoViewer.renderMeta(null, "ph1")', "pvRenderMeta(null)"],
      ['HX.photoViewer.renderMeta({photo:null,categories:null,annotations:null}, "ph1")', "pvRenderMeta hostile literal"],
      ['(function(){ HX.photoViewer.close(); HX.photoViewer.close(); })()', "pv close idempotent"],
      /* ---- 2026-12-17 第281轮·侧栏创建流批（js/sidebar-create.js 新文件四件套接线；组头＋建相册/相册行＋与分类行＋内联建分类——
         stub DOM 无 insertAdjacentElement/parentNode → 编辑器行跳过挂载，probes 验证入口函数字面量安全空转；
         创建/刷新链由既有 loadAlbums/loadPhotos fns 双阶段承担）---- */
      ['HX.sidebarCreate.openAlbumEditor()', "sc openAlbumEditor safe"],
      ['HX.sidebarCreate.openCatUnderAlbum("al1", document.getElementById("albumTreeBody"))', "sc openCatUnderAlbum literal"],
      ['HX.sidebarCreate.openCatUnderCategory("c1", "al1", 1, document.getElementById("albumTreeBody"))', "sc openCatUnderCategory literal"],
      ['(function(){ HX.sidebarCreate.closeEditor(); HX.sidebarCreate.closeEditor(); })()', "sc closeEditor idempotent"],
      /* ---- 2026-12-17 第282轮·全功能可用性根治批：流级探针（delivery-flow-gate R1——入口 handler 真被调→状态真变→API 桩收到正确请求→失败路径有反馈；
         桩 DOM 本轮升级：classList 实态/监听记录+fire/insertAdjacentElement 挂载/innerHTML="" 清 children/__FETCH_LOG 请求日志/__FORCE_FAIL 定向失败/异步探针 await）---- */
      ['(async function(){ __FETCH_LOG.length = 0; var row = HX.sidebarCreate.openAlbumEditor(); if (!row) throw new Error("editor not opened"); var input = row.children[0]; if (!input) throw new Error("no input"); input.value = "ZZ-验证相册探针"; input.fire("keydown", { key: "Enter", preventDefault: function(){}, stopPropagation: function(){} }); await __flush(12); var post = __FETCH_LOG.filter(function(r){ return r.url === "/api/vision/albums" && r.method === "POST"; }); if (!post.length) throw new Error("POST /api/vision/albums not seen"); var body = JSON.parse(post[0].body); if (body.name !== "ZZ-验证相册探针") throw new Error("body.name=" + body.name); if (HX.sidebarCreate.editorOpen()) throw new Error("editor should close on success"); var tb = document.getElementById("toastBox"); var found = tb.children.some(function(t){ return String(t.textContent).indexOf("相册已创建") >= 0; }); if (!found) throw new Error("success toast missing"); })()', "sc album create happy flow (POST+close+toast)"],
      ['(async function(){ __FORCE_FAIL.push("/api/vision/albums"); __FETCH_LOG.length = 0; var row = HX.sidebarCreate.openAlbumEditor(); if (!row) throw new Error("editor not opened"); var input = row.children[0]; input.value = "ZZ-失败探针"; input.fire("keydown", { key: "Enter", preventDefault: function(){}, stopPropagation: function(){} }); await __flush(12); __FORCE_FAIL.length = 0; if (!HX.sidebarCreate.editorOpen()) throw new Error("editor should stay on failure"); var tb = document.getElementById("toastBox"); var found = tb.children.some(function(t){ return String(t.textContent).indexOf("创建相册失败") >= 0; }); if (!found) throw new Error("failure toast missing"); })()', "sc album create failure (stay+toast)"],
      ['(async function(){ var real = HX.photos.createAlbum; HX.photos.createAlbum = undefined; var row = HX.sidebarCreate.openAlbumEditor(); if (!row) throw new Error("editor not opened"); var input = row.children[0]; input.value = "ZZ-守卫探针"; input.fire("keydown", { key: "Enter", preventDefault: function(){}, stopPropagation: function(){} }); await __flush(6); HX.photos.createAlbum = real; if (!HX.sidebarCreate.editorOpen()) throw new Error("editor should stay when createAlbum missing"); var tb = document.getElementById("toastBox"); var found = tb.children.some(function(t){ return String(t.textContent).indexOf("创建相册失败") >= 0; }); if (!found) throw new Error("guard toast missing"); })()', "sc createAlbum missing guard (toast+stay)"],
      ['(async function(){ __FETCH_LOG.length = 0; var anchor = document.createElement("div"); var row = HX.sidebarCreate.openCatUnderAlbum("al1", anchor); if (!row) throw new Error("editor not opened"); var input = row.children[0]; input.value = "ZZ-探针分类"; input.fire("keydown", { key: "Enter", preventDefault: function(){}, stopPropagation: function(){} }); await __flush(16); var post = __FETCH_LOG.filter(function(r){ return r.url === "/api/vision/albums/al1/categories" && r.method === "POST"; }); if (!post.length) throw new Error("POST categories not seen"); var body = JSON.parse(post[0].body); if (body.name !== "ZZ-探针分类") throw new Error("body.name=" + body.name); if (body.parentId !== null) throw new Error("parentId should be null, got " + JSON.stringify(body.parentId)); if (HX.sidebarCreate.editorOpen()) throw new Error("editor should close on success"); })()', "sc cat under album (parentId=null POST+close)"],
      ['(async function(){ __FETCH_LOG.length = 0; var anchor = document.createElement("div"); var row = HX.sidebarCreate.openCatUnderCategory("c1", "al1", 1, anchor); if (!row) throw new Error("editor not opened"); var input = row.children[0]; input.value = "ZZ-探针子分类"; input.fire("keydown", { key: "Enter", preventDefault: function(){}, stopPropagation: function(){} }); await __flush(16); var post = __FETCH_LOG.filter(function(r){ return r.url === "/api/vision/albums/al1/categories" && r.method === "POST"; }); if (!post.length) throw new Error("POST categories not seen"); var body = JSON.parse(post[0].body); if (body.parentId !== "c1") throw new Error("parentId should be c1, got " + JSON.stringify(body.parentId)); if (HX.sidebarCreate.editorOpen()) throw new Error("editor should close on success"); })()', "sc cat under category (parentId=cat POST+close)"],
      ['(function(){ HX.sidebarCreate.closeEditor(); var r = HX.sidebarCreate.openCatUnderAlbum("", document.createElement("div")); if (r !== null) throw new Error("should return null without album"); if (HX.sidebarCreate.editorOpen()) throw new Error("editor should not open"); var tb = document.getElementById("toastBox"); var found = tb.children.some(function(t){ return String(t.textContent).indexOf("请先选择一个相册") >= 0; }); if (!found) throw new Error("guard toast missing"); })()', "sc cat guard (no album → toast+null)"],
      ['(function(){ var called = []; var b = mkRowMoreBtn(function(){ return [{ label: "act-a", fn: function(){ called.push("a"); } }, { label: "act-b", fn: null }]; }); b.onclick(); var mb = document.getElementById("modalBody"); var bodyDiv = mb.children[0]; if (!bodyDiv || bodyDiv.children.length !== 2) throw new Error("menu rows=" + (bodyDiv ? bodyDiv.children.length : "none")); bodyDiv.children[0].children[0].onclick(); if (called.length !== 1 || called[0] !== "a") throw new Error("handler calls=" + called.length); bodyDiv.children[1].children[0].onclick(); })()', "row-overflow menu (open+item click+handler)"],
      ['(async function(){ var p = HX.photos.pickAlbumDialog({ title: "probe" }); var mb = document.getElementById("modalBody"); var sel = mb.children[0]; if (!sel || !sel.children.length) throw new Error("no album options"); sel.value = "al1"; var bar = mb.children[mb.children.length - 1]; bar.children[0].onclick(); var hit = await p; if (!hit || hit.id !== "al1") throw new Error("pick result=" + JSON.stringify(hit)); })()', "pickAlbumDialog existing pick (resolve album)"],
      ['(async function(){ __FETCH_LOG.length = 0; var p = HX.photos.pickAlbumDialog({ title: "probe2" }); var mb = document.getElementById("modalBody"); mb.children[0].value = "__new_album__"; mb.children[mb.children.length - 1].children[0].onclick(); await __flush(4); var mb2 = document.getElementById("modalBody"); var input = mb2.children[0].children[0]; input.value = "ZZ-新相册探针"; mb2.children[mb2.children.length - 1].children[0].onclick(); await p; await __flush(8); var post = __FETCH_LOG.filter(function(r){ return r.url === "/api/vision/albums" && r.method === "POST"; }); if (!post.length) throw new Error("new album POST not seen"); var body = JSON.parse(post[0].body); if (body.name !== "ZZ-新相册探针") throw new Error("body.name=" + body.name); })()', "pickAlbumDialog new-album path (POST name)"],
      ['(async function(){ var p = HX.photos.pickCatDialog({ title: "probe3" }); var mb = document.getElementById("modalBody"); var sel = mb.children[0]; if (!sel || !sel.children.length) throw new Error("no cat options"); sel.value = sel.children[0].value; mb.children[mb.children.length - 1].children[0].onclick(); var hit = await p; if (!hit) throw new Error("pick null"); })()', "pickCatDialog pick (resolve category)"],
      ['(async function(){ document.getElementById("modal").classList.add("hide"); lbOpen(["ph1", "ph2"], 0); await HX.photoViewer.show("ph1"); if (!HX.photoViewer.__live.open.get()) throw new Error("viewer not open"); var root = document.getElementById("photoViewer"); if (root.classList.contains("hide")) throw new Error("viewer root hidden"); var pos = document.getElementById("pvPos"); if (pos.textContent !== "1 / 2") throw new Error("pos=" + pos.textContent); __fireDoc("keydown", { key: "ArrowRight", preventDefault: function(){}, stopPropagation: function(){} }); await __flush(8); if (pos.textContent !== "2 / 2") throw new Error("nav pos=" + pos.textContent); __fireDoc("keydown", { key: "Escape", preventDefault: function(){}, stopPropagation: function(){} }); if (HX.photoViewer.__live.open.get()) throw new Error("viewer should close on Esc"); if (!root.classList.contains("hide")) throw new Error("viewer root should hide on close"); })()', "photo-viewer flow (show+chrome+nav+Esc)"],
      ['(async function(){ photoCategoryId = ""; var inp = document.getElementById("photoUpload"); inp.files = [{ name: "probe-a.jpg", arrayBuffer: async function(){ return new Uint8Array([1, 2, 3]).buffer; } }]; __FETCH_LOG.length = 0; await uploadPhotos(inp); var up = __FETCH_LOG.filter(function(r){ return r.url.indexOf("/api/vision/upload?") === 0; }); if (up.length !== 1) throw new Error("uploads=" + up.length); if (up[0].url.indexOf("categoryId=") >= 0) throw new Error("categoryId present without category: " + up[0].url); if (up[0].url.indexOf("filename=probe-a.jpg") < 0) throw new Error("filename missing: " + up[0].url); if (up[0].method !== "POST") throw new Error("method=" + up[0].method); })()', "upload no-category path (URL shape)"],
      ['(async function(){ photoCategoryId = "c1"; var inp = document.getElementById("photoUpload"); inp.files = [{ name: "probe-b.jpg", arrayBuffer: async function(){ return new Uint8Array([9]).buffer; } }]; __FETCH_LOG.length = 0; await uploadPhotos(inp); photoCategoryId = ""; var up = __FETCH_LOG.filter(function(r){ return r.url.indexOf("/api/vision/upload?") === 0; }); if (up.length !== 1) throw new Error("uploads=" + up.length); if (up[0].url.indexOf("categoryId=c1") < 0) throw new Error("categoryId missing: " + up[0].url); })()', "upload with-category path (URL shape)"],
      ['(async function(){ HX.viewMode.set("music", "flat"); if (HX.viewMode.get("music") !== "flat") throw new Error("persist flat"); if (localStorage.getItem("hermitix_view_music") !== "flat") throw new Error("ls key"); var wrap = document.getElementById("musicTableWrap"), grid = document.getElementById("musicTileGrid"); var flat = HX.viewMode.useFlat("music"); if (!flat) throw new Error("useFlat false"); if (!wrap.classList.contains("hide")) throw new Error("wrap should hide in flat"); if (grid.classList.contains("hide")) throw new Error("grid should show in flat"); HX.viewMode.set("music", "list"); var f2 = HX.viewMode.useFlat("music"); if (f2) throw new Error("useFlat list true"); if (wrap.classList.contains("hide")) throw new Error("wrap should show in list"); if (!grid.classList.contains("hide")) throw new Error("grid should hide in list"); HX.viewMode.apply("music", "flat"); if (HX.viewMode.get("music") !== "flat") throw new Error("apply persist"); await __flush(10); if (!wrap.classList.contains("hide")) throw new Error("loadMusic flat render should hide table wrap"); HX.viewMode.set("music", "list"); })()', "view-mode persist+container mutual exclusion+apply"],
      /* ---- 2026-12-18 第283轮·全页清扫批：列表平铺覆盖补全（C）流级探针 + 用户动作静默 catch 清零（D）失败反馈探针 ---- */
      ['(function(){ if (HX.listFlat.mode("playlists") !== "flat") throw new Error("playlists default mode=" + HX.listFlat.mode("playlists")); if (HX.listFlat.mode("wants") !== "flat") throw new Error("wants default mode=" + HX.listFlat.mode("wants")); if (HX.listFlat.mode("notif") !== "list") throw new Error("notif default mode=" + HX.listFlat.mode("notif")); var pc = document.getElementById("playlistManageList"); HX.listFlat.sync("playlists"); if (!pc.classList.contains("flat")) throw new Error("playlist container flat class missing"); var nc = document.getElementById("notifViewList"); HX.listFlat.sync("notif"); if (nc.classList.contains("flat")) throw new Error("notif list mode must not have flat class"); HX.listFlat.setMode("playlists", "list"); HX.listFlat.sync("playlists"); if (pc.classList.contains("flat")) throw new Error("flat class should drop in list mode"); if (localStorage.getItem("hermitix_view_playlists") !== "list") throw new Error("persist=" + localStorage.getItem("hermitix_view_playlists")); HX.listFlat.setMode("playlists", "flat"); HX.listFlat.sync("playlists"); })()', "list-flat defaults+container class sync (playlists/wants/notif)"],
      ['(function(){ HX.listFlat.setMode("history", "flat"); var grid = document.getElementById("historyTileGrid"); var wrap = document.getElementById("historyTableWrap"); if (HX.listFlat.renderHistory([{ itemId: "item-1234567890abcdef", positionSeconds: 65, durationSeconds: 3600, lastPlayedAt: "2026-12-12T10:00:00" }], true) !== true) throw new Error("flat render should return true"); if (grid.children.length !== 1) throw new Error("tiles=" + grid.children.length); if (!wrap.classList.contains("hide")) throw new Error("wrap should hide in flat"); if (HX.listFlat.renderHistory([{ itemId: null, positionSeconds: null, durationSeconds: null, lastPlayedAt: null }], true) !== true) throw new Error("hostile flat render"); HX.listFlat.setMode("history", "list"); if (HX.listFlat.renderHistory([{ itemId: "x" }], true) !== false) throw new Error("list mode should return false"); if (wrap.classList.contains("hide")) throw new Error("wrap should show in list"); HX.listFlat.setMode("history", "flat"); })()', "renderHistory flat/hostile/list literals"],
      ['(async function(){ HX.listFlat.setMode("history", "flat"); __FETCH_LOG.length = 0; await loadPlaybackHistory(); await __flush(10); var hit = __FETCH_LOG.filter(function(r){ return r.url.indexOf("/api/playback/history") === 0; }); if (!hit.length) throw new Error("history endpoint not seen"); var grid = document.getElementById("historyTileGrid"); if (!grid.children.length) throw new Error("history tiles empty in flat flow"); var wrap = document.getElementById("historyTableWrap"); if (!wrap.classList.contains("hide")) throw new Error("wrap should hide in flat flow"); })()', "history flat flow (reload+endpoint+cards+container)"],
      ['(async function(){ __FORCE_REJECT.push("/api/notifications/"); await HX.notif.loadNotifications(); var list = document.getElementById("notifViewList"); var row = list.children[0]; if (!row) throw new Error("no notif rows rendered"); var ops = row.children[2]; var btn = ops && ops.children[0]; if (!btn) throw new Error("no markRead btn"); var tb = document.getElementById("toastBox"); var n0 = tb.children.length; btn.onclick(); await __flush(6); __FORCE_REJECT.length = 0; var found = tb.children.slice(n0).some(function(t){ return String(t.textContent).indexOf("操作失败") >= 0; }); if (!found) throw new Error("markRead failure toast missing"); })()', "notif markRead failure toast (D fix catch path)"],
      ['(async function(){ __FORCE_REJECT.push("/api/parental/family-children"); await loadParental(); __FORCE_REJECT.length = 0; var m = document.getElementById("parentalMsg"); if (String(m.textContent).indexOf("加载失败") < 0) throw new Error("parental network-failure msg missing: " + m.textContent); })()', "parental children network failure msg (D fix catch path)"],
      ['(async function(){ __FORCE_REJECT.push("/api/emulator-profiles"); var tb = document.getElementById("toastBox"); var n0 = tb.children.length; await loadGameProfiles(); await __flush(6); __FORCE_REJECT.length = 0; var found = tb.children.slice(n0).some(function(t){ return String(t.textContent).indexOf("加载失败") >= 0; }); if (!found) throw new Error("games profiles failure toast missing"); })()', "games profiles network failure toast (D fix catch path)"],
      /* ---- 2026-12-18 第286轮审计修复批（C1-1 拆块）：js/settings-storage.js 字面量 probes（表单默认值/保存守卫/
         测试连接流/编辑缺失回退；spScope* 助手留 HX.settings，loadStorageProfiles 全路径由 fns 双阶段覆盖） ---- */
      ['(function(){ var v = HX.settingsStorage.storageFormValues(); if (v.pathStyle !== true || v.enabled !== true || v.scope !== "global") throw new Error("form defaults"); })()', "settings-storage formValues literal"],
      ['(async function(){ await HX.settingsStorage.saveStorageProfile(null); var m = document.getElementById("spMsg"); if (String(m.textContent).indexOf("必填") < 0) throw new Error("guard msg missing: " + m.textContent); })()', "settings-storage save guard (empty form)"],
      ['(async function(){ __FETCH_LOG.length = 0; await HX.settingsStorage.testStorageProfile("p1"); await __flush(4); var hit = __FETCH_LOG.filter(function(r){ return r.url === "/api/storage/profiles/p1/test" && r.method === "POST"; }); if (!hit.length) throw new Error("test endpoint not seen"); })()', "settings-storage test flow (POST /test)"],
      ['(async function(){ HX.settingsStorage.editStorageProfile("nope"); await __flush(10); var m = document.getElementById("spMsg"); if (String(m.textContent).indexOf("不存在") < 0) throw new Error("missing msg: " + m.textContent); })()', "settings-storage edit missing profile fallback"],
      /* 平铺模式预填：其后 hostile 阶段全部 load* 函数走平铺渲染分支（useFlat→容器互斥显隐+平铺渲染；第283轮追加 history 平铺分支） */
      ['(function(){ ["video","music","books","docs"].forEach(function(d){ localStorage.setItem("hermitix_view_" + d, "flat"); }); localStorage.setItem("hermitix_view_history", "flat"); })()', "prime flat view mode for hostile phase"]],
  },
  media: {
    html: path.join(__dirname, "..", "plugins", "media", "src", "main", "resources", "web", "index.html"),
    canned: "MEDIA",
    /* 转码控件移除批：syncProfileUI 随左侧转码控件删除；loadProfiles 保留（拉取→缓存，供音轨派生）。
       注：本页脚本已 CSP 外置（/static/*.js），harness 收集不到（NO_SCRIPT_FOUND，基线实跑确认），清单为名义入口。 */
    fns: ["checkHealth", "loadCategories", "renderCategoryTree", "updateCatPath",
      "loadItems", "renderItems", "loadProfiles", "buildCategoryTree",
      "fmtSize", "fmtDuration"],
    probes: [
      ['renderItems()', "renderItems(repeat)"],
      ['buildCategoryTree([{id:"c1",name:"cat"},{id:"c2",name:"sub",parent:"c1"}])', "buildCategoryTree(arg)"]],
  },
};
const PAGE = PAGES[process.argv[2]] || PAGES.console;
const HTML = process.argv[3] || PAGE.html;

/* 第282轮·桩 DOM 升级（delivery-flow-gate R1：探针须走真实代码路径，只 stub 网络边界）：
 * classList 实态（className 字符串驱动）+ addEventListener 记录/fire 派发 + insertAdjacentElement/parentNode
 * 挂载 + innerHTML="" 清空 children（浏览器语义；旧桩累积 children 致模态探针误读）。 */
function makeEl(tag) {
  const el = {
    tagName: (tag || "div").toUpperCase(), children: [], attrs: {}, dataset: {}, style: {},
    setAttribute(k, v) { this.attrs[k] = String(v); },
    getAttribute(k) { return this.attrs[k]; },
    removeAttribute(k) { delete this.attrs[k]; },
    appendChild(c) { this.children.push(c); if (c && typeof c === "object") c.parentNode = this; return c; },
    removeChild(c) { const i = this.children.indexOf(c); if (i >= 0) this.children.splice(i, 1); if (c) c.parentNode = null; },
    remove() { if (this.parentNode && typeof this.parentNode.removeChild === "function") this.parentNode.removeChild(this); },
    insertAdjacentElement(pos, node) { this.children.push(node); if (node && typeof node === "object") node.parentNode = this; return node; },
    querySelector() { return makeEl(); },
    querySelectorAll() { return []; },
    _listeners: {},
    addEventListener(t, fn) { if (typeof fn !== "function") return; (this._listeners[t] = this._listeners[t] || []).push(fn); },
    removeEventListener(t, fn) { const a = this._listeners[t]; if (!a) return; const i = a.indexOf(fn); if (i >= 0) a.splice(i, 1); },
    fire(t, ev) { (this._listeners[t] || []).slice().forEach(fn => fn.call(this, ev || { type: t })); },
    dispatchEvent(ev) { if (ev && ev.type) this.fire(ev.type, ev); return true; },
    focus() {}, blur() {}, click() { this.fire("click", { type: "click", target: this }); },
    textContent: "", value: "", title: "", className: "", id: "",
    tabIndex: 0, disabled: false, checked: false, href: "", type: "", alt: "", src: "",
    parentNode: null, nextSibling: null, firstChild: null,
  };
  /* className 字符串为唯一事实源（渲染器大量直接 className= 赋值；classList 每次操作实时解析，两通道互不覆盖）。 */
  const clsParts = () => String(el.className || "").split(/\s+/).filter(Boolean);
  const clsWrite = (fn) => { const s = new Set(clsParts()); fn(s); el.className = [...s].join(" "); };
  el.classList = {
    add(...cs) { clsWrite(s => cs.forEach(c => s.add(c))); },
    remove(...cs) { clsWrite(s => cs.forEach(c => s.delete(c))); },
    toggle(c, force) { const has = clsParts().includes(c); const want = force === undefined ? !has : !!force; if (want) clsWrite(s => s.add(c)); else clsWrite(s => s.delete(c)); return want; },
    contains(c) { return clsParts().includes(c); },
  };
  let _html = "";
  Object.defineProperty(el, "innerHTML", {
    get() { return _html; },
    set(v) { _html = String(v); if (_html === "") el.children.length = 0; },
    configurable: true,
  });
  return el;
}

const els = {};
/* 第282轮：document 级监听记录（__fireDoc 派发——查看器 Esc/←→ 等 document keydown 流程探针用）。 */
const docListeners = {};
const documentStub = {
  getElementById: (id) => els[id] || (els[id] = makeEl()),
  createElement: (t) => makeEl(t),
  querySelector: () => makeEl(),
  querySelectorAll: () => [],
  addEventListener(t, fn) { if (typeof fn !== "function") return; (docListeners[t] = docListeners[t] || []).push(fn); },
  removeEventListener(t, fn) { const a = docListeners[t]; if (!a) return; const i = a.indexOf(fn); if (i >= 0) a.splice(i, 1); },
  fire(t, ev) { (docListeners[t] || []).slice().forEach(fn => fn.call(documentStub, ev || { type: t })); },
  activeElement: null,
  head: makeEl("head"), body: makeEl("body"),
};
/* 第282轮：fetch 桩请求日志 + 定向失败开关（流程探针断言「API 桩收到正确请求/失败路径有反馈」）。 */
const FETCH_LOG = [];
const FORCE_FAIL = [];
/* 第283轮：定向网络失败开关——fetch 直接 reject（区别于 FORCE_FAIL 的 ok:false 响应）；
 * D 类修复（用户动作 catch 补反馈）的探针须走 catch 路径，只有 reject 能触发。 */
const FORCE_REJECT = [];

const store = {};
const localStorageStub = {
  getItem: (k) => (k in store ? store[k] : null),
  setItem: (k, v) => { store[k] = String(v); },
  removeItem: (k) => { delete store[k]; },
};

/* Canned responses mirror the REAL shapes verified against dev01 (see T7b family notes).
 * Adding a new endpoint to the console means adding its verified shape here. */
const CANNED = [
  ["/api/auth/login", { code: "ok", data: { access: "tok", refresh: "ref", expires_in: 1800 } }],
  ["/api/auth/refresh", { code: "ok", data: { access: "tok2", refresh: "ref2" } }],
  ["/health", { code: "ok", data: { status: "UP", readiness: "UP",
    checks: {
      media: { state: "UP", metrics: { mediaItems: 2, activeTranscodeJobs: 0 } },
      vision: { state: "UP", metrics: { photos: 0 } },
      music: { state: "UP", metrics: { tracks: 0 } },
      book: { state: "UP", metrics: { books: 3 } },
      docs: { state: "UP", metrics: { documents: 9 } },
      learn: { state: "UP", metrics: { datasource: "ok" } }
    },
    plugins: [{ id: "media-plugin", version: "0.1.0", state: "STARTED" }] } }],
  /* 第 203 轮：checks 六域补齐为 dev01 实测形态（此前仅 media，磁贴运行时校验无从断言） */
  ["/api/libraries", { code: "ok", data: [{ id: "L1", name: "lib", type: "movie" }] }],
  ["/api/media", { code: "ok", data: { items: [{ id: "i1", titleRaw: "<b>x</b>", objectKey: "a.mp4",
    libraryId: "L1", fileSize: 1048576, mimeType: "video/mp4" }], total: 1 } }],
  ["/api/transcode?limit=20", [{ id: "tk-abcdef0123456789", profile: "p", status: "running", progress: 42 }]],
  ["/api/transcode/tk-abcdef0123456789", { id: "tk-abcdef0123456789", profile: "p", status: "running", progress: 42 }],
  ["/api/transcode/profiles", { code: "ok", data: [{ id: "pr1", name: "h264" }] }],
  ["/api/playback/history", [{ itemId: "item-1234567890abcdef", positionSeconds: 65,
    durationSeconds: 3600, lastPlayedAt: "2026-12-12T10:00:00" }]],
  /* ---- 2026-12-16 KTV 批（音乐 KTV 模式；形状=MusicLyricsEndpoints.view 实读：lines 仅 lrc 下发+offsetMs 校准+lyrics raw。顺序=specific-before-general，cannedFor 首匹配即返）---- */
  /* ---- 2026-12-17 媒体域批（歌词 1:N）：/lyrics/list 版本清单=MusicLyricsEndpoints.listLyrics 实读（data.items[]，主版本在前；原文 lang=null+译文 lang=en）。list 必须先于单数 /lyrics（startsWith 首匹配） ---- */
  ["/api/music/tracks/t1/lyrics/list", { code: "ok", data: { items: [ { trackId: "t1", format: "lrc", source: "sidecar", lang: null, offsetMs: 200, lyrics: "[00:01.00]第一句\n[00:05.00]第二句", lines: [{ timeMs: 1000, text: "第一句" }, { timeMs: 5000, text: "第二句" }] }, { trackId: "t1", format: "lrc", source: "upload", lang: "en", offsetMs: 200, lyrics: "[00:01.00]First\n[00:05.00]Second", lines: [{ timeMs: 1000, text: "First" }, { timeMs: 5000, text: "Second" }] } ] } }],
  ["/api/music/tracks/t1/lyrics", { code: "ok", data: { trackId: "t1", format: "lrc", source: "manual", lang: null, offsetMs: 200, lyrics: "[00:01.00]第一句\n[00:05.00]第二句", lines: [{ timeMs: 1000, text: "第一句" }, { timeMs: 5000, text: "第二句" }] } }],
  /* ---- 2026-12-17 其他域 P0 批（音乐最近播放；形状=MusicPlaybackService.recent 视图契约实读：行含 trackId/title/artistName/albumName/positionSeconds/durationSeconds/lastPlayedAt；specific-before-general） ---- */
  ["/api/music/playback/history", { code: "ok", data: [{ trackId: "t1", title: "S", artistName: "A", albumName: "B", positionSeconds: 30, durationSeconds: 200, lastPlayedAt: "2026-12-16T10:00:00" }] }],
  ["/api/music/tracks", { code: "ok", data: { items: [{ id: "t1", title: "S", artistName: "A", albumName: "B", trackNo: 1 }] } }],
  /* ---- 2026-12-17 第282轮·全功能可用性根治批：各域管理页 tree/playlist 端点形状（fns 扩容实跑暴露缺口；
     形状=前端契约实读：loadBookCatManage/loadDocTagManage 读 body.data 树数组；loadPlaylistManage 读 data||items 数组。
     顺序=specific-before-general：tree 必须先于裸 /api/books 与 /api/docs 前缀匹配）---- */
  ["/api/books/categories/tree", { code: "ok", data: [{ id: "bc1", name: "书分类", children: [{ id: "bc2", name: "子分类", children: [] }] }] }],
  ["/api/docs/tags/tree", { code: "ok", data: [{ id: "dt1", name: "标签", children: [] }] }],
  ["/api/music/playlists", { code: "ok", data: [{ id: "pl1", name: "歌单", storageProfileId: null }] }],
  ["/api/books", { code: "ok", data: { items: [{ id: "b1", title: "T", author: "AU", format: "pdf" }] } }],
  ["/api/books/b1/progress", { code: "ok", data: { percent: 40, position: "" } }],
  ["/api/vision/photos", { code: "ok", data: { items: [{ id: "ph1", objectKey: "k.jpg", takenAt: "2026-12-12T09:00:00" }] } }],
  ["/api/vision/albums", { code: "ok", data: [{ id: "al1", name: "trip" }] }],
  ["/api/vision/dates", { code: "ok", data: ["2026-12-12"] }],
  ["/api/vision/categories", { code: "ok", data: [{ id: "c1", name: "cat", photoCount: 3 }] }],
  ["/api/docs", { code: "ok", data: { items: [{ id: "d1", title: "D", format: "md", tags: ["x"] }] } }],
  ["/api/learn/decks", { code: "ok", data: [{ id: "dk1", name: "deck1" }] }],
  ["/api/learn/decks/dk1/cards", { code: "ok", data: [{ id: "c1", deckId: "dk1", front: "F", back: "B" }] }],
  ["/api/learn/review", { code: "ok", data: { items: [{ id: "c1", deckId: "dk1", front: "F", back: "B", intervalDays: 2 }], count: 1 } }],
  ["/api/learn/review/c1", { code: "ok", data: { intervalDays: 3 } }],
  ["/api/learn/stats", { code: "ok", data: { items: [{ day: "2026-12-12", reviews: 3, correct: 2 }] } }],
  /* ---- G6 LMS（B5 课程子导航；形状=B2/B3 端点实读：pageOf {items,limit,offset} + camelCase 视图。顺序=specific-before-general，cannedFor 首匹配即返）---- */
  ["/api/learn/courses/c1/members", { code: "ok", data: { items: [{ id: "m1", courseId: "c1", userId: "u2", role: "student", status: "active", updatedAt: "2026-12-16T10:00:00+08:00", rev: 0 }], limit: 50, offset: 0 } }],
  /* ---- G6 B5b（LMS 深化批；形状=B2/B3 端点实读 chapterView/lessonView/resourceView/submissionView/examView/attemptView/answerView。顺序=specific-before-general）---- */
  ["/api/learn/courses/c1/chapters", { code: "ok", data: { items: [{ id: "ch1", courseId: "c1", title: "第一章", sortIndex: 0, updatedAt: "2026-12-15T09:00:00+08:00", rev: 0 }], limit: 50, offset: 0 } }],
  ["/api/learn/lessons/l1/resources", { code: "ok", data: { items: [{ id: "rs1", lessonId: "l1", resourceDomain: "media", resourceRef: "item-123", resourceRole: "primary", sortIndex: 0, note: null, updatedAt: "2026-12-15T09:00:00+08:00", rev: 0 }], limit: 50, offset: 0 } }],
  ["/api/learn/assignments/a1/submissions", { code: "ok", data: { items: [{ id: "sb1", assignmentId: "a1", enrollmentId: "e2", userId: "u9", version: 1, contentText: "我的作业", fileKey: null, url: null, status: "submitted", submittedAt: "2026-12-16T08:00:00+08:00", score: null, feedback: null, gradedBy: null, gradedAt: null, updatedAt: "2026-12-16T08:00:00+08:00", rev: 1 }, { id: "sb2", assignmentId: "a1", enrollmentId: "e3", userId: "u10", version: 1, contentText: null, fileKey: "f.docx", url: null, status: "graded", submittedAt: "2026-12-16T08:10:00+08:00", score: 88, feedback: "不错", gradedBy: "3", gradedAt: "2026-12-16T09:00:00+08:00", updatedAt: "2026-12-16T09:00:00+08:00", rev: 2 }], limit: 50, offset: 0 } }],
  ["/api/learn/exams/x1/attempts", { code: "ok", data: { items: [{ id: "at1", examId: "x1", userId: "u9", attemptNo: 1, status: "submitted", startedAt: "2026-12-16T09:05:00+08:00", submittedAt: "2026-12-16T09:30:00+08:00", durationUsedSec: 1500, score: null, updatedAt: "2026-12-16T09:30:00+08:00", rev: 1 }, { id: "at2", examId: "x1", userId: "u10", attemptNo: 1, status: "graded", startedAt: "2026-12-16T09:05:00+08:00", submittedAt: "2026-12-16T09:25:00+08:00", durationUsedSec: 1200, score: 75, updatedAt: "2026-12-16T09:26:00+08:00", rev: 3 }], limit: 50, offset: 0 } }],
  ["/api/learn/exams/x1/questions", { code: "ok", data: { items: [{ id: "q1", examId: "x1", kind: "single_choice", stem: "1+1=?", optionsJson: "[\"1\",\"2\",\"3\"]", answerJson: "\"2\"", score: 10, sortIndex: 0, explanation: null, updatedAt: "2026-12-15T09:00:00+08:00", rev: 0 }, { id: "q2", examId: "x1", kind: "multi_choice", stem: "偶数?", optionsJson: "[\"2\",\"3\",\"4\"]", answerJson: "[\"2\",\"4\"]", score: 10, sortIndex: 1, explanation: null, updatedAt: "2026-12-15T09:00:00+08:00", rev: 0 }, { id: "q3", examId: "x1", kind: "true_false", stem: "地球是圆的?", optionsJson: null, answerJson: "\"true\"", score: 10, sortIndex: 2, explanation: null, updatedAt: "2026-12-15T09:00:00+08:00", rev: 0 }, { id: "q4", examId: "x1", kind: "fill_blank", stem: "中国首都是__", optionsJson: null, answerJson: "\"北京\"", score: 10, sortIndex: 3, explanation: null, updatedAt: "2026-12-15T09:00:00+08:00", rev: 0 }, { id: "q5", examId: "x1", kind: "short_answer", stem: "简述学习目的", optionsJson: null, answerJson: null, score: 20, sortIndex: 4, explanation: null, updatedAt: "2026-12-15T09:00:00+08:00", rev: 0 }], limit: 50, offset: 0 } }],
  ["/api/learn/exams/x1", { code: "ok", data: { id: "x1", courseId: "c1", title: "考试一", description: null, durationMinutes: 30, maxScore: 100, passScore: 60, attemptsAllowed: 1, openAt: "2026-12-20T09:00:00+08:00", closeAt: "2026-12-20T10:00:00+08:00", shuffleQuestions: 0, updatedAt: "2026-12-15T09:00:00+08:00", rev: 0, questions: [{ id: "q1", examId: "x1", kind: "single_choice", stem: "1+1=?", optionsJson: "[\"1\",\"2\",\"3\"]", answerJson: "\"2\"", score: 10, sortIndex: 0, explanation: null, updatedAt: "2026-12-15T09:00:00+08:00", rev: 0 }, { id: "q5", examId: "x1", kind: "short_answer", stem: "简述学习目的", optionsJson: null, answerJson: null, score: 20, sortIndex: 4, explanation: null, updatedAt: "2026-12-15T09:00:00+08:00", rev: 0 }] } }],
  ["/api/learn/attempts/at1/answers", { code: "ok", data: { items: [{ id: "an1", attemptId: "at1", questionId: "q1", responseJson: "\"2\"", awardedScore: null, gradedBy: null, gradedAt: null, updatedAt: "2026-12-16T09:10:00+08:00", rev: 0 }], limit: 50, offset: 0 } }],
  ["/api/learn/attempts/at1", { code: "ok", data: { id: "at1", examId: "x1", userId: "u9", attemptNo: 1, status: "submitted", startedAt: "2026-12-16T09:05:00+08:00", submittedAt: "2026-12-16T09:30:00+08:00", durationUsedSec: 1500, score: null, updatedAt: "2026-12-16T09:30:00+08:00", rev: 1 } }],
  ["/api/learn/courses/c1", { code: "ok", data: { id: "c1", ownerUserId: "3", title: "课程一", subtitle: null, description: "D", coverKey: null, subject: "数学", gradeLevel: "G7", category: "econ", tags: ["intro", "micro"], difficulty: "beginner", status: "published", visibility: "family", estimatedMinutes: 60, publishedAt: "2026-12-16T09:00:00+08:00", createdAt: "2026-12-15T09:00:00+08:00", updatedAt: "2026-12-16T09:00:00+08:00", rev: 2, chapters: [{ id: "ch1", title: "第一章", sortIndex: 0, lessons: [{ id: "l1", chapterId: "ch1", courseId: "c1", title: "课时一", kind: "reading", sortIndex: 0, durationMinutes: 10, required: 1, updatedAt: "2026-12-15T09:00:00+08:00", rev: 0 }] }] } }],
  ["/api/learn/courses", { code: "ok", data: { items: [{ id: "c1", ownerUserId: "3", title: "课程一", subtitle: null, subject: "数学", gradeLevel: "G7", category: "econ", tags: ["intro", "micro"], difficulty: "beginner", status: "published", visibility: "family", estimatedMinutes: 60, publishedAt: "2026-12-16T09:00:00+08:00", createdAt: "2026-12-15T09:00:00+08:00", updatedAt: "2026-12-16T09:00:00+08:00", rev: 2, totalLessons: 1, completedLessons: 1, progressPercent: 100 }, { id: "c2", ownerUserId: "9", title: "课程二", subtitle: null, subject: null, gradeLevel: null, category: null, tags: [], difficulty: null, status: "draft", visibility: "private", estimatedMinutes: null, publishedAt: null, createdAt: "2026-12-15T10:00:00+08:00", updatedAt: "2026-12-15T10:00:00+08:00", rev: 0, totalLessons: 0, completedLessons: 0, progressPercent: 0 }], limit: 50, offset: 0 } }],
  ["/api/learn/progress", { code: "ok", data: { items: [{ id: "p1", enrollmentId: "e1", lessonId: "l1", status: "completed", progressPercent: 100, positionStr: null, startedAt: "2026-12-16T09:10:00+08:00", completedAt: "2026-12-16T09:20:00+08:00", updatedAt: "2026-12-16T09:20:00+08:00", rev: 1 }], limit: 50, offset: 0 } }],
  ["/api/learn/enrollments", { code: "ok", data: { items: [{ id: "e1", courseId: "c1", userId: "3", status: "active", enrolledAt: "2026-12-16T09:00:00+08:00", completedAt: null, updatedAt: "2026-12-16T09:00:00+08:00", rev: 0 }], limit: 50, offset: 0 } }],
  ["/api/learn/assignments", { code: "ok", data: { items: [{ id: "a1", courseId: "c1", lessonId: "l1", title: "作业一", description: null, submissionType: "text", dueAt: "2026-12-31T23:59:59+08:00", maxScore: 100, allowLate: 0, updatedAt: "2026-12-15T09:00:00+08:00", rev: 0 }], limit: 50, offset: 0 } }],
  ["/api/learn/exams", { code: "ok", data: { items: [{ id: "x1", courseId: "c1", title: "考试一", description: null, durationMinutes: 30, maxScore: 100, passScore: 60, attemptsAllowed: 1, openAt: "2026-12-20T09:00:00+08:00", closeAt: "2026-12-20T10:00:00+08:00", shuffleQuestions: 0, updatedAt: "2026-12-15T09:00:00+08:00", rev: 0 }], limit: 50, offset: 0 } }],
  /* ---- COM-12 B4（家长控制治理 UI；形状=B2/B3 端点实读：family-children/policies/usage/ratings。顺序=specific-before-general）---- */
  ["/api/parental/family-children", { code: "ok", data: { children: [{ childUserId: "kid1", guardianUserId: "dad", status: "active", createdAt: "2026-12-16T10:00:00", updatedAt: "2026-12-16T10:00:00" }] } }],
  ["/api/parental/policies", { code: "ok", data: { policies: [{ childUserId: "kid1", enabled: true, dailyLimitMinutes: 60, extensionMinutes: 30, windows: [{ days: [6, 7], startMin: 600, endMin: 1260 }], allowedDomains: ["media", "learn"], maxAgeRating: 2, pinSet: false, pinUpdatedAt: null, rev: 0 }] } }],
  ["/api/parental/usage", { code: "ok", data: { childUserId: "kid1", from: "2026-12-10", to: "2026-12-16", days: [{ date: "2026-12-16", domain: "media", seconds: 120 }, { date: "2026-12-16", domain: "learn", seconds: 60 }] } }],
  /* ---- LRN-10 L3（学习督导区块五；形状=L2 督导端点实读：usage{totalSeconds,days}/lessons{items,totalCompleted}/assignments{items,counts}/exams{items}）---- */
  ["/api/learn/supervision", { code: "ok", data: { childUserId: "kid1", from: "2026-12-10", to: "2026-12-16", usage: { totalSeconds: 900, days: [{ date: "2026-12-15", seconds: 300 }, { date: "2026-12-16", seconds: 600 }] }, lessons: { items: [{ courseId: "c1", title: "课程一", totalLessons: 2, completedLessons: 1, progressPercent: 50 }], totalCompleted: 1 }, assignments: { items: [{ assignmentId: "a1", courseId: "c1", title: "作业一", dueAt: "2026-12-31T23:59:59+08:00", status: "submitted", score: null, maxScore: 100, submittedAt: "2026-12-16T08:00:00+08:00", overdue: false }, { assignmentId: "a2", courseId: "c1", title: "作业二", dueAt: "2026-12-10T00:00:00+08:00", status: "not_submitted", score: null, maxScore: 100, submittedAt: null, overdue: true }], counts: { submitted: 1, graded: 0, notSubmitted: 1, overdue: 1 } }, exams: { items: [{ examId: "x1", courseId: "c1", title: "考试一", bestScore: 88, attempts: [{ attemptNo: 1, status: "submitted", score: null, submittedAt: "2026-12-16T09:30:00+08:00" }, { attemptNo: 2, status: "graded", score: 88, submittedAt: "2026-12-16T09:25:00+08:00" }] }] } } }],
  /* ---- LRN-09（成绩簿区块六；形状=L2 成绩簿端点实读：scoringCriteria 留痕+courses[{courseId,title,assignments,exams,trend}]+totals。顺序=specific-before-general）---- */
  ["/api/learn/gradebook", { code: "ok", data: { childUserId: "kid1", courseId: null, from: "2026-12-10", to: "2026-12-16", scoringCriteria: "highest", courses: [{ courseId: "c1", title: "课程一", assignments: [{ assignmentId: "a1", title: "作业一", status: "graded", score: 90, maxScore: 100, submittedAt: "2026-12-16T08:00:00+08:00", gradedAt: "2026-12-16T09:00:00+08:00" }], exams: [{ examId: "x1", title: "考试一", bestScore: 88, maxScore: 100, attemptsCount: 2, gradedAt: "2026-12-16T09:25:00+08:00" }], trend: [{ date: "2026-12-15", at: "2026-12-15T10:00:00+08:00", kind: "exam", itemId: "x1", title: "考试一", score: 88, attemptNo: 2 }, { date: "2026-12-16", at: "2026-12-16T09:00:00+08:00", kind: "assignment", itemId: "a1", title: "作业一", score: 90 }] }], totals: { assignments: 1, gradedAssignments: 1, exams: 1, gradedExams: 1, avgAssignmentScore: 90.0, avgExamBestScore: 88.0 } } }],
  ["/api/parental/ratings", { code: "ok", data: { page: 1, size: 200, total: 1, items: [{ domain: "media", itemId: "i1", ageRating: 2, updatedAt: "2026-12-16T10:00:00" }] } }],
  /* ---- 游戏域（2026-12-15 功能点复盘批；形状以 dev01 实测为准）---- */
  ["/api/games", { code: "ok", data: [{ id: "g1", title: "G", systemName: "PSP", source: "manual", favorite: false, hasRom: false, tags: [{ id: "tg1", name: "t" }], state: { status: "unplayed", playSeconds: 0 } }] }],
  ["/api/emulators/templates", { code: "ok", data: [{ id: "tpl-ra-win", name: "RetroArch", systemName: "多系统", os: "windows", arch: "x64", romExtensions: "zip;nes", releaseCount: 1 }] }],
  ["/api/emulator-profiles", { code: "ok", data: [{ id: "p1", name: "RA", systemName: "多系统", os: "windows", arch: "x64", executablePath: "C:/ra/retroarch.exe" }] }],
  ["/api/devices", { code: "ok", data: [{ id: "d1", name: "dev", os: "windows", arch: "x64", cachedCores: [{ templateId: "tpl-ra-win", version: "1.0" }], lastSeenAt: "2026-12-15T10:00:00" }] }],
  ["/api/rooms", { code: "ok", data: [{ code: "123456", status: "waiting", hostId: "3", guestId: null, hostReady: false, guestReady: false }] }],
  ["/api/auth/me", { code: "ok", data: { id: 3, username: "u" } }],
  ["/api/audit/events", { code: "ok", data: { events: [{ occurredAt: "2026-12-12T09:17:37",
    eventType: "LOGIN", actorUserId: "3", detailJson: "{}" }], total: 1 } }],
  /* ---- 2026-12-18 第283轮·全页清扫批（通知列表平铺探针）：通知列表形状=NotificationsEndpoints 实读（data.{items,total,unreadCount}；
     行含 id/title/body/severity/category/occurredAt/readAt）。specific key（?unreadOnly= 前缀）——不撞 unread-count/read-all/clear 端点。 ---- */
  ["/api/notifications?unreadOnly=", { code: "ok", data: { items: [{ id: "n1", title: "T", body: "B", severity: "info", category: "system", occurredAt: "2026-12-17T10:00:00", readAt: null }], total: 1, unreadCount: 1 } }],
  ["/api/vision/photo/ph1", { code: "ok", data: { photo: { objectKey: "k.jpg" }, categories: [{ name: "cat" }], annotations: [{ body: "note", regionX: 0.5, regionY: 0.5 }] } }],
  /* ---- media player page shapes (verified against dev01; player page list/health/profiles) ---- */
  ["/api/categories", { code: "ok", data: [{ id: "c1", name: "cat", parent: null }, { id: "c2", name: "sub", parent: "c1" }] }],
  ["/api/media/i1/play", { code: "ok", data: { url: "http://x/v.mp4" } }],
  ["/api/playback/record", { code: "ok", data: {} }],
  ["/api/auth/pair", { code: "ok", data: { pairId: "p1", pin: "1234" } }],
  ["/api/auth/pair/p1", { code: "ok", data: { pairId: "p1", status: "PENDING" } }],
];
/* Hostile variants (null/missing fields, empty arrays) - the exact class that produced
 * the P1/books-format crashes. Phase 2 re-runs every entry point against these. */
const HOSTILE = {
  "/api/media": { code: "ok", data: { items: [{ id: "h1", titleRaw: null, objectKey: null, libraryId: null, fileSize: null }], total: 1 } },
  /* ---- KTV 批 hostile（lyrics 缺字段降级：lines/lyrics/offsetMs 全 null →「暂无歌词」兜底路径；顺序=specific-before-general）---- */
  /* ---- 2026-12-17 媒体域批 hostile（list items 全字段 null →「暂无歌词」降级；list 先于单数）---- */
  "/api/music/tracks/t1/lyrics/list": { code: "ok", data: { items: [{ trackId: null, format: null, source: null, lang: null, offsetMs: null, lyrics: null, lines: null }] } },
  "/api/music/tracks/t1/lyrics": { code: "ok", data: { format: null, lines: null, lyrics: null, offsetMs: null } },
  /* ---- 2026-12-17 其他域 P0 批 hostile（音乐最近播放 null/缺字段降级；顺序=specific-before-general，与 CANNED 同纪律） ---- */
  "/api/music/playback/history": { code: "ok", data: [{ trackId: null, title: null, artistName: null, albumName: null, positionSeconds: null, durationSeconds: null, lastPlayedAt: null }] },
  "/api/music/tracks": { code: "ok", data: { items: [{ id: "h2", title: null, artistName: null, albumName: null, trackNo: null }] } },
  /* ---- 第282轮 hostile：tree/playlist 降级形状（null children/全字段 null）---- */
  "/api/books/categories/tree": { code: "ok", data: [{ id: null, name: null, children: null }] },
  "/api/docs/tags/tree": { code: "ok", data: null },
  "/api/music/playlists": { code: "ok", data: [{ id: null, name: null, storageProfileId: null }] },
  "/api/books": { code: "ok", data: { items: [{ id: "h3", title: null, author: null, format: null }] } },
  "/api/books/h3/progress": { code: "ok", data: null },
  "/api/vision/photos": { code: "ok", data: { items: [{ id: "h4", objectKey: null, takenAt: null }] } },
  "/api/docs": { code: "ok", data: { items: [{ id: "h5", title: null, format: null, tags: null }] } },
  "/api/learn/decks": { code: "ok", data: [{ id: "h6", name: null }] },
  "/api/learn/decks/h6/cards": { code: "ok", data: [] },
  "/api/learn/review": { code: "ok", data: { items: [], count: 0 } },
  "/api/learn/stats": { code: "ok", data: { items: [] } },
  /* ---- G6 LMS hostile（B5；null/缺字段/空集降级。顺序=specific-before-general，与 CANNED 同纪律）---- */
  "/api/learn/courses/c1/members": { code: "ok", data: { items: [] } },
  /* ---- G6 B5b hostile（null/缺字段/空集降级。顺序=specific-before-general，与 CANNED 同纪律）---- */
  "/api/learn/courses/c1/chapters": { code: "ok", data: { items: null } },
  "/api/learn/lessons/l1/resources": { code: "ok", data: { items: [{ id: null, resourceDomain: null, resourceRef: null, resourceRole: null, note: null }] } },
  "/api/learn/assignments/a1/submissions": { code: "ok", data: { items: [{ id: null, userId: null, version: null, status: null, submittedAt: null, score: null, contentText: null, fileKey: null, url: null, feedback: null }] } },
  "/api/learn/exams/x1/attempts": { code: "ok", data: { items: null } },
  "/api/learn/exams/x1/questions": { code: "ok", data: { items: [{ id: null, kind: null, stem: null, optionsJson: null, answerJson: null, score: null }] } },
  "/api/learn/exams/x1": { code: "ok", data: { id: "x1", courseId: null, title: null, description: null, durationMinutes: null, maxScore: null, passScore: null, attemptsAllowed: null, openAt: null, closeAt: null, shuffleQuestions: null, questions: null } },
  "/api/learn/attempts/at1/answers": { code: "ok", data: { items: null } },
  "/api/learn/attempts/at1": { code: "ok", data: { id: "at1", examId: null, userId: null, attemptNo: null, status: null, startedAt: null, score: null } },
  "/api/learn/courses/h-c1": { code: "ok", data: { id: "h-c1", ownerUserId: null, title: null, subtitle: null, subject: null, gradeLevel: null, category: null, tags: null, difficulty: null, status: null, visibility: null, estimatedMinutes: null, publishedAt: null, createdAt: null, updatedAt: null, rev: null, chapters: [{ id: null, title: null, lessons: null }] } },
  "/api/learn/courses/c1": { code: "ok", data: { id: "c1", title: null, status: null, visibility: null, ownerUserId: null, category: null, tags: null, difficulty: null, chapters: null } },
  "/api/learn/courses": { code: "ok", data: { items: [{ id: "h-c1", title: null, subtitle: null, subject: null, gradeLevel: null, category: null, tags: null, difficulty: null, status: null, visibility: null, ownerUserId: null, totalLessons: null, completedLessons: null, progressPercent: null }], limit: null, offset: null } },
  "/api/learn/progress": { code: "ok", data: null },
  "/api/learn/enrollments": { code: "ok", data: { items: null } },
  "/api/learn/assignments": { code: "ok", data: { items: [{ id: null, title: null, submissionType: null, dueAt: null, maxScore: null, allowLate: null }] } },
  "/api/learn/exams": { code: "ok", data: { items: null } },
  /* ---- COM-12 B4 hostile（null/缺字段/空集降级。顺序=specific-before-general，与 CANNED 同纪律）---- */
  "/api/parental/family-children": { code: "ok", data: { children: [{ childUserId: null, guardianUserId: null, status: null, createdAt: null, updatedAt: null }] } },
  "/api/parental/policies": { code: "ok", data: { policies: [{ childUserId: null, enabled: null, dailyLimitMinutes: null, extensionMinutes: null, windows: null, allowedDomains: null, maxAgeRating: null, pinSet: null, pinUpdatedAt: null, rev: null }] } },
  "/api/parental/usage": { code: "ok", data: { days: [{ date: null, domain: null, seconds: null }] } },
  /* ---- LRN-10 L3 hostile（null 面板降级）---- */
  "/api/learn/supervision": { code: "ok", data: { childUserId: null, from: null, to: null, usage: null, lessons: null, assignments: null, exams: null } },
  /* ---- LRN-09 hostile（null 成绩簿降级；课程集 null→EmptyState 路径）---- */
  "/api/learn/gradebook": { code: "ok", data: { childUserId: null, courseId: null, from: null, to: null, scoringCriteria: null, courses: null, totals: null } },
  "/api/parental/ratings": { code: "ok", data: { items: [{ domain: null, itemId: null, ageRating: null, updatedAt: null }], total: null } },
  "/api/audit/events": { code: "ok", data: { events: [{ occurredAt: null, eventType: null, actorUserId: null, detailJson: null }], total: 1 } },
  "/api/notifications?unreadOnly=": { code: "ok", data: { items: [{ id: null, title: null, body: null, severity: null, category: null, occurredAt: null, readAt: null }], total: null, unreadCount: null } },
  "/api/transcode?limit=20": [{ id: null, profile: null, status: null, progress: null }],
  "/api/transcode/null": { id: null, profile: null, status: null, progress: null },
  "/api/playback/history": [{ itemId: null, positionSeconds: null, durationSeconds: null, lastPlayedAt: null }],
  "/api/vision/albums": { code: "ok", data: [{ id: "h7", name: null }] },
  "/api/games": { code: "ok", data: [{ id: null, title: null, systemName: null, source: null, favorite: null, hasRom: null, tags: null, state: null }] },
  "/api/emulators/templates": { code: "ok", data: [{ id: null, name: null, systemName: null, os: null, arch: null, romExtensions: null, releaseCount: null }] },
  "/api/emulator-profiles": { code: "ok", data: [{ id: null, name: null, systemName: null, os: null, arch: null, executablePath: null }] },
  "/api/devices": { code: "ok", data: [{ id: null, name: null, os: null, arch: null, cachedCores: null, lastSeenAt: null }] },
  "/api/rooms": { code: "ok", data: [{ code: null, status: null, hostId: null, guestId: null, hostReady: null, guestReady: null }] },
  "/api/categories": { code: "ok", data: [{ id: null, name: null, parent: null }] },
};
let HOSTILE_MODE = false;
function cannedFor(url) {
  const u = String(url);
  const withQuery = u.indexOf("?") >= 0;
  const head = withQuery ? u.slice(0, u.indexOf("?")) : u;
  if (HOSTILE_MODE) {
    for (const k of Object.keys(HOSTILE)) { if (u === k || u.startsWith(k) || head === k) return HOSTILE[k]; }
  }
  for (const [k, v] of CANNED) { if (u === k || u.startsWith(k)) return v; }
  for (const [k, v] of CANNED) { if (head === k.split("?")[0]) return v; }
  return { code: "ok", data: {} };
}

const sandbox = {
  console,
  setTimeout, clearTimeout, setInterval, clearInterval,
  Date, Math, Number, String, Array, Object, JSON, RegExp, Error, TypeError, ReferenceError,
  parseInt, parseFloat, isNaN, encodeURIComponent, decodeURIComponent,
  document: documentStub,
  localStorage: localStorageStub,
  location: { hash: "", href: "http://x/console", assign() {} },
  window: { addEventListener() {}, ePub: undefined, open() {}, location: { hash: "" } },
  navigator: { userAgent: "render-harness" },
  Blob: Blob,
  URL: { createObjectURL: () => "blob:mock-" + Math.random(), revokeObjectURL() {} },
  /* 2026-12-15：游戏域用了 URLSearchParams 与房间信令用 WebSocket——浏览器原生，stub 补齐 */
  URLSearchParams: function (init) {
    const self = this; self._p = [];
    self.set = (k, v) => { self._p = self._p.filter(x => x[0] !== k); self._p.push([String(k), String(v)]); };
    self.get = (k) => { const f = self._p.find(x => x[0] === String(k)); return f ? f[1] : null; };
    self.toString = () => self._p.map(x => encodeURIComponent(x[0]) + "=" + encodeURIComponent(x[1])).join("&");
  },
  WebSocket: function () { this.readyState = 0; this.send = () => {}; this.close = () => {}; },
  prompt: () => "",
  alert: () => {},
  fetch: async (url, opts) => {
    const u = String(url);
    FETCH_LOG.push({ url: u, method: (opts && opts.method) || "GET", body: opts && opts.body != null ? String(opts.body) : null });
    if (FORCE_REJECT.some(f => u.indexOf(f) === 0)) {
      return Promise.reject(new TypeError("probe forced network failure"));
    }
    if (FORCE_FAIL.some(f => u.indexOf(f) === 0)) {
      return { ok: false, status: 500, json: async () => ({ code: "error", message: "probe forced failure" }), text: async () => "{}", blob: async () => new Blob([]) };
    }
    return {
      ok: true, status: 200,
      json: async () => cannedFor(u),
      text: async () => JSON.stringify(cannedFor(u)),
      blob: async () => new Blob([JSON.stringify(cannedFor(u))]),
    };
  },
  XMLHttpRequest: function () {
    const self = this;
    this.open = () => {};
    this.setRequestHeader = () => {};
    this.upload = {};
    this.send = () => setTimeout(() => { if (self.onload) self.onload(); }, 0);
    this.status = 200;
  },
};
sandbox.globalThis = sandbox;
sandbox.window.document = documentStub;
/* 第282轮：流程探针工具面（请求日志/定向失败/document 事件派发/微任务排空）。 */
sandbox.__FETCH_LOG = FETCH_LOG;
sandbox.__FORCE_FAIL = FORCE_FAIL;
sandbox.__FORCE_REJECT = FORCE_REJECT;
sandbox.__fireDoc = (t, ev) => documentStub.fire(t, ev);
sandbox.__flush = (n) => new Promise((resolve) => { let i = 0; const step = () => { if (i++ >= (n || 8)) { resolve(); return; } setTimeout(step, 0); }; setTimeout(step, 0); });

const ctx = vm.createContext(sandbox);
const html = fs.readFileSync(HTML, "utf8");
// 第 155 轮：CSP 合规外置后主脚本是 app.js（HTML 只剩 script src 引用）→ 拼装执行体。
// 2026-12-16 批1（主册 §3.6）：app.js 模块化拆分后，按文档顺序收集全部 /console/*.js 外链脚本拼接执行
//（i18n → core → shell → domain-* → view-* → app 引导；IIFE 命名空间，vm 不支持 ESM 故不选 ES modules）。
const parts = [];
// 仅控制台主页（以 /console/app.js 引用为标识）走多脚本收集；media 播放器页（引 /static/player.js，
// 拆分前 harness 即 NO_SCRIPT_FOUND）保持旧路径零回归。
if (html.indexOf('<script src="/console/app.js"') >= 0) {
  const scriptRe = /<script src="(\/console\/[^"]+\.js)"[^>]*>/g;
  let sm;
  while ((sm = scriptRe.exec(html)) !== null) {
    const rel = sm[1].replace(/^\/console\//, "");
    const jsPath = path.join(path.dirname(HTML), rel);
    if (!fs.existsSync(jsPath)) { console.log("MISSING_SCRIPT " + jsPath); process.exit(1); }
    parts.push(fs.readFileSync(jsPath, "utf8"));
  }
}
let spa = parts.join("\n;\n");
if (!spa) {
  const m = html.match(/<script src="\/console\/(app\.js)"[^>]*>/);
  if (html.indexOf("<script>") >= 0) {
    const s = html.indexOf("<script>");
    const e = html.lastIndexOf("</script>");
    spa = html.slice(s + 8, e);
  } else if (m) {
    const jsPath = HTML.replace(/index\.html$/, m[1]);
    if (!fs.existsSync(jsPath)) { console.log("MISSING_APP_JS " + jsPath); process.exit(1); }
    spa = fs.readFileSync(jsPath, "utf8");
  }
}
if (!spa) {
  console.log("NO_SCRIPT_FOUND in " + HTML);
  process.exit(1);
}
try {
  vm.runInContext(spa, ctx, { filename: "console-spa.js" });
  console.log("SPA_LOADED_OK (" + spa.length + " bytes)");
} catch (err) {
  console.log("SPA_LOAD_FAIL: " + err.message);
  process.exit(1);
}

/* Entry points come from the page config above; a new view or renderer is added there. */
const FNS = PAGE.fns;
const PROBES = PAGE.probes;
/* 2026-12-16 批1（主册 §3.6）：fns 两级解析——先全局（app.js 别名表暴露，唯一事实源），
   ReferenceError 时回退 HX.<ns>.<fn> 查找（兜底保险；28 fns 清单不改名）。 */
function resolveFn(name) {
  try { return vm.runInContext("(" + name + ")", ctx); }
  catch (e) {
    /* 第283轮修：vm 上下文抛出的 ReferenceError 与宿主类跨 realm 不同源——e instanceof ReferenceError 恒 false
     * （实测确认），回退查找从未生效（既有 28 fns 全靠 app.js 全局别名掩盖）；改按错误名判定。 */
    if (e && e.name === "ReferenceError" && sandbox.HX) {
      for (const ns of Object.keys(sandbox.HX)) {
        const f = sandbox.HX[ns] && sandbox.HX[ns][name];
        if (typeof f === "function") return f;
      }
    }
    throw e;
  }
}
(async () => {
  const errs = [];
  for (const f of FNS) {
    try {
      const fn = resolveFn(f);
      if (typeof fn !== "function") { errs.push(f + ": NOT_A_FUNCTION"); continue; }
      await fn();
    } catch (err) {
      errs.push(f + ": " + err.constructor.name + " " + err.message);
    }
  }
  for (const [code, label] of PROBES) {
    try {
      const rv = vm.runInContext(code, ctx);
      /* 第282轮：异步流程探针支持——探针表达式返回 Promise 则等待完成（流级探针异步链）。 */
      if (rv && typeof rv.then === "function") await rv;
    }
    catch (err) { errs.push(label + ": " + (err && err.message ? err.message : String(err))); }
  }
  if (errs.length) {
    console.log("RENDER_ERRORS=" + errs.length);
    errs.forEach(x => console.log("  " + x));
    process.exit(1);
  }
  /* Phase 2: hostile data (nulls / missing fields / empty arrays) - the P1/books-format
   * crash class. Every entry point must survive degraded payloads. */
  HOSTILE_MODE = true;
  const hostileErrs = [];
  for (const f of FNS) {
    try {
      const fn = resolveFn(f);
      if (typeof fn !== "function") continue;
      await fn();
    } catch (err) {
      hostileErrs.push(f + "[hostile]: " + err.constructor.name + " " + err.message);
    }
  }
  if (hostileErrs.length) {
    console.log("HOSTILE_RENDER_ERRORS=" + hostileErrs.length);
    hostileErrs.forEach(x => console.log("  " + x));
    process.exit(1);
  }
  console.log("RENDER_ALL_OK (" + FNS.length + " fns + " + PROBES.length + " arg-probes, happy + hostile, page=" + (process.argv[2] || "console") + ")");
  process.exit(0);
})();
