//! `Language` in `android/java`, through JNI: notifications and the widget show
//! while the app does not run.

use nsh::jni::{
    JNIEnv,
    errors::Result,
    objects::{JClass, JObject, JString, JValue},
};

fn context() -> JObject<'static> {
    // SAFETY: NSH sets the application context, a global reference it never
    // deletes, before an app's code runs.
    unsafe { JObject::from_raw(ndk_context::android_context().context().cast()) }
}

/// The app's class loader knows the class; the one of a thread of Rust's does not.
fn class<'a>(env: &mut JNIEnv<'a>) -> Result<JClass<'a>> {
    let loader = env.call_method(context(), "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
    let name = env.new_string("com.chatwave.app.Language")?;
    let class = env.call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?;
    Ok(JClass::from(class.l()?))
}

/// The first language of the phone. Not as the framework has it: Android puts one
/// that the app has texts in before it.
pub(super) fn phone() -> String {
    let told = nsh::with_env(|env| {
        let class = class(env)?;
        let first = JString::from(env.call_static_method(class, "phone", "()Ljava/lang/String;", &[])?.l()?);
        Ok(String::from(env.get_string(&first)?))
    });
    told.unwrap_or_else(|error| {
        log::warn!("the phone's language: {error}");
        super::first_told()
    })
}

pub(super) fn tell(code: &str) {
    let done = nsh::with_env(|env| {
        let class = class(env)?;
        let context = context();
        let code = env.new_string(code)?;
        let arguments = [JValue::Object(&context), JValue::Object(&code)];
        env.call_static_method(class, "set", "(Landroid/content/Context;Ljava/lang/String;)V", &arguments).map(drop)
    });
    if let Err(error) = done {
        log::warn!("language: {error}");
    }
}
