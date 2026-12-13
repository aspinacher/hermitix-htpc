/* ===== i18n.js（第242轮）：控制台多语言基础设置 =====
 * - 默认简体中文（zh-CN）；可选 English（en）。
 * - HTML 侧：元素加 data-i18n="key"（文本）或 data-i18n-attr="placeholder:key,title:key"（属性）。
 * - JS 侧：t("key") 取文案；缺失时回退 key 本身（便于盘点未覆盖项）。
 * - 语言选择持久化 localStorage.hermitix_lang；<html lang> 同步。
 * 新增文案的流程：先在本文件两个语言块加 key，再在 HTML/JS 引用。
 */
(function () {
  "use strict";

  var DICT = {
    "zh-CN": {
      "app.title": "Hermitix 控制台",
      "app.console": "控制台",
      "app.brand": "Hermitix",
      "top.service": "服务正常",
      "top.serviceDown": "服务异常",
      "top.domain": "域",
      "top.user": "账户",
      "top.lang": "语言",
      "top.lang.zh": "中文",
      "top.lang.en": "English",
      "nav.home": "首页",
      "nav.photos": "图片",
      "nav.video": "视频",
      "nav.music": "音乐",
      "nav.books": "书籍",
      "nav.docs": "文档",
      "nav.learn": "学习",
      "nav.settings": "设置",
      "nav.about": "关于",
      "nav.audit": "审计",
      "nav.openPlayer": "打开播放器",
      "sub.browse": "浏览",
      "sub.manage": "管理",
      "sub.items": "媒体库",
      "sub.transcode": "转码",
      "sub.history": "播放历史",
      "act.reload": "刷新",
      "act.loadMore": "加载更多",
      "act.allLoaded": "已全部加载",
      "act.create": "创建",
      "act.save": "保存",
      "act.cancel": "取消",
      "act.confirm": "确定",
      "act.delete": "删除",
      "act.edit": "编辑",
      "act.rename": "改名",
      "act.upload": "上传",
      "act.search": "检索",
      "act.scan": "扫描",
      "act.test": "测试",
      "act.close": "关闭",
      "act.unlock": "解锁",
      "act.setPassword": "设密",
      "act.clearPassword": "取消密码",
      "state.on": "启用",
      "state.off": "停用",
      "state.started": "已启动",
      "state.down": "停止",
      "state.up": "正常",
      "state.ready": "就绪",
      "state.locked": "已加锁",
      "health.status": "整体状态",
      "health.readiness": "就绪状态",
      "health.storage": "对象存储端点",
      "health.unavailable": "不可用",
      "settings.title": "设置",
      "settings.desc": "账户、会话与服务端信息",
      "settings.account": "账户",
      "settings.session": "会话",
      "settings.server": "服务端",
      "settings.plugins": "已安装插件",
      "settings.username": "用户名",
      "settings.accessToken": "访问令牌",
      "settings.refreshToken": "刷新令牌",
      "settings.tokenPresent": "存在",
      "settings.tokenMissing": "缺失",
      "settings.pluginCount": "插件数",
      "settings.pluginStarted": "已启动",
      "settings.unknown": "未知",
      "tbl.plugin": "插件",
      "tbl.version": "版本",
      "tbl.state": "状态",
      "media.type.movie": "电影",
      "media.type.tv": "剧集",
      "empty.noPhotos": "暂无照片，可先扫描或上传",
      "empty.noMatch": "没有匹配该条件的照片，请调整日期或分类"
    },
    "en": {
      "app.title": "Hermitix Console",
      "app.console": "Console",
      "app.brand": "Hermitix",
      "top.service": "Service OK",
      "top.serviceDown": "Service Down",
      "top.domain": "Domain",
      "top.user": "Account",
      "top.lang": "Language",
      "top.lang.zh": "中文",
      "top.lang.en": "English",
      "nav.home": "Home",
      "nav.photos": "Photos",
      "nav.video": "Video",
      "nav.music": "Music",
      "nav.books": "Books",
      "nav.docs": "Docs",
      "nav.learn": "Learn",
      "nav.settings": "Settings",
      "nav.about": "About",
      "nav.audit": "Audit",
      "nav.openPlayer": "Open Player",
      "sub.browse": "Browse",
      "sub.manage": "Manage",
      "sub.items": "Libraries",
      "sub.transcode": "Transcode",
      "sub.history": "Playback History",
      "act.reload": "Reload",
      "act.loadMore": "Load more",
      "act.allLoaded": "All loaded",
      "act.create": "Create",
      "act.save": "Save",
      "act.cancel": "Cancel",
      "act.confirm": "OK",
      "act.delete": "Delete",
      "act.edit": "Edit",
      "act.rename": "Rename",
      "act.upload": "Upload",
      "act.search": "Search",
      "act.scan": "Scan",
      "act.test": "Test",
      "act.close": "Close",
      "act.unlock": "Unlock",
      "act.setPassword": "Set password",
      "act.clearPassword": "Clear password",
      "state.on": "Enabled",
      "state.off": "Disabled",
      "state.started": "Started",
      "state.down": "Stopped",
      "state.up": "UP",
      "state.ready": "Ready",
      "state.locked": "Locked",
      "health.status": "Overall status",
      "health.readiness": "Readiness",
      "health.storage": "Storage endpoint",
      "health.unavailable": "Unavailable",
      "settings.title": "Settings",
      "settings.desc": "Account, session and server info",
      "settings.account": "Account",
      "settings.session": "Session",
      "settings.server": "Server",
      "settings.plugins": "Installed plugins",
      "settings.username": "Username",
      "settings.accessToken": "Access token",
      "settings.refreshToken": "Refresh token",
      "settings.tokenPresent": "present",
      "settings.tokenMissing": "missing",
      "settings.pluginCount": "Plugins",
      "settings.pluginStarted": "Started",
      "settings.unknown": "Unknown",
      "tbl.plugin": "Plugin",
      "tbl.version": "Version",
      "tbl.state": "State",
      "media.type.movie": "Movie",
      "media.type.tv": "TV series",
      "empty.noPhotos": "No photos yet — scan or upload first",
      "empty.noMatch": "No photos match this filter"
    }
  };

  var SUPPORTED = ["zh-CN", "en"];
  var KEY = "hermitix_lang";
  var current = "zh-CN";

  function normalize(lang) {
    if (!lang) return "zh-CN";
    if (lang.indexOf("zh") === 0) return "zh-CN";
    if (lang.indexOf("en") === 0) return "en";
    return "zh-CN";
  }

  function detect() {
    try {
      var saved = localStorage.getItem(KEY);
      if (saved && SUPPORTED.indexOf(saved) >= 0) return saved;
    } catch (e) {}
    var nav = (navigator.language || "zh-CN");
    return normalize(nav);
  }

  function t(key) {
    var d = DICT[current] || DICT["zh-CN"];
    var v = d[key];
    if (v == null) {
      v = (DICT["zh-CN"] || {})[key];
    }
    return v == null ? key : v;
  }

  function applyAttrs(el, spec) {
    // spec: "placeholder:key,title:key2"
    spec.split(",").forEach(function (pair) {
      var seg = pair.split(":");
      if (seg.length < 2) return;
      var attr = seg[0].trim(), k = seg[1].trim();
      if (attr && k) el.setAttribute(attr, t(k));
    });
  }

  function apply(root) {
    var scope = root || document;
    var list = scope.querySelectorAll("[data-i18n]");
    for (var i = 0; i < list.length; i++) {
      var el = list[i];
      var k = el.getAttribute("data-i18n");
      if (!k) continue;
      var attrSpec = el.getAttribute("data-i18n-attr");
      if (attrSpec) applyAttrs(el, attrSpec);
      el.textContent = t(k);
    }
    // 纯属性翻译（无文本替换）
    var attrOnly = scope.querySelectorAll("[data-i18n-attr]:not([data-i18n])");
    for (var j = 0; j < attrOnly.length; j++) applyAttrs(attrOnly[j], attrOnly[j].getAttribute("data-i18n-attr"));
    try { document.documentElement.lang = current; } catch (e) {}
  }

  function setLang(lang) {
    var next = normalize(lang);
    if (SUPPORTED.indexOf(next) < 0) next = "zh-CN";
    current = next;
    try { localStorage.setItem(KEY, current); } catch (e) {}
    apply();
    renderSwitcher();
    // 通知业务脚本按需重绘（如设置页/统计卡的本地化枚举）
    try {
      document.dispatchEvent(new CustomEvent("hermitix:langchange", { detail: { lang: current } }));
    } catch (e) {}
  }

  function getLang() { return current; }

  function supported() { return SUPPORTED.slice(); }

  /* 语言切换器：注入顶栏（第242轮）。两个按钮，当前语言高亮。 */
  function renderSwitcher() {
    var host = document.getElementById("langSwitch");
    if (!host) return;
    host.innerHTML = "";
    SUPPORTED.forEach(function (lang) {
      var b = document.createElement("button");
      b.type = "button";
      b.className = "btn ghost btn-sm" + (lang === current ? " active" : "");
      b.setAttribute("data-lang", lang);
      b.textContent = lang === "zh-CN" ? "中文" : "English";
      b.title = lang === "zh-CN" ? "切换到中文" : "Switch to English";
      b.onclick = function () { setLang(lang); };
      host.appendChild(b);
    });
  }

  function init() {
    current = detect();
    apply();
    renderSwitcher();
  }

  // 暴露给 app.js 与页面内联脚本
  window.I18N = { t: t, setLang: setLang, getLang: getLang, supported: supported, apply: apply, dict: DICT };

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", init);
  } else {
    init();
  }
})();
