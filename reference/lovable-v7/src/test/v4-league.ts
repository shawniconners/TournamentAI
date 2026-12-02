// Engine v4 test helpers: a fixed multi-scale-v1 profile for a given Universe shape.
import { profileFromSources, type InitializationProfile } from '../lib/engine/initialization';
import type { BirthSpec } from '../lib/engine/player';
export const v4Profile = (shape: { constants: number; variables: number }, p95 = 37): InitializationProfile => profileFromSources([{ hopperId: 'test-hopper', valueP95Absolute: p95 }], shape);
/** League-row fields for an Engine v4 League (legacy columns carry the ±ceiling envelope). */
export function v4Row(shape: { constants: number; variables: number }, p95 = 37) {
  const p = v4Profile(shape, p95), c = p.workingCeiling;
  return { engine_version: 'tai-engine-v7', initialization_version: 'multi-scale-v1', initialization_profile: p, initial_constant_min: -c, initial_constant_max: c, initial_variable_min: -c, initial_variable_max: c };
}
export const v4Birth = (shape: { constants: number; variables: number }, diversityPasses: number, p95 = 37): BirthSpec => {
  const p = v4Profile(shape, p95), c = p.workingCeiling;
  return { constantMin: -c, constantMax: c, variableMin: -c, variableMax: c, diversityPasses, initialization: p };
};
export const V4_ROW_1 = v4Row({ constants: 1, variables: 1 });
