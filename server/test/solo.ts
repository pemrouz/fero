// The module an app's test world runs, for the tests: the repo's build, made here by cargo unless FERO_SOLO names one.
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

if (process.env['FERO_SOLO'] === undefined) {
  const r = spawnSync('sh', [fileURLToPath(new URL('../../crates/wasm/solo.sh', import.meta.url))], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] })
  if (r.status !== 0) throw new Error('crates/wasm/solo.sh failed')
  process.env['FERO_SOLO'] = r.stdout.trim()
}
