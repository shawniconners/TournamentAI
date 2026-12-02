// Actual hash-pinned modules, with normal CommonJS cycle handling in memory.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'../../..');
const manifest=JSON.parse(fs.readFileSync(path.join(root,'reference/lovable-v7-import-manifest.json'),'utf8'));
const hashes={},cache=new Map(),require=createRequire(import.meta.url);let streams=[];
function pinned(relative){const bytes=fs.readFileSync(path.join(root,'reference/lovable-v7',relative));const hash=crypto.createHash('sha256').update(bytes).digest('hex');if(hash!==manifest.included.find(f=>f.path===relative)?.sha256)throw new Error('Reference hash mismatch');hashes[relative]=hash;return bytes;}
function observe(rng,label){const record={path:label,initialState:[...rng.s],rng,draws:0},next=rng.next.bind(rng);rng.next=()=>{record.draws++;return next();};streams.push(record);return rng;}
function load(relative){
  if(cache.has(relative))return cache.get(relative).exports;
  const mod={exports:{}};cache.set(relative,mod);
  const code=ts.transpileModule(pinned(relative).toString('utf8'),{compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS}}).outputText;
  const local=spec=>{if(spec==='zod')return require('zod');if(!spec.startsWith('.'))throw new Error('Unexpected external module');return load(path.posix.normalize(path.posix.join(path.posix.dirname(relative),spec))+'.ts');};
  new Function('require','module','exports',code)(local,mod,mod.exports);
  if(relative==='src/lib/engine/random.ts'){const original=mod.exports.stream;mod.exports.stream=(seed,label)=>observe(original(seed,label),label);}
  return mod.exports;
}
const tennis=load('src/lib/tournament/tennis.ts'),placement=load('src/lib/tournament/placement.ts'),felt=load('src/lib/racket/felt.ts'),types=load('src/lib/tournament/types.ts');
pinned('docs/runner-contract-v7.md');pinned('src/test/fixtures/runner-v7-golden.json');
const bits=x=>{if(Number.isNaN(x))return 'NaN';const b=Buffer.alloc(8);b.writeDoubleBE(x);return b.toString('hex');};
const f32=x=>{const b=Buffer.alloc(4);b.writeFloatBE(x);return b.toString('hex');};
const num=x=>({$f64:bits(x)});
const encode=x=>typeof x==='number'?num(x):Array.isArray(x)?x.map(encode):x&&typeof x==='object'?Object.fromEntries(Object.entries(x).map(([k,v])=>[k,encode(v)])):x;
const decode=x=>{if(x&&typeof x==='object'&&!Array.isArray(x)&&Object.keys(x).length===1&&'$f64'in x)return x.$f64==='NaN'?NaN:Buffer.from(x.$f64,'hex').readDoubleBE();if(Array.isArray(x))return x.map(decode);if(x&&typeof x==='object')return Object.fromEntries(Object.entries(x).map(([k,v])=>[k,decode(v)]));return x;};
const trace=()=>streams.map(({path,initialState,rng,draws})=>({path,initialState,finalState:[...rng.s],draws}));
const racket=()=>({instructions:[{op:0,dst:0,a:100,b:99},{op:1,dst:1,a:101,b:99}],constants:[1],variables:[0,0]});
const counterShape={codeLines:2,constants:1,variables:2};
const counterHoppers=[{id:'synthetic',balls:[{id:'zero',stage:'practice',values:Array(100).fill(0)}]}];
function scriptedWinner(mode,s,i,coined){
  if(mode==='one')return 1;if(mode==='server')return s;if(mode==='alternating')return i%2;
  if(mode==='firstGame')return coined?0:i%2;
  if(mode==='firstSet')return i<114?s:1;
  if(mode==='normalTB')return i<48?Math.floor(i/4)%2:0;
  if(mode==='threeSets')return i<24?0:i<48?1:0;
  if(mode==='pattern')return mode;return 0;
}
function execute(raw){
  streams=[];const r=decode(raw);let rackets=r.rackets;let calls=0;const digest=crypto.createHash('sha256');
  const final=()=>rackets?{rackets:encode(rackets),variablesBits32:rackets.map(x=>x.variables.map(f32))}:{};
  try{
    let value,points,observations,coins;
    if(r.op==='point'){
      const server=r.server;
      const runner=(rk,s,b,prev,vars)=>{
        const side=calls%2===0?server:1-server;calls++;
        digest.update(`${side}|${bits(prev)}|${vars.map(bits).join(',')}\n`);
        if(!r.script)return felt.executeFeltShot(rk,s,b,prev,vars);
        const script=r.script;
        if(script.failAfter===calls)throw new Error('Synthetic runtime failure');
        const vs=vars.map(v=>v+1);
        const shot=script.mode==='half'?(prev===0?1:prev/2):script.mode==='descending'?r.limit+1-calls:(script.shot??0);
        if(script.invalid==='shot')return {shot:NaN,variables:vs};
        if(script.invalid==='variables')return {shot,variables:[NaN]};
        if(script.invalid==='length')return {shot,variables:[]};
        return {shot,variables:vs};
      };
      value=tennis.playPoint(rackets,r.shape,r.values,server,runner,r.limit??tennis.MAX_RALLY_SHOTS,r.persist??true);
    }else if(r.op==='match'){
      placement.validateHoppers(r.hoppers,r.stage??'practice');const toss=tennis.coinToss(r.seed,r.id);points=[];
      const result=tennis.playTennis(toss.firstServer,(server,index)=>{
        const b=placement.selectPointBall(r.seed,r.id,index,r.hoppers,r.stage??'practice');
        const p=tennis.playPoint(rackets,r.shape,b.values,server,undefined,undefined,true);
        points.push([server,index,b.hopperIndex,b.ballIndex,p.winner,p.reason,p.shots]);return p;
      },undefined,set=>tennis.tiebreakDeadlockCoin(r.seed,r.id,set,33),(set,game)=>tennis.gameDeadlockCoin(r.seed,r.id,set,game),undefined,types.V8_TENNIS_RULES);
      value={...toss,...result};
    }else if(r.op==='score'){
      points=[];observations=[];coins=[];let coined=false;
      value=tennis.playTennis(r.server,(server,index)=>{
        if(r.persistCounter)tennis.playPoint(rackets,r.shape,Array(100).fill(0),server,undefined,undefined,true);
        const winner=r.mode==='pattern'?r.pattern[index%r.pattern.length]:scriptedWinner(r.mode,server,index,coined);
        const reason=r.mixed?['ace','winner','return-error','runtime-error'][index%4]:'ace',shots=r.mixed?1+index%19:1;
        if(!r.noCoins)points.push([server,index,winner,reason,shots]);return {winner,reason,shots};
      },undefined,r.noCoins?undefined:set=>{
        const before=final();const c=tennis.tiebreakDeadlockCoin(r.seed,r.id,set,33);
        if(r.forceSet!==undefined){c.winner=r.forceSet;c.ending.coin=r.forceSet===0?'heads':'tails';}
        coins.push({kind:'set',set,afterPoints:points.length,before,after:final()});return c;
      },r.noCoins?undefined:(set,game)=>{
        const before=final();const c=tennis.gameDeadlockCoin(r.seed,r.id,set,game);coined=true;
        coins.push({kind:'game',set,game,afterPoints:points.length,before,after:final()});return c;
      },(kind,points,trueDeuces,coin)=>{observations.push({kind,points,trueDeuces,coin});if(r.observerFails)throw new Error('Synthetic observer failure');},types.V8_TENNIS_RULES);
    }else if(r.op==='select')value=placement.selectPointBall(r.seed,r.id,r.index,r.hoppers,r.stage??'practice');
    else if(r.op==='validateHoppers'){placement.validateHoppers(r.hoppers,r.stage??'practice');value=null;}
    else if(r.op==='coins')value={opening:tennis.coinToss(r.seed,r.id),game:tennis.gameDeadlockCoin(r.seed,r.id,r.set,r.game),set:tennis.tiebreakDeadlockCoin(r.seed,r.id,r.set,33)};
    else if(r.op==='helpers')value={deuce:tennis.isDeuce(r.pair),game:tennis.gameWinner(r.pair),set:tennis.setWinner(r.pair),tiebreak:tennis.tiebreakWinner(r.pair),score:tennis.gameScore(r.pair),server:tennis.tiebreakServer(r.index,r.server)};
    else throw new Error('Unknown operation');
    return {ok:true,value:encode(value),...final(),...(points?{points}:{}),...(observations?{observations,coins}:{}),...(r.op==='point'?{calls,callDigest:digest.digest('hex')}:{}),streams:trace()};
  }catch(error){return {ok:false,error:error.message,...final(),...(r.op==='point'?{calls,callDigest:digest.digest('hex')}:{}),streams:[]};}
}
const reference={hashes,archiveSha256:manifest.archiveSha256,expectedSourceCommit:manifest.expectedSourceCommit,verifiedSourceCommit:null};
if(process.argv[2]==='--vectors'){
  const requests=[];
  for(const mode of ['zero','one','server','alternating','firstGame','firstSet','normalTB','threeSets'])requests.push({op:'score',server:0,seed:'synthetic',id:'score',mode,persistCounter:true,shape:counterShape,rackets:[racket(),racket()]});
  requests.push({op:'match',seed:'synthetic',id:'server-match',shape:counterShape,rackets:[racket(),racket()],hoppers:counterHoppers});
  for(const script of [null,{mode:'half'},{shot:1},{shot:1,failAfter:2},{invalid:'shot'},{mode:'descending'}])requests.push({op:'point',shape:counterShape,rackets:[racket(),racket()],values:Array(100).fill(0),server:0,script,limit:128});
  requests.push({op:'select',seed:'synthetic',id:'single',index:0,hoppers:counterHoppers});
  const vectors=requests.map(request=>({request,expected:execute(request)}));
  console.log(JSON.stringify({schema:'tournamentai-tennis-v8-reference-v1',reference,vectors},null,2));
}else{
  const chunks=[];let size=0;for await(const chunk of process.stdin){size+=chunk.length;if(size>64*1024*1024)throw new Error('Oracle input limit');chunks.push(chunk);}
  const requests=JSON.parse(Buffer.concat(chunks).toString('utf8')),results=requests.map(execute);
  console.log(JSON.stringify({reference,resultSha256:crypto.createHash('sha256').update(JSON.stringify(results)).digest('hex'),results}));
}
