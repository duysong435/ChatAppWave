// Sends the codes of Supabase Auth by SMS, through eSMS.vn. Auth calls it as
// its "Send SMS" hook and signs the request, so there is no user's token.
//
// Only Vietnamese mobile numbers get one: anybody can ask Auth for a code, and
// messages to costly numbers abroad are how such a service is robbed.
//
// Secrets, set by supabase/setup-sms.mjs: SEND_SMS_HOOK_SECRET, ESMS_API_KEY,
// ESMS_SECRET_KEY, ESMS_TEMPLATE, the text with {code} in it, and
// ESMS_BRANDNAME; without a brand name, messages come from a number of eSMS's.
// ESMS_SANDBOX=1 tries everything, but sends nothing.

const ESMS = "https://rest.esms.vn/MainService.svc/json/SendMultipleMessage_V4_post_json/";
/** Auth waits five seconds. */
const PATIENCE = 4000;
/** How old a request may be, in seconds: one that was overheard is not sent again. */
const AGE = 300;

const encoder = new TextEncoder();
const env = (name: string) => Deno.env.get(name) ?? "";

/** The signature of Standard Webhooks. */
async function signed(headers: Headers, body: string): Promise<boolean> {
  const secret = env("SEND_SMS_HOOK_SECRET").replace(/^v1,whsec_/, "");
  const [id, time, signatures] = ["id", "timestamp", "signature"].map((name) => headers.get(`webhook-${name}`) ?? "");
  if (!secret || !id || !(Math.abs(Date.now() / 1000 - Number(time || NaN)) < AGE)) return false;
  const raw = Uint8Array.from(atob(secret), (c) => c.charCodeAt(0));
  const key = await crypto.subtle.importKey("raw", raw, { name: "HMAC", hash: "SHA-256" }, false, ["verify"]);
  for (const signature of signatures.split(" ")) {
    const [version, value] = signature.split(",");
    if (version !== "v1" || !value) continue;
    try {
      const bytes = Uint8Array.from(atob(value), (c) => c.charCodeAt(0));
      // Compares in a time that says nothing of where they differ.
      if (await crypto.subtle.verify("HMAC", key, bytes, encoder.encode(`${id}.${time}.${body}`))) return true;
    } catch {
      // Not base64.
    }
  }
  return false;
}

/** As eSMS wants it, with a 0. Nothing: not a Vietnamese mobile number. */
export function local(phone: string): string | undefined {
  const digits = phone.replace(/^\+/, "");
  return /^84[35789]\d{8}$/.test(digits) ? `0${digits.slice(2)}` : undefined;
}

/** Not 500, which the app takes for another trouble. */
function refuse(message: string): Response {
  return Response.json({ error: { http_code: 422, message } });
}

Deno.serve(async (request) => {
  const body = await request.text();
  if (!(await signed(request.headers, body).catch(() => false))) {
    return Response.json({ error: { http_code: 401, message: "forbidden" } }, { status: 401 });
  }
  const { user, sms } = JSON.parse(body);
  const phone = local(String(user?.phone ?? ""));
  const code = String(sms?.otp ?? "");
  if (!phone || !code) return refuse("only Vietnamese mobile numbers");
  const brand = env("ESMS_BRANDNAME");
  try {
    const response = await fetch(ESMS, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      signal: AbortSignal.timeout(PATIENCE),
      body: JSON.stringify({
        ApiKey: env("ESMS_API_KEY"),
        SecretKey: env("ESMS_SECRET_KEY"),
        Phone: phone,
        Content: env("ESMS_TEMPLATE").replaceAll("{code}", code),
        // 2: from a brand name. 8: from a fixed number.
        ...(brand ? { SmsType: "2", Brandname: brand } : { SmsType: "8" }),
        // Accents make a message count as two or three.
        IsUnicode: "0",
        Sandbox: env("ESMS_SANDBOX") === "1" ? "1" : "0",
        // Auth asks again when it heard nothing: sent once all the same.
        RequestId: (request.headers.get("webhook-id") ?? "").slice(-50),
      }),
    });
    const answer = await response.json();
    const result = String(answer.CodeResult ?? "");
    // 124: this very request was sent before.
    if (result === "100" || result === "124") return Response.json({});
    // Neither the number nor the code belongs in a log.
    console.error("eSMS refused:", response.status, result, answer.ErrorMessage);
  } catch (error) {
    console.error("eSMS:", error instanceof Error ? error.name : "failed");
  }
  return refuse("the message was not sent");
});
