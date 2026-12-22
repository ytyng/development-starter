#!/usr/bin/env bash
# Writes the licenses of everything development-starter ships besides its own code to
# THIRD-PARTY-NOTICES.txt. Called from `npm run notices`. Re-run it and commit the result whenever you add
# or upgrade a dependency (npm or Cargo) or change a file in static/. `--check` regenerates into a temporary
# file and fails if it differs from the committed one (the PR CI runs it), so a stale file cannot be
# merged. src-tauri/src/notices.rs has tests too.
#
# Sections:
# - JavaScript packages: taken from the actual client bundle, not from package.json. The script runs
#   `vite build` with DEVELOPMENT_STARTER_BUNDLED_MODULES_FILE set, which makes a plugin in vite.config.js
#   write the ID of every module that went into the web view bundle (the build output itself is the same
#   as `npm run build`, and it is written to build/ as usual). Every node_modules package among those IDs
#   is listed, so devDependencies that get bundled (svelte, @sveltejs/kit, ...) are included and
#   dependencies that are not bundled (@tauri-apps/plugin-opener, which only the Rust side uses) are not.
#   Module IDs that are neither our own source nor a known virtual module stop the script. Also listed:
#   tailwindcss when its CSS is in the built stylesheet (Tailwind's @import is resolved inside the CSS, so
#   it is not a module), and Vite for the helpers it injects.
#   (src/app.html links the Bootstrap Icons stylesheet from a CDN at run time; it is not in the app, so it
#   is not listed.)
# - Rust crates: cargo-about (version pinned below; configured by src-tauri/about.toml), for the
#   distributed targets only. development-starter itself (the workspace members) is dropped here. NOTICE
#   files of the crates are appended to their entry (Apache-2.0 section 4(d)).
# - Bundled native libraries: libraries that *-sys crates link statically and whose license
#   cargo-about cannot see. Every *-sys / `links` crate in the resolved graph of the distributed
#   targets must be known here, so a new one stops the script until it has been checked.
# - Windows installer (NSIS): what the NSIS installer built by @tauri-apps/cli embeds besides the
#   app (the NSIS stub and plug-ins, the nsis_tauri_utils plug-in DLL, Tauri's installer script).
#   The texts are kept per @tauri-apps/cli version, so upgrading it stops the script.
# - Other bundled assets: everything in static/ (copied into the app as is) must be known here.
#
# Every entry must have at least one non-empty license text (LICENSE* / LICENCE* / COPYING*);
# NOTICE files are appended after the license texts, and a directory with only a NOTICE fails.
#
# License texts that packages do not ship are kept in vendor-licenses/<name>@<version>/ (see
# vendor-licenses/README.md for where they came from).
set -euo pipefail

cd "$(dirname "$0")/.."

# cargo-about changes its output between versions, so the CI installs exactly this version
# (.github/workflows/release.yml reads this line)
CARGO_ABOUT_VERSION=0.9.2
TARGETS=(aarch64-apple-darwin x86_64-apple-darwin x86_64-pc-windows-msvc)

CHECK=false
case "${1:-}" in
  "") ;;
  --check) CHECK=true ;;
  *)
    echo "Usage: $0 [--check]" >&2
    exit 2
    ;;
esac

OUT="THIRD-PARTY-NOTICES.txt"

installed=$(cargo about --version 2>/dev/null || true)
if [ "$installed" != "cargo-about $CARGO_ABOUT_VERSION" ]; then
  echo "Error: cargo-about $CARGO_ABOUT_VERSION is required (found: ${installed:-none})." >&2
  echo "Run: cargo install cargo-about --version $CARGO_ABOUT_VERSION --locked --features cli" >&2
  exit 1
fi
if [ ! -x node_modules/.bin/vite ]; then
  echo "Error: node_modules is missing. Run: npm ci" >&2
  exit 1
fi

WORK=$(mktemp -d)
# Create it in the same directory. An mv from /tmp on another filesystem becomes a copy, and if
# it stops partway a broken output is left behind
TMP=$(mktemp "${OUT}.XXXXXX")
trap 'rm -rf "$WORK" "$TMP"' EXIT

DEVELOPMENT_STARTER_BUNDLED_MODULES_FILE="$WORK/modules.txt" node_modules/.bin/vite build > "$WORK/vite-build.log" 2>&1 || {
  cat "$WORK/vite-build.log" >&2
  echo "Error: vite build failed" >&2
  exit 1
}

