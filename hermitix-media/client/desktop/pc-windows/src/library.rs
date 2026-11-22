//! 媒体库列表读取

use reqwest::Client;

/// app.log 轮转阈值：超过即滚动为 app.log.old（保留一代，总占用上限 2× 阈值）
const LOG_ROTATE_BYTES: u64 = 5 * 1024 * 1024;

/// 日志轮转：size 达阈值时把 app.log 滚动为 app.log.old（覆盖旧 .old）
fn rotate_log(dir: &str, threshold: u64) {
    let path = format!("{}\\app.log", dir);
    let Ok(meta) = std::fs::metadata(&path) else {
        return;
    };
    if meta.len() <= threshold {
        return;
    }
    let _ = std::fs::rename(&path, format!("{}\\app.log.old", dir));
}

/// B7：解析失败落盘（%LOCALAPPDATA%\hermitix-media\app.log），不静默降级
pub(crate) fn log_app(line: &str) {
    let Some(dir) = crate::cache::data_dir() else {
        return;
    };
    rotate_log(&dir, LOG_ROTATE_BYTES);
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(format!("{}\\app.log", dir))
    {
        use std::io::Write;
        let _ = writeln!(f, "{} {}", ts, line);
    }
}
#[derive(Debug, Clone, serde::Deserialize)]
#[allow(dead_code)]  // 展示层只用部分字段
pub struct MediaItem {
    pub id: String,
    #[serde(default, rename = "titleRaw")]
    pub title_raw: Option<String>,
    #[serde(default, rename = "objectKey")]
    pub object_key: Option<String>,
    #[serde(default, rename = "fileSize")]
    pub file_size: Option<i64>,
    #[serde(default)]
    pub duration: Option<i32>,
    #[serde(default)]
    pub width: Option<i32>,
    #[serde(default)]
    pub height: Option<i32>,
}

impl MediaItem {
    pub fn title(&self) -> String {
        self.title_raw
            .clone()
            .unwrap_or_else(|| self.id.clone())
    }
}

/// 分类条目（服务端 GET /api/categories 返回数组）
#[derive(Debug, Clone, serde::Deserialize)]
pub struct Category {
    pub id: String,
    pub name: String,
    #[serde(rename = "parentId", default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub sort: Option<i32>,
    #[serde(rename = "itemCount", default)]
    pub item_count: Option<i32>,
}

/// 展开后的分类树条目：depth 用于界面缩进
#[derive(Debug, Clone, PartialEq)]
pub struct CategoryNode {
    pub depth: usize,
    pub name: String,
    pub id: Option<String>,
    pub item_count: Option<i32>,
}

/// 把分类列表展开为有序树：同级按 sort、name 排序，父分类在前、子分类缩进。
///
/// 环保护：parentId 成环或深度超限时剪断，保证函数必然终止、不产生重复条目。
pub fn flatten_categories(cats: &[Category]) -> Vec<CategoryNode> {
    const MAX_DEPTH: usize = 8;

    let mut by_parent: std::collections::HashMap<&str, Vec<&Category>> =
        std::collections::HashMap::new();
    for c in cats {
        let key = c.parent_id.as_deref().filter(|p| !p.is_empty()).unwrap_or("");
        by_parent.entry(key).or_default().push(c);
    }
    for group in by_parent.values_mut() {
        group.sort_by(|a, b| {
            (a.sort.unwrap_or(100), &a.name).cmp(&(b.sort.unwrap_or(100), &b.name))
        });
    }

    let mut out = Vec::with_capacity(cats.len() + 1);
    let mut visited = std::collections::HashSet::new();
    fn walk(
        parent: &str,
        depth: usize,
        by_parent: &std::collections::HashMap<&str, Vec<&Category>>,
        visited: &mut std::collections::HashSet<String>,
        out: &mut Vec<CategoryNode>,
    ) {
        if depth > MAX_DEPTH {
            return;
        }
        if let Some(children) = by_parent.get(parent) {
            for c in children {
                if !visited.insert(c.id.clone()) {
                    continue; // 环：跳过已输出节点
                }
                out.push(CategoryNode {
                    depth,
                    name: c.name.clone(),
                    id: Some(c.id.clone()),
                    item_count: c.item_count,
                });
                walk(&c.id, depth + 1, by_parent, visited, out);
            }
        }
    }
    walk("", 0, &by_parent, &mut visited, &mut out);
    out
}

