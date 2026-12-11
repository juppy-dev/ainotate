# ainotate — Architecture diagrams

Companion to [docs/specs/2026-12-06-ainotate-design.md](../specs/2026-12-06-ainotate-design.md). Update these diagrams whenever the components, the review loop, or the note lifecycle change.

## Components

```mermaid
flowchart LR
  subgraph Agents
    CC[Claude Code]
    CX[Codex CLI]
  end

  subgraph Bundle["ainotate.app (one binary)"]
    MCP["ainotate mcp<br/>(stdio shim)"]
    CLI["ainotate review / install"]
    subgraph App["Menu-bar app (LaunchServices, owns Screen Recording)"]
      HK["Hotkeys<br/>Carbon RegisterEventHotKey"]
      CAP["Capture engine<br/>SCStream ring + SCScreenshotManager"]
      OVL["Overlay A<br/>freeze → frame → note"]
      RCC["Review Chrome controller<br/>DevTools client, rAF gate,<br/>animation log, context queries"]
      WK["Local page · WKWebView<br/>(opt-in for loopback URLs)"]
      STORE["Notes store"]
      WIN["Notes window B<br/>+ menu-bar dropdown"]
    end
  end

  CHR["Review Chrome<br/>~/.ainotate/chrome-profile<br/>--remote-debugging-port=0"]
  FS[("&lt;repo&gt;/.ainotate/<br/>notes/ · archive/")]
  GLOBAL["~/.claude/CLAUDE.md<br/>~/.codex/AGENTS.md<br/>(marker block)"]

  CC -- stdio --> MCP
  CX -- stdio --> MCP
  MCP -- "~/.ainotate/ainotate.sock" --> App
  CLI -- socket --> App
  CLI -. install writes .-> GLOBAL
  HK --> OVL
  CAP --> OVL
  OVL --> STORE
  RCC <-- "CDP over localhost WebSocket" --> CHR
  OVL <--> RCC
  WK -- "viewport snapshot, element and source" --> OVL
  WIN <-- "same window" --> WK
  WK -- "Open in Chrome" --> RCC
  STORE --> FS
  WIN <--> STORE
  WIN -- "Show Notes in Finder" --> FS
```

## Review loop

```mermaid
sequenceDiagram
  actor U as User
  participant A as Agent
  participant M as ainotate mcp
  participant P as ainotate app
  participant C as Review surface

  A->>U: "Open a review of localhost:4321?"
  U->>A: yes
  A->>M: start_review(url, project_dir)
  M->>P: socket: start review
   P->>C: Open local WebKit if enabled; otherwise open review Chrome
  P-->>A: review open, wait for "done"
  loop Capturing
    U->>P: Hyper+A
    par at keydown
      P->>P: take latest SCStream frame
    and
      P->>C: element + styles + source at cursor
    end
    P->>U: overlay A (frozen frame)
    U->>P: frame crop, resize edges or corners, type note, ↵
    P->>P: write .ainotate/notes/NNNN/
  end
  U->>P: Open Notes for a project or the inbox, even offline
  U->>A: "done"
  A->>M: list_notes
  loop each open note, capture order
    A->>M: get_note(id)
    M-->>A: text + images + paths
    A->>A: fix code
    A->>M: resolve_note(id, summary)
    M->>P: resolve
    P->>C: after-screenshot of same element
  end
  A->>U: N resolved, M skipped (questions)
  U->>P: ✓ close / ✗ reopen with comment
```

## Note lifecycle

```mermaid
stateDiagram-v2
  [*] --> open: user saves note
  open --> resolved: agent resolve_note (+ after.png)
  resolved --> closed: user ✓
  resolved --> reopened: user ✗ + follow-up
  reopened --> resolved: agent resolve_note
  open --> [*]: user deletes
  closed --> [*]: moved to archive/
```
