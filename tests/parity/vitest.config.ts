import { defineConfig } from 'vitest/config';
import { createRequire } from 'node:module';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const reference = path.resolve(here, '../../reference/lovable-v7');
const require = createRequire(path.join(here, 'package.json'));
const originals = [
  'runner-v7-golden', 'micro-league', 'micro-diagnostics', 'engine',
  'engine-v2-state', 'engine-v3-game-deadlock', 'engine-v4-initialization',
  'engine-v5-point-selection', 'engine-v6-tiebreak-coin', 'engine-v7-scoring',
  'reproduction-v1', 'population', 'tournament', 'tournament-deadlock',
];
const normalize = (value: string) => value.replaceAll('\\', '/');
export default defineConfig({
  root: reference,
  cacheDir: path.join(here, '.cache'),
  resolve: { alias: {
    '@': path.join(reference, 'src'),
    zod: require.resolve('zod'),
    papaparse: require.resolve('papaparse'),
    vitest: path.join(here, 'node_modules/vitest/dist/index.js'),
  } },
  test: {
    environment: 'node',
    pool: 'forks',
    maxWorkers: 1,
    isolate: true,
    setupFiles: [path.join(here, 'setup.ts')],
    include: process.env.TAI_GENERATE_SYNTHETIC === '1'
      ? [normalize(path.join(here, 'tests/generate.test.ts'))]
      : [...originals.map(name => normalize(path.join(reference, `src/test/${name}.test.ts`))), normalize(path.join(here, 'tests/parity.test.ts'))],
    testTimeout: 120000,
    hookTimeout: 120000,
    reporters: ['default', 'json'],
    outputFile: { json: path.join(here, 'reports', process.env.TAI_GENERATE_SYNTHETIC === '1' ? 'generation.json' : 'tests.json') },
  },
});
