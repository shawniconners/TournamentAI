# Build and development

0.3.0-dev.1 is a developer preview. Production migrations and previous-user-data
compatibility are not required; preserve existing data and use isolated temporary
workspaces for tests. The current schema is 10. Full scientific/security verification
is recorded in Phase 8E, actual AI behavior in 8F and owner first-user acceptance in
8G. Extended endurance and broader unattended AI reasoning remain deferred.

Use focused checks for changed behavior, not repeated historical audits. The current
public-data workflow is tools/phase8b/workflow.mjs; obsolete historical references are
not current product instructions. See phase8/DEVELOPMENT-POLICY.md.

Windows x64 is the implemented target. Install Rust 1.100.0 with MSVC target,
Microsoft C++ Build Tools/Windows SDK, Node.js 22.19 or newer, Git and NSIS 3.13.
Use a toolchain licensed for your use and Microsoft redistribution. The build
requires a complete stable C++ Visual Studio installation and discovers its release
CRT through Visual Studio Installer's `vswhere`. Initialize that installation's
Developer PowerShell first. With several installations, select the intended one
explicitly (adjust the installation path for your edition):

```powershell
$env:TOURNAMENTAI_VISUAL_STUDIO = "C:\Program Files\Microsoft Visual Studio\18\Community"
& "$env:TOURNAMENTAI_VISUAL_STUDIO\Common7\Tools\Launch-VsDevShell.ps1" -SkipAutomaticLocation -Arch amd64 -HostArch amd64
```

The build refuses a different active Developer PowerShell and explicitly selects
the chosen compiler/linker and matching release CRT. The manifest records the
edition/version, toolset and compiler/linker hashes. This is provenance, not proof
of the builder's license acceptance or redistribution entitlement.
Set `TOURNAMENTAI_NSIS_DIR` to the directory containing `makensis.exe`; the default
is `%LOCALAPPDATA%\tauri\NSIS`. WebView2 is required to run the Control Panel.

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
source, frontend, runtime, CLI, MCP and Control Panel; no accepted historical bundle or
private evidence is read. Rust source/cache paths are remapped. The build checks
for developer-profile strings in the shipped binaries and records exact commit/tree,
compiler, target and component hashes. A dirty tree is refused. Separate toolchains
are not promised to produce byte-identical binaries.

Outputs are ignored `target/release-payload`, `target/release-package` and
`target/artifacts`. Packaging includes the project/dependency notices and MPL source,
produces an unsigned installer, a matching source archive and SHA256SUMS.txt. It
does not install, publish or update owner software. Use a fresh checkout for a new
sealed payload; accepted payloads are never overwritten.

Microsoft component terms and required SmartScreen/privacy notices are retained
under `licenses/Microsoft` and presented before setup changes files. Silent setup
needs `/ACCEPTMICROSOFT=1` only after recipient agreement has actually been obtained;
omitting it exits 10. Do not put an unconditional silent-accept assertion in a
download script. Distributors must review the applicable publisher grants.

Use `npm run dev` for frontend development and `npm run tauri -- dev` for the native
Control Panel after building the runtime. Start a resident runtime explicitly from the
known built CLI when needed. Observation never launches/upgrades it. Use unique
`desktop-test-*` namespaces and temporary workspaces for integration tests.
The focused [8D harness](../tools/phase8d/README.md) exercises the actual native
Control Panel without installation or changes to an existing client profile. Automatic
connection setup currently supports Codex; the scientific interface remains
provider-neutral.

The `licenses` inventory is retained in source and shipped. After intentionally
changing dependencies, restore their caches, regenerate it with
`node tools/release/notices.mjs`, review license/source availability and commit all
changes before building. Do not weaken a golden or change an expected hash to hide
a scientific mismatch. Release permission, signing and website work are separate.