/// 拉取分类列表
pub async fn fetch_categories(base_url: &str, token: &str) -> Result<Vec<Category>, reqwest::Error> {
    let client = Client::builder().no_proxy().build().expect("reqwest client init");
    let resp = client
        .get(format!("{}/api/categories", base_url))
        .bearer_auth(token)
        .send()
        .await?
        .error_for_status()?;
    Ok(resp.json::<Vec<Category>>().await?)
}

/// 新建分类（可选父级）。服务端 POST /api/categories：201 返回裸对象（无 code/data 包装）
pub async fn create_category(
    base_url: &str,
    token: &str,
    name: &str,
    parent_id: Option<&str>,
) -> Result<(), String> {
    let client = Client::builder().no_proxy().build().expect("reqwest client init");
    let mut body = serde_json::json!({ "name": name });
    if let Some(p) = parent_id {
        if !p.is_empty() {
            body["parent_id"] = serde_json::json!(p);
        }
    }
    let resp = client
        .post(format!("{}/api/categories", base_url))
        .bearer_auth(token)
        .json(&body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    crate::api_client::check_status(resp).await
}

/// 删除分类（服务端 DELETE /api/categories/{id}：其下媒体置为未分类；有子分类时客户端先行拦截）
pub async fn delete_category(base_url: &str, token: &str, id: &str) -> Result<(), String> {
    let client = Client::builder().no_proxy().build().expect("reqwest client init");
    let resp = client
        .delete(format!("{}/api/categories/{}", base_url, id))
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    crate::api_client::check_status(resp).await
}

/// 媒体库（扫描根目录；客户端只读列表 + 触发扫描）
pub struct MediaLibrary {
    pub id: String,
    pub name: String,
}

/// 拉取媒体库列表（GET /api/libraries）
pub async fn fetch_libraries(base_url: &str, token: &str) -> Result<Vec<MediaLibrary>, String> {
    let client = Client::builder().no_proxy().build().expect("reqwest client init");
    let resp = client
        .get(format!("{}/api/libraries", base_url))
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    let json: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    let empty = Vec::new();
    let arr = json.as_array().unwrap_or(&empty);
    let mut libs = Vec::new();
    for v in arr {
        let id = v.get("id").and_then(|x| x.as_str()).unwrap_or_default().to_string();
        let name = v
            .get("name")
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .to_string();
        if !id.is_empty() {
            libs.push(MediaLibrary { id, name });
        }
    }
    Ok(libs)
}

/// 触发单库扫描（POST /api/libraries/{id}/scan，同步：服务端扫完返回计数）
/// 返回 (added, refreshed, skipped)
pub async fn scan_library(
    base_url: &str,
    token: &str,
    library_id: &str,
) -> Result<(u64, u64, u64), String> {
    let client = Client::builder().no_proxy().build().expect("reqwest client init");
    let resp = client
        .post(format!(
            "{}/api/libraries/{}/scan",
            base_url,
            urlencode_id(library_id)
        ))
        .bearer_auth(token)
        .json(&serde_json::json!({}))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    let json: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    let num = |k: &str| json.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
    Ok((num("added"), num("refreshed"), num("skipped")))
}

/// UUID 路径段直通（不含需转义字符）
fn urlencode_id(s: &str) -> &str {
    s
}

/// 移动媒体到分类（PUT /api/media/{id}；category_id 传空串 = 移出分类）
pub async fn assign_category(
    base_url: &str,
    token: &str,
    media_id: &str,
    category_id: &str,
) -> Result<(), String> {
    let client = Client::builder().no_proxy().build().expect("reqwest client init");
    let resp = client
        .put(format!("{}/api/media/{}", base_url, media_id))
        .bearer_auth(token)
        .json(&serde_json::json!({ "category_id": category_id }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    crate::api_client::check_status(resp).await
}

/// 重命名分类（服务端 PUT /api/categories/{id}：200 返回更新后的裸对象）
pub async fn rename_category(
    base_url: &str,
    token: &str,
    id: &str,
    name: &str,
) -> Result<(), String> {
    let client = Client::builder().no_proxy().build().expect("reqwest client init");
    let resp = client
        .put(format!("{}/api/categories/{}", base_url, id))
        .bearer_auth(token)
        .json(&serde_json::json!({ "name": name }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    crate::api_client::check_status(resp).await
}

/// 分页拉取媒体列表（可按分类过滤；category_id 传 None 时返回全部分类下条目）
pub async fn fetch_media(
    base_url: &str,
    token: &str,
    category_id: Option<&str>,
) -> Result<Vec<MediaItem>, reqwest::Error> {
    let client = Client::builder().no_proxy().build().expect("reqwest client init");
    // 分页拉全量：服务端按 page/size/total 分页，此前固定 page=1&size=50 导致大库静默截断（只显示前 50 条）
    const PAGE_SIZE: u32 = 200;
    const MAX_PAGES: u32 = 50; // 上限 10000 条：防御 count 异常的服务端空转
    let mut all: Vec<MediaItem> = Vec::new();
    let mut page: u32 = 1;
    loop {
        let mut url = format!("{}/api/media?page={}&size={}", base_url, page, PAGE_SIZE);
        if let Some(cid) = category_id {
            url.push_str(&format!("&category_id={}", cid));
        }
        let resp = client
            .get(&url)
            .bearer_auth(token)
            .send()
            .await?
            .error_for_status()?;
        let json: serde_json::Value = resp.json().await?;
        let empty = Vec::new();
        let arr = json
            .get("items")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or(empty);
        if arr.is_empty() {
            break;
        }
        for v in &arr {
            match serde_json::from_value::<MediaItem>(v.clone()) {
                Ok(item) => all.push(item),
                Err(e) => {
                    log_app(&format!("media item 解析失败: {} raw={}", e, v));
                }
            }
        }
        if arr.len() < PAGE_SIZE as usize || page >= MAX_PAGES {
            break;
        }
        if let Some(t) = json.get("total").and_then(|v| v.as_u64()) {
            if all.len() as u64 >= t {
                break;
            }
        }
        page += 1;
    }
    Ok(all)
}

/// 不按分类过滤的便捷方法（无头模式用）
pub async fn fetch_library(base_url: &str, token: &str) -> Result<Vec<MediaItem>, reqwest::Error> {
    fetch_media(base_url, token, None).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotate_log_threshold_boundaries() {
        // 纯决策逻辑借由临时目录验证：小阈值下滚动行为
        let dir = std::env::temp_dir().join(format!("hermit-log-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let dir_s = dir.to_string_lossy().to_string();
        let log_path = dir.join("app.log");
        std::fs::write(&log_path, "1234567890").unwrap(); // 10 字节
        super::rotate_log(&dir_s, 10); // 恰达阈值：不滚动（< 判定）
        assert!(log_path.exists(), "恰好等于阈值不应滚动");
        assert!(!dir.join("app.log.old").exists());
        std::fs::write(&log_path, "12345678901").unwrap(); // 11 字节 > 阈值
        super::rotate_log(&dir_s, 10);
        assert!(!log_path.exists(), "超阈值应滚动");
        assert!(dir.join("app.log.old").exists(), "旧日志应滚入 .old");
        // 再次轮转覆盖旧 .old（不报错）
        std::fs::write(&log_path, "1234567890123").unwrap();
        super::rotate_log(&dir_s, 10);
        assert!(dir.join("app.log.old").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotate_log_missing_file_noop() {
        let dir = std::env::temp_dir().join(format!("hermit-log-none-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        super::rotate_log(&dir.to_string_lossy(), 1); // 无 app.log：无操作不 panic
        assert!(!dir.join("app.log.old").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 活服务器真实响应形状（2026-11-23 抓取，标题为测试库名）：服务端字段演进时
    /// 客户端 serde 配置若漂移（camelCase rename 缺失等）会在此测试直接暴露
    #[test]
    fn media_item_parses_live_server_payload() {
        let raw = r#"{"id":"24c77e21-a2c8-4fba-8547-90b1090ae820","userId":"2","libraryId":null,"categoryId":null,"objectKey":"media/se7-test-1795243641.mp4","filePath":null,"fileSize":29,"duration":null,"codecVideo":null,"codecAudio":null,"width":null,"height":null,"bitrate":null,"hashMd5":null,"titleRaw":"SE7 测试视频","createdAt":null}"#;
        let item: MediaItem = serde_json::from_str(raw).expect("真实载荷应可解析");
        assert_eq!(item.id, "24c77e21-a2c8-4fba-8547-90b1090ae820");
        assert_eq!(item.title(), "SE7 测试视频", "titleRaw 应正确映射（camelCase rename）");
        assert_eq!(item.file_size, Some(29));
        assert_eq!(item.object_key.as_deref(), Some("media/se7-test-1795243641.mp4"));
        assert_eq!(item.duration, None, "服务端 null 应映射 None");
    }

    #[test]
    fn category_parses_with_and_without_item_count() {
        // R8 后服务器形状（含 itemCount 子树计数）
        let with_count: Category = serde_json::from_str(
            r#"{"id":"c1","name":"电影","parentId":null,"sort":1,"itemCount":12}"#,
        )
        .expect("itemCount 形状应可解析");
        assert_eq!(with_count.item_count, Some(12));
        // R8 前服务器形状（无 itemCount 字段——旧部署兼容）
        let without: Category = serde_json::from_str(
            r#"{"id":"c2","name":"剧集","parentId":"c1","sort":2}"#,
        )
        .expect("无 itemCount 形状应可解析（default 兜底）");
        assert_eq!(without.item_count, None);
        assert_eq!(without.parent_id.as_deref(), Some("c1"));
    }

    fn cat(id: &str, parent: Option<&str>, name: &str, sort: i32) -> Category {
        Category {
            id: id.to_string(),
            name: name.to_string(),
            parent_id: parent.map(|p| p.to_string()),
            sort: Some(sort),
            item_count: None,
        }
    }

    #[test]
    fn flatten_orders_parents_before_children() {
        let cats = vec![
            cat("anime", None, "动漫", 3),
            cat("movie", None, "电影", 1),
            cat("movie-cn", Some("movie"), "华语", 2),
            cat("movie-us", Some("movie"), "欧美", 1),
        ];
        let nodes = flatten_categories(&cats);
        let names: Vec<&str> = nodes.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, vec!["电影", "欧美", "华语", "动漫"]);
        assert_eq!(nodes[0].depth, 0);
        assert_eq!(nodes[1].depth, 1);
        assert_eq!(nodes[1].id.as_deref(), Some("movie-us"));
    }

    #[test]
    fn flatten_breaks_cycles() {
        // a 的父是 b，b 的父是 a：从根不可达，安全剪掉（不死循环、不重复输出）
        let cats = vec![
            cat("a", Some("b"), "A", 1),
            cat("b", Some("a"), "B", 1),
            cat("root", None, "R", 2),
        ];
        let nodes = flatten_categories(&cats);
        let ids: Vec<&str> = nodes.iter().filter_map(|n| n.id.as_deref()).collect();
        assert_eq!(ids, vec!["root"]);
        assert_eq!(nodes[0].depth, 0);
    }

    #[test]
    fn flatten_empty_input() {
        assert!(flatten_categories(&[]).is_empty());
    }
}