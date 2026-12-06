# Technical requirements

One signed Rust binary serves the menu-bar app, the command line and the agent integration. The app owns capture and note writes so macOS grants Screen Recording to one stable identity.

## Runtime boundaries

| Component | Responsibilities and interface |
| --- | --- |
| Native app | LaunchServices starts `ainotate.app` with bundle ID `dev.ainotate.app`. AppKit owns the overlay and menu. Carbon hotkeys run during an active review. ScreenCaptureKit uses macOS 15.2+ APIs. Sign each build with Apple Development. |
| Agent and CLI | The `review` and `mcp` modes exchange newline-delimited JSON over `~/.ainotate/ainotate.sock`. Model Context Protocol (MCP) exposes four tools over stdio. They are `start_review`, `list_notes`, `get_note` and `resolve_note`. Each returns promptly, including on review conflicts. |
| Review Chrome | A separate persistent profile at `~/.ainotate/chrome-profile` keeps review logins. Chrome chooses a debugging port. The app reads `DevToolsActivePort`, connects over loopback and matches the window under the pointer to a visible page. |

## Freeze and attribution

Prefetch the list of shareable content at review start. At keydown, take a one-shot display image and query the element in parallel, before the overlay changes hover. Cap the page lookup at 150 ms. On timeout or a window mismatch, retain the pixels and available window details. Astro development attributes supply source locations when present.

**Mapping assumption.** Review at 100% page zoom with DevTools undocked or docked on the right. M4 introduces calibration for other configurations.

## Permissions and privacy

Screen Recording is the only macOS privacy grant. The app excludes its own windows from captures. Its network connections stay on loopback. Review Chrome can visit a deployed URL. Screenshots stay in the local note store until a coding agent reads them, at which point its provider may receive them.

## Performance evidence to collect

Measure ten hotkeys and report median keydown-to-overlay time against the 100 ms target. Measure snap latency against 16 ms, idle memory after 60 seconds against 40 MB, and the signed bundle against 15 MB. A December 6 spike measured 52-74 ms for a warm full-display image alone. End-to-end M1 timing requires a separate measurement.
