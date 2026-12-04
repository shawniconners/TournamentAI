// Focused access check through the actual attachment-only MCP adapter.
import {spawn} from 'node:child_process';
import path from 'node:path';
import assert from 'node:assert/strict';
import {randomUUID} from 'node:crypto';
export async function verifyMcp(s, bin) {
  assert(s.namespace.startsWith('desktop-test-8d-'));
  const child = spawn(path.join(bin, 'tournamentai-mcp.exe'), ['--workspace', s.workspace, '--instance', s.namespace, '--connection-v2'], {windowsHide: true, stdio: ['pipe', 'pipe', 'pipe']});
  let seq = 0, buffer = '', stderr = '';
  const pending = new Map();
  child.stderr.on('data', b => stderr += b);
  child.stdout.on('data', b => {
    buffer += b;
    for (let i; (i = buffer.indexOf('\n')) >= 0;) {
      const v = JSON.parse(buffer.slice(0, i)); buffer = buffer.slice(i + 1);
      pending.get(v.id)?.(v); pending.delete(v.id);
    }
  });
  async function request(method, params) {
    const id = ++seq; let timer;
    try { return await new Promise((resolve, reject) => { pending.set(id, resolve); timer = setTimeout(() => reject(Error('MCP timeout: ' + method + ' ' + stderr)), 10000); child.stdin.write(JSON.stringify({jsonrpc: '2.0', id, method, params}) + '\n'); }); }
    finally { clearTimeout(timer); pending.delete(id); }
  }
  async function call(name, args) {
    const v = await request('tools/call', {name, arguments: args});
    assert(!v.error && !v.result?.isError, JSON.stringify(v));
    return v.result.structuredContent.data;
  }
  try {
    const init = await request('initialize', {protocolVersion: '2025-06-18', capabilities: {}, clientInfo: {name: 'ControlPanelVerification', version: '1'}});
    assert(!init.error); child.stdin.write(JSON.stringify({jsonrpc: '2.0', method: 'notifications/initialized'}) + '\n');
    const names = (await request('tools/list', {})).result.tools.map(t => t.name);
    for (const name of ['runtime_status','research_list','research_get','artifact_read','decision_record','experiment_check','experiment_submit','attempt_cancel','attempt_recover','preparation_inspect','preparation_define','preparation_execute','evaluation_inspect','evaluation_check','evaluation_submit','evaluation_control','acquisition_inspect','acquisition_submit','acquisition_control']) assert(names.includes('tournamentai_' + name), name);
    assert(!names.some(n => /panel|monitor|owner|shutdown|resume/.test(n)));
    const workspaceId = s.workspaceId, get = id => call('tournamentai_research_get', {workspaceId, kind: 'attempt', id});
    const list = await call('tournamentai_research_list', {workspaceId, kind: 'attempts', limit: 10}); assert(list.records.length >= 4);
    const bound = await get(s.attempts[0]), unbound = await get(s.attempts[1]);
    assert.equal(bound.decisionId, s.decisionId); assert.equal(unbound.decisionId, null);
    const decision = await call('tournamentai_research_get', {workspaceId, kind: 'decision', id: bound.decisionId});
    assert.equal(decision.intent, 'Compare candidate predictions on the same research data.'); assert(decision.createdAt); assert.equal(decision.originReference, 'verification:example-investigation');
    const complete = await get(s.referenceAttemptId); assert.equal(complete.state, 'completed'); assert(complete.result.championFingerprint);
    const champion = await call('tournamentai_research_get', {workspaceId, kind: 'champion', id: complete.championId});
    const artifact = await call('tournamentai_artifact_read', {workspaceId, artifactId: champion.artifacts.player, offset: 0, length: 1024}); assert(artifact);
    await call('tournamentai_attempt_cancel', {workspaceId, operationId: randomUUID(), attemptId: s.attempts[1]});
    assert.equal((await get(s.attempts[1])).state, 'stopped');
    const runtime = await call('tournamentai_runtime_status', {}); assert(runtime.connected); assert(runtime.operationalMeasurement);
    const current = await get(s.attempts.at(-1));
    if (current.state === 'running') {
      assert(current.progress.total > 0); assert(current.progress.completed > 0);
      console.log(`PASS: actual MCP reports live progress (${current.progress.completed} of ${current.progress.total}) while the Control Panel is paused`);
    }
    console.log('PASS: actual MCP discovery, scientific history/results/Player access, optional Decision retrieval and individual cancellation; no owner-control tools');
  } finally { child.stdin.end(); }
}
