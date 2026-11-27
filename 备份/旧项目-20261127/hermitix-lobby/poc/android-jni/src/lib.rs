//! PoC-A 进阶：真实 hermit-core 生产函数（redact::redact_secrets）在 Android 上经 JNI 执行。
//! JNI 符号规则：包名 com.bb_docs 中下划线转义为 _1。

use jni::objects::{JClass, JString};
use jni::JNIEnv;

/// Java: public native String redactSecrets(String input)
/// 调用 hermit-core::redact::redact_secrets（日志脱敏生产代码）。
#[no_mangle]
pub extern "system" fn Java_com_bb_1docs_poca_MainActivity_redactSecrets<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    input: JString<'local>,
) -> JString<'local> {
    let s: String = env.get_string(&input).map(|s| s.into()).unwrap_or_default();
    let redacted = hermit_core::redact::redact_secrets(&s);
    env.new_string(redacted).expect("new_string failed")
}