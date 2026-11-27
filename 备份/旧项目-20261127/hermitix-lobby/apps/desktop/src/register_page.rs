//! 注册页（B1）：用户名 / 密码 / 确认密码 / 邮箱（可选）。
//! 成功后回登录页并预填用户名（服务端契约：POST /api/auth/register，SPEC 第 2/4 节）。
use crate::db_actor::DbActor;
use gtk::prelude::*;

/// 用户名规则与服务端一致：3-24 字符，[a-z0-9_-]。
pub fn valid_username(u: &str) -> bool {
    let n = u.chars().count();
    (3..=24).contains(&n)
        && u.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// 构建注册页并挂到 stack（页名 "register"）；login_username 用于成功后预填登录页。
pub fn build(
    db: &Option<DbActor>,
    stack: &libadwaita::NavigationView,
    login_username: &gtk::Entry,
) -> gtk::Box {
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 12);
    box_.set_margin_top(64);
    box_.set_margin_bottom(64);
    box_.set_margin_start(180);
    box_.set_margin_end(180);
    box_.set_valign(gtk::Align::Center);

    let title = gtk::Label::new(Some("注册账户"));
    title.add_css_class("title-1");
    let username = gtk::Entry::new();
    username.set_placeholder_text(Some("用户名（3-24 位小写字母/数字/_/-）"));
    let password = gtk::PasswordEntry::new();
    password.set_placeholder_text(Some("密码（至少 8 位）"));
    password.set_show_peek_icon(true);
    let confirm = gtk::PasswordEntry::new();
    confirm.set_placeholder_text(Some("确认密码"));
    confirm.set_show_peek_icon(true);
    let email = gtk::Entry::new();
    email.set_placeholder_text(Some("邮箱（可选，仅用于重置密码）"));
    let submit = gtk::Button::with_label("注册");
    submit.add_css_class("suggested-action");
    let back_link = gtk::Button::with_label("返回登录");
    back_link.add_css_class("flat");
    let status = gtk::Label::new(Some(""));
    status.add_css_class("caption");

    box_.append(&title);
    box_.append(&username);
    box_.append(&password);
    box_.append(&confirm);
    box_.append(&email);
    box_.append(&submit);
    box_.append(&back_link);
    box_.append(&status);

    {
        let db_s = db.clone();
        let stack_s = stack.clone();
        let username_s = username.clone();
        let password_s = password.clone();
        let confirm_s = confirm.clone();
        let email_s = email.clone();
        let status_s = status.clone();
        let submit_s = submit.clone();
        let login_username_s = login_username.clone();
        submit.connect_clicked(move |_| {
            let u = username_s.text().trim().to_string();
            let p = password_s.text().to_string();
            let c = confirm_s.text().to_string();
            let e = email_s.text().trim().to_string();
            if !valid_username(&u) {
                status_s.set_text("用户名需 3-24 位，仅小写字母/数字/_/-");
                return;
            }
            if p.chars().count() < 8 {
                status_s.set_text("密码至少 8 位");
                return;
            }
            if p != c {
                status_s.set_text("两次输入的密码不一致");
                return;
            }
            if !e.is_empty() && !e.contains('@') {
                status_s.set_text("邮箱格式不正确");
                return;
            }
            submit_s.set_sensitive(false);
            status_s.set_text("注册中…");
            let base = db_s
                .as_ref()
                .and_then(|d| d.get_setting("server_url"))
                .unwrap_or_else(|| String::from("http://localhost:8082"));
            let email_opt = if e.is_empty() { None } else { Some(e) };
            // 响应闭包按值捕获，外层 Fn 闭包需保留原件 → 先克隆
            let login_u = login_username_s.clone();
            let uname_v = username_s.clone();
            let status_r = status_s.clone();
            let submit_r = submit_s.clone();
            let stack_r = stack_s.clone();
            crate::run_bg(
                move || {
                    hermit_client::AuthClient::new(&base)
                        .register(&u, &p, email_opt.as_deref(), Some("desktop"))
                        .map(|_| ())
                        .map_err(|err| err.to_string())
                },
                move |result| match result {
                    Ok(()) => {
                        // 成功：回登录页并预填用户名（不自动登录，凭据由用户确认后输入）
                        login_u.set_text(&uname_v.text());
                        status_r.set_text("");
                        submit_r.set_sensitive(true);
                        stack_r.pop();
                    }
                    Err(err) => {
                        status_r.set_text(&format!("注册失败：{err}"));
                        submit_r.set_sensitive(true);
                    }
                },
            );
        });
    }
    {
        let stack_b = stack.clone();
        back_link.connect_clicked(move |_| {
            stack_b.pop();
        });
    }
    box_
}

#[cfg(test)]
mod tests {
    use super::valid_username;

    #[test]
    fn accepts_valid_usernames() {
        assert!(valid_username("abc"));
        assert!(valid_username("user_1"));
        assert!(valid_username("a-b_c9"));
        assert!(valid_username(&"a".repeat(24)));
    }

    #[test]
    fn rejects_invalid_usernames() {
        assert!(!valid_username("ab"));
        assert!(!valid_username(&"a".repeat(25)));
        assert!(!valid_username("Abc"));
        assert!(!valid_username("a b"));
        assert!(!valid_username("用户名"));
        assert!(!valid_username(""));
    }
}
