# ainotate stakeholder documents

The 7 December 2026 edition defines the first milestone, from opening a website review to resolving a captured note. Its six PDFs and their editable sources are the stakeholder baseline for M1. Product behavior and performance figures described as targets still require implementation evidence.

| Document | Stakeholder PDF | Editable source |
| --- | --- | --- |
| Product requirements | [Read PDF](2026-12-07-m1/product-requirements.pdf) | [Markdown](2026-12-07-m1/product-requirements.md) |
| Technical requirements | [Read PDF](2026-12-07-m1/technical-requirements.pdf) | [Markdown](2026-12-07-m1/technical-requirements.md) |
| App flow | [Read PDF](2026-12-07-m1/app-flow.pdf) | [Markdown](2026-12-07-m1/app-flow.md) |
| Design brief | [Read PDF](2026-12-07-m1/design-brief.pdf) | [Markdown](2026-12-07-m1/design-brief.md) |
| Background and data schema | [Read PDF](2026-12-07-m1/background-and-data-schema.pdf) | [Markdown](2026-12-07-m1/background-and-data-schema.md) |
| Implementation plan | [Read PDF](2026-12-07-m1/implementation-plan.pdf) | [Markdown](2026-12-07-m1/implementation-plan.md) |

The [design](../specs/2026-12-06-ainotate-design.md) describes the complete product. The [engineering plan](../plans/2026-12-07-ainotate-m1-core-loop.md) defines M1 and its acceptance checks. The [architecture diagrams](../diagrams/ainotate-architecture.md) show the full design. The [M1 review flow](../diagrams/2026-12-07-m1-review-flow.md) and [M1 file schema](../diagrams/2026-12-07-m1-note-storage.md) correspond to the diagrams in this edition.

## Assumptions and open questions

The baseline assumes the user’s Mac can sign the bundle with an Apple Development identity and run Google Chrome in a separate review profile. The M1 coordinate model assumes 100% page zoom with DevTools undocked or docked on the right. The open evidence questions are whether this build meets the latency and size budgets and whether Codex receives both inline images during an actual review. Absolute image paths provide the alternate handoff.
