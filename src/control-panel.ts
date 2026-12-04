export interface Status {
  monitorApi: 3;
  instance: string;
  workspaceId: string;
  dispatchPaused: boolean;
  shuttingDown: boolean;
  ownerSettings: {revision: number; allocatedLogicalProcessors: number; logicalProcessors: number; recovery: string | null};
}
export function allocation(s: Status): string {
  return `${s.ownerSettings.allocatedLogicalProcessors} of ${s.ownerSettings.logicalProcessors} logical processors allocated.`;
}
export function settingsRequest(revision: number, value: string, maximum: number) {
  const computationalWorkers = Number(value);
  if (!value.trim() || !Number.isInteger(computationalWorkers) || computationalWorkers < 1 || computationalWorkers > maximum)
    throw Error(`Choose a whole number from 1 to ${maximum}.`);
  return {expectedRevision: revision, computationalWorkers};
}
export function humanError(error: unknown): string {
  const s = String(error);
  if (/identity|instance_mismatch|workspace_mismatch|installation_changed/i.test(s)) return 'TournamentAI changed. Check its status before trying again.';
  if (/revision_conflict/i.test(s)) return 'CPU allocation changed elsewhere. Check the current setting and try again.';
  if (/persistence|storage|disk|space/i.test(s)) return 'The change could not be saved. Check that your computer has free storage.';
  if (/fresh_workspace|required.*workspace|startup_/i.test(s)) return 'This development version needs a new empty workspace. Existing research has been left intact.';
  if (/Codex|connection|connect/i.test(s)) return 'Could not connect Codex. Make sure it is installed, then try again.';
  return 'The action could not be confirmed. TournamentAI may still be running. Stop now is available from its system tray icon.';
}
