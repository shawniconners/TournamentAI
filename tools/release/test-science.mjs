import {run,cargoEnv} from './common.mjs';
run(process.execPath,['tests/parity/scripts/local-input-oracle.mjs']);
run(process.execPath,['tools/preparation-worker/test.mjs']);
const env={...cargoEnv(),RUST_TEST_THREADS:'1'};
for(const name of ['execution-control','file-acquisition','felt-v1','random-v1','weights-v1','initialization-v1','gen0-v2','tennis-v8','tennis-v9','reproduction-v2','micro-league-v2','exhibition-v1'])run('cargo',['test','--offline','--locked','--release','--manifest-path',`crates/${name}/Cargo.toml`],{env});
run('cargo',['build','--offline','--locked','--release','--manifest-path','crates/exhibition-v1/Cargo.toml','--example','parity'],{env});
run(process.execPath,['tests/parity/scripts/check-exhibition-parity.mjs'],{env});
run(process.execPath,['tests/parity/scripts/run.mjs','test']);