for target in "${TARGETS[@]}"; do
  cargo metadata --manifest-path src-tauri/Cargo.toml --locked --format-version 1 \
    --filter-platform "$target" > "$WORK/metadata-$target.json"
done

# One cargo-about run per target, merged below. A single run over all the targets evaluates each
# target's cfg on the union of the graphs, and can list crates that are in no binary.
# --fail: if a crate's license cannot be identified, fail instead of skipping it with a warning
for target in "${TARGETS[@]}"; do
  cargo about generate --manifest-path src-tauri/Cargo.toml --locked --fail \
    -c src-tauri/about.toml --target "$target" --format json \
    -o "$WORK/about-$target.json" 2> "$WORK/about.log" || {
    cat "$WORK/about.log" >&2
    exit 1
  }
done

WORK="$WORK" TARGETS="${TARGETS[*]}" node - > "$TMP" <<'NODE'
const fs = require("fs");
const path = require("path");

// Paths are compared with forward slashes, also on a Windows checkout (Vite's module IDs use them)
const slash = (p) => p.replace(/\\/g, "/");
const root = slash(process.cwd());
const under = (id, dir) => id.startsWith(`${root}/${dir}/`);
const work = process.env.WORK;
const targets = process.env.TARGETS.split(" ");
const separator = "=".repeat(80);
const heading = (title) => `${"#".repeat(80)}\n# ${title}\n${"#".repeat(80)}\n`;

// License texts as shipped, with line endings and trailing spaces evened out (the files are CRLF on
// a Windows checkout, and some packages ship a BOM)
const clean = (text) =>
  text.replace(/^\uFEFF/, "").replace(/\r\n?/g, "\n").replace(/[ \t]+$/gm, "").replace(/\s+$/, "");
const read = (file) => clean(fs.readFileSync(file, "utf8"));
const fail = (message) => {
  throw new Error(message);
};

const out = [];
const print = (line = "") => out.push(line);
const entry = (license, usedBy, texts) => {
  print(separator);
  print(`License: ${license}`);
  print();
  print("Used by:");
  for (const line of usedBy) print(`  ${line}`);
  print();
  for (const text of texts) {
    print(text);
    print();
  }
};

print("THIRD-PARTY NOTICES");
print();
print("development-starter bundles the open source libraries listed below. Each entry gives");
print("the license, the packages it applies to, and the license text as shipped by the");
print("package. Generated by scripts/generate-third-party-notices.sh; do not edit by hand.");
print();

// ---------------------------------------------------------------------------------------------
// JavaScript packages
// ---------------------------------------------------------------------------------------------
print(heading("JavaScript packages (bundled into the web view)"));

const LICENSE_FILE = /^(LICEN[CS]E|COPYING)/i;
const NOTICE_FILE = /^NOTICE/i;
const filesMatching = (dir, pattern) =>
  fs
    .readdirSync(dir)
    // SPDX metadata such as LICENSE.spdx is not license text
    .filter((f) => pattern.test(f) && !/\.spdx$/i.test(f) && fs.statSync(path.join(dir, f)).isFile())
    .sort()
    .map((f) => path.join(dir, f));
// The license texts in dir, then the NOTICE files of dir and noticeDirs. Fails unless there is at
// least one license file and every license file has text. Several files are headed by their names
const licenseTexts = (dir, who, noticeDirs = []) => {
  const licenses = filesMatching(dir, LICENSE_FILE);
  if (licenses.length === 0) fail(`${who}: no license file (LICENSE / LICENCE / COPYING) in ${dir}`);
  const files = [...licenses, ...[dir, ...noticeDirs].flatMap((d) => filesMatching(d, NOTICE_FILE))];
  return files.map((f) => {
    const text = read(f);
    if (!text) fail(`${who}: ${f} is empty`);
    return (files.length > 1 ? `--- ${path.basename(f)} ---\n` : "") + text;
  });
};
const repositoryOf = (manifest) =>
  typeof manifest.repository === "string" ? manifest.repository : manifest.repository?.url;

const packages = new Map(); // "name@version" -> { name, version, dir, manifest, extra: [] }
const addPackage = (dir) => {
  const manifest = JSON.parse(fs.readFileSync(path.join(dir, "package.json"), "utf8"));
  const key = `${manifest.name}@${manifest.version}`;
  if (!packages.has(key)) packages.set(key, { name: manifest.name, version: manifest.version, dir, manifest, extra: [] });
  return packages.get(key);
};
const resolvePackage = (name) => fs.realpathSync(path.join(root, "node_modules", name));

