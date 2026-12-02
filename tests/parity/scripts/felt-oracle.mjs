// Test-only stdin/stdout oracle: transpiles the unchanged, hash-verified Felt file
// in memory. It neither installs dependencies nor writes reference/fixture files.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';

const workspace = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../..');
const relative = 'src/lib/racket/felt.ts';
const manifest = JSON.parse(fs.readFileSync(path.join(workspace, 'reference/lovable-v7-import-manifest.json'), 'utf8'));
const bytes = fs.readFileSync(path.join(workspace, 'reference/lovable-v7', relative));
const actualHash = crypto.createHash('sha256').update(bytes).digest('hex');
if (actualHash !== manifest.included.find(file => file.path === relative)?.sha256) throw new Error('Felt source hash mismatch');
const compiled = ts.transpileModule(bytes.toString('utf8'), { compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext } }).outputText;
const felt = await import(`data:text/javascript;base64,${Buffer.from(compiled).toString('base64')}`);
const decode = hex => {
  const buffer = Buffer.from(hex, 'hex');
  if (buffer.length !== 8) throw new Error('Expected f64 bits');
  return buffer.readDoubleBE(0);
};
const bits = value => { const buffer = Buffer.alloc(8); buffer.writeDoubleBE(value); return buffer.toString('hex'); };
const values = list => list.map(decode);
const chunks = [];
let length = 0;
for await (const chunk of process.stdin) { length += chunk.length; if (length > 32 * 1024 * 1024) throw new Error('Oracle input limit'); chunks.push(chunk); }
const requests = JSON.parse(Buffer.concat(chunks).toString('utf8'));
const results = requests.map(request => {
  try {
    if (request.kind === 'normalize') return { ok: true, bits64: bits(felt.feltNum(decode(request.x))) };
    if (request.kind === 'op') return { ok: true, bits64: bits(felt.applyOp(request.op, decode(request.x), decode(request.y))) };
    if (request.kind === 'final') return { ok: true, bits64: bits(felt.finalShot(values(request.variables), request.expectedCount)) };
    if (request.kind === 'shot') {
      const racket = { instructions: request.racket.instructions, constants: values(request.racket.constants), variables: values(request.racket.variables) };
      const visible = values(request.visible), previous = decode(request.previous);
      const result = request.fresh ? felt.executeFelt(racket, request.shape, visible, previous)
        : felt.executeFeltShot(racket, request.shape, visible, previous, values(request.current));
      return { ok: true, bits64: bits(result.shot), variables: result.variables.map(bits) };
    }
    throw new Error('Unknown oracle action');
  } catch { return { ok: false }; }
});
console.log(JSON.stringify({ sourceSha256: actualHash, expectedSourceCommit: manifest.expectedSourceCommit, verifiedSourceCommit: null, results }));
