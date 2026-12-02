import path from 'node:path';import {root,run,cargoEnv} from './common.mjs';
run(process.execPath,['tests/parity/scripts/local-input-oracle.mjs']);const env={...cargoEnv(),RUST_TEST_THREADS:'1',TOURNAMENTAI_HOST_EXE:path.join(root,'target/release-payload/tournamentai-science-host.exe'),TOURNAMENTAI_CLI_EXE:path.join(root,'target/release-payload/tournamentai-science-cli.exe'),TOURNAMENTAI_MCP_EXE:path.join(root,'target/release-payload/tournamentai-mcp.exe'),TOURNAMENTAI_EXPECT_OBSERVE_TOOLS:'11',TOURNAMENTAI_EXPECT_OPERATE_TOOLS:'20',TOURNAMENTAI_EXPECT_CATALOG_SCHEMA:'6'};
run('cargo',['test','--offline','--locked','--release','--manifest-path','crates/science-host/Cargo.toml'],{env});
for(const name of ['runtime','parity','clients'])run(process.execPath,[`tools/production-mcp/tests/${name}.mjs`],{env});
run(process.execPath,['tools/release/monitor-model.test.mjs']);
