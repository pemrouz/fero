---- MODULE Follow_TTrace_1798746740 ----
EXTENDS Follow_TEConstants, Sequences, TLCExt, Follow, Toolbox, Naturals, TLC

_expression ==
    LET Follow_TEExpression == INSTANCE Follow_TEExpression
    IN Follow_TEExpression!expression
----

_trace ==
    LET Follow_TETrace == INSTANCE Follow_TETrace
    IN Follow_TETrace!trace
----

_inv ==
    ~(
        TLCGet("level") = Len(_TETrace)
        /\
        over = (FALSE)
        /\
        cur = ((a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 1]))
        /\
        wait = ((a :> {[w |-> 1, n |-> 1]} @@ b :> {} @@ c :> {}))
        /\
        log = ({[w |-> 1, n |-> 1], [w |-> 2, n |-> 2]})
        /\
        ans = ({})
        /\
        num = ((a :> 1 @@ b :> 0 @@ c :> 3))
        /\
        start = (<<[ok |-> TRUE, refs |-> {}], [ok |-> TRUE, refs |-> {[w |-> 1, n |-> 1]}], [ok |-> TRUE, refs |-> {}]>>)
        /\
        gs = ((a :> "lead" @@ b :> "out" @@ c :> "stand"))
        /\
        fs = ((a :> "idle" @@ b :> "idle" @@ c :> "idle"))
        /\
        seen = ((a :> {} @@ b :> {[w |-> 1, n |-> 1]} @@ c :> {}))
        /\
        hold = (3)
        /\
        fcur = ((a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]))
        /\
        w = (2)
        /\
        up = ((a :> TRUE @@ b :> TRUE @@ c :> TRUE))
        /\
        who = (<<a, b, c>>)
    )
----

_init ==
    /\ fcur = _TETrace[1].fcur
    /\ cur = _TETrace[1].cur
    /\ start = _TETrace[1].start
    /\ log = _TETrace[1].log
    /\ who = _TETrace[1].who
    /\ w = _TETrace[1].w
    /\ wait = _TETrace[1].wait
    /\ over = _TETrace[1].over
    /\ fs = _TETrace[1].fs
    /\ ans = _TETrace[1].ans
    /\ gs = _TETrace[1].gs
    /\ num = _TETrace[1].num
    /\ up = _TETrace[1].up
    /\ seen = _TETrace[1].seen
    /\ hold = _TETrace[1].hold
----

_next ==
    /\ \E i,j \in DOMAIN _TETrace:
        /\ \/ /\ j = i + 1
              /\ i = TLCGet("level")
        /\ fcur  = _TETrace[i].fcur
        /\ fcur' = _TETrace[j].fcur
        /\ cur  = _TETrace[i].cur
        /\ cur' = _TETrace[j].cur
        /\ start  = _TETrace[i].start
        /\ start' = _TETrace[j].start
        /\ log  = _TETrace[i].log
        /\ log' = _TETrace[j].log
        /\ who  = _TETrace[i].who
        /\ who' = _TETrace[j].who
        /\ w  = _TETrace[i].w
        /\ w' = _TETrace[j].w
        /\ wait  = _TETrace[i].wait
        /\ wait' = _TETrace[j].wait
        /\ over  = _TETrace[i].over
        /\ over' = _TETrace[j].over
        /\ fs  = _TETrace[i].fs
        /\ fs' = _TETrace[j].fs
        /\ ans  = _TETrace[i].ans
        /\ ans' = _TETrace[j].ans
        /\ gs  = _TETrace[i].gs
        /\ gs' = _TETrace[j].gs
        /\ num  = _TETrace[i].num
        /\ num' = _TETrace[j].num
        /\ up  = _TETrace[i].up
        /\ up' = _TETrace[j].up
        /\ seen  = _TETrace[i].seen
        /\ seen' = _TETrace[j].seen
        /\ hold  = _TETrace[i].hold
        /\ hold' = _TETrace[j].hold

