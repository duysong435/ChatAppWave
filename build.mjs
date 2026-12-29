// Clears away what old builds left in target/, then runs the command given:
//
//   node build.mjs nsh run --target android
//   node build.mjs cargo test
//   node build.mjs                             only clears
//
// Cargo builds the app into a new folder when its dependencies change, and never
// deletes the one before. What was last written before Cargo.lock changed is such
// a folder. Only the app's own are deleted, not those of its dependencies: a folder
// deleted by mistake (Cargo.lock may only look newer after a checkout) costs one
// more compile of the app.
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, readdirSync, rmSync, statSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(fileURLToPath(import.meta.url));
const target = join(root, "target");

const folders = (parent) =>
  readdirSync(parent, { withFileTypes: true }).filter((entry) => entry.isDirectory()).map((entry) => join(parent, entry.name));

/** Another build may be using the folders, also one that an editor started. */
function building() {
  const windows = process.platform === "win32";
  try {
    const running = windows ? execFileSync("tasklist", ["/fo", "csv", "/nh"]) : execFileSync("ps", ["-A", "-o", "comm="]);
    return /(^|["/])(cargo|rustc)(\.exe)?("|$)/m.test(running.toString());
  } catch {
    return true;
  }
}

// The folders of builds: target/[<platform>/]<profile>/incremental/* and build/nsh-app-*/*.
function builds() {
  const profiles = folders(target).flatMap((folder) => [folder, ...folders(folder)]);
  return profiles.flatMap((profile) => {
    const incremental = join(profile, "incremental");
    const build = join(profile, "build");
    return [
      ...(existsSync(incremental) ? folders(incremental) : []),
      ...(existsSync(build) ? folders(build).filter((folder) => basename(folder).startsWith("nsh-app-")).flatMap(folders) : []),
    ];
  });
}

function measure(folder) {
  let bytes = 0;
  let written = statSync(folder).mtimeMs;
  for (const entry of readdirSync(folder, { withFileTypes: true, recursive: true })) {
    if (!entry.isFile()) continue;
    const file = statSync(join(entry.parentPath, entry.name));
    bytes += file.size;
    written = Math.max(written, file.mtimeMs);
  }
  return { bytes, written };
}

function clear() {
  if (!existsSync(target)) return;
  if (building()) {
    console.log("Another build is running: old builds stay for now.");
    return;
  }
  const changed = statSync(join(root, "Cargo.lock")).mtimeMs;
  let freed = 0;
  for (const folder of builds()) {
    try {
      const { bytes, written } = measure(folder);
      if (written >= changed) continue;
      rmSync(folder, { recursive: true });
      freed += bytes;
    } catch (error) {
      // An app that still runs keeps its file.
      console.warn(`Not deleted: ${folder} (${error.code ?? error.message})`);
    }
  }
  console.log(`Old builds deleted: ${(freed / 1e9).toFixed(1)} GB.`);
}

const [program, ...rest] = process.argv.slice(2);
if (program && !["nsh", "cargo"].includes(program)) {
  console.error("Usage: node build.mjs [nsh|cargo <arguments>]");
  process.exit(2);
}
clear();
if (program) {
  const { status, error } = spawnSync(program, rest, { stdio: "inherit" });
  if (error) console.error(`${program}: ${error.message}`);
  process.exit(status ?? 1);
}
