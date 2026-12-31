// Compiles android/java into android/chatwave.jar, which nsh.json lists: NSH
// packages libraries, not Java sources. Run it from the project after changing
// them; it needs a JDK and the Android SDK:
//
//   node android/build-java.mjs
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { delimiter, join, resolve } from "node:path";

const windows = process.platform === "win32";
const sdk = process.env.ANDROID_HOME ??
  join(homedir(), windows ? "AppData/Local/Android/Sdk" : process.platform === "darwin" ? "Library/Android/sdk" : "Android/Sdk");
const platform = readdirSync(join(sdk, "platforms")).filter((name) => /^android-\d+$/.test(name))
  .sort((a, b) => a.slice(8) - b.slice(8)).at(-1);
if (!platform) throw new Error("no Android platform is installed");

// Not every JDK puts all its tools on the path.
const home = process.env.JAVA_HOME ||
  spawnSync("java", ["-XshowSettings:properties", "-version"], { encoding: "utf8" }).stderr?.match(/java\.home = (.*)/)?.[1].trim();
if (!home) throw new Error("no JDK found: set JAVA_HOME");
const tool = (name) => join(home, "bin", name);

// NSH's own Java, for its view: compiled against only, as its packages have it already.
const version = readFileSync("Cargo.toml", "utf8").match(/nsh-platform-android = \{ version = "=([^"]+)"/)[1];
const registry = join(process.env.CARGO_HOME ?? join(homedir(), ".cargo"), "registry/src");
const nsh = readdirSync(registry).map((index) => join(registry, index, `nsh-platform-android-${version}`, "java")).find(existsSync);
if (!nsh) throw new Error(`nsh-platform-android ${version} is not downloaded: run cargo fetch`);

const work = mkdtempSync(join(tmpdir(), "chatwave-java-"));
try {
  const libraries = readdirSync("android/libs").map((name) => {
    const file = resolve("android/libs", name);
    if (!name.endsWith(".aar")) return file;
    const folder = mkdtempSync(join(work, "aar-"));
    execFileSync(tool("jar"), ["xf", file, "classes.jar"], { cwd: folder });
    return join(folder, "classes.jar");
  });
  const sources = readdirSync("android/java", { recursive: true }).filter((name) => name.endsWith(".java"))
    .map((name) => join("android/java", name)).sort();
  const classpath = [join(sdk, "platforms", platform, "android.jar"), ...libraries].join(delimiter);
  const classes = join(work, "classes");
  execFileSync(tool("javac"), ["-encoding", "UTF-8", "-source", "11", "-target", "11", "-Xlint:-options", "-implicit:none", "-sourcepath", nsh, "-d", classes, "-cp", classpath, ...sources], { stdio: "inherit" });
  // Without dates, the same sources make the same file.
  execFileSync(tool("jar"), ["--create", "--file", "android/chatwave.jar", "--no-manifest", "--date=2020-01-01T00:00:00Z", "-C", classes, "."], { stdio: "inherit" });
  console.log(`android/chatwave.jar from ${sources.length} files, for ${platform}`);
} finally {
  rmSync(work, { recursive: true });
}
