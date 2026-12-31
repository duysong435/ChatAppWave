//! What Android knows of the user's earlier answers.

use nsh::permissions::{self, Permission};

use super::Need;

fn names(need: Need) -> &'static [&'static str] {
    match need {
        // The first decides. Of the others some may be allowed alone.
        Need::Pictures => &crate::gallery::needed()[..1],
        Need::Camera => &["android.permission.CAMERA"],
        Need::Microphone => &["android.permission.RECORD_AUDIO"],
        Need::CameraAndMicrophone => &["android.permission.CAMERA", "android.permission.RECORD_AUDIO"],
        Need::Contacts => &["android.permission.READ_CONTACTS"],
        Need::Place => &["android.permission.ACCESS_COARSE_LOCATION"],
        // Not asked for through here.
        Need::Notifications => &[],
    }
}

/// Whether the system shows its question when it is asked now.
pub(super) fn shows(need: Need) -> bool {
    match permissions::states(names(need)) {
        Ok(states) => states.contains(&Permission::Default),
        Err(error) => {
            log::warn!("permissions: {error}");
            false
        }
    }
}
