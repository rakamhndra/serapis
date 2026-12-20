# Research notes

One file per research question. Each file holds the evidence that changed a decision, with
links to the primary sources.

## Rules

1. Primary sources only. Official documentation, source files in the repository,
   specifications. A blog summary can serve as a pointer but cannot be the basis of a claim.
2. Mark what is not verified. If a claim cannot be traced to a source, write "not verified".
   Do not remove it and do not force it into the text.
3. State what was ruled out. Research that changes nothing is still useful when it closes off
   a possibility. Say so.
4. Decisions that come out of research go into an ADR, not into the research file. A research
   file can go stale; an ADR cannot.

## Index

| File | Question |
|---|---|
| [2026-12-01-prior-art.md](2026-12-01-prior-art.md) | What can be taken from the nine existing Android projects? |
| [2026-12-01-open-questions.md](2026-12-01-open-questions.md) | Answers to five open questions, with the quality of their evidence |
| [2026-12-20-post-alpha-reference-audit.md](2026-12-20-post-alpha-reference-audit.md) | What can Serapis reuse or learn from DSA, WSA-AOSP, and wsa-next after `v0.2.0-alpha`? |

## Research not yet done

| Topic | Why it matters |
|---|---|
| gfxstream performance on WHPX | decides whether Windows can be a v1 target; can only be answered by measurement |
| Input-to-frame latency | a number is only useful when measured against the same reference |
