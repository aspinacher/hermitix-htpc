//! categories（M4-c，vision-albums-worker 施工）：分类管理=分类树增删改+打标+标签体系。
//! 页面 vision.categories｜功能点 VIS-21/32｜契约锚点 categories 端点组+gallery/{id}/categories
//! 物理组+category/{id} 物理 PUT/DELETE+photo/{photoId}/move+tags 六端点。
//! 物理 category 改名=服务端目录迁移+object_key/thumb_key 回写（client 只发请求，禁本地推演结果）；
//! categories_csv/tags_csv 为服务端聚合列禁作过滤键（03 §4.2 实证，真过滤走 photo_categories/photo_tags）。
