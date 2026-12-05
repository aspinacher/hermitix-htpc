# Hermitix 家庭媒体中心 · 高保真原型

批次：B4（已交付 39 页：B1 主线 12 + B2 媒体/图片扩展 8 + B3 壳/音乐/书籍 6 + B4 游戏域 13；含封面导览共 40 个 section，39 页全量收官）· 默认主题：hermitix-dark（深色）· 默认模式：hifi

> 令牌源：docs/方案文档/前端实现/05-前端实现详设.md §5.1（结构色 / ink / 语义色 / 圆角 / 间距 / 动效 / 焦点环 / font_scale 四旋钮）。
> 命名说明：原型为 Web 沙盒，令牌命名与客户端 `hermitix-ui::theme`（`--color-*` 系）不同（此处 `--bg/--surface/--border…`）——**色值逐一取自 05 §5.1 三主题表**（Dark #0b1220/#0e1a33/#131d33/#1a2740/#16283f/#1e293b、primary #0ea5e9、accent-soft #7dd3fc、anno #ffd27d、success #22c55e 等），调色以 05 §5.1 为唯一事实源，Web 侧命名仅为实现细节。
> 交互引擎：hifi.js（声明式 data-*，零业务 JS、零外部依赖，断网可用）。
> 页面清单与路由：05 卷 §1.4 页面地图；39 页全量交付完成（B1~B4），封面导览为第 40 个 section。

## 速查
- 打开 index.html；顶部舞台条可切 桌面/平板/手机、三套项目主题（深色/浅色/海洋）、高保真/线框模式（两模式结构与交互 API 一致）
- 跳转：`data-goto="页面id"`；返回：`data-back`
- 弹窗：`data-modal-open="#id"`；抽屉：`data-drawer-open="#id"`；底部面板：`data-sheet-open="#id"`；关闭：`data-close`（或 Esc / 点遮罩）
- 下拉菜单：`data-menu-open="#id"`；轻提示：`data-toast="文案"`（`data-toast-type="success|error|warn"`）
- 表单校验：`<form data-validate>` + `data-required / data-type / data-min / data-msg`
- 标签页：容器 `[data-tabs]` 内 `.tab[data-tab=k]` + `.tab-panel[data-panel=k]`
- 分段：容器 `[data-seg]` 内 `.seg-item[data-seg-key]`
- 数字滚动：`data-count-to="1280"`；进度：`data-progress="72"`；加载态：`data-loading`
- 图标：`data-icon="名称"`（内置 70+ 线性图标，ICONS 清单见 hifi-prototype 技能的组件规范文档）
- 骨架屏 / 占位：`.skeleton` / `.ph`（零外链图片）

## 目录约定
- 本目录位于 docs/原型设计/界面原型/交互原型/（四字中文目录名，符合 docs 目录命名硬规则；2026-12-05 订正：旧记「原型设计/原型设计/」系目录重构前的重复层级误记；原 hermitix-hifi 英文名已于 2026-11-27 勘误改名）
- HTML/CSS/JS 非 md 文件，不计入 docs 门禁的 md 计数；README 为唯一入口说明