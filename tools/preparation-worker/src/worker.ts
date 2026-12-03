/** Trusted one-task worker. No eval, user modules, network or archive writes. */
import fs from 'node:fs';
import crypto from 'node:crypto';
import { z } from 'zod';
import { parseText } from './kernel/parse';
import { buildProfile } from './kernel/profile';
import { executePlan, bucketStart, nextPeriod, hashDataset, checkPlanColumns } from './kernel/dataplan';
import { dataPlanSchema, type DataPlan } from './kernel/investigation';
import { profilePracticeRegions } from './kernel/practice-profile';
import { hashBalls } from './kernel/engine';
import { configureLimits, ResourceError, shape, resetPass, type Limits } from './kernel/limits';
import { toNumber } from './kernel/values';
import { cellText } from './kernel/values';
import type { ParsedDataset, Row, StagedBall, Stage } from './kernel/types';

const STAGES = ['practice','championship','exhibition'] as const;
const digest = (b: string | Buffer) => crypto.createHash('sha256').update(b).digest('hex');
const column = z.string().min(1).max(120);
const iso = z.string().regex(/^\d{4}-\d\d-\d\d(?:T\d\d:\d\d:\d\d(?:\.\d{1,3})?(?:Z|[+-]\d\d:\d\d))?$/);
export const partitionSchema = z.object({
  contract:z.literal('predictive-preparation-v2'), researchUse:z.enum(['predictive','exploratory']),
  timeColumn:column, targetColumn:column, groupColumns:z.array(column).max(10),
  practiceEnd:iso, championshipEnd:iso,
  availability:z.enum(['at-observation','period-close']),
  bucketFrequency:z.enum(['day','week','month']).nullable(),
  cadence:z.enum(['day','week','month','irregular']),
  observationUnit:z.string().min(1).max(1000), sourceVintage:z.string().min(1).max(1000),
}).strict();
type Partition = z.infer<typeof partitionSchema>;
const bounds = z.object({maxRows:z.number().int().positive(),maxColumns:z.number().int().positive(),maxCells:z.number().int().positive(),maxGeneratedRows:z.number().int().nonnegative(),maxPeriods:z.number().int().positive(),maxSeries:z.number().int().positive(),maxBalls:z.number().int().positive(),maxMaterializedCells:z.number().int().positive(),maxInputBytes:z.number().int().positive(),maxCellBytes:z.number().int().positive(),maxArtifactBytes:z.number().int().positive()}).strict();
const inputSchema = z.object({ protocol:z.literal(1), task:z.enum(['structure','partition','profile','practice','finalize']),
  publicFileFormat:z.enum(["csv","tsv","json-records"]).nullish(),
  input: z.string().min(1), filename:z.string().max(300), sha256:z.string().regex(/^[0-9a-f]{64}$/),
  limits:bounds, partition:partitionSchema.optional(), plan:z.unknown().optional(),
  timeColumn:column.optional(), stride:z.number().int().min(1).max(100).optional(),
  hopperId:z.string().uuid().optional(), createdAt:z.string().max(40).optional(),
  observationIdentities:z.boolean().optional(),
}).strict();
type Input = z.infer<typeof inputSchema>;
class ScientificError extends Error { constructor(public code:string){super(code);} }
function fail(code:string):never { throw new ScientificError(code); }

