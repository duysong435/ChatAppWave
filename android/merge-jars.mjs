// Puts the plain jars of android/libs in one, java-libraries.jar. NSH hands every
// library to d8 by its full path, on one command line, and Windows takes no more
// than 8191 characters: `nsh run --target android` failed with "The command line
// is too long". The .aar files stay as they are: they hold resources and manifests.
//
// android/fetch-firebase.mjs does this after a download. By itself:
//
//   node android/merge-jars.mjs
import { readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const LIBS = "android/libs";
const MERGED = "java-libraries.jar";

/** The files in a zip, still compressed: nothing is unpacked, as two classes may
 * differ only in case, which Windows' disks do not tell apart. */
function entries(file) {
  const zip = readFileSync(file);
  const end = zip.lastIndexOf(Buffer.from("PK\x05\x06", "latin1"));
  if (end < 0) throw new Error(`${file} is not a zip`);
  let at = zip.readUInt32LE(end + 16);
  return Array.from({ length: zip.readUInt16LE(end + 10) }, () => {
    if (zip.readUInt32LE(at) !== 0x02014b50) throw new Error(`${file}: broken directory`);
    const [nameLength, extra, comment] = [28, 30, 32].map((offset) => zip.readUInt16LE(at + offset));
    const local = zip.readUInt32LE(at + 42);
    const start = local + 30 + zip.readUInt16LE(local + 26) + zip.readUInt16LE(local + 28);
    const entry = {
      name: zip.toString("utf8", at + 46, at + 46 + nameLength),
      method: zip.readUInt16LE(at + 10),
      crc: zip.readUInt32LE(at + 16),
      size: zip.readUInt32LE(at + 24),
      data: zip.subarray(start, start + zip.readUInt32LE(at + 20)),
    };
    at += 46 + nameLength + extra + comment;
    return entry;
  });
}

// Without dates, the same jars make the same file.
function zip(files) {
  const parts = [];
  const directory = [];
  let offset = 0;
  for (const { name, method, crc, size, data } of files) {
    const bytes = Buffer.from(name);
    const common = Buffer.alloc(26);
    common.writeUInt16LE(20, 0);
    common.writeUInt16LE(0x0800, 2); // names in UTF-8
    common.writeUInt16LE(method, 4);
    common.writeUInt16LE(0x21, 8); // 1980-01-01
    common.writeUInt32LE(crc, 10);
    common.writeUInt32LE(data.length, 14);
    common.writeUInt32LE(size, 18);
    common.writeUInt16LE(bytes.length, 22);
    parts.push(Buffer.from("PK\x03\x04", "latin1"), common, bytes, data);
    const rest = Buffer.alloc(14);
    rest.writeUInt32LE(offset, 10);
    directory.push(Buffer.from("PK\x01\x02\x14\x00", "latin1"), common, rest.subarray(0, 14), bytes);
    offset += 30 + bytes.length + data.length;
  }
  const listed = Buffer.concat(directory);
  const end = Buffer.alloc(22);
  end.write("PK\x05\x06", "latin1");
  end.writeUInt16LE(files.length, 8);
  end.writeUInt16LE(files.length, 10);
  end.writeUInt32LE(listed.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...parts, listed, end]);
}

/** Merges the jars and lists what android/libs then holds, for nsh.json. */
export function mergeJars() {
  const jars = readdirSync(LIBS).filter((name) => name.endsWith(".jar")).sort();
  if (jars.length > 1) {
    const files = new Map();
    for (const jar of jars) {
      for (const entry of entries(`${LIBS}/${jar}`)) {
        // Android reads neither manifests nor classes for newer Javas.
        if (entry.name.endsWith("/") || entry.name === "META-INF/MANIFEST.MF" || entry.name.startsWith("META-INF/versions/")) continue;
        if (files.has(entry.name)) throw new Error(`${entry.name} is in ${jar} and in another jar`);
        files.set(entry.name, entry);
      }
    }
    if (files.size > 0xffff) throw new Error(`${files.size} files are too many for one plain zip`);
    const merged = zip([...files.values()].sort((a, b) => (a.name < b.name ? -1 : 1)));
    for (const jar of jars) rmSync(`${LIBS}/${jar}`);
    writeFileSync(`${LIBS}/${MERGED}`, merged);
  }
  return readdirSync(LIBS).sort().map((name) => `${LIBS}/${name}`);
}

/** Puts the libraries in nsh.json; the app's own (android/build-java.mjs) stay. */
export function list(libraries) {
  const text = readFileSync("nsh.json", "utf8");
  const own = JSON.parse(text).android.libraries.filter((file) => !file.startsWith(`${LIBS}/`));
  const lines = [...own, ...libraries].map((file) => `      ${JSON.stringify(file)}`).join(",\n");
  const next = text.replace(/("libraries": \[)[^\]]*\]/, () => `"libraries": [\n${lines}\n    ]`);
  JSON.parse(next);
  writeFileSync("nsh.json", next);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const libraries = mergeJars();
  list(libraries);
  console.log(`${libraries.length} libraries in ${LIBS}`);
}
