//! The microphone, through `android.media.MediaRecorder`: AAC in an MPEG-4
//! file, which iOS and browsers play too.

use std::{path::Path, sync::Mutex};

use nsh::{
    jni::{
        JNIEnv,
        errors::Result as JniResult,
        objects::{GlobalRef, JObject, JValue},
    },
    permissions::{self, Permission},
};

pub(crate) const AVAILABLE: bool = true;

/// `MediaRecorder.AudioSource.MIC`, `OutputFormat.MPEG_4`, `AudioEncoder.AAC`.
const MIC: i32 = 1;
const MPEG_4: i32 = 2;
const AAC: i32 = 3;
const BITS_PER_SECOND: i32 = 48_000;
const SAMPLES_PER_SECOND: i32 = 44_100;

static RECORDER: Mutex<Option<GlobalRef>> = Mutex::new(None);

/// Whether the user lets the app record; asks them the first time.
pub(crate) async fn allowed() -> bool {
    let answer = permissions::request(&["android.permission.RECORD_AUDIO"]).await;
    answer.is_ok_and(|states| states.first() == Some(&Permission::Granted))
}

/// Records into a new file until [`stop`].
pub(crate) fn start(path: &Path) -> bool {
    stop();
    let made = nsh::with_env(|env| {
        let recorder = env.new_object("android/media/MediaRecorder", "()V", &[])?;
        match begin(env, &recorder, &path.to_string_lossy()) {
            Ok(()) => env.new_global_ref(&recorder),
            Err(error) => {
                // A call with an exception pending would fail too.
                let _ = env.exception_clear();
                let _ = env.call_method(&recorder, "release", "()V", &[]);
                Err(error)
            }
        }
    });
    match made {
        Ok(recorder) => {
            *RECORDER.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(recorder);
            true
        }
        Err(error) => {
            log::warn!("recording does not start: {error}");
            false
        }
    }
}

fn begin(env: &mut JNIEnv<'_>, recorder: &JObject<'_>, path: &str) -> JniResult<()> {
    let mut set = |method: &str, value: i32| {
        env.call_method(recorder, method, "(I)V", &[JValue::Int(value)]).map(drop)
    };
    set("setAudioSource", MIC)?;
    set("setOutputFormat", MPEG_4)?;
    set("setAudioEncoder", AAC)?;
    set("setAudioEncodingBitRate", BITS_PER_SECOND)?;
    set("setAudioSamplingRate", SAMPLES_PER_SECOND)?;
    let path = env.new_string(path)?;
    env.call_method(recorder, "setOutputFile", "(Ljava/lang/String;)V", &[JValue::Object(&path)])?;
    env.call_method(recorder, "prepare", "()V", &[])?;
    env.call_method(recorder, "start", "()V", &[]).map(drop)
}

/// Ends the recording and lets the microphone go. Whether the file is whole.
pub(crate) fn stop() -> bool {
    let recorder = RECORDER.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
    let Some(recorder) = recorder else {
        return false;
    };
    let stopped = nsh::with_env(|env| {
        // Fails when nothing was recorded yet.
        let stopped = env.call_method(&recorder, "stop", "()V", &[]).is_ok();
        if !stopped {
            env.exception_clear()?;
        }
        env.call_method(&recorder, "release", "()V", &[])?;
        Ok(stopped)
    });
    stopped.unwrap_or(false)
}