/** Strict ISO calendar; no machine-local timezone or permissive MM/DD parsing. */
export function time(v:unknown):number {
  if(typeof v!=='string'||!iso.safeParse(v).success) return fail('strict_iso_time_required');
  const d=v.slice(0,10), parts=d.split('-').map(Number);
  const test=new Date(0);test.setUTCFullYear(parts[0]!,parts[1]!-1,parts[2]!);test.setUTCHours(0,0,0,0);
  if(test.toISOString().slice(0,10)!==d) return fail('invalid_calendar_date');
  if(v.length>10 && (+v.slice(11,13)>23||+v.slice(14,16)>59||+v.slice(17,19)>59)) return fail('invalid_calendar_time');
  const n=Date.parse(v.length===10?v+'T00:00:00.000Z':v);
  if(!Number.isFinite(n)) return fail('invalid_calendar_time');
  return n;
}
function availability(row:Row,p:Partition) {
  const t=time(row[p.timeColumn]);
  return p.availability==='period-close' ? nextPeriod(bucketStart(t,p.bucketFrequency!),p.bucketFrequency!) : t;
}
function ranges(indices:number[]):number[][] {
  const out:number[][]=[];
  for(const i of indices){ const last=out.at(-1); if(last&&last[1]===i-1)last[1]=i;else out.push([i,i]); }
  return out;
}
export function partition(ds:ParsedDataset,p:Partition) {
  for(const c of [p.timeColumn,p.targetColumn,...p.groupColumns]) if(!ds.columns.includes(c))fail('partition_column_missing');
  if(p.timeColumn===p.targetColumn||p.groupColumns.includes(p.targetColumn)||new Set(p.groupColumns).size!==p.groupColumns.length)fail('partition_roles_conflict');
  if((p.availability==='period-close')!==(p.bucketFrequency!==null))fail('partition_bucket_required');
  const end=time(p.practiceEnd),end2=time(p.championshipEnd);
  if(end>=end2)fail('partition_order');
  const sets: Record<Stage,Row[]>={practice:[],championship:[],exhibition:[]};
  const indices:Record<Stage,number[]>={practice:[],championship:[],exhibition:[]};
  ds.rows.forEach((r,i)=>{const t=availability(r,p),s:Stage=t<end?'practice':t<end2?'championship':'exhibition';sets[s].push(r);indices[s].push(i);});
  if(STAGES.some(s=>!sets[s].length))fail('empty_partition');
  const index={format:'raw-observation-partition-v1',observationIdentityContract:'strict-tabular-source-order-v2',sourceRows:ds.rows.length,
    roles:{timeColumn:p.timeColumn,targetColumn:p.targetColumn,groupColumns:p.groupColumns,availability:p.availability,bucketFrequency:p.bucketFrequency},
    dependencyPolicy:'partition-raw-observations-before-all-transforms',
    stages:Object.fromEntries(STAGES.map(s=>[s,{count:indices[s].length,ranges:ranges(indices[s]),sha256:digest(JSON.stringify(indices[s]))}]))};
  return {sets,index};
}
export function checkPlan(plan:DataPlan,p:Partition,columns:string[]) {
  if(checkPlanColumns(plan,columns).length)fail('plan_column_reference');
  let targets=new Set([p.targetColumn]); let order=p.timeColumn;
  const group=new Set(p.groupColumns);
  let live=new Set(columns);
  for(const op of plan.operations){
    if(op.type==='select'){if(!op.columns.includes(order))fail('declared_time_must_be_retained');live=new Set(op.columns);targets=new Set([...targets].filter(c=>live.has(c)));for(const c of [...group])if(!live.has(c))group.delete(c);}
    if(op.type==='rename'){
      if(targets.has(op.from))targets.add(op.to);
      targets.delete(op.from);live.delete(op.from);live.add(op.to);
      if(order===op.from)order=op.to;
      if(group.delete(op.from))group.add(op.to);
    }
    if(op.type==='combineKey'||op.type==='sequenceTransform'){if(live.has(op.as))fail('derived_column_must_be_new');live.add(op.as);}
    if(op.type==='combineKey'&&op.columns.some(c=>targets.has(c)))fail('target_derived_key_forbidden');
    if(op.type==='cast'&&targets.has(op.column)&&!['number','string'].includes(op.as))fail('numeric_target_cast_required');
    const exclusionColumns=op.type==='dropInvalid'?op.columns:op.type==='cast'&&op.onInvalid==='drop-row'?[op.column]:[];
    if(exclusionColumns.some(c=>targets.has(c)&&c!==p.targetColumn&&c!==plan.expectedOutput.valueColumn))fail('unused_target_derivation_exclusion_forbidden');
    if(op.type==='filter'&&targets.has(op.column))fail('target_exclusion_forbidden');
    if(op.type==='filter'&&(!['eq','neq','in','notIn'].includes(op.op)||!group.has(op.column)))fail('independent_scope_filter_required');
    if(op.type==='sort'&&op.columns.some(c=>c.direction!=='asc'||(c.column!==order&&!group.has(c.column))))fail('causal_sort_required');
    if(op.type==='sequenceTransform'){
      if(op.orderColumn!==order||op.groupBy.length!==group.size||op.groupBy.some(c=>!group.has(c)))fail('causal_sequence_order');
      if(targets.has(op.valueColumn))targets.add(op.as);
    }
    if(op.type==='groupAggregate'){
      if(!op.groupBy.includes(order)||op.groupBy.some(c=>c!==order&&!group.has(c)))fail('future_aggregate_forbidden');
      const next=new Set(op.metrics.filter(m=>targets.has(m.column)).map(m=>m.as));targets=next;live=new Set([...op.groupBy,...op.metrics.map(m=>m.as)]);for(const c of [...group])if(!op.groupBy.includes(c))group.delete(c);
    }
    if(op.type==='dateBucket'){
      if(p.availability!=='period-close'||op.frequency!==p.bucketFrequency||op.dateColumn!==order||op.groupBy.some(c=>!group.has(c)))fail('precommitted_bucket_required');
      const next=new Set(op.metrics.filter(m=>targets.has(m.column)).map(m=>m.as));targets=next;live=new Set([order,...op.groupBy,...op.metrics.map(m=>m.as)]);for(const c of [...group])if(!op.groupBy.includes(c))group.delete(c);
    }
    if(op.type==='fillMissingPeriods'){
      if(op.strategy==='linear-interpolate')fail('future_interpolation_forbidden');
      if(op.dateColumn!==order||op.groupBy.length!==group.size||op.groupBy.some(c=>!group.has(c)))fail('causal_fill_required');
    }
  }
  const e=plan.expectedOutput;
  if(e.timeColumn!==order||!targets.has(e.valueColumn)||e.groupColumns.some(c=>!group.has(c)))fail('declared_sequence_required');
  return {order,groups:e.groupColumns,value:e.valueColumn};
}
function read(input:Input):ParsedDataset {
  const stat=fs.statSync(input.input);
  if(stat.size>input.limits.maxInputBytes)throw new ResourceError('materialized_input_limit_snapshot_preserved');
  const raw=fs.readFileSync(input.input);
  if(digest(raw)!==input.sha256)fail('raw_snapshot_integrity');
  const text=new TextDecoder('utf-8',{fatal:true}).decode(raw).replace(/^\uFEFF/,'');
  if(input.filename.toLowerCase().endsWith('.json')||/^[\s\uFEFF]*[\[{]/.test(text)){
    // JSON.parse alone loses duplicate keys. Detect them before materialization.
    const stack:{kind:string,keys:Set<string>,key:boolean}[]=[];
    for(let i=0;i<text.length;i++){
      const c=text[i];
      if(c==='"'){
        const start=i;for(i++;i<text.length;i++){if(text[i]==='\\')i++;else if(text[i]==='"')break;}
        const top=stack.at(-1);
        if(top?.kind==='{'&&top.key){const key=JSON.parse(text.slice(start,i+1));if(top.keys.has(key))fail('duplicate_json_key');top.keys.add(key);top.key=false;}
      }else if(c==='{'||c==='['){if(stack.length>=128)throw new ResourceError('json_depth_limit');stack.push({kind:c,keys:new Set(),key:c==='{'});}
      else if(c==='}'||c===']')stack.pop();else if(c===','&&stack.at(-1)?.kind==='{')stack.at(-1)!.key=true;
    }
    const parsed=JSON.parse(text.replace(/^\uFEFF/,''));
    const finite=(v:unknown):void=>{if(typeof v==='number'&&!Number.isFinite(v))fail('nonfinite_json_number');if(v&&typeof v==='object')for(const x of Object.values(v))finite(x);};finite(parsed);
  }
  if (input.publicFileFormat === "json-records") {
    const records: unknown = JSON.parse(text.replace(/^\uFEFF/,''));
    if (!Array.isArray(records) || !records.length || records.some(r => !r || typeof r !== 'object' || Array.isArray(r) || Object.values(r).some(v => v !== null && typeof v === 'object'))) throw new Error('Complete flat JSON record array required.');
  }
  const ds=parseText(input.filename,text);
  for(const r of ds.rows)for(const c of ds.columns){
    const v=r[c];if(typeof v==='string'&&Buffer.byteLength(v)>input.limits.maxCellBytes)throw new ResourceError('cell_byte_limit');
    if(c.includes('\u0000')||typeof v==='string'&&v.includes('\u0000'))fail('reserved_separator');
  }
  return ds;
}
/** Synchronous framed writes are drained by Rust; no bulk arrays enter MCP. */
function frame(value:unknown) {
  const body=Buffer.from(JSON.stringify(value));if(body.length>65536)throw new ResourceError('worker_frame_limit');
  const head=Buffer.alloc(4);head.writeUInt32BE(body.length);fs.writeSync(1,head);fs.writeSync(1,body);
}
function artifact(name:string,value:unknown,input:Input) {
  const bytes=Buffer.from(JSON.stringify(value));
  if(bytes.length>input.limits.maxArtifactBytes)throw new ResourceError('preparation_artifact_limit');
  frame({type:'artifact',name,bytes:bytes.length,sha256:digest(bytes)});
  for(let i=0;i<bytes.length;i+=32768)frame({type:'chunk',name,content:bytes.subarray(i,i+32768).toString('base64')});
  frame({type:'end',name});return {sha256:digest(bytes),bytes:bytes.length};
}
function prepared(ds:ParsedDataset,plan:DataPlan,p:Partition) {
  checkPlan(plan,p,ds.columns);
  // Date columns use canonical UTC text before the legacy executor can infer dates.
  const normalized={...ds,rows:ds.rows.map(r=>({...r,[p.timeColumn]:new Date(time(r[p.timeColumn])).toISOString()}))};
  const run=executePlan(normalized,plan,{cadence:p.cadence==='irregular'?null:p.cadence});
  if(!run.reconciliation.ok)fail('reconciliation_failed');
  return run;
}
function scopedProfile(ds:ParsedDataset){
  const profile=buildProfile(ds,8),n=ds.rows.length;
  const indices=new Set<number>();for(let i=0;i<Math.min(4,n);i++)indices.add(i);
  for(let k=1;k<=4&&n;k++)indices.add(Math.floor(k*(n-1)/4));
  profile.sampleRows=[...indices].sort((a,b)=>a-b).slice(0,8).map(i=>Object.fromEntries(ds.columns.map(c=>[c,cellText(ds.rows[i]![c]??null,80)])));
  return profile;
}
function series(ds:ParsedDataset,plan:DataPlan,p:Partition,limits:Limits) {
  const e=plan.expectedOutput, groups=new Map<string,{r:Row,i:number,t:number}[]>();
  ds.rows.forEach((r,i)=>{
    const key=JSON.stringify(e.groupColumns.map(c=>r[c]??null));
    let g=groups.get(key);if(!g){if(groups.size>=limits.maxSeries)throw new ResourceError('series_limit');groups.set(key,g=[]);}
    const t=time(r[e.timeColumn!]);g.push({r,i,t});
  });
  return [...groups].sort(([a],[b])=>a<b?-1:a>b?1:0).map(([key,g])=>{
    g.sort((a,b)=>a.t-b.t||a.i-b.i);
    const valid=g.map(x=>({v:toNumber(x.r[e.valueColumn]??null),t:x.t})).filter((x):x is {v:number,t:number}=>x.v!==null);
    for(let i=1;i<valid.length;i++)if(valid[i]!.t<=valid[i-1]!.t)fail('duplicate_sequence_time');
    if(p.cadence!=='irregular')for(let i=1;i<valid.length;i++)if(nextPeriod(bucketStart(valid[i-1]!.t,p.cadence),p.cadence)!==bucketStart(valid[i]!.t,p.cadence))fail('noncontiguous_sequence');
    return {group:key,values:valid.map(x=>x.v)};
  });
}
export function run(input:Input) {
  configureLimits(input.limits);
  const ds=read(input);
  if(input.task==='structure'){
    let chronology=null;
    if(input.timeColumn){if(!ds.columns.includes(input.timeColumn))fail('time_column_missing');let lo=Infinity,hi=-Infinity;for(const r of ds.rows){const t=time(r[input.timeColumn]);lo=Math.min(lo,t);hi=Math.max(hi,t);}chronology={column:input.timeColumn,min:new Date(lo).toISOString(),max:new Date(hi).toISOString()};}
    artifact('structure',{format:'preparation-structure-v1',columns:ds.columns,rowCount:ds.rows.length,columnCount:ds.columns.length,chronology,warnings:ds.warnings},input);return;
  }
  const p=input.partition??fail('partition_required');
  const split=partition(ds,p);artifact('partition',split.index,input);
  // Separate operational integrity artifact. Original partition/DSL/Ball bytes
  // remain unchanged. Names, file offsets and plan transforms cannot reset keys.
  if(input.observationIdentities)artifact('identities',{format:'raw-observation-overlap-v1',sourceRows:ds.rows.length,
    stages:Object.fromEntries(STAGES.map(stage=>[stage,split.sets[stage].map(row=>{
      const origin=[availability(row,p),p.groupColumns.map(c=>String(row[c]??''))];
      return {origin:digest(JSON.stringify(['observation-origin-v1',...origin])),content:digest(JSON.stringify(['observation-content-v1',...origin,toNumber(row[p.targetColumn]??null)??row[p.targetColumn]??null]))};
    })]))},input);
  if(input.task==='partition')return;
  const roleColumns=[...new Set([p.timeColumn,p.targetColumn,...p.groupColumns])];
  const scoped=(rows:Row[]):ParsedDataset=>({...ds,columns:roleColumns,rows:rows.map(r=>Object.fromEntries(roleColumns.map(c=>[c,r[c]??null])))});
  const practice=scoped(split.sets.practice);
  if(input.task==='profile'){artifact('profile',{...scopedProfile(practice),sourceColumnCount:ds.columns.length,disclosedColumns:roleColumns},input);return;}
  const plan=dataPlanSchema.parse(input.plan);checkPlan(plan,p,roleColumns);
  if(input.task==='practice'){
    const result=prepared(practice,plan,p);
    artifact('profile',scopedProfile(result.dataset),input);
    artifact('reconciliation',{...result.reconciliation,audit:result.audit},input);
    artifact('dataset',result.dataset,input);return;
  }
  const stride=input.stride??1;
  let ballCount=0;
  const parts:Record<string,unknown>={}, stageBalls:Record<Stage,StagedBall[]>={practice:[],championship:[],exhibition:[]};
  let practiceRegions:{group:string,values:number[]}[]=[];
  for(const stage of STAGES){
    const result=prepared(scoped(split.sets[stage]),plan,p);
    const regions=series(result.dataset,plan,p,input.limits);
    if(stage==='practice')practiceRegions=regions;
    else if(regions.length!==practiceRegions.length||regions.some((r,i)=>r.group!==practiceRegions[i]?.group))fail('stage_series_missing');
    for(const [gi,region]of regions.entries()){
      if(region.values.length<100)fail('stage_series_too_short');
      const n=Math.floor((region.values.length-100)/stride)+1;
      if(ballCount+n>input.limits.maxBalls)throw new ResourceError('hopper_ball_limit');
      ballCount+=n;
      for(let start=0;start+100<=region.values.length;start+=stride)stageBalls[stage].push({id:`${gi}:${stage}:${start}`,group:region.group,start,stage,values:region.values.slice(start,start+100)});
    }
    parts[stage]={dataset:artifact(stage+'-dataset',result.dataset,input),reconciliation:artifact(stage+'-reconciliation',{...result.reconciliation,audit:result.audit},input),legacyOutputHash:hashDataset(result.dataset.columns,result.dataset.rows)};
  }
  const profile=profilePracticeRegions(practiceRegions);
  const stageMeta={} as Record<Stage,unknown>;let pairBytes=0;
  for(const s of STAGES){const meta=artifact(s,stageBalls[s],input);stageMeta[s]={...meta,count:stageBalls[s].length};if(s!=='exhibition')pairBytes+=meta.bytes;}
  const source=digest(JSON.stringify(STAGES.flatMap(s=>stageBalls[s])));
  const recipe={recipeVersion:2,contract:p.contract,partition:p,stride,windowSize:100,transform:'none',boundaryPolicy:'raw-stage-isolation-and-purge',dependencyPolicy:'all-transforms-receive-only-their-raw-stage'};
  artifact('profile',profile,input);
  artifact('hopper',{format:'tournamentai-three-stage-hopper-v2',hopperId:input.hopperId,createdAt:input.createdAt,sourceSha256:source,rawSha256:input.sha256,recipe,plan,stageFiles:stageMeta,prepared:parts,practiceProfile:profile,legacyBallsHash:hashBalls(STAGES.flatMap(s=>stageBalls[s])),totalBalls:ballCount,nativeCompatible:pairBytes<=16*1024*1024},input);
}
let request:Input|undefined;
try{
  const head=Buffer.alloc(4);let hn=0;while(hn<4){const n=fs.readSync(0,head,hn,4-hn,null);if(!n)throw Error('request');hn+=n;}
  const length=head.readUInt32BE();if(!length||length>65536)throw Error('request');
  const bytes=Buffer.alloc(length);let n=0;while(n<length){const r=fs.readSync(0,bytes,n,length-n,null);if(!r)throw Error('request');n+=r;}
  request=inputSchema.parse(JSON.parse(bytes.toString('utf8')));
  run(request);frame({type:'complete',protocol:1});
}catch(e){
  const systemCode=e instanceof Error&&'code' in e&&typeof e.code==='string'?e.code:'';
  const capacity=['ERR_FS_FILE_TOO_LARGE','ERR_STRING_TOO_LONG','ERR_BUFFER_TOO_LARGE','ENOMEM'].includes(systemCode);
  const io=['ENOSPC','EACCES','EPERM','ENOENT','EBUSY','EIO','ERR_ACCESS_DENIED'].includes(systemCode);
  const operational=e instanceof ResourceError||e instanceof RangeError||capacity||io;
  const code=e instanceof ResourceError?e.code:e instanceof RangeError||capacity?'materialized_runtime_capacity':io?'preparation_worker_io_failure':e instanceof ScientificError?e.code:'preparation_validation_failed';
  // Sealed errors never contain values, labels, rows, stack traces or per-stage diagnostics.
  frame({type:'error',class:operational?'operational':'scientific',code:request?.task==='finalize'&&!operational?'sealed_validation_failed':code});process.exitCode=1;
}
