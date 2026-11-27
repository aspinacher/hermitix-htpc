# Changelog

## v0.1.21（2026-11-18）
- **批量全库抓取（D11）**：管理员触发后台虚拟线程逐 games 行抓取（romnom=title 全库搜），games 摘要/封面/评分/日期回填 version+1 入同步队列；进度/取消经 settings 键；失败清单入 batchStatus
- **封面图代理落盘**：box-2D 媒体下载至 {packagesDir}/covers/{sha1}.png，经 GET /api/catalog/covers/{file}（Bearer）回包；games.cover_url 指向服务端
- **多 region 媒体选择**：regionPref 顺序匹配（默认 cn,us,jp,eus,eu,wor，无匹配回落首个 box-2D）；region 偏好单测
- 门禁：Java 44/44（+region 测试）、desktop 14/14、冒烟 ALL PASS
## v0.1.20（2026-11-18）

[Showing lines 1-3 of 10. Use offset=4 to continue.]