// New weight vectors only; existing expected bytes are compared, never replaced.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
const scripts=path.dirname(fileURLToPath(import.meta.url));
const root=path.resolve(scripts,'../../..');
const target=path.join(root,'crates/weights-v1/tests/data/reference-vectors.json');
const bytes=execFileSync(process.execPath,[path.join(scripts,'weights-oracle.mjs'),'--vectors'],{maxBuffer:4*1024*1024});
if(fs.existsSync(target)){
  if(!fs.readFileSync(target).equals(bytes))throw new Error('Weights vectors differ; refusing to overwrite expectations.');
}else{fs.mkdirSync(path.dirname(target),{recursive:true});fs.writeFileSync(target,bytes,{flag:'wx'});}
const data=JSON.parse(bytes);
console.log(`Verified ${data.vectors.length} frozen scenarios / ${data.vectors.reduce((n,v)=>n+v.request.actions.length,0)} actions; SHA-256 ${crypto.createHash('sha256').update(bytes).digest('hex')}`);
