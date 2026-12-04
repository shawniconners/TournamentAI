import {fs,path,assert,fixture,MCP,randomUUID,until,adapter,cleanEnv} from './support.mjs';
import {execFile} from 'node:child_process';import {promisify} from 'node:util';
const f=fixture(),clients=[],report={schema:'phase8e-mcp-runtime',passed:false,checks:[]};
const pass=name=>{report.checks.push(name);console.log('PASS '+name);};
try {
 const {planted}=await f.prepare();const c=new MCP(f);clients.push(c);const init=await c.init();assert(init.instructions.includes('Decision'));
 const first=await c.call('tournamentai_runtime_status'),workspaceId=first.workspaceId,tools=await c.tools();
 assert.equal(first.data.catalogSchema,10);assert.equal(tools.length,21);assert(!tools.some(t=>/grant|authority|permission|owner|monitor|unload/.test(t.name)));
 for(const tool of tools){assert(tool.outputSchema);assert.equal(tool.annotations.readOnlyHint,!tool.inputSchema.properties.operationId);assert.equal(tool.annotations.openWorldHint,['tournamentai_acquisition_submit','tournamentai_acquisition_control'].includes(tool.name));}
 pass('strict discovery/output schemas and truthful read/write/remote annotations; no authorization or owner controls');
 for(const flags of [[],['--connection-v2','--operate'],['--connection-v2','--artifacts'],['--connection-v2','--remote-acquisition']])await assert.rejects(promisify(execFile)(adapter,['--workspace',f.workspace,'--instance',f.namespace,...flags],{windowsHide:true,env:cleanEnv,timeout:5000}));
 const call=async(name,args={},error=false)=>(await c.call('tournamentai_'+name,{workspaceId,...args},error)).data;
 const spec={...planted.spec,cycles:1};const checked=await call('experiment_check',{spec});
 for(const change of [{...spec,workers:1},{...spec,grantId:randomUUID()}])await call('experiment_check',{spec:change},true);
 await c.call('tournamentai_runtime_status',{workers:1},true);
 await call('research_list',{kind:'attempts',limit:101},true);await call('research_get',{workspaceId:'f'.repeat(64),kind:'attempt',id:'a'.repeat(64)},true);
 pass('retired flags/fields, wrong workspace and oversized query rejected through actual MCP');
 const operationId=randomUUID(),submit={operationId,spec,expectedSpecDigest:checked.specDigest};
 const accepted=await call('experiment_submit',submit);assert.equal((await call('experiment_submit',submit)).experimentId,accepted.experimentId);
 assert.equal((await call('research_get',{kind:'attempt',id:accepted.attemptIds[0]})).state,'queued');
 await call('experiment_submit',{...submit,decisionId:'f'.repeat(64)},true);
 const invalidOperation=randomUUID();await call('experiment_submit',{...submit,operationId:invalidOperation,decisionId:'f'.repeat(64)},true);
 await call('research_get',{kind:'operation',id:invalidOperation},true);
 const receipt=await call('research_get',{kind:'operation',id:operationId});assert.equal(receipt.decisionId,null);assert.equal(receipt.outcome.experimentId,accepted.experimentId);
 await call('attempt_cancel',{operationId:randomUUID(),attemptId:accepted.attemptIds[0]});
 await until(async()=>(await call('research_get',{kind:'attempt',id:accepted.attemptIds[0]})).state==='stopped',5000);
 pass('paused admission, durable replay/conflict, optional Decision, queued cancellation without execution');
 await f.owner('resume');const long={...spec,cycles:1000000,seeds:['a'.repeat(32),'b'.repeat(32)]},lc=await call('experiment_check',{spec:long});
 const active=await call('experiment_submit',{operationId:randomUUID(),spec:long,expectedSpecDigest:lc.specDigest});
 const live=await until(async()=>{const a=await call('research_get',{kind:'attempt',id:active.attemptIds[0]});return a.state==='running'&&a;});
 const leases=(await c.call('tournamentai_runtime_status')).data.operationalMeasurement.computationalLeases.ownerSettings.computation;assert(leases.occupiedSlots<=1);
 const start=Date.now();await call('attempt_cancel',{operationId:randomUUID(),attemptId:active.attemptIds[0]});assert(Date.now()-start<1000);
 await until(async()=>(await call('research_get',{kind:'attempt',id:active.attemptIds[0]})).state==='stopped',5000);
 const stopped=await call('research_get',{kind:'attempt',id:active.attemptIds[0]});assert.equal(stopped.championId,null);
 await call('attempt_cancel',{operationId:randomUUID(),attemptId:active.attemptIds[1]});await f.owner('pause');
 const retry=await call('attempt_recover',{operationId:randomUUID(),attemptId:active.attemptIds[0],action:'retry'}), retried=await call('research_get',{kind:'attempt',id:retry.attemptId});
 assert.notEqual(retried.attemptId,live.attemptId);for(const key of ['leagueId','inputHash','setupHash'])assert.equal(retried[key],live[key]);
 assert.equal(retried.state,'queued');await call('attempt_cancel',{operationId:randomUUID(),attemptId:retry.attemptId});
 pass('CPU lease cap, live progress, responsive cancellation/no partial Champion and fresh original-spec retry');
 await f.owner('resume');const many={...spec,seeds:Array.from({length:26},(_,i)=>i.toString(16).padStart(32,'0'))},mc=await call('experiment_check',{spec:many});
 const batch=await call('experiment_submit',{operationId:randomUUID(),spec:many,expectedSpecDigest:mc.specDigest});assert.equal(batch.attemptIds.length,25);assert.equal(batch.attemptIdsCount,26);
 let cursor,all=[];do{const page=await call('research_list',{kind:'attempts',filters:{experimentId:batch.experimentId},limit:25,...(cursor?{cursor}:{})});all.push(...page.records);cursor=page.nextCursor;}while(cursor);assert.equal(all.length,26);assert.equal(new Set(all.map(a=>a.attemptId)).size,26);
 const page=await call('research_list',{kind:'attempts',limit:1});assert(page.nextCursor);await call('research_list',{kind:'champions',cursor:page.nextCursor},true);await call('research_list',{kind:'attempts',cursor:'💥'},true);
 await until(async()=>{for(const a of all){if((await call('research_get',{kind:'attempt',id:a.attemptId})).state!=='completed')return false;}return true;});
 pass('bounded honest receipts, complete metadata pagination, query-bound cursors and automatic terminal archival');
 await f.owner('pause');
 const pending=[];
 for(let i=0;i<4;i++){
  const queued={...spec,seeds:[(100+i).toString(16).padStart(32,'0')]},qc=await call('experiment_check',{spec:queued});
  pending.push(await call('experiment_submit',{operationId:randomUUID(),spec:queued,expectedSpecDigest:qc.specDigest}));
 }
 const overflow=randomUUID();await call('experiment_submit',{...submit,operationId:overflow},true);await call('research_get',{kind:'operation',id:overflow},true);
 await f.shutdown();await f.run('launch');
 for(const p of pending)assert.equal((await call('research_get',{kind:'attempt',id:p.attemptIds[0]})).state,'stopped');
 const maximum={...spec,seeds:Array.from({length:256},(_,i)=>(1000+i).toString(16).padStart(32,'0'))},cap=await call('experiment_check',{spec:maximum});
 const full=await call('experiment_submit',{operationId:randomUUID(),spec:maximum,expectedSpecDigest:cap.specDigest});assert.equal(full.attemptIdsCount,256);
 const overJobs=randomUUID();await call('experiment_submit',{...submit,operationId:overJobs},true);await call('research_get',{kind:'operation',id:overJobs},true);
 await call('experiment_check',{spec:{...maximum,seeds:[...maximum.seeds,'f'.repeat(32)]}},true);
 await f.shutdown();await f.run('launch');assert((await f.run('monitor')).observation.dispatchPaused);
 let queuedCursor,queuedCount=0;
 do{const p=await call('research_list',{kind:'attempts',filters:{experimentId:full.experimentId},limit:25,...(queuedCursor?{cursor:queuedCursor}:{})});
  for(const a of p.records){assert.equal(a.state,'stopped');queuedCount++;}queuedCursor=p.nextCursor;
 }while(queuedCursor);assert.equal(queuedCount,256);
 pass('four-batch/256-job physical queue bounds, atomic overflow refusal and never-started work stopped by shutdown');
 await f.shutdown();await f.run('launch');assert((await f.run('monitor')).observation.dispatchPaused);assert.equal((await call('research_get',{kind:'operation',id:operationId})).outcome.experimentId,accepted.experimentId);
 await c.close();clients.pop();
 for(const protocol of ['2024-11-05','2025-03-26','2025-06-18','2025-11-25','2026-07-28']){const wire=new MCP(f,{protocol});clients.push(wire);const info=await wire.init();assert.equal(info.protocolVersion,protocol==='2026-07-28'?'2025-11-25':protocol);await wire.tools();await wire.call('tournamentai_runtime_status');await wire.close();clients.pop();}
 await f.shutdown();const offline=new MCP(f);clients.push(offline);await offline.init();assert.equal((await offline.call('tournamentai_runtime_status')).data.connected,false);assert.equal((await f.run('monitor')).observation,null);
 pass('reconnect persistence, paused restart, negotiated wire versions and read/discovery never launching runtime');
 report.passed=true;
}catch(e){report.error=String(e);console.error(e);process.exitCode=1;}
finally{for(const c of clients)await c.close().catch(()=>c.child.kill());await f.shutdown();const out=process.env.TOURNAMENTAI_PHASE8E_EVIDENCE_DIR??'target/phase8e';fs.mkdirSync(out,{recursive:true});fs.writeFileSync(path.join(out,'mcp-runtime.json'),JSON.stringify(report,null,2));}
