# M1 file schema

A store allocates IDs across all its reviews. Each M1 note contains one text record and three image files. The [data schema](../stakeholders/2026-12-07-m1/background-and-data-schema.md) describes fields, units, image sizes and ownership.

```mermaid
flowchart LR
    S["Project store<br/>state.json tracks next_id"] -->|many notes| N["Note folder<br/>notes/NNNN/"]
    N -->|one| M["Text record<br/>note.md"]
    N -->|three| I["PNG images<br/>crop, context, viewport"]
```
