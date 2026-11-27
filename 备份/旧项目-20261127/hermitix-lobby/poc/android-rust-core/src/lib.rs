//! PoC-A：Rust 核心交叉编译为 Android 动态库 + JNI 入口（Java 壳直接调用）。
//!
//! 两层验证：
//! 1. 纯核心逻辑（normalize_title）——hermit-core 复用的替身
//! 2. JNI ABI（Java_com_bb_1docs_...，包名下划线按 JNI 规则转义为 _1）——Android 壳可达

use std::os::raw::{c_char};
use std::ffi::{CString, CStr};

/// 模拟核心能力：规范化标题（hermit-core 真实逻辑的替身）
pub fn normalize_title(t: &str) -> String {
    t.trim().to_lowercase().chars().filter(|c| !c.is_whitespace()).collect()
}

/// C ABI 入口（备用于 UniFFI/手动 RegisterNatives）
#[no_mangle]
pub extern "C" fn poc_normalize(input: *const c_char) -> *mut c_char {
    unsafe {
        let s = CStr::from_ptr(input).to_string_lossy();
        let out = CString::new(normalize_title(&s)).unwrap();
        out.into_raw()
    }
}

/// 标准 JNI 入口：Java 侧 public native String pocNormalize(String) 直接绑定。
#[no_mangle]
pub extern "system" fn Java_com_bb_1docs_poca_MainActivity_pocNormalize<'local>(
    mut env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    input: jni::objects::JString<'local>,
) -> jni::objects::JString<'local> {
    let s: String = env
        .get_string(&input)
        .map(|s| s.into())
        .unwrap_or_default();
    let out = env
        .new_string(normalize_title(&s))
        .expect("new_string failed");
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn normalize_works() {
        assert_eq!(super::normalize_title("  Super  Mario "), "supermario");
    }
}