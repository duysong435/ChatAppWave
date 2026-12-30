//! Google's page over the app, in a tab of the user's browser (Custom Tabs):
//! it closes by itself as the app comes back, and the browser's Google account
//! is there. Google does not let web views of apps show the page.

use nsh::jni::{
    errors::Result as JniResult,
    objects::{JObject, JValue},
};
use nsh_core::prelude::*;

/// Asks for such a tab; a browser that has none opens the page as ever. With
/// no session there is nothing to connect to first.
const SESSION: &str = "android.support.customtabs.extra.SESSION";

/// Whether something opened `page`.
pub(super) async fn open(page: &str) -> bool {
    let page = page.to_owned();
    let done = run_on_main_thread(move || {
        nsh::with_env(|env| {
            let Some(activity) = nsh::presenting_activity(env)? else {
                return Ok(false);
            };
            let address = env.new_string(&page)?;
            let address = env
                .call_static_method(
                    "android/net/Uri",
                    "parse",
                    "(Ljava/lang/String;)Landroid/net/Uri;",
                    &[JValue::Object(&address)],
                )?
                .l()?;
            let view = env.new_string("android.intent.action.VIEW")?;
            let intent = env.new_object(
                "android/content/Intent",
                "(Ljava/lang/String;Landroid/net/Uri;)V",
                &[JValue::Object(&view), JValue::Object(&address)],
            )?;
            let extras = env.new_object("android/os/Bundle", "()V", &[])?;
            let session = env.new_string(SESSION)?;
            env.call_method(
                &extras,
                "putBinder",
                "(Ljava/lang/String;Landroid/os/IBinder;)V",
                &[JValue::Object(&session), JValue::Object(&JObject::null())],
            )?;
            env.call_method(
                &intent,
                "putExtras",
                "(Landroid/os/Bundle;)Landroid/content/Intent;",
                &[JValue::Object(&extras)],
            )?;
            let started: JniResult<()> = env
                .call_method(&activity, "startActivity", "(Landroid/content/Intent;)V", &[JValue::Object(&intent)])
                .map(drop);
            if started.is_err() {
                // No browser at all.
                env.exception_clear()?;
            }
            Ok(started.is_ok())
        })
    });
    matches!(done.await, Ok(Ok(true)))
}
