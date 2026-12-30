//! `Place` in `android/java`, through JNI.

use nsh::{
    jni::{
        JNIEnv,
        errors::Result as JniResult,
        objects::{JClass, JDoubleArray, JObject, JValue},
    },
    permissions::{self, Permission},
};

use super::{Place, Refused};

pub(super) const AVAILABLE: bool = true;

const ROUGH: &str = "android.permission.ACCESS_COARSE_LOCATION";
/// Asked for only when the user sends where they are. They may allow the rough
/// place alone, which is taken then.
const EXACT: &str = "android.permission.ACCESS_FINE_LOCATION";

pub(super) async fn find(exact: bool) -> Result<Place, Refused> {
    let answer = permissions::request(if exact { &[ROUGH, EXACT] } else { &[ROUGH] }).await.map_err(|error| {
        log::warn!("location: {error}");
        Refused::Failed
    })?;
    match answer.first() {
        _ if answer.contains(&Permission::Granted) => {}
        Some(Permission::Default) => return Err(Refused::ByUser),
        Some(Permission::Denied) => return Err(Refused::ForGood),
        _ => return Err(Refused::Failed),
    }
    // A device that has not looked for a while takes seconds.
    let (sender, result) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let _ = sender.try_send(nsh::with_env(ask));
    });
    match result.recv().await {
        Ok(Ok(found)) => found,
        Ok(Err(error)) => {
            log::warn!("location: {error}");
            Err(Refused::Failed)
        }
        Err(_) => Err(Refused::Failed),
    }
}

/// `Place.now` answers with two numbers, none when the device's location is
/// off, or null.
fn ask(env: &mut JNIEnv<'_>) -> JniResult<Result<Place, Refused>> {
    // SAFETY: NSH sets the application context, a global reference it never
    // deletes, before an app's code runs.
    let context = unsafe { JObject::from_raw(ndk_context::android_context().context().cast()) };
    let loader = env.call_method(&context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
    let name = env.new_string("com.chatwave.app.Place")?;
    let class = env
        .call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?
        .l()?;
    let found = env
        .call_static_method(
            JClass::from(class),
            "now",
            "(Landroid/content/Context;)[D",
            &[JValue::Object(&context)],
        )?
        .l()?;
    if found.is_null() {
        return Ok(Err(Refused::Failed));
    }
    let found = JDoubleArray::from(found);
    if env.get_array_length(&found)? < 2 {
        return Ok(Err(Refused::Off));
    }
    let mut degrees = [0.0; 2];
    env.get_double_array_region(&found, 0, &mut degrees)?;
    Ok(Ok(Place { lat: degrees[0], lon: degrees[1] }))
}
