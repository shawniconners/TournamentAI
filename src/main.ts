import './styles.css';
import {invoke} from '@tauri-apps/api/core';
import {listen} from '@tauri-apps/api/event';
import {allocation, settingsRequest, humanError, type Status} from './control-panel';

const gear = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="m9.6 3-.7 2.3-2 .9-2.2-.6L2.4 9.5 4 11.2v2l-1.6 1.6 2.3 4 2.2-.6 2 .9.7 2.3h4.7l.7-2.3 2-.9 2.2.6 2.3-4-1.6-1.6v-2l1.6-1.7-2.3-3.9-2.2.6-2-.9-.7-2.3Z"/><circle cx="12" cy="12" r="3.2"/></svg>';
const help = '<svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="9"/><path d="M9.5 9a2.5 2.5 0 0 1 5 .4c0 1.8-2.5 2-2.5 3.8M12 16.5v.1"/></svg>';
document.querySelector<HTMLDivElement>('#app')!.innerHTML = `
<main>
  <header><h1>TournamentAI</h1><nav aria-label="Control Panel"><button id="settings-open" class="icon-button" aria-label="Settings" title="Settings">${gear}</button><button id="help-open" class="icon-button" aria-label="Help" title="Help">${help}</button></nav></header>
  <section class="runtime" aria-label="Runtime status" aria-live="polite"><div id="status-light" class="status-light"></div><h2 id="status">Checking status</h2><p id="allocation">Checking processor allocation…</p></section>
  <div class="controls"><button id="pause" class="primary" disabled title="Pause prevents new work from starting; work already running can finish.">Pause</button><button id="shutdown" disabled title="Stops all work and exits. Interrupted experiments will need a fresh attempt.">Shut Down</button></div>
  <dialog id="settings-dialog"><div class="dialog-heading"><h2>Settings</h2><button id="settings-close" class="close" aria-label="Close Settings">×</button></div><form id="settings-form"><label for="processors">CPU allocation</label><p class="hint">Logical processors TournamentAI may use at once.</p><div class="allocation-input"><input id="processors" type="number" min="1" step="1" required disabled aria-describedby="processor-maximum"><span id="processor-maximum"></span><button id="save" type="submit" disabled>Apply</button></div><p class="hint">A lower allocation takes full effect as current work finishes.</p></form><div class="startup"><label><input id="startup" type="checkbox" disabled> Start with Windows</label></div><p id="settings-message" class="feedback" role="status" hidden></p></dialog>
  <dialog id="help-dialog"><div class="dialog-heading"><h2>Help</h2><button id="help-close" class="close" aria-label="Close Help">×</button></div><section><h3>Connect your AI</h3><p>Discuss your research with an AI. TournamentAI carries out the science.</p><button id="connect">Connect Codex</button><p id="connection-message" class="hint" role="status">Automatic connection assistance is available for Codex.</p></section><section><h3>Documentation</h3><p>Closing this window keeps TournamentAI running. Emergency <strong>Stop now</strong> is available from the system tray icon.</p><button id="documentation" class="link-button">Read documentation <span aria-hidden="true">↗</span></button></section><div class="version"><span id="version">Version unavailable</span><span class="hint">Developer preview · New releases may need a fresh workspace.</span></div><p id="help-message" class="feedback" role="status" hidden></p></dialog>
</main>`;

