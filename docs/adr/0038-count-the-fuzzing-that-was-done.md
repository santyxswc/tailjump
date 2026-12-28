---
status: accepted
date: 2026-12-28
---

# Count the processor time of the fuzzing that was done, and do not promise it

## Context and Problem Statement

Version 1.0 asks for 24 hours of processor time of fuzzing for each target without an open failure. The campaign of each week gave half an hour to each one in one process, so it would take almost a year. A job of GitHub ends after six hours. How is the time reached, and how does somebody know that it was?

## Decision Drivers

* A number in a document has to come from a run.
* What a campaign finds is where the next one starts.
* Nothing in the repository is written by the CI.

## Considered Options

1. One job for each target with several processes, and a ledger that adds up what each run measured
2. Write in the document that each target had 24 hours after a campaign by hand
3. A service of continuous fuzzing, such as OSS-Fuzz

## Decision Outcome

Chosen option: "One job for each target with several processes, and a ledger that adds up what each run measured".

* **The campaign** has twelve jobs, one for each target, each with four processes that share what they find. The length is an input, five and a half hours at most. The corpus of each target is in the cache.
* **The time** is what the kernel says that the fuzzing processes used, and not the length of the campaign times the number of processes. Compiling is not in it.
* **The ledger** is a line for each target and run: the date, the target, the seconds, the executions, whether it failed, the commit and the run. `fuzz/run.sh` writes it, and a last job adds it to the lines of the campaigns before. The table is in the summary of the run, and the lines are an artifact.
* A target that fails stops there, and its line says so. The time that it had before counts for the code of before, and the table shows the last failure next to the hours.

### Consequences

* Good, because the number can be looked up in the run that measured it.
* Bad, because an artifact is kept for 90 days. The campaign of each week copies the ledger, and if there is none for 90 days it starts again from zero.
* Bad, because the hours are of different commits. The ledger has the commit of each line, so the hours since a change can be added up too.
* Bad, because the cache can be emptied by GitHub when it is full. Then a campaign starts from the seeds, and the hours stay.

### Confirmation

The job `ledger` of `fuzz.yml`.

## Pros and Cons of the Options

### Write it by hand

* Good, because it is one line.
* Bad, because nobody can check it, and it is old after the next change.

### A service of continuous fuzzing

* Good, because it has far more processors, and never stops.
* Bad, because it takes projects that many others depend on, which this one is not today.
