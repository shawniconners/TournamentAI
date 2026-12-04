import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {createRequire} from 'node:module';
import {pathToFileURL} from 'node:url';
const root=process.cwd(),out=path.join(root,'target/worker-tests');fs.mkdirSync(out,{recursive:true});
const req=createRequire(path.join(root,'tests/parity/package.json'));
const {rolldown}=await import(pathToFileURL(req.resolve('rolldown')).href);
const modules={parseText:'parse',buildProfile:'profile',executePlan:'dataplan',buildBallHopper:'engine'};
const input='oracle';
const bundle=await rolldown({input,platform:'node',plugins:[{name:'reference-oracle',resolveId(id){if(id===input)return '\0oracle';},load(id){if(id==='\0oracle')return Object.entries(modules).map(([name,file])=>`export {${name}} from ${JSON.stringify(path.join(root,'reference/lovable-v7/src/lib/ballhopper',file+'.ts').replaceAll('\\','/'))};`).join('\n');}}],resolve:{alias:{zod:req.resolve('zod'),papaparse:req.resolve('papaparse')}}});
await bundle.write({file:path.join(out,'oracle.cjs'),format:'cjs'});await bundle.close();
const oracle=req(path.join(out,'oracle.cjs'));
const pkg=path.join(root,'target/preparation');
const limits={maxInputBytes:64*1024*1024,maxRows:200000,maxColumns:200,maxCells:2000000,maxGeneratedRows:100000,maxPeriods:200000,maxSeries:128,maxBalls:25000,maxMaterializedCells:64000000,maxCellBytes:65536,maxArtifactBytes:20*1024*1024};
const date=i=>new Date(Date.UTC(2000,0,1+i)).toISOString().slice(0,10);
const source=['date,value,entity',...Array.from({length:1200},(_,i)=>`${date(i)},${(100+i%31+i/10000).toFixed(4)},A`)].join('\n');
const sourcePath=path.join(out,'source.csv');fs.writeFileSync(sourcePath,source);
const hash=crypto.createHash('sha256').update(source).digest('hex');
const partition={contract:'predictive-preparation-v2',researchUse:'predictive',timeColumn:'date',targetColumn:'value',groupColumns:[],practiceEnd:date(800),championshipEnd:date(1000),availability:'at-observation',bucketFrequency:null,cadence:'day',observationUnit:'one recorded daily value',sourceVintage:'synthetic deterministic verification source'};
const plan={schemaVersion:1,planVersion:1,title:'numeric sequence',intent:'predict next daily value',operations:[{type:'cast',column:'date',as:'date',onInvalid:'null'},{type:'cast',column:'value',as:'number',onInvalid:'null'},{type:'sort',columns:[{column:'date',direction:'asc',as:'date'}]}],expectedOutput:{keyColumns:['date'],timeColumn:'date',valueColumn:'value',groupColumns:[],expectedGranularity:'day'},rationale:[],assumptions:[],warnings:[]};
const base={publicFileFormat:"csv",protocol:1,input:sourcePath,filename:'source.csv',sha256:hash,limits,partition,plan,stride:1,hopperId:'00000000-0000-4000-8000-000000000001',createdAt:'2026-11-29T00:00:00.000Z'};
const report={schema:'phase5b-worker-verification-v1',nodeVersion:JSON.parse(fs.readFileSync(path.join(pkg,'manifest.json'))).nodeVersion,checks:[]};
function run(change={}){
 const request={...base,...change},bytes=Buffer.from(JSON.stringify(request)),head=Buffer.alloc(4);head.writeUInt32BE(bytes.length);
 const start=performance.now();const result=spawnSync(path.join(pkg,'node.exe'),['--permission','--no-addons','--disable-proto=throw','--max-old-space-size=512','--allow-fs-read='+path.join(pkg,'worker.cjs'),'--allow-fs-read='+sourcePath,path.join(pkg,'worker.cjs')],{input:Buffer.concat([head,bytes]),maxBuffer:128*1024*1024,timeout:120000,windowsHide:true,env:{SystemRoot:process.env.SystemRoot,TZ:'UTC',UV_THREADPOOL_SIZE:'1'}});
 if(result.error)throw result.error;
 const frames=[];for(let p=0;p<result.stdout.length;){const n=result.stdout.readUInt32BE(p);p+=4;assert(n>0&&n<=65536);frames.push(JSON.parse(result.stdout.subarray(p,p+n)));p+=n;}
 const artifacts={};let current;
 for(const f of frames){if(f.type==='artifact')current={...f,chunks:[]};else if(f.type==='chunk')current.chunks.push(Buffer.from(f.content,'base64'));else if(f.type==='end'){const b=Buffer.concat(current.chunks);assert.equal(b.length,current.bytes);assert.equal(crypto.createHash('sha256').update(b).digest('hex'),current.sha256);artifacts[f.name]=JSON.parse(b);} }
 return {artifacts,frames,status:result.status,stderr:result.stderr.toString(),milliseconds:performance.now()-start};
}
function check(name,fn){try{const evidence=fn();report.checks.push({name,passed:true,...evidence});console.log('PASS '+name);}catch(e){report.checks.push({name,passed:false,error:String(e)});console.log('FAIL '+name+': '+e);}}
check('structure reveals no numeric profile',()=>{const r=run({task:'structure',timeColumn:'date'});assert.equal(r.status,0,r.stderr);assert.equal(r.artifacts.structure.rowCount,1200);assert(!JSON.stringify(r.artifacts.structure).includes('mean'));return{milliseconds:r.milliseconds};});
check('complete Practice profile matches imported methodology',()=>{const r=run({task:'profile'});assert.equal(r.status,0,r.stderr);const ds=oracle.parseText('source.csv',source);ds.columns=['date','value'];ds.rows=ds.rows.slice(0,800);const {sampleRows,sourceColumnCount,disclosedColumns,...actual}=r.artifacts.profile;const {sampleRows:legacySamples,...expected}=oracle.buildProfile(ds,8);assert.deepEqual(actual,expected);assert(sampleRows.length<=8);assert.equal(sourceColumnCount,3);assert.deepEqual(disclosedColumns,['date','value']);return{milliseconds:r.milliseconds,samplePolicy:'explicit eight-row deterministic projection; full authorized statistics unchanged'};});
check('deterministic DataPlan and reconciliation match imported executor',()=>{const r=run({task:'practice'});assert.equal(r.status,0,r.stderr);const ds=oracle.parseText('source.csv',source);ds.columns=['date','value'];ds.rows=ds.rows.slice(0,800).map(({date,value})=>({date,value}));const expected=oracle.executePlan(ds,plan,{cadence:'day'});assert.deepEqual(r.artifacts.dataset,expected.dataset);assert.deepEqual(r.artifacts.reconciliation,{...expected.reconciliation,audit:expected.audit});const again=run({task:'practice'});assert.deepEqual(r.artifacts,again.artifacts);return{milliseconds:r.milliseconds};});
check('three complete stage files and unique Practice initialization profile',()=>{const r=run({task:'finalize'});assert.equal(r.status,0,r.stderr);for(const stage of ['practice','championship','exhibition']){assert(r.artifacts[stage].length>0);assert(r.artifacts[stage].every(b=>b.values.length===100&&b.values.every(Number.isFinite)));}assert.equal(r.artifacts.profile.observationCount,800);assert.equal(r.artifacts.hopper.nativeCompatible,true);return{milliseconds:r.milliseconds,balls:r.artifacts.hopper.totalBalls};});
check('future interpolation rejected without sealed diagnostics',()=>{const unsafe=structuredClone(plan);unsafe.operations.push({type:'fillMissingPeriods',dateColumn:'date',groupBy:[],frequency:'day',strategy:'linear-interpolate'});const r=run({task:'finalize',plan:unsafe});assert.equal(r.status,1);assert.deepEqual(r.frames.at(-1),{type:'error',class:'scientific',code:'sealed_validation_failed'});});
check('target filter rejected on initial plan',()=>{const unsafe=structuredClone(plan);unsafe.operations.push({type:'filter',column:'value',op:'gt',value:100});const r=run({task:'practice',plan:unsafe});assert.equal(r.status,1);assert.equal(r.frames.at(-1).class,'scientific');});
check('shape policy rejects without sampling',()=>{const r=run({task:'profile',limits:{...limits,maxRows:100}});assert.equal(r.status,1);assert.equal(r.frames.at(-1).code,'preparation_shape_limit');});
check('raw dependency isolation for 100 differences uses 101 source observations',()=>{const diff=structuredClone(plan);diff.operations.push({type:'sequenceTransform',groupBy:[],orderColumn:'date',valueColumn:'value',transform:'difference',as:'change'});diff.expectedOutput.valueColumn='change';const r=run({task:'finalize',plan:diff});assert.equal(r.status,0,r.stderr);const prices=Array.from({length:200},(_,i)=>Number((100+(1000+i)%31+(1000+i)/10000).toFixed(4)));const expected=prices.slice(1).map((v,i)=>v-prices[i]);assert.deepEqual(r.artifacts.exhibition[0].values,expected.slice(0,100));assert.equal(r.artifacts.exhibition.length,100);});
check('exact row and Ball bounds preserve full data; one below fails explicitly',()=>{assert.equal(run({task:'structure',limits:{...limits,maxRows:1200}}).status,0);assert.equal(run({task:'structure',limits:{...limits,maxRows:1199}}).frames.at(-1).code,'preparation_shape_limit');assert.equal(run({task:'finalize',limits:{...limits,maxBalls:903}}).status,0);assert.equal(run({task:'finalize',limits:{...limits,maxBalls:902}}).frames.at(-1).code,'hopper_ball_limit');});
check('short sealed series returns only one nonadaptive scientific failure',()=>{const r=run({task:'finalize',partition:{...partition,championshipEnd:date(1150)}});assert.deepEqual(r.frames.at(-1),{type:'error',class:'scientific',code:'sealed_validation_failed'});});

