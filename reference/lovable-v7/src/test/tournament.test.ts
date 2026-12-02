// @vitest-environment node
import { describe, expect, it } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { stream } from '../lib/engine/random';
import { TOURNAMENT_IDENTITY } from '../lib/tournament/types';
import { executeFelt, executeFeltShot, previousShotAddress, type FeltRacket } from '../lib/racket/felt';
import { ballAt, finalResult, initialCheckpoint, placementRounds, realMatchRunner, runPlacementRound, runTournament, totalMatches, validateHoppers } from '../lib/tournament/placement';
import { coinToss, emptyStats, gameScore, gameWinner, playPoint, playTennis, setWinner, tiebreakServer, tiebreakWinner } from '../lib/tournament/tennis';
import { validateAdvance, validateCheckpoint, validateResult, hashValue } from '../lib/tournament/validation';
import type { MatchRunner } from '../lib/tournament/placement';
import type { TournamentInput } from '../lib/tournament/types';
const shape={codeLines:1,constants:1,variables:1}, seed='44c07baa27a876207d66bbc790e0c3ae';
const racket = (value:number): FeltRacket => ({ instructions:[{op:0,dst:0,a:99,b:previousShotAddress(shape)}],constants:[value],variables:[0] });
const ball=(target:number)=>[...Array(99).fill(0),target];
export const smallInput: TournamentInput = { seed,shape,birth:{constantMin:1,constantMax:2,variableMin:1,variableMax:2,diversityPasses:0},playerCount:8,hoppers:[{id:'a',balls:Array.from({length:31},(_,i)=>({id:String(i),stage:'practice' as const,values:Array.from({length:100},(_,j)=>Math.sin(i*101+j)*20)}))}] };
export const stubRunner: MatchRunner = (id,players) => { const winner=Math.min(...players), loser=Math.max(...players), side=players[0]===winner ? 0 : 1; return { ...coinToss(seed,id),winner,loser,sets:side===0?[3,0]:[0,3],setScores:Array.from({length:3},()=>({games:side===0?[6,0] as [number,number]:[0,6] as [number,number],tiebreak:null})),stats:{...emptyStats(),totalPoints:72,totalShots:144,maxRally:2,returnErrors:side===0?[0,72]:[72,0]},ending:{kind:'normal'} }; };
const stubTournament=(n:number)=>{let cp=initialCheckpoint(n,seed);while(cp.completedRound<placementRounds(n))cp=runPlacementRound(cp,n,stubRunner);return finalResult(cp,n);};
describe('stateful Felt and point rules',()=>{
 it('keeps Variables across shots while fresh executeFelt resets',()=>{const r: FeltRacket={instructions:[{op:0,dst:0,a:100,b:99}],constants:[1],variables:[0]};const first=executeFeltShot(r,shape,ball(0).slice(0,99),0,r.variables);expect(first.shot).toBe(1);expect(executeFeltShot(r,shape,ball(0).slice(0,99),0,first.variables).shot).toBe(2);expect(executeFelt(r,shape,ball(0).slice(0,99)).shot).toBe(1);expect(r.variables).toEqual([0]);expect(()=>executeFeltShot(r,shape,ball(0).slice(0,99),0,[NaN])).toThrow();});
 it('serve exactness is ace, first PreviousShot is zero',()=>expect(playPoint([racket(10),racket(3)],shape,ball(10),0)).toEqual({winner:0,reason:'ace',shots:1}));
 it('receiver exactness is winner on same Ball',()=>expect(playPoint([racket(3),racket(7)],shape,ball(10),0)).toEqual({winner:1,reason:'winner',shots:2}));
 it('strictly closer legal return alternates and persists point Variables',()=>{const seen:{side:number;prev:number;vars:number}[]=[];const rs=[racket(0),racket(1)] as [FeltRacket,FeltRacket];const p=playPoint(rs,shape,ball(10),0,(r,_s,_b,prev,vars)=>{const side=r.constants[0]??-1;seen.push({side,prev,vars:vars[0]??-1});const shots=[0,4,7,10];return {variables:[(vars[0]??0)+1],shot:shots[seen.length-1]??10};});expect(p).toEqual({winner:1,reason:'winner',shots:4});expect(seen).toEqual([{side:0,prev:0,vars:0},{side:1,prev:0,vars:0},{side:0,prev:4,vars:1},{side:1,prev:7,vars:1}]);});
 for(const returnShot of [0,20,25])it(`equal/worse ${returnShot} loses`,()=>{let call=0;expect(playPoint([racket(0),racket(0)],shape,ball(10),0,(_r,_s,_b,_p,v)=>({variables:[...v],shot:call++===0?0:returnShot}))).toEqual({winner:0,reason:'return-error',shots:2});});
 it('invalid runtime/output loses deterministically',()=>expect(playPoint([racket(0),racket(0)],shape,ball(10),0,()=>{throw Error('invalid');})).toEqual({winner:1,reason:'runtime-error',shots:1}));
 it('rally guard aborts rather than scoring',()=>{let call=0;expect(()=>playPoint([racket(0),racket(0)],shape,ball(10),0,(_r,_s,_b,_p,v)=>({variables:[...v],shot:call++}),3)).toThrow('tripwire');});
 it('normalizes visible and target float32 boundaries consistently',()=>{const v=ball(1.00000001);v[0]=1.00000001;expect(playPoint([racket(0),racket(0)],shape,v,0,(_r,_s,b,_p,vars)=>({variables:[...vars],shot:b[0]??0})).reason).toBe('ace');});
});
describe('locked tennis scoring and service',()=>{
 it('Love 15 30 40 deuce advantage and two-point game margin',()=>{expect(gameScore([0,0])).toEqual(['Love','Love']);expect(gameScore([1,2])).toEqual(['15','30']);expect(gameScore([3,2])).toEqual(['40','30']);expect(gameScore([3,3])).toEqual(['Deuce','Deuce']);expect(gameScore([4,3])).toEqual(['Advantage','40']);expect(gameWinner([4,3])).toBeNull();expect(gameWinner([5,3])).toBe(0);});
 it('sets require six games and two-game margin',()=>{expect(setWinner([6,4])).toBe(0);expect(setWinner([6,5])).toBeNull();expect(setWinner([7,5])).toBe(0);expect(setWinner([6,6])).toBeNull();});
 it('tiebreak requires seven and two-point margin',()=>{expect(tiebreakWinner([7,5])).toBe(0);expect(tiebreakWinner([7,6])).toBeNull();expect(tiebreakWinner([9,7])).toBe(0);});
 it('exact tiebreak serve sequence',()=>{expect(Array.from({length:11},(_,i)=>tiebreakServer(i,0))).toEqual([0,1,1,0,0,1,1,0,0,1,1]);expect(Array.from({length:7},(_,i)=>tiebreakServer(i,1))).toEqual([1,0,0,1,1,0,0]);});
 it('best of five ends at three, service carries after odd-game set',()=>{const servers:number[]=[];let game=0,inGame=0;const t=playTennis(0,(server)=>{servers.push(server);const winner=(game===1?1:0) as 0|1;if(++inGame===4){inGame=0;game++;}return {winner,reason:'winner',shots:2};});expect(t.sets).toEqual([3,0]);expect(t.setScores.map(s=>s.games)).toEqual([[6,1],[6,0],[6,0]]);expect(servers.filter((_,i)=>i%4===0).slice(0,8)).toEqual([0,1,0,1,0,1,0,1]);});
 it('6–6 invokes standard tiebreak; first server receives next set',()=>{const calls:{server:number;point:number}[]=[];let p=0;const t=playTennis(0,server=>{calls.push({server,point:p});let winner:0|1;if(p<48)winner=(Math.floor(p/4)%2) as 0|1;else winner=0;p++;return {winner,reason:'winner',shots:2};});expect(t.setScores[0]).toEqual({games:[7,6],tiebreak:[7,0]});expect(calls.slice(48,55).map(c=>c.server)).toEqual([0,1,1,0,0,1,1]);expect(calls[55]?.server).toBe(1);expect(t.sets).toEqual([3,0]);});
 it('coin is deterministic, Heads=Player1 and Tails=Player2, both possible',()=>{expect(coinToss(seed,'m')).toEqual(coinToss(seed,'m'));const tosses=Array.from({length:50},(_,i)=>coinToss(String(i),'m'));expect(new Set(tosses.map(t=>t.toss)).size).toBe(2);for(const t of tosses)expect(t.firstServer).toBe(t.toss==='heads'?0:1);});
});
describe('Practice schedule and full placement',()=>{
 it('balanced Hoppers, stored order and wrap, independent match restart',()=>{const hs=[{id:'a',balls:[{id:'a0',stage:'practice' as const,values:ball(10)},{id:'a1',stage:'practice' as const,values:ball(20)}]},{id:'b',balls:[{id:'b0',stage:'practice' as const,values:ball(30)}]}];expect(Array.from({length:8},(_,i)=>ballAt(hs,i)[99])).toEqual([10,30,20,30,10,30,20,30]);expect(ballAt(hs,0)).toEqual(ballAt(hs,0));});
 it('sealed/empty Hopper payloads rejected',()=>{expect(()=>validateHoppers([])).toThrow();expect(()=>validateHoppers([{id:'x',balls:[]}])).toThrow();expect(()=>validateHoppers([{id:'x',balls:[{id:'b',stage:'championship' as 'practice',values:ball(1)}]}])).toThrow();});
 for(const n of [2,4,8,64])it(`ranks all ${n}, each plays log2(N), formula exact`,()=>{const r=stubTournament(n);expect(r.ranking.map(x=>x.rank)).toEqual(Array.from({length:n},(_,i)=>i+1));expect(r.ranking.map(x=>x.playerIndex).sort((a,b)=>a-b)).toEqual(Array.from({length:n},(_,i)=>i));expect(r.matches).toHaveLength(n/2*Math.log2(n));for(let i=0;i<n;i++)expect(r.matches.filter(m=>m.players.includes(i))).toHaveLength(Math.log2(n));for(let round=1;round<=Math.log2(n);round++)expect(r.matches.filter(m=>m.round===round)).toHaveLength(n/2);expect(validateCheckpoint({completedRound:r.completedRound,buckets:r.buckets,matches:r.matches},n,seed,'tai-tennis-v7').matches.length).toBe(totalMatches(n));});
 it('same inputs deep-identical, different seeds have identical bracket positions',()=>{expect(runTournament(smallInput)).toEqual(runTournament(smallInput));for(const n of [2,4,8,16,64,524288])expect(initialCheckpoint(n,seed)).toEqual(initialCheckpoint(n,'different'));});
 for (const [n, order] of [[2,[1,2]],[4,[1,4,2,3]],[8,[1,8,4,5,2,7,3,6]],[16,[1,16,8,9,4,13,5,12,2,15,7,10,3,14,6,11]]] as const)
   it(`canonical ${n}-Player seed layout`,()=>expect(initialCheckpoint(n,seed).buckets[0]?.players.map(i=>i+1)).toEqual(order));
 it('higher seeds win into exact ranking with correctly separated winners and loser buckets',()=>{
   const r=stubTournament(8), pairs=(round:number,start:number)=>r.matches.filter(m=>m.round===round&&m.interval[0]===start).map(m=>m.players.map(i=>i+1));
   expect(pairs(1,1)).toEqual([[1,8],[4,5],[2,7],[3,6]]);
   expect(pairs(2,1)).toEqual([[1,4],[2,3]]);
   expect(pairs(2,5)).toEqual([[8,5],[7,6]]);
   expect(pairs(3,1)).toEqual([[1,2]]);
   expect(r.ranking).toEqual(Array.from({length:8},(_,i)=>({rank:i+1,playerIndex:i})));
   expect(r.matches).toHaveLength(12);
 });
 it('historical shuffled checkpoints/results remain readable and hash unchanged; cannot switch brackets on advance',async()=>{
   const n=8, players=Array.from({length:n},(_,i)=>i), rng=stream(seed,`${TOURNAMENT_IDENTITY}/seeding`);
   for(let i=n-1;i>0;i--){const j=rng.uniformInt(i+1),a=players[i],b=players[j];if(a===undefined||b===undefined)throw Error('fixture');players[i]=b;players[j]=a;}
   const zero={completedRound:0,buckets:[{start:1,players}],matches:[]};
   expect(zero).not.toEqual(initialCheckpoint(n,seed));expect(validateCheckpoint(zero,n,seed,'tai-tennis-v7')).toEqual(zero);
   let cp=zero as ReturnType<typeof initialCheckpoint>;
   for(let round=0;round<3;round++){const next=runPlacementRound(cp,n,stubRunner);expect(validateAdvance(cp,next,n,seed,'tai-tennis-v7')).toEqual(next);cp=next;}
   const result=finalResult(cp,n), before=JSON.stringify(result), hash=await hashValue(result);
   for(const version of ['tai-tennis-v1','tai-tennis-v2','tai-tennis-v3'] as const){expect(validateResult(result,cp,n,seed,version)).toEqual(result);expect(await hashValue(result)).toBe(hash);}
   expect(JSON.stringify(result)).toBe(before);
   expect(()=>validateAdvance(zero,runPlacementRound(initialCheckpoint(n,seed),n,stubRunner),n,seed,'tai-tennis-v7')).toThrow('initial bracket');
   const bad=structuredClone(zero);bad.buckets[0]?.players.reverse();expect(()=>validateCheckpoint(bad,n,seed,'tai-tennis-v7')).toThrow('initial bracket');
 });
 it('resume at round boundary equals uninterrupted real tournament',()=>{const cp=runPlacementRound(initialCheckpoint(8,seed),8,realMatchRunner(smallInput));expect(runTournament(smallInput,cp)).toEqual(runTournament(smallInput));});
 it('checkpoint advances one round and rejects corruption/rank duplicates',()=>{const zero=initialCheckpoint(8,seed),one=runPlacementRound(zero,8,stubRunner),two=runPlacementRound(one,8,stubRunner);expect(validateAdvance(zero,one,8,seed,'tai-tennis-v7')).toEqual(one);expect(()=>validateAdvance(zero,two,8,seed,'tai-tennis-v7')).toThrow();const bad=structuredClone(one);bad.buckets[0]?.players.fill(0);expect(()=>validateCheckpoint(bad,8,seed,'tai-tennis-v7')).toThrow();const r=stubTournament(8),cp={completedRound:r.completedRound,buckets:r.buckets,matches:r.matches};expect(validateResult(r,cp,8,seed,'tai-tennis-v7')).toEqual(r);expect(()=>validateResult({...r,ranking:r.ranking.map(x=>({...x,playerIndex:0}))},cp,8,seed,'tai-tennis-v7')).toThrow();});
 it('hash canonical result is stable',async()=>expect(await hashValue({b:1,a:2})).toBe(await hashValue({a:2,b:1})));
 it('pure engine has no nondeterministic randomness or DOM/cloud dependencies',()=>{for(const name of readdirSync('src/lib/tournament').filter(n=>n.endsWith('.ts')&&!n.endsWith('.worker.ts')))expect(readFileSync(`src/lib/tournament/${name}`,'utf8')).not.toMatch(/Math\.random\s*\(|localStorage|supabase|document\./);});
});
