//! The system's own page that asks for a fingerprint, a face or the phone's
//! PIN (`KeyguardManager`), through JNI.

use std::pin::Pin;

use nsh::{
    activity::{self, ActivityError, ActivityResult},
    jni::{
        JNIEnv,
        errors::Result as JniResult,
        objects::{JObject, JValue},
    },
};
use nsh_core::prelude::*;

type Answer = Pin<Box<dyn Future<Output = Result<ActivityResult, ActivityError>> + Send>>;

/// Whether the phone has a lock of its own.
pub(super) fn available() -> bool {
    let secure = nsh::with_env(|env| {
        let keyguard = keyguard(env)?;
        env.call_method(&keyguard, "isDeviceSecure", "()Z", &[])?.z()
    });
    secure.unwrap_or_else(|error| {
        log::warn!("lock: {error}");
        false
    })
}

/// Whether the user showed that the phone is theirs.
pub(super) async fn confirm() -> bool {
    let asked = nsh::with_env(|env| {
        let keyguard = keyguard(env)?;
        let title = env.new_string(tr!("Mở khóa Wave"))?;
        let intent = env
            .call_method(
                &keyguard,
                "createConfirmDeviceCredentialIntent",
                "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/Intent;",
                &[JValue::Object(&title), JValue::Object(&JObject::null())],
            )?
            .l()?;
        // The phone has no lock.
        if intent.is_null() {
            return Ok(None);
        }
        let answer: Answer = Box::pin(activity::start_for_result(env, &intent));
        Ok(Some(answer))
    });
    match asked {
        Ok(Some(answer)) => match answer.await {
            Ok(result) => result.code == activity::RESULT_OK,
            Err(error) => {
                log::warn!("lock: {error}");
                false
            }
        },
        Ok(None) => false,
        Err(error) => {
            log::warn!("lock: {error}");
            false
        }
    }
}

/// Keeps the app's picture out of the list of recent apps (Android 13 and
/// later).
pub(super) async fn hide_from_recents(hidden: bool) {
    let done = run_on_main_thread(move || {
        nsh::with_env(|env| {
            let sdk = env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?.i()?;
            if sdk < 33 {
                return Ok(());
            }
            let Some(activity) = nsh::presenting_activity(env)? else {
                return Ok(());
            };
            env.call_method(&activity, "setRecentsScreenshotEnabled", "(Z)V", &[JValue::Bool(u8::from(!hidden))])
                .map(drop)
        })
    })
    .await;
    if !matches!(done, Ok(Ok(()))) {
        log::warn!("lock: the recent apps still show the app");
    }
}

fn keyguard<'a>(env: &mut JNIEnv<'a>) -> JniResult<JObject<'a>> {
    // SAFETY: NSH sets the application context, a global reference it never
    // deletes, before an app's code runs.
    let context: JObject<'static> = unsafe { JObject::from_raw(ndk_context::android_context().context().cast()) };
    let name = env.new_string("keyguard")?;
    env.call_method(&context, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[JValue::Object(&name)])?
        .l()
}
