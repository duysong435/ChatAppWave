//! The pages open over the conversation list, bottom to top.

use nsh_core::prelude::*;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Route {
    Friends,
    Account,
    Security,
    /// Choosing friends: for a new group, or to add to this one.
    PickFriends(Option<String>),
    Room(String),
    Details(String),
}

impl Route {
    pub(crate) fn key(&self) -> String {
        format!("{self:?}")
    }

    fn conversation(&self) -> Option<&String> {
        match self {
            Self::Friends | Self::Account | Self::Security => None,
            Self::PickFriends(id) => id.as_ref(),
            Self::Room(id) | Self::Details(id) => Some(id),
        }
    }
}

#[derive(Clone, Default)]
struct Routes(Vec<Route>);

fn state() -> Signal<Routes> {
    global::<Routes>()
}

pub(crate) fn routes() -> Vec<Route> {
    state().with(|routes| routes.0.clone())
}

/// Opens a page; a second tap opens nothing more.
pub(crate) fn push(route: Route) {
    state().update(|routes| {
        if !routes.0.iter().any(|open| open.key() == route.key()) {
            routes.0.push(route);
        }
    });
}

/// Shows `route` directly over the conversation list.
pub(crate) fn replace_all(route: Route) {
    state().update(|routes| routes.0 = vec![route]);
}

pub(crate) fn pop() {
    state().update(|routes| {
        routes.0.pop();
    });
}

/// Leaves `depth` pages: the user went back natively.
pub(crate) fn truncate(depth: usize) {
    state().update(|routes| routes.0.truncate(depth));
}

/// Closes the pages of conversations the user is no longer in.
pub(crate) fn keep_conversations(ids: &[String]) {
    let gone = |route: &Route| route.conversation().is_some_and(|id| !ids.contains(id));
    if state().with_untracked(|routes| routes.0.iter().any(gone)) {
        state().update(|routes| routes.0.retain(|route| !gone(route)));
    }
}
