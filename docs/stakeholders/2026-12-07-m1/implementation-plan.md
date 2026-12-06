# Implementation plan

Deliver a signed local build that both coding agents can use to start a review, retrieve a pair of notes and record fixes. The fourteen engineering tasks below lead to a testable first milestone.

## Delivery sequence

| Engineering tasks | Deliverable and dependency |
| --- | --- |
| 1-4 · Foundation | Package the binary and CLI. Define Markdown round-tripping, crop and context images, and the project store. Verify ID continuity, Git root discovery, a single local exclude entry and correct image bounds before wiring clients. |
| 5-8 · Agent access | Put the store behind a Unix socket and enforce one active review. Expose four MCP tools and add install/uninstall for Claude Code and Codex. Test request errors, tool results, registration and preservation of existing instruction text. |
| 9-11 · Browser and capture | Launch a dedicated Chrome profile, match page windows, collect Astro metadata and capture a display. Exercise browser events, Retina conversion, window mismatch and Chrome reuse. Screen capture needs an authorized macOS process. |
| 12-13 · User interaction | Connect the menu, hotkeys, capture engine and storage. Exercise element snap, a custom crop, presets, full display, cancellation and multiple notes from one freeze. Check a hover stays visible and focus returns. |
| 14 · Acceptance | Bundle and sign the app. Exercise a clean install, repeat install and uninstall. Run the two real agent workflows and measure the app against the performance and network budgets. Record results and setup in the project README. |

## Evidence for delivery

Run logic tests for note text, IDs, imaging, IPC and review switching. Run the platform tests with a dedicated Chrome profile and Screen Recording permission. In a scratch repository, capture two notes with Claude Code, then repeat with Codex. Verify each agent can inspect both images or their paths and that each resolved file contains its summary.

After 60 seconds idle, record RSS. Record signed bundle size, median freeze latency over ten captures, snap timing and active network endpoints. Confirm that starting another project from an agent returns promptly. Retain any untested platform checks as open evidence.

## Dependencies for subsequent milestones

M2 builds notes and verification on the saved reference image. M3 builds motion and replay on capture. M4 extends source mapping and viewport support, with best-effort full-page capture. Each milestone gets its detailed plan after the preceding milestone ships.
