//! viewer（M4-c，vision-lib-worker 施工）：查看器=缩放/平移/旋转/批注/信息面板。
//! 页面 vision.viewer｜功能点 VIS-11/12/21/22｜契约锚点 annotations 端点族+
//! photo/{id} 聚合详情+thumb presign JSON+original 裸字节（VISION-05 走 client::stream_get）。
//! 缩略图/原图批量字节经 net::download::DownloadEngine（全域唯一下载实现，B1）；
//! 旋转/翻转为客户端视图态（VIS-12 实证客户端侧，无服务端写端点，禁臆造）；
//! EXIF 六列+favorite 本地列经 db photos 仓储承接；VIS-16 解说兜底源=annotations（T-VIS-05）。
