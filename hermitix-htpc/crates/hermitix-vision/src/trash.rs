//! trash（M4-c，vision-albums-worker 施工）：回收站=30 天软删/单张+批量还原/到期通知。
//! 页面 vision.trash｜功能点 VIS-35｜D-VIS-01 已裁：服务端照片删除=硬删无回收站
//! （deleteObject+deleteRow 级联，V1~V6 无 deleted_at）→客户端本地镜像兜底：
//! 删除走 db photos 软删三列（deleted/deleted_at/purge_after=deleted_at+30d §7.2）+purge_expired
//! 到期清理；还原仅本地元数据级（服务端已销毁的原图不可还原=如实降级提示，禁虚假承诺）。
//! 到期通知阈值与「即将过期」清单经 list_timeline/deleted 过滤本地计算。
