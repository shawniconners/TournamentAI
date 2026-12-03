# Human intervention and restart


## Control semantics

Human controls describe what happens to work and to the application. No control
implicitly changes a scientific configuration or invents a completed result.
The owner accepted ten seconds of graceful shutdown followed by identity-verified
forced termination, with associated contained child processes terminated as well.

| Human action | Running activity | Waiting activity | Persistence and visible outcome |
| --- | --- | --- | --- |
| Close the monitor | Continues. | Continues scheduling normally unless already paused. | Releases the monitor/WebView. Runtime and tray remain. Closing a window never means stop or shutdown. |
| Pause new activity | Continues to completion or an explicit stop. | Remains waiting; no new computational lease is granted. | Save human pause before acknowledging success. It survives monitor/client/runtime restart and Windows sign-in. |
| Resume | Continues. | Eligible accepted work may start within owner capacity. | Only an owner control clears human pause; MCP cannot clear it. Resume does not retry interrupted scientific attempts. |
| Stop an activity | Request cancellation and stop at an operational interruption boundary. | Cancel that accepted attempt without starting it. | Acknowledge request separately from confirmed stopped. Preserve attempt and completed earlier research. |
| Shut down TournamentAI | Stop all unfinished activity, then exit runtime and owned workers. | Cancel accepted waiting work. | Persist pause, reject new submissions, finish bounded shutdown, close tray and monitor only after exit is observed. |
| Stop now | Immediately terminate the identified runtime and its contained workers. | No work starts. Reconcile incomplete queue records on restart. | Emergency intervention affects all current science because Leagues share a process. Keep the monitor open to report the outcome. |

Pause prevents computation, including new acquisitions, rather than merely hiding
or disconnecting clients. Metadata reads and small Decision records remain possible;
new supported scientific submissions may be durably queued under bounded queue
capacity. Show that they are waiting because the human paused activity. The AI is
guided to respect the intervention and not accumulate unnecessary queued work.

A download already running when Pause is clicked remains that one activity and
may complete its redirect chain and transfer. Pause is not network suspension.
Stopping it is the action that ends the transfer.

Stopping one activity does not silently terminate unrelated activity, pause future
work, delete archived results or provide checkpoint continuation. The AI can cancel
its scientific attempts through ordinary tools. Global owner pause, emergency stop,
shutdown and CPU allocation stay outside the scientific MCP surface.

## Responsive normal stopping

The current implementation checks its observation/cancellation pulse before a
point in [Micro](../../crates/micro-league-v2/src/lib.rs); the natural-rally loop in
[tennis-v9/point.rs](../../crates/tennis-v9/src/point.rs) has no such cancellation
boundary. Very long rallies can therefore delay present-day stopping. The current
[owner shutdown](../../crates/science-host/src/core.rs) also refuses busy work.
These are baseline findings, not the target behavior.

Introduce cancellation-only checkpoints in long rallies and other long execution
segments: initialization/diversity, reproduction, preparation, transfer, hashing
and publication. They must not change RNG consumption, ordered arithmetic, float
boundaries, natural rally termination, completed Player state or scientific hashes
when cancellation is absent. Cancellation discards the incomplete attempt; no
checkpoint or partial Champion is published.

Do not implement cancellation by returning an ordinary Felt runner error. In the
current v9 point loop a runner error becomes `PointReason::RuntimeError` and awards
the point. Operational interruption must propagate separately and never become a
scientific point loss, numerical failure or fabricated match result.

An already committed valid completion wins a concurrent stop race. Report completed
in that case. If stopping a thread cannot finish normally, only the explicit global
emergency path may terminate its process; never force-kill a single League thread.

## Bounded shutdown recommendation

The proposed normal shutdown sequence is:

1. Persist human pause and shutdown intent, block new scientific acceptance, and
   durably request stops for queued/running work. No scientific approval is involved.
2. Give normal cancellation **10 seconds** to finish and publish only already valid
   completed results. This is an owner-requested shutdown grace, not a scientific
   runtime limit.
3. If still active or unresponsive, terminate only the identified runtime using a
   pinned process handle; contained child job objects end its workers. Observe exit
   before reporting that TournamentAI has shut down. This is the accepted forced fallback.
4. Close the owned tray and monitor. Keep startup preference unchanged, but start
   paused at a later owner launch/sign-in. No watchdog or client read restarts work.

The shutdown control states its consequence in ordinary language before use:
**Stops all activity and exits. Unfinished experiments will need to start again.**
Do not add a scientific approval or confirmation dialog. Stop now is directly
available while a stop/shutdown is in progress or the runtime is unresponsive.
The native intervention path must not depend on a responsive scientific IPC handler
or block the UI thread.

Pin and verify runtime/installation/workspace identity and process creation identity.
A stale PID, replaced installation or another user's/test runtime must never be
terminated. If identity or termination cannot be verified, keep an explicit failure
visible. Do not kill processes by executable name or terminate the AI host.

The shutdown scope is the scientific runtime, contained workers, launcher/tray and
monitor belonging to this instrument. A client-owned stdio adapter can remain idle
or be relaunched by its AI host; it can neither compute nor restart the instrument.
Describe the instrument as stopped, rather than claiming every third-party-owned
transport process has vanished. Adding adapter registration/watchdog infrastructure
solely to enforce a zero-process count is outside this contract.

## Emergency interruption and archive recovery

Stop now first attempts to persist pause/stop intent but does not wait for a stuck
runtime or make emergency termination conditional on successful disk writes. Report
any failure to save that intent. Process exit and contained-child exit are the proof
that computation ended; a request acknowledgement is insufficient.

Use existing atomic artifact/catalog publication. On restart, verify completed
records normally. An uncommitted or interrupted attempt has no valid final result;
retain it as interrupted/stopped according to the durable evidence. Reconcile queued
shutdown cancellations without starting those jobs. Preserve incomplete acquisition
bytes privately and never register them as ready snapshots.

The accepted restart default is **paused after an unclean exit**, as well as
after human pause, shutdown or emergency stop. A clean ordinary launch preserves the
saved pause setting. Missing/corrupt owner state also fails safely to paused with an
understandable recovery message. No interrupted scientific work resumes by itself.

Starting the application and resuming activity are distinct. After the human resumes,
the AI may explicitly retry scientifically eligible work under the original objective
or delegation, using a new linked attempt without grants. Repeated execution of a
sealed scientific failure is still disallowed by the scientific contract.

An unclean-exit pause is a recovery limitation, not routine scientific authorization.
It can require human intervention after a real fault and therefore limits unattended
recovery. Broad scientific autonomy does not override this accepted restart rule.

## Observable acceptance targets

On the declared Windows acceptance host while the OS is responsive: owner control
acknowledgement within **one second**, normal per-activity confirmed stop within
**five seconds**, shutdown observed within **15 seconds** including forced fallback,
and emergency runtime/worker exit within **five seconds**. Exercise long rallies,
maximum supported initialization/reproduction segments, preparation, slow/stalled
downloads, queued jobs and publication races.

These are measured release criteria, not guarantees during an OS hang or revoked
process rights. A missed target is a failed control test and an explicit status;
it must not be hidden by widening a timeout or pretending termination succeeded.
