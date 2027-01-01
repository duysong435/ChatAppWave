// Notifies the devices of a new message's readers, of somebody who is called,
// of who gets a friend request, of a picture a friend sent, or of a reaction to
// one, through Firebase Cloud Messaging. The database calls it (see the migration `push_notifications`),
// so it checks a secret of theirs, not a user's token. A device that shows
// calls or messages by itself gets them as data, with a key to say here that a
// call rings or was declined, or to answer the message: the app, and with it
// the user's session, may not run.
//
// Secrets: PUSH_HOOK_SECRET, and FIREBASE_SERVICE_ACCOUNT, the service
// account's JSON file.

interface Target {
  token: string;
  conversation_id: string;
  title: string;
  body: string;
  user_id: string;
}

interface MessageTarget extends Target {
  /** Whether the device's app shows a message by itself. */
  shows: boolean;
  /** Whether it shows only that there is one. */
  hides: boolean;
}

interface CallTarget extends Target {
  /** Whether the device's app shows a call by itself. */
  rings: boolean;
}

interface SnapTarget {
  token: string;
  title: string;
  body: string | null;
  /** Its path in the bucket; none where notifications hide what they are of. */
  picture: string | null;
  /** In milliseconds since 1970. */
  at: number;
  hides: boolean;
  /** Only the picture on the home screen changes. */
  quiet: boolean;
}

/** Of what Firebase shows with a name and a line. */
type PlainTarget = Pick<Target, "token" | "title" | "body">;

/** How long the address of a picture is good, in seconds: a phone may be off for a while. */
const PICTURE_LASTS = 24 * 3600;
/** How long a call rings, in seconds, less what the push may take. */
const RINGS = 45;

const account = JSON.parse(Deno.env.get("FIREBASE_SERVICE_ACCOUNT") ?? "{}");
const secret = Deno.env.get("PUSH_HOOK_SECRET") ?? "";
const serverKeys: Record<string, string> = JSON.parse(Deno.env.get("SUPABASE_SECRET_KEYS") ?? "{}");
const serverKey = serverKeys.default ?? Object.values(serverKeys)[0] ?? "";
const encoder = new TextEncoder();

async function digest(text: string): Promise<Uint8Array> {
  return new Uint8Array(await crypto.subtle.digest("SHA-256", encoder.encode(text)));
}

/** Compares in a time that says nothing of where they differ. */
async function same(a: string, b: string): Promise<boolean> {
  const [x, y] = await Promise.all([digest(a), digest(b)]);
  return x.reduce((difference, byte, i) => difference | (byte ^ y[i]), 0) === 0;
}