const viteHelpers = new Set();
let modernNormalize = false;
const ids = fs
  .readFileSync(path.join(work, "modules.txt"), "utf8")
  .split("\n")
  .filter(Boolean)
  // Rollup marks virtual modules with a leading NUL; queries (?commonjs-module) do not change the file
  .map((id) => slash(id.replace(/^\0/, "").replace(/\?.*$/, "")));
if (ids.length === 0) fail("the vite build listed no modules");
for (const id of new Set(ids)) {
  const nodeModules = id.lastIndexOf("/node_modules/");
  if (nodeModules >= 0) {
    // The package root is the directory right under the last node_modules/
    const rest = id.slice(nodeModules + "/node_modules/".length).split("/");
    const name = rest[0].startsWith("@") ? `${rest[0]}/${rest[1]}` : rest[0];
    addPackage(id.slice(0, nodeModules + "/node_modules/".length) + name);
    continue;
  }
  if (under(id, "src")) continue; // our own code
  // Code SvelteKit generates for the app (routes, client manifest) from its own templates
  if (under(id, ".svelte-kit/generated") || id.startsWith("virtual:__sveltekit/")) {
    addPackage(resolvePackage("@sveltejs/kit"));
    continue;
  }
  // Helpers Vite injects into the bundle: the preload helper / polyfill (Vite's own code) and the
  // CommonJS interop helpers (from @rollup/plugin-commonjs, which Vite bundles)
  if (["vite/preload-helper.js", "vite/modulepreload-polyfill.js", "commonjsHelpers.js"].includes(id)) {
    viteHelpers.add(id);
    continue;
  }
  fail(`unknown module in the client bundle: ${id} (decide whose code it is, then handle it here)`);
}

// Tailwind's preflight and utilities end up in the stylesheet. Check that the CSS really carries
// Tailwind and that its version is the one installed
const cssDir = path.join(root, "build/_app/immutable/assets");
const css = fs.existsSync(cssDir)
  ? fs.readdirSync(cssDir).filter((f) => f.endsWith(".css")).map((f) => fs.readFileSync(path.join(cssDir, f), "utf8")).join("\n")
  : "";
const tailwind = css.match(/\/\*! tailwindcss v([0-9][^ ]*) \| MIT License/);
if (tailwind) {
  const pkg = addPackage(resolvePackage("tailwindcss"));
  if (pkg.version !== tailwind[1]) fail(`the CSS has tailwindcss ${tailwind[1]}, but ${pkg.version} is installed`);
  // Tailwind's Preflight (in the same stylesheet) is built on modern-normalize, whose license tailwindcss does
  // not ship. The text is upstream's at v3.0.1 (vendor-licenses/README.md); it is printed after the npm entries
  modernNormalize = true;
}

if (viteHelpers.size > 0) {
  // Vite's LICENSE.md is Vite's own license followed by the licenses of every package bundled into
  // Vite. Only Vite's own part and, for the CommonJS helpers, @rollup/plugin-commonjs are in our bundle
  const vite = addPackage(resolvePackage("vite"));
  const license = read(path.join(vite.dir, "LICENSE.md"));
  const own = license.split("\n# Licenses of bundled dependencies")[0];
  if (own === license) fail("vite's LICENSE.md no longer has the 'Licenses of bundled dependencies' heading");
  vite.texts = [own];
  if (viteHelpers.has("commonjsHelpers.js")) {
    const section = license
      .split(/\n-{20,}\n/)
      .find((part) => /^## .*@rollup\/plugin-commonjs/m.test(part));
    if (!section) fail("vite's LICENSE.md has no section for @rollup/plugin-commonjs");
    vite.texts.push(section.trim());
  }
}

for (const pkg of [...packages.values()].sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version))) {
  const license = pkg.manifest.license || fail(`${pkg.name} ${pkg.version} has no license in its package.json`);
  const repo = repositoryOf(pkg.manifest);
  let texts = pkg.texts;
  if (!texts) {
    const who = `${pkg.name} ${pkg.version}`;
    if (filesMatching(pkg.dir, LICENSE_FILE).length > 0) {
      texts = licenseTexts(pkg.dir, who);
    } else {
      // Packages that do not ship their license text: the text is copied from the upstream source of
      // that version into vendor-licenses/ (see vendor-licenses/README.md)
      const vendored = path.join(root, "vendor-licenses", `${pkg.name}@${pkg.version}`);
      if (!fs.existsSync(vendored)) {
        fail(`${who} ships no license file; copy the text of this version into vendor-licenses/${pkg.name}@${pkg.version}/`);
      }
      texts = licenseTexts(vendored, who, [pkg.dir]);
    }
  }
  entry(license, [`${pkg.name} ${pkg.version}${repo ? ` (${repo})` : ""}`], texts);
}
if (modernNormalize) {
  // Its own section: the JavaScript packages section lists only packages that are in package-lock.json
  print(heading("Code inside the JavaScript packages above (whose license the package does not ship)"));
  entry(
    "MIT",
    ["modern-normalize, the base of Tailwind's Preflight in the stylesheet (https://github.com/sindresorhus/modern-normalize; text of 3.0.1)"],
    licenseTexts(path.join(root, "vendor-licenses", "modern-normalize@3.0.1"), "modern-normalize"),
  );
}

