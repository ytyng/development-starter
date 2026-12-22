# License texts that the packages themselves do not ship

Read by scripts/generate-third-party-notices.sh. Each directory is named `<package>@<version>`,
so upgrading the package makes the script stop until the text is taken again from the new version.
Every directory must have a non-empty `LICENSE*` / `LICENCE*` / `COPYING*` file (`NOTICE*` files are
appended after it).

| Directory | Source |
| --- | --- |
| `modern-normalize@3.0.1` | https://github.com/sindresorhus/modern-normalize/blob/v3.0.1/license. Tailwind's Preflight (in the built stylesheet) is based on modern-normalize, and the tailwindcss package does not ship its license |
| `stashling@33242d9` | `LICENSE` of https://github.com/cyberneura/stashling at 33242d9f409e747f9322460541a4bc60c8156eab, the last commit that changed `src-tauri/src/quit.rs`, from which `src-tauri/src/quit.rs` is adapted |
| `webview2-com-sys@0.39.1` | `LICENSE.txt` and `NOTICE.txt` of the NuGet package Microsoft.Web.WebView2 1.0.3800.47, the SDK whose `WebView2LoaderStatic.lib` the crate ships and links into the Windows binary (the version is `WEBVIEW2_VERSION` in webview2-rs `crates/update-bindings/src/main.rs` at the crate's commit edc2caf; the package's `build/native/x64/WebView2LoaderStatic.lib` has the same sha256 as the crate's `x64/WebView2LoaderStatic.lib`) |

## `tauri-cli@2.13.1-nsis`: what the Windows NSIS installer embeds (@tauri-apps/cli 2.13.1)

@tauri-apps/cli 2.13.1 contains tauri-bundler 2.11.1. What it puts into the setup.exe was read from
https://github.com/tauri-apps/tauri/tree/tauri-cli-v2.13.1/crates/tauri-bundler/src/bundle/windows/nsis
(`mod.rs`: the NSIS download and the nsis_tauri_utils plug-in; `installer.nsi` and `includes/`:
`SetCompressor /SOLID lzma` by default, MUI2, and the System / nsDialogs / NSISdl / nsis_tauri_utils plug-in
calls). development-starter sets no `bundle.windows` options, so the WebView2 bootstrapper is downloaded at
install time and not embedded.

| Directory | Source |
| --- | --- |
| `nsis-3.13` | `COPYING`, `Docs/NSISdl/License.txt` (as `LICENSE-NSISdl.txt`) and `Docs/Modern UI 2/License.txt` (as `LICENSE-Modern-UI-2.txt`, converted from Latin-1 to UTF-8) of `nsis-3.13.zip`, the NSIS that tauri-bundler downloads (https://github.com/tauri-apps/binary-releases/releases/download/nsis-3.13/nsis-3.13.zip, SHA-1 db14f8af2ea346b786c6ae19343f61aaf5e09b8e as in `mod.rs`) |
| `tauri-bundler-2.11.1` | https://github.com/tauri-apps/tauri/tree/tauri-cli-v2.13.1/crates/tauri-bundler (`LICENSE-MIT`, `LICENSE-APACHE-2.0`) |
| `nsis_tauri_utils-0.6.1` | https://github.com/tauri-apps/nsis-tauri-utils/tree/nsis_tauri_utils-v0.6.1 (`LICENSE_MIT`, `LICENSE_APACHE-2.0`); 0.6.1 is the plug-in version in `mod.rs` |
| `nsis-plugin-0.1.2`, `semver-1.0.28`, `windows-sys-0.61.2` | `LICENSE-MIT` / `LICENSE-APACHE` (`license-mit` / `license-apache-2.0` for windows-sys) of those crates on crates.io. nsis_tauri_utils 0.6.1 depends on `nsis-plugin = "0.1.2"`, `semver = "1.0"` and `windows-sys = "0.61.2"` (which pulls in windows-link 0.2.1, with the same license files), and its repository has no Cargo.lock; these are the newest matching releases when the DLL was released (2026-11-20) |
