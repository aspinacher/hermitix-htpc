//! albums（M4-c，vision-albums-worker 施工）：图库相册=相册/智能分组/连拍浏览与管理。
//! 页面 vision.albums｜功能点 VIS-03/05/23｜契约锚点 albums 族（POST 回 200 非 201）+gallery/members 族。
//! 注意 D-VIS-03：albums/{id}/photos GET 服务端缺属主校验（越权读面，服务端缺陷照发，
//! 客户端不本地补校验逻辑只如实呈现）；D-VIS-02：删图库=DB 级联硬删无恢复（客户端加强确认二次提示）。
//! 批量操作（VIS-23）经相册成员增删+分类打标组合实现，服务端无批量端点禁臆造。