// ---------------------------------------------------------------------------------------------
// Vendored source code (copied into our sources and compiled into the binary)
// ---------------------------------------------------------------------------------------------
print(heading("Vendored source code (adapted into the app's own sources)"));
entry(
  "MIT",
  ["src-tauri/src/quit.rs, adapted from cyberneura/stashling's src-tauri/src/quit.rs at 33242d9 (https://github.com/cyberneura/stashling)"],
  licenseTexts(path.join(root, "vendor-licenses", "stashling@33242d9"), "stashling"),
);

// ---------------------------------------------------------------------------------------------
// Rust crates
// ---------------------------------------------------------------------------------------------
print(heading("Rust crates (compiled into the binary)"));

const metadata = targets.map((t) => JSON.parse(fs.readFileSync(path.join(work, `metadata-${t}.json`), "utf8")));
const ownCrates = new Set(
  metadata.flatMap((m) => m.workspace_members.map((id) => m.packages.find((p) => p.id === id).name)),
);
const packageDirs = new Map(); // "name version" -> crate source directory
for (const m of metadata) for (const p of m.packages) packageDirs.set(`${p.name} ${p.version}`, path.dirname(p.manifest_path));

// One entry per license text, as cargo-about gives it (crates that ship the same text share an
// entry), merged over the per-target runs
const merged = new Map(); // license name + text -> { license, crates: Map("name version" -> crate) }
for (const t of targets) {
  const about = JSON.parse(fs.readFileSync(path.join(work, `about-${t}.json`), "utf8"));
  for (const license of about.licenses) {
    const key = `${license.name}\n${license.text}`;
    if (!merged.has(key)) merged.set(key, { license, crates: new Map() });
    for (const { crate } of license.used_by) {
      if (!ownCrates.has(crate.name)) merged.get(key).crates.set(`${crate.name} ${crate.version}`, crate);
    }
  }
}
const rustEntries = [...merged.values()]
  .map(({ license, crates }) => ({
    license,
    crates: [...crates.values()].sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version)),
  }))
  .filter((e) => e.crates.length > 0)
  .sort(
    (a, b) =>
      a.license.name.localeCompare(b.license.name) ||
      `${a.crates[0].name} ${a.crates[0].version}`.localeCompare(`${b.crates[0].name} ${b.crates[0].version}`) ||
      a.license.text.localeCompare(b.license.text),
  );
for (const { license, crates } of rustEntries) {
  const texts = [clean(license.text)];
  if (!texts[0]) fail(`cargo-about gave an empty ${license.name} text for ${crates.map((c) => c.name).join(", ")}`);
  for (const c of crates) {
    const dir = packageDirs.get(`${c.name} ${c.version}`) || fail(`${c.name} ${c.version} is not in cargo metadata`);
    for (const f of fs.readdirSync(dir).filter((f) => /^NOTICE/i.test(f)).sort()) {
      texts.push(`NOTICE (${c.name} ${c.version}):\n${read(path.join(dir, f))}`);
    }
  }
  entry(
    license.name,
    crates.map((c) => `${c.name} ${c.version}${c.repository ? ` (${c.repository})` : ""}`),
    texts,
  );
}

