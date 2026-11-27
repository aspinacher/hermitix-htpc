// 探针3：确认 replace 签名（1 参）
#[allow(dead_code)]
fn probe_replace(nav: &libadwaita::NavigationView, page: &libadwaita::NavigationPage) {
    nav.replace(&[page.clone()]);
    let _ = nav.visible_page();
    let _ = nav.navigation_stack();
}
fn main() {}
