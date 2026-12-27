// The codec's numbers, text, checksum, slot and versions, beyond the golden files: the edges a
// file does not hold, and each writer's refusals.
import { test } from 'node:test'
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import assert from 'node:assert/strict'
import { Reader, Writer, varintLen } from '../src/codec/num.ts'
import { putText, readText, readBytes, utf8Len } from '../src/codec/text.ts'
import { crc32 } from '../src/codec/crc.ts'
import { slotOfBytes, slotOfNumber, slotOfText } from '../src/codec/slot.ts'
import { versionNumber, partsOf, versionText, readVersionText, putPosition, readPosition } from '../src/codec/version.ts'
import { hex, bytes, refuses, readRefuses, lcg, write } from './bytes.ts'

test('varints: the edges round JavaScript numbers, and the refusals', () => {
  for (const v of [0, 1, 127, 128, 16383, 16384, 2 ** 31 - 1, 2 ** 31, 2 ** 32, 2 ** 52, 2 ** 53 - 1]) {
    const b = write((w) => w.varint(v))
    assert.equal(b.length, varintLen(v), `${v}'s length`)
    assert.equal(new Reader(b).varint(), v)
    assert.equal(new Reader(b).varintBig(), BigInt(v))
    assert.equal(hex(write((w) => w.varintBig(BigInt(v)))), hex(b))
  }
  // 2^53 is a legal varint, but not a JavaScript number the client keeps.
  const big = write((w) => w.varintBig(2n ** 53n))
  readRefuses(big, (r) => r.varint(), 'UnsafeNumber')
  assert.equal(new Reader(big).varintOrBig(), Infinity)
  assert.equal(new Reader(write((w) => w.varintBig(2n ** 64n - 1n))).varintBig(), 2n ** 64n - 1n)
  readRefuses(bytes('ffffffffffffffffff02'), (r) => r.varintBig(), 'BigVarint')
  readRefuses(bytes('ffffffffffffffffff02'), (r) => r.varint(), 'BigVarint')
  readRefuses(bytes('8000'), (r) => r.varint(), 'LongVarint')
  readRefuses(bytes('ff80808000'), (r) => r.varintOrBig(), 'LongVarint')
  readRefuses(bytes('80'), (r) => r.varint(), 'PastEnd')
  readRefuses(bytes(''), (r) => r.varint(), 'PastEnd')
})

test('ints: zigzag both ways at the edges of i32', () => {
  for (const [v, z] of [[0, 0], [-1, 1], [1, 2], [-2, 3], [2 ** 31 - 1, 2 ** 32 - 2], [-(2 ** 31), 2 ** 32 - 1]] as const) {
    const b = write((w) => w.int(v))
    assert.equal(new Reader(b).varint(), z)
    assert.equal(new Reader(b).int(), v)
  }
})

test('u64 as a number: exact below 2^53, Infinity past it', () => {
  for (const v of [0, 1, 2 ** 32 - 1, 2 ** 32, 1700000000000, 2 ** 53 - 1]) {
    const b = write((w) => w.u64n(v))
    assert.equal(hex(b), hex(write((w) => w.u64(BigInt(v)))))
    assert.equal(new Reader(b).u64OrBig(), v)
  }
  assert.equal(new Reader(write((w) => w.u64(2n ** 53n))).u64OrBig(), Infinity)
})

test('the slot is FNV-1a 64 to the bit, over many keys', () => {
  const fnv = (b: Uint8Array): number => {
    let h = 0xcbf29ce484222325n
    for (const x of b) h = ((h ^ BigInt(x)) * 0x100000001b3n) & 0xffffffffffffffffn
    return Number(h & 0xfffn)
  }
  const next = lcg(7)
  for (let i = 0; i < 2000; i++) {
    let s = ''
    const n = next() % 12
    for (let k = 0; k < n; k++) {
      const pick = next() % 4
      s += String.fromCodePoint(pick === 0 ? next() % 128 : pick === 1 ? 0x80 + next() % 0x780 : pick === 2 ? 0xe000 + next() % 0x1000 : 0x10000 + next() % 0x1000)
    }
    const t = new Writer()
    putText(t, s)
    const payload = t.bytes().subarray(varintLen(utf8Len(s)))
    assert.equal(slotOfText(s), fnv(payload), JSON.stringify(s))
    assert.equal(slotOfBytes(payload), fnv(payload))
    const num = (next() * 2 ** 21 + next()) % 2 ** 53
    assert.equal(slotOfNumber(num), fnv(write((w) => w.varint(num))), String(num))
  }
  refuses(() => slotOfText('a' + String.fromCharCode(0xd800)), 'NotUtf8')
  refuses(() => slotOfText(String.fromCharCode(0xdc00)), 'NotUtf8')
})

