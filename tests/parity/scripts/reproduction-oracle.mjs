// Actual hash-pinned reference modules; no source/fixture writes.
import fs from 'node:fs';import path from 'node:path';import crypto from 'node:crypto';import {createRequire} from 'node:module';import {fileURLToPath} from 'node:url';import ts from 'typescript';
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'../../..'),require=createRequire(import.meta.url);
const manifest=JSON.parse(fs.readFileSync(path.join(root,'reference/lovable-v7-import-manifest.json'),'utf8'));const hashes={},cache=new Map();let streams=[];
function pinned(relative){const b=fs.readFileSync(path.join(root,'reference/lovable-v7',relative)),h=crypto.createHash('sha256').update(b).digest('hex');if(h!==manifest.included.find(f=>f.path===relative)?.sha256)throw new Error('Reference hash mismatch');hashes[relative]=h;return b;}
function observe(rng,label){const rec={path:label,initialState:[...rng.s],rng,draws:0,hash:crypto.createHash('sha256')},next=rng.next.bind(rng);rng.next=()=>{const word=next(),b=Buffer.alloc(4);b.writeUInt32BE(word);rec.hash.update(b);rec.draws++;return word;};streams.push(rec);return rng;}
function load(relative){if(cache.has(relative))return cache.get(relative).exports;const m={exports:{}};cache.set(relative,m);const code=ts.transpileModule(pinned(relative).toString('utf8'),{compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS}}).outputText;new Function('require','module','exports',code)(spec=>{if(spec==='zod')return require('zod');if(!spec.startsWith('.'))throw new Error('Unexpected module');return load(path.posix.normalize(path.posix.join(path.posix.dirname(relative),spec))+'.ts');},m,m.exports);if(relative==='src/lib/engine/random.ts'){const original=m.exports.stream;m.exports.stream=(seed,p)=>observe(original(seed,p),p);}return m.exports;}
const reproduction=load('src/lib/engine/reproduction.ts'),player=load('src/lib/engine/player.ts'),population=load('src/lib/engine/population.ts'),initialization=load('src/lib/engine/initialization.ts'),tennis=load('src/lib/tournament/tennis.ts'),placement=load('src/lib/tournament/placement.ts'),types=load('src/lib/tournament/types.ts');
if(reproduction.REPRODUCTION_VERSION!=='tai-reproduction-v2')throw new Error('Unexpected reproduction version');pinned('docs/runner-contract-v7.md');pinned('docs/micro-league-v2.md');
const bits=x=>{if(Number.isNaN(x))return 'NaN';const b=Buffer.alloc(8);b.writeDoubleBE(x);return b.toString('hex');};const f32=x=>{const b=Buffer.alloc(4);b.writeFloatBE(x);return b.toString('hex');};const num=x=>({$f64:bits(x)});
const encode=x=>typeof x==='number'?num(x):Array.isArray(x)?x.map(encode):x&&typeof x==='object'?Object.fromEntries(Object.entries(x).map(([k,v])=>[k,encode(v)])):x;
const decode=x=>{if(x&&typeof x==='object'&&!Array.isArray(x)&&Object.keys(x).length===1&&'$f64'in x)return x.$f64==='NaN'?NaN:Buffer.from(x.$f64,'hex').readDoubleBE();if(Array.isArray(x))return x.map(decode);if(x&&typeof x==='object')return Object.fromEntries(Object.entries(x).map(([k,v])=>[k,decode(v)]));return x;};
const trace=()=>streams.map(({path,initialState,rng,draws,hash})=>({path,initialState,finalState:[...rng.s],draws,wordSha256:hash.digest('hex')}));const sha=s=>crypto.createHash('sha256').update(s).digest('hex');
function execute(raw){streams=[];const r=decode(raw),a=r.a,b=r.b??structuredClone(a),child=r.child??a;let postTennis,before;
  try{
    if(r.postTennis){const t=r.postTennis,rs=[a.racket,b.racket],toss=tennis.coinToss(t.seed,t.id);const result=tennis.playTennis(toss.firstServer,(server,index)=>tennis.playPoint(rs,r.shape,placement.randomBallAt(t.seed,t.id,index,t.hoppers),server,undefined,undefined,true),undefined,set=>tennis.tiebreakDeadlockCoin(t.seed,t.id,set,33),(set,game)=>tennis.gameDeadlockCoin(t.seed,t.id,set,game),undefined,types.V8_TENNIS_RULES);postTennis={result:encode({...toss,...result}),parents:encode([a,b])};}
    streams=[];before=JSON.stringify(encode([a,b,child]));let p;
    if(r.op==='inherit')p=reproduction.inherit(a,b,r.shape,r.key,reproduction.REPRODUCTION_VERSION);
    else if(r.op==='mutate')p=reproduction.mutate(child,r.shape,r.birth,r.key,reproduction.REPRODUCTION_VERSION);
    else if(r.op==='full')p=reproduction.reproducePlayer(a,b,r.shape,r.birth,r.key,reproduction.REPRODUCTION_VERSION);
    else throw new Error('Unknown operation');
    const canonical=population.canonicalPlayer(p);
    return {ok:true,player:encode(p),constantsBits32:p.racket.constants.map(f32),variablesBits32:p.racket.variables.map(f32),canonicalPlayer:canonical,fingerprint:sha(canonical),validation:player.validatePlayer(p,r.shape),inputsUnchanged:before===JSON.stringify(encode([a,b,child])),streams:trace(),...(postTennis?{postTennis}:{})};
  }catch(error){return {ok:false,error:error.message,inputsUnchanged:before===undefined||before===JSON.stringify(encode([a,b,child])),streams:trace(),...(postTennis?{postTennis}:{})};}
}
const reference={hashes,archiveSha256:manifest.archiveSha256,expectedSourceCommit:manifest.expectedSourceCommit,verifiedSourceCommit:null};
if(process.argv[2]==='--vectors'){
  const requests=[];
  for(const count of [1,2,3,7]){const shape={codeLines:count,constants:count,variables:count},init=initialization.profileFromSources([{hopperId:'synthetic',valueP95Absolute:5700000}],shape),birth={constantMin:-1,constantMax:1,variableMin:-1,variableMax:1,diversityPasses:3,initialization:init};const a=player.createInitialPlayer(shape,birth,'synthetic/frozen',0),b=player.createInitialPlayer(shape,birth,'synthetic/frozen',1);for(const op of ['inherit','mutate','full'])requests.push({op,shape,birth,a,b,key:`synthetic/frozen/${count}`});}
  const vectors=requests.map(request=>({request,expected:execute(request)}));console.log(JSON.stringify({schema:'tournamentai-reproduction-v2-reference-v1',reference,vectors},null,2));
}else{const chunks=[];let size=0;for await(const c of process.stdin){size+=c.length;if(size>64*1024*1024)throw new Error('Oracle input limit');chunks.push(c);}const results=JSON.parse(Buffer.concat(chunks).toString('utf8')).map(execute);console.log(JSON.stringify({reference,resultSha256:sha(JSON.stringify(results)),results}));}
