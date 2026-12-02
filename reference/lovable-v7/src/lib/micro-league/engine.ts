import { microConfigSchema, MICRO_VERSION, type MicroInput, type MicroResult } from './config';
import { assertInitializationProfile } from '../engine/initialization';
import { createInitialPlayer, type Player } from '../engine/player';
import { reproducePlayer, REPRODUCTION_VERSION } from '../engine/reproduction';
import { canonicalPlayer } from '../engine/population';
import { fileSha256 } from '../lab/stage-files';
import { canonical } from '../tournament/validation';
import { randomBallAt, validateHoppers } from '../tournament/placement';
import { coinToss, gameDeadlockCoin, tiebreakDeadlockCoin, playPoint, playTennis } from '../tournament/tennis';
import { V8_TENNIS_RULES, HISTORICAL_TENNIS_RULES, type TournamentHopper, type TournamentStage } from '../tournament/types';
import type { MicroDiagnostics } from './diagnostics';

type Slot = { identity: string; player: Player };
/** One current pair only. No ChainView, lineage tree, checkpoint, consumed set or retained matches. */
export class MicroEngine {
  private field: [Slot, Slot];
  completed = 0;
  private totals = { matches: 0, points: 0, shots: 0, runtimeErrors: 0 };
  constructor(readonly input: MicroInput, private readonly pulse: () => void = () => {}, private readonly diagnostics?: MicroDiagnostics) {
    microConfigSchema.parse(input.config);
    if ((input.version !== MICRO_VERSION && input.version !== 'micro-league-v1') || input.source.hopperId !== input.config.hopperId || input.practice.id !== input.config.hopperId || input.championship.id !== input.config.hopperId) throw new Error('Micro source mismatch.');
    validateHoppers([input.practice], 'practice'); validateHoppers([input.championship], 'championship');
    const profile = assertInitializationProfile(input.birth.initialization, input.config.shape);
    if (profile.sources.length !== 1 || profile.sources[0]?.hopperId !== input.config.hopperId || input.birth.diversityPasses !== input.config.diversityPasses) throw new Error('Micro initialization mismatch.');
    this.field = [0, 1].map(i => ({ identity: `original/${i}`, player: createInitialPlayer(input.config.shape, input.birth, input.config.seed, i) })) as [Slot, Slot];
  }
  /** Structural diagnostic, not heap measurement: constant retained slots, independent of cycle count. */
  boundedState() { return { activePlayers: this.field.length, retainedMatches: 0, retainedCycles: 0, ballCount: this.input.practice.balls.length + this.input.championship.balls.length, identities: this.field.map(p => p.identity) }; }
  private match(a: Slot, b: Slot, id: string, hopper: TournamentHopper, stage: TournamentStage) {
    const { seed, shape } = this.input.config;
    const rules = this.input.version === MICRO_VERSION ? V8_TENNIS_RULES : HISTORICAL_TENNIS_RULES;
    const toss = coinToss(seed, id);
    const result = playTennis(toss.firstServer, (server, index) => {
      this.pulse();
      return playPoint([a.player.racket, b.player.racket], shape, randomBallAt(seed, id, index, [hopper], stage), server, undefined, undefined, true);
    }, undefined, set => tiebreakDeadlockCoin(seed, id, set, rules.tiebreakCap), (set, game) => gameDeadlockCoin(seed, id, set, game), stage === 'practice' ? this.diagnostics?.observeGame : undefined, rules);
    if (stage === 'practice') this.diagnostics?.match(result.setScores);
    this.totals.matches++; this.totals.points += result.stats.totalPoints; this.totals.shots += result.stats.totalShots;
    this.totals.runtimeErrors += result.stats.runtimeErrors[0] + result.stats.runtimeErrors[1];
    return result;
  }
  cycle() {
    if (this.completed >= this.input.config.cycles) throw new Error('All Practice cycles are complete.');
    const k = this.completed + 1, [a, b] = this.field;
    const practice = this.match(a, b, `practice-main/${k}/round/1/bucket/1-2/pair/0`, this.input.practice, 'practice');
    const winner = practice.winner === 0 ? a : b, loser = practice.winner === 0 ? b : a;
    // Separate micro contract: bounded stable refs, no historical result/entry hashes in this key.
    const key = `${this.input.config.seed}|${this.input.version}|parents/${winner.identity}-${loser.identity}|practice-main/${k}/reproduction/pair/0/child/0`;
    const child: Slot = { identity: `child/${k}/0`, player: reproducePlayer(winner.player, loser.player, this.input.config.shape, this.input.birth, key, REPRODUCTION_VERSION) };
    const qualifier = this.match(loser, child, `practice-qualifier/${k}/round/1/bucket/1-2/pair/0`, this.input.practice, 'practice');
    this.field = [winner, qualifier.winner === 0 ? loser : child];
    this.completed = k;
    this.diagnostics?.cycle(k, this.totals.points, this.totals.shots);
  }
  async finish(elapsed: () => number): Promise<MicroResult> {
    if (this.completed !== this.input.config.cycles) throw new Error('Practice is incomplete.');
    const [a, b] = this.field;
    this.diagnostics?.beginChampionship();
    const championship = this.match(a, b, 'championship/1/round/1/bucket/1-2/pair/0', this.input.championship, 'championship');
    this.diagnostics?.endChampionship();
    const champion = championship.winner === 0 ? a : b;
    const championFingerprint = await fileSha256(canonicalPlayer(champion.player));
    const provenanceFingerprint = await fileSha256(canonical({ version: this.input.version, engine: this.input.version === MICRO_VERSION ? 'tai-engine-v7' : 'tai-engine-v6', tennis: this.input.version === MICRO_VERSION ? 'tai-tennis-v8' : 'tai-tennis-v7', config: this.input.config, birth: this.input.birth, source: this.input.source, championFingerprint }));
    return { version: this.input.version, config: this.input.config, source: this.input.source, champion: champion.player, championIdentity: champion.identity, championFingerprint, provenanceFingerprint, completed: this.completed, ...this.totals, championship: { sets: championship.sets, setScores: championship.setScores }, elapsedMs: elapsed() };
  }
}