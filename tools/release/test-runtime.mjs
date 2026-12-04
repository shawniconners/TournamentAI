import path from 'node:path';import {root,run,cargoEnv} from './common.mjs';
run(process.execPath,['tests/parity/scripts/local-input-oracle.mjs']);
const bin=path.resolve(process.env.TOURNAMENTAI_BIN??path.join(root,'target/release-payload'));
const env={...cargoEnv(),RUST_TEST_THREADS:'1',TOURNAMENTAI_HOST_EXE:path.join(bin,'tournamentai-science-host.exe'),TOURNAMENTAI_BIN:bin,TOURNAMENTAI_EXPECT_CATALOG_SCHEMA:'10'};
run('cargo',['test','--offline','--locked','--release','--manifest-path','crates/science-host/Cargo.toml'],{env});
// Explicit public HTTPS verification; writes only a fresh isolated workspace.
run(process.execPath,['tools/phase8b/workflow.mjs'],{env});
run(process.execPath,['tools/release/control-panel.test.mjs']);
