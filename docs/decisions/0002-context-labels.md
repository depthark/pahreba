# 0002 Origin of data is tracked per context

**Decision.** Every piece of text has a label: integrity (`User`, `Tool`, `Foreign`) and
confidentiality (`Public`, `Private`, `Secret`). The label of a context is the join of everything in
it. It only gets worse; nothing clears it, not even an approval. All file contents and command output
are `Foreign`. A missing label counts as `Foreign` and `Secret`.

**Why.** CaMeL gives a stronger guarantee per value, but its planner never sees the data, and a
coding agent has to read code. Tracking per context is small enough to test completely. FIDES
reports a high cost for plain tracking on mail tasks, so we measure our own cost (criterion 3).

**Change it when** 0.3 adds mail: then quarantine reading and labels per value come back.
