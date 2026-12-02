// Engine v4 golden generator (docs/runner-contract-v4.md): multi-scale-v1 initialization, gen0-v2
// Generation 0 and tai-reproduction-v2 destination-band REPLACE. Runtime (persistent Variables,
// tai-tennis-v5, game deadlock) is unchanged from v3 and pinned by a small League Champion.
import { profileFromSources, allocate, VARIABLE_WEIGHTS, CONSTANT_WEIGHTS, INITIALIZATION_VERSION, ALLOCATION_VERSION } from '../lib/engine/initialization';
import { createInitialPlayer, type BirthSpec } from '../lib/engine/player';
import { populationFingerprint, POPULATION_VERSION } from '../lib/engine/population';
import { reproducePlayer, REPRODUCTION_VERSION } from '../lib/engine/reproduction';
const ENGINE_VERSION = 'tai-engine-v4';
import { RANDOM_VERSION } from '../lib/engine/random';
const TAI_TOURNAMENT_VERSION = 'tai-tennis-v5';
import { v2Championship } from './v2-history';

export const G4_SEED = '0123456789abcdef0123456789abcdef';
export const G4_SHAPE = { codeLines: 12, constants: 13, variables: 9 };
export const G4_SOURCES = [{ hopperId: 'hopper-b', valueP95Absolute: 5_700_000 }, { hopperId: 'hopper-a', valueP95Absolute: 2_310.5 }];
export const birthFor = (sources = G4_SOURCES, shape = G4_SHAPE, diversityPasses = 2): BirthSpec => {
  const p = profileFromSources(sources, shape), c = p.workingCeiling;
  return { constantMin: -c, constantMax: c, variableMin: -c, variableMax: c, diversityPasses, initialization: p };
};

export async function generateGolden() {
  const birth = birthFor(), players = [0, 1, 2, 3].map((i) => createInitialPlayer(G4_SHAPE, birth, G4_SEED, i));
  const spec = { shape: G4_SHAPE, birth, seed: G4_SEED, playerCount: 4 };
  const scaled = birthFor([{ hopperId: 'hopper-b', valueP95Absolute: 57_000_000 }, G4_SOURCES[1]!]);
  const children = [0, 1, 2].map((k) => reproducePlayer(players[0]!, players[1]!, G4_SHAPE, birth, `golden-v4/child/${k}`, REPRODUCTION_VERSION));
  const league = await v2Championship(2, undefined, 'tai-engine-v4');
  return {
    versions: { engine: ENGINE_VERSION, population: POPULATION_VERSION, reproduction: REPRODUCTION_VERSION, initialization: INITIALIZATION_VERSION, allocation: ALLOCATION_VERSION, random: RANDOM_VERSION, tournament: TAI_TOURNAMENT_VERSION },
    defaultProfile: profileFromSources([{ hopperId: 'h', valueP95Absolute: 5_700_000 }], { constants: 100, variables: 100 }),
    allocations: { variables: Object.fromEntries([1, 2, 3, 5, 6, 7, 8, 10, 13, 100, 1000].map((n) => [n, allocate(n, VARIABLE_WEIGHTS)])), constants: Object.fromEntries([1, 2, 3, 7, 9, 10, 11, 17, 100].map((n) => [n, allocate(n, CONSTANT_WEIGHTS)])) },
    profile: birth.initialization,
    players: players.map((p) => ({ constants: p.racket.constants, variables: p.racket.variables, firstInstruction: p.racket.instructions[0], dnaHead: p.dna.slice(0, 6) })),
    fingerprint: await populationFingerprint(spec),
    scaledFingerprint: await populationFingerprint({ ...spec, birth: scaled }),
    children: children.map((c) => ({ constants: c.racket.constants, variables: c.racket.variables })),
    smallLeague: { populationFingerprint: league.chain.populationFingerprint, championFingerprint: league.frozen.fingerprint },
  };
}
export const goldenJson = async () => JSON.stringify(await generateGolden(), null, 1) + '\n';
