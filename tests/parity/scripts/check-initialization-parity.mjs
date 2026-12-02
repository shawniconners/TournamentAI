import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'../../..');
const profiles=[];
for(const profile of ['debug','release']){
  const args=['test','--offline','--manifest-path','crates/initialization-v1/Cargo.toml',...(profile==='release'?['--release']:[]),'--test','parity','--','--nocapture'];
  const run=spawnSync('cargo',args,{cwd:root,encoding:'utf8',maxBuffer:16*1024*1024});
  if(run.stdout)process.stdout.write(run.stdout);
  if(run.error)throw run.error;
  if(run.status!==0){if(run.stderr)process.stderr.write(run.stderr);throw new Error(`${profile} initialization parity failed`);}
  const match=/Exact JS\/Rust initialization parity: (\d+) cases, (\d+) matching errors; transcript SHA-256 ([a-f0-9]{64})/.exec(run.stdout);
  if(!match)throw new Error(`Missing ${profile} evidence`);
  profiles.push({profile,cases:Number(match[1]),matchingErrors:Number(match[2]),transcriptSha256:match[3]});
}
const omitProfile=({profile,...rest})=>rest;
if(JSON.stringify(omitProfile(profiles[0]))!==JSON.stringify(omitProfile(profiles[1])))throw new Error('Debug/release initialization transcripts differ');
const target=path.join(root,'crates/initialization-v1/target/parity-last-run.json');
fs.mkdirSync(path.dirname(target),{recursive:true});fs.writeFileSync(target,JSON.stringify({identical:true,profiles},null,2)+'\n');
console.log(`Debug/release initialization transcript confirmed: ${profiles[0].transcriptSha256}`);
