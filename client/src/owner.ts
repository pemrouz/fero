// The owner's two open calls that C4 meets (card 0011, questions 1 and 2; client DESIGN 7.3
// items 1 and 2, 2.12 pick 10). Users read both answers, so they are the owner's (V5-40), and
// the client takes neither until the owner answers. Each answer is one constant below, set on
// its one line; both options are built behind it. While a constant is null, its path stops
// with an OwnerQuestion that names the card and the question, and every other path runs.
//
// Question 1: what a method call answers when its deadline passes after a copy left.
//   'unknown' (A): the code `unknown`, outcome `unknown`, as the models do; from slice 4 it
//   becomes `timeout` (`error-shape.3`).
//   'timeout' (B): the code `timeout`, outcome `unknown`, and `cause` the code of the call's
//   last answer, or `unknown` when none came: `error-shape.3` comes forward from slice 4.
//
// Question 2: the text of an attempt, which users read in a FeroError and an Ack.
//   'slot-number' (A): the stream's 8 bytes in 16 hex digits, the slot and the number,
//   dash-joined. A root call has no slot or number (SHAPES 7.5 field 5), so it has no text.
//   'call-id' (B): the stream in 16 hex digits, a dash, the call id: the stream's count of its
//   attempts, from 1, made at issue (SHAPES 2's call id). No field carries it: SHAPES 7.5
//   draws none, so it stays in the client.
//
// Only tests call answerForTests, to run each path under each option before the owner answers
// (client/test/walls.ts checks that no file of client/src calls it).

/** Question 1's two answers. */
export type CallDeadline = 'unknown' | 'timeout'
/** Question 2's two answers. */
export type AttemptText = 'slot-number' | 'call-id'

/** Card 0011 question 1. null: not answered yet. */
const CALL_DEADLINE: CallDeadline | null = null
/** Card 0011 question 2. null: not answered yet. */
const ATTEMPT_TEXT: AttemptText | null = null

let deadline: CallDeadline | null = CALL_DEADLINE
let text: AttemptText | null = ATTEMPT_TEXT

/** A path that waits on the owner's answer to one of card 0011's questions. */
export class OwnerQuestion extends Error {
  readonly card = '0011'
  readonly question: 1 | 2
  constructor(question: 1 | 2, what: string) {
    super(`fero: ${what} waits on the owner's answer to card 0011 question ${question} (spec/cards/0011-slice1a-pages.md); set it in client/src/owner.ts`)
    this.name = 'OwnerQuestion'
    this.question = question
  }
}

/** Question 1's answer, or an OwnerQuestion while it is not set. */
export const callDeadline = (): CallDeadline => {
  if (deadline === null) throw new OwnerQuestion(1, 'a call whose deadline passed after a copy left')
  return deadline
}

/** What names one attempt: its stream, its slot and number (null and 0 for a root call), and its call id. */
export interface AttemptName { stream: bigint, slot: number | null, number: bigint, call: number }

/** A stream's 8 bytes as 16 hex digits. */
export const streamHex = (stream: bigint): string => stream.toString(16).padStart(16, '0')

/** An attempt's text by question 2's answer, or an OwnerQuestion while it is not set. */
export const attemptText = (a: AttemptName): string | undefined => {
  if (text === null) throw new OwnerQuestion(2, 'an attempt\'s text')
  if (text === 'call-id') return `${streamHex(a.stream)}-${a.call}`
  return a.slot === null ? undefined : `${streamHex(a.stream)}-${a.slot}-${a.number}`
}

/** Tests only: answers either question for this process, or unsets it with null. */
export const answerForTests = (answers: { callDeadline?: CallDeadline | null, attemptText?: AttemptText | null }): void => {
  if (answers.callDeadline !== undefined) deadline = answers.callDeadline
  if (answers.attemptText !== undefined) text = answers.attemptText
}
