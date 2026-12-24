---------------------------- MODULE code_retire ----------------------------
(***************************************************************************)
(* Retirement of published native code by the heap collector.               *)
(*                                                                         *)
(* A module publishes two functions: a top-level entry and one nested      *)
(* function that the entry reaches through a raw address in its constants. *)
(* The machine code of a function lives as long as its heap CODE object.   *)
(* A collection that can prove a CODE object dead removes the code from    *)
(* every table and returns an arena once no code is left in it.            *)
(*                                                                         *)
(* A collection can prove death only when it is full and has scanned every *)
(* thread's stack.  Any other collection keeps every managed CODE object   *)
(* as a root.                                                              *)
(*                                                                         *)
(* Page permissions are those a thread sees while it runs or writes the    *)
(* extent; a per-thread write window over one mapping is not modelled.     *)
(*                                                                         *)
(* Faults names deliberate protocol defects.  It is empty in the checked   *)
(* protocol; the modules in negative/ each enable one.                     *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets, TLC

CONSTANTS
    Threads,
    MaxModule,          \* modules compiled in one behaviour
    MaxArena,
    ExtentsPerArena,
    MaxDepth,           \* frames per stack
    MaxHeld,            \* function objects held by the heap at once
    Faults

FaultNames ==
    { "no_pc_roots", "exact_return_pc", "no_siblings", "release_only_skip",
      "minor_retire", "no_sync_after_native", "reuse_extent",
      "permanent_roots" }

ASSUME Faults \subseteq FaultNames

(* Sound for invariants only; a cfg with a PROPERTY must not use it. *)
ThreadSymmetry == Permutations(Threads)

VARIABLES
    nextModule,
    build,      \* thread -> [module, step] of its compilation
    addr,       \* code -> extent named by its entry address, kept after release
    content,    \* extent -> code whose CodePtr is alive there
    perm,       \* extent -> page permissions
    cursor,     \* arena -> extents reserved so far; 0 when unmapped
    active,     \* arena that serves small allocations, or 0
    registry,   \* codes with ACTIVE metadata
    managed,    \* codes handed to the heap
    retired,    \* codes out of every table whose CodePtr is not dropped yet
    codeObj,    \* codes whose CODE object is alive
    held,       \* codes of function objects held by function cells and closures
    weak,       \* code of a function object held only by a weak pointer, or 0
    stack,      \* thread -> sequence of [code, pc]; pc is the return address
    reg,        \* thread -> code of a function object in a register, or 0
    mode,       \* thread -> "lisp", "polled", "gate" or "native"
    stale,      \* thread -> extents it may have fetched before their release
    gc          \* [phase, by, full]

codeSpace == << addr, content, perm, cursor, active >>
tables    == << registry, managed, retired, codeObj >>
mutators  == << held, weak, stack, reg >>
vars == << nextModule, build, codeSpace, tables, mutators, mode, stale, gc >>

-----------------------------------------------------------------------------
Codes   == 1..(2 * MaxModule)
Arenas  == 1..MaxArena
Extents == 1..(MaxArena * ExtentsPerArena)

EntryOf(m)   == 2 * m - 1
NestedOf(m)  == 2 * m
ModuleOf(c)  == (c + 1) \div 2
IsEntry(c)   == c % 2 = 1
ArenaOf(e)   == ((e - 1) \div ExtentsPerArena) + 1
ExtentsIn(a) == { e \in Extents : ArenaOf(e) = a }

(* An extent covers the addresses 2e and 2e+1.  A return address is 2e+1, *)
(* or 2e+2 when the call is the last instruction; 2e+2 is also the entry  *)
(* address of the following extent.                                       *)
EntryPc(e)      == 2 * e
ReturnPcs(e)    == { 2 * e + 1, 2 * e + 2 }
ExtentAt(pc)    == pc \div 2
CalledFrom(pc)  == ExtentAt(pc - 1)

CodeAt(table, pc) == { c \in table : addr[c] = ExtentAt(pc) }

OwnersOfPc(pc) ==
    IF "no_pc_roots" \in Faults THEN {}
    ELSE IF "exact_return_pc" \in Faults THEN CodeAt(managed, pc)
    ELSE CodeAt(managed, pc) \cup CodeAt(managed, pc - 1)

Reach(S) ==
    IF "no_siblings" \in Faults THEN S
    ELSE S \cup { NestedOf(ModuleOf(c)) : c \in S }

FramePcs(t)   == { stack[t][i].pc : i \in DOMAIN stack[t] }
FrameCodes(t) == { stack[t][i].code : i \in DOMAIN stack[t] }

(* HeapRootedWord values of a compilation whose objects already exist. *)
BuildCodes(t) ==
    IF build[t].step >= 3
    THEN { EntryOf(build[t].module), NestedOf(build[t].module) }
    ELSE {}

StackRoots(t) == UNION { OwnersOfPc(pc) : pc \in FramePcs(t) } \cup ({reg[t]} \ {0})

StrongFrom(scanned) ==
    Reach(held \cup UNION { BuildCodes(t) : t \in Threads }
               \cup UNION { StackRoots(t) : t \in scanned })

(* What a program can still call, stated without the collector's tables. *)
Callable ==
    LET direct == held \cup ({weak} \ {0})
                  \cup UNION { FrameCodes(t) \cup ({reg[t]} \ {0}) : t \in Threads }
    IN direct \cup { NestedOf(ModuleOf(c)) : c \in direct }

Idle     == gc.phase = "idle"
Running(t) == mode[t] = "lisp" /\ gc.by # t

-----------------------------------------------------------------------------
Init ==
    /\ nextModule = 1
    /\ build    = [t \in Threads |-> [module |-> 0, step |-> 0]]
    /\ addr     = [c \in Codes |-> 0]
    /\ content  = [e \in Extents |-> 0]
    /\ perm     = [e \in Extents |-> {}]
    /\ cursor   = [a \in Arenas |-> 0]
    /\ active   = 0
    /\ registry = {} /\ managed = {} /\ retired = {} /\ codeObj = {}
    /\ held     = {} /\ weak = 0
    /\ stack    = [t \in Threads |-> << >>]
    /\ reg      = [t \in Threads |-> 0]
    /\ mode     = [t \in Threads |-> "lisp"]
    /\ stale    = [t \in Threads |-> {}]
    /\ gc       = [phase |-> "idle", by |-> 0, full |-> FALSE]

-----------------------------------------------------------------------------
(* Code space *)

FreeArenas == { a \in Arenas : cursor[a] = 0 }

(* The extent the next allocation gets, or {} for CapacityExceeded. *)
NextExtent ==
    IF "reuse_extent" \in Faults
       /\ \E e \in Extents : perm[e] # {} /\ content[e] = 0
    THEN { CHOOSE e \in Extents : perm[e] # {} /\ content[e] = 0 }
    ELSE IF active # 0 /\ cursor[active] < ExtentsPerArena
    THEN { (active - 1) * ExtentsPerArena + cursor[active] + 1 }
    ELSE { (a - 1) * ExtentsPerArena + 1 :
             a \in { x \in FreeArenas : \A y \in FreeArenas : x <= y } }

Allocate(c, e) ==
    LET a == ArenaOf(e) IN
    /\ addr' = [addr EXCEPT ![c] = e]
    /\ content' = [content EXCEPT ![e] = c]
    /\ perm' = [perm EXCEPT ![e] = @ \cup {"w"}]
    /\ cursor' = [cursor EXCEPT ![a] = IF perm[e] = {} THEN @ + 1 ELSE @]
    /\ active' = a

(* Dropping the last CodePtr of an arena unmaps it. *)
Drop(codes) ==
    LET kept  == [e \in Extents |-> IF content[e] \in codes THEN 0 ELSE content[e]]
        empty == { a \in Arenas : cursor[a] > 0 /\ \A e \in ExtentsIn(a) : kept[e] = 0 }
    IN
    /\ content' = kept
    /\ cursor' = [a \in Arenas |-> IF a \in empty THEN 0 ELSE cursor[a]]
    /\ perm' = [e \in Extents |-> IF ArenaOf(e) \in empty THEN {} ELSE perm[e]]
    /\ active' = IF active \in empty THEN 0 ELSE active
    /\ UNCHANGED addr

-----------------------------------------------------------------------------
(* Compilation.  Steps: 1 entry allocated, 2 nested allocated, 3 heap      *)
(* objects made and rooted, 4 published, 5 handed to the heap.             *)

StartCompile(t) ==
    /\ Running(t) /\ build[t].step = 0 /\ nextModule <= MaxModule
    /\ \E e \in NextExtent : Allocate(EntryOf(nextModule), e)
    /\ build' = [build EXCEPT ![t] = [module |-> nextModule, step |-> 1]]
    /\ nextModule' = nextModule + 1
    /\ UNCHANGED << tables, mutators, mode, stale, gc >>

AllocNested(t) ==
    /\ Running(t) /\ build[t].step = 1
    /\ \E e \in NextExtent : Allocate(NestedOf(build[t].module), e)
    /\ build' = [build EXCEPT ![t].step = 2]
    /\ UNCHANGED << nextModule, tables, mutators, mode, stale, gc >>

MakeObjects(t) ==
    /\ Running(t) /\ build[t].step = 2
    /\ build' = [build EXCEPT ![t].step = 3]
    /\ codeObj' = codeObj \cup BuildCodes(t)'
    /\ UNCHANGED << nextModule, codeSpace, registry, managed, retired,
                    mutators, mode, stale, gc >>

Publish(t) ==
    /\ Running(t) /\ build[t].step = 3
    /\ build' = [build EXCEPT ![t].step = 4]
    /\ registry' = registry \cup BuildCodes(t)
    /\ perm' = [e \in Extents |->
                  IF content[e] \in BuildCodes(t)
                  THEN {"x"} ELSE perm[e]]
    /\ UNCHANGED << nextModule, addr, content, cursor, active, managed, retired,
                    codeObj, mutators, mode, stale, gc >>

HandOver(t) ==
    /\ Running(t) /\ build[t].step = 4
    /\ build' = [build EXCEPT ![t].step = 5]
    /\ managed' = managed \cup BuildCodes(t)
    /\ UNCHANGED << nextModule, codeSpace, registry, retired, codeObj,
                    mutators, mode, stale, gc >>

FinishCompile(t) ==
    /\ Running(t) /\ build[t].step = 5 /\ reg[t] = 0
    /\ reg' = [reg EXCEPT ![t] = EntryOf(build[t].module)]
    /\ build' = [build EXCEPT ![t] = [module |-> 0, step |-> 0]]
    /\ UNCHANGED << nextModule, codeSpace, tables, held, weak, stack,
                    mode, stale, gc >>

AbandonCompile(t) ==
    /\ Running(t) /\ build[t].step \in 1..3
    /\ Drop({ EntryOf(build[t].module), NestedOf(build[t].module) })
    /\ codeObj' = codeObj \ BuildCodes(t)
    /\ build' = [build EXCEPT ![t] = [module |-> 0, step |-> 0]]
    /\ UNCHANGED << nextModule, registry, managed, retired, mutators,
                    mode, stale, gc >>

-----------------------------------------------------------------------------
(* Running Lisp code *)

Load(t) ==
    /\ Running(t) /\ reg[t] = 0
    /\ \E c \in held \cup ({weak} \ {0}) : reg' = [reg EXCEPT ![t] = c]
    /\ UNCHANGED << nextModule, build, codeSpace, tables, held, weak, stack,
                    mode, stale, gc >>

(* The entry address is read from the function object just before the      *)
(* branch; no safepoint lies between them.                                *)
Call(t) ==
    /\ Running(t) /\ reg[t] # 0 /\ Len(stack[t]) < MaxDepth
    /\ \E pc \in ReturnPcs(addr[reg[t]]) :
         stack' = [stack EXCEPT ![t] = Append(@, [code |-> reg[t], pc |-> pc])]
    /\ reg' = [reg EXCEPT ![t] = 0]
    /\ UNCHANGED << nextModule, build, codeSpace, tables, held, weak,
                    mode, stale, gc >>

Return(t) ==
    /\ Running(t) /\ stack[t] # << >>
    /\ stack' = [stack EXCEPT ![t] = SubSeq(@, 1, Len(@) - 1)]
    /\ UNCHANGED << nextModule, build, codeSpace, tables, held, weak, reg,
                    mode, stale, gc >>

(* The running entry makes a closure over the nested function, naming it  *)
(* by the raw address in its constants.                                   *)
MakeClosure(t) ==
    /\ Running(t) /\ reg[t] = 0 /\ stack[t] # << >>
    /\ LET c == stack[t][Len(stack[t])].code IN
         /\ IsEntry(c)
         /\ \E owner \in CodeAt(managed, EntryPc(addr[NestedOf(ModuleOf(c))])) :
              reg' = [reg EXCEPT ![t] = owner]
    /\ UNCHANGED << nextModule, build, codeSpace, tables, held, weak, stack,
                    mode, stale, gc >>

(* Storing replaces an older function object when the heap holds enough. *)
Store(t) ==
    /\ Running(t) /\ reg[t] # 0
    /\ \/ \E old \in SUBSET held :
            /\ Cardinality((held \ old) \cup {reg[t]}) <= MaxHeld
            /\ Cardinality(old) <= 1
            /\ held' = (held \ old) \cup {reg[t]}
            /\ UNCHANGED weak
       \/ weak' = reg[t] /\ UNCHANGED held
    /\ reg' = [reg EXCEPT ![t] = 0]
    /\ UNCHANGED << nextModule, build, codeSpace, tables, stack,
                    mode, stale, gc >>

Forget(t) ==
    /\ Running(t)
    /\ \/ reg[t] # 0 /\ reg' = [reg EXCEPT ![t] = 0] /\ UNCHANGED held
       \/ \E c \in held : held' = held \ {c} /\ UNCHANGED reg
    /\ UNCHANGED << nextModule, build, codeSpace, tables, weak, stack,
                    mode, stale, gc >>

-----------------------------------------------------------------------------
(* Leaving and re-entering Lisp.  Every return synchronizes the           *)
(* instruction stream when code was released since the last one.          *)

Synchronize(t) == stale' = [stale EXCEPT ![t] = {}]

EnterNative(t) ==
    /\ Running(t) /\ Idle
    /\ mode' = [mode EXCEPT ![t] = "native"]
    /\ UNCHANGED << nextModule, build, codeSpace, tables, mutators, stale, gc >>

LeaveNative(t) ==
    /\ mode[t] = "native" /\ Idle
    /\ mode' = [mode EXCEPT ![t] = "lisp"]
    /\ IF "no_sync_after_native" \in Faults THEN UNCHANGED stale ELSE Synchronize(t)
    /\ UNCHANGED << nextModule, build, codeSpace, tables, mutators, gc >>

Stop(t) ==
    /\ Running(t) /\ gc.phase = "stopping"
    /\ \E how \in {"polled", "gate"} : mode' = [mode EXCEPT ![t] = how]
    /\ UNCHANGED << nextModule, build, codeSpace, tables, mutators, stale, gc >>

Resume(t) ==
    /\ mode[t] \in {"polled", "gate"} /\ Idle
    /\ mode' = [mode EXCEPT ![t] = "lisp"]
    /\ Synchronize(t)
    /\ UNCHANGED << nextModule, build, codeSpace, tables, mutators, gc >>

-----------------------------------------------------------------------------
(* Collection *)

(* The collecting thread runs Lisp or waits inside its own native call. *)
StartCollection(t, full) ==
    /\ mode[t] \in {"lisp", "native"} /\ Idle
    /\ gc' = [phase |-> "stopping", by |-> t, full |-> full]
    /\ UNCHANGED << nextModule, build, codeSpace, tables, mutators, mode, stale >>

WorldStopped == \A t \in Threads \ {gc.by} : mode[t] # "lisp"

(* blind holds the threads whose stack interval is unknown. *)
Mark(blind) ==
    /\ gc.phase = "stopping" /\ WorldStopped
    /\ LET strong  == StrongFrom(Threads \ blind)
           proof   == /\ blind = {}
                      /\ gc.full
                      /\ "permanent_roots" \notin Faults
           dead    == managed \ strong
       IN
       \E swept \in
            IF proof THEN { dead }
            ELSE IF "release_only_skip" \in Faults /\ blind # {} THEN { dead }
            ELSE IF "minor_retire" \in Faults /\ blind = {} THEN SUBSET dead
            ELSE { {} } :
         LET out == IF "release_only_skip" \in Faults /\ blind # {}
                    THEN {} ELSE swept
         IN
         /\ codeObj'  = codeObj \ swept
         /\ managed'  = managed \ out
         /\ registry' = registry \ out
         /\ retired'  = out
         /\ weak' \in IF weak \in strong \/ ~gc.full THEN { weak } ELSE { 0 }
    /\ gc' = [gc EXCEPT !.phase = "release"]
    /\ UNCHANGED << nextModule, build, codeSpace, held, stack, reg, mode, stale >>

Release ==
    /\ gc.phase = "release"
    /\ Drop(retired)
    /\ retired' = {}
    /\ stale' = [t \in Threads |->
                   IF t = gc.by THEN {}
                   ELSE stale[t] \cup { addr[c] : c \in retired }]
    /\ gc' = [phase |-> "idle", by |-> 0, full |-> FALSE]
    /\ UNCHANGED << nextModule, build, registry, managed, codeObj,
                    mutators, mode >>

-----------------------------------------------------------------------------
Compile(t) ==
    \/ StartCompile(t) \/ AllocNested(t) \/ MakeObjects(t) \/ Publish(t)
    \/ HandOver(t) \/ FinishCompile(t) \/ AbandonCompile(t)

RunLisp(t) ==
    \/ Load(t) \/ Call(t) \/ Return(t) \/ MakeClosure(t) \/ Store(t) \/ Forget(t)

BlindSets == { {} } \cup { {t} : t \in Threads }

Next ==
    \/ \E t \in Threads :
         \/ Compile(t) \/ RunLisp(t)
         \/ EnterNative(t) \/ LeaveNative(t) \/ Stop(t) \/ Resume(t)
         \/ \E full \in BOOLEAN : StartCollection(t, full)
    \/ \E blind \in BlindSets : Mark(blind)
    \/ Release

(* Lisp threads keep polling, native calls return, and full collections    *)
(* that scan every stack keep happening.                                   *)
Fairness ==
    /\ \A t \in Threads :
         WF_vars(Stop(t)) /\ WF_vars(Resume(t)) /\ WF_vars(LeaveNative(t))
    /\ SF_vars(\E t \in Threads : StartCollection(t, TRUE))
    /\ SF_vars(gc.full /\ Mark({}))
    /\ WF_vars(\E blind \in BlindSets : Mark(blind))
    /\ WF_vars(Release)

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
TypeOK ==
    /\ nextModule \in 1..(MaxModule + 1)
    /\ build \in [Threads -> [module : 0..MaxModule, step : 0..5]]
    /\ addr \in [Codes -> 0..(MaxArena * ExtentsPerArena)]
    /\ content \in [Extents -> 0..(2 * MaxModule)]
    /\ perm \in [Extents -> SUBSET {"w", "x"}]
    /\ cursor \in [Arenas -> 0..ExtentsPerArena]
    /\ active \in 0..MaxArena
    /\ registry \subseteq Codes /\ managed \subseteq Codes
    /\ retired \subseteq Codes /\ codeObj \subseteq Codes
    /\ held \subseteq Codes /\ weak \in 0..(2 * MaxModule)
    /\ \A t \in Threads :
         /\ Len(stack[t]) <= MaxDepth
         /\ reg[t] \in 0..(2 * MaxModule)
         /\ mode[t] \in {"lisp", "polled", "gate", "native"}
         /\ stale[t] \subseteq Extents
    /\ gc.phase \in {"idle", "stopping", "release"}

(* No thread executes in, or returns to, released or rewritten code. *)
FramesStayMapped ==
    \A t \in Threads : \A i \in DOMAIN stack[t] :
        LET e == CalledFrom(stack[t][i].pc) IN
        content[e] = stack[t][i].code /\ perm[e] = {"x"}

(* Every return address on a stack resolves to the metadata of its code. *)
FramesHaveMetadata ==
    \A t \in Threads : \A i \in DOMAIN stack[t] :
        CodeAt(registry, stack[t][i].pc - 1) = { stack[t][i].code }

(* Code that a program can still call is complete. *)
CallableIsKept ==
    \A c \in Callable :
        /\ c \in managed /\ c \in registry /\ c \in codeObj
        /\ content[addr[c]] = c /\ perm[addr[c]] = {"x"}

WriteXorExecute == \A e \in Extents : ~({"w", "x"} \subseteq perm[e])

NoStaleFetch ==
    \A t \in Threads :
        mode[t] = "lisp" /\ stack[t] # << >> =>
            CalledFrom(stack[t][Len(stack[t])].pc) \notin stale[t]

(* No table names a released extent or a dead CODE object. *)
TablesAreExact ==
    /\ managed \subseteq registry
    /\ managed \subseteq codeObj
    /\ \A c \in registry : content[addr[c]] = c
    /\ registry \cap retired = {}

EmptyArenasAreReturned ==
    \A a \in Arenas : cursor[a] > 0 => \E e \in ExtentsIn(a) : content[e] # 0

(* Code whose compilation ended holds its extent only while the collector *)
(* can reach it.                                                           *)
Unreclaimed(c) ==
    /\ addr[c] # 0 /\ content[addr[c]] = c
    /\ \A t \in Threads : build[t].module # ModuleOf(c)
    /\ c \notin StrongFrom(Threads)

UnreachableIsReleased == \A c \in Codes : ~<>[]Unreclaimed(c)

=============================================================================
