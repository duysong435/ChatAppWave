//! What a video is, through `android.media.MediaMetadataRetriever`.

use std::path::Path;

use nsh::jni::{
    JNIEnv,
    errors::Result as JniResult,
    objects::{JClass, JObject, JString, JValue},
};

use super::video::Clip;

/// `METADATA_KEY_*` of the retriever.
const DURATION: i32 = 9;
const WIDTH: i32 = 18;
const HEIGHT: i32 = 19;
const ROTATION: i32 = 24;
/// The longer side of a poster.
const POSTER_SIZE: f64 = 720.0;
const QUALITY: i32 = 80;

/// Takes a while: not for the main thread.
pub(super) fn probe(video: &Path) -> Option<Clip> {
    with_retriever(video, |env, retriever| {
        let mut number = |key: i32| -> JniResult<Option<f64>> {
            let said = env
                .call_method(retriever, "extractMetadata", "(I)Ljava/lang/String;", &[JValue::Int(key)])?
                .l()?;
            if said.is_null() {
                return Ok(None);
            }
            let said = JString::from(said);
            Ok(String::from(env.get_string(&said)?).parse().ok())
        };
        let (Some(width), Some(height)) = (number(WIDTH)?, number(HEIGHT)?) else {
            return Ok(None);
        };
        let seconds = number(DURATION)?.unwrap_or(0.0) / 1000.0;
        let turned = matches!(number(ROTATION)?, Some(90.0 | 270.0));
        let (width, height) = if turned { (height, width) } else { (width, height) };
        Ok(Some(Clip { width, height, seconds }))
    })
}

/// Writes a picture of the video's beginning. Whether there is one. Takes a
/// while: not for the main thread.
pub(super) fn poster(video: &Path, to: &Path) -> bool {
    let to = to.to_string_lossy().into_owned();
    let made = with_retriever(video, |env, retriever| {
        let frame = env.call_method(retriever, "getFrameAtTime", "()Landroid/graphics/Bitmap;", &[])?.l()?;
        if frame.is_null() {
            return Ok(None);
        }
        let width = env.call_method(&frame, "getWidth", "()I", &[])?.i()?;
        let height = env.call_method(&frame, "getHeight", "()I", &[])?.i()?;
        let scale = (POSTER_SIZE / f64::from(width.max(height)).max(1.0)).min(1.0);
        #[allow(clippy::cast_possible_truncation)]
        let fit = |side: i32| JValue::Int((f64::from(side) * scale).round().max(1.0) as i32);
        let small = env
            .call_static_method(
                "android/graphics/Bitmap",
                "createScaledBitmap",
                "(Landroid/graphics/Bitmap;IIZ)Landroid/graphics/Bitmap;",
                &[JValue::Object(&frame), fit(width), fit(height), JValue::Bool(1)],
            )?
            .l()?;
        let jpeg = env
            .get_static_field(
                "android/graphics/Bitmap$CompressFormat",
                "JPEG",
                "Landroid/graphics/Bitmap$CompressFormat;",
            )?
            .l()?;
        let to = env.new_string(&to)?;
        let file = env.new_object("java/io/FileOutputStream", "(Ljava/lang/String;)V", &[JValue::Object(&to)])?;
        let written = env.call_method(
            &small,
            "compress",
            "(Landroid/graphics/Bitmap$CompressFormat;ILjava/io/OutputStream;)Z",
            &[JValue::Object(&jpeg), JValue::Int(QUALITY), JValue::Object(&file)],
        )?;
        env.call_method(&file, "close", "()V", &[])?;
        Ok(Some(written.z()?))
    });
    made == Some(true)
}

/// Through `Shrink` in `android/java`. Takes long: not for the main thread.
pub(super) fn shrink(from: &Path, to: &Path, bytes: u64) -> bool {
    let answer = nsh::with_env(|env| {
        // SAFETY: NSH sets the application context, a global reference it never
        // deletes, before an app's code runs.
        let context = unsafe { JObject::from_raw(ndk_context::android_context().context().cast()) };
        let loader = env.call_method(&context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
        let name = env.new_string("com.chatwave.app.Shrink")?;
        let class = env
            .call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?
            .l()?;
        let from = env.new_string(from.to_string_lossy())?;
        let to = env.new_string(to.to_string_lossy())?;
        env.call_static_method(
            JClass::from(class),
            "run",
            "(Ljava/lang/String;Ljava/lang/String;J)Z",
            &[JValue::Object(&from), JValue::Object(&to), JValue::Long(i64::try_from(bytes).unwrap_or(i64::MAX))],
        )?
        .z()
    });
    answer.unwrap_or_else(|error| {
        log::warn!("a video was not made smaller: {error}");
        false
    })
}

fn with_retriever<T>(
    video: &Path,
    work: impl FnOnce(&mut JNIEnv<'_>, &JObject<'_>) -> JniResult<Option<T>>,
) -> Option<T> {
    let answer = nsh::with_env(|env| {
        let retriever = env.new_object("android/media/MediaMetadataRetriever", "()V", &[])?;
        let path = env.new_string(video.to_string_lossy())?;
        let opened =
            env.call_method(&retriever, "setDataSource", "(Ljava/lang/String;)V", &[JValue::Object(&path)]);
        let answer = match opened {
            Ok(_) => work(env, &retriever),
            Err(error) => Err(error),
        };
        // A call with an exception pending would fail too.
        env.exception_clear()?;
        env.call_method(&retriever, "release", "()V", &[])?;
        answer
    });
    answer.unwrap_or_else(|error| {
        log::warn!("a video cannot be read: {error}");
        None
    })
}
