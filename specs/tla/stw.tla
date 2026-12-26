------------------------------- MODULE stw -------------------------------
EXTENDS Naturals, FiniteSets, TLC

CONSTANTS Threads, MaxEpoch, NoThread, RootVersions, NoQuorum, LegacyRequest
ASSUME /\ IsFiniteSet(Threads) /\ Cardinality(Threads) = 3
       /\ MaxEpoch = 3 /\ NoThread \notin Threads
       /\ IsFiniteSet(RootVersions) /\ RootVersions # {}
       /\ NoQuorum \in BOOLEAN /\ LegacyRequest \in BOOLEAN

VARIABLE v
vars == <<v>>

States == {"Running", "PollRequested", "Published", "Collecting",
           "Safe", "Collector", "Parked"}
ThreadSymmetry == Permutations(Threads)
LispThreads == {t \in v.threads : v.native[t] = "Lisp"}
NativeThreads == {t \in v.threads : v.native[t] = "Native"}
GateLisp == {t \in v.gateParked : v.native[t] = "Lisp"}

Init ==
  /\ v = [requested |-> FALSE, epoch |-> 0, threads |-> Threads,
           parked |-> {}, gateParked |-> {}, gate |-> NoThread,
           collector |-> NoThread, collecting |-> FALSE,
           state |-> [t \in Threads |-> "Running"],
           native |-> [t \in Threads |-> "Lisp"],
           poll |-> [t \in Threads |-> 0],
           threadEpoch |-> [t \in Threads |-> 0],
           roots |-> [t \in Threads |-> {}],
           entryRoots |-> [t \in Threads |-> {}],
           published |-> [t \in Threads |-> {}],
           readRoots |-> [t \in Threads |-> {}],
           readDone |-> {}, reading |-> NoThread, writing |-> {},
           waitingNative |-> {}, registrationViolation |-> FALSE]

TypeOK ==
  /\ v.requested \in BOOLEAN /\ v.epoch \in 0..MaxEpoch
  /\ v.threads \subseteq Threads /\ v.parked \subseteq Threads
  /\ v.gateParked \subseteq Threads /\ v.gate \in Threads \cup {NoThread}
  /\ v.collector \in Threads \cup {NoThread} /\ v.collecting \in BOOLEAN
  /\ v.state \in [Threads -> States] /\ v.native \in [Threads -> {"Lisp", "Native"}]
  /\ v.poll \in [Threads -> 0..1] /\ v.threadEpoch \in [Threads -> 0..MaxEpoch]
  /\ v.roots \in [Threads -> SUBSET RootVersions]
  /\ v.entryRoots \in [Threads -> SUBSET RootVersions]
  /\ v.published \in [Threads -> SUBSET RootVersions]
  /\ v.readRoots \in [Threads -> SUBSET RootVersions]
  /\ v.readDone \subseteq Threads /\ v.reading \in Threads \cup {NoThread}
  /\ v.writing \subseteq Threads /\ v.waitingNative \subseteq Threads

\* Gate acquisition and waiting: heap/allocation.rs acquire_slow_path_gate,
\* park_gate_waiter, unpark_gate_waiter. The gate serializes collectors.
Acquire(t) ==
  /\ v.writing = {}
  /\ t \in v.threads /\ v.gate = NoThread
  /\ v.state[t] \in {"Running", "PollRequested", "Safe", "Parked"}
  /\ v' = [v EXCEPT !.gate = t, !.gateParked = @ \ {t},
                    !.parked = @ \ {t},
                    !.state[t] = IF v.native[t] = "Native" THEN "Safe"
                                  ELSE IF v.poll[t] = 1 THEN "PollRequested" ELSE "Running"]

GateWait(t) ==
  /\ v.writing = {}
  /\ t \in v.threads /\ v.gate # NoThread /\ t # v.gate
  /\ t \notin v.gateParked /\ v.state[t] \in {"Running", "PollRequested", "Safe"}
  /\ v' = [v EXCEPT !.gateParked = @ \cup {t},
                    !.parked = IF v.native[t] = "Lisp" THEN @ \cup {t} ELSE @,
                    !.state[t] = IF v.native[t] = "Lisp" THEN "Parked" ELSE @]

StartCollector(t) ==
  /\ v.writing = {}
  /\ v.gate = t /\ v.collector = NoThread
  /\ v' = [v EXCEPT !.collector = t, !.state[t] = "Collector"]

