//! Where this device is, for finding people nearby and for telling somebody.

#[cfg(all(target_os = "android", not(test)))]
#[path = "nearby/android.rs"]
mod platform;
#[cfg(test)]
#[path = "nearby/fake.rs"]
mod platform;
#[cfg(not(any(target_os = "android", test)))]
#[path = "nearby/none.rs"]
mod platform;

#[cfg(test)]
pub(crate) use platform::KEY as NO_PLACE;

use crate::permit::{self, Need};

/// Degrees north and east.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    pub(crate) lat: f64,
    pub(crate) lon: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) enum Refused {
    /// The user said no; asking again may show the system's question.
    ByUser,
    /// Only the system's settings allow it now.
    ForGood,
    /// The device's location is turned off for all apps.
    Off,
    /// The device does not know where it is.
    Failed,
}

/// Whether this device can tell where it is.
pub(crate) const AVAILABLE: bool = platform::AVAILABLE;

/// Where the device is, after asking the user if need be, and only to about a
/// kilometer: what does not leave the device cannot be told to anybody.
pub(crate) async fn find() -> Result<Place, Refused> {
    let Place { lat, lon } = ask(false).await?;
    let rough = |degrees: f64| (degrees * 100.0).round() / 100.0;
    Ok(Place { lat: rough(lat), lon: rough(lon) })
}

/// As exactly as the user lets the app know: to send it to somebody.
pub(crate) async fn exact() -> Result<Place, Refused> {
    ask(true).await
}

async fn ask(exact: bool) -> Result<Place, Refused> {
    permit::asking(Need::Place);
    let place = platform::find(exact).await;
    if matches!(place, Err(Refused::ByUser | Refused::ForGood)) {
        permit::refused(Need::Place);
    }
    place
}
