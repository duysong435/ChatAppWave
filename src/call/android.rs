//! What a call needs of Android besides the web view.

use nsh::jni::{
    JNIEnv, NativeMethod,
    errors::Result as JniResult,
    objects::{JClass, JObject, JString, JValue},
    sys::{jboolean, jlong},
};
use nsh_core::prelude::*;

/// `WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON`.
const KEEP_SCREEN_ON: i32 = 128;

/// Keeps the screen on: the microphone and the camera stop when the app is
/// not in front.
pub(super) async fn keep_awake(on: bool) {
    let done = with_activity(move |env, activity| {
        let window = env.call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?.l()?;
        let method = if on { "addFlags" } else { "clearFlags" };
        env.call_method(&window, method, "(I)V", &[JValue::Int(KEEP_SCREEN_ON)]).map(drop)
    });
    if !done.await {
        log::warn!("call: the screen may turn off");
    }
}

/// Lets the page of a call have the microphone and the camera.
///
/// NSH (0.11.0 and 0.11.1) reads `capabilities.webview.media` of `nsh.json`
/// for apps in TSX only: its Android host gives an app in Rust the default,
/// which is neither. This answers in its place, as `nsh.json` declares. The
/// system still asks the user. Not needed once NSH reads them.
pub(super) async fn allow_media() {
    let done = with_activity(|env, activity| {
        let loader =
            env.call_method(activity, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
        let name = env.new_string("com.longbridge.nsh.Native")?;
        let native = env.call_method(
            &loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&name)],
        )?;
        let native = JClass::from(native.l()?);
        let method = NativeMethod {
            name: "allowsWebMedia".into(),
            sig: "(JLjava/lang/String;)Z".into(),
            fn_ptr: allows_web_media as *mut _,
        };
        // SAFETY: the function has the signature given.
        unsafe { env.register_native_methods(&native, &[method]) }
    });
    if !done.await {
        log::warn!("call: the page gets no microphone");
    }
}

extern "system" fn allows_web_media(
    mut env: JNIEnv<'_>,
    _: JClass<'_>,
    _host: jlong,
    kind: JString<'_>,
) -> jboolean {
    let Ok(kind) = env.get_string(&kind) else {
        return 0;
    };
    matches!(String::from(kind).as_str(), "microphone" | "camera").into()
}

/// Runs `work` on the main thread; whether it was done.
async fn with_activity(
    work: impl FnOnce(&mut JNIEnv<'_>, &JObject<'_>) -> JniResult<()> + Send + 'static,
) -> bool {
    let done = run_on_main_thread(move || {
        nsh::with_env(|env| match nsh::presenting_activity(env)? {
            Some(activity) => work(env, &activity).map(|()| true),
            None => Ok(false),
        })
    });
    matches!(done.await, Ok(Ok(true)))
}
