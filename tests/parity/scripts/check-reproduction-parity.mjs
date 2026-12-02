import fs from 'node:fs';import path from 'node:path';import {spawnSync} from 'node:child_process';import {fileURLToPath} from 'node:url';
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'../../..'),profiles=[];
for(const profile of ['debug','release']){
  const run=spawnSync('cargo',['test','--offline','--locked','--manifest-path','crates/reproduction-v2/Cargo.toml',...(profile==='release'?['--release']:[]),'--test','parity','--','--nocapture'],{cwd:root,encoding:'utf8',maxBuffer:16*1024*1024});if(run.stdout)process.stdout.write(run.stdout);if(run.error)throw run.error;if(run.status!==0){if(run.stderr)process.stderr.write(run.stderr);throw new Error(`${profile} reproduction parity failed`);}
  const m=/Exact JS\/Rust reproduction parity: (\d+) cases, (\d+) complete outputs, (\d+) matching errors, (\d+) post-tennis cases, (\d+) streams, (\d+) words; transcript SHA-256 ([a-f0-9]{64})/.exec(run.stdout);if(!m)throw new Error(`Missing ${profile} evidence`);
  profiles.push({profile,cases:Number(m[1]),outputs:Number(m[2]),matchingErrors:Number(m[3]),postTennisCases:Number(m[4]),streams:Number(m[5]),words:Number(m[6]),transcriptSha256:m[7]});
}
const omitProfile=({profile,...rest})=>rest;if(JSON.stringify(omitProfile(profiles[0]))!==JSON.stringify(omitProfile(profiles[1])))throw new Error('Debug/release reproduction transcripts differ');
const target=path.join(root,'crates/reproduction-v2/target/parity-last-run.json');fs.mkdirSync(path.dirname(target),{recursive:true});fs.writeFileSync(target,JSON.stringify({identical:true,batchSize:64,profiles},null,2)+'\n');console.log(`Debug/release reproduction transcript confirmed: ${profiles[0].transcriptSha256}`);
