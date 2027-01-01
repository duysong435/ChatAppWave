//! The pages open over the tabs, bottom to top; in a bubble, over its
//! conversation.

use nsh_core::prelude::*;

use crate::{
    chat, chat_head, hidden,
    stickers::Pack,
    supabase::db::{Attachment, Kind},
};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Route {
    /// The user's own name and picture.
    Profile,
    Security,
    TwoStep,
    /// The user's activity status, what strangers may do, and the people they
    /// blocked.
    Blocked,
    /// Choosing whom to block.
    Block,
    /// Messages from people who are not friends.
    Strangers,
    /// Friends among the phone's contacts.
    Contacts,
    /// People nearby who look around as well.
    Nearby,
    /// Light or dark.
    Theme,
    Language,
    /// What messages and calls sound like: all, or those of this conversation.
    Sounds(Option<String>),
    /// The app's lock on this device.
    Lock,
    /// Chats only two people can read, and the code that opens them elsewhere.
    Secret,
    /// What the two of this secret chat compare.
    SafetyCode(String),
    /// Where the account is signed in.
    Devices,
    /// Choosing friends: for a new group, or to add to this one.
    PickFriends(Option<String>),
    /// Where to send this message on to: its conversation and id.
    Forward(String, Vec<String>),
    /// Who gets what another app shared.
    Share,
    /// A new poll in this group.
    NewPoll(String),
    /// Making a sticker of a picture.
    NewSticker,
    /// Every pack of stickers.
    StickerStore,
    /// What is in this pack.
    StickerPack(Pack),
    /// Sharing a pack of stickers.
    NewPack,
    /// A message to this conversation for later, which begins with this text.
    Schedule(String, Option<String>),
    /// Messages of this conversation, or of all.
    Search(String),
    /// This picture, of a message or a post.
    Picture(Attachment, Origin),
    /// Changing a picture.
    EditPicture(Attachment, Goes),
    /// The video of this message.
    Video(Attachment),
    Room(String),
    Details(String),
    /// The link to this group.
    Invite(String),
    /// Where the link with this code leads.
    Join(String),
    /// The user's own link and code.
    MyCode,
    /// Who the link with this username leads to.
    Person(String),
    /// What this person, by id, posted.
    Wall(String),
    /// This post, and what is said of it.
    Post(String),
    /// A new post, or this one of the user's to change.
    WritePost(Option<String>),
    /// Who has read this message of a group: its conversation and id.
    Readers(String, String),
    /// The pinned messages of a conversation.
    Pins(String),
    /// A picture that is seen once.
    Once(String, String),
    /// Who gave a message which reaction.
    Reacted(String, String),
    /// Who chose what in the poll of a message.
    Voters(String, String),
    /// The colors of this conversation.
    Look(String),
    /// What the user sees behind this conversation.
    Wallpaper(String),
    /// The chats behind the PIN, or this one of them.
    Hidden(Option<String>),
    /// Hiding this conversation, the first one.
    HideFirst(String),
    /// Sending where the user is to this conversation.
    SendPlace(String),
    /// Sending somebody's card to this conversation.
    SendPerson(String),
    /// The messages with a star.
    Starred,
    /// What a group says of one of its members: the group and the user.
    MemberTag(String, String),
    /// What was done in a group.
    GroupLog(String),
    /// Everybody in this group.
    Members(String),
    /// The moments of a person, by id.
    Moments(String),
    /// Who saw a moment of the user's, by its id.
    MomentViewers(String),
    WriteMoment,
    /// The pictures friends send on the spot.
    Snaps,
    /// Taking one of them.
    TakeSnap,
    /// Who saw one of the user's, by its id.
    SnapViewers(String),
    /// What files take on the device.
    Kept,
    /// Choosing the user's birthday.
    Birthday,
    /// The messages the user keeps ready.
    QuickMessages,
    /// The one with this name, or a new one.
    QuickMessage(Option<String>),
    /// The labels: of this conversation, or all of them.
    Labels(Option<String>),
    /// This label, or a new one, which this conversation gets.
    Label(Option<String>, Option<String>),
    /// The files of this conversation, those of one kind first.
    Files(String, Kind),
}

/// Where a changed picture goes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Goes {
    /// Onto the device, if the user wants that.
    Nowhere,
    /// Into this conversation, as a new message.
    To(String),
    /// Back to this conversation, which sends it.
    Tray(String),
    /// Back to the snap it is for.
    Snap,
}

impl Goes {
    fn conversation(&self) -> Option<&String> {
        match self {
            Self::To(id) | Self::Tray(id) => Some(id),
            Self::Nowhere | Self::Snap => None,
        }
    }
}

/// Who a picture is from.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Origin {
    /// The one of its message; a post has none.
    pub(crate) conversation: Option<String>,
    pub(crate) user: String,
    pub(crate) name: String,
    /// When it was sent, as the server says it.
    pub(crate) at: String,
}

impl Origin {
    /// Of a message of this conversation.
    pub(crate) fn message(conversation: &str, user: &str, at: &str) -> Self {
        let name = untracked(|| chat::who(conversation, user));
        Self { conversation: Some(conversation.to_owned()), user: user.to_owned(), name, at: at.to_owned() }
    }
}

impl Route {
    pub(crate) fn key(&self) -> String {
        format!("{self:?}")
    }

