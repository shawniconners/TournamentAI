// Both profiles must match the unchanged JS oracle and the same exact transcript.
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'../../..');
const profiles=[];
for(const profile of ['debug','release']){
  const args=['test','--manifest-path','crates/weights-v1/Cargo.toml',...(profile==='release'?['--release']:[]),'--test','parity','--','--nocapture'];
  const run=spawnSync('cargo',args,{cwd:root,encoding:'utf8',maxBuffer:16*1024*1024});
  if(run.stdout)process.stdout.write(run.stdout);
  if(run.error)throw run.error;
  if(run.status!==0){if(run.stderr)process.stderr.write(run.stderr);throw new Error(`${profile} weight parity failed`);}
  const match=/Exact JS\/Rust weights parity: (\d+) scenarios, (\d+) actions, (\d+) words, (\d+) matching errors; transcript SHA-256 ([a-f0-9]{64})/.exec(run.stdout);
  if(!match)throw new Error(`Missing ${profile} evidence`);
  profiles.push({profile,scenarios:Number(match[1]),actions:Number(match[2]),words:Number(match[3]),matchingErrors:Number(match[4]),transcriptSha256:match[5]});
}
if(JSON.stringify(profiles[0],Object.keys(profiles[0]).filter(k=>k!=='profile'))!==JSON.stringify(profiles[1],Object.keys(profiles[1]).filter(k=>k!=='profile')))throw new Error('Debug/release weight transcripts differ');
const target=path.join(root,'crates/weights-v1/target/parity-last-run.json');
fs.mkdirSync(path.dirname(target),{recursive:true});fs.writeFileSync(target,JSON.stringify({identical:true,profiles},null,2)+'\n');
console.log(`Debug/release weights transcript confirmed: ${profiles[0].transcriptSha256}`);