// ---------------------------------------------------------------------------------------------
// Native libraries linked by *-sys crates
// ---------------------------------------------------------------------------------------------
// Every *-sys / `links` crate reachable through normal dependencies on a distributed target. null:
// checked, it binds a library of the OS (or builds only code under the crate's own license) and
// bundles nothing. Otherwise: the library it links statically and where its license text is.
const NATIVE = {
  "core-foundation-sys": null, // macOS CoreFoundation
  "dirs-sys": null, // OS APIs for the user directories
  "objc2-exception-helper": null, // compiles its own src/try_catch.m (the crate's license)
  "security-framework-sys": null, // macOS Security.framework (native TLS for the updater)
  "system-configuration-sys": null, // macOS SystemConfiguration.framework (system proxy for the updater)
  tauri: null, // `links` only passes permission metadata between crates
  "tauri-plugin-autostart": null,
  "tauri-plugin-dialog": null,
  "tauri-plugin-fs": null,
  "tauri-plugin-global-shortcut": null,
  "tauri-plugin-opener": null,
  "tauri-plugin-process": null,
  "tauri-plugin-updater": null,
  "windows-sys": null, // Windows API bindings (import libraries from windows-targets)
  // Links Microsoft's WebView2LoaderStatic.lib (from the WebView2 SDK NuGet package) into the
  // Windows binary (`link(name = "WebView2LoaderStatic", kind = "static")` on msvc)
  "webview2-com-sys": {
    library: "WebView2LoaderStatic.lib (Microsoft WebView2 SDK, NuGet Microsoft.Web.WebView2 1.0.3800.47)",
    license: "BSD-3-Clause",
  },
};
const linked = new Map(); // "name version" -> package
for (const m of metadata) {
  const byId = new Map(m.packages.map((p) => [p.id, p]));
  const nodes = new Map(m.resolve.nodes.map((n) => [n.id, n]));
  const stack = [m.resolve.root];
  const seen = new Set();
  while (stack.length) {
    const id = stack.pop();
    if (seen.has(id)) continue;
    seen.add(id);
    const p = byId.get(id);
    if (!ownCrates.has(p.name) && (p.links || /-(sys|src)$/.test(p.name))) linked.set(`${p.name} ${p.version}`, p);
    for (const dep of nodes.get(id).deps) {
      if (dep.dep_kinds.some((k) => k.kind === null)) stack.push(dep.pkg);
    }
  }
}
const nativeEntries = [];
for (const p of [...linked.values()].sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version))) {
  if (!(p.name in NATIVE)) {
    fail(`${p.name} ${p.version} may bundle a native library; check it and add it to NATIVE in this script`);
  }
  const native = NATIVE[p.name];
  if (native) nativeEntries.push({ p, native });
}
if (nativeEntries.length > 0) {
  print(heading("Bundled native libraries (linked statically by the crates above)"));
  for (const { p, native } of nativeEntries) {
    const vendored = path.join(root, "vendor-licenses", `${p.name}@${p.version}`);
    if (!fs.existsSync(vendored)) {
      fail(`${p.name} ${p.version}: copy the license of the library it links into vendor-licenses/${p.name}@${p.version}/`);
    }
    entry(native.license, [`${native.library} (linked by ${p.name} ${p.version})`], licenseTexts(vendored, p.name));
  }
}