\* Uncomment the ASSUME below to write the states of the error trace
\* to the given file in Json format. Note that you can pass any tuple
\* to `JsonSerialize`. For example, a sub-sequence of _TETrace.
    \* ASSUME
    \*     LET J == INSTANCE Json
    \*         IN J!JsonSerialize("Follow_TTrace_1798746740.json", _TETrace)

=============================================================================

 Note that you can extract this module `Follow_TEExpression`
  to a dedicated file to reuse `expression` (the module in the 
  dedicated `Follow_TEExpression.tla` file takes precedence 
  over the module `Follow_TEExpression` below).

---- MODULE Follow_TEExpression ----
EXTENDS Follow_TEConstants, Sequences, TLCExt, Follow, Toolbox, Naturals, TLC

expression == 
    [
        \* To hide variables of the `Follow` spec from the error trace,
        \* remove the variables below.  The trace will be written in the order
        \* of the fields of this record.
        fcur |-> fcur
        ,cur |-> cur
        ,start |-> start
        ,log |-> log
        ,who |-> who
        ,w |-> w
        ,wait |-> wait
        ,over |-> over
        ,fs |-> fs
        ,ans |-> ans
        ,gs |-> gs
        ,num |-> num
        ,up |-> up
        ,seen |-> seen
        ,hold |-> hold
        
        \* Put additional constant-, state-, and action-level expressions here:
        \* ,_stateNumber |-> _TEPosition
        \* ,_fcurUnchanged |-> fcur = fcur'
        
        \* Format the `fcur` variable as Json value.
        \* ,_fcurJson |->
        \*     LET J == INSTANCE Json
        \*     IN J!ToJson(fcur)
        
        \* Lastly, you may build expressions over arbitrary sets of states by
        \* leveraging the _TETrace operator.  For example, this is how to
        \* count the number of times a spec variable changed up to the current
        \* state in the trace.
        \* ,_fcurModCount |->
        \*     LET F[s \in DOMAIN _TETrace] ==
        \*         IF s = 1 THEN 0
        \*         ELSE IF _TETrace[s].fcur # _TETrace[s-1].fcur
        \*             THEN 1 + F[s-1] ELSE F[s-1]
        \*     IN F[_TEPosition - 1]
    ]

=============================================================================



Parsing and semantic processing can take forever if the trace below is long.
 In this case, it is advised to uncomment the module below to deserialize the
 trace from a generated binary file.

\*
\*---- MODULE Follow_TETrace ----
\*EXTENDS Follow_TEConstants, IOUtils, Follow, TLC
\*
\*trace == IODeserialize("Follow_TTrace_1798746740.bin", TRUE)
\*
\*=============================================================================
\*

---- MODULE Follow_TETrace ----
EXTENDS Follow_TEConstants, Follow, TLC

