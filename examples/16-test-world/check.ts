// The tests pass, and they are the ones the README names.
import { check, same } from '../lib.ts'

await check(import.meta, async (t) => {
  const said = await t.run('seats.test')
  // Each test's line, as Node.js prints it for a person or for a program, less its mark and its time.
  const passed = said.flatMap((l) => /^(?:✔|ok \d+ -) (.*?)(?: \([\d.]+ms\))?$/.exec(l)?.[1] ?? [])
  same('the tests', passed, t.readme('seats.test.ts'))
})
