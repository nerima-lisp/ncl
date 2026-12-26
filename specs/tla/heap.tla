------------------------------ MODULE heap ------------------------------
EXTENDS Naturals, FiniteSets, TLC

(* Collection assumes the separate STW handshake has stopped mutators. *)
(* A slot represents an initialized, zero-backed allocation, not a byte. *)
(* Unreferenced pages can be reclaimed and reissued after collection. *)
(* Movement and large objects are outside this model. Each thread requests *)
(* the slow-path gate at most twice. *)

CONSTANTS Threads, Pages, PageSize, Faults

ASSUME /\ Threads # {} /\ Pages # {} /\ PageSize \in Nat \ {0}
       /\ Faults \subseteq {"overlap", "unlogged", "nonotify"}

Kinds == {"cons", "header"}
NoThread == 0
NoPage == 0
Offsets == 0..(PageSize - 1)
Addresses == Pages \X Offsets
Symmetry ==
  { [x \in Threads \cup Pages |-> IF x \in Threads THEN ts[x] ELSE ps[x]] :
    ts \in Permutations(Threads), ps \in Permutations(Pages) }

VARIABLES gate, generation, state, requests, seen, tlab, bump, limit, owner,
          usedPages, allocated, initialized, logged, registered, visible,
          debt, epoch, phase, scanned, traceVisible, debtViolation

vars == <<gate, generation, state, requests, seen, tlab, bump, limit, owner,
          usedPages, allocated, initialized, logged, registered, visible,
          debt, epoch, phase, scanned, traceVisible, debtViolation>>

protocolVars == <<gate, generation, state, requests, seen, tlab, bump, limit,
                  owner, usedPages, allocated, initialized, logged, registered,
                  visible, debt, epoch, phase, scanned, traceVisible>>

EmptyTLAB == [t \in Threads |-> [k \in Kinds |-> NoPage]]
ZeroBounds == [t \in Threads |-> [k \in Kinds |-> 0]]

Init ==
  /\ gate = NoThread /\ generation = 0
  /\ state = [t \in Threads |-> "idle"]
  /\ requests = [t \in Threads |-> 0]
  /\ seen = [t \in Threads |-> 0]
  /\ tlab = EmptyTLAB /\ bump = ZeroBounds /\ limit = ZeroBounds
  /\ owner = [p \in Pages |-> NoThread] /\ usedPages = {}
  /\ allocated = {} /\ initialized = {} /\ logged = {} /\ registered = {}
  /\ visible = {} /\ scanned = {} /\ traceVisible = {}
  /\ debt = [t \in Threads |-> 0]
  /\ debtViolation = FALSE
  /\ epoch = 0 /\ phase = "running"

Request(t) ==
  /\ phase = "running" /\ state[t] \in {"idle", "done"} /\ requests[t] < 2
  /\ state' = [state EXCEPT ![t] = "trying"]
  /\ requests' = [requests EXCEPT ![t] = @ + 1]
  /\ seen' = [seen EXCEPT ![t] = generation]
  /\ UNCHANGED <<gate, generation, tlab, bump, limit, owner, usedPages,
                 allocated, initialized, logged, registered, visible, debt,
                 epoch, phase, scanned, traceVisible>>

Acquire(t) ==
  /\ phase = "running" /\ state[t] = "trying" /\ gate = NoThread
  /\ gate' = t /\ state' = [state EXCEPT ![t] = "holding"]
  /\ UNCHANGED <<generation, requests, seen, tlab, bump, limit, owner, usedPages,
                 allocated, initialized, logged, registered, visible, debt,
                 epoch, phase, scanned, traceVisible>>

Park(t) ==
  /\ phase = "running" /\ state[t] = "trying" /\ gate # NoThread
  /\ state' = [state EXCEPT ![t] = "waiting"]
  /\ seen' = [seen EXCEPT ![t] = generation]
  /\ UNCHANGED <<gate, generation, requests, tlab, bump, limit, owner, usedPages,
                 allocated, initialized, logged, registered, visible, debt,
                 epoch, phase, scanned, traceVisible>>

