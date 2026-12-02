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
export const cli=path.resolve(process.env.TOURNAMENTAI_CLI_EXE??'target/release-payload/tournamentai-science-cli.exe');
export const adapter=path.resolve(process.env.TOURNAMENTAI_MCP_EXE??'target/release-payload/tournamentai-mcp.exe');
export const host=path.resolve(process.env.TOURNAMENTAI_HOST_EXE??'target/release-payload/tournamentai-science-host.exe');
export const cleanEnv=Object.fromEntries(Object.entries(process.env).filter(([k])=>!/SUPABASE|BALLHOPPER|LAB_OWNER|DATABASE_URL|API_KEY|API_TOKEN|SERVICE_ROLE|CAPABILITY_URL|STAGE_URL|TAI_RALLY_FIXTURE|TOURNAMENTAI_RESEARCH_WORKSPACE/i.test(k)));
export async function until(probe,timeout=60000){const deadline=Date.now()+timeout;let last;while(Date.now()<deadline){try{const v=await probe();if(v)return v;}catch(e){last=e;}await sleep(50);}throw Error(`Timeout ${last??''}`);}
export function fixture(){
 const area=fs.mkdtempSync(path.join(os.tmpdir(),'TournamentAI-phase4-')),workspace=path.join(area,'research'),namespace='desktop-test-phase4-'+randomUUID().replaceAll('-','');
 async function run(command,...args){if(command==='launch'&&!args.includes('--host'))args.push('--host',host);const {stdout,stderr}=await execute(cli,[command,'--instance',namespace,'--workspace',workspace,...args],{cwd:root,env:cleanEnv,windowsHide:true,timeout:60000,maxBuffer:24*1024*1024});assert.equal(stderr,'');return JSON.parse(stdout);}
 const write=(name,value)=>{const f=path.join(area,name);fs.writeFileSync(f,JSON.stringify(value));return f;};
 async function shutdown(){const s=(await run('status')).status;if(!s)return;
 const inv=(await run('inventory')).inventory;
 for(const b of inv?.batches??[])await run('cancel-batch','--instance-id',s.identity.instance,'--batch',b.batch);
 await until(async()=>((await run('inventory')).inventory?.jobs??[]).every(j=>['stopped','failed','completed'].includes(j.state)));
 for(const j of (await run('inventory')).inventory?.jobs??[])await run('release','--instance-id',s.identity.instance,'--job',j.job,'--confirm','true');
 let lost;try{await run('shutdown','--instance-id',s.identity.instance,'--job',s.identity.job,'--discard-completed','true');}catch(e){lost=e;}await until(async()=>!(await run('status')).status);}
 const policy=(overrides={})=>({grantId:randomUUID(),maxAttempts:12,maxCycleUnits:4000012,maxCyclesPerLeague:1000000,maxLeaguesPerExperiment:4,maxWorkers:1,maxCodeLines:100,maxConstants:100,maxVariables:100,maxDiversityPasses:100,...overrides});
 async function grant(p){return (await run('authority','--request',write('policy.json',p))).authority;}
 async function prepare(){const v=JSON.parse(fs.readFileSync('crates/science-host/target/step28-vectors.json'))[0],pair=path.join(area,'pair');fs.mkdirSync(pair);for(const [file,field] of [['manifest.json','manifest'],['practice.json','practice'],['championship.json','championship']])fs.writeFileSync(path.join(pair,file),v[field]);const imported=(await run('import','--pair',pair,'--request-id','public-vector','--host',host)).import;return {v,imported};}
 return {area,workspace,namespace,run,write,shutdown,policy,grant,prepare};
}
export class MCP {
 constructor(f,{operate=false,artifacts=false,practice=false,evaluationResults=false,remoteAcquisition=false,protocol='2025-06-18',executable=adapter}={}){this.seq=0;this.pending=new Map();this.lines=[];this.stderr='';this.protocol=protocol;
 this.child=spawn(executable,['--workspace',f.workspace,'--instance',f.namespace,...(operate?['--operate']:[]),...(artifacts?['--artifacts']:[]),...(practice?['--practice-data']:[]),...(evaluationResults?['--evaluation-results']:[]),...(remoteAcquisition?['--remote-acquisition']:[])],{env:cleanEnv,windowsHide:true,stdio:['pipe','pipe','pipe']});
 this.child.stderr.on('data',b=>this.stderr+=b);let buffer='';this.child.stdout.on('data',b=>{buffer+=b;for(let i;(i=buffer.indexOf('\n'))>=0;){const line=buffer.slice(0,i);buffer=buffer.slice(i+1);assert(Buffer.byteLength(line)<=64*1024);const msg=JSON.parse(line);this.lines.push(msg);const p=this.pending.get(msg.id);if(p){this.pending.delete(msg.id);p.resolve(msg);}}});this.child.on('exit',()=>{for(const p of this.pending.values())p.reject(Error('adapter exited'));this.pending.clear();});
 }
 async request(method,params){const id=++this.seq;const promise=new Promise((resolve,reject)=>this.pending.set(id,{resolve,reject}));this.child.stdin.write(JSON.stringify({jsonrpc:'2.0',id,method,params})+'\n');return await Promise.race([promise,sleep(15000).then(()=>{throw Error(`MCP timeout ${method}`);})]);}
 notify(method,params){this.child.stdin.write(JSON.stringify({jsonrpc:'2.0',method,params})+'\n');}
 async init(){const r=await this.request('initialize',{protocolVersion:this.protocol,capabilities:{},clientInfo:{name:'TournamentAI-independent-wire-test',version:'1'}});assert(!r.error,JSON.stringify(r));this.notify('notifications/initialized');return r.result;}
 async tools(){const r=await this.request('tools/list',{});assert(!r.error,JSON.stringify(r));return r.result.tools;}
 async call(name,args={},error){const r=await this.request('tools/call',{name,arguments:args});if(error){assert(r.error||r.result?.isError,JSON.stringify(r));return r;}assert(!r.error&&!r.result?.isError,JSON.stringify(r));const v=r.result.structuredContent??JSON.parse(r.result.content[0].text);assert.deepEqual(v,JSON.parse(r.result.content[0].text));return v;}
 async close(){this.child.stdin.end();await until(()=>this.child.exitCode!==null,5000);assert.equal(this.child.exitCode,0);assert.match(this.stderr,/runtime left untouched/);}
}
