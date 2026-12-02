// Executes only the unchanged, hash-pinned initialization.ts and felt.ts.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'../../..');
const manifest=JSON.parse(fs.readFileSync(path.join(root,'reference/lovable-v7-import-manifest.json'),'utf8'));
const hashes={};
function compile(relative){
  const bytes=fs.readFileSync(path.join(root,'reference/lovable-v7',relative));
  const hash=crypto.createHash('sha256').update(bytes).digest('hex');
  if(hash!==manifest.included.find(f=>f.path===relative)?.sha256)throw new Error('Reference hash mismatch');
  hashes[relative]=hash;
  return ts.transpileModule(bytes.toString('utf8'),{compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.ESNext}}).outputText;
}
const dataUrl=code=>`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`;
const feltUrl=dataUrl(compile('src/lib/racket/felt.ts'));
// Redirect the original module specifier to its unchanged, in-memory dependency.
const source=compile('src/lib/engine/initialization.ts');
if(!source.includes('"../racket/felt"'))throw new Error('Unexpected reference import');
const init=await import(dataUrl(source.replace('"../racket/felt"',JSON.stringify(feltUrl))));
const bits=x=>{if(Number.isNaN(x))return 'NaN';const b=Buffer.alloc(8);b.writeDoubleBE(x);return b.toString('hex');};
const f32=x=>{const b=Buffer.alloc(4);b.writeFloatBE(x);return b.toString('hex');};
const number=x=>({$f64:bits(x)});
const decode=x=>{
  if(x&&typeof x==='object'&&!Array.isArray(x)&&Object.keys(x).length===1&&'$f64'in x)return x.$f64==='NaN'?NaN:Buffer.from(x.$f64,'hex').readDoubleBE();
  if(Array.isArray(x))return x.map(decode);
  if(x&&typeof x==='object')return Object.fromEntries(Object.entries(x).map(([k,v])=>[k,decode(v)]));
  return x;
};
const encode=x=>typeof x==='number'?number(x):Array.isArray(x)?x.map(encode):x&&typeof x==='object'?Object.fromEntries(Object.entries(x).map(([k,v])=>[k,encode(v)])):x;
function inspect(profile,shape){
  const detail=(bs,n)=>({
    bounds:bs.map(b=>({f64:init.feltBounds(b),f32:init.feltBounds(b).map(f32)})),
    index:init.bandIndex(bs,n).map(b=>bs.indexOf(b)),
    positions:bs.flatMap(b=>[b.start,(b.start+b.end)/2,b.end-1]).map(offset=>({offset,band:init.bandAt(bs,offset)}))
  });
  return {profile,constants:detail(profile.constants,shape.constants),variables:detail(profile.variables,shape.variables)};
}
function execute(raw){
  const r=decode(raw); const before=JSON.stringify(encode(r));
  try{
    let value;
    switch(r.op){
      case 'ceiling':value=init.ceilingExponent(r.m);break;
      case 'magnitude':value=init.bandMagnitude(r.e);break;
      case 'allocate':value=init.allocate(r.count,r.weights);break;
      case 'sources':value=inspect(init.profileFromSources(r.sources,r.shape),r.shape);break;
      case 'build':value=inspect(init.buildInitializationProfile(r.hoppers,r.shape),r.shape);break;
      case 'assert':value=init.assertInitializationProfile(r.profile,r.shape);break;
      case 'tamper':{
        const p=init.profileFromSources(r.sources,r.shape);
        if(r.change==='extra')p.extra=true;
        if(r.change==='bound')p.variables[0].max=99;
        if(r.change==='sourceOrder')p.sources.reverse();
        if(r.change==='version')p.version='multi-scale-v0';
        if(r.change==='basis')p.basis='championship';
        if(r.change==='allocation')p.allocation='other';
        if(r.change==='gap')p.constants[0].end++;
        if(r.change==='shape')r.shape.constants++;
        if(r.change==='numericSpelling')p.workingCeiling=+p.workingCeiling;
        value=init.assertInitializationProfile(p,r.shape);break;
      }
      case 'index':value=init.bandIndex(r.bands,r.count);break;
      case 'at':value=init.bandAt(r.bands,r.offset);break;
      case 'bounds':value={f64:init.feltBounds(r.band),f32:init.feltBounds(r.band).map(f32)};break;
      default:throw new Error('Unknown operation');
    }
    return {ok:true,value:encode(value),inputUnchanged:before===JSON.stringify(encode(r))};
  }catch(error){return {ok:false,error: error instanceof init.InitializationError ? error.message : '<JavaScript runtime error>'};}
}
const reference={hashes,archiveSha256:manifest.archiveSha256,expectedSourceCommit:manifest.expectedSourceCommit,verifiedSourceCommit:null};
if(process.argv[2]==='--vectors'){
  const sources=[{hopperId:'synthetic',valueP95Absolute:5700000}];
  const requests=[...[0,-0,1e-40,1e-37,1e-3,1000,1000.0001,Number.MAX_VALUE,NaN,-1].map(m=>({op:'ceiling',m:number(m)})),
    ...[1,2,3,7,10,11,100].map(count=>({op:'allocate',count,weights:[15,15,15,15,10,10,8,5,4,3]})),
    ...[1,3,10,100].map(n=>({op:'sources',sources,shape:{constants:n,variables:n}})),
    {op:'sources',sources:[{hopperId:'zero',valueP95Absolute:number(-0)}],shape:{constants:10,variables:7}},
    {op:'sources',sources:[{hopperId:'tiny',valueP95Absolute:1e-40}],shape:{constants:10,variables:7}},
    {op:'sources',sources:[{hopperId:'max',valueP95Absolute:3.4028234663852886e38}],shape:{constants:10,variables:7}},
    ...['none','bound','sourceOrder','extra','basis','shape'].map(change=>({op:'tamper',sources:[...sources,{hopperId:'a',valueP95Absolute:12}],shape:{constants:5,variables:5},change})),
    {op:'build',hoppers:[{id:'old',name:'Old',practiceProfile:null}],shape:{constants:2,variables:2}}];
  console.log(JSON.stringify({schema:'tournamentai-initialization-reference-v1',reference,vectors:requests.map(request=>({request,expected:execute(request)}))},null,2));
}else{
  const chunks=[];let size=0;for await(const chunk of process.stdin){size+=chunk.length;if(size>64*1024*1024)throw new Error('Oracle input limit');chunks.push(chunk);}
  const requests=JSON.parse(Buffer.concat(chunks).toString('utf8'));
  const results=requests.map(execute);
  console.log(JSON.stringify({reference,resultSha256:crypto.createHash('sha256').update(JSON.stringify(results)).digest('hex'),results}));
}