const el = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const text = (id: string, value: string) => { if (el(id).textContent !== value) el(id).textContent = value; };
let status: Status | null = null, offline = false, stale = true, busy = false, stopping = false, visible = true, polling = false;
let dirty = false, editRevision = 0, timer: ReturnType<typeof setTimeout> | undefined;
const processors = el<HTMLInputElement>('processors');
const settingsDialog = el<HTMLDialogElement>('settings-dialog');
const helpDialog = el<HTMLDialogElement>('help-dialog');
function feedback(id: string, value: string) { text(id, value); el(id).hidden = !value; }
function render() {
  text('status', stopping ? 'Shutting down' : busy && offline ? 'Starting' : offline ? 'Stopped' : stale ? 'Status unavailable' : status?.shuttingDown ? 'Shutting down' : status?.dispatchPaused ? 'Paused' : 'Running');
  text('allocation', status && !stale ? allocation(status) : 'Processor allocation unavailable.');
  el('status-light').dataset.state = stopping || status?.shuttingDown ? 'stopping' : offline ? 'off' : stale ? 'unknown' : status?.dispatchPaused ? 'paused' : 'running';
  text('pause', offline || status?.dispatchPaused ? 'Resume' : 'Pause');
  el<HTMLButtonElement>('pause').disabled = busy || stopping || (!offline && (stale || !status || status.shuttingDown));
  el<HTMLButtonElement>('shutdown').disabled = busy || stopping || offline || !status;
  processors.disabled = stale || offline || busy || stopping || !status;
  el<HTMLButtonElement>('save').disabled = processors.disabled || !dirty;
  if (status && !dirty) { processors.value = String(status.ownerSettings.allocatedLogicalProcessors); editRevision = status.ownerSettings.revision; }
  if (status) { processors.max = String(status.ownerSettings.logicalProcessors); text('processor-maximum', `of ${status.ownerSettings.logicalProcessors}`); }
}
function schedule(immediate = false) {
  if (timer) clearTimeout(timer);
  if (visible && !document.hidden) timer = setTimeout(() => void poll(), immediate ? 0 : 5000);
}
async function poll() {
  if (polling || !visible || document.hidden) return;
  polling = true;
  try { const value = await invoke<Status | null>('panel_status'); offline = value === null; stale = false; if (value) status = value; }
  catch { stale = true; offline = false; }
  finally { polling = false; render(); schedule(); }
}
async function control(action: string, args: unknown = {}) {
  if (!status) throw Error('Runtime identity unavailable');
  return invoke<{terminated?: boolean}>('panel_control', {request: {instance: status.instance, workspaceId: status.workspaceId, action, arguments: args}});
}
async function togglePause() {
  if (busy || stopping) return;
  busy = true; render();
  try {
    if (offline) { await invoke('panel_launch'); const next = await invoke<Status | null>('panel_status'); if (!next) throw Error('Runtime unavailable'); status = next; offline = false; }
    await control(status?.dispatchPaused ? 'resume' : 'pause'); await poll();
  } catch (error) { stale = true; el('status').title = humanError(error); }
  finally { busy = false; render(); schedule(true); }
}
el('pause').addEventListener('click', () => void togglePause());
el('shutdown').addEventListener('click', async () => {
  if (busy || stopping) return;
  stopping = true; render();
  try { await control('shutdown'); offline = true; }
  catch (error) { stale = true; el('status').title = humanError(error); }
  finally { stopping = false; render(); schedule(true); }
});
el('settings-open').addEventListener('click', () => { settingsDialog.showModal(); void poll(); });
el('settings-close').addEventListener('click', () => settingsDialog.close());
processors.addEventListener('input', () => { if (!dirty) editRevision = status?.ownerSettings.revision ?? 0; dirty = true; render(); });
el('settings-form').addEventListener('submit', async event => {
  event.preventDefault(); if (!status || busy || stale) return;
  try {
    const args = settingsRequest(editRevision, processors.value, status.ownerSettings.logicalProcessors);
    busy = true; render(); await control('settings', args); dirty = false;
    feedback('settings-message', 'CPU allocation saved.'); await poll();
  } catch (error) { if (String(error).includes('revision_conflict')) { dirty = false; await poll(); } feedback('settings-message', humanError(error)); }
  finally { busy = false; render(); }
});
type Preferences = {autostart: boolean; version: string; connectionReady?: boolean};
function preferences(value: Preferences) {
  el<HTMLInputElement>('startup').checked = value.autostart; el<HTMLInputElement>('startup').disabled = false;
  if (value.version) text('version', `Version ${value.version}`);
  if (typeof value.connectionReady === 'boolean') {
    text('connection-message', value.connectionReady ? 'Codex is set up. Start a new conversation there to use TournamentAI. This does not mean an AI is currently working.' : 'Connect once, then start a new conversation in Codex. Your other settings are preserved.');
    text('connect', value.connectionReady ? 'Reconnect Codex' : 'Connect Codex');
  }
}
el('startup').addEventListener('change', async () => {
  const input = el<HTMLInputElement>('startup'), before = !input.checked; input.disabled = true;
  try { preferences(await invoke<Preferences>('panel_application', {request: {action: 'startup', enabled: input.checked}})); feedback('settings-message', 'Windows startup preference saved.'); }
  catch (error) { input.checked = before; input.disabled = false; feedback('settings-message', humanError(error)); }
});
el('help-open').addEventListener('click', () => {
  helpDialog.showModal();
  void invoke<Preferences>('panel_application', {request: {action: 'connection_status'}}).then(preferences).catch(() => text('connection-message', 'Install Codex to use automatic connection assistance.'));
});
el('help-close').addEventListener('click', () => helpDialog.close());
el('connect').addEventListener('click', async () => {
  const button = el<HTMLButtonElement>('connect'); button.disabled = true; text('connection-message', 'Connecting Codex…');
  try { preferences(await invoke<Preferences>('panel_application', {request: {action: 'connect'}})); }
  catch (error) { text('connection-message', humanError(error)); }
  finally { button.disabled = false; }
});
el('documentation').addEventListener('click', () => { void invoke('panel_application', {request: {action: 'documentation'}}).catch(() => feedback('help-message', 'Documentation could not be opened. Visit github.com/shawniconners/TournamentAI.')); });
document.addEventListener('visibilitychange', () => schedule(true));
void listen<boolean>('panel-visibility', event => { visible = event.payload; schedule(true); });
void invoke<Preferences>('panel_application', {request: {action: 'read'}}).then(preferences).catch(() => feedback('settings-message', 'The Windows startup preference could not be read.'));
void poll();
