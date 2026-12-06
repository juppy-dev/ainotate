# Product requirements

A reviewer should be able to show a coding agent a hover defect while the pointer is still on the element. The agent needs the pixels, the reviewer’s words and enough page context to find the code.

## Who uses it

The primary user builds websites with Claude Code or Codex CLI on a Mac and reviews them on localhost or a deployed URL. The same person can review a site they do not own. On a deployed site, the captured element and URL can still help when source metadata is unavailable.

## What M1 delivers

| Requirement | Acceptance example |
| --- | --- |
| Start in the right project | A review opens from an agent, the CLI or the menu bar. A repo subdirectory uses the repo’s existing notes. The menu sends captures to the user’s inbox. |
| Preserve the moment | Hover a button, press Hyper+A, frame it and save. The crop shows the hover state. Its context image outlines the location, and the note records the element and an Astro source line when available. |
| Capture outside the page | Hyper+S captures the display under the pointer. A capture over Finder carries the app and window title. A non-page window still supports a manually framed crop. |
| Hand off on cue | When the reviewer says “done,” either agent reads open notes in capture order. For each fix, it writes a resolution summary. It leaves unclear notes open and asks about them together. |

## Success measures

Each CLI must complete a two-note review in a scratch project. Save and Escape must return focus to the previous app. Budget targets are under 100 ms to show the frozen overlay, under 16 ms per element snap, under 40 MB idle RSS and under 15 MB for the app bundle.

## Later milestones

M2 adds the notes window, after-screenshots and reviewer verification. M3 adds replay and animation pause. M4 adds React/Next source mapping, viewport calibration and device emulation data. Full-page capture is planned for M4 and may be dropped if it slows the primary capture flow.
