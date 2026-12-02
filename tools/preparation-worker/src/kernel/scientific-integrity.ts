import type { DataPlan, PlanOperation } from "./investigation";

type Threshold = Extract<PlanOperation, { type: "filter" }> & { op: "gt" | "gte" | "lt" | "lte"; value: number };
const isThreshold = (o: PlanOperation): o is Threshold => o.type === "filter" && ["gt", "gte", "lt", "lte"].includes(o.op) && typeof o.value === "number";
const symbols = { gt: ">", gte: ">=", lt: "<", lte: "<=" } as const;
const inverse = { gt: "<=", gte: "<", lt: ">=", lte: ">" } as const;

/** Exact scope clauses only, not inferred intent or AI-authored rationale.
 * Researcher writes e.g. `keep total > 0 because source docs define non-positive sales as invalid`.
 * A whole clause must match; vague cleaning requests never authorize exclusions.
 */
function explicitlyRequested(o: Threshold, instruction: string): boolean {
  return instruction.split(/\n/).some((line) => {
    const clause = line.trim().split(/\s+because\s+/i)[0]?.trim();
    return clause === `keep ${o.column} ${symbols[o.op]} ${o.value}` || clause === `exclude ${o.column} ${inverse[o.op]} ${o.value}`;
  });
}

/** Narrow deterministic guard: no inference about date-boundary causality. */
export function checkScientificRevision(prior: DataPlan, candidate: DataPlan, targetColumn: string, instruction: string): { error?: string; warnings: string[] } {
  const targets = new Set([targetColumn, prior.expectedOutput.valueColumn, candidate.expectedOutput.valueColumn]);
  const priorThresholds = prior.operations.filter(isThreshold).map((o) => JSON.stringify([o.column, o.op, o.value]));
  const added = candidate.operations.filter(isThreshold).filter((o) => targets.has(o.column) && !priorThresholds.includes(JSON.stringify([o.column, o.op, o.value])));
  for (const o of added) {
    if (!explicitlyRequested(o, instruction)) return {
      error: `The revision was not saved: a new target-value filter (${o.column} ${symbols[o.op]} ${o.value}) requires explicit researcher scope. To request exactly this exclusion, write "keep ${o.column} ${symbols[o.op]} ${o.value}" with your justification. Target anomalies alone are not grounds for exclusion.`,
      warnings: [],
    };
  }
  return { warnings: added.map((o) => `Researcher-defined exclusion changed the experiment: keep ${o.column} ${symbols[o.op]} ${o.value}. Instruction: ${instruction.trim()}`) };
}

/** Baseline policy for structured scientific regression fixtures, not an AI verdict override.
 * Semantic validity remains the reviewer's responsibility; target shape is never evidence.
 */
export function scientificReadiness(facts: { mechanicallyValid: boolean; targetAnomaly: boolean; materialSemanticUncertainty: boolean; independentCorrection: "calendar-gap" | "source-quality" | null }): { verdict: "ready" | "revise" | "needs_user_input"; warnings: string[] } {
  const warnings = facts.targetAnomaly ? ["Unusual finite target observations are retained; their cause is uncertain, not proven invalid."] : [];
  if (facts.independentCorrection) return { verdict: "revise", warnings };
  if (!facts.mechanicallyValid || facts.materialSemanticUncertainty) return { verdict: "needs_user_input", warnings };
  return { verdict: "ready", warnings };
}