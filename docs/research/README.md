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
| [2026-12-20-post-alpha-reference-audit.md](2026-12-20-post-alpha-reference-audit.md) | Historical and superseded: what could Serapis reuse or learn from DSA, WSA-AOSP, and wsa-next against the `v0.2.0-alpha` baseline? |
| [2026-12-29-scrcpy-identity-spike.md](2026-12-29-scrcpy-identity-spike.md) | How do ADB-scrcpy windows show only the real app name and icon, and where do real phone labels and icons come from? |
| [2026-12-29-headless-scanout-spike.md](2026-12-29-headless-scanout-spike.md) | Can crosvm scanout windows be hidden at startup and shown only when an app task attaches, without a crosvm change? |
| [2026-12-29-aosp-startup-tuning.md](2026-12-29-aosp-startup-tuning.md) | What bounded AOSP startup and service changes are defensible for v0.6.0-alpha? |
| [2026-12-29-winui3-reactor-spike.md](2026-12-29-winui3-reactor-spike.md) | Can windows-reactor 0.101 run as a self-contained WinUI 3 launcher on Windows 10 22H2? |

The 2026-12-20 post-alpha audit is historical research against the `v0.2.0-alpha` baseline; its recommendations have since shipped or been superseded, and its status note preserves the original record.

## Research not yet done

| Topic | Why it matters |
|---|---|
| gfxstream performance on WHPX | decides whether Windows can be a v1 target; can only be answered by measurement |
| Input-to-frame latency | a number is only useful when measured against the same reference |
