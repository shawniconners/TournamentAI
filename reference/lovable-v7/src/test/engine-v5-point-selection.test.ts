// @vitest-environment node
import { describe, it, expect, vi } from 'vitest';
import { selectPointBall, ballAt, validateHoppers, realMatchRunner, shootoutBalls } from '../lib/tournament/placement';
import { ballScheduleVersionFor, type Side, type TournamentInput } from '../lib/tournament/types';
import { stream } from '../lib/engine/random';
import { feltNum } from '../lib/racket/felt';
import * as tennis from '../lib/tournament/tennis';
import golden from './fixtures/runner-v5-golden.json';
import { G5_HOPPERS, G5_SEED, pointVectors } from './runner-v5-golden';
import { SMALL_BASE } from './v2-history';
describe('random-point-v1 selection', () => {
  it('pins several independent match/point vectors and exact repeatability', () => {
    expect(pointVectors()).toEqual(golden.selector.vectors);
    expect(pointVectors()).toEqual(pointVectors());
    expect(pointVectors()[0]?.draws).not.toEqual(pointVectors()[1]?.draws);
  });
  it('allows consecutive repeated Balls with replacement', () => {
    const draws = golden.selector.vectors[0]?.draws;
    if (!draws) throw Error('missing vector');
    const repeat = draws.find((d, i) => i > 0 && d.ballId === draws[i - 1]?.ballId && d.hopperId === draws[i - 1]?.hopperId);
    if (!repeat) throw Error('missing consecutive repeat');
    const prev = selectPointBall(G5_SEED, golden.selector.vectors[0]?.matchId ?? '', repeat.pointIndex - 1, G5_HOPPERS);
    const next = selectPointBall(G5_SEED, golden.selector.vectors[0]?.matchId ?? '', repeat.pointIndex, G5_HOPPERS);
    expect([prev.hopperId, prev.ballId]).toEqual([next.hopperId, next.ballId]);
  });
  it('draws Hopper first, then its Ball: unequal lengths never become a pooled index', () => {
    const counts = [0, 0], lengths = [1, 5];
    for (let i = 0; i < 10000; i++) {
      const rng = stream(G5_SEED, `unequal/point/${i}/random-point-v1`), hi = rng.uniformInt(2), bi = rng.uniformInt(lengths[hi] ?? 0);
      const d = selectPointBall(G5_SEED, 'unequal', i, G5_HOPPERS);
      expect([d.hopperIndex, d.ballIndex]).toEqual([hi, bi]);
      counts[hi] = (counts[hi] ?? 0) + 1;
    }
    expect(counts[0]).toBeGreaterThan(4700); expect(counts[0]).toBeLessThan(5300);
  });
  it('preserves array order, normalizes values and rejects sealed/invalid fields', () => {
    const reordered = [...G5_HOPPERS].reverse(), d = selectPointBall(G5_SEED, 'a', 0, reordered);
    expect(d.hopperId).toBe(reordered[d.hopperIndex]?.id);
    expect(d.values[0]).toBe(feltNum(reordered[d.hopperIndex]?.balls[d.ballIndex]?.values[0] ?? 0));
    expect(() => selectPointBall(G5_SEED, 'a', -1, G5_HOPPERS)).toThrow('point index');
    expect(() => selectPointBall(G5_SEED, 'a', 0, [])).toThrow();
    expect(() => selectPointBall(G5_SEED, 'a', 0, [{ id: 'h', balls: [{ id: 'b', stage: 'championship', values: Array(100).fill(1) }] }])).toThrow('Sealed');
    expect(() => validateHoppers([{ id: 'h', balls: [{ id: 'b', stage: 'practice', values: Array(100).fill(NaN) }] }])).toThrow('valid');
    expect(() => selectPointBall(G5_SEED, 'a', 0, [{ id: 'h', balls: [{ id: 'b', stage: 'practice', values: [1] }] }])).toThrow('Invalid');
  });
  it('routes normal and tiebreak continuous point indices through v6 in all competitive identities; v5 stays balanced', () => {
    for (const stage of ['practice', 'championship'] as const) for (const id of stage === 'practice' ? ['practice-main/1', 'practice-qualifier/1'] : ['championship/1']) {
      const input: TournamentInput = { ...SMALL_BASE, playerCount: 2, stage, hoppers: G5_HOPPERS.map(h => ({ ...h, balls: h.balls.map(b => ({ ...b, stage })) })) };
      const spy = vi.spyOn(tennis, 'playTennis').mockImplementation((_server, point, period) => {
        expect(period).toBeUndefined();
        for (const i of [0, 1, 72, 199, 200]) point(0, i);
        return { winner: 0, sets: [3, 0], setScores: [], stats: tennis.emptyStats(), ending: { kind: 'normal' } };
      });
      const pointSpy = vi.spyOn(tennis, 'playPoint').mockReturnValue({ winner: 0, reason: 'ace', shots: 1 });
      try {
        realMatchRunner(input)(id, [0, 1]);
        expect(pointSpy.mock.calls.map(c => c[2])).toEqual([0, 1, 72, 199, 200].map(i => selectPointBall(input.seed, id, i, input.hoppers, stage).values));
        pointSpy.mockClear(); realMatchRunner(input, undefined, 'tai-tennis-v5')(id, [0, 1]);
        expect(pointSpy.mock.calls.map(c => c[2])).toEqual([0, 1, 72, 199, 200].map(i => ballAt(input.hoppers, i, stage)));
      } finally { spy.mockRestore(); pointSpy.mockRestore(); }
    }
  });
  it('tiebreak shootout remains exhaustive stored order; game coin executes no extra point', () => {
    expect(shootoutBalls(G5_HOPPERS).map(b => b.ballId)).toEqual(['s0', 'l0', 'l1', 'l2', 'l3', 'l4']);
    const visited: number[] = [];
    tennis.playTennis(0, (_s, i) => { visited.push(i); return { winner: (i % 2) as Side, reason: 'ace', shots: 1 }; }, undefined,
      () => ({ winner: 0, ending: { kind: 'deadlock-coinflip', triggerScore: [100, 100], ballsExamined: 6, coin: 'heads' } }),
      () => { expect(visited.length % 204).toBe(0); return { winner: 0, coin: 'heads' }; });
    expect(visited).toEqual(Array.from({ length: 18 * 204 }, (_, i) => i));
    expect(ballScheduleVersionFor('tai-tennis-v6')).toBe('random-point-v1');
    expect(ballScheduleVersionFor('tai-tennis-v5')).toBe('balanced-round-robin-v1');
  });
  it('real tiebreak reaches 100-100 on continuous indices, then exhausts each stored Ball without another draw', () => {
    const pointIndices: number[] = [], shootoutValues: number[] = [];
    const result = tennis.playTennis(0, (server, i) => {
      pointIndices.push(i);
      selectPointBall(G5_SEED, 'tiebreak-match', i, G5_HOPPERS);
      // Twelve service-winning games (48 points), then a 200-point alternating tiebreak.
      return { winner: i % 248 < 48 ? server : ((i % 248 - 48) % 2) as Side, reason: 'ace', shots: 1 };
    }, undefined, set => {
      const racket = { constants: [0], variables: [0], instructions: [{ op: 0, dst: 0, a: 0, b: 0 }] };
      return tennis.deadlockShootout([structuredClone(racket), structuredClone(racket)], { codeLines: 1, constants: 1, variables: 1 }, shootoutBalls(G5_HOPPERS), G5_SEED, `tiebreak-match/set/${set}`, (_r, _s, visible, previous, vars) => {
        expect(previous).toBe(0); shootoutValues.push(visible[0] ?? NaN);
        return { variables: [...vars], shot: 0 };
      }, true);
    });
    expect(result.setScores.every(s => s.tiebreak?.[0] === 100 && s.tiebreak[1] === 100)).toBe(true);
    expect(pointIndices).toEqual(Array.from({ length: result.setScores.length * 248 }, (_, i) => i));
    const perSet = [0.1, 1, 2, 3, 4, 5].flatMap(v => [feltNum(v), feltNum(v)]);
    expect(shootoutValues).toEqual(result.setScores.flatMap(() => perSet));
  });
});