test('crc: slice-by-8 agrees with a byte at a time, at every length and offset', () => {
  const plain = (b: Uint8Array, from: number, to: number): number => {
    let c = ~0
    for (let i = from; i < to; i++) {
      c ^= b[i] as number
      for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1
    }
    return ~c >>> 0
  }
  const next = lcg(3)
  const b = Uint8Array.from({ length: 64 }, () => next() & 0xff)
  for (let from = 0; from < 9; from++) for (let to = from; to <= b.length; to++) assert.equal(crc32(b, from, to), plain(b, from, to))
  assert.equal(crc32(new TextEncoder().encode('123456789')), 0xcbf43926)
})

test('versions: the number, the text, and its order', () => {
  assert.equal(versionNumber(0, 5), 5)
  assert.equal(versionNumber(63, 2 ** 47 - 1), 2 ** 53 - 1)
  refuses(() => versionNumber(64, 0), 'UnsafeNumber')
  refuses(() => versionNumber(2 ** 16, 0), 'EpochTooBig')
  refuses(() => versionNumber(0, 2 ** 47), 'SeqTooBig')
  assert.deepEqual(partsOf(versionNumber(5, 300)), { epoch: 5, seq: 300 })
  const next = lcg(11)
  const seen: [number, number, string][] = []
  for (let i = 0; i < 500; i++) {
    const epoch = i < 20 ? 0 : next() % 2 ** 16
    const seq = i % 7 === 0 ? next() % 40 : (next() * 2 ** 15 + (next() & 0x7fff)) % 2 ** 47
    const t = versionText(epoch, seq)
    const back = readVersionText(t)
    assert.deepEqual(back, { epoch, seq }, t)
    seen.push([epoch, seq, t])
  }
  for (const [e1, s1, t1] of seen.slice(0, 100)) {
    for (const [e2, s2, t2] of seen.slice(100, 200)) {
      const byParts = e1 !== e2 ? e1 < e2 : s1 < s2
      assert.equal(t1 < t2, byParts, `${t1} ${t2}`)
    }
  }
  assert.equal(versionText(0, 0), '10')
  for (const bad of ['', '0', '1', '20', '201', '1I', '1a', '11 ', '2' + '0' + '1', 'Z0000000000000000000000000000000', 'E' + '1'.repeat(14)]) {
    refuses(() => readVersionText(bad), 'BadVersionText', JSON.stringify(bad))
  }
  assert.deepEqual(readVersionText(versionText(2 ** 16 - 1, 2 ** 47 - 1)), { epoch: 2 ** 16 - 1, seq: 2 ** 47 - 1 })
  assert.equal(versionText(2 ** 16 - 1, 2 ** 47 - 1), 'D7ZZZZZZZZZZZZ')
  refuses(() => readVersionText('D8000000000000'), 'NumberTooBig')
})

test('positions: the split is checked both ways', () => {
  assert.deepEqual(readPosition(new Reader(write((w) => putPosition(w, 1, 300)))), { epoch: 1, seq: 300 })
  refuses(() => putPosition(new Writer(), 2 ** 16, 0), 'EpochTooBig')
  refuses(() => putPosition(new Writer(), 0, 2 ** 47), 'SeqTooBig')
  readRefuses(write((w) => { w.varint(2 ** 16); w.varint(2 ** 47) }), readPosition, 'EpochTooBig')
  readRefuses(write((w) => { w.varint(0); w.varintBig(2n ** 60n) }), readPosition, 'SeqTooBig')
})

test('text: a leading U+FEFF is kept, and what is not UTF-8 is refused', () => {
  const s = String.fromCharCode(0xfeff) + 'x'
  assert.equal(readText(new Reader(write((w) => putText(w, s)))), s)
  readRefuses(bytes('02c328'), readText, 'NotUtf8')
  readRefuses(bytes('03eda080'), readText, 'NotUtf8')
  readRefuses(bytes('05' + '61'.repeat(4)), readText, 'PastEnd')
  const long = 'é'.repeat(40) + String.fromCodePoint(0x1f600)
  assert.equal(readText(new Reader(write((w) => putText(w, long)))), long)
})

