// Lets the server send e-mail: the SMTP account and the text of the message
// for a forgotten password, which must hold the code the app asks for.
//
//   node supabase/setup-email.mjs
//
// Reads .env: SUPABASE_URL, SUPABASE_ACCESS_TOKEN, SMTP_HOST, SMTP_PORT,
// SMTP_USER, SMTP_PASS and SMTP_FROM, the address messages come from.

import { readFileSync } from "node:fs";

const env = Object.fromEntries(
  readFileSync(new URL("../.env", import.meta.url), "utf8")
    .split(/\r?\n/)
    .map((line) => line.match(/^\s*([A-Z_]+)\s*=\s*(.*?)\s*$/))
    .filter(Boolean)
    .map(([, key, value]) => [key, value.replace(/^(["'])(.*)\1$/, "$2")]),
);
const needed = ["SUPABASE_URL", "SUPABASE_ACCESS_TOKEN", "SMTP_HOST", "SMTP_PORT", "SMTP_USER", "SMTP_PASS", "SMTP_FROM"];
const missing = needed.filter((key) => !env[key]);
if (missing.length > 0) {
  console.error(`Missing in .env: ${missing.join(", ")}`);
  process.exit(1);
}

const project = new URL(env.SUPABASE_URL).hostname.split(".")[0];
const response = await fetch(`https://api.supabase.com/v1/projects/${project}/config/auth`, {
  method: "PATCH",
  headers: { Authorization: `Bearer ${env.SUPABASE_ACCESS_TOKEN}`, "Content-Type": "application/json" },
  body: JSON.stringify({
    smtp_host: env.SMTP_HOST,
    smtp_port: env.SMTP_PORT,
    smtp_user: env.SMTP_USER,
    smtp_pass: env.SMTP_PASS,
    smtp_admin_email: env.SMTP_FROM,
    smtp_sender_name: "Wave",
    // An hour, for all users together; 2 unless it is said.
    rate_limit_email_sent: 30,
    mailer_subjects_recovery: "Mã đặt lại mật khẩu Wave",
    mailer_templates_recovery_content:
      "<h2>Đặt lại mật khẩu Wave</h2><p>Nhập mã này trong ứng dụng:</p>" +
      '<p style="font-size:24px"><b>{{ .Token }}</b></p>' +
      "<p>Mã dùng được một giờ. Nếu bạn không yêu cầu, hãy bỏ qua email này.</p>",
  }),
});
if (!response.ok) {
  console.error(`Refused: ${response.status} ${await response.text()}`);
  process.exit(1);
}
console.log("Done: forgotten passwords now get a code by e-mail.");
