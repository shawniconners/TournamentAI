// Gather exact cached dependency notices. No dependency is relicensed as project code.
import fs from 'node:fs';import path from 'node:path';import {root,run,write,hash,read} from './common.mjs';
const packages=new Map();
for(const manifest of ['src-tauri/Cargo.toml','tools/production-mcp/Cargo.toml']){
 const m=JSON.parse(run('cargo',['metadata','--offline','--format-version','1','--filter-platform','x86_64-pc-windows-msvc','--manifest-path',manifest],{stdio:'pipe',encoding:'utf8',maxBuffer:64*1024*1024}).stdout);
 const nodes=new Map(m.resolve.nodes.map(n=>[n.id,n])),ids=new Set();const walk=id=>{if(ids.has(id))return;ids.add(id);for(const d of nodes.get(id)?.deps??[])walk(d.pkg);};walk(m.resolve.root);
 for(const p of m.packages.filter(p=>p.source&&ids.has(p.id)))packages.set(p.name+'-'+p.version,p);
}
const previous=fs.existsSync(path.join(root,'licenses/components.json'))?read('licenses/components.json').components:[];
const entries=[];
for(const [id,p]of [...packages].sort()){
 const dir=path.dirname(p.manifest_path);const files=fs.readdirSync(dir,{withFileTypes:true}).filter(e=>e.isFile()&&/^(LICENSE|LICENCE|COPYING|NOTICE|THIRDPARTY)/i.test(e.name));
 const retained=[];for(const f of files){const name='licenses/rust/'+id+'/'+f.name;fs.mkdirSync(path.dirname(path.join(root,name)),{recursive:true});fs.copyFileSync(path.join(dir,f.name),path.join(root,name));retained.push({file:name,sha256:hash(path.join(root,name))});}
 if(!retained.length){const approved=previous.find(e=>e.ecosystem==='cargo'&&e.name===p.name&&e.version===p.version&&e.license===p.license);for(const n of approved?.notices??[])if(fs.existsSync(path.join(root,n.file))&&hash(path.join(root,n.file))===n.sha256)retained.push(n);if(!retained.length)throw Error('Missing license text; review exact upstream source: '+id);}
 if(p.license==='MPL-2.0'){
   const target=path.join(root,'licenses/covered-source',id);fs.mkdirSync(path.dirname(target),{recursive:true});fs.cpSync(dir,target,{recursive:true,filter:f=>!f.endsWith('.cargo-ok')});
 }
 entries.push({ecosystem:'cargo',name:p.name,version:p.version,license:p.license,repository:p.repository,notices:retained,coveredSource:p.license==='MPL-2.0'?'licenses/covered-source/'+id:null});
}
for(const lockfile of ['package-lock.json','tests/parity/package-lock.json']){
 const lock=read(lockfile);for(const [loc,p]of Object.entries(lock.packages)){if(!loc)continue;const dir=path.resolve(root,path.dirname(lockfile),loc);if(!fs.existsSync(path.join(dir,'package.json')))continue;const pkg=JSON.parse(fs.readFileSync(path.join(dir,'package.json'))),id=pkg.name.replaceAll('/','_')+'-'+pkg.version;const retained=[];
  for(const f of fs.readdirSync(dir,{withFileTypes:true}).filter(e=>e.isFile()&&/^(LICENSE|LICENCE|COPYING|NOTICE|THIRDPARTY)/i.test(e.name))){const name='licenses/npm/'+id+'/'+f.name;fs.mkdirSync(path.dirname(path.join(root,name)),{recursive:true});fs.copyFileSync(path.join(dir,f.name),path.join(root,name));retained.push({file:name,sha256:hash(path.join(root,name))});}
  if(!entries.some(e=>e.ecosystem==='npm'&&e.name===pkg.name&&e.version===pkg.version))entries.push({ecosystem:'npm',name:pkg.name,version:pkg.version,license:pkg.license??p.license,role:pkg.name==='@tauri-apps/api'||['papaparse','zod'].includes(pkg.name)?'runtime or bundled worker':'build/test tooling',notices:retained});
 }
}
const nsis=process.env.TOURNAMENTAI_NSIS_DIR??path.join(process.env.LOCALAPPDATA,'tauri/NSIS');fs.mkdirSync(path.join(root,'licenses/NSIS'),{recursive:true});fs.copyFileSync(path.join(nsis,'COPYING'),path.join(root,'licenses/NSIS/COPYING'));
write('licenses/components.json',{schema:'tournamentai-third-party-components-v1',scope:'Windows-target dependency graph including build/test dependencies; shipped third-party notices are a conservative superset. Source code in licenses/covered-source retains MPL-2.0.',components:entries});
write('THIRD-PARTY-NOTICES.md','# Third party notices\n\nTournamentAI original materials are MIT licensed, Copyright (c) 2026 Shawn Conners. Third-party components retain their own terms; the project MIT grant does not replace them.\n\nThe exact component/version/license inventory and notice-file hashes are in licenses/components.json. Licenses for the native dependency graph, frontend and preparation build dependencies are preserved under licenses/rust and licenses/npm. This inventory includes build/test dependencies as well as runtime components.\n\nMPL covered source is included under licenses/covered-source; recipients may use, modify and redistribute that source under MPL 2.0. No project MIT grant is applied to those files. Selectors uses MPL 2.0; see the MPL text supplied with the other covered sources and its retained source notices.\n\nThe shipped preparation/NODE-LICENSE contains the full Node 26.13.1 terms and third-party notices. PapaParse and Zod licenses are also preserved as readable files.\n\nNSIS 3.13 terms, including terms for optional compression modules, are in licenses/NSIS/COPYING. This installer uses the permissive zlib module. The optional CPL LZMA module is not used. TournamentAI does not modify NSIS or its compression module.\n\nMicrosoft WebView2 and the app-local Microsoft C++ runtime are separately licensed Microsoft components, not MIT project code. See licenses/Microsoft/README.md and retained Microsoft terms. Microsoft signatures establish file identity, not publisher licensing entitlement.\n');
console.log(JSON.stringify({components:entries.length,cargo:packages.size,mpl:entries.filter(e=>e.coveredSource).length}));