trace == 
    <<
    ([over |-> FALSE,cur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),wait |-> (a :> {} @@ b :> {} @@ c :> {}),log |-> {},ans |-> {},num |-> (a :> 0 @@ b :> 0 @@ c :> 0),start |-> <<[ok |-> FALSE, refs |-> {}], [ok |-> FALSE, refs |-> {}], [ok |-> FALSE, refs |-> {}]>>,gs |-> (a :> "out" @@ b :> "out" @@ c :> "out"),fs |-> (a :> "idle" @@ b :> "idle" @@ c :> "idle"),seen |-> (a :> {} @@ b :> {} @@ c :> {}),hold |-> 0,fcur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),w |-> 0,up |-> (a :> TRUE @@ b :> TRUE @@ c :> TRUE),who |-> <<"none", "none", "none">>]),
    ([over |-> FALSE,cur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),wait |-> (a :> {} @@ b :> {} @@ c :> {}),log |-> {},ans |-> {},num |-> (a :> 1 @@ b :> 0 @@ c :> 0),start |-> <<[ok |-> FALSE, refs |-> {}], [ok |-> FALSE, refs |-> {}], [ok |-> FALSE, refs |-> {}]>>,gs |-> (a :> "read" @@ b :> "out" @@ c :> "out"),fs |-> (a :> "idle" @@ b :> "idle" @@ c :> "idle"),seen |-> (a :> {} @@ b :> {} @@ c :> {}),hold |-> 1,fcur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),w |-> 0,up |-> (a :> TRUE @@ b :> TRUE @@ c :> TRUE),who |-> <<a, "none", "none">>]),
    ([over |-> FALSE,cur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),wait |-> (a :> {} @@ b :> {} @@ c :> {}),log |-> {},ans |-> {},num |-> (a :> 1 @@ b :> 0 @@ c :> 0),start |-> <<[ok |-> FALSE, refs |-> {}], [ok |-> FALSE, refs |-> {}], [ok |-> FALSE, refs |-> {}]>>,gs |-> (a :> "files" @@ b :> "out" @@ c :> "out"),fs |-> (a :> "idle" @@ b :> "idle" @@ c :> "idle"),seen |-> (a :> {} @@ b :> {} @@ c :> {}),hold |-> 1,fcur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),w |-> 0,up |-> (a :> TRUE @@ b :> TRUE @@ c :> TRUE),who |-> <<a, "none", "none">>]),
    ([over |-> FALSE,cur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),wait |-> (a :> {} @@ b :> {} @@ c :> {}),log |-> {},ans |-> {},num |-> (a :> 1 @@ b :> 0 @@ c :> 0),start |-> <<[ok |-> FALSE, refs |-> {}], [ok |-> FALSE, refs |-> {}], [ok |-> FALSE, refs |-> {}]>>,gs |-> (a :> "begin" @@ b :> "out" @@ c :> "out"),fs |-> (a :> "idle" @@ b :> "idle" @@ c :> "idle"),seen |-> (a :> {} @@ b :> {} @@ c :> {}),hold |-> 1,fcur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),w |-> 0,up |-> (a :> TRUE @@ b :> TRUE @@ c :> TRUE),who |-> <<a, "none", "none">>]),
    ([over |-> FALSE,cur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),wait |-> (a :> {} @@ b :> {} @@ c :> {}),log |-> {},ans |-> {},num |-> (a :> 1 @@ b :> 0 @@ c :> 0),start |-> <<[ok |-> TRUE, refs |-> {}], [ok |-> FALSE, refs |-> {}], [ok |-> FALSE, refs |-> {}]>>,gs |-> (a :> "stand" @@ b :> "out" @@ c :> "out"),fs |-> (a :> "idle" @@ b :> "idle" @@ c :> "idle"),seen |-> (a :> {} @@ b :> {} @@ c :> {}),hold |-> 1,fcur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),w |-> 0,up |-> (a :> TRUE @@ b :> TRUE @@ c :> TRUE),who |-> <<a, "none", "none">>]),
    ([over |-> FALSE,cur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),wait |-> (a :> {} @@ b :> {} @@ c :> {}),log |-> {},ans |-> {},num |-> (a :> 1 @@ b :> 0 @@ c :> 0),start |-> <<[ok |-> TRUE, refs |-> {}], [ok |-> FALSE, refs |-> {}], [ok |-> FALSE, refs |-> {}]>>,gs |-> (a :> "lead" @@ b :> "out" @@ c :> "out"),fs |-> (a :> "idle" @@ b :> "idle" @@ c :> "idle"),seen |-> (a :> {} @@ b :> {} @@ c :> {}),hold |-> 1,fcur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),w |-> 0,up |-> (a :> TRUE @@ b :> TRUE @@ c :> TRUE),who |-> <<a, "none", "none">>]),
    ([over |-> FALSE,cur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),wait |-> (a :> {} @@ b :> {} @@ c :> {}),log |-> {},ans |-> {},num |-> (a :> 1 @@ b :> 2 @@ c :> 0),start |-> <<[ok |-> TRUE, refs |-> {}], [ok |-> FALSE, refs |-> {}], [ok |-> FALSE, refs |-> {}]>>,gs |-> (a :> "lead" @@ b :> "read" @@ c :> "out"),fs |-> (a :> "idle" @@ b :> "idle" @@ c :> "idle"),seen |-> (a :> {} @@ b :> {} @@ c :> {}),hold |-> 2,fcur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),w |-> 0,up |-> (a :> TRUE @@ b :> TRUE @@ c :> TRUE),who |-> <<a, b, "none">>]),
    ([over |-> FALSE,cur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 1] @@ c :> [refs |-> {}, n |-> 0]),wait |-> (a :> {} @@ b :> {} @@ c :> {}),log |-> {},ans |-> {},num |-> (a :> 1 @@ b :> 2 @@ c :> 0),start |-> <<[ok |-> TRUE, refs |-> {}], [ok |-> FALSE, refs |-> {}], [ok |-> FALSE, refs |-> {}]>>,gs |-> (a :> "lead" @@ b :> "files" @@ c :> "out"),fs |-> (a :> "idle" @@ b :> "idle" @@ c :> "idle"),seen |-> (a :> {} @@ b :> {} @@ c :> {}),hold |-> 2,fcur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),w |-> 0,up |-> (a :> TRUE @@ b :> TRUE @@ c :> TRUE),who |-> <<a, b, "none">>]),
    ([over |-> FALSE,cur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 1] @@ c :> [refs |-> {}, n |-> 0]),wait |-> (a :> {} @@ b :> {} @@ c :> {}),log |-> {},ans |-> {},num |-> (a :> 1 @@ b :> 2 @@ c :> 3),start |-> <<[ok |-> TRUE, refs |-> {}], [ok |-> FALSE, refs |-> {}], [ok |-> FALSE, refs |-> {}]>>,gs |-> (a :> "lead" @@ b :> "files" @@ c :> "read"),fs |-> (a :> "idle" @@ b :> "idle" @@ c :> "idle"),seen |-> (a :> {} @@ b :> {} @@ c :> {}),hold |-> 3,fcur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),w |-> 0,up |-> (a :> TRUE @@ b :> TRUE @@ c :> TRUE),who |-> <<a, b, c>>]),
    ([over |-> FALSE,cur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 1] @@ c :> [refs |-> {}, n |-> 1]),wait |-> (a :> {} @@ b :> {} @@ c :> {}),log |-> {},ans |-> {},num |-> (a :> 1 @@ b :> 2 @@ c :> 3),start |-> <<[ok |-> TRUE, refs |-> {}], [ok |-> FALSE, refs |-> {}], [ok |-> FALSE, refs |-> {}]>>,gs |-> (a :> "lead" @@ b :> "files" @@ c :> "files"),fs |-> (a :> "idle" @@ b :> "idle" @@ c :> "idle"),seen |-> (a :> {} @@ b :> {} @@ c :> {}),hold |-> 3,fcur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),w |-> 0,up |-> (a :> TRUE @@ b :> TRUE @@ c :> TRUE),who |-> <<a, b, c>>]),
    ([over |-> FALSE,cur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 1] @@ c :> [refs |-> {}, n |-> 1]),wait |-> (a :> {} @@ b :> {} @@ c :> {}),log |-> {},ans |-> {},num |-> (a :> 1 @@ b :> 2 @@ c :> 3),start |-> <<[ok |-> TRUE, refs |-> {}], [ok |-> FALSE, refs |-> {}], [ok |-> FALSE, refs |-> {}]>>,gs |-> (a :> "lead" @@ b :> "files" @@ c :> "begin"),fs |-> (a :> "idle" @@ b :> "idle" @@ c :> "idle"),seen |-> (a :> {} @@ b :> {} @@ c :> {}),hold |-> 3,fcur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),w |-> 0,up |-> (a :> TRUE @@ b :> TRUE @@ c :> TRUE),who |-> <<a, b, c>>]),
    ([over |-> FALSE,cur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 1] @@ c :> [refs |-> {}, n |-> 1]),wait |-> (a :> {[w |-> 1, n |-> 1]} @@ b :> {} @@ c :> {}),log |-> {[w |-> 1, n |-> 1]},ans |-> {},num |-> (a :> 1 @@ b :> 2 @@ c :> 3),start |-> <<[ok |-> TRUE, refs |-> {}], [ok |-> FALSE, refs |-> {}], [ok |-> FALSE, refs |-> {}]>>,gs |-> (a :> "lead" @@ b :> "files" @@ c :> "begin"),fs |-> (a :> "idle" @@ b :> "idle" @@ c :> "idle"),seen |-> (a :> {} @@ b :> {} @@ c :> {}),hold |-> 3,fcur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),w |-> 1,up |-> (a :> TRUE @@ b :> TRUE @@ c :> TRUE),who |-> <<a, b, c>>]),
    ([over |-> FALSE,cur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {[w |-> 1, n |-> 1]}, n |-> 1] @@ c :> [refs |-> {}, n |-> 1]),wait |-> (a :> {[w |-> 1, n |-> 1]} @@ b :> {} @@ c :> {}),log |-> {[w |-> 1, n |-> 1]},ans |-> {},num |-> (a :> 1 @@ b :> 2 @@ c :> 3),start |-> <<[ok |-> TRUE, refs |-> {}], [ok |-> FALSE, refs |-> {}], [ok |-> FALSE, refs |-> {}]>>,gs |-> (a :> "lead" @@ b :> "begin" @@ c :> "begin"),fs |-> (a :> "idle" @@ b :> "idle" @@ c :> "idle"),seen |-> (a :> {} @@ b :> {} @@ c :> {}),hold |-> 3,fcur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),w |-> 1,up |-> (a :> TRUE @@ b :> TRUE @@ c :> TRUE),who |-> <<a, b, c>>]),
    ([over |-> FALSE,cur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {[w |-> 1, n |-> 1]}, n |-> 1] @@ c :> [refs |-> {}, n |-> 1]),wait |-> (a :> {[w |-> 1, n |-> 1]} @@ b :> {} @@ c :> {}),log |-> {[w |-> 1, n |-> 1]},ans |-> {},num |-> (a :> 1 @@ b :> 2 @@ c :> 3),start |-> <<[ok |-> TRUE, refs |-> {}], [ok |-> TRUE, refs |-> {[w |-> 1, n |-> 1]}], [ok |-> FALSE, refs |-> {}]>>,gs |-> (a :> "lead" @@ b :> "stand" @@ c :> "begin"),fs |-> (a :> "idle" @@ b :> "idle" @@ c :> "idle"),seen |-> (a :> {} @@ b :> {} @@ c :> {}),hold |-> 3,fcur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),w |-> 1,up |-> (a :> TRUE @@ b :> TRUE @@ c :> TRUE),who |-> <<a, b, c>>]),
    ([over |-> FALSE,cur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 1]),wait |-> (a :> {[w |-> 1, n |-> 1]} @@ b :> {} @@ c :> {}),log |-> {[w |-> 1, n |-> 1]},ans |-> {},num |-> (a :> 1 @@ b :> 2 @@ c :> 3),start |-> <<[ok |-> TRUE, refs |-> {}], [ok |-> TRUE, refs |-> {[w |-> 1, n |-> 1]}], [ok |-> FALSE, refs |-> {}]>>,gs |-> (a :> "lead" @@ b :> "lead" @@ c :> "begin"),fs |-> (a :> "idle" @@ b :> "idle" @@ c :> "idle"),seen |-> (a :> {} @@ b :> {[w |-> 1, n |-> 1]} @@ c :> {}),hold |-> 3,fcur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),w |-> 1,up |-> (a :> TRUE @@ b :> TRUE @@ c :> TRUE),who |-> <<a, b, c>>]),
    ([over |-> FALSE,cur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 1]),wait |-> (a :> {[w |-> 1, n |-> 1]} @@ b :> {[w |-> 2, n |-> 2]} @@ c :> {}),log |-> {[w |-> 1, n |-> 1], [w |-> 2, n |-> 2]},ans |-> {},num |-> (a :> 1 @@ b :> 2 @@ c :> 3),start |-> <<[ok |-> TRUE, refs |-> {}], [ok |-> TRUE, refs |-> {[w |-> 1, n |-> 1]}], [ok |-> FALSE, refs |-> {}]>>,gs |-> (a :> "lead" @@ b :> "lead" @@ c :> "begin"),fs |-> (a :> "idle" @@ b :> "idle" @@ c :> "idle"),seen |-> (a :> {} @@ b :> {[w |-> 1, n |-> 1]} @@ c :> {}),hold |-> 3,fcur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),w |-> 2,up |-> (a :> TRUE @@ b :> TRUE @@ c :> TRUE),who |-> <<a, b, c>>]),
    ([over |-> FALSE,cur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 1]),wait |-> (a :> {[w |-> 1, n |-> 1]} @@ b :> {} @@ c :> {}),log |-> {[w |-> 1, n |-> 1], [w |-> 2, n |-> 2]},ans |-> {},num |-> (a :> 1 @@ b :> 0 @@ c :> 3),start |-> <<[ok |-> TRUE, refs |-> {}], [ok |-> TRUE, refs |-> {[w |-> 1, n |-> 1]}], [ok |-> FALSE, refs |-> {}]>>,gs |-> (a :> "lead" @@ b :> "out" @@ c :> "begin"),fs |-> (a :> "idle" @@ b :> "idle" @@ c :> "idle"),seen |-> (a :> {} @@ b :> {[w |-> 1, n |-> 1]} @@ c :> {}),hold |-> 3,fcur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),w |-> 2,up |-> (a :> TRUE @@ b :> TRUE @@ c :> TRUE),who |-> <<a, b, c>>]),
    ([over |-> FALSE,cur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 1]),wait |-> (a :> {[w |-> 1, n |-> 1]} @@ b :> {} @@ c :> {}),log |-> {[w |-> 1, n |-> 1], [w |-> 2, n |-> 2]},ans |-> {},num |-> (a :> 1 @@ b :> 0 @@ c :> 3),start |-> <<[ok |-> TRUE, refs |-> {}], [ok |-> TRUE, refs |-> {[w |-> 1, n |-> 1]}], [ok |-> TRUE, refs |-> {}]>>,gs |-> (a :> "lead" @@ b :> "out" @@ c :> "stand"),fs |-> (a :> "idle" @@ b :> "idle" @@ c :> "idle"),seen |-> (a :> {} @@ b :> {[w |-> 1, n |-> 1]} @@ c :> {}),hold |-> 3,fcur |-> (a :> [refs |-> {}, n |-> 0] @@ b :> [refs |-> {}, n |-> 0] @@ c :> [refs |-> {}, n |-> 0]),w |-> 2,up |-> (a :> TRUE @@ b :> TRUE @@ c :> TRUE),who |-> <<a, b, c>>])
    >>
----


=============================================================================

---- MODULE Follow_TEConstants ----
EXTENDS Follow

CONSTANTS a, b, c

=============================================================================

---- CONFIG Follow_TTrace_1798746740 ----
CONSTANTS
    P = { a , b , c }
    MaxH = 3
    MaxW = 3
    Off = { "stand" }
    c = c
    a = a
    b = b

INVARIANT
    _inv

CHECK_DEADLOCK
    \* CHECK_DEADLOCK off because of PROPERTY or INVARIANT above.
    FALSE

INIT
    _init

NEXT
    _next

CONSTANT
    _TETrace <- _trace

ALIAS
    _expression
=============================================================================
\* Generated on Thu Dec 31 19:52:22 UTC 2026