\* request_epoch: the bound stops new epochs rather than wrapping.
Request ==
  /\ v.writing = {}
  /\ ~v.requested /\ v.epoch < MaxEpoch /\ v.collector # NoThread
  /\ v' = [v EXCEPT !.requested = TRUE, !.epoch = @ + 1,
                    !.parked = GateLisp]

JoinCollector ==
  /\ v.writing = {}
  /\ v.requested /\ v.collector # NoThread
  /\ v.native[v.collector] = "Lisp" /\ v.collector \notin v.parked
  /\ v' = [v EXCEPT !.parked = @ \cup {v.collector}]

\* poll_thread publishes and waits; it rejoins a later epoch after wakeup.
Poll(t) ==
  /\ v.writing = {}
  /\ t \in LispThreads /\ t # v.collector /\ t \notin v.gateParked
  /\ v.state[t] \in {"Running", "PollRequested", "Published"}
  /\ v.requested /\ t \notin v.parked
  /\ v' = [v EXCEPT !.state[t] = "Published", !.parked = @ \cup {t},
                    !.threadEpoch[t] = v.epoch, !.poll[t] = 0]

Resume(t) ==
  /\ v.writing = {}
  /\ ~v.requested /\ t \in LispThreads /\ t # v.collector
  /\ v.state[t] = "Published" /\ t \notin v.gateParked
  /\ v' = [v EXCEPT !.state[t] = "Running", !.poll[t] = 0]

\* begin_collection compares counts, deliberately not set inclusion.
Begin ==
  /\ v.writing = {}
  /\ v.requested /\ v.collector # NoThread /\ ~v.collecting
  /\ (v.native[v.collector] = "Native" \/ v.collector \in v.parked)
  /\ (NoQuorum \/ Cardinality(v.parked) >= Cardinality(LispThreads))
  /\ v' = [v EXCEPT !.collecting = TRUE, !.state[v.collector] = "Collecting",
                    !.readDone = {}, !.reading = NoThread]

\* snapshot_roots reads Thread fields under the heap lock, not the STW lock.
ReadStart(t) ==
  /\ v.collecting /\ t \in NativeThreads /\ t \notin v.readDone
  /\ v.reading = NoThread
  /\ v' = [v EXCEPT !.reading = t]

ReadFinish ==
  /\ v.reading # NoThread
  /\ v' = [v EXCEPT !.readRoots[v.reading] = v.published[v.reading],
                    !.readDone = @ \cup {v.reading}, !.reading = NoThread]

\* leave_native republishes stack/register fields while requested, before waiting.
NativeWriteStart(t) ==
  /\ v.writing = {}
  /\ t \in NativeThreads /\ v.requested /\ t \notin v.waitingNative
  /\ t # v.collector
  /\ v' = [v EXCEPT !.writing = @ \cup {t}, !.waitingNative = @ \cup {t}]

NativeWriteFinish(t) ==
  /\ t \in v.writing
  /\ v' = [v EXCEPT !.published[t] = v.entryRoots[t], !.writing = @ \ {t}]

End ==
  /\ v.writing = {}
  /\ v.collecting /\ v.reading = NoThread /\ NativeThreads \subseteq v.readDone
  /\ v' = [v EXCEPT !.requested = FALSE, !.collecting = FALSE,
                    !.parked = GateLisp,
                    !.state[v.collector] = IF v.native[v.collector] = "Native"
                      THEN "Safe" ELSE IF v.poll[v.collector] = 1
                      THEN "PollRequested" ELSE "Running",
                    !.collector = NoThread, !.gate = NoThread]

EnterNative(t) ==
  /\ v.writing = {}
  /\ ~v.requested /\ t \in LispThreads /\ t # v.gate
  /\ v.state[t] \in {"Running", "PollRequested"}
  /\ v' = [v EXCEPT !.native[t] = "Native", !.state[t] = "Safe",
                    !.entryRoots[t] = v.roots[t], !.published[t] = v.roots[t],
                    !.readDone = @ \ {t}]

LeaveNative(t) ==
  /\ v.writing = {}
  /\ ~v.requested /\ t \in NativeThreads /\ t \notin v.writing
  /\ t # v.gate /\ t \notin v.gateParked
  /\ v' = [v EXCEPT !.native[t] = "Lisp", !.state[t] = "Running",
                    !.waitingNative = @ \ {t}, !.readDone = @ \ {t}]

