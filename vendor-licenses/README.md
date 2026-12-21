# License texts that the packages themselves do not ship

Read by scripts/generate-third-party-notices.sh. Each directory is named `<package>@<version>`,
so upgrading the package makes the script stop until the text is taken again from the new version.
Every directory must have a non-empty `LICENSE*` / `LICENCE*` / `COPYING*` file (`NOTICE*` files are
appended after it).

| Directory | Source |
| --- | --- |
| `modern-normalize@3.0.1` | https://github.com/sindresorhus/modern-normalize/blob/v3.0.1/license. Tailwind's Preflight (in the built stylesheet) is based on modern-normalize, and the tailwindcss package does not ship its license |
| `stashling@33242d9` | `LICENSE` of https://github.com/cyberneura/stashling at 33242d9f409e747f9322460541a4bc60c8156eab, the last commit that changed `src-tauri/src/quit.rs`, from which `src-tauri/src/quit.rs` is adapted |
| `webview2-com-sys@0.38.0` | `LICENSE.txt` and `NOTICE.txt` of the NuGet package Microsoft.Web.WebView2 1.0.3296.44, the SDK whose `WebView2LoaderStatic.lib` the crate ships and links into the Windows binary (the version is `WEBVIEW2_VERSION` in webview2-rs `crates/update-bindings/src/main.rs` at the crate's commit c028bc6). Same texts as in ytyng/beckwell, which uses the same crate version |

## `tauri-cli@2.6.2-nsis`: what the Windows NSIS installer embeds (@tauri-apps/cli 2.6.2)

@tauri-apps/cli 2.6.2 contains tauri-bundler 2.5.0. What it puts into the setup.exe was read from
https://github.com/tauri-apps/tauri/tree/tauri-cli-v2.6.2/crates/tauri-bundler/src/bundle/windows/nsis
(`mod.rs`: the NSIS download and the nsis_tauri_utils plug-in; `installer.nsi`: `SetCompressor /SOLID lzma`
by default, MUI2, the System / nsDialogs / NSISdl plug-ins, `utils.nsh`). development-starter sets no
`bundle.windows` options, so the WebView2 bootstrapper is downloaded at install time and not embedded.

The NSIS download (`nsis-3.zip`, SHA-1 057e83c7d82462ec394af76c87d06733605543d4) and the plug-in version
(`nsis_tauri_utils` 0.5.1) are the same as in tauri-cli 2.9.1, and the plug-in lines of `installer.nsi` are
identical, so the texts below are the ones ytyng/beckwell took for tauri-cli 2.9.1, except `tauri-bundler-2.5.0`.

| Directory | Source |
| --- | --- |
| `nsis-3.08` | `COPYING`, `Docs/NSISdl/License.txt` (as `LICENSE-NSISdl.txt`) and `Docs/Modern UI 2/License.txt` (as `LICENSE-Modern-UI-2.txt`, converted from Latin-1 to UTF-8) of `nsis-3.zip`, the NSIS that tauri-bundler downloads (https://github.com/tauri-apps/binary-releases/releases/download/nsis-3/nsis-3.zip; the zip contains NSIS 3.08) |
| `tauri-bundler-2.5.0` | https://github.com/tauri-apps/tauri/tree/tauri-cli-v2.6.2/crates/tauri-bundler (`License_MIT.md`, `License_Apache.md`) |
| `nsis_tauri_utils-0.5.1` | https://github.com/tauri-apps/nsis-tauri-utils/tree/nsis_tauri_utils-v0.5.1 (`LICENSE_MIT`, `LICENSE_APACHE-2.0`); 0.5.1 is the `NSIS_TAURI_UTILS` version in `mod.rs` |
| `semver-1.0.27` | `LICENSE-MIT` and `LICENSE-APACHE` of the semver 1.0.27 crate on crates.io. nsis_tauri_utils 0.5.1 depends on `semver = "1"` and its repository has no Cargo.lock, so the exact semver 1.x built into the released DLL is not known; the license files are byte-identical across the 1.0.2x releases |
| `windows-sys-0.59.0` | `license-mit` and `license-apache-2.0` of the windows-sys 0.59.0 crate on crates.io (the version nsis_tauri_utils 0.5.1 depends on) |
