import fs from 'node:fs';import path from 'node:path';import os from 'node:os';import assert from 'node:assert/strict';
import {spawn,execFile} from 'node:child_process';import {promisify} from 'node:util';import {randomUUID} from 'node:crypto';import {setTimeout as sleep} from 'node:timers/promises';
export {fs,path,assert,randomUUID,sleep};
export const root=path.resolve(import.meta.dirname,'../..');
export async function until(f,ms=60000){const end=Date.now()+ms;while(Date.now()<end){const r=await f();if(r)return r;await sleep(50);}throw Error('timeout');}
export async function session(){
 const area=fs.mkdtempSync(path.join(os.tmpdir(),'TournamentAI-8b-')),workspace=path.join(area,'research'),namespace='desktop-test-8b-'+randomUUID().replaceAll('-','');
 const bin=path.resolve(process.env.TOURNAMENTAI_BIN??path.join(root,'target/native/debug'));const cli=path.join(bin,'tournamentai-science-cli.exe'),host=path.join(bin,'tournamentai-science-host.exe');
 async function run(command,...args){const r=await promisify(execFile)(cli,[command,'--instance',namespace,'--workspace',workspace,...args],{windowsHide:true,cwd:root,timeout:60000,maxBuffer:8*1024*1024});return JSON.parse(r.stdout);}
 await run('launch','--host',host,'--profile',path.basename(bin)==='debug'?'debug':'release');
 const child=spawn(path.join(bin,'tournamentai-mcp.exe'),['--workspace',workspace,'--instance',namespace,'--connection-v2'],{windowsHide:true,stdio:['pipe','pipe','pipe']});let buffer='',seq=0,stderr='';const pending=new Map();
 child.stderr.on('data',b=>stderr+=b);child.stdout.on('data',b=>{buffer+=b;for(let i;(i=buffer.indexOf('\n'))>=0;){const m=JSON.parse(buffer.slice(0,i));buffer=buffer.slice(i+1);pending.get(m.id)?.(m);pending.delete(m.id);}});
 async function request(method,params){const id=++seq;let timer;try{return await new Promise((resolve,reject)=>{pending.set(id,resolve);timer=setTimeout(()=>reject(Error('MCP timeout '+method+' '+stderr)),20000);child.stdin.write(JSON.stringify({jsonrpc:'2.0',id,method,params})+'\n');});}finally{clearTimeout(timer);pending.delete(id);}}
 async function call(name,args={},failure=false){
  for(let retry=0;;retry++){
   const r=await request('tools/call',{name,arguments:args});
   const code=r.result?.structuredContent?.code;
   // A lost acknowledgement is retried with identical arguments and operationId.
   // This never creates a fresh scientific attempt.
   if(!failure&&retry<10&&code==='acknowledgement_unknown_replay_original_operation'){await sleep(250);continue;}
   if(failure){assert(r.error||r.result?.isError,JSON.stringify(r));return r;}
   assert(!r.error&&!r.result?.isError,JSON.stringify(r));const result=r.result.structuredContent??JSON.parse(r.result.content[0].text);assert.equal(result.interfaceVersion,2);return result.data;
  }
 }
 const init=await request('initialize',{protocolVersion:'2025-06-18',capabilities:{},clientInfo:{name:'Phase8B-verification',version:'1'}});assert(!init.error,JSON.stringify(init));child.stdin.write(JSON.stringify({jsonrpc:'2.0',method:'notifications/initialized'})+'\n');
 async function close(){
  const status=await call('tournamentai_runtime_status'),wid=status.workspaceId;
  for(const kind of ['preparation','acquisition','evaluation']){
   const page=await call(`tournamentai_${kind}_inspect`,{workspaceId:wid,view:'attempts',limit:10});
   for(const a of page.records??[]){if(['queued','running','stop_requested'].includes(a.state)){
    const attemptId=a.attemptId??a.id;
    if(kind==='preparation')await call('tournamentai_attempt_cancel',{workspaceId:wid,operationId:randomUUID(),attemptId});
    else await call(`tournamentai_${kind}_control`,{workspaceId:wid,operationId:randomUUID(),attemptId,action:'cancel'});
   }}
  }
  const leagues=await call('tournamentai_research_list',{workspaceId:wid,kind:'attempts',limit:25});
  for(const a of leagues.records??[]){const id=a.attemptId??a.id;const v=await call('tournamentai_research_get',{workspaceId:wid,kind:'attempt',id});if(['queued','running','stop_requested'].includes(v.state))await call('tournamentai_attempt_cancel',{workspaceId:wid,operationId:randomUUID(),attemptId:id});}
  await sleep(500);child.stdin.end();await until(()=>child.exitCode!==null,5000);await run('owner-shutdown');await until(async()=>!(await run('status')).status,10000);
 }
 async function owner(action,arguments_={}) {
  const view=(await run('monitor')).observation;assert(view);
  const file=path.join(area,'owner-'+randomUUID()+'.json');
  fs.writeFileSync(file,JSON.stringify({instance:view.instance,workspaceId:view.workspaceId,action,arguments:arguments_}));
  return run('monitor-control','--request',file);
 }
 return {area,workspace,namespace,bin,call,request,run,owner,close};
}
