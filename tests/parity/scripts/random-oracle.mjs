// Test-only oracle using the exact, hash-verified imported random.ts. No file
// writes, network, entropy calls, scientific path rewriting or fixture updates.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';

const workspace = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../..');
const relative = 'src/lib/engine/random.ts';
const manifest = JSON.parse(fs.readFileSync(path.join(workspace, 'reference/lovable-v7-import-manifest.json'), 'utf8'));
const bytes = fs.readFileSync(path.join(workspace, 'reference/lovable-v7', relative));
const sourceSha256 = crypto.createHash('sha256').update(bytes).digest('hex');
if (sourceSha256 !== manifest.included.find(file => file.path === relative)?.sha256) throw new Error('Random source hash mismatch');
const code = ts.transpileModule(bytes.toString('utf8'), { compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext } }).outputText;
const reference = await import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`);
const text = units => units.map(unit => String.fromCharCode(unit)).join('');
const bits = value => { const bytes = Buffer.alloc(8); bytes.writeDoubleBE(value); return bytes.toString('hex'); };
const decode = hex => Buffer.from(hex, 'hex').readDoubleBE(0);
function execute(request) {
  try {
    if (request.kind === 'hash') return { ok: true, hash: reference.cyrb128(text(request.units)) };
    const rng = request.kind === 'state' ? new reference.Rng(request.state) : reference.stream(text(request.seed), text(request.path));
    const initialState = [...rng.s];
    let draws = 0;
    const next = rng.next.bind(rng);
    // Observation on this test instance only. uniformInt/unit53 call the exact
    // original next() and we count calls without consuming any additional words.
    rng.next = () => { draws++; return next(); };
    const results = request.actions.map(action => {
      const before = draws;
      try {
        let result;
        if (action.kind === 'next') result = { ok: true, value: rng.next() };
        else if (action.kind === 'uniform') result = { ok: true, value: rng.uniformInt(decode(action.boundBits64)) };
        else if (action.kind === 'unit53') result = { ok: true, bits64: bits(rng.unit53()) };
        else throw new Error('Unknown action');
        return { ...result, draws: draws - before, state: [...rng.s] };
      } catch { return { ok: false, draws: draws - before, state: [...rng.s] }; }
    });
    return { ok: true, initialState, results, finalState: [...rng.s] };
  } catch { return { ok: false }; }
}
const identity = { version: reference.RANDOM_VERSION, sourceSha256, archiveSha256: manifest.archiveSha256, expectedSourceCommit: manifest.expectedSourceCommit, verifiedSourceCommit: null };
if (process.argv[2] === '--vectors') {
  const utf16 = value => Array.from({ length: value.length }, (_, index) => value.charCodeAt(index));
  const actions = [...Array.from({ length: 8 }, () => ({ kind: 'next' })),
    ...[1, 2, 3, 7, 65537, 2147483649, 4294967295, 4294967296, 0, -1, 1.5, NaN, Infinity].map(n => ({ kind: 'uniform', boundBits64: bits(n) })),
    ...Array.from({ length: 4 }, () => ({ kind: 'unit53' })), { kind: 'next' }];
  const strings = ['', 'a', '0123456789abcdef0123456789abcdef', 'é', 'e\u0301', '日本語', '🎾', '\ud800', '\udc00', '\ud83c\udfbe', 'a\0b', 'seed|path'];
  const requests = [
    ...strings.map(value => ({ kind: 'hash', units: utf16(value) })),
    ...strings.map(value => ({ kind: 'stream', seed: utf16(value), path: utf16('initial/player/0/instructions'), actions })),
    ...[[0, 0, 0, 0], [1, 2, 3, 4], [4294967295, 4294967295, 4294967295, 4294967295], [0, 0, 1, 0]].map(state => ({ kind: 'state', state, actions })),
  ];
  console.log(JSON.stringify({ schema: 'tournamentai-random-reference-v1', reference: identity, vectors: requests.map(request => ({ request, expected: execute(request) })) }, null, 2));
} else {
  const chunks = [];
  let size = 0;
  for await (const chunk of process.stdin) { size += chunk.length; if (size > 32 * 1024 * 1024) throw new Error('Oracle input limit'); chunks.push(chunk); }
  const requests = JSON.parse(Buffer.concat(chunks).toString('utf8'));
  const results = requests.map(execute);
  const resultSha256 = crypto.createHash('sha256').update(JSON.stringify(results)).digest('hex');
  console.log(JSON.stringify({ reference: identity, resultSha256, results }));
}
