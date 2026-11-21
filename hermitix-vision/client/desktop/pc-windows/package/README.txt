Hermitix Vision · Windows PC 端（VC-9 交付）
=============================================

运行
----
双击 hermitix-vision.bat（自动加载本机 GTK4 运行时后启动 exe）。
直接运行 hermitix-vision.exe 需要 GTK4 DLL 已在系统 PATH（gvsbuild 或 MSYS2 安装）。

依赖
----
- GTK4 运行时 4.10+（本机经 winget 安装：wingtk.gvsbuild.GTK4）
- 服务端：hermitix-htpc-server（vision 插件，容器 18080）

使用要点（v1 核验清单）
----------------------
1. 登录：默认地址 http://127.0.0.1:18080，账密 musictest/Music#2026pass（测试账号）
2. 网格墙：双击进查看器；侧栏分类/日期过滤；+ 建分类
3. 批注：查看器内拖拽画框 → 输入 → Enter（N=整图批注；点列表行编辑；「删」删除）
4. 一键标记：数字键 1-9 = 加入对应分类（Shift+数字 = 移出）；全选按钮/Ctrl+A 后数字键=批量
5. 键位映射：侧栏「键位 1-9」区点击行循环绑定（存 %LOCALAPPDATA%\hermitix-vision\config.json）
6. 格式转换：查看器右侧「格式转换」三按钮（转 JPG q85 / 转 PNG / 规格化宽1024）
7. 单实例：重复启动只唤起既有窗口

数据位置
--------
- 缩略图缓存：%LOCALAPPDATA%\hermitix-vision\thumbs
- 键位映射：%LOCALAPPDATA%\hermitix-vision\config.json
- 图片/批注/分类：服务端（S3 + MySQL），换端可见
