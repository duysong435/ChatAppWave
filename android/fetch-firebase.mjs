// Downloads Firebase Cloud Messaging with all it depends on into android/libs,
// lists the files in nsh.json, and writes the app's Firebase settings from
// google-services.json as the resources the SDK reads. Run it from the project
// after changing the version or google-services.json:
//
//   node android/fetch-firebase.mjs
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";

const ROOT = "com.google.firebase:firebase-messaging:26.0.3";
const REPOSITORIES = ["https://dl.google.com/dl/android/maven2", "https://repo1.maven.org/maven2"];
const LIBS = "android/libs";

async function download(path) {
  for (const repository of REPOSITORIES) {
    const response = await fetch(`${repository}/${path}`);
    if (response.status === 404) continue;
    if (!response.ok) throw new Error(`${response.status} ${path}`);
    const bytes = Buffer.from(await response.arrayBuffer());
    const sum = await fetch(`${repository}/${path}.sha1`);
    const expected = (await sum.text()).trim().split(/\s/)[0];
    if (!sum.ok || createHash("sha1").update(bytes).digest("hex") !== expected) {
      throw new Error(`checksum of ${path}`);
    }
    return bytes;
  }
  return null;
}

const path = (group, name, version, extension) =>
  `${group.replaceAll(".", "/")}/${name}/${version}/${name}-${version}.${extension}`;
const tag = (xml, name) => xml.match(new RegExp(`<${name}>\\s*([^<]*?)\\s*</${name}>`))?.[1];
const numbers = (version) => version.split(/[.-]/).map((part) => (/^\d+$/.test(part) ? +part : -1));
function newer(a, b) {
  const [x, y] = [numbers(a), numbers(b)];
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) > (y[i] ?? 0);
  }
  return false;
}

const poms = new Map();
async function pom(group, name, version) {
  const key = `${group}:${name}:${version}`;
  if (!poms.has(key)) {
    const xml = (await download(path(group, name, version, "pom")))?.toString().replace(/<!--[\s\S]*?-->/g, "");
    if (!xml) throw new Error(`no POM of ${key}`);
    const body = xml.replace(/<dependencyManagement>[\s\S]*?<\/dependencyManagement>/g, "").replace(/<build>[\s\S]*?<\/build>/g, "");
    const dependencies = [...body.matchAll(/<dependency>([\s\S]*?)<\/dependency>/g)].map(([, text]) => {
      const excluded = [...text.matchAll(/<exclusion>([\s\S]*?)<\/exclusion>/g)].map(([, e]) => `${tag(e, "groupId")}:${tag(e, "artifactId")}`);
      const own = text.replace(/<exclusions>[\s\S]*?<\/exclusions>/, "");
      return {
        group: tag(own, "groupId"), name: tag(own, "artifactId"),
        version: tag(own, "version")?.replace(/^\[([^,\]]+).*$/, "$1"),
        scope: tag(own, "scope") ?? "compile", optional: tag(own, "optional") === "true", excluded,
      };
    });
    poms.set(key, { packaging: tag(body, "packaging") ?? "jar", dependencies });
  }
  return poms.get(key);
}

// The highest version anybody asks for wins, as with Gradle; walked again
// until no version changes.
const chosen = new Map();
for (let changed = true; changed; ) {
  changed = false;
  const reached = new Set();
  let level = [{ coordinates: ROOT.split(":"), excluded: [] }];
  while (level.length) {
    const next = [];
    for (const { coordinates: [group, name, version], excluded } of level) {
      const id = `${group}:${name}`;
      if (!chosen.has(id) || newer(version, chosen.get(id))) {
        chosen.set(id, version);
        changed = true;
      }
      if (reached.has(id)) continue;
      reached.add(id);
      for (const d of (await pom(group, name, chosen.get(id))).dependencies) {
        const skip = d.optional || !["compile", "runtime"].includes(d.scope) || excluded.includes(`${d.group}:${d.name}`);
        if (skip) continue;
        if (!d.version || d.version.includes("$")) throw new Error(`version of ${d.group}:${d.name} in ${id}`);
        next.push({ coordinates: [d.group, d.name, d.version], excluded: [...excluded, ...d.excluded] });
      }
    }
    level = next;
  }
  for (const id of chosen.keys()) if (!reached.has(id)) chosen.delete(id);
}

// A multiplatform library comes under its own name and one name per platform,
// with the same classes: Android's is the one to take, or else the JVM's.
for (const id of [...chosen.keys()]) {
  const base = id.replace(/-(android|jvm)$/, "");
  const best = [`${base}-android`, `${base}-jvm`].find((variant) => chosen.has(variant));
  if (best && best !== id) chosen.delete(id);
}

const files = await Promise.all([...chosen].sort().map(async ([id, version]) => {
  const [group, name] = id.split(":");
  const extension = (await pom(group, name, version)).packaging === "aar" ? "aar" : "jar";
  const file = `${name}-${version}.${extension}`;
  const bytes = await download(path(group, name, version, extension));
  if (!bytes) throw new Error(`no file of ${id}:${version}`);
  return { file, bytes };
}));
mkdirSync(LIBS, { recursive: true });
for (const old of readdirSync(LIBS)) rmSync(`${LIBS}/${old}`);
for (const { file, bytes } of files) writeFileSync(`${LIBS}/${file}`, bytes);

const app = JSON.parse(readFileSync("nsh.json", "utf8"));
// The app's own (android/build-java.mjs) stay.
const own = app.android.libraries.filter((file) => !file.startsWith(`${LIBS}/`));
app.android.libraries = [...own, ...files.map(({ file }) => `${LIBS}/${file}`)];
writeFileSync("nsh.json", `${JSON.stringify(app, null, 2)}\n`);

const services = JSON.parse(readFileSync("google-services.json", "utf8"));
const client = services.client.find((c) => c.client_info.android_client_info.package_name === app.id);
if (!client) throw new Error(`google-services.json has no app ${app.id}`);
const values = {
  google_app_id: client.client_info.mobilesdk_app_id,
  gcm_defaultSenderId: services.project_info.project_number,
  google_api_key: client.api_key[0].current_key,
  project_id: services.project_info.project_id,
};
if (!existsSync("android/res/values")) mkdirSync("android/res/values", { recursive: true });
writeFileSync("android/res/values/firebase.xml", `<?xml version="1.0" encoding="utf-8"?>
<!-- Made by android/fetch-firebase.mjs from google-services.json. -->
<resources>
${Object.entries(values).map(([name, value]) => `  <string name="${name}" translatable="false">${value}</string>`).join("\n")}
</resources>
`);
console.log(`${files.length} libraries, ${(files.reduce((sum, { bytes }) => sum + bytes.length, 0) / 1e6).toFixed(1)} MB`);