Wake(t) ==
  /\ phase = "running" /\ state[t] = "waiting" /\ seen[t] # generation
  /\ state' = [state EXCEPT ![t] = "trying"]
  /\ UNCHANGED <<gate, generation, requests, seen, tlab, bump, limit, owner, usedPages,
                 allocated, initialized, logged, registered, visible, debt,
                 epoch, phase, scanned, traceVisible>>

Refill(t, k, p) ==
  /\ phase = "running" /\ gate = t
  /\ (tlab[t][k] = NoPage \/ bump[t][k] = limit[t][k])
  /\ (p \notin usedPages \/ ("overlap" \in Faults /\ owner[p] \notin {NoThread, t}))
  /\ tlab' = [tlab EXCEPT ![t][k] = p]
  /\ bump' = [bump EXCEPT ![t][k] = 0]
  /\ limit' = [limit EXCEPT ![t][k] = PageSize]
  /\ owner' = [q \in Pages |->
                 IF q = p THEN t
                 ELSE IF q = tlab[t][k] /\ owner[q] = t THEN NoThread
                 ELSE owner[q]]
  /\ usedPages' = usedPages \cup {p}
  /\ UNCHANGED <<gate, generation, state, requests, seen, allocated, initialized,
                 logged, registered, visible, debt, epoch, phase, scanned,
                 traceVisible>>

Allocate(t, k) ==
  /\ phase = "running" /\ state[t] \notin {"trying", "waiting"}
  /\ tlab[t][k] # NoPage
  /\ bump[t][k] < limit[t][k]
  /\ LET a == <<tlab[t][k], bump[t][k]>> IN
       /\ allocated' = allocated \cup {a}
       /\ initialized' = initialized \cup {a}
       /\ logged' = IF "unlogged" \in Faults THEN logged ELSE logged \cup {a}
       /\ visible' = visible \cup {a}
  /\ bump' = [bump EXCEPT ![t][k] = @ + 1]
  /\ debt' = [debt EXCEPT ![t] = @ + 1]
  /\ UNCHANGED <<gate, generation, state, requests, seen, tlab, limit, owner,
                 usedPages, registered, epoch, phase, scanned, traceVisible>>

Release(t) ==
  /\ phase = "running" /\ gate = t
  /\ gate' = NoThread
  /\ generation' = IF "nonotify" \in Faults THEN generation ELSE generation + 1
  /\ state' = [state EXCEPT ![t] = "done"]
  /\ UNCHANGED <<requests, seen, tlab, bump, limit, owner, usedPages, allocated,
                 initialized, logged, registered, visible, debt, epoch, phase,
                 scanned, traceVisible>>

BeginCollection(t) ==
  /\ phase = "running" /\ gate = t /\ epoch = 0
  /\ phase' = "flush"
  /\ UNCHANGED <<gate, generation, state, requests, seen, tlab, bump, limit, owner,
                 usedPages, allocated, initialized, logged, registered,
                 visible, debt, epoch, scanned, traceVisible>>

Flush ==
  /\ phase = "flush"
  /\ registered' = registered \cup logged /\ logged' = {} /\ phase' = "trace"
  /\ epoch' = epoch + 1
  /\ tlab' = EmptyTLAB /\ bump' = ZeroBounds /\ limit' = ZeroBounds
  /\ owner' = [p \in Pages |-> NoThread]
  /\ UNCHANGED <<gate, generation, state, requests, seen, usedPages, allocated,
                 initialized, visible, debt, scanned, traceVisible>>

Trace ==
  /\ phase = "trace"
  /\ scanned' = registered /\ traceVisible' = visible /\ phase' = "reclaim"
  /\ UNCHANGED <<gate, generation, state, requests, seen, tlab, bump, limit, owner,
                 usedPages, allocated, initialized, logged, registered,
                 visible, debt, epoch>>

DropReference(a) ==
  /\ phase = "running" /\ a \in visible
  /\ visible' = visible \ {a}
  /\ UNCHANGED <<gate, generation, state, requests, seen, tlab, bump, limit,
                 owner, usedPages, allocated, initialized, logged, registered,
                 debt, epoch, phase, scanned, traceVisible>>

