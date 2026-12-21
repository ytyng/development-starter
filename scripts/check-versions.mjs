#!/usr/bin/env node
// Checks that every file that holds the version has the same value, and prints that value to standard output.
// The release version is decided by src-tauri/tauri.conf.json (.github/workflows/release.yml).
// Raising only that one produces artifacts that report the old number, such as the CLI's --version, which reads Cargo.toml;
// conversely, forgetting to raise only that one means the release silently does not happen.
import { readFileSync } from 'node:fs';

const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), 'utf8');
const json = (path) => JSON.parse(read(path));

// Picks the version from TOML's [package] / Cargo.lock's [[package]] (looks only inside that table, so as not to mix it up with dependency versions)
function tomlVersion(text, isTarget) {
  let table = [];
  // A Windows checkout turns line endings into CRLF
  for (const line of text.split(/\r?\n/)) {
    if (/^\[/.test(line)) {
      table = [line.trim()];
    } else {
      table.push(line);
      const version = line.match(/^version\s*=\s*"([^"]*)"/);
      if (version && isTarget(table)) return version[1];
    }
  }
  return undefined;
}

const packageLock = json('package-lock.json');
const found = {
  'src-tauri/tauri.conf.json': json('src-tauri/tauri.conf.json').version,
  'package.json': json('package.json').version,
  'package-lock.json': packageLock.version,
  'package-lock.json (packages[""])': packageLock.packages?.['']?.version,
  'src-tauri/Cargo.toml': tomlVersion(read('src-tauri/Cargo.toml'), (t) => t[0] === '[package]'),
  'src-tauri/Cargo.lock': tomlVersion(
    read('src-tauri/Cargo.lock'),
    (t) => t[0] === '[[package]]' && t.includes('name = "development-starter"'),
  ),
};

const expected = found['src-tauri/tauri.conf.json'];
const wrong = Object.entries(found).filter(([, version]) => !expected || version !== expected);
if (wrong.length > 0) {
  for (const [file, version] of wrong) {
    console.error(`::error::${file} says '${version ?? '(none)'}', but src-tauri/tauri.conf.json says '${expected ?? '(none)'}'`);
  }
  process.exit(1);
}
console.log(expected);
