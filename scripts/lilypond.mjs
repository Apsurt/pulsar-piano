// Gets LilyPond, which draws Pulsar's sheet music, for the platform being built, as the one archive the app
// ships (src-tauri/resources/lilypond.tar.gz) and unpacks when it's first needed. Does nothing if it's there.
//
//   node scripts/lilypond.mjs [--optional]     --optional: without a connection, warn instead of failing
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const VERSION = "2.26.0";
/** LilyPond's own builds, with their SHA-256 from its GitLab package registry. */
const BUILDS = {
  "windows-x86_64": ["mingw-x86_64.zip", "14ddddc233b469ef60d4ffc1c7f35520f15ac6b58e38cab458c60bdcc3af650c"],
  "linux-x86_64": ["linux-x86_64.tar.gz", "cd8a097a9f52cb2b9f4e7914774786f203f4fc61fcd299afcbb63c23fa5c6b24"],
  "darwin-x86_64": ["darwin-x86_64.tar.gz", "6dcbca34b13ad6d4ba3606a0b48edd02688284fcd52e9c00141242df1996a148"],
  "darwin-aarch64": ["darwin-arm64.tar.gz", "18ffc454fef3753c26a015d95a3c232f89b22f052b897c046e0198740a1221be"],
};
/** Parts only its other tools use: Python scripts, Ghostscript, editor support, translations. */
const UNUSED = ["libexec", "share/man", "share/info", "share/emacs", "share/vim", "share/locale", "bin/*.py", "bin/python*", "bin/pyexpat*"];

const resources = join(dirname(dirname(fileURLToPath(import.meta.url))), "src-tauri", "resources");
const archive = join(resources, "lilypond.tar.gz");
const stamp = join(resources, "lilypond.txt");

// Tauri says what it's building for; on its own, this gets the one for this computer.
const platform = process.env.TAURI_ENV_PLATFORM ?? { win32: "windows" }[process.platform] ?? process.platform;
const arch = process.env.TAURI_ENV_ARCH ?? { x64: "x86_64", arm64: "aarch64" }[process.arch] ?? process.arch;
const target = `${platform}-${arch}`;
const wanted = `${VERSION} ${target}`;

/** Windows has two tars; only its own one opens zip files (and knows what C: is). */
const tar = process.platform === "win32" ? join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe") : "tar";

function run(...args) {
  const { status, error } = spawnSync(tar, args, { stdio: ["ignore", "ignore", "inherit"] });
  if (error || status) throw new Error(`tar ${args[0]} failed${error ? `: ${error.message}` : ""}`);
}

async function get() {
  const build = BUILDS[target];
  if (!build) {
    // The app works without it, just without sheet music.
    rmSync(archive, { force: true });
    rmSync(stamp, { force: true });
    return console.warn(`LilyPond has no build for ${target}: no sheet music there.`);
  }
  const [file, sha256] = build;
  const url = `https://gitlab.com/lilypond/lilypond/-/releases/v${VERSION}/downloads/lilypond-${VERSION}-${file}`;
  console.log(`Getting ${url}`);
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: ${response.status} ${response.statusText}`);
  const bytes = Buffer.from(await response.arrayBuffer());
  const got = createHash("sha256").update(bytes).digest("hex");
  if (got !== sha256) throw new Error(`${file} isn't the file it should be (SHA-256 ${got})`);

  const work = mkdtempSync(join(tmpdir(), "lilypond-"));
  try {
    const download = join(work, file);
    writeFileSync(download, bytes);
    run("-xf", download, "-C", work);
    const top = `lilypond-${VERSION}`;
    const packed = join(work, "packed.tar.gz");
    run("-czf", packed, ...UNUSED.map((path) => `--exclude=${top}/${path}`), "-C", work, top);
    mkdirSync(resources, { recursive: true });
    rmSync(stamp, { force: true });
    // Copied rather than moved: the temporary folder may be on another drive.
    writeFileSync(`${archive}.part`, readFileSync(packed));
    renameSync(`${archive}.part`, archive);
    writeFileSync(stamp, `${wanted}\n`);
    console.log(`LilyPond ${wanted}: ${(statSync(archive).size / 1e6).toFixed(1)} MB`);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

if (!existsSync(archive) || !existsSync(stamp) || readFileSync(stamp, "utf8").trim() !== wanted) {
  try {
    await get();
  } catch (e) {
    if (!process.argv.includes("--optional")) throw e;
    console.warn(`No LilyPond (${e.message}): sheet music won't work until this is run again.`);
  }
}
