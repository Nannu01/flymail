use std::sync::OnceLock;

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::{JNIEnv, JavaVM};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::HostError;

struct Host {
    vm: JavaVM,
    class: GlobalRef,
}

static HOST: OnceLock<Host> = OnceLock::new();

fn failed(e: impl std::fmt::Display) -> HostError {
    HostError(e.to_string())
}

/// Remembers how to reach Kotlin. Called once, when the library is loaded.
///
/// The class comes from there because threads made by Rust cannot look up the app's classes.
pub fn start(env: &JNIEnv<'_>, host: &JClass<'_>) {
    if let (Ok(vm), Ok(class)) = (env.get_java_vm(), env.new_global_ref(host)) {
        let _ = HOST.set(Host { vm, class });
    }
}

/// Asks Kotlin (`Host.call`) for something, and waits for the answer.
pub fn call<T: DeserializeOwned>(name: &str, input: &impl Serialize) -> Result<T, HostError> {
    let host = HOST
        .get()
        .ok_or_else(|| HostError("the Android side has not started".into()))?;
    let input = serde_json::to_string(input).map_err(failed)?;
    let mut env = host.vm.attach_current_thread().map_err(failed)?;
    let answer = env
        .with_local_frame(8, |env| -> Result<String, jni::errors::Error> {
            let name = env.new_string(name)?;
            let input = env.new_string(input)?;
            let class: &JObject<'_> = host.class.as_obj();
            let class: &JClass<'_> = class.into();
            let out = env
                .call_static_method(
                    class,
                    "call",
                    "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
                    &[JValue::Object(&name), JValue::Object(&input)],
                )?
                .l()?;
            let out = JString::from(out);
            Ok(env.get_string(&out)?.into())
        })
        .map_err(|e| {
            // A pending exception would break the next call.
            let _ = env.exception_clear();
            failed(e)
        })?;
    let answer: Answer<T> = serde_json::from_str(&answer).map_err(failed)?;
    match answer {
        Answer::Ok(value) => Ok(value),
        Answer::Error(e) => Err(HostError(e)),
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum Answer<T> {
    Ok(T),
    Error(String),
}

/// Runs `handler` with what Kotlin asked through `Native.call`.
pub fn answer<'a>(
    env: &mut JNIEnv<'a>,
    name: &JString<'a>,
    input: &JString<'a>,
    handler: fn(&str, &str) -> String,
) -> JString<'a> {
    let text = |env: &mut JNIEnv<'a>, s: &JString<'a>| -> String {
        env.get_string(s).map(Into::into).unwrap_or_default()
    };
    let (name, input) = (text(env, name), text(env, input));
    let out = handler(&name, &input);
    env.new_string(out)
        .unwrap_or_else(|_| JString::from(JObject::null()))
}
