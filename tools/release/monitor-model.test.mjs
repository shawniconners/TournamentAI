import ts from 'typescript';import fs from 'node:fs';import assert from 'node:assert/strict';
const {outputText}=ts.transpileModule(fs.readFileSync('src/monitor-model.ts','utf8'),{compilerOptions:{module:ts.ModuleKind.ES2022,target:ts.ScriptTarget.ES2022}});
const {settingsRequest,duration,progress,humanError}=await import('data:text/javascript;base64,'+Buffer.from(outputText).toString('base64'));
for(let n=1;n<=64;n++)assert.deepEqual(settingsRequest(8,String(n),64),{expectedRevision:8,computationalWorkers:n});
for(const n of ['0','1.5','65','NaN',''])assert.throws(()=>settingsRequest(8,n,64));
assert.equal(duration(3661000),'1h 1m');assert.match(progress({state:'running',progress:{completed:2,total:10}}),/2 of 10/);assert.match(progress({state:'waiting',waitingReason:'dispatch_paused'}),/paused/);
assert.match(progress({state:'running',progress:{receivedBytes:1048576}}),/1.0 MB received/);assert.match(progress({state:'stop_requested'}),/stop safely/);
assert(!humanError('archive: secret https://example.invalid/key?secret=123').includes('secret'));
const ui=fs.readFileSync('src/main.ts','utf8');assert(!/Owner-authorized|World<|MCP configuration|preferred acquisition|grant|permission/i.test(ui));assert(!/innerHTML\s*=.*decision/.test(ui));
console.log('PASS: computer-use bounds, truthful progress/stopping, safe errors and removed administration');
const ast=ts.createSourceFile('main.ts',ui,ts.ScriptTarget.ES2022,true,ts.ScriptKind.TS),invoked=new Set();
function visit(n){if(ts.isCallExpression(n)&&n.expression.getText(ast)==='invoke'&&ts.isStringLiteral(n.arguments[0]))invoked.add(n.arguments[0].text);ts.forEachChild(n,visit);}visit(ast);
const permissions=JSON.parse(fs.readFileSync('src-tauri/capabilities/default.json')).permissions,build=fs.readFileSync('src-tauri/build.rs','utf8'),handlers=fs.readFileSync('src-tauri/src/lib.rs','utf8');
for(const command of invoked){assert(build.includes('"'+command+'"'),command+' missing from bridge manifest');assert(permissions.includes('allow-'+command.replaceAll('_','-')),command+' missing from main-window allowlist');assert(handlers.includes('monitor::'+command),command+' missing from command handlers');}
assert(!permissions.includes('allow-monitor-owner-tools'));console.log('PASS: every frontend command has a registered, explicitly allowed native bridge');
