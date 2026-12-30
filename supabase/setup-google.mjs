// Lets people sign up and in with Google.
//
//   node supabase/setup-google.mjs           checks the Google client, then turns it on
//   node supabase/setup-google.mjs --check   only checks: nothing is changed
//   node supabase/setup-google.mjs --off     turns it off again
//
// Before the first time: the migration 20261230190000_google.sql, and a client
// of the type "Web application" in Google Cloud Console that sends people back
// to https://<project ref>.supabase.co/auth/v1/callback.
//
// Reads .env: SUPABASE_URL, SUPABASE_PUBLISHABLE_KEY, SUPABASE_ACCESS_TOKEN,
// GOOGLE_CLIENT_ID, GOOGLE_CLIENT_SECRET.

import { readFileSync } from "node:fs";

const env = Object.fromEntries(
  readFileSync(new URL("../.env", import.meta.url), "utf8")
    .split(/\r?\n/)
    .map((line) => line.match(/^\s*([A-Z_]+)\s*=\s*(.*?)\s*$/))
    .filter(Boolean)
    .map(([, key, value]) => [key, value.replace(/^(["'])(.*)\1$/, "$2")]),
);
const [mode] = process.argv.slice(2);
// As in src/google.rs.
const BACK = "chatwave://auth";

function stop(message) {
  console.error(message);
  process.exit(1);
}
function need(...names) {
  const missing = names.filter((name) => !env[name]);
  if (missing.length > 0) stop(`Missing in .env: ${missing.join(", ")}`);
}

async function manage(method, body) {
  const project = new URL(env.SUPABASE_URL).hostname.split(".")[0];
  const response = await fetch(`https://api.supabase.com/v1/projects/${project}/config/auth`, {
    method,
    headers: { Authorization: `Bearer ${env.SUPABASE_ACCESS_TOKEN}`, "Content-Type": "application/json" },
    ...(body && { body: JSON.stringify(body) }),
  });
  if (!response.ok) stop(`Refused: ${response.status} ${await response.text()}`);
  return response.json();
}

async function check() {
  need("SUPABASE_URL", "SUPABASE_PUBLISHABLE_KEY", "GOOGLE_CLIENT_ID", "GOOGLE_CLIENT_SECRET");
  const origin = new URL(env.SUPABASE_URL).origin;
  // Without the migration nobody could sign up with Google, and an account
  // could be taken by whoever signed up with its address first.
  const rpc = await fetch(`${origin}/rest/v1/rpc/has_password`, {
    method: "POST",
    headers: { apikey: env.SUPABASE_PUBLISHABLE_KEY, "Content-Type": "application/json" },
    body: "{}",
  });
  const said = await rpc.json().catch(() => ({}));
  // Not for people without an account: refused, but there.
  if (said.code !== "42501") {
    stop(`The migration 20261230190000_google.sql comes first (the database said ${said.code ?? rpc.status}).`);
  }
  // A code nobody was given: Google looks at the client before the code.
  const response = await fetch("https://oauth2.googleapis.com/token", {
    method: "POST",
    body: new URLSearchParams({
      client_id: env.GOOGLE_CLIENT_ID,
      client_secret: env.GOOGLE_CLIENT_SECRET,
      code: "none",
      grant_type: "authorization_code",
      redirect_uri: `${origin}/auth/v1/callback`,
    }),
  });
  const { error, error_description } = await response.json().catch(() => ({}));
  if (error !== "invalid_grant") {
    stop(`Google does not accept the client: ${error ?? response.status} ${error_description ?? ""}`);
  }
  console.log(`Google knows the client. It must send people back to ${origin}/auth/v1/callback`);
}

if (mode === "--check") {
  await check();
} else if (mode === "--off") {
  need("SUPABASE_URL", "SUPABASE_ACCESS_TOKEN");
  await manage("PATCH", { external_google_enabled: false });
  console.log("Done: Google is off. Accounts made with it stay; their owners can set a password by e-mail.");
} else if (mode === undefined) {
  need("SUPABASE_ACCESS_TOKEN");
  await check();
  const { uri_allow_list } = await manage("GET");
  const allowed = (uri_allow_list ?? "").split(",").map((uri) => uri.trim()).filter(Boolean);
  await manage("PATCH", {
    external_google_enabled: true,
    external_google_client_id: env.GOOGLE_CLIENT_ID,
    external_google_secret: env.GOOGLE_CLIENT_SECRET,
    uri_allow_list: [...new Set([...allowed, BACK])].join(","),
  });
  console.log("Done: the app offers Google the next time its sign-in page opens.");
} else {
  stop(`Unknown: ${mode}`);
}
