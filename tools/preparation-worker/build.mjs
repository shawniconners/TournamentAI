import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { createRequire } from 'node:module';
import { fileURLToPath, pathToFileURL } from 'node:url';
const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../..');
const require = createRequire(path.join(root, 'tests/parity/package.json'));
const pin = JSON.parse(fs.readFileSync(path.join(here, 'runtime.json')));
for (const [name, version] of Object.entries({...pin.dependencies, ...pin.buildDependencies})) {
  const actual = JSON.parse(fs.readFileSync(path.join(root, 'tests/parity/node_modules', name, 'package.json'))).version;
  if (actual !== version) throw Error(`Pinned build dependency mismatch: ${name}`);
}
const out = path.resolve(process.argv[2] || path.join(root, 'target/preparation'));
fs.mkdirSync(out, { recursive: true });
const node = path.join(root, 'target/prerequisites/node.exe');
const hash = bytes => crypto.createHash('sha256').update(bytes).digest('hex');
if (hash(fs.readFileSync(node)) !== pin.nodeSha256) throw Error('Pinned Node executable mismatch');
const { rolldown } = await import(pathToFileURL(require.resolve('rolldown')).href);
const bundle = await rolldown({ input: path.join(here, 'src/worker.ts'), platform: 'node',
  resolve: { alias: { papaparse: require.resolve('papaparse'), zod: require.resolve('zod') } } });
await bundle.write({ file: path.join(out, 'worker.cjs'), format: 'cjs', sourcemap: false });
await bundle.close();
fs.copyFileSync(node, path.join(out, 'node.exe'));
const sources = [];
function preserve(dir) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.isSymbolicLink()) throw Error('Source reparse point');
    const name = path.join(dir, entry.name);
    if (entry.isDirectory()) preserve(name);
    else if (/\.(ts|json|mjs)$/.test(entry.name)) sources.push(name);
  }
}
preserve(path.join(here, 'src'));
sources.push(path.join(here, 'build.mjs'), path.join(here, 'runtime.json'), path.join(here, 'package.json'));
const retained = sources.map(name => ({ path: 'source/' + path.relative(root, name).replaceAll('\\','/'),
  bytes: fs.readFileSync(name).toString('base64') }));
for (const name of Object.keys(pin.dependencies)) {
  const dir = path.join(root, 'tests/parity/node_modules', name);
  function dependency(dirPath) {
    for (const entry of fs.readdirSync(dirPath, { withFileTypes: true })) {
      if (entry.isSymbolicLink()) throw Error('Dependency reparse point');
      const file = path.join(dirPath, entry.name);
      if (entry.isDirectory()) { if (entry.name !== '.github' && entry.name !== 'tests') dependency(file); }
      else if (/\.(js|cjs|mjs|json|ts|cts)$/.test(entry.name) || /^(LICENSE|README)/.test(entry.name))
        retained.push({ path: `dependencies/${name}/` + path.relative(dir,file).replaceAll('\\','/'), bytes: fs.readFileSync(file).toString('base64') });
    }
  }
  dependency(dir);
}
retained.push({path:'source/tests/parity/package-lock.json',bytes:fs.readFileSync(path.join(root,'tests/parity/package-lock.json')).toString('base64')});
for(const name of Object.keys(pin.buildDependencies)) {
 const dir=path.join(root,'tests/parity/node_modules',name);
 for(const filename of fs.readdirSync(dir).filter(n=>/^LICENSE|^NOTICE|^ThirdPartyNotice/i.test(n))) {
  if(fs.statSync(path.join(dir,filename)).isFile()) retained.push({path:`licenses/${name}/${filename}`,bytes:fs.readFileSync(path.join(dir,filename)).toString('base64')});
 }
}
const license = path.join(root, 'target/prerequisites/NODE-LICENSE');
if (!fs.existsSync(license)) throw Error('Node redistribution licence missing');
retained.push({path:'licenses/NODE-LICENSE',bytes:fs.readFileSync(license).toString('base64')});
const pack = Buffer.from(JSON.stringify(retained));
fs.writeFileSync(path.join(out, 'sources.json'), pack);
fs.copyFileSync(license, path.join(out, 'NODE-LICENSE'));
const manifest = { ...pin, workerSha256:hash(fs.readFileSync(path.join(out,'worker.cjs'))), sourcesSha256:hash(pack),
  files:['node.exe','worker.cjs','sources.json','NODE-LICENSE'].map(name=>({path:name,sha256:hash(fs.readFileSync(path.join(out,name))),bytes:fs.statSync(path.join(out,name)).size})),
  preservation:'Exact binaries, preparation source, dependency code and build lock. Independent toolchain rebuild and other operating systems are not claimed.' };
fs.writeFileSync(path.join(out,'manifest.json'), JSON.stringify(manifest,null,2)+'\n');
console.log(JSON.stringify({package:out,nodeVersion:pin.nodeVersion,workerSha256:manifest.workerSha256,sourcesSha256:manifest.sourcesSha256}));
