---- MODULE SnapshotPrune ----
EXTENDS Naturals, FiniteSets

CONSTANTS Devices, MaxSeq, MaxSnapshots

VARIABLES folder, view, seq, vv, extra, holds, snapshots, pruning

vars == <<folder, view, seq, vv, extra, holds, snapshots, pruning>>

Seqs == 1..MaxSeq
Vectors == [Devices -> 0..MaxSeq]

Log(d, s) == [k |-> "log", d |-> d, s |-> s]
Snapshot(d, at, v, writes) == [k |-> "snapshot", d |-> d, at |-> at, vv |-> v, writes |-> writes]

Covered(v, d, s) == v[d] >= s

Dominates(v, other) == \A d \in Devices : v[d] >= other[d]

Top(from, taken) == CHOOSE t \in from..MaxSeq : (from + 1)..t \subseteq taken /\ (t + 1) \notin taken

MarkApplied(r, o, s) ==
  IF vv[r][o] >= s THEN <<vv[r][o], extra[r][o]>>
  ELSE LET top == Top(vv[r][o], extra[r][o] \cup {s})
       IN <<top, {x \in extra[r][o] \cup {s} : x > top}>>

RaiseApplied(r, o, s) ==
  IF s <= vv[r][o] THEN <<vv[r][o], extra[r][o]>>
  ELSE LET top == Top(s, {x \in extra[r][o] : x > s})
       IN <<top, {x \in extra[r][o] : x > top}>>

ApplyLog(r, o, s) ==
  LET next == MarkApplied(r, o, s)
  IN /\ vv' = [vv EXCEPT ![r][o] = next[1]]
     /\ extra' = [extra EXCEPT ![r][o] = next[2]]

ApplySnapshot(r, v) ==
  /\ vv' = [vv EXCEPT ![r] = [o \in Devices |-> RaiseApplied(r, o, v[o])[1]]]
  /\ extra' = [extra EXCEPT ![r] = [o \in Devices |-> RaiseApplied(r, o, v[o])[2]]]

RetiredBy(files, snapshot, kinds) ==
  {f \in files :
    /\ f # snapshot
    /\ IF f.k = "log" THEN Covered(snapshot.vv, f.d, f.s)
       ELSE kinds = "logsAndSnapshots" /\ Dominates(snapshot.vv, f.vv)}

OwnSnapshots(d) == {f \in view[d] : f.k = "snapshot" /\ f.d = d}

NewestOwn(d) == CHOOSE f \in OwnSnapshots(d) : \A g \in OwnSnapshots(d) : g.at <= f.at

Idle(d) == pruning[d] = {}

Init ==
  /\ folder = {}
  /\ view = [d \in Devices |-> {}]
  /\ seq = [d \in Devices |-> 0]
  /\ vv = [r \in Devices |-> [o \in Devices |-> 0]]
  /\ extra = [r \in Devices |-> [o \in Devices |-> {}]]
  /\ holds = [r \in Devices |-> {}]
  /\ snapshots = [d \in Devices |-> 0]
  /\ pruning = [d \in Devices |-> {}]

Publish(d) ==
  /\ Idle(d)
  /\ seq[d] < MaxSeq
  /\ LET log == Log(d, seq[d] + 1)
     IN /\ folder' = folder \cup {log}
        /\ view' = [view EXCEPT ![d] = @ \cup {log}]
        /\ seq' = [seq EXCEPT ![d] = @ + 1]
        /\ holds' = [holds EXCEPT ![d] = @ \cup {<<d, seq[d] + 1>>}]
        /\ ApplyLog(d, d, seq[d] + 1)
  /\ UNCHANGED <<snapshots, pruning>>

Read(d) ==
  /\ Idle(d)
  /\ \E f \in folder \ view[d] :
       /\ view' = [view EXCEPT ![d] = (@ \cap folder) \cup {f}]
       /\ IF f.k = "log" THEN ApplyLog(d, f.d, f.s) ELSE ApplySnapshot(d, f.vv)
       /\ holds' = [holds EXCEPT ![d] = @ \cup (IF f.k = "log" THEN {<<f.d, f.s>>} ELSE f.writes)]
  /\ UNCHANGED <<folder, seq, snapshots, pruning>>

WriteSnapshot(d) ==
  /\ Idle(d)
  /\ snapshots[d] < MaxSnapshots
  /\ LET snapshot == Snapshot(d, snapshots[d] + 1, vv[d], holds[d])
     IN /\ folder' = folder \cup {snapshot}
        /\ view' = [view EXCEPT ![d] = @ \cup {snapshot}]
        /\ pruning' = [pruning EXCEPT ![d] = {snapshot}]
  /\ snapshots' = [snapshots EXCEPT ![d] = @ + 1]
  /\ UNCHANGED <<seq, vv, extra, holds>>

PruneAfterSnapshot(d) ==
  /\ pruning[d] # {}
  /\ LET retired == RetiredBy(view[d], CHOOSE s \in pruning[d] : TRUE, "logsAndSnapshots")
     IN /\ folder' = folder \ retired
        /\ view' = [view EXCEPT ![d] = @ \ retired]
  /\ pruning' = [pruning EXCEPT ![d] = {}]
  /\ UNCHANGED <<seq, vv, extra, holds, snapshots>>

PruneIdle(d) ==
  /\ Idle(d)
  /\ OwnSnapshots(d) # {}
  /\ LET retired == RetiredBy(view[d], NewestOwn(d), "logs")
     IN /\ retired # {}
        /\ folder' = folder \ retired
        /\ view' = [view EXCEPT ![d] = @ \ retired]
  /\ UNCHANGED <<seq, vv, extra, holds, snapshots, pruning>>

Next ==
  \/ \E d \in Devices :
       \/ Publish(d)
       \/ WriteSnapshot(d)
       \/ PruneAfterSnapshot(d)
       \/ PruneIdle(d)
       \/ Read(d)

Spec == Init /\ [][Next]_vars

TypeOK ==
  /\ seq \in [Devices -> 0..MaxSeq]
  /\ vv \in [Devices -> Vectors]
  /\ extra \in [Devices -> [Devices -> SUBSET Seqs]]
  /\ \A r, o \in Devices : vv[r][o] <= seq[o] /\ \A x \in extra[r][o] : vv[r][o] + 1 < x /\ x <= seq[o]

VectorsHonest ==
  \A r, o \in Devices : \A s \in 1..vv[r][o] : <<o, s>> \in holds[r]

Recoverable ==
  \A d \in Devices : \A s \in 1..seq[d] :
    \/ Log(d, s) \in folder
    \/ \E f \in folder : f.k = "snapshot" /\ <<d, s>> \in f.writes
====
