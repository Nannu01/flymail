//! The bridge between Rust and the Kotlin side of the Android app: one function in each
//! direction, with a name and JSON in and out (`docs/ANDROID.md`).
//!
//! Kotlin is `gen/android/app/src/main/java/dev/flymail/android/`: `Native` calls Rust, `Host`
//! is called by it. On the other systems this crate only holds [`HostError`].

use std::fmt;

/// Kotlin could not do what it was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostError(pub String);

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for HostError {}

#[cfg(target_os = "android")]
mod bridge;

#[cfg(target_os = "android")]
pub use bridge::{answer, call, start};
#[cfg(target_os = "android")]
pub use jni;

/// Exports the functions `Native` declares in Kotlin. `$handler` is a
/// `fn(name: &str, input: &str) -> String`; it may block.
#[cfg(target_os = "android")]
#[macro_export]
macro_rules! entry_points {
    ($handler:path) => {
        #[unsafe(no_mangle)]
        pub extern "system" fn Java_dev_flymail_android_Native_start(
            env: $crate::jni::JNIEnv<'_>,
            _this: $crate::jni::objects::JObject<'_>,
            host: $crate::jni::objects::JClass<'_>,
        ) {
            $crate::start(&env, &host);
        }

        #[unsafe(no_mangle)]
        pub extern "system" fn Java_dev_flymail_android_Native_call<'a>(
            mut env: $crate::jni::JNIEnv<'a>,
            _this: $crate::jni::objects::JObject<'a>,
            name: $crate::jni::objects::JString<'a>,
            input: $crate::jni::objects::JString<'a>,
        ) -> $crate::jni::objects::JString<'a> {
            $crate::answer(&mut env, &name, &input, $handler)
        }
    };
}
