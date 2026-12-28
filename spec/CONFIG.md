# Config

What a process reads beside its code: the keys, the layers they come from, and the reader's picks. This is SURFACE 5.7 on a page of its own, so its picks keep their numbers.


Config comes from several places, and one file reads them all: `server/config.ts` (`config-cascade.1` to `.3`). The order of the places is the **cascade**. It is v4's (V4-10), and the names and defaults a user reads are API.md 9's (on the `design` branch). Each place is a **layer**: a flag, the call, a `FERO_` variable, the project's `fero.opt.ts`, the home folder's. In each layer but the call, a key may stand for every resource (the **global rung**) or for one resource by its name (its **name rung**, such as `--fero.orders.server`).

**The keys.** Only a key whose feature is built is here; a new one comes with its step.

| Key | Whose (API.md 9) | Read by | Layers | Name rung | Value |
|---|---|---|---|---|---|
| `project` | this process | `fero.server`, `fero.connect` | all, then the folder of the nearest `package.json` (pick 16) | refused: one a process | text, not empty |
| `run` | this process | as `project` | flag, variable: whoever starts it says it | refused | letters, digits, `.` and `-` |
| `hosts` | this process | `fero.server`; a client's open, as its seeds | all | a client's open only | a list of texts, none empty, at least one; in a flag or a variable, text split at commas |
| `me` | not in API.md 9: this server's place in `hosts` (SURFACE 7.3 item 14) | `fero.server` | flag, call, variable; no file, since servers that share one would all get the same place | refused | a whole number from 0, below the count of `hosts` |
| `dir` | this process | `fero.server` | all | refused: one a process | text, not empty |
| `server` | this open | the open | all | yes | `true` or `false`; in a flag or a variable also `1` or `0`; a bare flag is `true` |
| `rendezvous` | this process | `fero.server`: the box's directory; a client's open with no `hosts`: its seeds' lookup (HEAL 2.13) | all; a client's open, the call alone | refused: one a process | `ip:port`, a list for a client, refused beside the call's `hosts`; given none, a server uses no directory (HEAL 1 item 12), a client asks `127.0.0.1:3376` |
| `listen` | this process | the open (`false` is a solo node, `open.8`) | the call | no | the open's own check |
| `copies`, `standbys` | the resource | the open | the call | no | the open's own check |
| `methods` | the resource's code | the open | the call | no | the open's own check |

Not built yet:
- every other key of API.md 9. Met in a flag, a variable or a file, it is unknown (pick 6); in an open's call, the open's own checks refuse it;
- a default for `dir`: `fero.server` needs its keys from some layer;
- `listen` as an address, and from the other layers: it comes with a process's own listen address;
- `copies` and `standbys` from the other layers: they come with the founding that reads them (slice 2).

**The picks.**