check('finite target cannot be excluded through a date-like key alias',()=>{
 const altered=['date,value,entity',...Array.from({length:1200},(_,i)=>date(i)+','+(i===400?100000:2000)+',01-01')].join('\n');fs.writeFileSync(sourcePath,altered);
 try{const unsafe=structuredClone(plan);unsafe.operations.push({type:'combineKey',columns:['value','entity'],as:'targetDate',separator:'-'},{type:'cast',column:'targetDate',as:'date',onInvalid:'drop-row'});unsafe.expectedOutput.expectedGranularity='irregular';const r=run({task:'practice',sha256:crypto.createHash('sha256').update(altered).digest('hex'),partition:{...partition,groupColumns:['entity'],cadence:'irregular'},plan:unsafe});assert.equal(r.status,1);assert.equal(r.frames.at(-1).class,'scientific');assert(!r.artifacts.dataset);}finally{fs.writeFileSync(sourcePath,source);}
});
check('unused target derivation cannot exclude otherwise valid original targets',()=>{const unsafe=structuredClone(plan);unsafe.operations.push({type:'sequenceTransform',groupBy:[],orderColumn:'date',valueColumn:'value',transform:'percent-change',as:'unusedChange'},{type:'dropInvalid',columns:['unusedChange'],reason:'unjustified exclusion'});assert.equal(run({task:'practice',plan:unsafe}).status,1);});
check('missing worker input is operational and never a sealed scientific verdict',()=>{const moved=sourcePath+'.moved';fs.renameSync(sourcePath,moved);try{const r=run({task:'finalize'});assert.deepEqual(r.frames.at(-1),{type:'error',class:'operational',code:'preparation_worker_io_failure'});}finally{fs.renameSync(moved,sourcePath);}});

