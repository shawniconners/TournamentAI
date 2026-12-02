// @vitest-environment node
import { describe, expect, it } from 'vitest';
import { createInitialPlayer, assertPlayer, structuralCount } from '../lib/engine/player';
import { inherit, mutate, REPRODUCTION_VERSION_V1 as REPRODUCTION_VERSION, reproducePlayer } from '../lib/engine/reproduction';
import { canonical } from '../lib/tournament/validation';
const spec={shape:{codeLines:4,constants:2,variables:2},birth:{constantMin:-2,constantMax:2,variableMin:-3,variableMax:3,diversityPasses:4},seed:'0123456789abcdef0123456789abcdef'};
describe('reproduction v1 locked integer phases',()=>{
  const s=spec.shape,n=structuralCount(s),a=createInitialPlayer(s,{...spec.birth,diversityPasses:0},spec.seed,0),b=createInitialPlayer(s,{...spec.birth,diversityPasses:0},spec.seed,1);
  const only=(i:number)=>Array.from({length:n},(_,j)=>j===i?n:0);
  it('higher DNA inherits exact corresponding elements and independent max arrays normalize',()=>{
    const A=structuredClone(a),B=structuredClone(b);A.dna=only(0);B.dna=only(7);A.mutation.racketSwap=only(1);B.mutation.racketSwap=only(6);A.mutation.racketReplace=only(2);B.mutation.racketReplace=only(5);
    const child=inherit(A,B,s,'inherit-key',REPRODUCTION_VERSION);
    expect(child.dna).toEqual([4,0,0,0,0,0,0,4]);expect(child.racket.instructions[0]).toEqual(A.racket.instructions[0]);expect(child.racket.variables[1]).toBe(B.racket.variables[1]);
    expect(child.mutation.racketSwap).toEqual([0,4,0,0,0,0,4,0]);expect(child.mutation.racketReplace).toEqual([0,0,4,0,0,4,0,0]);expect(child.mutation.dnaRedistribute).toEqual(Array(n).fill(1));
  });
  it('per-position deterministic ties and valid many-shape descendants',()=>{
    const same=inherit(a,b,s,'ties',REPRODUCTION_VERSION);expect(inherit(a,b,s,'ties',REPRODUCTION_VERSION)).toEqual(same);
    expect(new Set(Array.from({length:15},(_,i)=>canonical(inherit(a,b,s,`ties/${i}`,REPRODUCTION_VERSION)))).size).toBeGreaterThan(1);
    for(const shape of [{codeLines:1,constants:1,variables:1},{codeLines:0,constants:0,variables:1},{codeLines:9,constants:1,variables:3},{codeLines:30,constants:5,variables:1}])for(let i=0;i<40;i++) {
      const A=createInitialPlayer(shape,spec.birth,spec.seed,i),B=createInitialPlayer(shape,spec.birth,spec.seed,i+1),child=reproducePlayer(A,B,shape,spec.birth,`child/${i}`,REPRODUCTION_VERSION);
      expect(assertPlayer(child,shape)).toBe(child);for(const w of [child.dna,...Object.values(child.mutation)])expect(w.reduce((x,y)=>x+y,0)).toBe(structuralCount(shape));
    }
  });
  it('same-kind SWAP, same-kind REPLACE and current DNA pair conservation',()=>{
    const p=structuredClone(a);p.mutation={racketSwap:only(4),racketReplace:only(0),dnaRedistribute:only(7)};
    const child=mutate(p,s,spec.birth,'swap',REPRODUCTION_VERSION);
    expect(child.racket.constants).toEqual([...p.racket.constants].reverse());expect(child.racket.variables).toEqual(p.racket.variables);expect(child.dna.reduce((a,b)=>a+b,0)).toBe(n);expect(assertPlayer(child,s)).toBe(child);
    const single={codeLines:1,constants:1,variables:1},P=createInitialPlayer(single,spec.birth,spec.seed,0);P.mutation={racketSwap:[0,3,0],racketReplace:[0,0,3],dnaRedistribute:[3,0,0]};
    const out=mutate(P,single,spec.birth,'single',REPRODUCTION_VERSION);expect(out.racket.constants).toEqual(P.racket.constants);expect(out.racket.instructions).toEqual(P.racket.instructions);expect(out.racket.variables[0]).toBeGreaterThanOrEqual(-3);expect(out.racket.variables[0]).toBeLessThanOrEqual(3);
  });
  it('snapshot one-pass main then self-redistribution never recursively triggers zero positions',()=>{
    const p=structuredClone(a);p.mutation={racketSwap:only(0),racketReplace:only(1),dnaRedistribute:only(2)};
    for(let i=0;i<60;i++){const c=mutate(p,s,spec.birth,`snapshot/${i}`,REPRODUCTION_VERSION);for(const w of Object.values(c.mutation)){expect(w.filter(x=>x>0).length).toBeLessThanOrEqual(2);expect(w.reduce((a,b)=>a+b,0)).toBe(n);}const changed=c.dna.map((x,i)=>x===p.dna[i]?-1:i).filter(i=>i>=0);expect(changed.length===0||(changed.length===2&&changed.includes(2))).toBe(true);}
  });
});