//! `ContactsContract` through JNI.

use nsh::{
    jni::{
        JNIEnv,
        errors::Result as JniResult,
        objects::{JObject, JString, JValue},
    },
    permissions::{self, Permission},
};

use super::{Contact, Refused};

pub(super) const AVAILABLE: bool = true;

const PERMISSION: &str = "android.permission.READ_CONTACTS";
/// `ContactsContract.CommonDataKinds.Phone.CONTENT_URI`.
const PHONES: &str = "content://com.android.contacts/data/phones";
/// `Phone.DISPLAY_NAME` and `Phone.NUMBER`.
const COLUMNS: [&str; 2] = ["display_name", "data1"];

pub(super) fn allowed() -> bool {
    permissions::state(PERMISSION) == Ok(Permission::Granted)
}

pub(super) async fn read() -> Result<Vec<Contact>, Refused> {
    let answer = permissions::request(&[PERMISSION]).await.map_err(|error| {
        log::warn!("contacts: {error}");
        Refused::Failed
    })?;
    match answer.first() {
        Some(Permission::Granted) => {}
        Some(Permission::Default) => return Err(Refused::ByUser),
        Some(Permission::Denied) => return Err(Refused::ForGood),
        _ => return Err(Refused::Failed),
    }
    // A long address book must not hold up the app.
    let (sender, result) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let _ = sender.try_send(nsh::with_env(query));
    });
    match result.recv().await {
        Ok(Ok(contacts)) => Ok(contacts),
        Ok(Err(error)) => {
            log::warn!("contacts: {error}");
            Err(Refused::Failed)
        }
        Err(_) => Err(Refused::Failed),
    }
}

fn query(env: &mut JNIEnv<'_>) -> JniResult<Vec<Contact>> {
    // SAFETY: NSH sets the application context, a global reference it never
    // deletes, before an app's code runs.
    let context = unsafe { JObject::from_raw(ndk_context::android_context().context().cast()) };
    let resolver = env
        .call_method(&context, "getContentResolver", "()Landroid/content/ContentResolver;", &[])?
        .l()?;
    let address = env.new_string(PHONES)?;
    let uri = env
        .call_static_method(
            "android/net/Uri",
            "parse",
            "(Ljava/lang/String;)Landroid/net/Uri;",
            &[JValue::Object(&address)],
        )?
        .l()?;
    let columns = env.new_object_array(2, "java/lang/String", JObject::null())?;
    for (at, name) in (0..).zip(COLUMNS) {
        let name = env.new_string(name)?;
        env.set_object_array_element(&columns, at, name)?;
    }
    let null = JObject::null();
    let cursor = env
        .call_method(
            &resolver,
            "query",
            "(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;",
            &[
                JValue::Object(&uri),
                JValue::Object(&columns),
                JValue::Object(&null),
                JValue::Object(&null),
                JValue::Object(&null),
            ],
        )?
        .l()?;
    if cursor.is_null() {
        return Ok(Vec::new());
    }
    let contacts = rows(env, &cursor);
    if contacts.is_err() {
        env.exception_clear()?;
    }
    env.call_method(&cursor, "close", "()V", &[])?;
    contacts
}

fn rows(env: &mut JNIEnv<'_>, cursor: &JObject<'_>) -> JniResult<Vec<Contact>> {
    let mut contacts = Vec::new();
    while env.call_method(cursor, "moveToNext", "()Z", &[])?.z()? {
        // Each row's strings go with its frame: Java holds only so many.
        let contact = env.with_local_frame(8, |env| -> JniResult<_> {
            Ok((column(env, cursor, 0)?, column(env, cursor, 1)?))
        })?;
        if let (name, Some(phone)) = contact {
            contacts.push(Contact { name: name.unwrap_or_default(), phone });
        }
    }
    Ok(contacts)
}

fn column(env: &mut JNIEnv<'_>, cursor: &JObject<'_>, at: i32) -> JniResult<Option<String>> {
    let value =
        env.call_method(cursor, "getString", "(I)Ljava/lang/String;", &[JValue::Int(at)])?.l()?;
    if value.is_null() {
        return Ok(None);
    }
    Ok(Some(env.get_string(&JString::from(value))?.into()))
}
