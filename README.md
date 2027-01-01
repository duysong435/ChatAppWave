<div align="center">

<img src="icon.svg" alt="" width="96">

# Wave

**An open-source chat app for Android, written in Rust.**

Messages, voice and video calls, and a feed for friends, on a server of your own.

[![Test](https://github.com/duysong435/ChatAppWave/actions/workflows/test.yml/badge.svg)](https://github.com/duysong435/ChatAppWave/actions/workflows/test.yml)
[![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-006d63)](LICENSE)
![Android 8.0 or later](https://img.shields.io/badge/Android-8.0%2B-006d63)

**English** · [Tiếng Việt](README.vi.md)

<img src=".github/images/chats.png" alt="The list of chats" width="24%">
<img src=".github/images/group.png" alt="A group chat with a poll and a sticker" width="24%">
<img src=".github/images/feed.png" alt="The feed of friends' posts" width="24%">
<img src=".github/images/dark.png" alt="A chat between two people in the dark theme" width="24%">

</div>

## What is Wave?

Wave is a complete chat app: both the Android app and its server are in this repository. Run your own for a family, a class or a company, change it to your liking, or read the code to see how a chat app works.

- **The app** is written in Rust on [Native Shell](https://nsh.dev), with a little Java where Android requires it, such as notifications and ringing.
- **The server** is [Supabase](https://supabase.com): Postgres, Realtime, Storage and a few Edge Functions. There is no other backend to write or look after.

The interface is in Vietnamese and English. It follows the language of the phone, and you can choose another in the app.

> [!IMPORTANT]
> Ordinary chats and groups are **not** end-to-end encrypted. Messages are encrypted at rest, but the server can decrypt them for search and notifications, so whoever runs the server can read them.
>
> **Secret chats** between two friends are end-to-end encrypted: the server cannot read their messages or files, though it knows who writes to whom and when. This encryption has not been reviewed by independent experts and has no forward secrecy. If your safety depends on it, use a proven app, such as Signal.

## Features

| | |
|---|---|
| **Messages** | Replies, editing, unsending, reactions, pins, forwarding, text formatting, search, scheduled and disappearing messages. Offline, messages wait on the phone and are sent when the network is back |
| **Pictures, video, files** | Albums, a picture viewer and editor, round videos, voice messages, view-once pictures, files up to 25 MB |
| **Groups** | Up to 200 people, admins, rights for each member, polls, mentions, invite links with QR codes, slow mode |
| **Calls** | Voice and video over WebRTC; group calls for up to 8 people (voice) or 4 (video) |
| **Friends** | A feed, profile pages, 24-hour moments, quick pictures with a home screen widget, people nearby |
| **Stickers** | A free sticker store; make your own stickers and publish packs |
| **Your style** | Light and dark themes, a color theme and wallpaper for each chat, nicknames, labels, notification sounds |
| **Privacy** | Secret chats the server cannot read, app lock, hidden chats, two-step verification, blocking, reporting, hidden notification content |
| **At home on Android** | Chat bubbles, replies from notifications, sharing from other apps |

The limits and inner workings of each feature are in the [technical handbook](guide/README.md) (in Vietnamese).

## Getting started

There is no ready-made download yet: you build the app from source.

### Try the code, without a server

All you need is stable [Rust](https://rustup.rs). The tests run the real app against a made-up server, with no network and no accounts (the first run downloads the libraries).

```sh
git clone https://github.com/duysong435/ChatAppWave.git
cd ChatAppWave
cargo test --lib
```

### Run it on a phone

You also need Node.js 22 or later, the Android SDK and NDK, version **0.11.0** of the `nsh` command from [Native Shell](https://nsh.dev), the [Supabase CLI](https://supabase.com/docs/guides/local-development/cli/getting-started), and a Supabase project (the free plan is enough to try it).

1. Create the tables and functions in your Supabase project:

   ```sh
   supabase login
   supabase db push --remote=<project ref>
   ```

2. In the Supabase dashboard, turn off **Confirm email** (Authentication → Sign In / Providers → Email). If you leave it on, you need your own SMTP server, because by default Supabase only sends email to members of the project.
3. Copy `.env.example` to `.env` and fill in `SUPABASE_URL` and `SUPABASE_PUBLISHABLE_KEY`.
4. Connect a phone or start an emulator, then run:

   ```sh
   node build.mjs nsh run --target android
   ```

You can now sign up by email and chat. Push notifications, Google sign-in, SMS and stickers need more set-up: see [running your own server](guide/README.md#chạy-server-của-riêng-bạn) (in Vietnamese).

## How it works

```mermaid
flowchart LR
    pages["Screens<br/>src/pages"] --> state["State and sync<br/>src/chat.rs, people.rs…"]
    state --> client["HTTP, WebSocket<br/>src/supabase"]
    client --> db[("Postgres<br/>RLS, RPC")]
    db -- Realtime --> client
    db --> push["Edge Function push"] --> fcm["Firebase"] --> phone["Notification"]
    phone1["Phone A"] <-- "WebRTC: sound, video" --> phone2["Phone B"]
```

- **The database holds every rule.** Row Level Security and SQL functions decide who may read or do what, not the app.
- **Sending does not depend on the screen.** Messages enter a queue on the phone and are sent one by one, in order.
- **More than 400 tests** press and type in the real app as a user would.

| Folder | What is in it |
|---|---|
| `src/` | The app: screens, state, server connection, tests |
| `android/` | Java, icons, sounds and libraries for Android |
| `supabase/` | Migrations, Edge Functions, stickers |
| `guide/` | The technical handbook (in Vietnamese) |
| `docs/` | The website: privacy policy, account deletion |

## Contributing

Bug reports, ideas and pull requests are welcome, in English or Vietnamese.

- [CONTRIBUTING.md](CONTRIBUTING.md) (in Vietnamese) explains the conventions. In short: names, comments, tests and commits are in English, texts of the interface are written in Vietnamese with an English translation, every feature comes with a test, and `cargo test --lib` and `cargo clippy --lib --tests` must pass.
- Found a bug or have an idea? [Open an issue](https://github.com/duysong435/ChatAppWave/issues/new/choose).
- Found a vulnerability? Please do not open an issue; follow [SECURITY.md](SECURITY.md).

## License

Wave is licensed under [AGPL-3.0](LICENSE). You may use, change and redistribute it. If you release a changed version, or let others use one over a network, you must publish its source code under the same license.

Icons, fonts, stickers and some libraries belong to others and keep their own licenses: see [THIRD_PARTY.md](THIRD_PARTY.md). Thanks to [Native Shell](https://nsh.dev), [Supabase](https://supabase.com), [Phosphor Icons](https://phosphoricons.com), [Be Vietnam Pro](https://github.com/bettergui/BeVietnamPro) and the sticker artists.
