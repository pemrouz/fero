package main

// Porcupine's check of one seed's writes (client DESIGN 5.2; 2.18, C9a's pick 5). Each row of a
// seed's history is a register with versions. The runner writes the seed's writes to stdin, one
// JSON object a line:
//
//	{"c": process, "k": row, "f": "write"|"cas"|"remove", "g": guard or null, "call": tick,
//	 "ret": tick or -1, "out": "ok"|"conflict"|"refused"|"unknown", "v": version or null,
//	 "o": bool}
//
// A version is one whole number: its epoch above its 47-bit sequence. An "unknown" may have
// applied, at any time from its call on. "o" is true on a row that writers the history does not
// hold wrote too, such as a server's own writes or a deriver's: before each write such a row may
// have been written by one of them, which leaves its version only a bound. Each row is checked
// alone. It prints `ok porcupine: <n> writes, <k> rows, <j> with other writers`, or `illegal
// porcupine: row <k>, <n> writes` with exit status 1; 2 for input it cannot read.

import (
	"bufio"
	"encoding/json"
	"fmt"
	"math"
	"os"

	"github.com/anishathalye/porcupine"
)

type line struct {
	C    int    `json:"c"`
	K    string `json:"k"`
	F    string `json:"f"`
	G    *int64 `json:"g"`
	Call int64  `json:"call"`
	Ret  int64  `json:"ret"`
	Out  string `json:"out"`
	V    *int64 `json:"v"`
	O    bool   `json:"o"`
}

type input struct {
	key   string
	f     string
	guard int64
	has   bool
	// other: the row has writers the history does not hold (the runner reads them from the log).
	other bool
}

type output struct {
	out string
	v   int64
}

// presence of the row: absent, there, or not known after an unknown.
const (
	absent = iota
	there
	either
)

// state is the row's version, exact or only a bound below it (the row's version is above v),
// and whether the row is there.
type state struct {
	v     int64
	exact bool
	p     int
}

// above reports whether a version told is above the row's version.
func (s state) above(v int64) bool { return v > s.v }

// step is one write told its answer; ok false where the answer cannot follow the state.
func step(s state, in input, out output) (bool, state) {
	switch out.out {
	case "refused":
		return true, s
	case "conflict":
		if in.f != "cas" {
			return false, s
		}
		return !s.exact || in.guard != s.v, s
	case "ok":
	default:
		return false, s
	}
	switch in.f {
	case "write":
		return s.above(out.v), state{out.v, true, there}
	case "cas":
		if s.exact {
			return in.guard == s.v && out.v > s.v, state{out.v, true, there}
		}
		return in.guard > s.v && out.v > in.guard, state{out.v, true, there}
	case "remove":
		// A remove of a row not there is told the version it stood at (judged-writes.4).
		ok := false
		switch s.p {
		case there:
			ok = s.above(out.v)
		case absent:
			ok = (s.exact && out.v == s.v) || (!s.exact && out.v > s.v)
		default:
			// Not known whether it is there: a state only a bound leaves, so the version is above it.
			ok = out.v > s.v
		}
		return ok, state{out.v, true, absent}
	}
	return false, s
}

// applied is a write told unknown that took effect: the row's version is then above the bound.
func applied(s state, in input) []state {
	switch in.f {
	case "write":
		return []state{{s.v, false, there}}
	case "cas":
		if s.exact && in.guard != s.v {
			return nil
		}
		if !s.exact && in.guard <= s.v {
			return nil
		}
		v := s.v
		if !s.exact {
			v = in.guard
		}
		return []state{{v, false, there}}
	case "remove":
		if s.p == absent {
			return nil
		}
		return []state{{s.v, false, either}}
	}
	return nil
}

var model = porcupine.NondeterministicModel{
	Init: func() []interface{} { return []interface{}{state{0, true, absent}} },
	Step: func(st, in, out interface{}) []interface{} {
		s, i, o := st.(state), in.(input), out.(output)
		froms := []state{s}
		if i.other {
			// A writer the history does not hold may have written the row before this write.
			froms = append(froms, state{s.v, false, either})
		}
		var next []interface{}
		for _, f := range froms {
			if o.out == "unknown" {
				next = append(next, f)
				for _, a := range applied(f, i) {
					next = append(next, a)
				}
			} else if ok, n := step(f, i, o); ok {
				next = append(next, n)
			}
		}
		return next
	},
	Equal: func(a, b interface{}) bool { return a.(state) == b.(state) },
}

func main() {
	n, others := 0, 0
	byKey := map[string][]porcupine.Operation{}
	var order []string
	sc := bufio.NewScanner(os.Stdin)
	sc.Buffer(make([]byte, 1<<20), 1<<20)
	for sc.Scan() {
		if len(sc.Bytes()) == 0 {
			continue
		}
		var l line
		if err := json.Unmarshal(sc.Bytes(), &l); err != nil {
			fmt.Printf("porcupine: a line it cannot read: %v\n", err)
			os.Exit(2)
		}
		in := input{key: l.K, f: l.F, other: l.O}
		if l.G != nil {
			in.guard, in.has = *l.G, true
		}
		out := output{out: l.Out}
		if l.V != nil {
			out.v = *l.V
		}
		ret := l.Ret
		if l.Out == "unknown" || ret < 0 {
			out.out, ret = "unknown", math.MaxInt64
		}
		if _, ok := byKey[l.K]; !ok {
			order = append(order, l.K)
			if l.O {
				others++
			}
		}
		byKey[l.K] = append(byKey[l.K], porcupine.Operation{ClientId: l.C, Input: in, Call: l.Call, Output: out, Return: ret})
		n++
	}
	if err := sc.Err(); err != nil {
		fmt.Printf("porcupine: %v\n", err)
		os.Exit(2)
	}
	for _, k := range order {
		if !porcupine.CheckOperations(model.ToModel(), byKey[k]) {
			fmt.Printf("illegal porcupine: row %s, %d writes\n", k, len(byKey[k]))
			os.Exit(1)
		}
	}
	fmt.Printf("ok porcupine: %d writes, %d rows, %d with other writers\n", n, len(order), others)
}
