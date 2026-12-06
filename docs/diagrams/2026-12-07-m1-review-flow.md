# M1 review flow

The primary path below follows one saved note from an active review to agent resolution. The reviewer can cancel before saving or use Command+Return to keep the frozen frame. The [app flow](../stakeholders/2026-12-07-m1/app-flow.md) covers project switching, permission failures and unavailable page context.

```mermaid
flowchart LR
    M["Start review from menu<br/>Inbox or chosen project"] --> R["Review active"]
    A["Start from agent or CLI"] --> R
    R -->|Hyper+A| C["Frame selection<br/>Click, drag, 1–3 or Space"]
    C --> W["Write note"]
    W -->|Resize or reselect| C
    R -->|Hyper+S · full display| W
    W -->|Return| N["Saved note<br/>Text and images"]
    N --> D["Show Notes in Finder<br/>Current or last review"]
    N --> F["Read and fix<br/>After user says done"]
    F --> S["Record resolution<br/>Summary in note.md"]
```
