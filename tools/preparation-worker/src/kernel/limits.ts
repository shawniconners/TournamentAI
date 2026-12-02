/** Operational policies, never scientific inputs. Each worker executes one task. */
export interface Limits { maxRows: number; maxColumns: number; maxCells: number; maxGeneratedRows: number; maxPeriods: number; maxSeries: number; maxBalls: number; maxMaterializedCells: number }
let policy: Limits | null = null;
let materialized = 0, generated = 0;
export class ResourceError extends Error { constructor(public code: string) { super(code); } }
export function configureLimits(value: Limits | null) { policy=value; materialized=0; generated=0; }
export function resetPass() { materialized=0; generated=0; }
export function shape(rows: number, cols: number, count = true) {
  if (!policy) return;
  if (rows>policy.maxRows || cols>policy.maxColumns || rows*cols>policy.maxCells) throw new ResourceError('preparation_shape_limit');
  if (count) materialized+=rows*cols;
  if (materialized>policy.maxMaterializedCells) throw new ResourceError('preparation_expansion_limit');
}
export function periods(count: number) { if (policy && count>policy.maxPeriods) throw new ResourceError('preparation_period_limit'); }
export function inserted(count: number) { generated+=count; if(policy && generated>policy.maxGeneratedRows) throw new ResourceError('preparation_generated_row_limit'); }
