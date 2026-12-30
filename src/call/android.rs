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
    if done.await.is_none() {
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
        let native = class(env, activity, "com.longbridge.nsh.Native")?;
        let method = NativeMethod {
            name: "allowsWebMedia".into(),
            sig: "(JLjava/lang/String;)Z".into(),
            fn_ptr: allows_web_media as *mut _,
        };
        // SAFETY: the function has the signature given.
        unsafe { env.register_native_methods(&native, &[method]) }
    });
    if done.await.is_none() {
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

/// Whether the user can choose where a call is heard.
pub(super) const HAS_SPEAKER: bool = true;

/// Has the call heard through the loudspeaker, or else a headset or the
/// earpiece. `start`: the user did not choose yet, and a headset goes first.
/// Whether it is the loudspeaker now.
pub(super) async fn route(speaker: bool, start: bool) -> bool {
    let done = with_activity(move |env, activity| {
        let audio = class(env, activity, "com.chatwave.app.CallAudio")?;
        let arguments = [JValue::Object(activity), JValue::Bool(speaker.into()), JValue::Bool(start.into())];
        env.call_static_method(audio, "route", "(Landroid/content/Context;ZZ)Z", &arguments)?.z()
    });
    done.await.unwrap_or_else(|| {
        log::warn!("call: it is heard where the system likes");
        speaker
    })
}

/// Leaves the sound of the device as it was before the call.
pub(super) async fn end_audio() {
    let done = with_activity(|env, activity| {
        let audio = class(env, activity, "com.chatwave.app.CallAudio")?;
        env.call_static_method(audio, "end", "(Landroid/content/Context;)V", &[JValue::Object(activity)]).map(drop)
    });
    if done.await.is_none() {
        log::warn!("call: the sound stays as in a call");
    }
}

/// The app's class loader knows it; the one of a thread of Rust's does not.
fn class<'a>(env: &mut JNIEnv<'a>, activity: &JObject<'_>, name: &str) -> JniResult<JClass<'a>> {
    let loader = env.call_method(activity, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
    let name = env.new_string(name)?;
    let class =
        env.call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?;
    Ok(JClass::from(class.l()?))
}

/// Runs `work` on the main thread; `None` when it could not be done.
async fn with_activity<T: Send + 'static>(
    work: impl FnOnce(&mut JNIEnv<'_>, &JObject<'_>) -> JniResult<T> + Send + 'static,
) -> Option<T> {
    let done = run_on_main_thread(move || {
        nsh::with_env(|env| match nsh::presenting_activity(env)? {
            Some(activity) => work(env, &activity).map(Some),
            None => Ok(None),
        })
    });
    done.await.ok()?.ok()?
}
