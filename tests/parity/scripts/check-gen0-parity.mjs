import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'../../..');
const profiles=[];
for(const profile of ['debug','release']){
  const args=['test','--offline','--locked','--manifest-path','crates/gen0-v2/Cargo.toml',...(profile==='release'?['--release']:[]),'--test','parity','--','--nocapture'];
  const run=spawnSync('cargo',args,{cwd:root,encoding:'utf8',maxBuffer:16*1024*1024});
  if(run.stdout)process.stdout.write(run.stdout);
  if(run.error)throw run.error;
  if(run.status!==0){if(run.stderr)process.stderr.write(run.stderr);throw new Error(`${profile} gen0 parity failed`);}
  const match=/Exact JS\/Rust gen0 parity: (\d+) cases, (\d+) complete Players, (\d+) matching errors, (\d+) streams, (\d+) words; transcript SHA-256 ([a-f0-9]{64})/.exec(run.stdout);
  if(!match)throw new Error(`Missing ${profile} evidence`);
  profiles.push({profile,cases:Number(match[1]),players:Number(match[2]),matchingErrors:Number(match[3]),streams:Number(match[4]),words:Number(match[5]),transcriptSha256:match[6]});
}
const omitProfile=({profile,...rest})=>rest;
if(JSON.stringify(omitProfile(profiles[0]))!==JSON.stringify(omitProfile(profiles[1])))throw new Error('Debug/release gen0 transcripts differ');
const target=path.join(root,'crates/gen0-v2/target/parity-last-run.json');
fs.mkdirSync(path.dirname(target),{recursive:true});fs.writeFileSync(target,JSON.stringify({identical:true,batchSize:128,profiles},null,2)+'\n');
console.log(`Debug/release gen0 transcript confirmed: ${profiles[0].transcriptSha256}`);
