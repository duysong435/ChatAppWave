// Notifies the devices of a new message's readers, or of somebody who is
// called, through Firebase Cloud Messaging. The database calls it (see the migration `push_notifications`),
// so it checks a secret of theirs, not a user's token.
//
// Secrets: PUSH_HOOK_SECRET, and FIREBASE_SERVICE_ACCOUNT, the service
// account's JSON file.

interface Target {
  token: string;
  conversation_id: string;
  title: string;
  body: string;
}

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

/** Notifies one device: "sent", "gone" when the token is no more, or "failed". */
async function notify(target: Target, token: string, call: boolean): Promise<"sent" | "gone" | "failed"> {
  const response = await fetch(`https://fcm.googleapis.com/v1/projects/${account.project_id}/messages:send`, {
    method: "POST",
    headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
    body: JSON.stringify({
      message: {
        token: target.token,
        notification: { title: target.title, body: target.body },
        data: { conversation_id: target.conversation_id },
        android: {
          priority: "HIGH",
          // A call nobody could answer any more is not worth showing.
          ...(call && { ttl: "45s" }),
          // One notification per conversation: a newer message replaces it.
          notification: { channel_id: call ? "calls" : "messages", tag: target.conversation_id },
        },
      },
    }),
  });
  if (response.ok) return "sent";
  const { error } = await response.json().catch(() => ({ error: {} }));
  const code = error?.details?.find((d: { errorCode?: string }) => d.errorCode)?.errorCode ?? error?.status;
  if (code === "UNREGISTERED") return "gone";
  console.error("FCM refused:", response.status, code);
  return "failed";
}

Deno.serve(async (request) => {
  if (!secret || !(await same(request.headers.get("x-push-secret") ?? "", secret))) {
    return new Response("forbidden", { status: 403 });
  }
  try {
    const { message_id, call_id } = await request.json();
    const call = call_id !== undefined;
    const targets = (call
      ? await rpc<Target[]>("call_push_targets", { p_call_id: call_id })
      : await rpc<Target[]>("push_targets", { p_message_id: message_id })) ?? [];
    if (targets.length === 0) return Response.json({ sent: 0 });
    const token = await accessToken();
    const results: string[] = [];
    // Twenty at a time: a large group must not open hundreds of connections.
    for (let i = 0; i < targets.length; i += 20) {
      results.push(...await Promise.all(targets.slice(i, i + 20).map((t) => notify(t, token, call).catch((error) => {
        console.error("FCM:", error);
        return "failed";
      }))));
    }
    const gone = targets.filter((_, i) => results[i] === "gone").map((t) => t.token);
    if (gone.length > 0) await rpc("forget_devices", { p_tokens: gone });
    const count = (what: string) => results.filter((result) => result === what).length;
    return Response.json({ sent: count("sent"), gone: gone.length, failed: count("failed") });
  } catch (error) {
    console.error(error);
    return new Response("failed", { status: 500 });
  }
});
