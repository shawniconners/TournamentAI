# Microsoft components

Microsoft components retain their terms and are outside TournamentAI's MIT grant.
The installer presents `INSTALLER-TERMS.txt`, including the full Visual C++ runtime
and **Evergreen** WebView2 agreements. `provenance.json` identifies the captured
official terms and their hashes; Fixed Version terms are not substituted.

The app-local `vcruntime140.dll` is copied without modification from the selected
stable Visual Studio release CRT directory. The build records product/toolchain
versions and compiler/linker hashes without embedding the developer's directory.
Only imported release CRT dependencies are copied; no debug CRT, IDE or SDK is shipped.
Publisher redistribution needs a valid applicable Visual Studio grant plus the
REDIST list; installation of a compiler or a valid signature alone is insufficient.
The Community and Build Tools grant documents are retained here for that review.

The bundled Evergreen offline installer is acquired from Microsoft, retained
unmodified and SHA-256 pinned to
`45769d66809a9652050f8a91ab5329881b65cc4123fe7c733841deefbef91bf6`.
Microsoft documents bundling the offline installer. Setup installs WebView2 if
missing; its automatic updates, data practices and third-party notices are separate.

**Required notice:** WebView2 includes Microsoft Defender SmartScreen and collects
and sends the end user's information to Microsoft as disclosed in
[Microsoft's Privacy Statement](https://aka.ms/privacy) and the
[Edge Privacy Whitepaper](https://learn.microsoft.com/en-us/microsoft-edge/privacy-whitepaper#smartscreen).
TournamentAI does not disable SmartScreen. WebView2 may download/install updates.
TournamentAI supports Windows 10/11 x64, not Windows 7/8.1.

Interactive setup requires agreement before installation. Silent deployment requires
`/ACCEPTMICROSOFT=1` after the responsible recipient has actually agreed; otherwise
setup exits 10 before any installed-file/startup/update changes. A local receipt
records the terms hash and agreement method, without account information. The
assertion is not an agreement bypass. Downstream distributors must preserve notices,
obtain protective recipient agreement and meet the applicable Microsoft grants.

The owner must approve the publisher's redistribution conditions, including the
applicable indemnity and United States arbitration provisions, before distribution.
Technical packaging checks do not make that personal decision. MIT rights in original
TournamentAI source remain separate and unchanged.

- [Microsoft REDIST list](https://learn.microsoft.com/en-us/visualstudio/releases/2026/redistribution)
- [Microsoft license directory](https://visualstudio.microsoft.com/license-terms/)
- [Evergreen download agreement](https://developer.microsoft.com/en-us/microsoft-edge/webview2/#download)
- [WebView2 offline deployment](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution)
