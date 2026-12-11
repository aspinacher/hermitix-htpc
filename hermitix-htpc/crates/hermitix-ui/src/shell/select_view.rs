//! 导航收口 helper（rule-22 拆分：自 shell.rs 迁入）。
//!
//! ⑩轮（补篇九）：导航**二分**——页 id 若命中域路由表（域内路由，如 `media.player`）
//! → 切该域的**域内栈**；否则按域页 id（如 `video`）→ 切**域级栈**。
//! 仍保持**单一收口**（不新增第二条导航路径）。

use gtk4::prelude::*;
use gtk4::{Button, Stack};

/// 导航目标判定（纯函数，可单测）：
/// - `InDomain(domain_id, route_id)`：命中域路由表 → 切该域的域内栈页；
/// - `Domain(domain_id)`：域页 id → 切域级栈；
/// - `System(system_id)`：系统页 id（登录/设置，`nav_system_entries`）→ 切该系统栈页；
/// - `Unknown`：未知名（**禁回落猜路由**，不切页）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NavTarget {
    /// 域内路由（域 id + 该域内路由 id）。
    InDomain(&'static str, &'static str),
    /// 域级页（域 id）。
    Domain(&'static str),
    /// 系统页（登录/设置等；㊿+13轮：此前系统页 id 落到 Unknown → **登录页打不开**）。
    System(&'static str),
    /// 未知名（不切页）。
    Unknown,
}

/// 导航目标二分判定（纯函数）：
/// `domain_routes` = 域 id → 该域路由声明切片（注册表）；`domain_ids` = 域页 id 集合。
/// 判据顺序：**先查域路由表**（域内路由含点，域页 id 不含点），再查域页 id。
pub(super) fn resolve_nav_target(
    id: &str,
    domain_routes: &[(&'static str, &'static [hermitix_core::router::RouteDecl])],
    domain_ids: &[&'static str],
) -> NavTarget {
    for (domain, decls) in domain_routes {
        if let Some(decl) = hermitix_core::router::resolve_route(decls, id) {
            // 归属一致性校验（core 唯一真相）：注册表 key 与路由前缀不一致 → 跳过该域
            // （**禁跨域误命中**：如误把 MEDIA_ROUTES 挂到 video 域）。
            if hermitix_core::router::route_belongs_to(domain, decl.id.0) {
                return NavTarget::InDomain(domain, decl.id.0);
            }
        }
    }
    // 域页 id：直接用注册表里的 'static 元素（禁复制 id——本判据返回值须 'static）。
    for domain in domain_ids {
        if *domain == id {
            return NavTarget::Domain(domain);
        }
    }

    // 系统页 id（登录/设置）：系统页**不在域页集合**内 → 此前落 Unknown → **登录页打不开**
    // （㊿+13轮）。系统页 id 同样取注册表 'static 元素（禁复制 id）。
    for (system_id, _) in crate::pages::nav_system_entries() {
        if *system_id == id {
            return NavTarget::System(system_id);
        }
    }

    NavTarget::Unknown
}

/// 单一导航收口：切页 + active 态联动（导航按钮与快捷入口共用）。
pub(super) fn select_view(stack: &Stack, buttons: &[(String, Button)], id: &str) {
    stack.set_visible_child_name(id);
    for (other_id, other_btn) in buttons {
        if other_id == id {
            other_btn.add_css_class("active");
        } else {
            other_btn.remove_css_class("active");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ㊿+13轮：系统页 id（登录/设置）必须命中 `System`（正例）。
    ///
    /// 背景（用户实测「登录页打不开」）：系统页**不在域页集合** → 此前落 `Unknown` →
    /// navigate 只记 Warn「导航目标未知名（login）：已忽略」→ **不切页**。
    #[test]
    fn system_page_ids_resolve_to_system_target() {
        let routes = vec![("media", hermitix_core::router::MEDIA_ROUTES)];
        let domains = crate::pages::domain_ids();
        for (system_id, _) in crate::pages::nav_system_entries() {
            assert_eq!(
                resolve_nav_target(system_id, &routes, &domains),
                NavTarget::System(system_id),
                "系统页 {system_id} 必须解析为 System"
            );
        }
        assert_eq!(
            resolve_nav_target(crate::pages::LOGIN_ID, &routes, &domains),
            NavTarget::System(crate::pages::LOGIN_ID),
            "登录页必须可导航"
        );
    }

    /// ⑩轮：导航二分判据（正例=域内路由/域页；反例=未知名禁回落）。
    #[test]
    fn resolve_nav_target_splits_domain_route_and_domain_page() {
        let routes = vec![("media", hermitix_core::router::MEDIA_ROUTES)];
        let domains = ["video", "photos", "books"];
        // 正例①：域内路由 → 命中域路由表。
        assert_eq!(
            resolve_nav_target("media.player", &routes, &domains),
            NavTarget::InDomain("media", "media.player")
        );
        // 正例②：域页 id → 域级。
        assert_eq!(
            resolve_nav_target("video", &routes, &domains),
            NavTarget::Domain("video")
        );
        // 反例①：未知名 → Unknown（**禁回落猜路由**）。
        assert_eq!(
            resolve_nav_target("media.nope", &routes, &domains),
            NavTarget::Unknown
        );
        assert_eq!(
            resolve_nav_target("nope", &routes, &domains),
            NavTarget::Unknown
        );
    }

    /// ⑩轮：域未注册 → 域内路由不可达（Unknown）。
    #[test]
    fn resolve_nav_target_unregistered_domain_is_unreachable() {
        // 空注册表：域内路由不可达。
        assert_eq!(
            resolve_nav_target("media.player", &[], &["video"]),
            NavTarget::Unknown
        );
        // 注册了别的域 → 仍不可达（禁跨域误命中）。
        let routes = vec![("video", hermitix_core::router::MEDIA_ROUTES)];
        assert_eq!(
            resolve_nav_target("media.player", &routes, &["video"]),
            NavTarget::Unknown
        );
    }
}
