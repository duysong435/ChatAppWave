//! `ChatHead` in `android/java`, through JNI.

use nsh::jni::{
    JNIEnv,
    errors::Result as JniResult,
    objects::{JClass, JObject, JString, JValue},
};
use nsh_core::prelude::*;

use super::Setting;

/// Whether this process ever had a bubble.
pub(super) fn any() -> bool {
    with_heads(|env, heads| env.call_static_method(heads, "any", "()Z", &[])?.z()).unwrap_or(false)
}

/// The conversation of the bubble this copy of the app is in: only its view knows.
pub(super) async fn asked() -> Option<String> {
    on_activity(|env, heads, activity| {
        let id = env
            .call_static_method(heads, "of", "(Landroid/app/Activity;)Ljava/lang/String;", &[JValue::Object(activity)])?
            .l()?;
        if id.is_null() {
            return Ok(None);
        }
        Ok(Some(String::from(env.get_string(&JString::from(id))?)))
    })
    .await
    .flatten()
}

pub(super) fn seen(seen: bool) {
    with_heads(|env, heads| {
        env.call_static_method(heads, "appSeen", "(Z)V", &[JValue::Bool(u8::from(seen))]).map(drop)
    });
}

pub(super) async fn open_app(conversation: String) {
    on_activity(move |env, heads, activity| {
        let conversation = env.new_string(conversation)?;
        let arguments = [JValue::Object(activity), JValue::Object(&conversation)];
        env.call_static_method(heads, "openApp", "(Landroid/app/Activity;Ljava/lang/String;)V", &arguments).map(drop)
    })
    .await;
}

/// On a thread of its own: it may fetch the picture, and waits for the system.
pub(super) async fn open(conversation: String, title: String, last: String) -> bool {
    let (sender, opened) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let done = with_heads(|env, heads| {
            let context = context();
            let [conversation, title, last] = [conversation, title, last].map(|text| env.new_string(text));
            let (conversation, title, last) = (conversation?, title?, last?);
            let arguments =
                [JValue::Object(&context), JValue::Object(&conversation), JValue::Object(&title), JValue::Object(&last)];
            let signature = "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Z";
            env.call_static_method(heads, "open", signature, &arguments)?.z()
        });
        drop(sender.try_send(done.unwrap_or(false)));
    });
    opened.recv().await.unwrap_or(false)
}

pub(super) async fn end() {
    on_activity(|env, heads, activity| {
        env.call_static_method(heads, "end", "(Landroid/app/Activity;)V", &[JValue::Object(activity)]).map(drop)
    })
    .await;
}

pub(super) fn setting() -> Option<Setting> {
    let setting = with_heads(|env, heads| {
        env.call_static_method(heads, "setting", "(Landroid/content/Context;)I", &[JValue::Object(&context())])?.i()
    });
    match setting? {
        0 => Some(Setting::Off),
        1 => Some(Setting::All),
        2 => Some(Setting::Chosen),
        3 => Some(Setting::Unknown),
        _ => None,
    }
}

pub(super) async fn open_settings() {
    on_activity(|env, heads, activity| {
        env.call_static_method(heads, "settings", "(Landroid/app/Activity;)V", &[JValue::Object(activity)]).map(drop)
    })
    .await;
}

pub(super) fn faces(faces: &[(String, String)]) {
    with_heads(|env, heads| {
        let length = i32::try_from(faces.len()).unwrap_or(0);
        let ids = env.new_object_array(length, "java/lang/String", JObject::null())?;
        let addresses = env.new_object_array(length, "java/lang/String", JObject::null())?;
        for (at, (id, address)) in (0..length).zip(faces) {
            for (array, text) in [(&ids, id), (&addresses, address)] {
                let text = env.new_string(text)?;
                env.set_object_array_element(array, at, &text)?;
                env.delete_local_ref(text)?;
            }
        }
        let context = context();
        let arguments = [JValue::Object(&context), JValue::Object(&ids), JValue::Object(&addresses)];
        let signature = "(Landroid/content/Context;[Ljava/lang/String;[Ljava/lang/String;)V";
        env.call_static_method(heads, "faces", signature, &arguments).map(drop)
    });
}

pub(super) fn forget() {
    with_heads(|env, heads| {
        env.call_static_method(heads, "forget", "(Landroid/content/Context;)V", &[JValue::Object(&context())]).map(drop)
    });
}

pub(super) fn hide(conversation: &str) {
    with_heads(|env, heads| {
        let conversation = env.new_string(conversation)?;
        let context = context();
        let arguments = [JValue::Object(&context), JValue::Object(&conversation)];
        env.call_static_method(heads, "hide", "(Landroid/content/Context;Ljava/lang/String;)V", &arguments).map(drop)
    });
}

// --- JNI --------------------------------------------------------------------

fn context() -> JObject<'static> {
    // SAFETY: NSH sets the application context, a global reference it never
    // deletes, before an app's code runs.
    unsafe { JObject::from_raw(ndk_context::android_context().context().cast()) }
}

/// The class: a thread of Rust's finds only the system's by name.
fn class<'a>(env: &mut JNIEnv<'a>) -> JniResult<JClass<'a>> {
    let loader = env.call_method(context(), "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
    let name = env.new_string("com.chatwave.app.ChatHead")?;
    let class =
        env.call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?;
    Ok(class.l()?.into())
}

fn with_heads<T>(work: impl FnOnce(&mut JNIEnv<'_>, &JClass<'_>) -> JniResult<T>) -> Option<T> {
    let done = nsh::with_env(|env| {
        let heads = class(env)?;
        work(env, &heads)
    });
    done.inspect_err(|error| log::warn!("bubbles: {error}")).ok()
}

/// Runs `work` on the UI thread with the activity this copy of the app is in.
async fn on_activity<T: Send + 'static>(
    work: impl FnOnce(&mut JNIEnv<'_>, &JClass<'_>, &JObject<'_>) -> JniResult<T> + Send + 'static,
) -> Option<T> {
    let done = run_on_main_thread(move || {
        with_heads(|env, heads| match nsh::presenting_activity(env)? {
            Some(activity) => work(env, heads, activity.as_obj()).map(Some),
            None => Ok(None),
        })
    });
    done.await.ok().flatten().flatten()
}
