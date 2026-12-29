# Developing Unified

[Back to the README](../README.md) · [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) · [Installer workflow](../.github/workflows/instaladores.yml)

## Build from source

Install [Rust](https://rustup.rs) 1.91 or later, [Git](https://git-scm.com/downloads) 2.38 or later, and the native dependencies for your platform.

- **Windows** — Install Microsoft C++ Build Tools with **Desktop development with C++** and the WebView2 runtime.
- **macOS** — Run `xcode-select --install`.
- **Debian and Ubuntu** — Install the packages below. For other distributions, check the Tauri prerequisites.

```bash
sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev
```

Run these commands from the repository root.

```bash
cargo run --release
```

The default workspace member is [`app/`](../app/). Tauri loads [`ui/`](../ui/) directly. A normal build does not require installing JavaScript packages.

## Measuring response time

Launch Unified with `UNIFIED_TIMINGS=1` to log cumulative time to prepare a copy, receive the first action or visible text, and finish the response. These measurements exclude the optional planning advisor and final integration. Compare cold and warm turns separately.

Claude Code 2.1+ and Codex 0.172+ can reuse interactive processes after text-only turns. The pool holds two idle processes for up to two minutes, scoped to the task, agent, session, executable, path, working directory and model settings. Planning and review run separately. Restart Unified before switching CLI accounts.

## Run tests

| Command | Coverage |
| --- | --- |
| `cargo test -p unified-core` | Engine, CLI adapters, project copies, and merges |
| `cargo test --workspace` | The entire Rust workspace, including the desktop app |
| `node --test tests/*.test.mjs` | Dashboard event ordering, grouping, replay snapshots, and missing or stale translations. Use Node.js 24 for this command. |

The engine integration tests use real Git repositories and a [scripted agent](../core/tests/ia-de-prueba.sh). They do not consume provider quota. The [test workflow](../.github/workflows/pruebas.yml) runs these checks, `cargo fmt`, and Clippy on every pull request.

For a UI change, check the dashboard with one, two, and six agents. Try both themes at the default window size of 1280 × 820 and the minimum of 760 × 520. Check that you can open a conversation, return to the dashboard, scrub the timeline, and switch back to the latest state.

### Compatibility notes

The following baseline comes from the 0.4.0 test runs. These results do not certify every later release.

- **Desktop and updater** — Windows Server 2025, macOS 15 and 26 across Intel and Apple silicon, Ubuntu 24.04 and 26.04, Debian 12 and 13, and Fedora 44.
- **Agent integration** — Six CLIs running together with simulated responses. Claude Code 2.1.357, Codex 0.180.0, Antigravity CLI 1.6.3, Grok Build 2.0.25, Kimi Code 2.11.0, and Mistral Vibe 3.2.9.
- **Local planning** — Ollama with `qwen3:14b` and `gemma4:12b`. The 12-task sample is a small functional check.
- **Outside that test coverage** — Live provider accounts, Gemini automatic mode, LM Studio, Windows 10, NVIDIA GPUs on Linux, and macOS updates with System Integrity Protection enabled.

## Add or change interface text

The source language is Spanish, and the Spanish text is the key. Wrap it in the `t` template tag from [`ui/i18n.js`](../ui/i18n.js) and add its English version to [`ui/en.js`](../ui/en.js), with `{0}`, `{1}` in place of the values. Use `tt` when a value is an element rather than text. Engine messages stay in Spanish in Rust. The interface translates them with `say` and the second half of `ui/en.js`. The tests fail if an interface text has no English version.

System dialogs and the macOS menu use `tr("español", "English")` in [`app/src/main.rs`](../app/src/main.rs).

## Add an agent

Start with the [`Agent` enum](../core/src/agent.rs). The compiler will flag exhaustive matches that need a new case. For a CLI that implements the [Agent Client Protocol](https://agentclientprotocol.com/), see the [ACP adapter](../core/src/acp.rs) used by Gemini, Grok, Kimi, and Mistral.

Update [agent names and setup instructions](../ui/text.js), [agent colors](../ui/app.css), and the [dashboard icons and layout](../ui/panel.js). Check the permissions table in the [README](../README.md#permissions-and-privacy) against the new integration.

## Build installers locally

Install Node.js and run the following from the repository root. The CLI version matches the [release workflow](../.github/workflows/instaladores.yml).

```bash
cd app
npx @tauri-apps/cli@2.13.1 build
```

Build on the oldest Linux distribution you plan to support. Binaries built against newer system libraries may fail on older systems.

<details>
<summary>Build a Windows NSIS installer from Debian or Ubuntu</summary>

Start in the repository root.

```bash
sudo apt install nsis mingw-w64
rustup target add x86_64-pc-windows-gnu
cd app
npx @tauri-apps/cli@2.13.1 build --target x86_64-pc-windows-gnu --bundles nsis
```

</details>

<details>
<summary>Rebuild the vendored Preact bundle</summary>

[`ui/vendor/preact.js`](../ui/vendor/preact.js) bundles Preact and htm into one ES module. Run the following in a temporary directory, then copy the resulting `preact.js` into `ui/vendor/`. Update the [third-party license notices](../ui/vendor/LICENCIAS.txt) if the dependencies change.

```bash
npm install preact@11.3.0 htm@3.1.1 esbuild
cat > entry.js <<'EOF'
import { h } from "preact"
import htm from "htm"
export { render, createContext } from "preact"
export { useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from "preact/hooks"
export const html = htm.bind(h)
EOF
npx esbuild entry.js --bundle --format=esm --minify --legal-comments=none --target=es2021 --outfile=preact.js
```

</details>

## Publish a release

> [!WARNING]
> The **Instaladores** workflow publishes a public release and updates the feed used by existing installations. Use a local build to test an installer privately.

1. Choose an unused version and update `workspace.package.version` in [`Cargo.toml`](../Cargo.toml). Run the Rust tests and check the new `unified` and `unified-core` versions in [`Cargo.lock`](../Cargo.lock).
2. Add a section to [`NOVEDADES.md`](../NOVEDADES.md) headed `## X.Y.Z` without a leading `v`. Its contents appear in the in-app update prompt.
3. Commit the changes and verify the intended commit is on `main`.
4. Open [Actions → Instaladores](https://github.com/arnauuuuuu/unified/actions/workflows/instaladores.yml), select **Run workflow**, and choose `main`. Re-running a previous workflow would reuse its original commit.
5. Check the [release](https://github.com/arnauuuuuu/unified/releases) for Windows, macOS, and Linux installers, the macOS update archive, and `latest.json`. Test an upgrade from the previous release.

### Signing

The workflow uses the `TAURI_SIGNING_PRIVATE_KEY` Actions secret. The [signing script](../.github/firma.sh) checks signatures against the public key in [`app/tauri.conf.json`](../app/tauri.conf.json). These signatures authenticate in-app updates. Windows code signing and Apple notarization are separate processes.

For initial setup, review [`.github/clave.ps1`](../.github/clave.ps1) before running it from a trusted checkout in Windows PowerShell. The helper targets the upstream repository’s settings. Fork maintainers must configure their own repository, updater endpoint, and public key.

```powershell
.\.github\clave.ps1
```

The helper keeps a copy in `Documents\Unified` and copies the private key to the clipboard. Store it only in the intended repository’s Actions secret, clear the clipboard, and keep an encrypted backup. Never commit the private key. Existing installations trust the key they shipped with.
