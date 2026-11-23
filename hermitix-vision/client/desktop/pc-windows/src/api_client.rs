//! vision-plugin HTTP 客户端（统一信封 code/data/message；对齐 hermitix-vision/docs/02 §3）。

use reqwest::Client;
use serde::Deserialize;

/// 照片（时间线行；字段与服务端 vision_photo 映射一致）
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct Photo {
    pub id: String,
    pub object_key: String,
    #[serde(default)]
    pub file_size: Option<i64>,
    #[serde(default)]
    pub width: Option<i32>,
    #[serde(default)]
    pub height: Option<i32>,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub taken_at: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    /// 缩略图对象键（服务端生成后回填）
    #[serde(default)]
    pub thumb_key: Option<String>,
    /// 聚合列（timeline 填充）："color|name" 对，;; 分隔
    #[serde(default)]
    pub categories_csv: Option<String>,
    /// 聚合列：批注数
    #[serde(default)]
    pub anno_count: Option<i64>,
    /// 聚合列：标签名（;; 分隔，v2）
    #[serde(default)]
    pub tags_csv: Option<String>,
}

/// 分类（vision_category + photo_count 聚合）
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub photo_count: i64,
}

/// 文字批注（vision_annotation；region 归一化 0..1，全空=整图批注）
#[derive(Debug, Clone, Deserialize)]
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Annotation {
    pub id: String,
    pub photo_id: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub region_x: Option<f64>,
    #[serde(default)]
    pub region_y: Option<f64>,
    #[serde(default)]
    pub region_w: Option<f64>,
    #[serde(default)]
    pub region_h: Option<f64>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

impl Annotation {
    /// 是否区域批注
    pub fn has_region(&self) -> bool {
        self.region_x.is_some() && self.region_y.is_some() && self.region_w.is_some() && self.region_h.is_some()
    }
}

/// 图库（v2 权限容器；myRole=当前用户角色）
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Album {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub photo_count: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Gallery {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub my_role: Option<String>,
}

/// 标签（v2 一图多标签）
#[derive(Debug, Clone, Deserialize)]
pub struct ApiTag {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub photo_count: i64,
}

#[derive(Clone)]
pub struct ApiClient {
    base: String,
    token: std::sync::Arc<std::sync::RwLock<String>>,
    refresh: std::sync::Arc<std::sync::RwLock<String>>,
    /// 并发 401 时序列化续期（轮换式令牌——并行刷新会互踩失效）
    refresh_lock: std::sync::Arc<std::sync::Mutex<()>>,
    http: Client,
}

fn base_url(base: &str) -> String {
    base.trim_end_matches('/').to_string()
}

impl ApiClient {
    pub fn new(base: &str, token: &str) -> Self {
        Self {
            base: base_url(base),
            token: std::sync::Arc::new(std::sync::RwLock::new(token.to_string())),
            refresh: std::sync::Arc::new(std::sync::RwLock::new(String::new())),
            refresh_lock: std::sync::Arc::new(std::sync::Mutex::new(())),
            // 自审：30s 超时（默认无限——服务 hang 时后台线程永久阻塞）
            http: Client::builder().timeout(std::time::Duration::from_secs(30)).build().expect("http client"),
        }
    }

    /// 设置 refresh token（登录/自动登录后注入）。
    /// 401 静默续期：refresh 换新对并更新自身 token；成功=true。
    fn try_refresh(&self) -> bool {
        // 自审：并发 401 竞态——轮换式令牌下并行刷新互踩（后者持已轮换令牌被拒→误强制登出）。
        // 互斥锁序列化 + 双重检查：拿到锁后若 token 已被他人刷新（快照不符）→ 直接复用新 token。
        let stale_access = self.token_snapshot();
        let _guard = match self.refresh_lock.lock() {
            Ok(g) => g,
            Err(_) => return false,
        };
        let current_access = self.token_snapshot();
        if current_access != stale_access {
            return true; // 他人已续期，复用新 token
        }
        let refresh = self.refresh.read().map(|r| r.clone()).unwrap_or_default();
        if refresh.is_empty() {
            return false;
        }
        let base = self.base.clone();
        let result = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt.block_on(async { crate::auth::refresh_session(&base, &refresh).await }),
            Err(_) => Err("runtime 初始化失败".to_string()),
        };
        match result {
            Ok((access, new_refresh)) => {
                if let Ok(mut t) = self.token.write() { *t = access; }
                if let Ok(mut r) = self.refresh.write() { *r = new_refresh.clone(); }
                crate::config::set_setting("token", &self.token_snapshot());
                crate::config::set_setting("refresh", &new_refresh.clone());
                true
            }
            Err(_) => false,
        }
    }
    /// 当前 access token 读取（RwLock 读锁快照）。
    fn token_snapshot(&self) -> String {
        self.token.read().map(|t| t.clone()).unwrap_or_default()
    }
    pub fn set_refresh(&self, refresh: &str) {
        if let Ok(mut r) = self.refresh.write() {
            *r = refresh.to_string();
        }
    }

    #[allow(dead_code)]
    pub fn base(&self) -> &str {
        &self.base
    }

    async fn get_json(&self, path: &str) -> Result<serde_json::Value, String> {
        for attempt in 0..2 {
            let resp = self
                .http
                .get(format!("{}{}", self.base, path))
                .header("Authorization", format!("Bearer {}", self.token_snapshot()))
                .send()
                .await
                .map_err(|e| format!("请求失败：{}", e))?;
            let json: serde_json::Value = resp
                .json()
                .await
                .map_err(|e| format!("响应解析失败：{}", e))?;
            if json["code"].as_str() == Some("UNAUTHORIZED") {
                // 自审：401 静默续期——refresh 换新对后重试一次；续期失败才回退会话过期
                if attempt == 0 && self.try_refresh() {
                    continue;
                }
                return Err("__SESSION_EXPIRED__".to_string());
            }
            if json["code"].as_str() != Some("ok") {
                return Err(json["message"].as_str().unwrap_or("请求被拒绝").to_string());
            }
            return Ok(json["data"].clone());
        }
        Err("请求循环异常".to_string())
    }

    /// 有照片的日期清单（时间线分组头）
    pub async fn dates(&self, gallery_id: Option<&str>) -> Result<Vec<String>, String> {
        let mut path = String::from("/api/vision/dates");
        if let Some(g) = gallery_id {
            path.push_str(&format!("?galleryId={}", encodeURIComponent(g)));
        }
        let data = self.get_json(&path).await?;
        Ok(data
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
            .unwrap_or_default())
    }

    /// 时间线（VC-2/VC-5：组合筛选 category/uncategorized/date，与 VI-9 参数对齐）
    pub async fn timeline_filtered(
        &self,
        gallery_id: &str,
        category_id: Option<&str>,
        uncategorized: bool,
        date: Option<&str>,
        keyword: Option<&str>,
        tag_id: Option<&str>,
        album_id: Option<&str>,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<Photo>, String> {
        let mut q = format!("/api/vision/photos?limit={}", limit);
        if offset > 0 {
            q.push_str(&format!("&offset={}", offset));
        }
        q.push_str(&format!("&galleryId={}", encodeURIComponent(gallery_id)));
        if let Some(cid) = category_id {
            q.push_str(&format!("&categoryId={}", cid));
        }
        if uncategorized {
            q.push_str("&uncategorized=true");
        }
        if let Some(d) = date {
            q.push_str(&format!("&date={}", d));
        }
        if let Some(k) = keyword {
            q.push_str(&format!("&q={}", encodeURIComponent(k)));
        }
        if let Some(t) = tag_id {
            q.push_str(&format!("&tagId={}", encodeURIComponent(t)));
        }
        if let Some(a) = album_id {
            q.push_str(&format!("&albumId={}", encodeURIComponent(a)));
        }
        let data = self.get_json(&q).await?;
        match serde_json::from_value::<Vec<Photo>>(data["items"].clone()) {
            Ok(v) => Ok(v),
            Err(e) => {
                crate::log_app(&format!("timeline parse err: {}", e));
                Ok(Vec::new())
            }
        }
    }

    /// 照片详情聚合（photo + categories + annotations）
    pub async fn photo_detail(&self, photo_id: &str) -> Result<serde_json::Value, String> {
        self.get_json(&format!("/api/vision/photo/{}", photo_id)).await
    }

    /// 分类列表（含计数）
    pub async fn categories(&self) -> Result<Vec<Category>, String> {
        let data = self.get_json("/api/vision/categories").await?;
        Ok(serde_json::from_value(data).unwrap_or_default())
    }

    /// 缩略图直链（预签名 URL，v1=原图）
    pub async fn thumb_url(&self, photo_id: &str) -> Result<String, String> {
        self.thumb_url_q(photo_id, false).await
    }

    /// full=true 时服务端返回原图预签名（查看器画质），false 返回缩略图（网格）。
    pub async fn thumb_url_q(&self, photo_id: &str, full: bool) -> Result<String, String> {
        let suffix = if full { "?full=true" } else { "" };
        let data = self
            .get_json(&format!("/api/vision/photo/{}/thumb{}", photo_id, suffix))
            .await?;
        Ok(data["url"].as_str().unwrap_or_default().to_string())
    }

    /// 下载预签名 URL 内容（缩略图字节；无需鉴权头）
    pub async fn download(&self, url: &str) -> Result<Vec<u8>, String> {
        let resp = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|e| format!("下载失败：{}", e))?;
        if resp.status().as_u16() == 401 {
            return Err("__SESSION_EXPIRED__".to_string());
        }
        if !resp.status().is_success() {
            return Err(format!("下载失败：HTTP {}", resp.status()));
        }
        resp.bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|e| format!("读取失败：{}", e))
    }

    async fn send_json(&self, method: reqwest::Method, path: &str, body: serde_json::Value) -> Result<serde_json::Value, String> {
        for attempt in 0..2 {
            let resp = self
                .http
                .request(method.clone(), format!("{}{}", self.base, path))
                .header("Authorization", format!("Bearer {}", self.token_snapshot()))
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("请求失败：{}", e))?;
            let json: serde_json::Value = resp
                .json()
                .await
                .map_err(|e| format!("响应解析失败：{}", e))?;
            if json["code"].as_str() == Some("UNAUTHORIZED") {
                // 自审：变更操作同样静默续期（401=未执行，续期后重试安全）
                if attempt == 0 && self.try_refresh() {
                    continue;
                }
                return Err("__SESSION_EXPIRED__".to_string());
            }
            if json["code"].as_str() != Some("ok") {
                return Err(json["message"].as_str().unwrap_or("请求被拒绝").to_string());
            }
            return Ok(json["data"].clone());
        }
        Err("请求循环异常".to_string())
    }

    /// 新增批注（VC-4）：region=Some((x,y,w,h)) 区域批注 / None 整图批注
    pub async fn create_annotation(
        &self,
        photo_id: &str,
        body: &str,
        region: Option<(f64, f64, f64, f64)>,
    ) -> Result<Annotation, String> {
        let mut payload = serde_json::json!({ "body": body });
        if let Some((x, y, w, h)) = region {
            payload["regionX"] = serde_json::json!(x);
            payload["regionY"] = serde_json::json!(y);
            payload["regionW"] = serde_json::json!(w);
            payload["regionH"] = serde_json::json!(h);
        }
        let data = self
            .send_json(reqwest::Method::POST, &format!("/api/vision/photo/{}/annotations", photo_id), payload)
            .await?;
        Ok(serde_json::from_value(data).map_err(|e| format!("批注解析失败：{}", e))?)
    }

    /// 批量标记（VI-5/FR-5，幂等）：返回 (added, alreadyMarked, unknown photoIds)
    #[allow(dead_code)]
    #[allow(dead_code)]
    pub async fn mark(
        &self,
        category_id: &str,
        photo_ids: &[String],
    ) -> Result<(i64, i64, Vec<String>), String> {
        let data = self
            .send_json(
                reqwest::Method::POST,
                &format!("/api/vision/categories/{}/photos", category_id),
                serde_json::json!({ "photoIds": photo_ids }),
            )
            .await?;
        let added = data["added"].as_i64().unwrap_or(0);
        let already = data["alreadyMarked"].as_i64().unwrap_or(0);
        let unknown = data["unknown"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
            .unwrap_or_default();
        Ok((added, already, unknown))
    }

    /// 取消单张标记
    #[allow(dead_code)]
    #[allow(dead_code)]
    pub async fn unmark(&self, category_id: &str, photo_id: &str) -> Result<(), String> {
        let resp = self
            .http
            .delete(format!(
                "{}/api/vision/categories/{}/photos/{}",
                self.base, category_id, photo_id
            ))
            .header("Authorization", format!("Bearer {}", self.token_snapshot()))
            .send()
            .await
            .map_err(|e| format!("请求失败：{}", e))?;
        if resp.status().as_u16() == 401 {
            return Err("__SESSION_EXPIRED__".to_string());
        }
        if !resp.status().is_success() {
            return Err(format!("取消标记失败：HTTP {}", resp.status()));
        }
        Ok(())
    }

    /// 新建分类（FR-4）
    pub async fn create_category(&self, name: &str, color: Option<&str>) -> Result<Category, String> {
        let mut payload = serde_json::json!({ "name": name });
        if let Some(c) = color {
            payload["color"] = serde_json::json!(c);
        }
        let data = self
            .send_json(reqwest::Method::POST, "/api/vision/categories", payload)
            .await?;
        Ok(serde_json::from_value(data).map_err(|e| format!("分类解析失败：{}", e))?)
    }

    /// 修改分类（重命名/换色）
    pub async fn update_category(&self, id: &str, name: &str, color: Option<&str>) -> Result<Category, String> {
        let mut payload = serde_json::json!({ "name": name });
        if let Some(c) = color {
            payload["color"] = serde_json::json!(c);
        }
        let data = self
            .send_json(reqwest::Method::PUT, &format!("/api/vision/categories/{}", id), payload)
            .await?;
        Ok(serde_json::from_value(data).map_err(|e| format!("分类解析失败：{}", e))?)
    }

    /// 删除分类（照片保留，变为未分类）
    /// 退出登录（服务端吊销当前 token；失败静默——本地清理为主）。
    pub async fn logout(&self) -> Result<(), String> {
        let resp = self
            .http
            .post(format!("{}/api/auth/logout", self.base))
            .header("Authorization", format!("Bearer {}", self.token_snapshot()))
            .send()
            .await
            .map_err(|e| format!("请求失败：{}", e))?;
        if resp.status().as_u16() == 401 {
            return Err("__SESSION_EXPIRED__".to_string());
        }
        if !resp.status().is_success() {
            return Err(format!("logout HTTP {}", resp.status().as_u16()));
        }
        Ok(())
    }
    /// 相册列表（含照片数）
    pub async fn albums(&self) -> Result<Vec<Album>, String> {
        let data = self.get_json("/api/vision/albums").await?;
        Ok(serde_json::from_value(data).unwrap_or_default())
    }
    /// 删除图库标签（标签+照片链接级联）。
    pub async fn delete_gallery_tag(&self, tag_id: &str) -> Result<(), String> {
        let resp = self
            .http
            .delete(format!("{}/api/vision/tag/{}", self.base, encodeURIComponent(tag_id)))
            .header("Authorization", format!("Bearer {}", self.token_snapshot()))
            .send()
            .await
            .map_err(|e| format!("请求失败：{}", e))?;
        if resp.status().as_u16() == 401 {
            return Err("__SESSION_EXPIRED__".to_string());
        }
        if !resp.status().is_success() {
            let code = resp.status().as_u16();
            let body = resp.text().await.unwrap_or_default();
            return Err(format!("删除标签失败 {}: {}", code, body));
        }
        Ok(())
    }


    /// 新建相册（侧栏管理对话框轮接线）
    #[allow(dead_code)]
    pub async fn create_album(&self, name: &str) -> Result<Album, String> {
        let data = self
            .send_json(
                reqwest::Method::POST,
                "/api/vision/albums",
                serde_json::json!({ "name": name }),
            )
            .await?;
        Ok(serde_json::from_value(data).unwrap_or_default())
    }

    /// 删除相册（照片保留；侧栏管理对话框轮接线）
    #[allow(dead_code)]
    pub async fn delete_album(&self, id: &str) -> Result<(), String> {
        let resp = self
            .http
            .delete(format!("{}/api/vision/albums/{}", self.base, encodeURIComponent(id)))
            .header("Authorization", format!("Bearer {}", self.token_snapshot()))
            .send()
            .await
            .map_err(|e| format!("请求失败：{}", e))?;
        if resp.status().as_u16() == 401 {
            return Err("__SESSION_EXPIRED__".to_string());
        }
        if !resp.status().is_success() {
            let code = resp.status().as_u16();
            let body = resp.text().await.unwrap_or_default();
            return Err(format!("删除失败 {}: {}", code, body));
        }
        Ok(())
    }

    /// 重命名相册（侧栏管理对话框轮接线）
    #[allow(dead_code)]
    pub async fn rename_album(&self, id: &str, name: &str) -> Result<Album, String> {
        let data = self
            .send_json(
                reqwest::Method::PUT,
                &format!("/api/vision/albums/{}", encodeURIComponent(id)),
                serde_json::json!({ "name": name }),
            )
            .await?;
        Ok(serde_json::from_value(data).unwrap_or_default())
    }

    /// 加入相册（照片右键菜单轮接线）
    #[allow(dead_code)]
    pub async fn add_album_photo(&self, album_id: &str, photo_id: &str) -> Result<(), String> {
        let data = self
            .send_json(
                reqwest::Method::POST,
                &format!(
                    "/api/vision/albums/{}/photos",
                    encodeURIComponent(album_id)
                ),
                serde_json::json!({ "photoId": photo_id }),
            )
            .await?;
        let _ = data;
        Ok(())
    }

    /// 从相册移除（照片右键菜单轮接线）
    #[allow(dead_code)]
    pub async fn remove_album_photo(&self, album_id: &str, photo_id: &str) -> Result<(), String> {
        let resp = self
            .http
            .delete(format!(
                "{}/api/vision/albums/{}/photos/{}",
                self.base,
                encodeURIComponent(album_id),
                encodeURIComponent(photo_id)
            ))
            .header("Authorization", format!("Bearer {}", self.token_snapshot()))
            .send()
            .await
            .map_err(|e| format!("请求失败：{}", e))?;
        if resp.status().as_u16() == 401 {
            return Err("__SESSION_EXPIRED__".to_string());
        }
        if !resp.status().is_success() {
            let code = resp.status().as_u16();
            let body = resp.text().await.unwrap_or_default();
            return Err(format!("移除失败 {}: {}", code, body));
        }
        Ok(())
    }

    /// VC-18：删除照片（服务端级联存储对象与全部关联记录）
    pub async fn delete_photo(&self, id: &str) -> Result<(), String> {
        let resp = self
            .http
            .delete(format!(
                "{}/api/vision/photo/{}",
                self.base,
                encodeURIComponent(id)
            ))
            .header("Authorization", format!("Bearer {}", self.token_snapshot()))
            .send()
            .await
            .map_err(|e| format!("请求失败：{}", e))?;
        if resp.status().as_u16() == 401 {
            return Err("__SESSION_EXPIRED__".to_string());
        }
        if !resp.status().is_success() {
            let code = resp.status().as_u16();
            let body = resp.text().await.unwrap_or_default();
            return Err(format!("删除失败 {}: {}", code, body));
        }
        Ok(())
    }

    pub async fn delete_category(&self, id: &str) -> Result<(), String> {
        let resp = self
            .http
            .delete(format!("{}/api/vision/categories/{}", self.base, id))
            .header("Authorization", format!("Bearer {}", self.token_snapshot()))
            .send()
            .await
            .map_err(|e| format!("请求失败：{}", e))?;
        if resp.status().as_u16() == 401 {
            return Err("__SESSION_EXPIRED__".to_string());
        }
        if !resp.status().is_success() {
            return Err(format!("删除分类失败：HTTP {}", resp.status()));
        }
        Ok(())
    }

    /// 格式转换/规格化（VI-12/FR-10）：返回派生新照片
    pub async fn convert(
        &self,
        photo_id: &str,
        format: &str,
        quality: Option<i32>,
        max_width: Option<i32>,
    ) -> Result<(Photo, bool), String> {
        let mut payload = serde_json::json!({ "format": format });
        if let Some(q) = quality {
            payload["quality"] = serde_json::json!(q);
        }
        if let Some(w) = max_width {
            payload["maxWidth"] = serde_json::json!(w);
        }
        let data = self
            .send_json(
                reqwest::Method::POST,
                &format!("/api/vision/photo/{}/convert", photo_id),
                payload,
            )
            .await?;
        let photo: Photo = serde_json::from_value(data["photo"].clone())
            .map_err(|e| format!("转换结果解析失败：{}", e))?;
        let reused = data["reused"].as_bool().unwrap_or(false);
        Ok((photo, reused))
    }

    /// 上传图片（VC-11/VI-11）：raw body + ?filename=，返回入库照片
    pub async fn upload(&self, filename: &str, bytes: Vec<u8>, gallery_id: Option<&str>) -> Result<Photo, String> {
        let resp = self
            .http
            .post({
                let mut u = format!(
                    "{}/api/vision/upload?filename={}",
                    self.base,
                    encodeURIComponent(filename),
                );
                if let Some(g) = gallery_id {
                    u.push_str(&format!("&galleryId={}", encodeURIComponent(g)));
                }
                u
            })
            .header("Authorization", format!("Bearer {}", self.token_snapshot()))
            .header("Content-Type", "application/octet-stream")
            .body(bytes)
            .send()
            .await
            .map_err(|e| format!("上传失败：{}", e))?;
        let json: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| format!("响应解析失败：{}", e))?;
        if json["code"].as_str() != Some("ok") {
            if json["code"].as_str() == Some("UNAUTHORIZED") {
                return Err("__SESSION_EXPIRED__".to_string());
            }
            return Err(json["message"].as_str().unwrap_or("上传被拒绝").to_string());
        }
        Ok(serde_json::from_value(json["data"].clone()).map_err(|e| format!("解析失败：{}", e))?)
    }

    /// VC-17 客户端半：上传客户端 WIC 转码的 JPEG 预览（raw body）→ 服务端存 {objectKey}.preview.jpg 并登记 thumb_key
    pub async fn upload_thumb_source(&self, photo_id: &str, jpeg: Vec<u8>) -> Result<(), String> {
        let resp = self
            .http
            .post(format!(
                "{}/api/vision/photo/{}/thumb-source",
                self.base,
                encodeURIComponent(photo_id)
            ))
            .header("Authorization", format!("Bearer {}", self.token_snapshot()))
            .header("Content-Type", "image/jpeg")
            .body(jpeg)
            .send()
            .await
            .map_err(|e| format!("上传失败：{}", e))?;
        if resp.status().as_u16() == 401 {
            return Err("__SESSION_EXPIRED__".to_string());
        }
        if !resp.status().is_success() {
            let code = resp.status().as_u16();
            let body = resp.text().await.unwrap_or_default();
            return Err(format!("thumb-source 上传失败 {}: {}", code, body));
        }
        Ok(())
    }

    /// 修改批注正文
    pub async fn update_annotation(&self, annotation_id: &str, body: &str) -> Result<Annotation, String> {
        let data = self
            .send_json(
                reqwest::Method::PUT,
                &format!("/api/vision/annotation/{}", annotation_id),
                serde_json::json!({ "body": body }),
            )
            .await?;
        Ok(serde_json::from_value(data).map_err(|e| format!("批注解析失败：{}", e))?)
    }

    /// 删除批注
    pub async fn delete_annotation(&self, annotation_id: &str) -> Result<(), String> {
        let resp = self
            .http
            .delete(format!("{}/api/vision/annotation/{}", self.base, annotation_id))
            .header("Authorization", format!("Bearer {}", self.token_snapshot()))
            .send()
            .await
            .map_err(|e| format!("请求失败：{}", e))?;
        if resp.status().as_u16() == 401 {
            return Err("__SESSION_EXPIRED__".to_string());
        }
        if !resp.status().is_success() {
            return Err(format!("删除失败：HTTP {}", resp.status()));
        }
        Ok(())
    }

    /// 批注列表
    pub async fn list_annotations(&self, photo_id: &str) -> Result<Vec<Annotation>, String> {
        let path = format!("/api/vision/photo/{}/annotations", encodeURIComponent(photo_id));
        let data = self.get_json(&path).await?;
        Ok(serde_json::from_value(data["items"].clone()).unwrap_or_default())
    }

    /// 原图字节（服务端代理流）
    pub async fn original_bytes(&self, photo_id: &str) -> Result<Vec<u8>, String> {
        let path = format!("/api/vision/photo/{}/original", encodeURIComponent(photo_id));
        self.download(&path).await
    }

    /// v2：我的图库列表（含 myRole）
    pub async fn galleries(&self) -> Result<Vec<Gallery>, String> {
        let data = self.get_json("/api/vision/galleries").await?;
        Ok(serde_json::from_value(data).unwrap_or_default())
    }

    /// v2：新建图库
    pub async fn create_gallery(&self, name: &str) -> Result<Gallery, String> {
        let data = self
            .send_json(reqwest::Method::POST, "/api/vision/galleries", serde_json::json!({ "name": name }))
            .await?;
        Ok(serde_json::from_value(data).map_err(|e| format!("图库解析失败：{}", e))?)
    }

    /// v2：图库标签列表（含计数）
    pub async fn gallery_tags(&self, gallery_id: &str) -> Result<Vec<ApiTag>, String> {
        let data = self
            .get_json(&format!("/api/vision/gallery/{}/tags", encodeURIComponent(gallery_id)))
            .await?;
        Ok(serde_json::from_value(data).unwrap_or_default())
    }

    /// v2：照片标签列表
    pub async fn photo_tags(&self, photo_id: &str) -> Result<Vec<ApiTag>, String> {
        let data = self
            .get_json(&format!("/api/vision/photo/{}/tags", encodeURIComponent(photo_id)))
            .await?;
        Ok(serde_json::from_value(data).unwrap_or_default())
    }

    /// v2：一图多标签打标（names 按名 upsert）
    pub async fn set_photo_tags(&self, photo_id: &str, names: &[String]) -> Result<Vec<ApiTag>, String> {
        let data = self
            .send_json(
                reqwest::Method::POST,
                &format!("/api/vision/photo/{}/tags", encodeURIComponent(photo_id)),
                serde_json::json!({ "names": names }),
            )
            .await?;
        Ok(serde_json::from_value(data).unwrap_or_default())
    }

    /// v2 物理联动：移动照片到分类（categoryId=None 移回图库根=未分类）
    pub async fn move_photo(&self, photo_id: &str, category_id: Option<&str>) -> Result<Photo, String> {
        let mut payload = serde_json::json!({});
        if let Some(cid) = category_id {
            payload["categoryId"] = serde_json::json!(cid);
        }
        let data = self
            .send_json(
                reqwest::Method::POST,
                &format!("/api/vision/photo/{}/move", encodeURIComponent(photo_id)),
                payload,
            )
            .await?;
        Ok(serde_json::from_value(data).map_err(|e| format!("移动解析失败：{}", e))?)
    }

    /// v2：图库私有分类列表（前缀计数口径）
    pub async fn categories_gallery(&self, gallery_id: &str) -> Result<Vec<Category>, String> {
        let data = self
            .get_json(&format!("/api/vision/gallery/{}/categories", encodeURIComponent(gallery_id)))
            .await?;
        Ok(serde_json::from_value(data).unwrap_or_default())
    }

    /// v2：移除照片单标签
    pub async fn remove_photo_tag(&self, photo_id: &str, tag_id: &str) -> Result<(), String> {
        let resp = self
            .http
            .delete(format!(
                "{}/api/vision/photo/{}/tag/{}",
                self.base,
                encodeURIComponent(photo_id),
                encodeURIComponent(tag_id)
            ))
            .header("Authorization", format!("Bearer {}", self.token_snapshot()))
            .send()
            .await
            .map_err(|e| format!("请求失败：{}", e))?;
        if resp.status().as_u16() == 401 {
            return Err("__SESSION_EXPIRED__".to_string());
        }
        if !resp.status().is_success() {
            return Err(format!("移除标签失败：HTTP {}", resp.status()));
        }
        Ok(())
    }
}

/// 查询参数值编码（等价 JS encodeURIComponent）
#[allow(non_snake_case)]
#[allow(non_snake_case)]
fn encodeURIComponent(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        let c = b as char;
        let unreserved = c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' || c == '!' || c == '~' || c == '*' || c == '\'' || c == '(' || c == ')';
        if unreserved {
            out.push(c);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}