1. **One file reads them** (`config-cascade.1`). `server/index.ts` calls it for `fero.server` and `fero.connect`, `server/open.ts` for `fero(name, opts)`, a client's open on Node too. It is the server folder's, since it names Node's modules and a browser may load none (wall 6 of `tools/walls.mjs`). A browser has no other layer: there an open reads its call alone.
2. **The order**: a flag, the call, a variable, the project's file, the home file, then the default. In each layer but the call the name rung comes before the global one. The first that holds a key gives its value, and a list replaces whole. An empty text in a flag, a variable or a file is no value, so a templated `FERO_DIR=` is no refusal.
3. **The spellings.** A flag is `--fero.<key>=<value>`, `--fero.<key> <value>` (when the next word does not start with `-`) or bare, which is `true`; its rung is `--fero.<name>.<key>`; none is read after `--`. A flag given again makes a list, which `hosts` takes and every other key refuses. A variable is `FERO_<KEY>`, its rung `FERO_<NAME>_<KEY>`. In a file a rung is an object under the name. A flag's words and a file's keys are read in any case, and one object that holds a key in two cases is `config`. A name has a rung only when, lowercased, it is letters and digits alone and no key's name; any other reads the global rung alone. A longer name under a key (`FERO_DIR_OLD`) is `config`.
4. **The files.** The project's file is `fero.opt.ts` beside the nearest `package.json` at or above the working folder, and there is none without a `package.json`; the home file is `fero.opt.ts` in the home folder. When both are one file it is read once, as the project's. A file is read as data and never run (`server/opt-file.ts`): comments aside, it is `export default` and one object literal of plain values, then an optional `;`. Anything else is `config`, naming the file and the line. Why data: a file in the home folder that ran code in every fero process would be a door nothing else opens. Every file of this form is also a module that gives the same object, so the owner's other answer would break none (SURFACE 7.3 item 13); so a key `__proto__`, or `\0` before a digit, is refused. `fero.opt.js` is not read, which is part of the same question. A file or a `package.json` that is there and cannot be read, or is no regular file, is `config` naming it; a FIFO is never read, since that read would not end.
5. **Under a test world, the call alone**, so a seed never reads the machine's variables or files (TEST-02).
6. **Keys and layers** (`config-cascade.2`). A key in a layer its row does not name, a name rung of `project`, `me` or `dir`, and a key no row holds are each `config`. The message names the key and the layer as it is written there; an unknown key's hint names the nearest key. Every layer is checked whole before a value is taken, so a wrong key in a lower layer is refused even when a higher one holds the key. Another resource's rung is left to that resource's open.
7. **Values** (`config-cascade.2`). A bad value is `config`, naming the key, the layer and why; so is a key `fero.server` needs and no layer holds, and a sixth key in `fero.server`'s call. The text forms (`'true'`, `'1'`, `'a:1,b:2'`) are a flag's and a variable's alone, which can hold nothing but text: in a file `server` is `true` or `false` and `hosts` a list. V4-10 also read them in a file, so this is part of the owner's question (SURFACE 7.3 item 13). What an open's call holds is checked by the open itself.
8. **Which keys each entry reads.** `fero.server`: `project`, `run`, `hosts`, `me`, `dir` and `rendezvous`. `fero.connect(project)`: `project`, its argument being the call, and `run`. The open: `server`, and for a client's open `hosts`, each with its name rung; the rest from its call. No key but `server` can make a bare open a server's from outside the call.
9. **The process's keys** (`config-cascade.3`). `config.ts` keeps what this process runs with: a server's `project`, `hosts`, `me`, `dir`, and `listen` as `true`; a client's `project`. They are kept from before the start or the link, so two entries in one tick meet the check, until the handle's `stop()` or `close()`. A start or a link that fails puts back what was kept before it. Refused `config`, naming both values, before anything starts: a `fero.server` or `fero.connect` with a key unlike a kept one; an open whose call gives another `project`, `me` or `dir`; a server's open with another `hosts` or `listen`.
10. **Variables that are not config** are neither refused nor read as keys. `NOT_CONFIG` lists them by exact name: `FERO_ADDON`, and the switches of tests, tools and test builds. By name and not by prefix, so a resource named `bare` keeps `FERO_BARE_SERVER` as its rung. At the open of a resource named as such a variable's first word (`bare`, `pins`, `spec`), the variable is that resource's rung, judged as any other.
11. **The addon's file** (`FERO_ADDON`, SHELL 2.13) is read here too, by `addonNamed()`, for `server/line.ts`. No reader is left outside this file (T9). `crates/io` reads `FERO_PINS_` switches only in the test feature `pins`, which `tools/pack.mjs` refuses to pack, and `FERO_BARE_` ones in `bare`, a test binary.
12. **Reads that are not the product's**: `client/src/rule-env.ts` (the rule switch a test runner loads), the `test/` folders, `tools/`, `world/` and `perf/`. The scan reads `server/` and `client/src/`.
13. **Errors.** Each refusal is a `FeroError` of code `config`, outcome `refused`, its `resource` the open's name, or `''` for `fero.server` and `fero.connect`. The entry's promise rejects with it; no entry throws. No key here is a secret, so a refusal may show the value.
14. **The client pin** (V4-10; `config-cascade.2`). `server: false` on any rung of a resource keeps it a client. A `true` above it, or a server's key in the call beside it (`dir`, `methods`, `listen` and the rest), is `config`, naming both.
15. **`FERO_CONFIG`**, the reader's own switch (V4-10): `off` reads the call alone, with no flag, file or other variable; `on`, empty or unset reads the layers; anything else is `config`.
16. **A folder's project** ([cli/DESIGN.md](../cli/DESIGN.md) 2.2): its name and 8 characters of its path, as in `shop-3f9a2c1e`, or what its `.fero/project.json` keeps. In any run but the first, a project gets `@` and the run's name.
16. **Every open reads the layers again**, so a file edited while a process runs changes later opens. No pin times it.

**The tests** are in `server/test/config.test.ts`, which gives the reader its own sources; the entries on a real server are in `server/test/live.test.ts`. `node tools/bite.mjs server` switches each of the three rule ids off, and tests must go red.
- T1 the order; T2 the name rung and the client pin; T3 a key in a wrong layer; T4 a bad value; T5 unknown names, the variables that are not config, `FERO_CONFIG`; T6 the files; T7 the process's keys; T8 the entries, and `addonNamed()`.
- T9 is a scan: no file of `server/` or `client/src/` but the reader takes `process` whole, reads a member of it outside a short list, or names `node:process`, a `FERO_` variable or a `fero.opt` file.
