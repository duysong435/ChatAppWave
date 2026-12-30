//! Firebase Cloud Messaging through JNI. Its SDK shows the notifications and
//! starts by itself with the app (`android/fetch-firebase.mjs`).

use std::sync::{Mutex, Once, OnceLock};

use async_channel::{Receiver, Sender};
use nsh::{
    jni::{
        JNIEnv,
        errors::Result as JniResult,
        objects::{JClass, JObject, JString, JValue},
    },
    notifications::{ForeignNotification, ForeignNotificationHandler, set_foreign_handler},
};
use nsh_core::prelude::*;

use super::Pressed;

pub(super) const AVAILABLE: bool = true;

/// The channels the server names in its notifications, and what the system's
/// settings call them. That of calls is made by `Ringing.java`.
const CHANNELS: [(&str, &str); 2] = [("messages", "Tin nhắn"), ("friends", "Lời mời kết bạn")];
/// `NotificationManager.IMPORTANCE_HIGH`: they show over other apps.
const IMPORTANCE_HIGH: i32 = 4;
const TIMEOUT_SECONDS: i64 = 30;

/// This device's token; `None` when Firebase cannot be reached.
pub(super) async fn token() -> Option<String> {
    on_thread(|env| {
        create_channels(env)?;
        let token = messaging(env, "getToken")?;
        let token = JString::from(token);
        Ok(String::from(env.get_string(&token)?))
    })
    .await
}

/// Ends the token, and takes away the notifications that came with it.
pub(super) async fn drop_token() -> bool {
    on_thread(|env| {
        let manager = manager(env)?;
        env.call_method(&manager, "cancelAll", "()V", &[])?;
        messaging(env, "deleteToken").map(drop)
    })
    .await
    .is_some()
}

/// Takes away the notification of a conversation, a call or a friend request
/// (the id of who asks): its id is the
/// tag, which the server gives the SDK, or `Ringing.java`; the number is 0.
pub(super) fn dismiss(id: &str) {
    let done = nsh::with_env(|env| {
        let manager = manager(env)?;
        let tag = env.new_string(id)?;
        let arguments = [JValue::Object(&tag), JValue::Int(0)];
        env.call_method(&manager, "cancel", "(Ljava/lang/String;I)V", &arguments).map(drop)
    });
    if let Err(error) = done {
        log::warn!("push: {error}");
    }
}

// --- Presses ----------------------------------------------------------------

fn presses() -> &'static (Sender<Pressed>, Receiver<Pressed>) {
    static PRESSES: OnceLock<(Sender<Pressed>, Receiver<Pressed>)> = OnceLock::new();
    PRESSES.get_or_init(async_channel::unbounded)
}

struct Handler;

impl ForeignNotificationHandler for Handler {
    fn pressed(&self, notification: &ForeignNotification) {
        if let Some(id) = notification.extras["conversation_id"].as_str() {
            let answers = notification.extras["answer"].as_str().map(str::to_owned);
            let _ = presses().0.try_send(Pressed::Conversation { id: id.to_owned(), answers });
        } else if notification.extras["asker_id"].is_string() {
            let _ = presses().0.try_send(Pressed::FriendRequest);
        }
    }
}

/// The next notification pressed, also the one that started the app.
pub(super) async fn next_pressed() -> Pressed {
    static HANDLER: Once = Once::new();
    let _ = run_on_main_thread(|| HANDLER.call_once(|| set_foreign_handler(Handler))).await;
    match presses().1.recv().await {
        Ok(pressed) => pressed,
        Err(_) => std::future::pending().await,
    }
}

// --- JNI --------------------------------------------------------------------

/// Runs `work`, which waits for the network, on a thread of its own, one at a
/// time: ending a token and asking for the next must not overlap.
async fn on_thread<T: Send + 'static>(
    work: impl FnOnce(&mut JNIEnv<'_>) -> JniResult<T> + Send + 'static,
) -> Option<T> {
    static ONE: Mutex<()> = Mutex::new(());
    let (sender, result) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let _one = ONE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let done = nsh::with_env(work);
        if let Err(error) = &done {
            log::warn!("push: Firebase: {error}");
        }
        let _ = sender.try_send(done.ok());
    });
    result.recv().await.ok().flatten()
}

fn context() -> JObject<'static> {
    // SAFETY: NSH sets the application context, a global reference it never
    // deletes, before an app's code runs.
    unsafe { JObject::from_raw(ndk_context::android_context().context().cast()) }
}

/// A class of the app's package: a thread of Rust's finds only the system's.
fn class<'a>(env: &mut JNIEnv<'a>, name: &str) -> JniResult<JClass<'a>> {
    let loader =
        env.call_method(context(), "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
    let name = env.new_string(name)?;
    let class = env.call_method(
        &loader,
        "loadClass",
        "(Ljava/lang/String;)Ljava/lang/Class;",
        &[JValue::Object(&name)],
    )?;
    Ok(class.l()?.into())
}

/// Calls a method of `FirebaseMessaging` that answers a `Task`, and waits.
fn messaging<'a>(env: &mut JNIEnv<'a>, method: &str) -> JniResult<JObject<'a>> {
    let service = class(env, "com.google.firebase.messaging.FirebaseMessaging")?;
    let service = env
        .call_static_method(
            &service,
            "getInstance",
            "()Lcom/google/firebase/messaging/FirebaseMessaging;",
            &[],
        )?
        .l()?;
    let task =
        env.call_method(&service, method, "()Lcom/google/android/gms/tasks/Task;", &[])?.l()?;
    let seconds = env
        .get_static_field(
            "java/util/concurrent/TimeUnit",
            "SECONDS",
            "Ljava/util/concurrent/TimeUnit;",
        )?
        .l()?;
    let tasks = class(env, "com.google.android.gms.tasks.Tasks")?;
    env.call_static_method(
        &tasks,
        "await",
        "(Lcom/google/android/gms/tasks/Task;JLjava/util/concurrent/TimeUnit;)Ljava/lang/Object;",
        &[JValue::Object(&task), JValue::Long(TIMEOUT_SECONDS), JValue::Object(&seconds)],
    )?
    .l()
}

fn manager<'a>(env: &mut JNIEnv<'a>) -> JniResult<JObject<'a>> {
    let name = env.new_string("notification")?;
    env.call_method(
        context(),
        "getSystemService",
        "(Ljava/lang/String;)Ljava/lang/Object;",
        &[JValue::Object(&name)],
    )?
    .l()
}

/// Making a channel that exists changes nothing the user set.
fn create_channels(env: &mut JNIEnv<'_>) -> JniResult<()> {
    let manager = manager(env)?;
    for (id, name) in CHANNELS {
        let (id, name) = (env.new_string(id)?, env.new_string(name)?);
        let channel = env.new_object(
            "android/app/NotificationChannel",
            "(Ljava/lang/String;Ljava/lang/CharSequence;I)V",
            &[JValue::Object(&id), JValue::Object(&name), JValue::Int(IMPORTANCE_HIGH)],
        )?;
        env.call_method(
            &manager,
            "createNotificationChannel",
            "(Landroid/app/NotificationChannel;)V",
            &[JValue::Object(&channel)],
        )?;
    }
    Ok(())
}
