//! `SnapWidget` in `android/java`, through JNI.

use nsh::jni::{
    JNIEnv,
    errors::Result as JniResult,
    objects::{JClass, JObject, JValue},
};

use super::Shown;

pub(super) fn can_add() -> bool {
    with_widget(|env, widget, context| {
        env.call_static_method(widget, "canAdd", "(Landroid/content/Context;)Z", &[JValue::Object(context)])?.z()
    })
    .unwrap_or(false)
}

pub(super) fn add() {
    with_widget(|env, widget, context| {
        env.call_static_method(widget, "add", "(Landroid/content/Context;)V", &[JValue::Object(context)]).map(drop)
    });
}

/// On a thread of its own: the picture is made smaller.
pub(super) fn show(shown: &Shown) {
    let texts = [&shown.id, &shown.path, &shown.name, &shown.body].map(Clone::clone);
    let at = shown.at;
    std::thread::spawn(move || {
        with_widget(|env, widget, context| {
            let [id, path, name, body] = texts.map(|text| env.new_string(text));
            let (id, path, name, body) = (id?, path?, name?, body?);
            let arguments = [
                JValue::Object(context),
                JValue::Object(&id),
                JValue::Object(&path),
                JValue::Object(&name),
                JValue::Object(&body),
                JValue::Long(at),
            ];
            let signature = "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;J)V";
            env.call_static_method(widget, "show", signature, &arguments).map(drop)
        });
    });
}

pub(super) fn clear() {
    with_widget(|env, widget, context| {
        env.call_static_method(widget, "clear", "(Landroid/content/Context;)V", &[JValue::Object(context)]).map(drop)
    });
}

fn with_widget<T>(work: impl FnOnce(&mut JNIEnv<'_>, &JClass<'_>, &JObject<'_>) -> JniResult<T>) -> Option<T> {
    let done = nsh::with_env(|env| {
        // SAFETY: NSH sets the application context, a global reference it never
        // deletes, before an app's code runs.
        let context = unsafe { JObject::from_raw(ndk_context::android_context().context().cast()) };
        // A thread of Rust's finds only the system's classes by name.
        let loader = env.call_method(&context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
        let name = env.new_string("com.chatwave.app.SnapWidget")?;
        let class =
            env.call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?;
        work(env, &class.l()?.into(), &context)
    });
    done.inspect_err(|error| log::warn!("snaps: {error}")).ok()
}
