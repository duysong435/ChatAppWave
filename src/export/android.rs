//! `Export` in `android/java`, through JNI.

use nsh::jni::{
    JNIEnv,
    errors::Result as JniResult,
    objects::{JClass, JObject, JValue},
};

pub(crate) const AVAILABLE: bool = true;

pub(super) async fn save(name: String, mime: &'static str, bytes: Vec<u8>) -> bool {
    // Not on the engine's thread: it may be megabytes.
    let (sender, result) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let _ = sender.try_send(nsh::with_env(|env| write(env, &name, mime, &bytes)));
    });
    match result.recv().await {
        Ok(Ok(saved)) => saved,
        Ok(Err(error)) => {
            log::warn!("exporting: {error}");
            false
        }
        Err(_) => false,
    }
}

fn write(env: &mut JNIEnv<'_>, name: &str, mime: &str, bytes: &[u8]) -> JniResult<bool> {
    // SAFETY: NSH sets the application context, a global reference it never
    // deletes, before an app's code runs.
    let context = unsafe { JObject::from_raw(ndk_context::android_context().context().cast()) };
    let loader = env.call_method(&context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
    let class = env.new_string("com.chatwave.app.Export")?;
    let class = env
        .call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&class)])?
        .l()?;
    let (name, mime) = (env.new_string(name)?, env.new_string(mime)?);
    let bytes = env.byte_array_from_slice(bytes)?;
    env.call_static_method(
        JClass::from(class),
        "save",
        "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;[B)Z",
        &[JValue::Object(&context), JValue::Object(&name), JValue::Object(&mime), JValue::Object(&bytes)],
    )?
    .z()
}
