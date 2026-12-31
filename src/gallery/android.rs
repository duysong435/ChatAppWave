//! `Gallery` in `android/java`, over Android's `MediaStore`, and the permissions
//! it needs.

use std::path::Path;

use nsh::{
    jni::{
        JNIEnv,
        errors::Result as JniResult,
        objects::{JClass, JObject, JObjectArray, JString, JValue},
    },
    permissions::{self, Permission},
};

use super::{Access, Copied, Item, MOST};
use crate::media::{MAX_BYTES, MAX_VIDEO_BYTES};

pub(super) const AVAILABLE: bool = true;

const IMAGES: &str = "android.permission.READ_MEDIA_IMAGES";
const VIDEOS: &str = "android.permission.READ_MEDIA_VIDEO";
/// Those the user picked, since Android 14.
const PICKED: &str = "android.permission.READ_MEDIA_VISUAL_USER_SELECTED";
/// Until Android 12.
const STORAGE: &str = "android.permission.READ_EXTERNAL_STORAGE";

/// About a third of a phone's width.
const SMALL_SIDE: i32 = 360;
/// The longer side of pictures sent, and how good they are, in percent.
const SENT_SIDE: i32 = 1600;
const SENT_QUALITY: i32 = 80;

pub(crate) fn needed() -> &'static [&'static str] {
    match sdk() {
        34.. => &[IMAGES, VIDEOS, PICKED],
        33 => &[IMAGES, VIDEOS],
        _ => &[STORAGE],
    }
}

fn sdk() -> i32 {
    nsh::with_env(|env| env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?.i()).unwrap_or(0)
}

/// What the answers for `needed()` let the app see.
fn seen(answers: &[Permission]) -> Access {
    let granted = |at: usize| answers.get(at) == Some(&Permission::Granted);
    if granted(0) {
        Access::All
    } else if granted(2) {
        Access::Picked
    } else if answers.first() == Some(&Permission::Default) {
        Access::Refused
    } else {
        Access::ForGood
    }
}

pub(super) async fn ask() -> Access {
    match permissions::request(needed()).await {
        Ok(answers) => seen(&answers),
        Err(error) => {
            log::warn!("pictures: {error}");
            Access::Refused
        }
    }
}

pub(super) fn allowed(before: Access) -> Access {
    match permissions::states(needed()).map(|answers| seen(&answers)) {
        // Before the first question Android says the same as after the last.
        Ok(Access::Refused | Access::ForGood) if !before.sees() => before,
        Ok(now) => now,
        Err(_) => before,
    }
}

pub(super) fn list() -> Option<Vec<Item>> {
    with_class("the pictures on the device", |env, class, context| {
        let lines = env
            .call_static_method(
                class,
                "list",
                "(Landroid/content/Context;I)[Ljava/lang/String;",
                &[JValue::Object(context), JValue::Int(MOST)],
            )?
            .l()?;
        if lines.is_null() {
            return Ok(None);
        }
        let lines = JObjectArray::from(lines);
        let count = env.get_array_length(&lines)?;
        let mut items = Vec::new();
        for at in 0..count {
            // Java holds only so many strings for one call.
            let line = env.with_local_frame(4, |env| -> JniResult<String> {
                let line = JString::from(env.get_object_array_element(&lines, at)?);
                Ok(env.get_string(&line)?.into())
            })?;
            items.extend(item(&line));
        }
        Ok(Some(items))
    })
}

fn item(line: &str) -> Option<Item> {
    let mut parts = line.splitn(6, '\t');
    let mut next = || parts.next();
    let id = next()?.parse().ok()?;
    let video = next()? == "1";
    let milliseconds: f64 = next()?.parse().ok()?;
    let size = next()?.parse().unwrap_or(0);
    let (mime, name) = (next()?.to_owned(), next()?.to_owned());
    Some(Item { id, seconds: video.then_some(milliseconds / 1000.0), size, mime, name })
}

pub(super) fn small(item: &Item, to: &Path) -> bool {
    let made = with_class("a small picture", |env, class, context| {
        let to = env.new_string(to.to_string_lossy())?;
        env.call_static_method(
            class,
            "thumbnail",
            "(Landroid/content/Context;JZILjava/lang/String;)Z",
            &[
                JValue::Object(context),
                JValue::Long(item.id),
                JValue::Bool(u8::from(item.is_video())),
                JValue::Int(SMALL_SIDE),
                JValue::Object(&to),
            ],
        )?
        .z()
        .map(Some)
    });
    made == Some(true)
}

pub(super) fn copy(item: &Item, to: &Path) -> Option<Copied> {
    with_class("a picture to send", |env, class, context| {
        let to = env.new_string(to.to_string_lossy())?;
        let (context, id, to) = (JValue::Object(context), JValue::Long(item.id), JValue::Object(&to));
        let most = |bytes: u64| JValue::Long(i64::try_from(bytes).unwrap_or(i64::MAX));
        if item.is_video() {
            let copied = env
                .call_static_method(
                    class,
                    "video",
                    "(Landroid/content/Context;JJLjava/lang/String;)Z",
                    &[context, id, most(MAX_VIDEO_BYTES), to],
                )?
                .z()?;
            return Ok(copied.then(|| Copied { mime: item.mime.clone(), sides: None }));
        }
        let about = env
            .call_static_method(
                class,
                "picture",
                "(Landroid/content/Context;JIIJLjava/lang/String;)Ljava/lang/String;",
                &[context, id, JValue::Int(SENT_SIDE), JValue::Int(SENT_QUALITY), most(MAX_BYTES), to],
            )?
            .l()?;
        if about.is_null() {
            return Ok(None);
        }
        let about: String = env.get_string(&JString::from(about))?.into();
        let mut parts = about.split('\t');
        let mime = parts.next().unwrap_or_default().to_owned();
        let mut side = || parts.next().and_then(|side| side.parse().ok());
        Ok(Some(Copied { mime, sides: side().zip(side()) }))
    })
}

/// Calls `Gallery`. Not for the main thread.
fn with_class<T>(
    what: &str,
    work: impl FnOnce(&mut JNIEnv<'_>, &JClass<'_>, &JObject<'_>) -> JniResult<Option<T>>,
) -> Option<T> {
    let answer = nsh::with_env(|env| {
        // SAFETY: NSH sets the application context, a global reference it never
        // deletes, before an app's code runs.
        let context = unsafe { JObject::from_raw(ndk_context::android_context().context().cast()) };
        let loader = env.call_method(&context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
        let name = env.new_string("com.chatwave.app.Gallery")?;
        let class = env
            .call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?
            .l()?;
        work(env, &JClass::from(class), &context)
    });
    answer.unwrap_or_else(|error| {
        log::warn!("{what}: {error}");
        None
    })
}