/** Shows that this device was told of the call or the message as this person's. */
async function keyOf(what: "call" | "message", id: string, user: string): Promise<string> {
  const key = await crypto.subtle.importKey("raw", encoder.encode(secret), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  return base64url(new Uint8Array(await crypto.subtle.sign("HMAC", key, encoder.encode(`${what}:${id}:${user}`))));
}

async function rpc<T>(name: string, args: unknown): Promise<T | null> {
  const response = await fetch(`${Deno.env.get("SUPABASE_URL")}/rest/v1/rpc/${name}`, {
    method: "POST",
    headers: { apikey: serverKey, "Content-Type": "application/json" },
    body: JSON.stringify(args),
  });
  const text = await response.text();
  if (!response.ok) throw new Error(`${name}: ${response.status} ${text}`);
  return text ? JSON.parse(text) : null;
}

function base64url(bytes: Uint8Array): string {
  return btoa(String.fromCharCode(...bytes)).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
}

let access = { token: "", until: 0 };

/** Google's access token for the service account, kept for its hour. */
async function accessToken(): Promise<string> {
  const now = Math.floor(Date.now() / 1000);
  if (access.until > now + 60) return access.token;
  const part = (value: unknown) => base64url(encoder.encode(JSON.stringify(value)));
  const unsigned = `${part({ alg: "RS256", typ: "JWT" })}.${part({
    iss: account.client_email,
    scope: "https://www.googleapis.com/auth/firebase.messaging",
    aud: "https://oauth2.googleapis.com/token",
    iat: now,
    exp: now + 3600,
  })}`;
  const der = Uint8Array.from(atob(account.private_key.replace(/-----[^-]+-----|\s/g, "")), (c) => c.charCodeAt(0));
  const key = await crypto.subtle.importKey("pkcs8", der, { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" }, false, ["sign"]);
  const signature = new Uint8Array(await crypto.subtle.sign("RSASSA-PKCS1-v1_5", key, encoder.encode(unsigned)));
  const response = await fetch("https://oauth2.googleapis.com/token", {
    method: "POST",
    body: new URLSearchParams({
      grant_type: "urn:ietf:params:oauth:grant-type:jwt-bearer",
      assertion: `${unsigned}.${base64url(signature)}`,
    }),
  });
  const answer = await response.json();
  if (!response.ok) throw new Error(`Google sign-in: ${response.status} ${answer.error}`);
  access = { token: answer.access_token, until: now + answer.expires_in };
  return access.token;
}

type Sent = "sent" | "gone" | "failed";

/** Notifies one device. */
function notify(target: Target, token: string, call: boolean): Promise<Sent> {
  return send(token, {
    token: target.token,
    notification: { title: target.title, body: target.body },
    data: { conversation_id: target.conversation_id },
    android: {
      priority: "HIGH",
      // A call nobody could answer any more is not worth showing.
      ...(call && { ttl: `${RINGS}s` }),
      // One notification per conversation: a newer message replaces it.
      notification: { channel_id: call ? "calls" : "messages", tag: target.conversation_id },
    },
  });
}

/** Tells one device of a friend request. The app shows it too, while it is in front. */
function introduce(target: PlainTarget, token: string, asker: string): Promise<Sent> {
  return send(token, {
    token: target.token,
    notification: { title: target.title, body: target.body },
    data: { type: "friend_request", asker_id: asker },
    android: { priority: "HIGH", notification: { channel_id: "friends", tag: asker } },
  });
}

/** Tells one device of a message, which its app shows. */
async function tell(target: MessageTarget, token: string, message: string): Promise<Sent> {
  return send(token, {
    token: target.token,
    data: {
      type: "message",
      message_id: message,
      conversation_id: target.conversation_id,
      title: target.title,
      body: target.body,
      // What is not shown cannot be answered.
      answers: target.hides ? "" : "1",
      user_id: target.user_id,
      key: await keyOf("message", message, target.user_id),
      url: `${Deno.env.get("SUPABASE_URL")}/functions/v1/push?message`,
    },
    android: { priority: "HIGH" },
  });
}

/** Shows a picture on one device: in the app's widget, and as a notification that the app makes. */
function reveal(target: SnapTarget, token: string, snap: string, picture: string): Promise<Sent> {
  return send(token, {
    token: target.token,
    data: {
      type: "snap",
      snap_id: snap,
      title: target.title,
      body: target.body ?? "",
      at: String(target.at),
      picture: target.picture ? picture : "",
      quiet: target.quiet ? "1" : "",
    },
    android: { priority: "HIGH", ttl: `${PICTURE_LASTS}s` },
  });
}

/** Tells one device that somebody gave its user's picture a reaction. */
function applaud(target: PlainTarget, token: string, snap: string): Promise<Sent> {
  return send(token, {
    token: target.token,
    notification: { title: target.title, body: target.body },
    data: { type: "snap_reaction", reacted_snap: snap },
    android: {
      priority: "HIGH",
      ttl: `${PICTURE_LASTS}s`,
      // One notification per picture: the next reaction replaces it.
      notification: { channel_id: "snaps", tag: snap },
    },
  });
}

/** An address of a file that needs no sign-in, for a while; "" if there is none. */
async function sign(path: string): Promise<string> {
  const storage = `${Deno.env.get("SUPABASE_URL")}/storage/v1`;
  const response = await fetch(`${storage}/object/sign/chat-media/${path}`, {
    method: "POST",
    headers: { apikey: serverKey, "Content-Type": "application/json" },
    body: JSON.stringify({ expiresIn: PICTURE_LASTS }),
  });
  if (!response.ok) {
    console.error("no address of a picture:", response.status);
    return "";
  }
  return `${storage}${(await response.json()).signedURL}`;
}

/** Rings on one device, whose app shows the call. */
async function ring(target: CallTarget, token: string, call: string): Promise<Sent> {
  return send(token, {
    token: target.token,
    data: {
      type: "call",
      call_id: call,
      conversation_id: target.conversation_id,
      title: target.title,
      body: target.body,
      until: String(Date.now() + RINGS * 1000),
      user_id: target.user_id,
      key: await keyOf("call", call, target.user_id),
      url: `${Deno.env.get("SUPABASE_URL")}/functions/v1/push?call`,
    },
    android: { priority: "HIGH", ttl: `${RINGS}s` },
  });
}

/** Tells one device that a call rings no more. */
function hush(device: string, token: string, call: string): Promise<Sent> {
  return send(token, {
    token: device,
    data: { type: "call_over", call_id: call },
    android: { priority: "HIGH", ttl: `${RINGS}s` },
  });
}

/** "gone": the device's token is no more. */
async function send(token: string, message: unknown): Promise<Sent> {
  const response = await fetch(`https://fcm.googleapis.com/v1/projects/${account.project_id}/messages:send`, {
    method: "POST",
    headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
    body: JSON.stringify({ message }),
  });
  if (response.ok) return "sent";
  const { error } = await response.json().catch(() => ({ error: {} }));
  const code = error?.details?.find((d: { errorCode?: string }) => d.errorCode)?.errorCode ?? error?.status;
  if (code === "UNREGISTERED") return "gone";
  console.error("FCM refused:", response.status, code);
  return "failed";
}

/** Twenty at a time: a large group must not open hundreds of connections. */
async function toAll<T>(targets: T[], work: (target: T) => Promise<Sent>): Promise<Sent[]> {
  const results: Sent[] = [];
  for (let i = 0; i < targets.length; i += 20) {
    results.push(...await Promise.all(targets.slice(i, i + 20).map((target) => work(target).catch((error): Sent => {
      console.error("FCM:", error);
      return "failed";
    }))));
  }
  return results;
}

/** A device that was told of a call: it rings there, or the user declined it. */
async function hear(request: Request): Promise<Response> {
  const { call, user, key, declined } = await request.json().catch(() => ({}));
  const known = secret && [call, user, key].every((part) => typeof part === "string") &&
    await same(key, await keyOf("call", call, user));
  if (!known) return new Response("forbidden", { status: 403 });
  await rpc(declined === true ? "decline_pushed_call" : "ring_pushed_call", { p_call_id: call, p_user_id: user });
  return new Response(null, { status: 204 });
}

/** A message was answered from its notification, or (without a text) read. */
async function answer(request: Request): Promise<Response> {
  const { message, user, key, id, text } = await request.json().catch(() => ({}));
  const known = secret && [message, user, key].every((part) => typeof part === "string") &&
    await same(key, await keyOf("message", message, user));
  if (!known) return new Response("forbidden", { status: 403 });
  const says = typeof text === "string" && typeof id === "string";
  await rpc("answer_pushed_message", {
    p_message_id: message,
    p_user_id: user,
    p_id: says ? id : null,
    p_body: says ? text : null,
  });
  return new Response(null, { status: 204 });
}

Deno.serve(async (request) => {
  const { searchParams } = new URL(request.url);
  if (searchParams.has("call") || searchParams.has("message")) {
    return await (searchParams.has("call") ? hear : answer)(request).catch((error) => {
      console.error(error);
      return new Response("failed", { status: 500 });
    });
  }
  if (!secret || !(await same(request.headers.get("x-push-secret") ?? "", secret))) {
    return new Response("forbidden", { status: 403 });
  }
  try {
    const { message_id, call_id, over, tokens, asker_id, user_id, snap_id, reacted_snap } = await request.json();
    let devices: string[];
    let results: Sent[];
    if (over !== undefined) {
      devices = tokens;
      const token = await accessToken();
      results = await toAll(devices, (device) => hush(device, token, over));
    } else if (asker_id !== undefined) {
      const targets = await rpc<PlainTarget[]>("request_push_targets", { p_asker_id: asker_id, p_user_id: user_id }) ?? [];
      if (targets.length === 0) return Response.json({ sent: 0 });
      devices = targets.map((t) => t.token);
      const token = await accessToken();
      results = await toAll(targets, (t) => introduce(t, token, asker_id));
    } else if (reacted_snap !== undefined) {
      const targets = await rpc<PlainTarget[]>("snap_reaction_push_targets", { p_snap_id: reacted_snap, p_user_id: user_id }) ?? [];
      if (targets.length === 0) return Response.json({ sent: 0 });
      devices = targets.map((t) => t.token);
      const token = await accessToken();
      results = await toAll(targets, (t) => applaud(t, token, reacted_snap));
    } else if (snap_id !== undefined) {
      const targets = await rpc<SnapTarget[]>("snap_push_targets", { p_snap_id: snap_id }) ?? [];
      if (targets.length === 0) return Response.json({ sent: 0 });
      devices = targets.map((t) => t.token);
      const path = targets.find((t) => t.picture)?.picture;
      const [token, picture] = await Promise.all([accessToken(), path ? sign(path) : ""]);
      results = await toAll(targets, (t) => reveal(t, token, snap_id, picture));
    } else if (call_id !== undefined) {
      const targets = await rpc<CallTarget[]>("call_push_targets", { p_call_id: call_id }) ?? [];
      if (targets.length === 0) return Response.json({ sent: 0 });
      devices = targets.map((t) => t.token);
      const token = await accessToken();
      results = await toAll(targets, (t) => t.rings ? ring(t, token, call_id) : notify(t, token, true));
    } else {
      const targets = await rpc<MessageTarget[]>("push_targets", { p_message_id: message_id }) ?? [];
      if (targets.length === 0) return Response.json({ sent: 0 });
      devices = targets.map((t) => t.token);
      const token = await accessToken();
      results = await toAll(targets, (t) => t.shows ? tell(t, token, message_id) : notify(t, token, false));
    }
    const gone = devices.filter((_, i) => results[i] === "gone");
    if (gone.length > 0) await rpc("forget_devices", { p_tokens: gone });
    const count = (what: string) => results.filter((result) => result === what).length;
    return Response.json({ sent: count("sent"), gone: gone.length, failed: count("failed") });
  } catch (error) {
    console.error(error);
    return new Response("failed", { status: 500 });
  }
});