Reclaim ==
  /\ phase = "reclaim"
  /\ LET livePages == {a[1] : a \in visible}
         reclaimed == usedPages \ livePages
         reclaimedAddresses == reclaimed \X Offsets
     IN /\ usedPages' = usedPages \ reclaimed
        /\ allocated' = allocated \ reclaimedAddresses
        /\ initialized' = initialized \ reclaimedAddresses
        /\ logged' = logged \ reclaimedAddresses
        /\ registered' = registered \ reclaimedAddresses
  /\ scanned' = {} /\ traceVisible' = {} /\ phase' = "reset"
  /\ UNCHANGED <<gate, generation, state, requests, seen, tlab, bump, limit,
                 owner, visible, debt, epoch>>

ResetDebt ==
  /\ phase = "reset"
  /\ debt' = [t \in Threads |-> 0] /\ phase' = "running"
  /\ UNCHANGED <<gate, generation, state, requests, seen, tlab, bump, limit, owner,
                 usedPages, allocated, initialized, logged, registered,
                 visible, epoch, scanned, traceVisible>>

NextAction ==
  \/ \E t \in Threads : Request(t) \/ Acquire(t) \/ Park(t) \/ Wake(t)
                        \/ Release(t) \/ BeginCollection(t)
  \/ \E t \in Threads, k \in Kinds, p \in Pages : Refill(t, k, p)
  \/ \E t \in Threads, k \in Kinds : Allocate(t, k)
  \/ \E a \in Addresses : DropReference(a)
  \/ Flush \/ Trace \/ Reclaim \/ ResetDebt

Next ==
  /\ NextAction
  /\ debtViolation' = debtViolation \/
       (phase = "running" /\ \E t \in Threads : debt'[t] < debt[t])

SafetySpec == Init /\ [][Next]_vars

CommonFairness ==
  /\ (\A t \in Threads : WF_protocolVars(Park(t)) /\ WF_protocolVars(Wake(t))
                          /\ WF_protocolVars(Release(t)))
  /\ WF_protocolVars(Flush) /\ WF_protocolVars(Trace)
  /\ WF_protocolVars(Reclaim) /\ WF_protocolVars(ResetDebt)

WeakSpec == Init /\ [][Next]_vars /\ CommonFairness
            /\ (\A t \in Threads : WF_protocolVars(Acquire(t)))

TypeOK ==
  /\ gate \in Threads \cup {NoThread}
  /\ state \in [Threads -> {"idle", "trying", "waiting", "holding", "done"}]
  /\ requests \in [Threads -> 0..2]
  /\ generation \in Nat /\ seen \in [Threads -> Nat]
  /\ tlab \in [Threads -> [Kinds -> Pages \cup {NoPage}]]
  /\ bump \in [Threads -> [Kinds -> 0..PageSize]]
  /\ limit \in [Threads -> [Kinds -> 0..PageSize]]
  /\ owner \in [Pages -> Threads \cup {NoThread}]
  /\ usedPages \subseteq Pages /\ debt \in [Threads -> Nat]
  /\ allocated \subseteq Addresses /\ initialized \subseteq allocated
  /\ logged \subseteq allocated /\ registered \subseteq allocated
  /\ visible \subseteq allocated /\ scanned \subseteq registered
  /\ traceVisible \subseteq allocated /\ epoch \in 0..1
  /\ phase \in {"running", "flush", "trace", "reclaim", "reset"}
  /\ debtViolation \in BOOLEAN

DisjointTLABs ==
  \A t, u \in Threads, k, j \in Kinds :
    (t # u \/ k # j) /\ tlab[t][k] # NoPage /\ tlab[u][j] # NoPage
      => tlab[t][k] # tlab[u][j]
Bounds == \A t \in Threads, k \in Kinds : bump[t][k] <= limit[t][k]
InitializedScan == scanned \subseteq initialized
PublishedBeforeTrace == traceVisible \subseteq registered
GateExclusive == \A t \in Threads : (state[t] = "holding") <=> (gate = t)
DebtResetOnlySTW == ~debtViolation
WaitEventuallyAcquires ==
  \A t \in Threads : (state[t] \in {"trying", "waiting"}) ~> (state[t] = "holding")
=============================================================================
