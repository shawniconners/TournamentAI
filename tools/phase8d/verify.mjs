// Controlled fixtures only. No installed runtime, user workspace or client profile.
import {verifyMcp} from './mcp.mjs';
import fs from 'node:fs';import path from 'node:path';import os from 'node:os';import net from 'node:net';import assert from 'node:assert/strict';import {execFile,spawn} from 'node:child_process';import {promisify} from 'node:util';import {randomUUID} from 'node:crypto';import {setTimeout as sleep} from 'node:timers/promises';
const exec=promisify(execFile),root=path.resolve(import.meta.dirname,'../..'),bin=path.join(root,'target/native/release'),record=path.join(root,'target/phase8d/control-panel-session.json');fs.mkdirSync(path.dirname(record),{recursive:true});
async function cli(s,command,...args){const r=await exec(path.join(bin,'tournamentai-science-cli.exe'),[command,'--workspace',s.workspace,'--instance',s.namespace,...args],{windowsHide:true,timeout:20000,maxBuffer:1024*1024});return JSON.parse(r.stdout);}
async function research(s,tool,args){const f=path.join(s.area,randomUUID()+'.json');fs.writeFileSync(f,JSON.stringify(args));return (await cli(s,'research','--tool',tool,'--request',f)).data;}
async function native(s,request){return new Promise((resolve,reject)=>{const socket=net.connect(s.pipe),data=Buffer.from(JSON.stringify(request)),head=Buffer.alloc(4);head.writeUInt32BE(data.length);let received=Buffer.alloc(0);const timer=setTimeout(()=>{socket.destroy();reject(Error('native timeout'));},5000);socket.on('connect',()=>socket.write(Buffer.concat([head,data])));socket.on('error',reject);socket.on('data',chunk=>{received=Buffer.concat([received,chunk]);if(received.length>=4&&received.length>=4+received.readUInt32BE()){clearTimeout(timer);socket.end();const v=JSON.parse(received.subarray(4,4+received.readUInt32BE()));if(v.ok)resolve(v.result??v.observation);else reject(Error(v.error));}});socket.on('close',()=>clearTimeout(timer));});}
const observe=s=>native(s,{op:'monitor_observe',workspace_path:s.workspace});
async function control(s,action,args={}){const v=await observe(s);return native(s,{op:'monitor_control',instance:v.instance,workspace_id:v.workspaceId,action,arguments:args});}
async function until(f,ms=10000){const end=Date.now()+ms;while(Date.now()<end){const v=await f();if(v)return v;await sleep(100);}throw Error('verification timeout');}
if(process.argv[2]==='prepare'){
 const area=fs.mkdtempSync(path.join(os.tmpdir(),'TournamentAI-8d-')),workspace=path.join(area,'research'),namespace='desktop-test-8d-'+randomUUID().replaceAll('-','').slice(0,24);
 const sid=(await exec('whoami.exe',['/user','/fo','csv','/nh'],{windowsHide:true})).stdout.match(/S-1-[0-9-]+/)[0];
 const s={area,workspace,namespace,pipe:`\\\\.\\pipe\\TournamentAI.ScienceHost.Prototype.v1.${sid}.Test.${namespace}`,checks:[]};
 const fixture=JSON.parse((await exec(path.join(bin,'examples/monitor_fixture.exe'),[workspace],{windowsHide:true,maxBuffer:1024*1024})).stdout);Object.assign(s,fixture);
 await cli(s,'launch','--host',path.join(bin,'tournamentai-science-host.exe'),'--profile','release');let v=await observe(s);assert(v.dispatchPaused);assert(!('preferredAcquisitionSize' in v.ownerSettings));
 await control(s,'settings',{expectedRevision:v.ownerSettings.revision,computationalWorkers:1});
 const prior=await research(s,'tournamentai_research_list',{workspaceId:s.workspaceId,kind:'attempts',limit:10}),reference=prior.records.find(a=>a.state==='completed');assert(reference);assert(prior.records.some(a=>a.state==='interrupted'));s.referenceAttemptId=reference.attemptId;
 const expected=await research(s,'tournamentai_research_get',{workspaceId:s.workspaceId,kind:'attempt',id:reference.attemptId});
 await control(s,'resume');const spec={...s.spec,cycles:1};const check=await research(s,'tournamentai_experiment_check',{workspaceId:s.workspaceId,spec});
 const accepted=await research(s,'tournamentai_experiment_submit',{workspaceId:s.workspaceId,operationId:randomUUID(),spec,expectedSpecDigest:check.specDigest,decisionId:s.decisionId});
 const id=accepted.attemptIds[0];const completed=await until(async()=>{const a=await research(s,'tournamentai_research_get',{workspaceId:s.workspaceId,kind:'attempt',id});return a.state==='completed'?a:null;});
 assert.equal(completed.resultHash,expected.resultHash);assert.equal(completed.result.championFingerprint,expected.result.championFingerprint);assert.equal(completed.result.provenanceFingerprint,expected.result.provenanceFingerprint);
 s.checks.push('Actual native observed execution matches complete independent V8 result bytes and fingerprints');
 await control(s,'pause');
 for(let i=0;i<2;i++){const spec={...s.spec,seeds:[i===0?s.spec.seeds[0]:'f'.repeat(32)]};const check=await research(s,'tournamentai_experiment_check',{workspaceId:s.workspaceId,spec});const accepted=await research(s,'tournamentai_experiment_submit',{workspaceId:s.workspaceId,operationId:randomUUID(),spec,expectedSpecDigest:check.specDigest,...(i===0?{decisionId:s.decisionId}:{})});(s.attempts??=[]).push(accepted.attemptIds[0]);}
 v=await observe(s);assert(v.dispatchPaused);assert(v.busy);assert(!('operations' in v));
 const bound=await research(s,'tournamentai_research_get',{workspaceId:s.workspaceId,kind:'attempt',id:s.attempts[0]});
 const unbound=await research(s,'tournamentai_research_get',{workspaceId:s.workspaceId,kind:'attempt',id:s.attempts[1]});
 assert.equal(bound.decisionId,s.decisionId);assert.equal(unbound.decisionId,null);assert.equal(bound.state,'queued');assert.equal(unbound.state,'queued');
 s.checks.push('Machine status carries no science; paused research and optional Decision associations remain readable');
 fs.writeFileSync(record,JSON.stringify(s,null,2));console.log(JSON.stringify({passed:true,checks:s.checks,session:record}));
}else if(process.argv[2]==='open'){
 const s=JSON.parse(fs.readFileSync(record)),payload=path.join(root,'target/phase8d/app-'+s.namespace);fs.mkdirSync(payload,{recursive:true});
 for(const f of ['tournament-ai.exe','tournamentai-science-host.exe','tournamentai-science-cli.exe','tournamentai-mcp.exe'])fs.copyFileSync(path.join(bin,f),path.join(payload,f));
 fs.copyFileSync(path.join(root,'src-tauri/icons/icon.ico'),path.join(payload,'tray.ico'));
 fs.cpSync(path.join(root,'target/preparation'),path.join(payload,'preparation'),{recursive:true});
 fs.writeFileSync(path.join(payload,'installation-test.json'),JSON.stringify({namespace:s.namespace,workspace:s.workspace}));
 const clientHome=path.join(s.area,'client-profile');fs.mkdirSync(clientHome,{recursive:true});if(!fs.existsSync(path.join(clientHome,'config.toml')))fs.writeFileSync(path.join(clientHome,'config.toml'),'model = "verification-only"\n[mcp_servers.unrelated]\ncommand = "unchanged-example"\n');
 const child=spawn(path.join(payload,'tournament-ai.exe'),[],{windowsHide:true,detached:true,stdio:'ignore',env:{...process.env,TOURNAMENTAI_SCIENCE_TEST_INSTANCE:s.namespace,TOURNAMENTAI_RESEARCH_WORKSPACE:s.workspace,CODEX_HOME:clientHome}});child.unref();
 Object.assign(s,{payload,clientHome,launcherPid:child.pid});fs.writeFileSync(record,JSON.stringify(s,null,2));console.log(JSON.stringify({opened:true,launcherPid:child.pid,payload}));
}else{
 const s=JSON.parse(fs.readFileSync(record));
 if(process.argv[2]==='launch') {await cli(s,'launch','--host',path.join(bin,'tournamentai-science-host.exe'),'--profile','release');console.log('Isolated runtime launched');}
 else if(process.argv[2]==='enqueue') {const spec={...s.spec,cycles:Number(process.argv[3]??s.spec.cycles),seeds:['1'.repeat(32)]};const check=await research(s,'tournamentai_experiment_check',{workspaceId:s.workspaceId,spec});const accepted=await research(s,'tournamentai_experiment_submit',{workspaceId:s.workspaceId,operationId:randomUUID(),spec,expectedSpecDigest:check.specDigest,decisionId:s.decisionId});s.attempts.push(accepted.attemptIds[0]);fs.writeFileSync(record,JSON.stringify(s,null,2));console.log('Accepted another controlled activity for pause verification');}
 else if(process.argv[2]==='mcp')await verifyMcp(s,bin);
 else if(process.argv[2]==='activity')console.log(JSON.stringify(await research(s,'tournamentai_research_get',{workspaceId:s.workspaceId,kind:'attempt',id:s.attempts.at(-1)})));
 else if(process.argv[2]==='observe')console.log(JSON.stringify(await observe(s)));
 else if(process.argv[2]==='control')console.log(JSON.stringify(await control(s,process.argv[3])));
 else if(process.argv[2]==='connection') {const text=fs.readFileSync(path.join(s.clientHome,'config.toml'),'utf8');assert(text.includes('model = "verification-only"'));assert(text.includes('command = "unchanged-example"'));assert(text.includes('[mcp_servers.tournamentai]'));assert(text.includes('--connection-v2'));assert(!/grant|permission|--operate/.test(text));console.log('PASS: actual supported client setup preserves unrelated settings and uses the current connection');}
 else if(process.argv[2]==='shutdown'){try{await cli(s,'owner-shutdown');}catch(e){if(await observe(s).catch(()=>null))throw e;}console.log('Isolated runtime shutdown confirmed');}
 else throw Error('prepare | open | observe | control pause/resume | connection | shutdown');
}
