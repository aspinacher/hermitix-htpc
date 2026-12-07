// media category tree (rule-22 split)
#[allow(unused_imports)]
use super::common::MAX_CATEGORY_DEPTH;
#[allow(unused_imports)]
use super::dto::CategoryDto;
#[allow(unused_imports)]
use crate::db;
#[allow(unused_imports)]
use std::collections::HashMap;
#[allow(unused_imports)]
use std::collections::HashSet;

/// 扁平分类节点（UI 树渲染：depth 缩进、保序、item_count 透传）。
#[derive(Debug, Clone, PartialEq)]
pub struct CategoryNode {
    pub depth: usize,
    pub id: String,
    pub name: String,
    pub item_count: Option<i64>,
}

/// 分类树扁平化只读视图（服务端 DTO 与本地缓存行同一 traversal 口径，零转换拷贝）。
pub trait CategoryRef {
    fn id(&self) -> &str;
    fn parent_id(&self) -> Option<&str>;
    fn name(&self) -> &str;
    fn sort(&self) -> i64;
    fn item_count(&self) -> Option<i64>;
}

impl CategoryRef for CategoryDto {
    fn id(&self) -> &str {
        &self.id
    }
    fn parent_id(&self) -> Option<&str> {
        self.parent_id.as_deref()
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn sort(&self) -> i64 {
        self.sort.unwrap_or(0)
    }
    fn item_count(&self) -> Option<i64> {
        self.item_count
    }
}

impl CategoryRef for db::categories::CategoryRow {
    fn id(&self) -> &str {
        &self.id
    }
    fn parent_id(&self) -> Option<&str> {
        self.parent_id.as_deref()
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn sort(&self) -> i64 {
        self.sort
    }
    fn item_count(&self) -> Option<i64> {
        None // 缓存行无线计数（item_count 仅服务端响应携带，子树计数不回落本地表）
    }
}

/// 分类列表 → 有序扁平树（旧仓 flatten_categories 拍平，环保护强化）。
///
/// - 父在前、子缩进（depth）；同级按 (sort, name) 保序；
/// - **环保护**：visited 集合断环（parent 环/自环二次命中即剪断，函数必然终止）；
/// - **深度上限** MAX_CATEGORY_DEPTH 防爆栈；
/// - **不丢节点**：根遍历后按原列表顺序补扫未达节点（成环/自环脏数据不丢——
///   parent_id 无外键约束的旧档口，服务端 subtreeIds 同款 seen 防御）。
pub fn flatten_categories<T: CategoryRef>(cats: &[T]) -> Vec<CategoryNode> {
    let mut by_parent: HashMap<&str, Vec<&T>> = HashMap::new();
    for c in cats {
        let key = c.parent_id().filter(|p| !p.is_empty()).unwrap_or("");
        by_parent.entry(key).or_default().push(c);
    }
    for group in by_parent.values_mut() {
        group.sort_by(|a, b| (a.sort(), a.name()).cmp(&(b.sort(), b.name())));
    }
    let mut out: Vec<CategoryNode> = Vec::with_capacity(cats.len());
    let mut visited: HashSet<&str> = HashSet::new();
    // 第一遍：从根（parent 为空/不存在）DFS；visited 断环、深度上限防爆栈。
    walk("", 0, &by_parent, &mut visited, &mut out);
    // 第二遍：补扫未达节点（成环/自环/悬挂脏数据），每节点恰输出一次（不丢节点）。
    while visited.len() < cats.len() {
        let before = visited.len();
        for c in cats {
            if !visited.contains(c.id()) {
                visited.insert(c.id());
                out.push(CategoryNode {
                    depth: 0,
                    id: c.id().to_string(),
                    name: c.name().to_string(),
                    item_count: c.item_count(),
                });
                walk(c.id(), 1, &by_parent, &mut visited, &mut out);
            }
        }
        if visited.len() == before {
            break; // 防御：cats 有限本不会发生；兜底防死循环
        }
    }
    out
}

fn walk<'a, T: CategoryRef>(
    parent: &str,
    depth: usize,
    by_parent: &HashMap<&'a str, Vec<&'a T>>,
    visited: &mut HashSet<&'a str>,
    out: &mut Vec<CategoryNode>,
) {
    let Some(children) = by_parent.get(parent) else {
        return;
    };
    for c in children {
        if depth >= MAX_CATEGORY_DEPTH || !visited.insert(c.id()) {
            continue; // 深度超限或环上二次命中：剪断
        }
        out.push(CategoryNode {
            depth,
            id: c.id().to_string(),
            name: c.name().to_string(),
            item_count: c.item_count(),
        });
        walk(c.id(), depth + 1, by_parent, visited, out);
    }
}
