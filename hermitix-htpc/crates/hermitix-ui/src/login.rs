//! 登录域页（批次 B-1：账号密码登录 + 双行发现 + 注册/成员切换面）。
//! 按规则 22 于 2026-12-08 拆分，母文件留指针+单测。
//! - login/types.rs：DTO/enum/Context/类型别名/常量；
//! - login/page.rs：LoginPage struct + impl（539 行，达标）；
//! - 本文件：模块装配 + 单测。

pub mod types;
pub use types::*;
mod page;
pub use page::LoginPage;

#[cfg(test)]
mod tests {
    use super::*;
    use hermitix_core::profile::FamilyMember;
    use hermitix_net::discovery::DiscoveredServer;

    fn candidate(base_url: &str, version: Option<&str>) -> DiscoveredServer {
        let mut server =
            DiscoveredServer::new(base_url, hermitix_net::discovery::DiscoverySource::Mdns);
        server.version = version.map(str::to_string);
        server
    }

    #[test]
    fn validate_rejects_empty_either_field() {
        assert_eq!(
            validate_credentials("  ", "p"),
            Some("用户名或密码不能为空".to_string())
        );
        assert_eq!(
            validate_credentials("u", ""),
            Some("用户名或密码不能为空".to_string())
        );
        assert_eq!(validate_credentials("u", "p"), None);
    }

    #[test]
    fn server_display_marks_unconfigured_without_fallback() {
        assert_eq!(
            server_display(Some("http://nas:47850")),
            "服务端：http://nas:47850"
        );
        assert!(server_display(None).contains("未配置"));
        assert!(!server_display(None).contains("127.0.0.1"));
    }

    #[test]
    fn success_summary_carries_username_and_role() {
        let user = LoggedInUser {
            username: "dad".to_string(),
            role: "admin".to_string(),
        };
        assert_eq!(success_summary(&user), "已登录：dad（admin）");
    }

    #[test]
    fn header_session_text_converges_all_three_states() {
        let user = LoggedInUser {
            username: "dad".to_string(),
            role: "admin".to_string(),
        };
        assert_eq!(header_session_text(None, Some(&user)), "已登录：dad");
        assert_eq!(
            header_session_text(Some("http://nas:47850"), None),
            "http://nas:47850 · 未登录"
        );
        assert_eq!(header_session_text(None, None), "未配置服务端地址");
    }

    #[test]
    fn server_option_label_carries_source_and_version() {
        let server = candidate("http://nas:47850", Some("1.2.3"));
        assert_eq!(
            server_option_label(&server),
            "http://nas:47850（mDNS · 1.2.3）"
        );
        let unknown = candidate("http://nas:47850", None);
        assert!(server_option_label(&unknown).contains("未知"));
    }

    #[test]
    fn candidate_at_maps_row_to_candidate_minus_placeholder() {
        let servers = vec![
            candidate("http://a:47850", None),
            candidate("http://b:47850", None),
        ];
        assert!(candidate_at(&servers, 0).is_none());
        assert_eq!(
            candidate_at(&servers, 1).unwrap().base_url,
            "http://a:47850"
        );
        assert_eq!(
            candidate_at(&servers, 2).unwrap().base_url,
            "http://b:47850"
        );
        assert!(candidate_at(&servers, 3).is_none());
    }

    #[test]
    fn discovery_feedback_distinguishes_empty_from_count() {
        assert!(discovery_feedback(0).contains("未发现"));
        assert!(discovery_feedback(0).contains("手动"));
        assert_eq!(discovery_feedback(2), "发现 2 个服务端，请从下拉中选择");
    }

    #[test]
    fn manual_preview_normalizes_or_prompts_without_fallback() {
        assert_eq!(
            manual_preview("nas.lan"),
            "将连接并保存：http://nas.lan:47850"
        );
        assert!(manual_preview("   ").contains("请输入"));
        assert!(!manual_preview("   ").contains("127.0.0.1"));
    }

    // —— 家庭成员区（Q1）——

    fn member(name: &str, created: bool) -> FamilyMember {
        FamilyMember {
            name: name.to_string(),
            created,
        }
    }

    #[test]
    fn member_label_distinguishes_current_created_and_fresh() {
        let current = member("dad", true);
        assert_eq!(member_label(&current, "dad"), "dad · 当前");
        let created = member("kid", true);
        assert_eq!(member_label(&created, "dad"), "kid · 已创建");
        let fresh = member("grandpa", false);
        assert_eq!(member_label(&fresh, "dad"), "grandpa · 未创建");
    }

    #[test]
    fn switch_feedback_texts_are_explicit() {
        assert!(current_member_feedback("kid").contains("当前已在"));
        assert!(switch_started_feedback("mom").contains("重启"));
        assert!(switch_disabled_feedback().contains("未启用"));
        // 禁默认兜底：切换文案不得暗示有静默回落路径
        assert!(!switch_disabled_feedback().contains("dad"));
    }

    #[test]
    fn validate_registration_accepts_normalized_credentials() {
        assert_eq!(validate_registration("dad", "secret1"), None);
        // 归一化口径：trim+lowercase 后判（镜像服务端），非原始串直接拒
        assert_eq!(validate_registration("  Dad-01  ", "secret1"), None);
        assert_eq!(
            validate_registration("a", "secret1"),
            Some("用户名须为 2-64 位小写字母/数字/下划线/连字符".to_string())
        );
        assert_eq!(
            validate_registration("用", "secret1"),
            Some("用户名须为 2-64 位小写字母/数字/下划线/连字符".to_string())
        );
        assert_eq!(
            validate_registration(&"d".repeat(65), "secret1"),
            Some("用户名须为 2-64 位小写字母/数字/下划线/连字符".to_string())
        );
        assert_eq!(
            validate_registration("dad", "short"),
            Some("密码长度须为 6-128".to_string())
        );
        assert_eq!(
            validate_registration("dad", &"p".repeat(129)),
            Some("密码长度须为 6-128".to_string())
        );
    }

    #[test]
    fn register_feedback_texts_carry_dual_state_contract() {
        // 常驻提示须讲清双态：引导态匿名建管 / 其后需授权
        let hint = register_hint();
        assert!(!hint.is_empty());
        assert!(hint.contains("首次部署"));
        assert!(hint.contains("授权"));
        // 未启用反馈显式说明，禁静默无反馈
        assert!(register_disabled_feedback().contains("未启用"));
    }
}