check('column, cell, input, cell-byte and artifact boundaries fail without truncation',()=>{
 const cases=[['maxColumns',3,'preparation_shape_limit'],['maxCells',3600,'preparation_shape_limit'],['maxInputBytes',Buffer.byteLength(source),'materialized_input_limit_snapshot_preserved'],['maxCellBytes',10,'cell_byte_limit'],['maxMaterializedCells',3600,'preparation_expansion_limit']];
 const baseStructure=run({task:'structure'});cases.push(['maxArtifactBytes',Buffer.byteLength(JSON.stringify(baseStructure.artifacts.structure)),'preparation_artifact_limit']);
 for(const [key,n,code] of cases){assert.equal(run({task:'structure',limits:{...limits,[key]:n}}).status,0,key);const failed=run({task:'structure',limits:{...limits,[key]:n-1}});assert.equal(failed.status,1,key);assert.equal(failed.frames.at(-1).code,code,key);assert(!failed.artifacts.structure,key);}
});
check('public JSON requires flat records and explicit format metadata',()=>{
 const records=[{date:'2000-01-01',value:1},{date:'2000-01-02',value:2}];
 const jsonRun=(value,publicFileFormat)=>{const text=JSON.stringify(value);fs.writeFileSync(sourcePath,text);return run({task:'structure',filename:'acquired.json',sha256:crypto.createHash('sha256').update(text).digest('hex'),publicFileFormat});};
 try {assert.equal(jsonRun(records,'json-records').status,0);for(const bad of [{rows:records},[1,2],[{date:'2000-01-01',value:{nested:1}}]]){const r=jsonRun(bad,'json-records');assert.equal(r.status,1);assert(!r.artifacts.structure);}
 assert.equal(jsonRun({rows:records},undefined).status,1);
 }finally{fs.writeFileSync(sourcePath,source);}
});
report.passed=report.checks.every(c=>c.passed);fs.writeFileSync(path.join(out,'results.json'),JSON.stringify(report,null,2)+'\n');console.log(JSON.stringify({passed:report.passed,evidence:path.join(out,'results.json')}));process.exitCode=report.passed?0:1;
