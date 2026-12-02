// @vitest-environment node
import { describe, expect, it } from 'vitest';
import { deadlockCoin, deadlockShootout, playTennis, type ShotRunner } from '../lib/tournament/tennis';
import { initialCheckpoint, runPlacementRound, shootoutBalls } from '../lib/tournament/placement';
import { validateCheckpoint } from '../lib/tournament/validation';
import { coinToss, tiebreakDeadlockCoin } from '../lib/tournament/tennis';
import { DEADLOCK_TIEBREAK_SCORE, TAI_TOURNAMENT_VERSION, type ShootoutBall, type Side } from '../lib/tournament/types';
import type { FeltRacket, FeltShape } from '../lib/racket/felt';
const seed = '0123456789abcdef0123456789abcdef', shape = { codeLines: 1, constants: 0, variables: 1 } as FeltShape;
const rk = (name: string) => ({ name, variables: [0] }) as unknown as FeltRacket;
const ball = (i: number, target = 10): ShootoutBall => ({ hopperId: 'h', ballId: `b${i}`, values: [...Array.from({ length: 99 }, () => i), target] });
/** shots[player][ballIndex] = shot, 'x' = runtime error. Ball index is visible value 0. */
const runner = (shots: Record<string, (number | 'x')[]>): ShotRunner => (r, _s, vis, prev, vars) => {
  expect(prev).toBe(0); expect(vars).toEqual([0]);
  const v = shots[(r as unknown as { name: string }).name]![vis[0]!]!;
  if (v === 'x') throw new Error('boom');
  return { variables: [0], shot: v };
};
const P: [FeltRacket, FeltRacket] = [rk('a'), rk('b')];
describe('tai-tennis-v3 set-only deadlock rule', () => {
  it('version is bumped (v3 introduced set-only deadlocks; v5 adds the Deuce #100 game coin under Engine v3)', () => expect(TAI_TOURNAMENT_VERSION).toBe('tai-tennis-v8'));
  it('server-wins-forever reaches exactly 100–100, then the shootout decides (no cycle abort at the Test League 3 period)', () => {
    let calls = 0, resolverCalls = 0;
    const t = playTennis(0, server => { calls++; return { winner: server, reason: 'return-error', shots: 2 }; }, 1543n, () => { resolverCalls++; return { winner: 1, ending: { kind: 'deadlock-shootout', triggerScore: [100, 100], ballsExamined: 3, winningBallIndex: 2, winningHopperId: 'h', winningBallId: 'b2' } }; });
    expect(resolverCalls).toBe(3);
    expect(t.winner).toBe(1); expect(t.sets).toEqual([0, 3]);
    expect(t.setScores.map(s=>s.games)).toEqual([[6,7],[6,7],[6,7]]);
    for (const s of t.setScores) { expect(s.tiebreak).toEqual([DEADLOCK_TIEBREAK_SCORE, DEADLOCK_TIEBREAK_SCORE]); expect(s.deadlock).toMatchObject({winner:1,kind:'deadlock-shootout',ballsExamined:3}); }
    expect(calls).toBe(3*(48 + 200)); expect(t.ending.kind).toBe('normal');
  });
  it('tiny schedule periods no longer false-abort in the tiebreak once the 100–100 cap exists', () => {
    const t = playTennis(0, s => ({ winner: s, reason: 'ace', shots: 1 }), 1n, () => ({ winner: 0, ending: { kind: 'deadlock-coinflip', triggerScore: [100, 100], ballsExamined: 1, coin: 'heads' } }));
    expect(t.sets).toEqual([3,0]); expect(t.setScores.every(s=>s.deadlock?.kind==='deadlock-coinflip')).toBe(true);
  });
  it('normal finite matches never enter the shootout', () => {
    let used = false;
    const t = playTennis(0, (_s, i) => ({ winner: (i % 3 === 0 ? 1 : 0) as Side, reason: 'winner', shots: 2 }), 7n, () => { used = true; throw new Error('no'); });
    expect(used).toBe(false); expect(t.ending).toEqual({ kind: 'normal' }); expect(t.sets[t.winner]).toBe(3);
    expect(t).toEqual(playTennis(0,(_s,i)=>({winner:(i%3===0?1:0) as Side,reason:'winner',shots:2}),7n));
  });
  it('shootout resolves on the first Ball where errors differ', () => {
    const r = deadlockShootout(P, shape, [ball(0)], seed, 'm', runner({ a: [13], b: [8] }));
    expect(r).toEqual({ winner: 1, ending: { kind: 'deadlock-shootout', triggerScore: [100, 100], ballsExamined: 1, winningBallIndex: 0, winningHopperId: 'h', winningBallId: 'b0' } });
  });
  it('exact ties advance to later Balls', () => {
    const r = deadlockShootout(P, shape, [ball(0), ball(1), ball(2)], seed, 'm', runner({ a: [12, 7, 10.5], b: [8, 13, 11] }));
    expect(r.winner).toBe(0); expect(r.ending).toMatchObject({ kind: 'deadlock-shootout', ballsExamined: 3, winningBallIndex: 2, winningBallId: 'b2' });
  });
  it('tie on every Practice Ball once → deterministic deadlock coin flip', () => {
    const balls = [ball(0), ball(1)], shots = runner({ a: [12, 9], b: [8, 11] });
    const a = deadlockShootout(P, shape, balls, seed, 'match-x', shots), b = deadlockShootout(P, shape, balls, seed, 'match-x', shots);
    expect(a).toEqual(b); expect(a.ending).toMatchObject({ kind: 'deadlock-coinflip', ballsExamined: 2 });
    expect(a.winner).toBe(deadlockCoin(seed, 'match-x').winner);
    const winners = new Set(Array.from({ length: 20 }, (_, i) => deadlockCoin(seed, `m${i}`).winner)); expect(winners.size).toBe(2);
  });
  it('one invalid shot loses; both invalid ties and continues', () => {
    expect(deadlockShootout(P, shape, [ball(0)], seed, 'm', runner({ a: ['x'], b: [1e9] })).winner).toBe(1);
    const r = deadlockShootout(P, shape, [ball(0), ball(1)], seed, 'm', runner({ a: ['x', 10], b: ['x', 11] }));
    expect(r.winner).toBe(0); expect(r.ending).toMatchObject({ ballsExamined: 2, winningBallIndex: 1 });
  });
  it('shootout Balls are every Practice Ball exactly once in association then stored order', () => {
    const v = Array(100).fill(1);
    expect(shootoutBalls([{ id: 'h1', balls: [{ id: 'x', stage: 'practice', values: v }, { id: 'y', stage: 'practice', values: v }] }, { id: 'h2', balls: [{ id: 'z', stage: 'practice', values: v }] }]).map(b => `${b.hopperId}/${b.ballId}`)).toEqual(['h1/x', 'h1/y', 'h2/z']);
  });
  it('checkpoint validation accepts recorded deadlock endings and rejects a forged coin', () => {
    const mk = (forge: boolean) => runPlacementRound(initialCheckpoint(2, seed), 2, (id, players) => {
      const c = deadlockCoin(seed, id), coin = forge ? (c.coin === 'heads' ? 'tails' : 'heads') : c.coin;
      return { ...coinToss(seed, id), winner: players[c.winner], loser: players[c.winner === 0 ? 1 : 0], sets: [0, 0], setScores: [{ games: [6, 6], tiebreak: [100, 100] }], stats: { totalPoints: 248, aces: [0, 0], winners: [0, 0], returnErrors: [124, 124], runtimeErrors: [0, 0], totalShots: 496, maxRally: 2 }, ending: { kind: 'deadlock-coinflip', triggerScore: [100, 100], ballsExamined: 5, coin } };
    });
    expect(validateCheckpoint(mk(false), 2, seed, 'tai-tennis-v2').matches[0]?.ending.kind).toBe('deadlock-coinflip');
    expect(() => validateCheckpoint(mk(true), 2, seed, 'tai-tennis-v2')).toThrow('coin');
    expect(() => validateCheckpoint(mk(false),2,seed)).toThrow('historical');
  });
  it('winning a deadlock set does not prevent losing the match; next-set server is the tiebreak first-server receiver', () => {
    const servers: Side[]=[];
    const t=playTennis(0,(s,i)=>{servers.push(s);return {winner:i<248?s:1,reason:'winner',shots:1};},undefined,()=>({winner:0,ending:{kind:'deadlock-shootout',triggerScore:[100,100],ballsExamined:1,winningBallIndex:0,winningHopperId:'h',winningBallId:'b0'}}));
    expect(t.sets).toEqual([1,3]); expect(t.winner).toBe(1);
    expect(t.setScores.map(s=>s.games)).toEqual([[7,6],[0,6],[0,6],[0,6]]);
    expect(servers[48]).toBe(0); expect(servers[248]).toBe(1);
  });
  it('later deadlock sets have independent metadata and receive set-specific deterministic coins', () => {
    const seen:number[]=[];
    const t=playTennis(0,s=>({winner:s,reason:'ace',shots:1}),1n,setNumber=>{
      seen.push(setNumber); const c=deadlockCoin(seed,`m/set/${setNumber}`);
      return {winner:c.winner,ending:{kind:'deadlock-coinflip',triggerScore:[100,100],ballsExamined:2,coin:c.coin}};
    });
    expect(t.sets[t.winner]).toBe(3); expect(seen).toEqual(Array.from({length:t.setScores.length},(_,i)=>i+1));
    t.setScores.forEach((s,i)=>expect(s.deadlock).toMatchObject({...deadlockCoin(seed,`m/set/${i+1}`),kind:'deadlock-coinflip',ballsExamined:2}));
    expect(playTennis(0,s=>({winner:s,reason:'ace',shots:1}),1n,n=>{const c=deadlockCoin(seed,`m/set/${n}`);return {winner:c.winner,ending:{kind:'deadlock-coinflip',triggerScore:[100,100],ballsExamined:2,coin:c.coin}};})).toEqual(t);
  });
  it('v3 per-set coin results survive checkpoints, final validation and stable hashes; forged metadata fails', async () => {
    const { finalResult }=await import('../lib/tournament/placement'); const { validateResult,hashValue }=await import('../lib/tournament/validation');
    const cp=runPlacementRound(initialCheckpoint(2,seed),2,(id,players)=>{
      const toss=coinToss(seed,id);const t=playTennis(toss.firstServer,s=>({winner:s,reason:'ace',shots:1}),1n,n=>{const c=deadlockCoin(seed,`${id}/set/${n}`);return {winner:c.winner,ending:{kind:'deadlock-coinflip',triggerScore:[100,100],ballsExamined:2,coin:c.coin}};});
      return {...t,...toss,winner:players[t.winner],loser:players[t.winner===0?1:0]};
    });
    expect(validateCheckpoint(cp,2,seed,'tai-tennis-v6')).toEqual(cp);const result=finalResult(cp,2);expect(validateResult(result,cp,2,seed,'tai-tennis-v6')).toEqual(result);
    // tai-tennis-v7 forbids Ball-shootout-era deadlock kinds; earlier rules forbid the v7 set coin.
    expect(()=>validateCheckpoint(cp,2,seed)).toThrow('Tiebreak deadlock kind');
    const v7=runPlacementRound(initialCheckpoint(2,seed),2,(id,players)=>{ const toss=coinToss(seed,id), t=playTennis(toss.firstServer,s=>({winner:s,reason:'ace',shots:1}),undefined,n=>tiebreakDeadlockCoin(seed,id,n)); return {...t,...toss,winner:players[t.winner],loser:players[t.winner===0?1:0]}; });
    expect(v7.matches[0]?.setScores.every(s=>s.deadlock?.kind==='tiebreak-coin')).toBe(true);
    expect(validateCheckpoint(v7,2,seed,'tai-tennis-v7')).toEqual(v7);
    expect(()=>validateCheckpoint(v7,2,seed,'tai-tennis-v6')).toThrow('Tiebreak deadlock kind');
    const forged=structuredClone(v7), fd=forged.matches[0]?.setScores[0]?.deadlock; if(fd?.kind==='tiebreak-coin') fd.coin=fd.coin==='heads'?'tails':'heads';
    expect(()=>validateCheckpoint(forged,2,seed,'tai-tennis-v7')).toThrow('Invalid tiebreak deadlock coin');
    expect(await hashValue(result)).toBe(await hashValue(JSON.parse(JSON.stringify(result))));
    const bad=structuredClone(cp), d=bad.matches[0]?.setScores[0]?.deadlock; if(d?.kind==='deadlock-coinflip')d.coin=d.coin==='heads'?'tails':'heads';
    expect(()=>validateCheckpoint(bad,2,seed,'tai-tennis-v6')).toThrow('coin');
    expect(()=>validateCheckpoint(cp,2,seed,'tai-tennis-v2')).toThrow('require v3');
  });
});