test('a run of bytes or a text whose length is 2^53 or more ends past the bytes, as wire says', () => {
  for (const len of [2n ** 53n, 2n ** 64n - 1n]) {
    const b = write((w) => { w.varintBig(len); w.raw(bytes('6162')) })
    readRefuses(b, readText, 'PastEnd')
    readRefuses(b, readBytes, 'PastEnd')
  }
})

test('a writer that starts empty grows for a wide varint, a u64 and a long text', () => {
  for (const v of [2 ** 52 + 1, 2 ** 53 - 1]) assert.equal(new Reader(write((w) => w.varint(v))).varint(), v)
  assert.equal(new Reader(write((w) => w.varintBig(2n ** 64n - 1n))).varintBig(), 2n ** 64n - 1n)
  assert.equal(new Reader(write((w) => w.u64n(2 ** 53 - 1))).u64OrBig(), 2 ** 53 - 1)
  const long = 'x'.repeat(5000)
  assert.equal(readText(new Reader(write((w) => putText(w, long)))), long)
})

test('a version number is split only below 2^53', () => {
  refuses(() => partsOf(2 ** 53), 'UnsafeNumber')
  refuses(() => partsOf(-1), 'UnsafeNumber')
  refuses(() => partsOf(1.5), 'UnsafeNumber')
  assert.deepEqual(partsOf(2 ** 53 - 1), { epoch: 63, seq: 2 ** 47 - 1 })
})

test('a number with no step form has no slot', () => {
  for (const n of [1.5, -1, -0.5, NaN, Infinity, -Infinity]) refuses(() => slotOfNumber(n), 'BadStep', String(n))
  for (const n of [2 ** 53, 2 ** 64]) refuses(() => slotOfNumber(n), 'StepTooBig', String(n))
  assert.equal(slotOfNumber(-0), slotOfNumber(0))
})

test('a version\'s text is the number in Crockford base 32, made and read, against a bigint reference', () => {
  const crockford = '0123456789ABCDEFGHJKMNPQRSTVWXYZ'
  const plain = '0123456789abcdefghijklmnopqrstuv'
  const ref = (epoch: number, seq: number): string => {
    const digits = ((BigInt(epoch) << 47n) | BigInt(seq)).toString(32).split('').map((c) => crockford[plain.indexOf(c)]).join('')
    return crockford[digits.length] + digits
  }
  const next = lcg(5)
  const seqs = [0, 1, 31, 32, 1023, 1024, 2 ** 25 - 1, 2 ** 25, 2 ** 45 - 1, 2 ** 45, 2 ** 47 - 1]
  for (let i = 0; i < 3000; i++) seqs.push((next() * 2 ** 16 + (next() & 0xffff)) % 2 ** (1 + (i % 47)))
  for (const epoch of [0, 1, 3, 4, 63, 64, 1000, 2 ** 16 - 1]) {
    for (const seq of seqs) {
      const t = versionText(epoch, seq)
      assert.equal(t, ref(epoch, seq), `${epoch} ${seq}`)
      assert.deepEqual(readVersionText(t), { epoch, seq })
    }
  }
  // Epochs in turn whose digits above the low nine share their low 8 bits (1,000 and 1,064),
  // and others in turn, so a text never takes another epoch's kept digits.
  for (let i = 0; i < 4000; i++) {
    const epoch = [1000, 1064, 1001, 65535, 1000 + 64 * (i % 7)][i % 5] as number
    const seq = seqs[i % seqs.length] as number
    assert.equal(versionText(epoch, seq), ref(epoch, seq), `${epoch} ${seq} in turn`)
  }
})

// A text the client keeps (a row's field, a key) should cost about its own bytes. V8 keeps a
// text built by `+=` as a chain of pieces, about 32 bytes a character past the first few, and a
// kept row keeps the chain. Read in a fresh process, whose heap holds nothing else.
test('a short ASCII text is read flat, not as a chain of pieces', () => {
  const probe = fileURLToPath(new URL('./flat-text.ts', import.meta.url))
  const run = spawnSync(process.execPath, ['--expose-gc', '--experimental-strip-types', '--no-warnings', probe], { encoding: 'utf8' })
  assert.equal(run.status, 0, run.stderr)
  const per = Number(run.stdout.trim())
  assert.ok(per > 0 && per < 100, `a 20-byte text keeps ${per.toFixed(0)} bytes`)
})
