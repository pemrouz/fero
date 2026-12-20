// What agentlog's files share: the cluster's names, the summary rule and the scripts the
// fake agents follow.

export const PROJECT = 'agentlog'
export const HOSTS = ['127.0.0.1:47441', '127.0.0.1:47442', '127.0.0.1:47443']

/** Is this tool output an error? v1: it has `error`. v2 (the backtest's change): also an empty result. */
export const isError = (output: any, rule: string): boolean => {
  if (output !== null && typeof output === 'object' && 'error' in output) return true
  return rule === 'v2' && output !== null && typeof output === 'object' && output.hits === 0
}

export interface RunSummary { calls: number, tools: string[], errors: number }

/** Each run's summary from `summary`'s rows (one row a call: { run, tool, err }). */
export const summarise = (rows: Record<string, any>): Record<string, RunSummary> => {
  const out: Record<string, RunSummary> = {}
  for (const r of Object.values(rows)) {
    const s = out[r.run] ??= { calls: 0, tools: [], errors: 0 }
    s.calls++
    if (!s.tools.includes(r.tool)) s.tools.push(r.tool)
    s.errors += r.err
  }
  for (const s of Object.values(out)) s.tools.sort()
  return Object.fromEntries(Object.entries(out).sort(([a], [b]) => a.localeCompare(b)))
}

/** The same summary worked out from `runs`' rows directly, under a rule. */
export const summariseRuns = (runs: Record<string, any>, rule: string): Record<string, RunSummary> => {
  const rows: Record<string, any> = {}
  for (const [run, r] of Object.entries(runs)) {
    for (const [seq, c] of Object.entries(r.calls ?? {})) rows[`${run}:${seq}`] = { run, tool: (c as any).tool, err: isError((c as any).output, rule) ? 1 : 0 }
  }
  return summarise(rows)
}

export const seqName = (k: number): string => `c${String(k).padStart(4, '0')}`

// The fake agents' scripts. Each is a list of actions, one JSON line each in its file:
//   { op: 'start', run, agent, team }
//   { op: 'call', seq, tool, input, output }       log one tool call
//   { op: 'remember', fact, id, think? }            add 1 to a shared fact (read, think ms, guarded write)
//   { op: 'recall', fact }                          read a fact
//   { op: 'forget', fact }                          remove a fact (guarded)
//   { op: 'summary' }                               read this run's summary once it covers every call
//   { op: 'end' }
const TOOLS = ['search', 'read_file', 'run_tests', 'edit_file', 'http_get']

const output = (agent: string, k: number, tool: string): any => {
  if (k % 11 === 7) return { error: `${tool} failed: exit 1` }
  if (tool === 'search' && k % 4 === 1) return { hits: 0 }
  if (tool === 'search') return { hits: 1 + (k % 5) }
  return { ok: true, bytes: 100 + k * 7, by: agent }
}

export const script = (agent: string, team: string, calls: number, shared: string): any[] => {
  const run = `run-${agent}`
  const out: any[] = [{ op: 'start', run, agent, team }]
  for (let k = 1; k <= calls; k++) {
    const tool = TOOLS[(k + agent.length) % TOOLS.length] as string
    out.push({ op: 'call', seq: k, tool, input: { step: k, q: `${tool} ${agent} ${k}` }, output: output(agent, k, tool) })
    // Every third call, the agent adds to the shared fact; agents of the same team race on it.
    if (k % 3 === 0) out.push({ op: 'remember', fact: shared, id: `${agent}-${k}`, think: 20 + ((k * 37) % 150) })
    if (k % 10 === 0) out.push({ op: 'recall', fact: shared })
  }
  // A fact of its own, made, read and forgotten.
  out.push({ op: 'remember', fact: `${team}:scratch-${agent}`, id: `${agent}-s1` })
  out.push({ op: 'forget', fact: `${team}:scratch-${agent}` })
  out.push({ op: 'recall', fact: `${team}:scratch-${agent}` })
  out.push({ op: 'summary' })
  out.push({ op: 'end' })
  return out
}
