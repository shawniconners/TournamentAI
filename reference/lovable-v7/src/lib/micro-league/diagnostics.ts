/** TEMPORARY: the only enable/disable switch. Never part of scientific provenance. */
import type { SetScore } from '../tournament/types';
import type { TennisGameObserver } from '../tournament/tennis';
export const MICRO_DIAGNOSTICS_ENABLED = true;
const WINDOW_CYCLES = 10;

function emptyLength() {
  return { matches: 0, sets: 0, games: 0, tiebreaks: 0, trueDeuces: 0, gameCoins: 0, tiebreakCoins: 0,
    maxGamePoints: 0, longGames: 0, normalPoints: 0, tiebreakPoints: 0 };
}

export interface DiagnosticWindow {
  firstCycle: number; lastCycle: number; cycles: number; msPerCycle: number;
  avgPointsPerMatch: number; avgShotsPerMatch: number;
  matches: number; avgSetsPerMatch: number; avgGamesPerMatch: number; avgTiebreaksPerMatch: number;
  avgTrueDeucesPerMatch: number; gameCoins: number; tiebreakCoins: number; maxGamePoints: number; longGames: number;
  avgPointsPerNormalGame: number; avgPointsPerTiebreak: number;
}
export interface MicroDiagnosticsSnapshot {
  phase: 'initializing' | 'Practice' | 'Championship' | 'finalizing' | 'complete';
  first: DiagnosticWindow | null; latest: DiagnosticWindow | null; partial: DiagnosticWindow | null;
  initializationMs: number; practiceMs: number; championshipMs: number | null;
  finalizationMs: number; overallMs: number;
}

/** Three fixed window records/scalars only; no match records, samples, arrays or Sets. */
export class MicroDiagnostics {
  private first: DiagnosticWindow | null = null;
  private latest: DiagnosticWindow | null = null;
  private phase: MicroDiagnosticsSnapshot['phase'] = 'initializing';
  private readonly started: number;
  private practiceStarted = 0;
  private windowStarted = 0;
  private windowCycles = 0;
  private windowPoints = 0;
  private windowShots = 0;
  private length = emptyLength();
  private pendingLength = emptyLength();
  /** Only attached to Practice/Qualifier; scalar arithmetic, no clock or retained game record. */
  readonly observeGame: TennisGameObserver = (kind, points, deuces) => {
    if (kind === 'game') {
      this.pendingLength.trueDeuces += deuces;
      this.pendingLength.normalPoints += points;
      this.pendingLength.maxGamePoints = Math.max(this.pendingLength.maxGamePoints, points);
      if (points >= 30) this.pendingLength.longGames++;
    } else this.pendingLength.tiebreakPoints += points;
  };
  match(setScores: readonly SetScore[]) {
    this.pendingLength.matches++; this.pendingLength.sets += setScores.length;
    for (const set of setScores) {
      this.pendingLength.games += set.games[0] + set.games[1];
      if (set.tiebreak) this.pendingLength.tiebreaks++;
      this.pendingLength.gameCoins += set.gameDeadlocks?.length ?? 0;
      if (set.deadlock?.kind === 'tiebreak-coin') this.pendingLength.tiebreakCoins++;
    }
  }
  private completed = 0;
  private previousPoints = 0;
  private previousShots = 0;
  private initializationMs = 0;
  private practiceMs = 0;
  private championshipStarted = 0;
  private championshipMs: number | null = null;
  private finalizationStarted = 0;
  private finalizationMs = 0;
  private ended: number | null = null;
  constructor(private readonly clock: () => number = () => performance.now()) { this.started = clock(); }
  beginPractice() {
    const now = this.clock(); this.initializationMs = now - this.started;
    this.practiceStarted = now; this.windowStarted = now; this.phase = 'Practice';
  }
  cycle(completed: number, points: number, shots: number) {
    // Commit only complete two-match cycles; in-flight games never skew denominators.
    const a = this.length, b = this.pendingLength;
    a.matches += b.matches; a.sets += b.sets; a.games += b.games; a.tiebreaks += b.tiebreaks;
    a.trueDeuces += b.trueDeuces; a.gameCoins += b.gameCoins; a.tiebreakCoins += b.tiebreakCoins;
    a.maxGamePoints = Math.max(a.maxGamePoints, b.maxGamePoints); a.longGames += b.longGames;
    a.normalPoints += b.normalPoints; a.tiebreakPoints += b.tiebreakPoints;
    this.pendingLength = emptyLength();
    this.completed = completed; this.windowCycles++;
    this.windowPoints += points - this.previousPoints; this.windowShots += shots - this.previousShots;
    this.previousPoints = points; this.previousShots = shots;
    if (this.windowCycles === WINDOW_CYCLES) {
      const now = this.clock(), window = this.window(now);
      if (!this.first) this.first = window;
      this.latest = window;
      this.windowCycles = 0; this.windowPoints = 0; this.windowShots = 0; this.windowStarted = now;
      this.length = emptyLength();
    }
  }
  private window(now: number): DiagnosticWindow {
    const l = this.length, matches = 2 * this.windowCycles, normalGames = l.games - l.tiebreaks;
    return { firstCycle: this.completed - this.windowCycles + 1, lastCycle: this.completed, cycles: this.windowCycles,
      msPerCycle: (now - this.windowStarted) / this.windowCycles,
      avgPointsPerMatch: this.windowPoints / matches, avgShotsPerMatch: this.windowShots / matches,
      matches: l.matches, avgSetsPerMatch: l.sets / matches, avgGamesPerMatch: l.games / matches,
      avgTiebreaksPerMatch: l.tiebreaks / matches, avgTrueDeucesPerMatch: l.trueDeuces / matches,
      gameCoins: l.gameCoins, tiebreakCoins: l.tiebreakCoins, maxGamePoints: l.maxGamePoints, longGames: l.longGames,
      avgPointsPerNormalGame: normalGames ? l.normalPoints / normalGames : 0,
      avgPointsPerTiebreak: l.tiebreaks ? l.tiebreakPoints / l.tiebreaks : 0 };
  }
  beginChampionship() {
    const now = this.clock(); this.practiceMs = now - this.practiceStarted;
    this.championshipStarted = now; this.phase = 'Championship';
  }
  endChampionship() {
    const now = this.clock(); this.championshipMs = now - this.championshipStarted;
    this.finalizationStarted = now; this.phase = 'finalizing';
  }
  finish() {
    this.ended = this.clock(); this.finalizationMs = this.ended - this.finalizationStarted; this.phase = 'complete';
  }
  snapshot(now = this.ended ?? this.clock()): MicroDiagnosticsSnapshot {
    // After Practice, freeze the partial window's endpoint (exclude Championship/hash time).
    const practiceEnd = this.phase === 'Practice' ? now : this.championshipStarted;
    return { phase: this.phase, first: this.first, latest: this.latest,
      partial: this.windowCycles ? this.window(practiceEnd) : null,
      initializationMs: this.initializationMs, practiceMs: this.phase === 'Practice' ? now - this.practiceStarted : this.practiceMs,
      championshipMs: this.championshipMs, finalizationMs: this.finalizationMs, overallMs: now - this.started };
  }
}
export function createMicroDiagnostics(enabled = MICRO_DIAGNOSTICS_ENABLED, clock?: () => number) {
  return enabled ? new MicroDiagnostics(clock) : undefined;
}