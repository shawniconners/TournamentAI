import { derivedCounts, leagueSetupSchema, newUniverseSchema, UNIVERSE_SPEC_VERSION, type RacketLanguage } from "../universe/spec";
import { newLeagueSeed } from "../engine/random";
import { ENGINE_VERSION } from "../engine/version";
import { LabError, assertId, mustGet, type LabCtx } from "./workflow";
import { FINGERPRINT_RE } from "../engine/population";
import { engineProfile } from "../engine/version";
import { INITIALIZATION_VERSION, InitializationError, buildInitializationProfile, type InitializationProfile } from "../engine/initialization";
import type { PracticeProfileV1 } from "../ballhopper/practice-profile";
import type { PopulationStatus, LeagueLifecycle, LeagueSummary, LeagueView, UniverseSummary, UniverseView } from "./types";

/** Universe + League management over the same injected LabStore. No tournament execution here. */
type Rec = Record<string, unknown>;
const s = (v: unknown) => v as string, n = (v: unknown) => v as number;
const fail = (m: string): never => { throw new LabError(m); };
const parse = <T,>(schema: { safeParse(x: unknown): { success: true; data: T } | { success: false; error: { issues: { message: string }[] } } }, x: unknown): T => {
  const r = schema.safeParse(x); return r.success ? r.data : fail(r.error.issues[0]?.message ?? "Invalid input.");
};
const byNewest = (a: Rec, b: Rec) => (s(a["created_at"]) < s(b["created_at"]) ? 1 : -1);

function toUniverse(u: Rec, leagueCount: number): UniverseSummary {
  const spec = { racketLanguage: s(u["racket_language"]) as RacketLanguage, codeLines: n(u["code_lines"]), constants: n(u["constants"]), variables: n(u["variables"]) };
  return { id: s(u["id"]), name: s(u["name"]), specVersion: n(u["spec_version"]), ...spec, ...derivedCounts(spec), leagueCount, createdAt: s(u["created_at"]) };
}

export async function listUniverses(ctx: LabCtx): Promise<UniverseSummary[]> {
  const [us, ls] = await Promise.all([ctx.store.list("lab_universes", {}), ctx.store.list("lab_leagues", {})]);
  return us.sort(byNewest).map((u) => toUniverse(u, ls.filter((l) => l["universe_id"] === u["id"]).length));
}
export async function getUniverseView(ctx: LabCtx, id: string): Promise<UniverseView> {
  const u = await mustGet(ctx, "lab_universes", id);
  const ls = (await ctx.store.list("lab_leagues", { universe_id: id })).sort(byNewest);
  return { ...toUniverse(u, ls.length), leagues: ls.map((l) => ({ id: s(l["id"]), name: s(l["name"]) })) };
}
export async function createUniverse(ctx: LabCtx, input: unknown): Promise<{ id: string }> {
  const v = parse(newUniverseSchema, input), id = ctx.uid(), now = ctx.now();
  await ctx.store.insert("lab_universes", { id, owner_id: ctx.ownerId, name: v.name, spec_version: UNIVERSE_SPEC_VERSION, racket_language: v.racketLanguage, code_lines: v.codeLines, constants: v.constants, variables: v.variables, created_at: now, updated_at: now });
  return { id };
}
/** The display name is the only mutable Universe field. */
export async function renameUniverse(ctx: LabCtx, id: string, name: string): Promise<UniverseView> {
  await mustGet(ctx, "lab_universes", id);
  const clean = parse(newUniverseSchema.shape.name, name);
  await ctx.store.update("lab_universes", id, { name: clean, updated_at: ctx.now() });
  return getUniverseView(ctx, id);
}
export async function deleteUniverse(ctx: LabCtx, id: string): Promise<void> {
  await mustGet(ctx, "lab_universes", id);
  const ls = await ctx.store.list("lab_leagues", { universe_id: id });
  if (ls.length) fail(`This Universe has ${ls.length} League${ls.length === 1 ? "" : "s"} (${ls.map((l) => `“${s(l["name"])}”`).join(", ")}). A Universe can only be deleted when it has no Leagues.`);
  await ctx.store.remove("lab_universes", { id });
}

