// fixture：白名单样本（clean/ 目录），应零违例。
// 写法约定：manual_gpu / manual_touch / CEC 标记写在 ignore 属性上方的连续注释行。

// manual_gpu: 需连接 GPU 才能跑
#[test]
#[ignore]
fn manual_gpu_whitelisted() {}

// manual_touch: 需人工点击触摸屏
#[test]
#[ignore]
fn manual_touch_whitelisted() {}

// CEC: 需 HDMI CEC 总线环境
#[test]
#[ignore]
fn cec_whitelisted() {}

#[test]
fn skip_when_service_ready() {}