    pub(crate) fn conversation(&self) -> Option<&String> {
        match self {
            Self::Profile
            | Self::Security
            | Self::TwoStep
            | Self::Blocked
            | Self::Block
            | Self::Strangers
            | Self::Contacts
            | Self::Nearby
            | Self::Theme
            | Self::Language
            | Self::Devices
            | Self::Lock
            | Self::Secret
            | Self::Share
            | Self::NewSticker
            | Self::StickerStore
            | Self::StickerPack(_)
            | Self::NewPack
            | Self::Hidden(_)
            | Self::Starred
            | Self::Moments(_)
            | Self::MomentViewers(_)
            | Self::WriteMoment
            | Self::Snaps
            | Self::TakeSnap
            | Self::SnapViewers(_)
            | Self::Kept
            | Self::Birthday
            | Self::QuickMessages
            | Self::QuickMessage(_)
            | Self::Join(_)
            | Self::MyCode
            | Self::Person(_)
            | Self::Wall(_)
            | Self::Post(_)
            | Self::WritePost(_)
            | Self::Video(_) => None,
            Self::Picture(_, Origin { conversation: id, .. }) => id.as_ref(),
            Self::EditPicture(_, goes) => goes.conversation(),
            Self::PickFriends(id) | Self::Sounds(id) | Self::Labels(id) | Self::Label(_, id) => id.as_ref(),
            Self::Room(id) | Self::SafetyCode(id) | Self::GroupLog(id) | Self::Members(id) | Self::Pins(id) | Self::SendPlace(id) | Self::SendPerson(id) | Self::HideFirst(id) | Self::Details(id) | Self::Invite(id) | Self::Readers(id, _) | Self::Voters(id, _) | Self::MemberTag(id, _) | Self::Once(id, _) | Self::Reacted(id, _) | Self::Search(id) | Self::NewPoll(id) | Self::Look(id) | Self::Wallpaper(id) => Some(id),
            Self::Files(id, _) | Self::Forward(id, _) | Self::Schedule(id, _) => Some(id),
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

/// Whether this is the page under all others: the conversation of a bubble.
fn is_first(route: &Route) -> bool {
    matches!(route, Route::Room(id) if chat_head::of().as_ref() == Some(id))
}

/// Whether no page covers this one (not tracked).
pub(crate) fn is_on_top(route: &Route) -> bool {
    state().with_untracked(|routes| routes.0.last().map_or_else(|| is_first(route), |top| top == route))
}

/// A page of a hidden conversation is behind its PIN.
fn behind_pin(route: Route) -> Route {
    match route.conversation().filter(|of| untracked(|| hidden::shut(of))) {
        Some(of) => Route::Hidden(Some(of.clone())),
        None => route,
    }
}

/// Opens a page; a second tap opens nothing more.
pub(crate) fn push(route: Route) {
    if is_first(&route) {
        return truncate(0);
    }
    let route = behind_pin(route);
    state().update(|routes| {
        if !routes.0.iter().any(|open| open.key() == route.key()) {
            routes.0.push(route);
        }
    });
}

/// Goes to a conversation: back to its page if that is open, or to a new one.
pub(crate) fn open_room(conversation: &str) {
    show(behind_pin(Route::Room(conversation.to_owned())));
}

/// Goes back to this page if it is open, or opens it.
pub(crate) fn show(route: Route) {
    let open = state().with_untracked(|routes| routes.0.iter().position(|r| *r == route));
    match open {
        Some(at) => truncate(at + 1),
        None => push(route),
    }
}

/// Shows `route` directly over the tabs.
pub(crate) fn replace_all(route: Route) {
    if is_first(&route) {
        return truncate(0);
    }
    let route = behind_pin(route);
    state().update(|routes| routes.0 = vec![route]);
}

/// Set until the tabs have shown the friends.
#[derive(Clone, Copy, Default)]
struct FriendsAsked(bool);

/// Goes to the tab of friends, which has the requests.
pub(crate) fn show_friends() {
    global::<FriendsAsked>().set(FriendsAsked(true));
    truncate(0);
}

/// Whether the tabs are to show the friends (tracked); once for each time.
pub(crate) fn take_friends_asked() -> bool {
    let asked = global::<FriendsAsked>().get().0;
    if asked {
        global::<FriendsAsked>().set(FriendsAsked(false));
    }
    asked
}

pub(crate) fn pop() {
    state().update(|routes| {
        routes.0.pop();
    });
}

/// Closes this page, if it is open.
pub(crate) fn close(route: &Route) {
    if is_first(route) {
        return chat_head::end();
    }
    if state().with_untracked(|routes| routes.0.contains(route)) {
        state().update(|routes| routes.0.retain(|open| open != route));
    }
}

/// Closes the page of a picture that is gone.
pub(crate) fn leave_picture(picture: &Attachment) {
    let shows = |route: &Route| matches!(route, Route::Picture(open, _) if open == picture);
    state().update(|routes| routes.0.retain(|route| !shows(route)));
}

/// Leaves `depth` pages: the user went back natively.
pub(crate) fn truncate(depth: usize) {
    state().update(|routes| routes.0.truncate(depth));
}

/// Closes the pages of conversations the user is no longer in.
pub(crate) fn keep_conversations(ids: &[String]) {
    if chat_head::of().is_some_and(|id| !ids.contains(&id)) {
        chat_head::end();
    }
    leave(|id| !ids.iter().any(|kept| kept == id));
}

/// Closes the pages of these conversations.
pub(crate) fn leave(of: impl Fn(&str) -> bool) {
    let gone = |route: &Route| route.conversation().is_some_and(|id| of(id));
    if state().with_untracked(|routes| routes.0.iter().any(gone)) {
        state().update(|routes| routes.0.retain(|route| !gone(route)));
    }
}
