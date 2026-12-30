//! `Sounds` in `android/java`, through JNI.

use nsh::jni::{
    JNIEnv,
    errors::Result as JniResult,
    objects::{JClass, JObject, JValue},
};

pub(super) const AVAILABLE: bool = true;

pub(super) fn choose(kind: &str, name: &str) {
    with_sounds(|env, sounds, context| {
        let (kind, name) = (env.new_string(kind)?, env.new_string(name)?);
        let arguments = [JValue::Object(context), JValue::Object(&kind), JValue::Object(&name)];
        let signature = "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)V";
        env.call_static_method(sounds, "choose", signature, &arguments).map(drop)
    });
}

/// Whether it can be heard.
pub(super) fn play(kind: &str, name: &str, rings: bool) -> bool {
    with_sounds(|env, sounds, context| {
        let (kind, name) = (env.new_string(kind)?, env.new_string(name)?);
        let arguments =
            [JValue::Object(context), JValue::Object(&kind), JValue::Object(&name), JValue::Bool(rings.into())];
        let signature = "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;Z)Z";
        env.call_static_method(sounds, "play", signature, &arguments)?.z()
    })
    .unwrap_or(false)
}

pub(super) fn stop() {
    with_sounds(|env, sounds, _| env.call_static_method(sounds, "stop", "()V", &[]).map(drop));
}

fn with_sounds<T>(work: impl FnOnce(&mut JNIEnv<'_>, &JClass<'_>, &JObject<'_>) -> JniResult<T>) -> Option<T> {
    let done = nsh::with_env(|env| {
        // SAFETY: NSH sets the application context, a global reference it never
        // deletes, before an app's code runs.
        let context = unsafe { JObject::from_raw(ndk_context::android_context().context().cast()) };
        // The app's class loader knows the class; the one of a thread of Rust's does not.
        let loader = env.call_method(&context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
        let name = env.new_string("com.chatwave.app.Sounds")?;
        let class = env
            .call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?
            .l()?;
        work(env, &JClass::from(class), &context)
    });
    done.inspect_err(|error| log::warn!("sounds: {error}")).ok()
}