ChangeRoots(t, r) ==
  /\ ~v.requested /\ t \in LispThreads /\ t # v.gate
  /\ v.state[t] = "Running" /\ r \in RootVersions
  /\ v' = [v EXCEPT !.roots[t] = {r}]

LocalPollRequest(t) ==
  /\ t \in LispThreads /\ t # v.gate /\ v.state[t] = "Running"
  /\ v' = [v EXCEPT !.poll[t] = 1, !.state[t] = "PollRequested"]

\* The legacy fault makes a local poll request start a global epoch.
SafepointRequest(t) ==
  /\ (~LegacyRequest \/ v.writing = {})
  /\ t \in LispThreads /\ t # v.gate /\ v.state[t] = "Running"
  /\ (~LegacyRequest \/ v.requested \/ v.epoch < MaxEpoch)
  /\ v' = [v EXCEPT !.poll[t] = 1, !.state[t] = "PollRequested",
                    !.epoch = IF LegacyRequest /\ ~v.requested THEN @ + 1 ELSE @,
                    !.parked = IF LegacyRequest /\ ~v.requested THEN GateLisp ELSE @,
                    !.requested = v.requested \/ LegacyRequest]

Register(t) ==
  /\ v.writing = {}
  /\ t \in Threads \ v.threads /\ ~v.requested
  /\ v' = [v EXCEPT !.threads = @ \cup {t}, !.native[t] = "Lisp",
                    !.state[t] = "Running", !.poll[t] = 0, !.readDone = @ \ {t},
                    !.registrationViolation = @ \/ v.requested]

Unregister(t) ==
  /\ v.writing = {}
  /\ t \in v.threads /\ t # v.gate /\ t # v.collector
  /\ t \notin v.gateParked /\ t \notin v.writing /\ t # v.reading
  /\ v.state[t] \in {"Running", "PollRequested", "Safe"}
  /\ v' = [v EXCEPT !.threads = @ \ {t}, !.parked = @ \ {t},
                    !.waitingNative = @ \ {t}]

Next ==
  \/ \E t \in Threads : Acquire(t) \/ GateWait(t) \/ StartCollector(t)
       \/ Poll(t) \/ Resume(t) \/ EnterNative(t) \/ LeaveNative(t)
       \/ LocalPollRequest(t) \/ SafepointRequest(t) \/ Register(t) \/ Unregister(t)
       \/ NativeWriteStart(t) \/ NativeWriteFinish(t) \/ ReadStart(t)
       \/ (\E r \in RootVersions : ChangeRoots(t, r))
  \/ Request \/ JoinCollector \/ Begin \/ ReadFinish \/ End

Spec == Init /\ [][Next]_vars
  /\ WF_vars(Request) /\ WF_vars(JoinCollector) /\ WF_vars(Begin)
  /\ WF_vars(ReadFinish) /\ WF_vars(End)
  /\ \A t \in Threads : SF_vars(Acquire(t)) /\ WF_vars(StartCollector(t))
                            /\ WF_vars(Poll(t)) /\ WF_vars(ReadStart(t))
                            /\ WF_vars(NativeWriteFinish(t))

S1 == v.collecting =>
  /\ LispThreads \subseteq v.parked
  /\ \A t \in LispThreads : IF t = v.collector
       THEN v.state[t] \in {"Collector", "Collecting"}
       ELSE v.state[t] \in {"Published", "Parked"}
S2 == v.collecting => \A t \in LispThreads : v.state[t] # "Running"
S4 == /\ \A t \in NativeThreads : v.entryRoots[t] \subseteq v.published[t]
      /\ \A t \in (v.readDone \cap NativeThreads) :
           v.entryRoots[t] \subseteq v.readRoots[t]
S5 == ~v.registrationViolation
S6 == /\ v.collecting => v.collector \in v.threads
      /\ \A t \in Threads : v.state[t] \in {"Collector", "Collecting"} => t = v.collector
NoConcurrentSnapshotAccess == v.reading = NoThread \/ v.reading \notin v.writing
EpochMonotonic == [][v.epoch <= v'.epoch]_vars
NativeStays == [][\A t \in Threads :
  (v.collecting /\ v'.collecting /\ t \in v.threads /\ t \in v'.threads
   /\ v.native[t] = "Native") => v'.native[t] = "Native"]_vars
EventuallyReleased == v.requested ~> ~v.requested
=============================================================================
