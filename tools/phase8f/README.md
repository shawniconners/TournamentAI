# Actual AI behavior harness

Adapted from the private historical Phase 5D unfamiliar-agent harness. Uses a real
signed-in Codex app-server model, not scripted scientific calls. Requires the normal
optimized host/CLI/MCP binaries and preparation package selected by `TOURNAMENTAI_BIN`.
No installation or persistent client configuration changes.

Run `node tools/phase8f/agent.mjs` from the repository root. Select the actual installed
Codex executable with `TOURNAMENTAI_CODEX_EXE` if the preserved default is unavailable.
Reports go to `TOURNAMENTAI_PHASE8F_DIR` (default `target/phase8f`). Create `prompts/1.txt`
there with an ordinary scientific objective, without source URLs, tool recipes or
implementation knowledge. The model receives only that prompt, ordinary MCP server
instructions/tools and a generic scientific-assistant role in an empty directory.

After reviewing the first response, create `prompts/2.txt` with the test operator's
response to the proposed design. This is a simulated human interaction, not evidence
of an independent first user's approval. Create `prompts/3.txt` to request recovery
of existing science without new execution. Before turn 3 the harness restarts the
runtime and creates a fresh ephemeral conversation, without replaying prior messages
or supplying IDs. Runtime restart starts paused. The operator alone configures one
processor and resumes the initial investigation; scientific controls are not extended.

To recover a credit-interrupted test, preserve its session JSON, set
`TOURNAMENTAI_PHASE8F_RESUME` to that file and use a new output directory. Only a
preserved temporary `desktop-test-*` scope is accepted. It retains scientific records
but starts a fresh model conversation; supply a recovery objective as prompt 1.

The harness disables inherited MCP servers/plugins temporarily and asserts that only
the isolated server exposes tools before starting any model turn. Shell, files, web
search and delegation are disabled; completed tool calls/messages are captured. The
client's acquisition approval policy is ephemeral and does not create runtime grants.
Tool presence, successful calls and `completed` turns are not behavioral acceptance:
review the actual choices, explanations, failures, context recovery and conclusions.
Raw reports may be large; retain their hashes and a concise reviewed evidence record.
