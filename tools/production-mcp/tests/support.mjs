// Current-interface engineering fixtures. No installed runtime or user-data imports.
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import assert from 'node:assert/strict';
import {execFile,spawn} from 'node:child_process';
import {promisify} from 'node:util';
import {randomUUID,createHash} from 'node:crypto';
import {setTimeout as sleep} from 'node:timers/promises';
export {fs,path,assert,randomUUID,sleep,createHash};
const execute=promisify(execFile);
export const root=path.resolve(import.meta.dirname,'../../..');
const bin=path.resolve(process.env.TOURNAMENTAI_BIN??'target/phase8e/bin');
export const cli=path.resolve(process.env.TOURNAMENTAI_CLI_EXE??path.join(bin,'tournamentai-science-cli.exe'));
export const adapter=path.resolve(process.env.TOURNAMENTAI_MCP_EXE??path.join(bin,'tournamentai-mcp.exe'));
export const host=path.resolve(process.env.TOURNAMENTAI_HOST_EXE??path.join(bin,'tournamentai-science-host.exe'));
export const cleanEnv=Object.fromEntries(Object.entries(process.env).filter(([k])=>!/SUPABASE|BALLHOPPER|LAB_OWNER|DATABASE_URL|API_KEY|API_TOKEN|SERVICE_ROLE|CAPABILITY_URL|STAGE_URL|TAI_RALLY_FIXTURE|TOURNAMENTAI_RESEARCH_WORKSPACE/i.test(k)));
export async function until(probe,timeout=60000){const deadline=Date.now()+timeout;let last;while(Date.now()<deadline){const v=await probe();last=v;if(v)return v;await sleep(50);}throw Error(`Timeout ${JSON.stringify(last)}`);}
export function fixture(){
 const area=fs.mkdtempSync(path.join(os.tmpdir(),'TournamentAI-8e-')),workspace=path.join(area,'research'),namespace='desktop-test-8e-'+randomUUID().replaceAll('-','');
 async function run(command,...args){if(command==='launch'&&!args.includes('--host'))args.push('--host',host);const {stdout}=await execute(cli,[command,'--instance',namespace,'--workspace',workspace,...args],{cwd:root,env:cleanEnv,windowsHide:true,timeout:60000,maxBuffer:24*1024*1024});return JSON.parse(stdout);}
 const write=(name,value)=>{const file=path.join(area,name);fs.writeFileSync(file,JSON.stringify(value));return file;};
 async function owner(action,args={}){const view=(await run('monitor')).observation;assert(view);return run('monitor-control','--request',write('owner-'+randomUUID()+'.json',{instance:view.instance,workspaceId:view.workspaceId,action,arguments:args}));}
 async function shutdown(){if((await run('monitor')).observation)await run('owner-shutdown');}
 async function prepare(){
  assert(!fs.existsSync(workspace));
  const seed=process.env.TOURNAMENTAI_FIXTURE_EXE??path.join(root,'target/native/release/examples/monitor_fixture.exe');
  const planted=JSON.parse((await execute(seed,[workspace],{cwd:root,env:cleanEnv,windowsHide:true,maxBuffer:1024*1024})).stdout);
  await run('launch');
  const view=(await run('monitor')).observation;assert(view.dispatchPaused);
  await owner('settings',{expectedRevision:view.ownerSettings.revision,computationalWorkers:1});
  return {v:JSON.parse(fs.readFileSync(path.join(root,'tools/phase8d/prepared-fixture.json'))),imported:{datasetVersionId:planted.datasetVersionId},planted};
 }
 return {area,workspace,namespace,run,write,shutdown,prepare,owner};
}
export class MCP {
 constructor(f,{protocol='2025-06-18',executable=adapter}={}){
  this.seq=0;this.pending=new Map();this.lines=[];this.stderr='';this.protocol=protocol;
  this.child=spawn(executable,['--workspace',f.workspace,'--instance',f.namespace,'--connection-v2'],{env:cleanEnv,windowsHide:true,stdio:['pipe','pipe','pipe']});
  this.child.stderr.on('data',b=>this.stderr+=b);let buffer='';
  this.child.stdout.on('data',b=>{buffer+=b;for(let i;(i=buffer.indexOf('\n'))>=0;){const line=buffer.slice(0,i);buffer=buffer.slice(i+1);assert(Buffer.byteLength(line)<=64*1024);const msg=JSON.parse(line);this.lines.push(msg);const pending=this.pending.get(msg.id);if(pending){this.pending.delete(msg.id);pending.resolve(msg);}}});
  this.child.on('exit',()=>{for(const pending of this.pending.values())pending.reject(Error('adapter exited'));this.pending.clear();});
 }
 async request(method,params){const id=++this.seq;let timer;try{return await new Promise((resolve,reject)=>{this.pending.set(id,{resolve,reject});timer=setTimeout(()=>reject(Error('MCP timeout '+method)),15000);this.child.stdin.write(JSON.stringify({jsonrpc:'2.0',id,method,params})+'\n');});}finally{clearTimeout(timer);this.pending.delete(id);}}
 notify(method,params){this.child.stdin.write(JSON.stringify({jsonrpc:'2.0',method,params})+'\n');}
 async init(){const r=await this.request('initialize',{protocolVersion:this.protocol,capabilities:{},clientInfo:{name:'TournamentAI-engineering-verification',version:'2'}});assert(!r.error,JSON.stringify(r));this.notify('notifications/initialized');return r.result;}
 async tools(){const r=await this.request('tools/list',{});assert(!r.error,JSON.stringify(r));return r.result.tools;}
 async call(name,args={},error=false){const r=await this.request('tools/call',{name,arguments:args});if(error){assert(r.error||r.result?.isError,JSON.stringify(r));return r;}assert(!r.error&&!r.result?.isError,JSON.stringify(r));const value=r.result.structuredContent??JSON.parse(r.result.content[0].text);assert.deepEqual(value,JSON.parse(r.result.content[0].text));assert.equal(value.interfaceVersion,2);return value;}
 async close(){this.child.stdin.end();await until(()=>this.child.exitCode!==null,5000);assert.equal(this.child.exitCode,0);assert.match(this.stderr,/runtime left untouched/);}
}
