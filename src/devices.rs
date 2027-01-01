//! This device among those the account is signed in on: its name there, and
//! noticing that another one signed it out.

use std::time::Duration;

use nsh_core::{platform::Lifecycle, prelude::*};

use crate::{session, supabase::sessions};

/// How often the app asks whether it is still signed in. The access token
/// alone would let it go on for up to an hour.
const CHECK: Duration = Duration::from_secs(60);

pub(crate) fn run() {
    effect(|| {
        session::generation();
        spawn(async {
            while let Err(error) = announce().await {
                log::warn!("the device was not named: {error:?}");
                if !error.is_temporary() {
                    return;
                }
                timer(Duration::from_secs(30)).await;
            }
        });
    });
    effect(|| {
        if lifecycle() != Lifecycle::Active {
            return;
        }
        // Leaving the app reruns the effect, which ends this.
        spawn(async {
            loop {
                if let Ok(token) = session::token().await
                    && sessions::ended(&token).await.is_ok_and(|ended| ended)
                {
                    session::ended_elsewhere(&token);
                }
                timer(CHECK).await;
            }
        });
    });
}

async fn announce() -> Result<(), crate::supabase::ApiError> {
    sessions::name(&session::token().await?, &name()).await
}

/// What the user knows this device by.
#[cfg(target_os = "android")]
fn name() -> String {
    use nsh::jni::objects::JString;

    let model = nsh::with_env(|env| {
        let mut field = |name| {
            let value = env.get_static_field("android/os/Build", name, "Ljava/lang/String;")?.l()?;
            Ok::<_, nsh::jni::errors::Error>(String::from(env.get_string(&JString::from(value))?))
        };
        Ok((field("MANUFACTURER")?, field("MODEL")?))
    });
    match model {
        // Many models start with their maker's name.
        Ok((maker, model)) if model.to_lowercase().starts_with(&maker.to_lowercase()) => model,
        Ok((maker, model)) => format!("{maker} {model}"),
        Err(error) => {
            log::warn!("the device's model is unknown: {error}");
            "Android".to_owned()
        }
    }
}

#[cfg(not(target_os = "android"))]
fn name() -> String {
    use nsh_core::platform::Os;

    match os() {
        Os::Ios => tr!("iPhone hoặc iPad"),
        Os::Android => "Android",
        Os::MacOs => tr!("Máy Mac"),
        Os::Windows => tr!("Máy Windows"),
        Os::Linux => tr!("Máy Linux"),
        Os::Web => tr!("Trình duyệt"),
    }
    .to_owned()
}
