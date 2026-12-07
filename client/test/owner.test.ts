// Card 0011's questions 1 and 2 are open (client DESIGN 2.12 pick 10): both of owner.ts's
// constants are null, and each path that waits on one stops with an OwnerQuestion naming the
// card and the question. When the owner answers, recording that answer in owner.ts changes
// this test: the constant's line, and the path that then runs.
//
// This file never calls answerForTests, and Node runs each test file in a process of its own,
// so what it reads is owner.ts as it stands.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import { OwnerQuestion, attemptText, callDeadline } from '../src/owner.ts'

const OWNER = new URL('../src/owner.ts', import.meta.url)

test('card 0011\'s two constants are null in owner.ts: neither question is answered yet', () => {
  const code = fs.readFileSync(OWNER, 'utf8')
  assert.match(code, /^const CALL_DEADLINE: CallDeadline \| null = null$/m)
  assert.match(code, /^const ATTEMPT_TEXT: AttemptText \| null = null$/m)
})

test('a path that waits on question 1 or 2 stops with an OwnerQuestion naming the card and the question', () => {
  assert.throws(() => callDeadline(), (e: unknown) => e instanceof OwnerQuestion && e.card === '0011' && e.question === 1)
  const name = { stream: 1n, slot: 2, number: 3n, call: 4 }
  assert.throws(() => attemptText(name), (e: unknown) => e instanceof OwnerQuestion && e.card === '0011' && e.question === 2)
})
