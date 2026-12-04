// Extend the existing pinned-source oracle infrastructure; no frozen files written.
import fs from 'node:fs';import path from 'node:path';import crypto from 'node:crypto';
import {createRequire} from 'node:module';import {fileURLToPath} from 'node:url';
import {spawnSync} from 'node:child_process';import assert from 'node:assert/strict';import ts from 'typescript';
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'../../..'),require=createRequire(import.meta.url);
const manifest=JSON.parse(fs.readFileSync(path.join(root,'reference/lovable-v7-import-manifest.json'),'utf8')),hashes={},cache=new Map();
function load(relative){
 if(cache.has(relative))return cache.get(relative).exports;
 const bytes=fs.readFileSync(path.join(root,'reference/lovable-v7',relative)),sha=crypto.createHash('sha256').update(bytes).digest('hex');
 assert.equal(sha,manifest.included.find(f=>f.path===relative)?.sha256,'frozen source '+relative);hashes[relative]=sha;
 const m={exports:{}};cache.set(relative,m);
 const code=ts.transpileModule(bytes.toString('utf8'),{compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS}}).outputText;
 new Function('require','module','exports',code)(spec=>{if(spec==='zod')return require('zod');assert(spec.startsWith('.'));return load(path.posix.normalize(path.posix.join(path.posix.dirname(relative),spec))+'.ts');},m,m.exports);return m.exports;
}
const evaluator=load('src/lib/exhibition/evaluator.ts'),player=load('src/lib/engine/player.ts'),{canonical}=load('src/lib/tournament/validation.ts');
const cases=[];
for(const name of ['micro-v2-1-cycle.json','micro-v2-3-cycles.json','micro-v2-diverse-3-cycles.json']){
 const f=JSON.parse(fs.readFileSync(path.join(root,'tests/reference-fixtures',name),'utf8'));
 for(let variant=0;variant<12;variant++){
  const balls=Array.from({length:variant%3===0?1:variant%3===1?7:100},(_,j)=>({stage:'exhibition',values:Array.from({length:100},(_,i)=>{
   if(variant<3)return 0;
   if(variant<6)return ((j*29+i*7)%103-51)/11;
   if(variant<9)return (i%2?-1:1)*(i===99?3.3e38:1e39);
   return (i%2?-1:1)*(i===99?1e-38:1e-40);
  })}));
  cases.push({shape:f.input.config.shape,champion:f.champion.player,birth:f.input.birth,seed:f.input.config.seed,balls,...(variant%2?{originals:f.initialPlayers.map(p=>p.player)}:{})});
 }
}
function expected(q){
 const before=JSON.stringify(q),controls=q.originals??[0,1].map(i=>player.createInitialPlayer(q.shape,q.birth,q.seed,i));
 const overall=evaluator.accumulator(),refs=Array.from({length:5},()=>evaluator.accumulator()),counts=Array.from({length:5},()=>[0,0,0]),differences=Array.from({length:5},()=>[0,0]);
 for(const ball of q.balls){
  const e=evaluator.evaluateBall(q.champion,q.shape,ball.values);
  const other=[...controls.map(p=>evaluator.evaluateBall(p,q.shape,ball.values).champion),...evaluator.BASELINES.map(b=>e.baselines[b])];
  evaluator.accumulate(overall,e.champion);
  for(const [i,r] of other.entries()){
   evaluator.accumulate(refs[i],r);counts[i][e.champion.absoluteError<r.absoluteError?0:e.champion.absoluteError===r.absoluteError?1:2]++;
   differences[i][0]+=e.champion.absoluteError-r.absoluteError;differences[i][1]+=e.champion.squaredError-r.squaredError;
  }
 }
 assert.equal(JSON.stringify(q),before,'frozen Player/input mutation');
 const champion=evaluator.metrics(overall);
 return {totalBalls:q.balls.length,champion,references:['original/0','original/1',...evaluator.BASELINES].map((name,i)=>{
  const metrics=evaluator.metrics(refs[i]);return {name,metrics,wins:counts[i][0],ties:counts[i][1],losses:counts[i][2],maeImprovementPct:evaluator.improvement(champion.mae,metrics.mae),rmseImprovementPct:evaluator.improvement(champion.rmse,metrics.rmse),meanPairedAbsoluteErrorDifference:differences[i][0]/q.balls.length,meanPairedSquaredErrorDifference:differences[i][1]/q.balls.length};
 })};
}
const expectedResults=cases.map(expected);
for(const change of [{balls:[]},{balls:[{stage:'practice',values:Array(100).fill(0)}]},{balls:[{stage:'exhibition',values:Array(99).fill(0)}]},{originals:[]}])cases.push({...cases[0],...change});
const exe=path.resolve(process.env.CARGO_TARGET_DIR??path.join(root,'target/native'),'release/examples/parity.exe');
const result=spawnSync(exe,[],{input:JSON.stringify(cases),encoding:'utf8',windowsHide:true,maxBuffer:16*1024*1024});
assert.equal(result.status,0,result.stderr??String(result.error));const actual=JSON.parse(result.stdout);assert.equal(actual.length,cases.length);
for(let i=0;i<expectedResults.length;i++){assert.equal(actual[i].ok,true,JSON.stringify(actual[i]));assert.equal(actual[i].canonical,canonical(expectedResults[i]),'complete Exhibition summary '+i);}
for(const r of actual.slice(expectedResults.length))assert.equal(r.ok,false);
const evidence={schema:'phase8e-exhibition-reference-parity',passed:true,numericCases:expectedResults.length,malformedCases:actual.length-expectedResults.length,sourceHashes:hashes,completeSummariesSha256:crypto.createHash('sha256').update(JSON.stringify(actual)).digest('hex')};
const out=process.env.TOURNAMENTAI_PHASE8E_EVIDENCE_DIR??path.join(root,'target/phase8e');fs.mkdirSync(out,{recursive:true});fs.writeFileSync(path.join(out,'exhibition-parity.json'),JSON.stringify(evidence,null,2));
console.log(`PASS ${expectedResults.length} complete Exhibition summaries and ${actual.length-expectedResults.length} malformed inputs; frozen Players, archived Gen-0, zero denominators, float32 saturation/subnormals, five references and paired metrics`);
