// Checks that each window's capability (src-tauri/capabilities/*.json) allows exactly the app commands
// that the window's page invokes, and that build.rs's APP_COMMANDS matches generate_handler! in lib.rs.
//
// build.rs declares the app manifest, so an app command that the capability does not allow is denied
// by the ACL and that window's feature silently breaks. Allowing commands a page does not use defeats
// the point of one capability per window. Neither shows up without running the real app, so the
// invokes are collected from the pages' sources. (Adapted from cyberneura/flashcap's test.)
import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join, posix } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
// Paths inside the repository use "/" on every OS (the CI also runs on Windows)
const read = (path: string) => readFileSync(join(ROOT, path), "utf8");

// Window label -> the page it opens. main is in tauri.conf.json; settings / about / licenses are the
// AppWindow constants in lib.rs. When adding a window, add it here too.
const WINDOW_PAGES: Record<string, string> = {
  main: "src/routes/+page.svelte",
  settings: "src/routes/settings/+page.svelte",
  about: "src/routes/about/+page.svelte",
  licenses: "src/routes/licenses/+page.svelte",
};
// Loaded with every page
const LAYOUT = "src/routes/+layout.svelte";

// invokes that pass the command name in a variable. The name cannot be read from the source, so the
// possible values are listed here (with the number of such call sites, so that a new one fails).
const DYNAMIC_INVOKES: Record<string, { sites: number; commands: string[] }> = {
  // COMMANDS in perform(name, project)
  "src/routes/+page.svelte": {
    sites: 1,
    commands: [
      "open_orca",
      "open_vscode",
      "open_astragal",
      "open_dagscape",
      "open_beckwell",
      "open_claude_desktop",
      "open_codex",
      "open_github",
      "open_github_prs",
    ],
  },
  // apply(command, args), toggle(input, command, key) and applyUserConfig(command, args)
  "src/routes/settings/+page.svelte": {
    sites: 2,
    commands: [
      "get_settings",
      "set_hotkey",
      "set_show_window_on_launch",
      "set_launch_at_login",
      "get_user_config",
      "set_action_in_menu",
    ],
  },
};

/** Resolves `$lib/...` and relative imports to existing files (packages are ignored) */
function resolveImport(from: string, spec: string): string | null {
  let base: string;
  if (spec.startsWith("$lib/")) base = posix.join("src/lib", spec.slice("$lib/".length));
  else if (spec.startsWith(".")) base = posix.join(posix.dirname(from), spec);
  else return null;
  for (const candidate of [base, `${base}.ts`, `${base}.svelte`]) {
    if (/\.(ts|svelte)$/.test(candidate) && existsSync(join(ROOT, candidate))) return candidate;
  }
  return null;
}

/** The page, the layout and every module under src reachable from them */
function moduleGraph(entry: string): string[] {
  const seen = new Set<string>();
  const queue = [entry, LAYOUT].filter((f) => existsSync(join(ROOT, f)));
  while (queue.length > 0) {
    const file = queue.pop()!;
    if (seen.has(file)) continue;
    seen.add(file);
    for (const m of read(file).matchAll(/\bfrom\s+["']([^"']+)["']|\bimport\s+["']([^"']+)["']/g)) {
      const resolved = resolveImport(file, m[1] ?? m[2]);
      if (resolved) queue.push(resolved);
    }
  }
  return [...seen].sort();
}

/** The commands a file invokes: literals as written, variables from DYNAMIC_INVOKES */
function invokedCommands(file: string): Set<string> {
  const commands = new Set<string>();
  let dynamicSites = 0;
  for (const m of read(file).matchAll(/\binvoke\s*(?:<[^>]*>)?\s*\(\s*([^,)]*)/g)) {
    const literal = /^["']([a-z_]+)["']$/.exec(m[1].trim());
    if (literal) commands.add(literal[1]);
    else dynamicSites++;
  }
  const dynamic = DYNAMIC_INVOKES[file];
  assert.equal(
    dynamicSites,
    dynamic?.sites ?? 0,
    `${file}: the number of invokes with the command name in a variable does not match DYNAMIC_INVOKES (list the possible values)`,
  );
  for (const command of dynamic?.commands ?? []) commands.add(command);
  return commands;
}

function appCommands(): string[] {
  const body = /const APP_COMMANDS: &\[&str\] = &\[([\s\S]*?)\];/.exec(read("src-tauri/build.rs"));
  assert.ok(body, "build.rs has no APP_COMMANDS");
  return [...body[1].matchAll(/"([a-z_]+)"/g)].map((m) => m[1]);
}

test("APP_COMMANDS in build.rs lists exactly the commands of generate_handler!", () => {
  const body = /generate_handler!\[([\s\S]*?)\]/.exec(read("src-tauri/src/lib.rs"));
  assert.ok(body, "lib.rs has no generate_handler!");
  const handlers = body[1]
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean)
    .map((path) => path.split("::").pop()!);
  // A command missing from APP_COMMANDS cannot be called from any window
  assert.deepEqual([...appCommands()].sort(), [...handlers].sort());
});

