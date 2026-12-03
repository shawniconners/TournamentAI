// Targeted real MCP/native/runtime check. Uses a new temporary workspace only.
import {session,assert,randomUUID,path} from '../phase8b/session.mjs';
const s=await session();
try {
 const envelope=async()=> (await s.request('tools/call',{name:'tournamentai_runtime_status',arguments:{}})).result.structuredContent;
 const before=await envelope(),workspaceId=before.workspaceId;
 const tools=(await s.request('tools/list',{})).result.tools;
 const recorder=tools.find(t=>t.name==='tournamentai_decision_record');assert(recorder);
 assert(!tools.some(t=>t.name==='tournamentai_attempt_unload'));
 assert.equal(recorder.annotations.readOnlyHint,false);
 for(const t of tools.filter(t=>t.inputSchema.properties.operationId && t.name!==recorder.name)){
  assert(t.inputSchema.properties.decisionId,t.name);assert(!t.inputSchema.required.includes('decisionId'),t.name);
 }
 const request={workspaceId,operationId:randomUUID(),intent:'Compare matched seeds — 科学',basis:'<script>untrusted()</script>',rationale:'Use identical frozen inputs.',originReference:'opaque:conversation/42'};
 const accepted=await s.call(recorder.name,request),id=accepted.decisionId;
 assert.match(id,/^[0-9a-f]{64}$/);assert.notEqual(id,workspaceId);
 assert.equal(accepted.decision.intent,request.intent);assert.match(accepted.decision.createdAt,/^\d{4}-\d\d-\d\dT.*Z$/);
 assert.equal((await s.call(recorder.name,request)).decisionId,id);
 await s.call(recorder.name,{...request,rationale:'conflict'},true);
 await s.call(recorder.name,{...request,operationId:randomUUID(),createdAt:'caller supplied'},true);
 await s.call(recorder.name,{...request,operationId:randomUUID(),workspaceId:'f'.repeat(64)},true);
 const receipt=await s.call('tournamentai_research_get',{workspaceId,kind:'operation',id:request.operationId});
 assert.equal(receipt.outcome.decisionId,id);assert.equal(receipt.decisionId,null);
 const second=await s.call(recorder.name,{...request,operationId:randomUUID(),originReference:undefined});assert.equal(second.decision.originReference,null);
 const page=await s.call('tournamentai_research_list',{workspaceId,kind:'decisions',limit:1});assert.equal(page.records.length,1);assert(page.nextCursor);
 const third=await s.call(recorder.name,{...request,operationId:randomUUID(),intent:'a later decision'});
 const last=await s.call('tournamentai_research_list',{workspaceId,kind:'decisions',limit:1,cursor:page.nextCursor});
 assert.equal(last.nextCursor,null);assert.equal(last.records[0].decisionId,second.decisionId);assert.notEqual(last.records[0].decisionId,third.decisionId);
 const large={workspaceId,operationId:randomUUID(),intent:'x'.repeat(2000),basis:'y'.repeat(2000),rationale:'z'.repeat(2000)};
 const bounded=await s.call(recorder.name,large);assert.equal(bounded.decision.rationale.length,2000);
 await s.run('owner-shutdown');
 await s.run('launch','--host',path.join(s.bin,'tournamentai-science-host.exe'),'--profile','release');
 const after=await envelope();assert.notEqual(after.runtimeInstanceId,before.runtimeInstanceId);
 assert.deepEqual(await s.call('tournamentai_research_get',{workspaceId,kind:'decision',id}),accepted.decision);
 assert.equal((await s.call(recorder.name,request)).decisionId,id);
 console.log(JSON.stringify({passed:true,checks:'MCP discovery, optional schema, immutable record, replay/conflict, strict fields, workspace binding, bounded listing, pagination, durable receipt, runtime restart persistence',workspace:s.workspace}));
} finally {await s.close();}
