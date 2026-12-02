// Test-only loader of the unchanged, hash-verified weights.ts and random.ts.
// Inputs/outputs preserve Number bits; no source/fixture writes or live services.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'../../..');
const manifest=JSON.parse(fs.readFileSync(path.join(root,'reference/lovable-v7-import-manifest.json'),'utf8'));
const hashes={};
async function load(relative) {
  const bytes=fs.readFileSync(path.join(root,'reference/lovable-v7',relative));
  const hash=crypto.createHash('sha256').update(bytes).digest('hex');
  if(hash!==manifest.included.find(file=>file.path===relative)?.sha256)throw new Error('Reference hash mismatch');
  hashes[relative]=hash;
  const code=ts.transpileModule(bytes.toString('utf8'),{compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.ESNext}}).outputText;
  return import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`);
}
const weights=await load('src/lib/engine/weights.ts'), random=await load('src/lib/engine/random.ts');
const bits=value=>{if(Number.isNaN(value))return 'NaN';const b=Buffer.alloc(8);b.writeDoubleBE(value);return b.toString('hex');};
const decode=value=>value==='NaN'?NaN:Buffer.from(value,'hex').readDoubleBE(0);
const decodeValues=value=>Array.isArray(value)?value.map(item=>typeof item==='string'?decode(item):item.other):value;
const encode=value=>value.map(bits);
function execute(request) {
  const rng=new random.Rng(request.state);
  const next=rng.next.bind(rng);let draws=0;
  rng.next=()=>{draws++;return next();};
  let current=decodeValues(request.initial??[]);
  const initialState=[...rng.s];
  const results=request.actions.map(action=>{
    const before=draws;
    const input='values' in action?decodeValues(action.values):current;
    const original=Array.isArray(input)?input.map(value=>typeof value==='number'?bits(value):JSON.stringify(value)):null;
    try {
      let array,validation;
      switch(action.op) {
        case 'neutral':array=weights.neutralWeights(decode(action.n));current=array;break;
        case 'redistribute':array=weights.redistributePair(decode(action.a),decode(action.b),rng);current=array;break;
        case 'shuffle':array=weights.fisherYates(decode(action.n),rng);break;
        case 'diversity':array=weights.applyDiversityPasses(input,decode(action.passes),rng);current=array;break;
        case 'normalize':array=weights.normalizeIntegerWeights(input,...('target' in action?[decode(action.target)]:[]));current=array;break;
        case 'validate':validation=weights.validateWeights(input,decode(action.n),action.label);break;
        case 'triggers':array=weights.triggers(input,rng);break;
        default:throw new Error('Unknown operation');
      }
      const unchanged=!original||JSON.stringify(original)===JSON.stringify(input.map(value=>typeof value==='number'?bits(value):JSON.stringify(value)));
      return {ok:true,...(array?{array:encode(array)}:{validation}),draws:draws-before,state:[...rng.s],inputUnchanged:unchanged};
    } catch(error) {return {ok:false,error:error.message,draws:draws-before,state:[...rng.s]};}
  });
  return {initialState,results,finalState:[...rng.s]};
}
const reference={hashes,randomVersion:random.RANDOM_VERSION,archiveSha256:manifest.archiveSha256,expectedSourceCommit:manifest.expectedSourceCommit,verifiedSourceCommit:null};
if(process.argv[2]==='--vectors') {
  const n=bits, a=value=>value.map(n);
  const actions=[
    {op:'neutral',n:n(7)}, {op:'diversity',passes:n(5)}, {op:'triggers'}, {op:'validate',n:n(7),label:'DNA'},
    {op:'shuffle',n:n(7)}, {op:'redistribute',a:n(2),b:n(1)},
    ...[[[1,1,1],4],[[2,2,2,0],4],[[1,1,1],2],[[5,0,3,9,1],5],[[],0],[[],3],[[0,0],0],[[0,0],2],[[1,-1],2],[[1,.5],2],[[1,NaN],2],[[1,Infinity],2],[[-0,1],1],[[-0,1],0],[[1,2,3],-0]]
      .map(([values,target])=>({op:'normalize',values:a(values),target:n(target)})),
    ...[NaN,-Infinity,-1,0,.5,1,1.5,2,3.5].map(value=>({op:'shuffle',n:n(value)})),
    ...[NaN,-1,0,.5,1.5].map(value=>({op:'diversity',values:a([1,1,1]),passes:n(value)})),
    {op:'triggers',values:a([0,4,0,0])}, {op:'triggers',values:a([1])},
    {op:'validate',values:[{other:'1'},n(1)],n:n(2),label:'Mutation'},
    {op:'validate',values:null,n:n(2),label:'DNA'},
  ];
  const requests=[{state:[1,2,3,4],initial:a([1,1,1]),actions},
    {state:[0,0,0,0],initial:a([0,0,0]),actions:[{op:'diversity',passes:n(3)},{op:'normalize'},{op:'triggers'}]}];
  console.log(JSON.stringify({schema:'tournamentai-weights-reference-v1',reference,vectors:requests.map(request=>({request,expected:execute(request)}))},null,2));
} else {
  const chunks=[];let size=0;
  for await(const chunk of process.stdin){size+=chunk.length;if(size>32*1024*1024)throw new Error('Oracle input limit');chunks.push(chunk);}
  const requests=JSON.parse(Buffer.concat(chunks).toString('utf8'));
  const results=requests.map(execute);
  const resultSha256=crypto.createHash('sha256').update(JSON.stringify(results)).digest('hex');
  console.log(JSON.stringify({reference,resultSha256,results}));
}