test("each window's capability allows exactly the app commands its page invokes", () => {
  const commands = new Set(appCommands());
  // A page left out of WINDOW_PAGES would not be checked
  const pages = readdirSync(join(ROOT, "src/routes"), { recursive: true })
    .map((p) => String(p).replaceAll("\\", "/"))
    .filter((p) => p.endsWith("+page.svelte"))
    .map((p) => posix.join("src/routes", p))
    .sort();
  assert.deepEqual(pages, Object.values(WINDOW_PAGES).sort(), "the pages in src/routes do not match WINDOW_PAGES");

  const dir = "src-tauri/capabilities";
  const covered = new Set<string>();
  for (const name of readdirSync(join(ROOT, dir)).filter((f) => f.endsWith(".json")).sort()) {
    const capability = JSON.parse(read(posix.join(dir, name))) as {
      windows: string[];
      permissions: (string | { identifier: string })[];
    };
    // Plugin and core permissions are "<plugin>:<name>"; the app's own are "allow-<kebab-case>"
    const allowed = new Set<string>();
    for (const permission of capability.permissions) {
      const id = typeof permission === "string" ? permission : permission.identifier;
      if (id.includes(":")) continue;
      assert.ok(id.startsWith("allow-"), `${name}: app commands are allowed only with allow-* (${id})`);
      const command = id.slice("allow-".length).replaceAll("-", "_");
      assert.ok(commands.has(command), `${name}: allows a command that is not in build.rs (${id})`);
      allowed.add(command);
    }
    // Compared per window: windows in one capability get the union of its permissions, and a window in
    // several capabilities gets the union of those, so that is not allowed
    for (const window of capability.windows) {
      const page = WINDOW_PAGES[window];
      assert.ok(page, `${name}: the page of window ${window} is not in WINDOW_PAGES`);
      assert.ok(!covered.has(window), `${name}: window ${window} is in several capabilities`);
      covered.add(window);
      const used = new Set<string>();
      for (const file of moduleGraph(page)) {
        for (const command of invokedCommands(file)) {
          assert.ok(commands.has(command), `${file}: invokes a command that is not in build.rs (${command})`);
          used.add(command);
        }
      }
      assert.deepEqual(
        [...used].filter((c) => !allowed.has(c)).sort(),
        [],
        `${name} (${window}): the page invokes these, but they are not allowed (the ACL denies them)`,
      );
      assert.deepEqual(
        [...allowed].filter((c) => !used.has(c)).sort(),
        [],
        `${name} (${window}): allowed, but the page does not invoke them`,
      );
    }
  }
  assert.deepEqual([...covered].sort(), Object.keys(WINDOW_PAGES).sort(), "a window has no capability");
});

test("no window may use the updater or the dialog plugin (both are driven from Rust only)", () => {
  // Check for Updates… (update.rs) and the Command+Q question (quit.rs) run in Rust. A webview that
  // could call the updater could install an update without the question in the menu flow
  const dir = "src-tauri/capabilities";
  for (const name of readdirSync(join(ROOT, dir)).filter((f) => f.endsWith(".json")).sort()) {
    const capability = JSON.parse(read(posix.join(dir, name))) as {
      permissions: (string | { identifier: string })[];
    };
    for (const permission of capability.permissions) {
      const id = typeof permission === "string" ? permission : permission.identifier;
      assert.ok(!/^(updater|dialog):/.test(id), `${name}: grants ${id}`);
    }
  }
  const manifest = JSON.parse(read("package.json")) as Record<string, Record<string, string> | undefined>;
  for (const field of ["dependencies", "devDependencies"]) {
    for (const pkg of ["@tauri-apps/plugin-updater", "@tauri-apps/plugin-dialog"]) {
      assert.ok(!manifest[field]?.[pkg], `package.json ${field} has ${pkg}`);
    }
  }
});
