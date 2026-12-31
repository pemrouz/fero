// Refusal codes (SHAPES 11.7): each one's number and name, said here once. 0 is done, no refusal.
// A code of block 140 is fero's own: the client acts on it, and app code meets it only as a cause.

/** 11.7's names, by number. */
const NAMES: Readonly<Record<number, string>> = {
  1: 'invalid-key', 2: 'unencodable', 3: 'bad-key', 4: 'bad-path', 5: 'bad-shape', 6: 'bad-name', 7: 'bad-arg',
  8: 'field-ttl', 9: 'bad-target', 10: 'bad-position', 11: 'too-large', 12: 'room-too-large', 13: 'cross-partition',
  14: 'no-rows', 15: 'absent-row', 16: 'absent-path', 17: 'sparse-hole', 18: 'schema', 19: 'invalid', 20: 'methods-only',
  21: 'forbidden', 22: 'no-such-method', 23: 'derived', 24: 'too-many-outputs', 25: 'stale-client', 26: 'no-undo',
  50: 'conflict', 51: 'fenced', 52: 'rule', 53: 'rule-threw', 54: 'rule-timeout', 55: 'call-diverged', 56: 'threw',
  57: 'locked', 58: 'limited', 59: 'no-answerer', 60: 'lapsed',
  70: 'read-only', 71: 'disk-full', 72: 'backpressure', 73: 'too-many-views', 74: 'too-many-keys', 75: 'busy',
  90: 'timeout', 91: 'unknown', 92: 'closed', 93: 'restored',
  100: 'not-held', 101: 'not-ready', 102: 'ended', 103: 'aborted', 104: 'expired', 105: 'bad-cursor', 106: 'redeployed',
  107: 'view-too-big', 108: 'scan-lost', 109: 'schema-changed',
  120: 'config', 121: 'config-differs', 122: 'dir-held', 123: 'wrong-project', 124: 'wrong-cluster', 125: 'bucket-collision',
  126: 'no-server-here', 127: 'unbound', 128: 'admin-only', 129: 'dir-condemned', 130: 'group-tainted', 131: 'dir-version',
  132: 'journal-unreadable',
  140: 'no-leader', 141: 'moved', 142: 'retry', 143: 'end', 144: 'gap', 145: 'stale-attempt', 146: 'empty',
}

/** The numbers fero's own code reads or sends. */
export const DONE = 0
export const UNENCODABLE = 2
export const BAD_PATH = 4
export const BAD_ARG = 7
export const TOO_LARGE = 11
export const NO_ROWS = 14
export const SCHEMA = 18
export const INVALID = 19
export const METHODS_ONLY = 20
export const NO_SUCH_METHOD = 22
export const CONFLICT = 50
export const FENCED = 51
export const RULE = 52
export const RULE_THREW = 53
export const RULE_TIMEOUT = 54
export const THREW = 56
export const LAPSED = 60
export const BACKPRESSURE = 72
export const TIMEOUT = 90
export const UNKNOWN = 91
export const ENDED = 102
export const EXPIRED = 104
export const BAD_CURSOR = 105
export const REDEPLOYED = 106
export const VIEW_TOO_BIG = 107
export const WRONG_CLUSTER = 124
export const NO_LEADER = 140
export const MOVED = 141
export const RETRY = 142
/** `end`: a subscription ended as asked. ENDED is another code, a read's. */
export const END_CODE = 143
export const GAP = 144
export const STALE_ATTEMPT = 145
export const EMPTY = 146

/** A code's name, or null for a number 11.7 does not name. */
export const codeName = (n: number): string | null => NAMES[n] ?? null

/** Whether a number is 0, done, or one of 11.7's codes. */
export const isNamed = (n: number): boolean => n === DONE || NAMES[n] !== undefined

const NUMBERS: ReadonlyMap<string, number> = new Map(Object.entries(NAMES).map(([n, name]) => [name, Number(n)]))

/** A code's number, or -1 for a name 11.7 does not hold. */
export const codeNumber = (code: string): number => NUMBERS.get(code) ?? -1