async function hopperRefs(ctx: LabCtx, ids: string[]) {
  return Promise.all(ids.map(async (hid) => {
    const h = (await ctx.store.get("lab_ballhoppers", assertId(hid))) ?? fail("A chosen BallHopper no longer exists.");
    return { id: hid, name: s(h["name"]), totalBalls: (h["validation"] as { totalBalls: number }).totalBalls, practiceProfile: (h["practice_profile"] as PracticeProfileV1 | null) ?? null };
  }));
}
/**
 * Authoritative server derivation: the multi-scale-v1 profile is recomputed from the STORED Hopper
 * Practice profiles + Universe shape; nothing profile-like is accepted from the client.
 */
async function validSetup(ctx: LabCtx, input: unknown) {
  const v = parse(leagueSetupSchema, input);
  const u = await mustGet(ctx, "lab_universes", v.universeId);
  const hoppers = await hopperRefs(ctx, v.ballHopperIds);
  let initialization: InitializationProfile;
  try { initialization = buildInitializationProfile(hoppers, { constants: n(u["constants"]), variables: n(u["variables"]) }); }
  catch (e) { return fail(e instanceof InitializationError ? e.message : "Could not derive the initialization profile."); }
  return { ...v, initialization };
}
const initFields = (l: Rec) => ({
  initialization: (l["initialization_profile"] as InitializationProfile | null) ?? null,
  initialConstantMin: n(l["initial_constant_min"]), initialConstantMax: n(l["initial_constant_max"]),
  initialVariableMin: n(l["initial_variable_min"]), initialVariableMax: n(l["initial_variable_max"]), initialDiversityPasses: n(l["initial_diversity_passes"]),
});
/** Engine v4 row: legacy range columns carry only the ±workingCeiling envelope; runtime uses initialization_profile. */
const initRow = (v: { initialization: InitializationProfile; initialDiversityPasses: number }) => ({
  initial_constant_min: -v.initialization.workingCeiling, initial_constant_max: v.initialization.workingCeiling,
  initial_variable_min: -v.initialization.workingCeiling, initial_variable_max: v.initialization.workingCeiling, initial_diversity_passes: v.initialDiversityPasses,
  initialization_version: INITIALIZATION_VERSION, initialization_profile: v.initialization,
});
/** Derived runtime state; tournament code (not the UI) sets locked_at at start and competition_completed_at after Exhibition. */
export function leagueLifecycle(l: Rec): LeagueLifecycle {
  if (l["competition_completed_at"] != null) return "completed";
  return l["locked_at"] != null ? "in-progress" : "not-started";
}
export async function listLeagues(ctx: LabCtx): Promise<LeagueSummary[]> {
  const [ls, us, links] = await Promise.all([ctx.store.list("lab_leagues", {}), ctx.store.list("lab_universes", {}), ctx.store.list("lab_league_ballhoppers", {})]);
  const uname = new Map(us.map((u) => [s(u["id"]), s(u["name"])]));
  return ls.sort(byNewest).map((l) => ({
    id: s(l["id"]), name: s(l["name"]), universeId: s(l["universe_id"]), universeName: uname.get(s(l["universe_id"])) ?? "",
    players: n(l["players"]), practiceTournaments: n(l["practice_tournaments"]), ballHopperCount: links.filter((k) => k["league_id"] === l["id"]).length,
    locked: l["locked_at"] != null, lifecycle: leagueLifecycle(l), createdAt: s(l["created_at"]), ...initFields(l),
  }));
}
export async function getLeagueView(ctx: LabCtx, id: string): Promise<LeagueView> {
  const l = await mustGet(ctx, "lab_leagues", id);
  const [u, links] = await Promise.all([ctx.store.get("lab_universes", s(l["universe_id"])), ctx.store.list("lab_league_ballhoppers", { league_id: id })]);
  const hoppers = await hopperRefs(ctx, links.sort((a, b) => (s(a["created_at"]) < s(b["created_at"]) ? -1 : 1)).map((k) => s(k["ballhopper_id"])));
  return {
    id, name: s(l["name"]), universeId: s(l["universe_id"]), universeName: u ? s(u["name"]) : "", players: n(l["players"]), practiceTournaments: n(l["practice_tournaments"]),
    ballHopperCount: hoppers.length, locked: l["locked_at"] != null, lifecycle: leagueLifecycle(l), createdAt: s(l["created_at"]), updatedAt: s(l["updated_at"]), ballHoppers: hoppers, ...initFields(l),
    randomSeed: s(l["random_seed"]), engineVersion: s(l["engine_version"]),
    population: { status: populationStatus(l), createdAt: (l["population_created_at"] as string | null) ?? null, version: (l["population_version"] as string | null) ?? null, fingerprint: (l["population_fingerprint"] as string | null) ?? null },
    shape: { codeLines: u ? n(u["code_lines"]) : 0, constants: u ? n(u["constants"]) : 0, variables: u ? n(u["variables"]) : 0 },
  };
}
/** New Leagues require their original Players at creation; legacy rows (population_required false) need an explicit owner action. */
export function populationStatus(l: Rec): PopulationStatus {
  if (l["population_created_at"] != null) return "ready";
  return l["population_required"] === true ? "creating" : "legacy-missing";
}
/**
 * One-time record that the browser Worker generated + validated every original Player.
 * The DB trigger forbids changing it once set and forbids setting it after competition starts.
 */