// ---------------------------------------------------------------------------------------------
// Windows installer (NSIS)
// ---------------------------------------------------------------------------------------------
// tauri-bundler (inside @tauri-apps/cli) builds the setup.exe with a pinned NSIS and its own plug-in
// DLL; both end up in the installer, not in the app. What a tauri-cli version embeds is read from
// crates/tauri-bundler/src/bundle/windows/nsis/ (mod.rs, installer.nsi, includes/) at its tag (see
// vendor-licenses/README.md). The WebView2 bootstrapper is downloaded at install time
// (webviewInstallMode defaults to downloadBootstrapper), so it is not embedded
print(heading("Windows installer (NSIS, built by @tauri-apps/cli)"));
{
  // embedBootstrapper, offlineInstaller and fixedRuntime put Microsoft's WebView2 bootstrapper or
  // runtime into the installer, whose terms this section does not cover. downloadBootstrapper
  // (the default) and skip embed nothing. tauri.windows.conf.json overrides tauri.conf.json, so
  // the mode that counts is the last one set
  let mode;
  let modeFile;
  for (const file of ["tauri.conf.json", "tauri.windows.conf.json"]) {
    const conf = path.join(root, "src-tauri", file);
    if (!fs.existsSync(conf)) continue;
    const set = JSON.parse(fs.readFileSync(conf, "utf8")).bundle?.windows?.webviewInstallMode;
    if (set !== undefined) {
      mode = set;
      modeFile = file;
    }
  }
  if (mode !== undefined && !["downloadBootstrapper", "skip"].includes(mode?.type)) {
    fail(`src-tauri/${modeFile} sets bundle.windows.webviewInstallMode to ${JSON.stringify(mode)}; the installer then embeds WebView2 files, add their license to this section`);
  }
  // The release builds with `npx tauri build` after `npm ci`, so the version is package-lock.json's
  const lock = JSON.parse(fs.readFileSync(path.join(root, "package-lock.json"), "utf8"));
  const cli = lock.packages?.["node_modules/@tauri-apps/cli"]?.version;
  if (!cli) fail("package-lock.json has no node_modules/@tauri-apps/cli");
  const TAURI_CLI = "2.13.1";
  if (cli !== TAURI_CLI) {
    fail(`@tauri-apps/cli is ${cli}; check what its NSIS installer embeds, take the texts into vendor-licenses/tauri-cli@${cli}-nsis/ and update this section`);
  }
  const dir = path.join(root, "vendor-licenses", `tauri-cli@${TAURI_CLI}-nsis`);
  const via = `in the Windows installer, via @tauri-apps/cli ${TAURI_CLI}`;
  const INSTALLER = [
    [
      "Zlib AND bzip2-1.0.6 AND CPL-1.0 (NSIS; the LZMA module is CPL-1.0 with an exception for the installers it builds)",
      `NSIS 3.13: the installer stub, the LZMA decompressor, Modern UI 2 and the System / nsDialogs / NSISdl plug-ins, ${via} (https://nsis.sourceforge.io/)`,
      "nsis-3.13",
    ],
    [
      "MIT OR Apache-2.0",
      `tauri-bundler 2.11.1: the installer script (installer.nsi and the .nsh files it includes), ${via} (https://github.com/tauri-apps/tauri)`,
      "tauri-bundler-2.11.1",
    ],
    [
      "MIT OR Apache-2.0",
      `nsis_tauri_utils 0.6.1: the nsis_tauri_utils.dll plug-in, ${via} (https://github.com/tauri-apps/nsis-tauri-utils)`,
      "nsis_tauri_utils-0.6.1",
    ],
    [
      "MIT OR Apache-2.0",
      "nsis-plugin 0.1.2, compiled into nsis_tauri_utils.dll (https://github.com/idleberg/nsis-plugin)",
      "nsis-plugin-0.1.2",
    ],
    [
      "MIT OR Apache-2.0",
      "semver 1.0.28, compiled into nsis_tauri_utils.dll (https://github.com/dtolnay/semver)",
      "semver-1.0.28",
    ],
    [
      "MIT OR Apache-2.0",
      "windows-sys 0.61.2 and windows-link 0.2.1, compiled into nsis_tauri_utils.dll (https://github.com/microsoft/windows-rs; text of windows-sys 0.61.2, the same as windows-link's)",
      "windows-sys-0.61.2",
    ],
  ];
  for (const [license, usedBy, sub] of INSTALLER) entry(license, [usedBy], licenseTexts(path.join(dir, sub), sub));
}

// ---------------------------------------------------------------------------------------------
// static/ (copied into the app as is)
// ---------------------------------------------------------------------------------------------
// Only our own files are there now, so there is no "Other bundled assets" section. A third-party file
// stops the script until its license is added here (in an "Other bundled assets" section) or it is
// added to OWN_STATIC because it is ours.
const OWN_STATIC = new Set(["favicon.png"]); // the app icon
const walk = (dir) =>
  fs.readdirSync(path.join(root, "static", dir)).sort().flatMap((f) => {
    const rel = dir ? `${dir}/${f}` : f;
    return fs.statSync(path.join(root, "static", rel)).isDirectory() ? walk(rel) : [rel];
  });
for (const f of walk("")) {
  if (!OWN_STATIC.has(f)) {
    fail(`static/${f} is shipped in the app; add its license to this script (or to OWN_STATIC if it is ours)`);
  }
}

process.stdout.write(out.join("\n").replace(/\n+$/, "") + "\n");
NODE

if $CHECK; then
  # The generated file has LF line endings; a Windows checkout (core.autocrlf) may have CRLF
  if ! tr -d '\r' < "$OUT" | cmp -s "$TMP" -; then
    tr -d '\r' < "$OUT" | diff -u - "$TMP" | head -50 >&2 || true
    echo "Error: $OUT is out of date. Run: npm run notices (and commit the result)" >&2
    exit 1
  fi
  echo "$OUT is up to date"
  exit 0
fi

mv "$TMP" "$OUT"
# mktemp creates the file readable by the owner only
chmod 644 "$OUT"
echo "Wrote $OUT ($(wc -l < "$OUT" | tr -d ' ') lines)"
