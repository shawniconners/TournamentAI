import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'../../..');
const bytes=execFileSync(process.execPath,[path.join(root,'tests/parity/scripts/initialization-oracle.mjs'),'--vectors'],{maxBuffer:32*1024*1024});
const dest=path.join(root,'crates/initialization-v1/tests/data/reference-vectors.json');
fs.mkdirSync(path.dirname(dest),{recursive:true});
if(fs.existsSync(dest)){if(!fs.readFileSync(dest).equals(bytes))throw new Error('Frozen initialization vectors differ; refusing to overwrite');}
else fs.writeFileSync(dest,bytes,{flag:'wx'});
console.log(`Verified ${JSON.parse(bytes).vectors.length} frozen initialization cases; ${bytes.length} bytes; SHA-256 ${crypto.createHash('sha256').update(bytes).digest('hex')}`);