export async function markPopulationReady(ctx: LabCtx, id: string, version: string, fingerprint: string): Promise<LeagueView> {
  const l = await mustGet(ctx, "lab_leagues", id);
  let expected: string | null = null;
  try { expected = engineProfile(l["engine_version"]).population; } catch { /* unsupported Engine */ }
  if (version !== expected || !FINGERPRINT_RE.test(fingerprint)) fail("Invalid population record.");
  if (l["population_created_at"] != null) {
    if (l["population_version"] !== version || l["population_fingerprint"] !== fingerprint) fail("Original Players are already recorded with a different fingerprint.");
    return getLeagueView(ctx, id);
  }
  if (leagueLifecycle(l) !== "not-started") fail("Original Players can only be recorded before competition starts.");
  await ctx.store.update("lab_leagues", id, { population_created_at: ctx.now(), population_version: version, population_fingerprint: fingerprint });
  return getLeagueView(ctx, id);
}
export async function createLeague(ctx: LabCtx, input: unknown): Promise<{ id: string }> {
  const v = await validSetup(ctx, input), id = ctx.uid(), now = ctx.now();
  const league = { id, owner_id: ctx.ownerId, universe_id: v.universeId, name: v.name, players: v.players, practice_tournaments: v.practiceTournaments, ...initRow(v), random_seed: (ctx.leagueSeed ?? newLeagueSeed)(), engine_version: ENGINE_VERSION, population_required: true, created_at: now, updated_at: now };
  const links = v.ballHopperIds.map((hid) => ({ id: ctx.uid(), owner_id: ctx.ownerId, league_id: id, ballhopper_id: hid, created_at: ctx.now() }));
  await ctx.store.createLeagueDefinition(league, links);
  return { id };
}
/** Only the display name may change, even after competition begins. */
export async function renameLeague(ctx: LabCtx, id: string, name: string): Promise<LeagueView> {
  await mustGet(ctx, "lab_leagues", id);
  const clean = parse(newUniverseSchema.shape.name, name);
  await ctx.store.update("lab_leagues", id, { name: clean, updated_at: ctx.now() });
  return getLeagueView(ctx, id);
}
export async function deleteLeague(ctx: LabCtx, id: string): Promise<void> {
  const l = await mustGet(ctx, "lab_leagues", id);
  if (leagueLifecycle(l) === "in-progress") fail("This League cannot be deleted while competition is in progress (from the first Practice Tournament through the end of Exhibition).");
  // Storage before rows: remove the private Practice-input cache file (if any).
  await ctx.store.removeBlobs([`${ctx.ownerId}/leagues/${id}/practice-input.json`]);
  // Parent deletion cascades links atomically; never delete sealed links directly.
  await ctx.store.remove("lab_leagues", { id });
}
