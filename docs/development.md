# Build and development

Windows x64 is the implemented target. Install Rust 1.100.0 with MSVC target,
Microsoft C++ Build Tools/Windows SDK, Node.js 22.19 or newer, Git and NSIS 3.13.
Use a toolchain licensed for your use and Microsoft redistribution. The build
discovers the installed release CRT through Visual Studio Installer's `vswhere`.
Set `TOURNAMENTAI_NSIS_DIR` to the directory containing `makensis.exe`; the default
is `%LOCALAPPDATA%\tauri\NSIS`. WebView2 is required to run the desktop monitor.

From a clean committed checkout:

```powershell
npm ci
npm --prefix tests/parity ci --legacy-peer-deps
npm --prefix tools/production-mcp/tests ci
node tools/release/bootstrap.mjs
npm run release:build
npm run test:science
npm run test:runtime
npm run release:package
```

Bootstrap fetches locked Cargo dependencies and verifies pinned Node/Node-license/
offline WebView2 inputs. Network access is needed initially. For a cache-equipped
machine, `bootstrap.mjs --offline` skips Cargo fetch. An optional
`TOURNAMENTAI_PREREQUISITE_CACHE` directory can supply those same verified downloads;
it is not a dependency on a previous TournamentAI build. The rolling Microsoft URL
may return a different file: a hash mismatch requires a reviewed prerequisite update.

Release compilation is offline/locked after bootstrap. It builds the worker from
source, frontend, runtime, CLI, MCP and monitor; no accepted historical bundle or
private evidence is read. Rust source/cache paths are remapped. The build checks
for developer-profile strings in the shipped binaries and records exact commit/tree,
compiler, target and component hashes. A dirty tree is refused. Separate toolchains
are not promised to produce byte-identical binaries.

Outputs are ignored `target/release-payload`, `target/release-package` and
`target/artifacts`. Packaging includes the project/dependency notices and MPL source,
produces an unsigned installer, a matching source archive and SHA256SUMS.txt. It
does not install, publish or update owner software. Use a fresh checkout for a new
sealed payload; accepted payloads are never overwritten.

Use `npm run dev` for frontend development and `npm run tauri -- dev` for the native
monitor after building the runtime. Start a resident runtime explicitly from the
known built CLI when needed. Observation never launches/upgrades it. Use unique
`desktop-test-*` namespaces and temporary workspaces for integration tests.

The `licenses` inventory is retained in source and shipped. After intentionally
changing dependencies, restore their caches, regenerate it with
`node tools/release/notices.mjs`, review license/source availability and commit all
changes before building. Do not weaken a golden or change an expected hash to hide
a scientific mismatch. Release permission, signing and website work are separate.
