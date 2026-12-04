import {session,fs,path,assert,randomUUID,until} from './session.mjs';
import {execFile} from 'node:child_process';import {promisify} from 'node:util';
const s=await session(),evidence={phase:'8B',checks:[],workspace:s.workspace};
async function check(name,f){const result=await f();evidence.checks.push({name,result});console.log('PASS',name);return result;}
try{
 const status=await s.call('tournamentai_runtime_status'),wid=status.workspaceId;
 assert.equal(status.connected,true);assert(!('authority' in status));assert(!('access' in status));
 const tools=(await s.request('tools/list',{})).result.tools;assert(!tools.some(t=>/grant|authority|acquisition_check/.test(t.name)));
 await check('old connection descriptors and permission switches fail closed',async()=>{
  for(const extra of [[],['--connection-v2','--operate'],['--connection-v2','--practice-data'],['--connection-v2','--remote-acquisition']]){
   await assert.rejects(promisify(execFile)(path.join(s.bin,'tournamentai-mcp.exe'),['--workspace',s.workspace,'--instance',s.namespace,...extra],{windowsHide:true,timeout:5000}));
  }
  return {version:2,tools:tools.length,retiredDescriptorsRejected:4};
 });
 const call=(name,args={})=>s.call(name,{workspaceId:wid,...args});
 const write=(name,value)=>{const f=path.join(s.area,name);fs.writeFileSync(f,JSON.stringify(value));return f;};
 const settings=(await s.run('owner-settings')).ownerSettings;
 await s.run('owner-settings','--request',write('owner-settings.json',{expectedRevision:settings.revision,computationalWorkers:1}));
 await s.owner('resume');
 const definition={version:'file-acquisition-v2',url:'https://raw.githubusercontent.com/jbrownlee/Datasets/master/daily-total-female-births.csv',format:'csv'},acquire={operationId:randomUUID(),definition};
 const accepted=await call('tournamentai_acquisition_submit',acquire);
 assert.equal((await call('tournamentai_acquisition_submit',acquire)).attemptId,accepted.attemptId);
 const raw=await check('complete public file without grants',async()=>{
  const a=await until(async()=>{const a=await call('tournamentai_acquisition_inspect',{view:'attempt',id:accepted.attemptId});return ['completed','failed','stopped','interrupted'].includes(a.state)&&a;});assert.equal(a.state,'completed',JSON.stringify(a));assert.equal(a.result.completeTransfer,true);return a.result;
 });
 await s.call('tournamentai_acquisition_submit',{workspaceId:wid,operationId:randomUUID(),definition:{...definition,pagination:{}}},true);
 let study=await call('tournamentai_preparation_define',{operationId:randomUUID(),action:'study',snapshotId:raw.snapshotId,definition:{title:'Phase8B birth-count verification',goal:'Verify the complete public-data scientific workflow; no scientific claim from this software test.',researchUse:'predictive'}});
 const studyId=study.studyId;
 await s.call('tournamentai_preparation_check',{workspaceId:wid,studyId,task:'profile',options:{}},true);
 async function execute(task,options={}){
  const q={studyId,task,options},checked=await call('tournamentai_preparation_check',q);
  const a=await call('tournamentai_preparation_execute',{...q,operationId:randomUUID(),expectedCheckDigest:checked.checkDigest});console.log('START',task,a.attemptId);
  const done=await until(async()=>{const v=await call('tournamentai_preparation_inspect',{view:'attempt',id:a.attemptId});return ['completed','failed','stopped','interrupted'].includes(v.state)&&v;});assert.equal(done.state,'completed',JSON.stringify(done));return done;
 }
 const structure=await execute('structure');
 const exposed=await call('tournamentai_preparation_inspect',{view:'structure',id:studyId});
 evidence.structure=exposed;
 async function define(action,definition){const current=await call('tournamentai_preparation_inspect',{view:'study',id:studyId});return await call('tournamentai_preparation_define',{operationId:randomUUID(),action,studyId,expectedRevision:current.revision,definition});}
 const partition={contract:'predictive-preparation-v2',researchUse:'predictive',timeColumn:'Date',targetColumn:'Births',groupColumns:[],practiceEnd:'1959-05-01',championshipEnd:'1959-09-01',availability:'at-observation',bucketFrequency:null,cadence:'day',observationUnit:'daily total female births',sourceVintage:'Public full-file export acquired at the recorded retrieval time; historical vintage unverified.'};
 await define('partition',partition);await execute('partition');
 await check('Practice profile without disclosure allowances',()=>execute('profile'));
 await check('partition and role changes refused after disclosure',async()=>{
  const current=await call('tournamentai_preparation_inspect',{view:'study',id:studyId});
  for(const changed of [{...partition,practiceEnd:'1959-04-01'},{...partition,timeColumn:'Births',targetColumn:'Date'}]){
   await s.call('tournamentai_preparation_define',{workspaceId:wid,operationId:randomUUID(),action:'partition',studyId,expectedRevision:current.revision,definition:changed},true);
  }
  return {profileBeforePartitionRefused:true,postDisclosureChangesRefused:2};
 });
 const plan={schemaVersion:1,planVersion:1,title:'daily birth-count sequence',intent:'predict next daily birth-count reading',operations:[{type:'cast',column:'Date',as:'date',onInvalid:'null'},{type:'cast',column:'Births',as:'number',onInvalid:'null'},{type:'sort',columns:[{column:'Date',direction:'asc',as:'date'}]}],expectedOutput:{keyColumns:['Date'],timeColumn:'Date',valueColumn:'Births',groupColumns:[],expectedGranularity:'day'},rationale:[],assumptions:[],warnings:[]};
 await define('plan',plan);await execute('practice');
 const finalized=await check('sealed three-stage finalization',()=>execute('finalize'));
 const publication=finalized.result.publication;assert(publication.nativeProjection.datasetVersionId);assert(publication.hopperId);
 const spec={datasetVersionId:publication.nativeProjection.datasetVersionId,scientificVersions:{micro:'micro-league-v2',engine:'tai-engine-v8',tennis:'tai-tennis-v9'},seeds:['1'.repeat(32),'2'.repeat(32)],cycles:1,shape:{codeLines:4,constants:4,variables:4},diversityPasses:0};
 const checked=await call('tournamentai_experiment_check',{spec});
 const submit={operationId:randomUUID(),spec,expectedSpecDigest:checked.specDigest},experiment=await call('tournamentai_experiment_submit',submit);
 assert.equal((await call('tournamentai_experiment_submit',submit)).experimentId,experiment.experimentId);
 const attempts=await check('grant-free Leagues and archived results',async()=>{
  const all=[];for(const id of experiment.attemptIds){const a=await until(async()=>{const a=await call('tournamentai_research_get',{kind:'attempt',id});return ['completed','failed','stopped'].includes(a.state)&&a;});assert.equal(a.state,'completed',JSON.stringify(a));all.push(a);}return all;
 });
 const evaluation={evaluationVersion:'native-exhibition-v1',hopperId:publication.hopperId,candidates:attempts.map(a=>({kind:'archived-champion',championId:a.championId})),researchUse:'first-use'};
 const ec=await call('tournamentai_evaluation_check',{spec:evaluation}),ea=await call('tournamentai_evaluation_submit',{operationId:randomUUID(),spec:evaluation,expectedCheckDigest:ec.checkDigest});
 await check('whole Exhibition cohort and result read without permission',async()=>{
  const a=await until(async()=>{const a=await call('tournamentai_evaluation_inspect',{view:'attempt',id:ea.attemptId});return ['completed','failed','stopped'].includes(a.state)&&a;});assert.equal(a.state,'completed',JSON.stringify(a));return await call('tournamentai_evaluation_inspect',{view:'result',id:ea.attemptId});
 });
 await check('queued cancellation and fresh retry preserve original scientific inputs',async()=>{
  const long={...spec,seeds:['3'.repeat(32),'4'.repeat(32)],cycles:1000000};
  const c=await call('tournamentai_experiment_check',{spec:long});
  const a=await call('tournamentai_experiment_submit',{operationId:randomUUID(),spec:long,expectedSpecDigest:c.specDigest});
  const get=id=>call('tournamentai_research_get',{kind:'attempt',id});
  const states=await until(async()=>{const rows=await Promise.all(a.attemptIds.map(get));return rows.some(r=>r.state==='running')&&rows;});
  const activeId=states.find(r=>r.state==='running').attemptId,queuedId=states.find(r=>r.state==='queued')?.attemptId;assert(queuedId);
  for(const id of [queuedId,activeId])await call('tournamentai_attempt_cancel',{operationId:randomUUID(),attemptId:id});
  for(const id of a.attemptIds)await until(async()=>(await get(id)).state==='stopped');
  const original=await get(activeId);assert.equal(original.championId,null);
  const r=await call('tournamentai_attempt_recover',{operationId:randomUUID(),attemptId:activeId,action:'retry'});
  const retried=await get(r.attemptId);assert.notEqual(r.attemptId,activeId);
  assert.equal(retried.leagueId,original.leagueId);assert.equal(retried.inputHash,original.inputHash);assert.equal(retried.setupHash,original.setupHash);
  await call('tournamentai_attempt_cancel',{operationId:randomUUID(),attemptId:r.attemptId});
  await until(async()=>(await get(r.attemptId)).state==='stopped');
  return {original:activeId,neverStarted:queuedId,retry:r.attemptId,originalInputsPreserved:true};
 });
 await check('archive verification',async()=>{const v=await s.run('archive-verify');assert.equal((v.verification??v.verify).complete,true,JSON.stringify(v));return v;});
 evidence.passed=true;
}catch(e){console.error('WORKFLOW ERROR',e);throw e;}finally{
 try{await s.close();}catch(e){console.error('CLEANUP ERROR',e);}const out=process.env.TOURNAMENTAI_PHASE8E_EVIDENCE_DIR??path.join(s.bin,'../../phase8b-evidence');fs.mkdirSync(out,{recursive:true});fs.writeFileSync(path.join(out,'workflow.json'),JSON.stringify(evidence,null,2));
}
