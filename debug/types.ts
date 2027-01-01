// The plain values the words of `fero debug` answer (debug/DESIGN.md 2.2): they go out as JSON, the
// command draws its text from them, and the studio its pictures. They name nothing of fero's inside,
// since an app's own tests hold them too (index.ts).

/** What names a row, from its room or itself down, or a place in a row. */
export type Steps = readonly (string | number)[]

/** What a change was asked as where its writer did not say the value itself: `incr`, 2, and with what it makes no less than `min`. A bound is null where there is none. */
export interface Op { readonly name: 'incr' | 'max' | 'min' | 'merge' | 'push' | 'now' | 'touch', readonly value: unknown, readonly min: unknown, readonly max: unknown }

/** A change of a row: as the log has it, or, where it was not kept, as it was asked. */
export interface Change {
  readonly row: Steps
  readonly type: 'update' | 'insert' | 'remove'
  /** Where in the row; no step for all of it. */
  readonly path: Steps
  /** Undefined where `op` is there. */
  readonly value: unknown
  /** The operation it was asked as, what came of it not said here; null in the log, which has the value. */
  readonly op: Op | null
  /** The row's version after it; null where it was not kept, or is not said. */
  readonly version: string | null
}

/** How a call or a write ended. A code is a refusal's, and `reason` the app's or fero's own word with it. */
export interface End { readonly code: string | null, readonly reason: string | null, readonly returned: unknown }

/** What a method read: a row, or a place in it. The version is null where the try wrote the row itself, and where there is none. */
export interface Read { readonly row: Steps, readonly path: Steps, readonly value: unknown, readonly version: string | null }

/** A call of a method, its name null where no recording has it. */
export interface Called { readonly method: string | null, readonly arg: unknown }

/** One run of a method on a row. On a clash, another write came between, and it runs again. */
export interface Try extends Pick<End, 'code' | 'reason'> {
  readonly reads: readonly Read[]
  readonly changes: readonly Change[]
  readonly end: 'stands' | 'clash' | 'refused' | null
}

/** One thing a method on the whole table asked, and how it went: null where it was not told. */
export interface Made extends End {
  readonly row: Steps
  readonly call: Called | null
  readonly changes: readonly Change[]
  readonly end: 'done' | 'refused' | null
}

/** One thing asked of a table, and all it left: a call, a write, or a row fero itself took away. */
export interface Entry extends End {
  /** Its name, the same each time it is listed. */
  readonly at: string
  /** Milliseconds since 1970. */
  readonly time: number
  readonly table: string
  /** The row, or the room, it was asked on; no step for a call on the whole table, and for a batch over rows of several rooms. */
  readonly row: Steps
  /** Who asked: a client; the server's own code, or a method of its; a deriver; fero itself. Null where no recording says. */
  readonly by: 'client' | 'server' | 'method' | 'deriver' | 'fero' | null
  /** The entry of the call in whose run it was asked. */
  readonly within: string | null
  /** The call, its method null where no recording names it; null for a write. */
  readonly call: Called | null
  /** The operation a write asked for; null for a batch, whose changes each have their own. */
  readonly op: Op | null
  /** The condition a write was under, as its writer gave it. */
  readonly if: unknown
  readonly changes: readonly Change[]
  /** `gone`: no recording says what came of it, or its server was over before it ended. Null: it has not ended. */
  readonly end: 'done' | 'refused' | 'gone' | null
  /** The row's version it left; null where it changed nothing. */
  readonly version: string | null
}

export interface List {
  /** The oldest first. */
  readonly entries: readonly Entry[]
  /** The time the recordings go back to, null with none: who asked before it is not known, and what changed nothing then is not listed. */
  readonly recorded: number | null
}

/** Which entries are asked for. */
export interface Which {
  /** One table, or every one the app opened: fero's own, whose names begin with `#`, are only listed by name. */
  readonly table?: string
  readonly row?: Steps
  /** Each of these is in the entry: its method, its row, a value, how it ended or why. */
  readonly words?: readonly string[]
  readonly last?: number
}

/** One step of an entry's story: by cause, its time by the clock of `server`, which is an address. */
export type Happened = { readonly server: string | null, readonly time: number | null } & (
  /** It came from its client, or from the server's own code; `copy` 1 and on was sent again. */
  | { readonly what: 'asked', readonly from: 'client' | 'server', readonly copy: number }
  /** To `server`, which leads the row, by the server `from`. */
  | { readonly what: 'passed on', readonly from: string | null, readonly copy: number }
  /** A method on a row ran once; on a clash `moved` is what changed what it had read. */
  | { readonly what: 'try', readonly n: number, readonly moved: readonly string[] } & Try
  | { readonly what: 'made' } & Made
  | { readonly what: 'ended' } & End
  | { readonly what: 'logged', readonly term: number }
  /** That server has it on its own disk too. */
  | { readonly what: 'copied' }
  /** The server that passed it on had its answer. */
  | { readonly what: 'told' } & Pick<End, 'code' | 'reason'>)

export interface Story {
  readonly entry: Entry
  readonly steps: readonly Happened[]
  /** Of a call whose tries are not here: the files of when it began, which have gone, or room for all it was told. Null with nothing lacking. */
  readonly lacks: 'start' | 'room' | null
}

export interface Row {
  readonly at: string
  readonly table: string
  readonly row: Steps
  /** The row as the entry left it, and as it found it; undefined where there was none. */
  readonly value: unknown
  readonly before: unknown
  readonly version: string | null
  /** For each of its fields, the entry that gave it the value it has. */
  readonly fields: Readonly<Record<string, string>>
}

/** What a call came to: what it changed, what it asked where it was on the whole table, and how it ended; `end` is null where it came to none. */
export interface Did extends End { readonly changes: readonly Change[], readonly made: readonly Made[], readonly end: 'done' | 'refused' | null }

/** What the app's code did that is no part of its call. */
export interface Beside {
  /** What it tried to reach outside, each of which was stopped. */
  readonly reached: readonly string[]
  /** What it threw where nothing caught it, with its place, which ends a server; null for nothing. */
  readonly threw: string | null
}

/** A call run again. */
export interface Ran extends Beside {
  /** Whether it does all it did then; `differs` says what it first does another way. */
  readonly same: boolean
  readonly differs: string | null
  /** What it came to, and what it comes to now. They may be alike where the two differ on the way; and one its server ended before it did now goes on. */
  readonly then: Did
  readonly now: Did
  /** False where two runs differ: it reads the clock or draws a number by itself. */
  readonly repeats: boolean
  /** The rows, or places in them, that it reads now and did not then, and that nothing here knows: it was told they are not there. */
  readonly lacks: readonly Steps[]
  /** What the app's code printed: as the file was loaded, and in the run that is told of. */
  readonly printed: string
}

/** A call as a file keeps it. */
export interface Kept extends Beside {
  /** The file's text. */
  readonly text: string
  /** Every value it holds, by name: a field's own, `arg` or `value` for one that is none, `row` for a step of a row's key. */
  readonly values: Readonly<Record<string, readonly unknown[]>>
  /** Whether it does the same run again from the file, a hidden value and all; `differs` says what it first does another way. Null where it was kept with other code than it ran with. */
  readonly same: boolean | null
  readonly differs: string | null
}
