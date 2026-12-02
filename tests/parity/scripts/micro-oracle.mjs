// Exact imported MicroEngine; observation only on this test instance/module.
import fs from 'node:fs';import path from 'node:path';import crypto from 'node:crypto';import {createRequire} from 'node:module';import {fileURLToPath} from 'node:url';import ts from 'typescript';
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'../../..'),require=createRequire(import.meta.url),manifest=JSON.parse(fs.readFileSync(path.join(root,'reference/lovable-v7-import-manifest.json'),'utf8')),hashes={},cache=new Map();
function pinned(relative){const bytes=fs.readFileSync(path.join(root,'reference/lovable-v7',relative)),h=crypto.createHash('sha256').update(bytes).digest('hex');if(h!==manifest.included.find(f=>f.path===relative)?.sha256)throw new Error('Reference hash mismatch');hashes[relative]=h;return bytes;}
function load(relative){if(cache.has(relative))return cache.get(relative).exports;const m={exports:{}};cache.set(relative,m);const code=ts.transpileModule(pinned(relative).toString('utf8'),{compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS}}).outputText;new Function('require','module','exports',code)(spec=>{if(spec==='zod')return require('zod');if(!spec.startsWith('.'))throw new Error('Unexpected external module');return load(path.posix.normalize(path.posix.join(path.posix.dirname(relative),spec))+'.ts');},m,m.exports);return m.exports;}
const {MicroEngine}=load('src/lib/micro-league/engine.ts'),reproduction=load('src/lib/engine/reproduction.ts'),{canonicalPlayer}=load('src/lib/engine/population.ts'),{canonical}=load('src/lib/tournament/validation.ts'),{MicroDiagnostics}=load('src/lib/micro-league/diagnostics.ts');
pinned('docs/micro-league-v2.md');pinned('docs/runner-contract-v7.md');
const bits=x=>{if(Number.isNaN(x))return 'NaN';const b=Buffer.alloc(8);b.writeDoubleBE(x);return b.toString('hex');},num=x=>({$f64:bits(x)});
const encode=x=>typeof x==='number'?num(x):Array.isArray(x)?x.map(encode):x&&typeof x==='object'?Object.fromEntries(Object.entries(x).map(([k,v])=>[k,encode(v)])):x;
const decode=x=>{if(x&&typeof x==='object'&&!Array.isArray(x)&&Object.keys(x).length===1&&'$f64'in x)return x.$f64==='NaN'?NaN:Buffer.from(x.$f64,'hex').readDoubleBE();if(Array.isArray(x))return x.map(decode);if(x&&typeof x==='object')return Object.fromEntries(Object.entries(x).map(([k,v])=>[k,decode(v)]));return x;};
const sha=s=>crypto.createHash('sha256').update(s).digest('hex');
function savedPlayer(player){const bytes=canonicalPlayer(player);const f32=x=>{const b=Buffer.alloc(4);b.writeFloatBE(x);return b.toString('hex');};return {player:encode(player),canonicalPlayer:bytes,fingerprint:sha(bytes),constantsBits32:player.racket.constants.map(f32),variablesBits32:player.racket.variables.map(f32)};}
const saved=slot=>({identity:slot.identity,...savedPlayer(slot.player)});
let events,trace=false;
const original=reproduction.reproducePlayer;reproduction.reproducePlayer=(a,b,shape,birth,key,version)=>{
  const child=original(a,b,shape,birth,key,version);
  if(trace)events.push({type:'reproduction',key,winner:savedPlayer(a),loser:savedPlayer(b),inherited:savedPlayer(reproduction.inherit(a,b,shape,key,version)),child:savedPlayer(child)});
  return child;
};
async function execute(raw){const r=decode(raw);events=[];trace=r.trace??true;let tick=0,calls=0;const originalInput=JSON.stringify(encode(r.input));
  try{
    const d=r.diagnostics?new MicroDiagnostics(()=>tick++):undefined;
    const engine=new MicroEngine(r.input,()=>{if(r.cancelAt===calls++)throw new Error('Micro interrupted.');},d);d?.beginPractice();
    if(trace){events.push({type:'initial',players:engine.field.map(saved)});const match=engine.match.bind(engine);engine.match=(a,b,id,hopper,stage)=>{events.push({type:'matchBefore',id,stage,players:[a,b].map(saved)});const result=match(a,b,id,hopper,stage);events.push({type:'matchAfter',id,stage,players:[a,b].map(saved),result:encode(result)});return result;};}
    const n=r.stopAfter??r.input.config.cycles;
    for(let i=0;i<n;i++){engine.cycle();if(trace)events.push({type:'cycle',cycle:engine.completed,players:engine.field.map(saved)});}
    if(r.op==='earlyFinish')await engine.finish(()=>0);
    if(r.op==='extraCycle')engine.cycle();
    if(r.op==='partial')return {ok:true,events,boundedState:engine.boundedState(),completed:engine.completed,totals:engine.totals,players:engine.field.map(saved),inputUnchanged:originalInput===JSON.stringify(encode(r.input))};
    const result=await engine.finish(()=>0);d?.finish();
    return {ok:true,events,result:encode(result),canonicalResult:canonical(result),diagnostics:r.diagnostics?encode(d.snapshot()):null,inputUnchanged:originalInput===JSON.stringify(encode(r.input))};
  }catch(error){return {ok:false,error:error.name==='ZodError'?'Invalid Micro configuration.':error.message,events};}
}
const chunks=[];let size=0;for await(const c of process.stdin){size+=c.length;if(size>64*1024*1024)throw new Error('Oracle input limit');chunks.push(c);}const results=[];for(const r of JSON.parse(Buffer.concat(chunks).toString('utf8')))results.push(await execute(r));console.log(JSON.stringify({reference:{hashes,archiveSha256:manifest.archiveSha256,expectedSourceCommit:manifest.expectedSourceCommit,verifiedSourceCommit:null},resultSha256:sha(JSON.stringify(results)),results}));
