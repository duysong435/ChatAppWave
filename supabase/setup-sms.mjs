// Lets people sign up with a phone number: codes go out through eSMS.vn.
//
//   node supabase/setup-sms.mjs           checks the eSMS account, then turns it on
//   node supabase/setup-sms.mjs --check   only checks: nothing is sent, paid or changed
//   node supabase/setup-sms.mjs --off     turns it off again
//
// Before the first time: supabase functions deploy send-sms --use-api --remote=<project ref>
//
// Reads .env: SUPABASE_URL, SUPABASE_ACCESS_TOKEN, ESMS_API_KEY,
// ESMS_SECRET_KEY, ESMS_TEMPLATE, and ESMS_BRANDNAME if there is one. With
// ESMS_SANDBOX=1 it is all turned on, but no message is sent.

import { randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";

const env = Object.fromEntries(
  readFileSync(new URL("../.env", import.meta.url), "utf8")
    .split(/\r?\n/)
    .map((line) => line.match(/^\s*([A-Z_]+)\s*=\s*(.*?)\s*$/))
    .filter(Boolean)
    .map(([, key, value]) => [key, value.replace(/^(["'])(.*)\1$/, "$2")]),
);
const [mode] = process.argv.slice(2);

function stop(message) {
  console.error(message);
  process.exit(1);
}
function need(...names) {
  const missing = names.filter((name) => !env[name]);
  if (missing.length > 0) stop(`Missing in .env: ${missing.join(", ")}`);
}

async function manage(method, path, body) {
  const project = new URL(env.SUPABASE_URL).hostname.split(".")[0];
  const response = await fetch(`https://api.supabase.com/v1/projects/${project}${path}`, {
    method,
    headers: { Authorization: `Bearer ${env.SUPABASE_ACCESS_TOKEN}`, "Content-Type": "application/json" },
    ...(body && { body: JSON.stringify(body) }),
  });
  if (!response.ok) stop(`Refused: ${path}: ${response.status} ${await response.text()}`);
  return response;
}

/** What eSMS says to a message like ours that it does not send. */
async function check() {
  need("ESMS_API_KEY", "ESMS_SECRET_KEY", "ESMS_TEMPLATE");
  const text = env.ESMS_TEMPLATE;
  if (!text.includes("{code}")) stop("ESMS_TEMPLATE needs {code} where the code goes.");
  if (!/^[\x20-\x7e]+$/.test(text)) stop("ESMS_TEMPLATE must be without accents.");
  const brand = env.ESMS_BRANDNAME;
  const response = await fetch("https://rest.esms.vn/MainService.svc/json/SendMultipleMessage_V4_post_json/", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      ApiKey: env.ESMS_API_KEY,
      SecretKey: env.ESMS_SECRET_KEY,
      // The number in eSMS's own examples.
      Phone: "0901888484",
      Content: text.replaceAll("{code}", String(100000 + Math.floor(Math.random() * 900000))),
      ...(brand ? { SmsType: "2", Brandname: brand } : { SmsType: "8" }),
      IsUnicode: "0",
      Sandbox: "1",
    }),
  });
  const answer = await response.json().catch(() => ({}));
  const known = {
    101: "wrong ESMS_API_KEY or ESMS_SECRET_KEY",
    103: "the account has no money left",
    104: "eSMS does not know ESMS_BRANDNAME",
    118: "the account may not send this kind of message",
    140: "the account only lets some IP addresses in; turn that off, Supabase has no fixed one",
    143: "the account is not activated, or locked",
    146: "ESMS_TEMPLATE is not a registered text of ESMS_BRANDNAME",
    177: "ESMS_BRANDNAME is not registered with this carrier",
    201: "ESMS_TEMPLATE has a word that is not allowed",
  }[answer.CodeResult];
  if (String(answer.CodeResult) !== "100") {
    stop(`eSMS refused: ${answer.CodeResult ?? response.status} ${known ?? answer.ErrorMessage ?? ""}`);
  }
  console.log(`eSMS accepts it, from ${brand ? `the brand name ${brand}` : "a fixed number"}. Nothing was sent.`);
}

if (mode === "--check") {
  await check();
} else if (mode === "--off") {
  need("SUPABASE_URL", "SUPABASE_ACCESS_TOKEN");
  await manage("PATCH", "/config/auth", { external_phone_enabled: false, hook_send_sms_enabled: false });
  console.log("Done: phone numbers are off. Accounts that have one stay, but cannot sign in meanwhile.");
} else if (mode === undefined) {
  need("SUPABASE_URL", "SUPABASE_ACCESS_TOKEN");
  await check();
  await manage("GET", "/functions/send-sms");
  const secret = `v1,whsec_${randomBytes(32).toString("base64")}`;
  const secrets = {
    SEND_SMS_HOOK_SECRET: secret,
    ESMS_API_KEY: env.ESMS_API_KEY,
    ESMS_SECRET_KEY: env.ESMS_SECRET_KEY,
    ESMS_TEMPLATE: env.ESMS_TEMPLATE,
    ESMS_BRANDNAME: env.ESMS_BRANDNAME ?? "",
    ESMS_SANDBOX: env.ESMS_SANDBOX === "1" ? "1" : "0",
  };
  await manage("POST", "/secrets", Object.entries(secrets).map(([name, value]) => ({ name, value })));
  await manage("PATCH", "/config/auth", {
    external_phone_enabled: true,
    hook_send_sms_enabled: true,
    hook_send_sms_uri: `${new URL(env.SUPABASE_URL).origin}/functions/v1/send-sms`,
    hook_send_sms_secrets: secret,
    sms_otp_length: 6,
    sms_otp_exp: 600,
    sms_max_frequency: 60,
    // An hour, for all users together: what a night of misuse can cost.
    rate_limit_sms_sent: 30,
  });
  console.log(
    secrets.ESMS_SANDBOX === "1"
      ? "Done, in the sandbox: people can ask for codes, but none is sent."
      : "Done: people can sign up with a phone number.",
  );
} else {
  stop(`Unknown: ${mode}`);
}
