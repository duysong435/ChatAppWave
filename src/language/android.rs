//! `Language` in `android/java`, through JNI: notifications and the widget show
//! while the app does not run.

use nsh::jni::objects::{JClass, JObject, JValue};

pub(super) fn tell(code: &str) {
    let done = nsh::with_env(|env| {
        // SAFETY: NSH sets the application context, a global reference it never
        // deletes, before an app's code runs.
        let context = unsafe { JObject::from_raw(ndk_context::android_context().context().cast()) };
        // The app's class loader knows the class; the one of a thread of Rust's does not.
        let loader = env.call_method(&context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
        let name = env.new_string("com.chatwave.app.Language")?;
        let class = env
            .call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?
            .l()?;
        let code = env.new_string(code)?;
        let arguments = [JValue::Object(&context), JValue::Object(&code)];
        env.call_static_method(JClass::from(class), "set", "(Landroid/content/Context;Ljava/lang/String;)V", &arguments).map(drop)
    });
    if let Err(error) = done {
        log::warn!("language: {error}");
    }
}
