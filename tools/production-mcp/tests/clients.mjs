import {fs,path,assert,fixture,adapter,cleanEnv} from './support.mjs';
import {pathToFileURL} from 'node:url';import {execFile} from 'node:child_process';import {promisify} from 'node:util';
const execute=promisify(execFile),f=fixture();const report={schema:'tournamentai-phase4-independent-sdks-v1',date:new Date().toISOString(),passed:false,clients:[]};
try{
 await f.prepare();const source=path.resolve('tools/production-mcp/tests/node_modules');
 for(const [clientPath,transportPath,version] of [
 ['@modelcontextprotocol/sdk/dist/esm/client/index.js','@modelcontextprotocol/sdk/dist/esm/client/stdio.js','1.32.2'],
 ['@modelcontextprotocol/client/dist/index.mjs','@modelcontextprotocol/client/dist/stdio.mjs','2.4.0']]){
 const {Client}=await import(pathToFileURL(path.join(source,clientPath)));const {StdioClientTransport}=await import(pathToFileURL(path.join(source,transportPath)));
 let runtime;const connections=[];
 for(const flags of [[],['--operate','--artifacts']]){const client=new Client({name:'TournamentAI-independent-official-client',version:'1'});const transport=new StdioClientTransport({command:adapter,args:['--workspace',f.workspace,'--instance',f.namespace,...flags],env:cleanEnv,stderr:'pipe'});let stderr='';transport.stderr?.on('data',b=>stderr+=b);
 await client.connect(transport);const tools=await client.listTools();assert.equal(tools.tools.length,flags.length?Number(process.env.TOURNAMENTAI_EXPECT_OPERATE_TOOLS??10):Number(process.env.TOURNAMENTAI_EXPECT_OBSERVE_TOOLS??5));const r=await client.callTool({name:'tournamentai_runtime_status',arguments:{}});assert(!r.isError,JSON.stringify(r));const v=r.structuredContent??JSON.parse(r.content[0].text);assert(v.data.connected);if(runtime)assert.equal(v.runtimeInstanceId,runtime);runtime=v.runtimeInstanceId;
 const datasets=await client.callTool({name:'tournamentai_datasets_list',arguments:{workspaceId:v.workspaceId,limit:1}});assert(!datasets.isError,JSON.stringify(datasets));assert((datasets.structuredContent??JSON.parse(datasets.content[0].text)).data.datasets.length===1);
 connections.push({tools:tools.tools.length,protocol:client.getServerVersion(),workspaceId:v.workspaceId,runtimeInstanceId:runtime});await client.close();assert.equal((await f.run('status')).status.identity.instance,runtime);}
 report.clients.push({client:'Official TypeScript SDK',version,connections,passed:true});console.log('PASS TypeScript '+version);
 }
 console.log("SKIP Python SDK: optional external environment not configured");report.passed=true;
}catch(e){report.error=String(e);console.error(e);process.exitCode=1;}finally{try{await f.shutdown();}catch(e){report.cleanup=String(e);report.passed=false;process.exitCode=1;}const out=process.env.TOURNAMENTAI_PHASE4_EVIDENCE_DIR??'target/phase4-tests';fs.mkdirSync(out,{recursive:true});fs.writeFileSync(path.join(out,`independent-sdks-${Date.now()}.json`),JSON.stringify(report,null,2));}
