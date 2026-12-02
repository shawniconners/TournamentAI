import type { MatchResult, TournamentResult } from './types';

/** Disposable observations only: never include these in results, commitments or write requests. */
export interface WorkCounters {
  matches: number; points: number; totalShots: number; deadlockSets: number;
  deadlockBallsExamined: number; deadlockCoinflips: number; tiebreakPoints: number; adjustedWork: number;
}
export interface PlayDiagnostics {
  workerWallMs: number; computeMs: number; ackWaitMs: number;
  /** Only matches executed in this request; full-result counters also include resumed saved rounds. */
  executed: WorkCounters;
}
export interface PopulationTiming { computeMs: number; fingerprintMs: number }
export interface InputTiming {
  source: 'built' | 'cache'; readMaterializationMs: number; hashValidationMs: number;
  commitmentLookupMs: number; cacheWriteMs: number;
}
export interface PracticeTournamentDiagnostic extends WorkCounters {
  kind: 'practice-main' | 'practice-qualifier'; practiceNumber: number;
  startPrepareMs?: number; completionMs?: number; checkpointMs: number;
  worker?: PlayDiagnostics; rawShotsPerSecond?: number; adjustedWorkPerSecond?: number;
  /** Approximate UTF-8 JSON representation, not actual structured-clone transport size. */
  requestBytes: number; responseBytes: number; input?: InputTiming;
}
export interface PracticeCycleDiagnostic {
  practiceNumber: number; wallMs: number; serverMs: number;
  descendants?: PopulationTiming; descendantsSaveMs?: number;
  next?: PopulationTiming; nextSaveMs?: number; clientInputHashMs: number;
}
export interface PracticeDiagnostics { tournaments: PracticeTournamentDiagnostic[]; cycles: PracticeCycleDiagnostic[] }
export const emptyPracticeDiagnostics = (): PracticeDiagnostics => ({ tournaments: [], cycles: [] });
export const elapsed = (start: number, end = performance.now()) => Math.max(0, end - start);
/** Clock observation is outside the measured function; it never supplies algorithm inputs. */
export async function observe<T>(fn: () => T | Promise<T>, report: (ms: number) => void): Promise<T> {
  const t = performance.now();
  try { return await fn(); } finally { report(elapsed(t)); }
}
export function workCounters(matches: readonly MatchResult[]): WorkCounters {
  const c: WorkCounters = { matches: matches.length, points: 0, totalShots: 0, deadlockSets: 0, deadlockBallsExamined: 0, deadlockCoinflips: 0, tiebreakPoints: 0, adjustedWork: 0 };
  for (const m of matches) {
    c.points += m.stats.totalPoints; c.totalShots += m.stats.totalShots;
    for (const s of m.setScores) {
      if (s.tiebreak) c.tiebreakPoints += s.tiebreak[0] + s.tiebreak[1];
      if (s.deadlock) { c.deadlockSets++; c.deadlockBallsExamined += s.deadlock.kind === 'tiebreak-coin' ? 0 : s.deadlock.ballsExamined; c.deadlockCoinflips += Number(s.deadlock.kind === 'deadlock-coinflip' || s.deadlock.kind === 'tiebreak-coin'); }
    }
    // Read historical v2 without reinterpreting its match-ending result.
    if (m.ending.kind !== 'normal') { c.deadlockSets++; c.deadlockBallsExamined += m.ending.ballsExamined; c.deadlockCoinflips += Number(m.ending.kind === 'deadlock-coinflip'); }
  }
  c.adjustedWork = c.totalShots + 2 * c.deadlockBallsExamined;
  return c;
}
export function recordPlay(d: PracticeTournamentDiagnostic, result: TournamentResult, worker?: PlayDiagnostics) {
  Object.assign(d, workCounters(result.matches));
  if (worker) d.worker = worker;
  if (worker && worker.computeMs > 0) {
    d.rawShotsPerSecond = worker.executed.totalShots * 1000 / worker.computeMs;
    d.adjustedWorkPerSecond = worker.executed.adjustedWork * 1000 / worker.computeMs;
  }
}
export function practiceCycle(d: PracticeDiagnostics, k: number): PracticeCycleDiagnostic {
  let c = d.cycles.find(x => x.practiceNumber === k);
  if (!c) { c = { practiceNumber: k, wallMs: 0, serverMs: 0, clientInputHashMs: 0 }; d.cycles.push(c); }
  return c;
}
export function practiceTournament(d: PracticeDiagnostics, kind: PracticeTournamentDiagnostic['kind'], k: number): PracticeTournamentDiagnostic {
  let t = d.tournaments.find(x => x.kind === kind && x.practiceNumber === k);
  if (!t) { t = { kind, practiceNumber: k, ...workCounters([]), checkpointMs: 0, requestBytes: 0, responseBytes: 0 }; d.tournaments.push(t); }
  return t;
}
export function practiceSummary(d: PracticeDiagnostics) {
  const sum = (xs: readonly number[]) => xs.reduce((a, b) => a + b, 0);
  const group = (lo: number, hi: number) => {
    const ts = d.tournaments.filter(t => t.practiceNumber >= lo && t.practiceNumber <= hi && t.worker);
    const ms = sum(ts.map(t => t.worker?.computeMs ?? 0));
    return { count: ts.length, averageComputeMs: ts.length ? ms / ts.length : undefined,
      adjustedWorkPerSecond: ms > 0 ? sum(ts.map(t => t.worker?.executed.adjustedWork ?? 0)) * 1000 / ms : undefined };
  };
  const playComputeMs = sum(d.tournaments.map(t => t.worker?.computeMs ?? 0));
  const playWallMs = sum(d.tournaments.map(t => t.worker?.workerWallMs ?? 0));
  const populationComputeMs = sum(d.cycles.map(c => (c.descendants?.computeMs ?? 0) + (c.next?.computeMs ?? 0)));
  const fingerprintMs = sum(d.cycles.map(c => (c.descendants?.fingerprintMs ?? 0) + (c.next?.fingerprintMs ?? 0)));
  const serverMs = sum(d.cycles.map(c => c.serverMs)), wallMs = sum(d.cycles.map(c => c.wallMs));
  return { playComputeMs, playWallMs, populationComputeMs, fingerprintMs, workerComputeMs: playComputeMs + populationComputeMs + fingerprintMs,
    serverMs, overheadMs: Math.max(0, wallMs - playWallMs),
    unclassifiedMs: Math.max(0, wallMs - playComputeMs - populationComputeMs - fingerprintMs - serverMs),
    cacheHits: d.tournaments.filter(t => t.input?.source === 'cache').length, early: group(1, 4), late: group(13, 16) };
}
export function diagnosticBytes(value: unknown): number {
  return new TextEncoder().encode(JSON.stringify(value) ?? '').byteLength;
}