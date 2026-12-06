# M1 review flow

The primary path below follows one saved note from an active review to agent resolution. The reviewer can cancel before saving or use Command+Return to keep the frozen frame. The [app flow](../stakeholders/2026-12-07-m1/app-flow.md) covers project switching, permission failures and unavailable page context.

```mermaid
flowchart LR
    R["Review active<br/>Agent, CLI or menu"] --> C["Capture display<br/>Hyper+A or Hyper+S"]
    C --> W["Write note<br/>Return saves"]
    W --> N["Open note<br/>Store text and images"]
    N --> F["Read and fix<br/>After user says done"]
    F --> S["Record resolution<br/>Summary in note.md"]
```
