import {fs,path,assert,fixture,MCP,randomUUID,until,createHash} from './support.mjs';
const f=fixture();let client;const report={schema:'phase8e-cross-path-science',passed:false};
try {
 const {v,imported,planted}=await f.prepare();client=new MCP(f);await client.init();await f.owner('resume');
 const status=await client.call('tournamentai_runtime_status'),workspaceId=status.workspaceId;
 const spec={...planted.spec,cycles:1,seeds:[v.config.seed]};
 assert.equal(spec.datasetVersionId,imported.datasetVersionId);
 const check=(await client.call('tournamentai_experiment_check',{workspaceId,spec})).data;
 const accepted=(await client.call('tournamentai_experiment_submit',{workspaceId,spec,operationId:randomUUID(),expectedSpecDigest:check.specDigest,decisionId:planted.decisionId})).data;
 const request=f.write('independent-native.json',{workspaceId,spec,operationId:randomUUID(),expectedSpecDigest:check.specDigest});
 const native=(await f.run('research','--tool','tournamentai_experiment_submit','--request',request)).data;
 const originals=(await client.call('tournamentai_research_list',{workspaceId,kind:'attempts',filters:{state:'completed'},limit:25})).data.records;
 const reference=originals.find(a=>a.legacyJob==='sample-0-0')??originals.find(a=>a.attemptId!==accepted.attemptIds[0]&&a.attemptId!==native.attemptIds[0]);assert(reference);
 const ids=[accepted.attemptIds[0],native.attemptIds[0],reference.attemptId],results=[];
 for(const id of ids){await until(async()=>{const a=(await client.call('tournamentai_research_get',{workspaceId,kind:'attempt',id})).data;assert(!['stopped','failed','interrupted'].includes(a.state));return a.state==='completed';});results.push((await f.run('archived-result','--attempt',id)).result);}
 const science=r=>{const {elapsedMs,...rest}=r;return rest;};
 assert.deepEqual(science(results[0]),science(results[1]));assert.deepEqual(science(results[0]),science(results[2]));
 async function artifact(id){const chunks=[];for(let offset=0;;){const r=(await client.call('tournamentai_artifact_read',{workspaceId,artifactId:id,offset})).data;chunks.push(Buffer.from(r.content,'base64'));offset+=r.bytes;if(r.eof)break;}const bytes=Buffer.concat(chunks);assert.equal(createHash('sha256').update(bytes).digest('hex'),id);return JSON.parse(bytes);}
 for(let i=0;i<2;i++){const a=(await client.call('tournamentai_research_get',{workspaceId,kind:'attempt',id:ids[i]})).data;const c=(await client.call('tournamentai_research_get',{workspaceId,kind:'champion',id:a.championId})).data;assert.deepEqual(await artifact(c.artifacts.result),results[i]);assert.deepEqual(await artifact(c.artifacts.player),results[i].champion);assert.equal(a.decisionId,i===0?planted.decisionId:null);await client.call('tournamentai_artifact_read',{workspaceId,artifactId:a.inputHash},true);}
 report.passed=true;report.resultAndFullPlayerIdentical=true;report.standaloneV8Identical=true;report.onlyExcludedField='elapsedMs';report.resultHash=createHash('sha256').update(JSON.stringify(science(results[0]))).digest('hex');
 console.log('PASS complete MCP/native/standalone V8 scientific results and full frozen Players; independent artifact hashes; optional Decision has no scientific effect');
} catch(e){report.error=String(e);console.error(e);process.exitCode=1;}
finally {if(client)await client.close().catch(()=>client.child.kill());await f.shutdown();const out=process.env.TOURNAMENTAI_PHASE8E_EVIDENCE_DIR??'target/phase8e';fs.mkdirSync(out,{recursive:true});fs.writeFileSync(path.join(out,'cross-path.json'),JSON.stringify(report,null,2));}
