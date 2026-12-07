# 文件管理模型 · 卷 3（FM-5 gap 清单 / FM-6 八域边界 / FM-7 架构修订 / FM-8 终签清单）

> 母册：领域模型与契约缺口.md（卷 1）。

## FM-5. gap 编号清单（FM-G01~G11）

> 与《功能点与场景设计》§5.3 同口径；本域**无 verified 契约行**——契约盘点改为绿地端点设计（§FM-4），基线快照 endpoint_count=0 记录在案。

| 编号 | 需要 | 现状（参照系证据） | 处置 | 级别 |
|---|---|---|---|---|
| FM-G01 | 对象枚举/元数据 | 9 插件无 file 端点 | §FM-4 buckets/objects/meta | 绿地·Must |
| FM-G02 | 直传凭证 | docs 仅代理 50MB（`DocsConfig.java:37`） | upload-url/complete | 绿地·Must |
| FM-G03 | 下载直链 | docs preview 模式可参照 | download-url | 绿地·Must |
| FM-G04 | 软删回收站 | S3 无原生软删 | object/recycle/restore/purge + 清除作业 | 绿地·Must |
| FM-G05 | 重命名/移动 | 无端点 | rename/move（原子 + ref 同步） | 绿地·Must |
| FM-G06 | 容量统计 | 无端点 | usage 聚合 | 绿地·Must |
| FM-G07 | 重复检测 | 无端点 | dedup-check | 绿地·Should |
| FM-G08 | 引用登记/反查 | 无端点 | ref/refs | 绿地·Must |
| FM-G09 | 前缀 ACL | 无端点 | acl + 404 越权口径 | 绿地·Must |
| FM-G10 | 越权响应口径 | —（绿地即立规） | 404（LEARN-G16 教训） | 绿地·Must |
| FM-G11 | GB 级大文件可靠直传 | media upload-url 为单次 presigned PUT、>2GB 拒 400（MediaEndpoints.java:87/214-220，MEDIA-21），无分片语义 | 客户端分片 + upload-complete 组装登记；file 插件 upload-url 增分片参数（part_size/parts[]）透传 S3 MultipartUpload，UploadSession 记 bytes_uploaded 断点 | 绿地·Must |

**gap 纪律**：Must 功能点的客户端闭环以 file 插件交付为前置（Q-FM-1 排期）；此前客户端仅协议适配 + 缓存壳 + mock 联调，不做「无服务端可用」假闭环。file 插件交付后端点全量进 s15 门禁（key `files`，信封 Host，min_rows 由实测定）。

---

## FM-6. 与八域边界

| 域 | 边界判据（files 不拥有什么） |
|---|---|
| media/vision/music | 播放/相册/曲库归各域；files 只持有其 object_key 位置与被引用关系 |
| book/learn | 内容/课程归各域；引用走 file_ref 定位器 |
| office | 文档编辑/阅读/转换归 office；office 上传走 docs 插件契约（pdf/md），大体量文档未来可切 FM 直传（Q-FM-6） |
| docs 插件 | 文档契约面归 docs；file 插件不得复制 upload/preview 语义（端点族不交叉） |
| 运维备份 | ZIP 制品生成归运维通道；files 只读登记浏览（FM-E11/FM-20） |

**file_ref 模型纪律**（§8.2 已立）：只存定位器不复制内容；删除保护=active ref 禁删；反查=对象详情页 ref 列表。

---

## FM-7. 对 02 架构的修订（第九域引入的连锁修订）

1. **每 Profile SQLite 6+3=9 文件**（meta + 八域库）；全部定位缓存镜像（14:26 裁决 (a)）。
2. **workspace crate 10→13**（+learn +office +files）；app 特性面 full 增加 files（骨架登记，代码线冻结中）。
3. **跨域引用白名单扩容**：+`file_ref`（对象定位器，同 LRN-E04 模式，只读引用不复制内容）。
4. **功能点底盘 +FM 27 项**（Must 14/Should 7/Could 1/Won't 5）。
5. **服务端插件位 +1**：plugins/file（首个「服务端先行」插件，绿地 DDL + 端点族后于客户端骨架）。
6. **03 数据模型对象存储叙述修订**（与 OFF-8 修订⑦ 同一条）：文件/文档/媒体主存储=S3，本地对象=可重建缓存。
7. **discover 能力族 +file**：capabilities 端点族增 file 插件位。

---

## FM-8. 终签清单（Q-FM-1~10，2026-11-27 已随 00 §10.3 四十项一并盖章；默认假设即现行结论。原 7~8 顺延为 9~10，避让功能点稿 Q-FM-7 kid 授权项）

| 编号 | 事项 | 默认假设 |
|---|---|---|
| Q-FM-1 | file 插件排期与归属（服务端迭代） | M6 弹性池之后的新域窗口（建议 M7），PM+后端排期 |
| Q-FM-2 | 9 文件枚举是否含 files.db | 含（第 9 库） |
| Q-FM-3 | 软删实现形态 | 登记表软删 + S3 延迟清除 |
| Q-FM-4 | 重复检测哈希 | sha256 登记表 |
| Q-FM-5 | 备份制品前缀约定 | backups/<date>/<profile>/ |
| Q-FM-6 | office 大文档切 FM 直传 | v1 维持 docs 代理，M1+ 评估 |
| Q-FM-9 | 恢复同名冲突策略 | 递增后缀 |
| Q-FM-10 | marker 分页 limit 上限 | 1000 |

