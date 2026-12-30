// Puts the pictures of Wave's own packs, supabase/stickers/*.webp, where the
// app fetches them: the bucket `stickers`, under their name. Run it after the
// migration that names them, and again when there are new ones.
//
//   node supabase/setup-stickers.mjs --check   only says what is missing there
//   node supabase/setup-stickers.mjs
//
// Reads .env: SUPABASE_URL and SUPABASE_ACCESS_TOKEN. The key that may write to
// the bucket is asked for with them, and neither kept nor shown.

import { readFileSync, readdirSync } from "node:fs";

const env = Object.fromEntries(
  readFileSync(new URL("../.env", import.meta.url), "utf8")
    .split(/\r?\n/)
    .map((line) => line.match(/^\s*([A-Z_]+)\s*=\s*(.*?)\s*$/))
    .filter(Boolean)
    .map(([, key, value]) => [key, value.replace(/^(["'])(.*)\1$/, "$2")]),
);
const lacking = ["SUPABASE_URL", "SUPABASE_ACCESS_TOKEN"].filter((key) => !env[key]);
if (lacking.length > 0) {
  console.error(`Missing in .env: ${lacking.join(", ")}`);
  process.exit(1);
}

const server = new URL(env.SUPABASE_URL).origin;
const folder = new URL("./stickers/", import.meta.url);
const names = readdirSync(folder)
  .filter((file) => file.endsWith(".webp"))
  .map((file) => file.slice(0, -".webp".length));

/** As `fetch`, and again when the connection fails: there are hundreds. */
async function request(url, options) {
  for (let tries = 1; ; tries++) {
    try {
      return await fetch(url, options);
    } catch (error) {
      if (tries === 6) throw error;
      await new Promise((done) => setTimeout(done, tries * 1000));
    }
  }
}

/** Does `work` for each of `items`, 8 at a time. */
async function each(items, work) {
  const left = [...items];
  await Promise.all(
    Array.from({ length: 8 }, async () => {
      while (left.length > 0) await work(left.pop());
    }),
  );
}

async function missing() {
  const absent = [];
  await each(names, async (name) => {
    // Not what a cache on the way remembers.
    const url = `${server}/storage/v1/object/public/stickers/${name}?check=${Date.now()}`;
    const response = await request(url, { method: "HEAD" });
    if (!response.ok) absent.push(name);
  });
  return absent.sort();
}

if (process.argv.includes("--check")) {
  const absent = await missing();
  console.log(absent.length === 0 ? `All ${names.length} pictures are there.` : `Missing: ${absent.join(", ")}`);
  process.exit(absent.length === 0 ? 0 : 1);
}

const project = new URL(server).hostname.split(".")[0];
const answer = await request(`https://api.supabase.com/v1/projects/${project}/api-keys?reveal=true`, {
  headers: { Authorization: `Bearer ${env.SUPABASE_ACCESS_TOKEN}` },
});
if (!answer.ok) {
  console.error(`The keys of the project were refused: ${answer.status}`);
  process.exit(1);
}
const keys = await answer.json();
const key = (keys.find((key) => key.type === "secret") ?? keys.find((key) => key.name === "service_role"))?.api_key;
if (!key) {
  console.error("The project has no secret key.");
  process.exit(1);
}
// A secret key is no token: only the older kind goes in both.
const headers = key.startsWith("sb_") ? { apikey: key } : { apikey: key, Authorization: `Bearer ${key}` };

const failed = [];
await each(names, async (name) => {
  const response = await request(`${server}/storage/v1/object/stickers/${name}`, {
    method: "POST",
    // They never change under their name.
    headers: { ...headers, "Content-Type": "image/webp", "Cache-Control": "max-age=31536000", "x-upsert": "true" },
    body: readFileSync(new URL(`${name}.webp`, folder)),
  });
  if (!response.ok) failed.push(`${name}: ${response.status} ${await response.text()}`);
});
const absent = failed.length > 0 ? [] : await missing();
if (failed.length > 0 || absent.length > 0) {
  console.error(failed.length > 0 ? failed.join("\n") : `Missing: ${absent.join(", ")}`);
  process.exit(1);
}
console.log(`Done: ${names.length} pictures are there.`);
