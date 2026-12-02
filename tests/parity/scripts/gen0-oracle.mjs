// Hash-pinned originals, transpiled in memory. Factory wrapper observes RNGs;
// every algorithm and generated Player comes from the actual reference modules.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'../../..');
const manifest=JSON.parse(fs.readFileSync(path.join(root,'reference/lovable-v7-import-manifest.json'),'utf8'));
const hashes={},urls=new Map();
const url=code=>`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`;
let captures=[];
globalThis.__tournamentaiObserveStream=(rng,label)=>{
  const item={path:label,initialState:[...rng.s],rng,draws:0};const next=rng.next.bind(rng);
  rng.next=()=>{item.draws++;return next();};captures.push(item);return rng;
};
function moduleUrl(relative){
  if(urls.has(relative))return urls.get(relative);
  const bytes=fs.readFileSync(path.join(root,'reference/lovable-v7',relative));
  const digest=crypto.createHash('sha256').update(bytes).digest('hex');
  if(digest!==manifest.included.find(f=>f.path===relative)?.sha256)throw new Error('Reference hash mismatch');
  hashes[relative]=digest;
  let compiled=ts.transpileModule(bytes.toString('utf8'),{compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.ESNext}}).outputText;
  compiled=compiled.replace(/from "(\.[^"]+)"/g,(_all,spec)=>{
    const dep=path.posix.normalize(path.posix.join(path.posix.dirname(relative),spec))+'.ts';
    return `from ${JSON.stringify(moduleUrl(dep))}`;
  });
  let result=url(compiled);
  if(relative==='src/lib/engine/random.ts')result=url(`import * as actual from ${JSON.stringify(result)}; export * from ${JSON.stringify(result)}; export function stream(seed,path){return globalThis.__tournamentaiObserveStream(actual.stream(seed,path),path);}`);
  urls.set(relative,result);return result;
}
const player=await import(moduleUrl('src/lib/engine/player.ts'));
const population=await import(moduleUrl('src/lib/engine/population.ts'));
const initialization=await import(moduleUrl('src/lib/engine/initialization.ts'));
const random=await import(moduleUrl('src/lib/engine/random.ts'));
const felt=await import(moduleUrl('src/lib/racket/felt.ts'));
const bits=x=>{if(Number.isNaN(x))return 'NaN';const b=Buffer.alloc(8);b.writeDoubleBE(x);return b.toString('hex');};
const f32=x=>{const b=Buffer.alloc(4);b.writeFloatBE(x);return b.toString('hex');};
const num=x=>({$f64:bits(x)});
const encode=x=>typeof x==='number'?num(x):Array.isArray(x)?x.map(encode):x&&typeof x==='object'?Object.fromEntries(Object.entries(x).map(([k,v])=>[k,encode(v)])):x;
const decode=x=>{
  if(x&&typeof x==='object'&&!Array.isArray(x)&&Object.keys(x).length===1&&'$f64'in x)return x.$f64==='NaN'?NaN:Buffer.from(x.$f64,'hex').readDoubleBE();
  if(Array.isArray(x))return x.map(decode);
  if(x&&typeof x==='object')return Object.fromEntries(Object.entries(x).map(([k,v])=>[k,decode(v)]));return x;
};
const trace=()=>captures.map(({path,initialState,rng,draws})=>({path,initialState,finalState:[...rng.s],draws}));
const sha=s=>crypto.createHash('sha256').update(s).digest('hex');
function birth(r){
  if(r.birth)return r.birth;
  const p=initialization.profileFromSources(r.sources,r.shape),ceiling=p.workingCeiling;
  return {constantMin:-ceiling,constantMax:ceiling,variableMin:-ceiling,variableMax:ceiling,diversityPasses:r.passes,initialization:p,...r.envelope};
}
async function execute(raw){
  captures=[];const r=decode(raw),before=JSON.stringify(encode(r));
  try{
    let result;
    if(r.op==='create'){
      const b=birth(r),p=player.createInitialPlayer(r.shape,b,r.seed,r.index),canonical=population.canonicalPlayer(p);
      const spec={shape:r.shape,birth:b,seed:r.seed,playerCount:11},start=await population.fingerprintStart(spec);
      result={player:encode(p),constantsBits32:p.racket.constants.map(f32),variablesBits32:p.racket.variables.map(f32),canonicalPlayer:canonical,fingerprint:sha(canonical),fingerprintStart:start,fingerprintStep:await population.fingerprintStep(start,r.index,p),validation:player.validatePlayer(p,r.shape),streams:trace()};
    }else if(r.op==='sequence'){
      const b=birth(r),direct=player.createInitialPlayer(r.shape,b,r.seed,10);
      const spec={shape:r.shape,birth:b,seed:r.seed,playerCount:11};let chain=await population.fingerprintStart(spec);const start=chain,players=[];let last;
      for(let i=0;i<=10;i++){const p=player.createInitialPlayer(r.shape,b,r.seed,i);players.push(sha(population.canonicalPlayer(p)));chain=await population.fingerprintStep(chain,i,p);last=p;}
      player.createInitialPlayer(r.shape,b,r.seed,99);
      const after=player.createInitialPlayer(r.shape,b,r.seed,10);
      if(population.canonicalPlayer(direct)!==population.canonicalPlayer(last)||population.canonicalPlayer(direct)!==population.canonicalPlayer(after))throw new Error('Order dependence');
      if(chain!==await population.populationFingerprint(spec))throw new Error('Chain discrepancy');
      result={player10:encode(direct),canonicalPlayer10:population.canonicalPlayer(direct),fingerprints:players,start,chain,orderIndependent:true};
    }else if(r.op==='uniform'||r.op==='instruction'){
      const rng=globalThis.__tournamentaiObserveStream(new random.Rng(r.state),'direct');
      const value=r.op==='uniform'?player.uniformFelt(r.min,r.max,rng):felt.generateInstruction(r.shape,rng);
      result={value:encode(value),...(r.op==='uniform'?{bits32:f32(value)}:{}),streams:trace()};
    }else if(r.op==='path')result={value:player.initialPath(r.index,r.purpose)};
    else if(r.op==='position')result={count:encode(player.structuralCount(r.shape)),value:encode(player.positionKind(r.shape,r.offset))};
    else if(r.op==='validate')result={errors:player.validatePlayer(r.player,r.shape)};
    else throw new Error('Unknown action');
    return {ok:true,...result,inputUnchanged:before===JSON.stringify(encode(r))};
  }catch(error){return {ok:false,error:error.message};}
}
const reference={hashes,archiveSha256:manifest.archiveSha256,expectedSourceCommit:manifest.expectedSourceCommit,verifiedSourceCommit:null};
if(process.argv[2]==='--vectors'){
  const requests=[];
  for(const n of [1,2,3,7,10])for(const passes of [0,3])requests.push({op:'create',shape:{codeLines:n,constants:n,variables:n},sources:[{hopperId:'synthetic',valueP95Absolute:5700000}],seed:'0123456789abcdef0123456789abcdef',index:10,passes});
  for(const m of [0,1e-40,3.4028234663852886e38])requests.push({op:'create',shape:{codeLines:8,constants:4,variables:4},sources:[{hopperId:'synthetic',valueP95Absolute:m}],seed:'synthetic/edge',index:0,passes:7});
  requests.push({op:'sequence',shape:{codeLines:8,constants:4,variables:4},sources:[{hopperId:'synthetic',valueP95Absolute:10}],seed:'synthetic/order',passes:7});
  requests.push({op:'uniform',min:num(-Infinity),max:num(Infinity),state:[1,2,3,4]},{op:'uniform',min:1,max:-1,state:[1,2,3,4]});
  const vectors=[];for(const request of requests)vectors.push({request,expected:await execute(request)});
  console.log(JSON.stringify({schema:'tournamentai-gen0-v2-reference-v1',reference,vectors},null,2));
}else{
  const chunks=[];let size=0;for await(const chunk of process.stdin){size+=chunk.length;if(size>64*1024*1024)throw new Error('Oracle input limit');chunks.push(chunk);}
  const requests=JSON.parse(Buffer.concat(chunks).toString('utf8')),results=[];for(const r of requests)results.push(await execute(r));
  console.log(JSON.stringify({reference,resultSha256:sha(JSON.stringify(results)),results}));
}
