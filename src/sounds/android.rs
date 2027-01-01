//! `Sounds` in `android/java`, through JNI.

use std::{path::Path, pin::Pin};

use nsh::{
    activity::{self, ActivityError, ActivityResult},
    jni::{
        JNIEnv,
        errors::Result as JniResult,
        objects::{JClass, JObject, JObjectArray, JString, JValue},
    },
};

use super::Choice;

pub(super) const AVAILABLE: bool = true;

type Answer = Pin<Box<dyn Future<Output = Result<ActivityResult, ActivityError>> + Send>>;

/// Whether Android lets the app use that sound.
pub(super) fn choose(kind: &str, conversation: Option<&str>, choice: Option<&Choice>) -> bool {
    with_sounds(|env, sounds, context| {
        let kind = env.new_string(kind)?;
        let conversation = text(env, conversation)?;
        let name = text(env, choice.map(|choice| choice.name.as_str()))?;
        let label = text(env, choice.map(|choice| choice.label.as_str()))?;
        let address = text(env, choice.and_then(|choice| choice.address.as_deref()))?;
        let arguments = [context, &kind, &conversation, &name, &label, &address].map(JValue::Object);
        let signature = "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Z";
        env.call_static_method(sounds, "choose", signature, &arguments)?.z()
    })
    .unwrap_or(false)
}

/// Without them: all.
pub(super) fn forget(conversations: Option<&[String]>) {
    with_sounds(|env, sounds, context| {
        let ids = match conversations {
            Some(conversations) => {
                let ids = env.new_object_array(
                    i32::try_from(conversations.len()).unwrap_or(0),
                    "java/lang/String",
                    JObject::null(),
                )?;
                for (at, id) in (0..).zip(conversations) {
                    let id = env.new_string(id)?;
                    env.set_object_array_element(&ids, at, &id)?;
                    env.delete_local_ref(id)?;
                }
                JObject::from(ids)
            }
            None => JObject::null(),
        };
        let arguments = [JValue::Object(context), JValue::Object(&ids)];
        env.call_static_method(sounds, "forget", "(Landroid/content/Context;[Ljava/lang/String;)V", &arguments).map(drop)
    });
}

/// How long a file plays, in milliseconds; 0 if it does not.
pub(super) fn length(path: &Path) -> u64 {
    let length = with_sounds(|env, sounds, _| {
        let path = env.new_string(path.to_string_lossy())?;
        env.call_static_method(sounds, "length", "(Ljava/lang/String;)J", &[JValue::Object(&path)])?.j()
    });
    length.and_then(|length| u64::try_from(length).ok()).unwrap_or(0)
}

/// Where the system finds a file of the app's.
pub(super) fn address(path: &Path) -> Option<String> {
    let served = nsh::with_env(|env| match activity::content_uri(env, path) {
        Ok(Some(served)) => string(env, "toString", served.uri.as_obj()),
        Ok(None) => Ok(None),
        Err(error) => {
            log::warn!("sounds: {error}");
            Ok(None)
        }
    });
    served.inspect_err(|error| log::warn!("sounds: {error}")).ok().flatten()
}

/// The system's page of ringtones: the address and the name of the one the
/// user picked there. An error: the phone has none.
pub(super) async fn pick(kind: &str, now: Option<String>) -> Result<Option<(String, String)>, ()> {
    let asked = with_sounds(|env, sounds, context| {
        let kind = env.new_string(kind)?;
        let now = text(env, now.as_deref())?;
        let arguments = [JValue::Object(context), JValue::Object(&kind), JValue::Object(&now)];
        let signature = "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;";
        let page = env.call_static_method(sounds, "picker", signature, &arguments)?.l()?;
        let answer: Answer = Box::pin(activity::start_for_result(env, &page));
        Ok(answer)
    });
    let answer = asked.ok_or(())?.await.map_err(|error| log::warn!("sounds: {error}"))?;
    let Some(data) = answer.data.filter(|_| answer.code == activity::RESULT_OK) else {
        return Ok(None);
    };
    let picked = with_sounds(|env, sounds, context| {
        let signature = "(Landroid/content/Context;Landroid/content/Intent;)[Ljava/lang/String;";
        let arguments = [JValue::Object(context), JValue::Object(data.as_obj())];
        let picked = env.call_static_method(sounds, "picked", signature, &arguments)?.l()?;
        if picked.is_null() {
            return Ok(None);
        }
        let picked = JObjectArray::from(picked);
        let mut part = |at| -> JniResult<String> {
            let part = JString::from(env.get_object_array_element(&picked, at)?);
            Ok(String::from(env.get_string(&part)?))
        };
        Ok(Some((part(0)?, part(1)?)))
    });
    Ok(picked.flatten())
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

/// A string of Java's, or its `null`.
fn text<'a>(env: &mut JNIEnv<'a>, text: Option<&str>) -> JniResult<JObject<'a>> {
    text.map_or(Ok(JObject::null()), |text| env.new_string(text).map(JObject::from))
}

/// What a method without arguments answers, if not `null`.
fn string(env: &mut JNIEnv<'_>, method: &str, of: &JObject<'_>) -> JniResult<Option<String>> {
    let said = env.call_method(of, method, "()Ljava/lang/String;", &[])?.l()?;
    if said.is_null() {
        return Ok(None);
    }
    Ok(Some(env.get_string(&JString::from(said))?.into()))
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
