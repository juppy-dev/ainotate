# App flow

The reviewer controls when work passes to the coding agent. Saving makes a note available. Saying “done” in the terminal tells the agent to start fixing it.

## Review through resolution

[M1 review flow diagram](../../diagrams/2026-12-07-m1-review-flow.md)

Start from an agent request, `ainotate review <url>` in the project, or **Start review…** in the menu. Agent and CLI reviews use the project root. The menu uses the inbox. Reopening the same project adds a tab to the existing review.

## Choices during capture

| Action | Result |
| --- | --- |
| Hyper+A | Freeze the display. Click an outlined element, drag a rectangle, choose preset 1/2/3 or press Space for the viewport or fallback window. Up and Down select a parent or return to its child. |
| Hyper+S | Choose the whole display under the pointer and go directly to the note field. |
| Return / Command+Return | Save the note. Return restores the previous app. Command+Return keeps the same frozen frame for another crop. Escape discards the current capture and restores focus. |

## Alternate paths and recovery

A different project requires confirmation when started from the CLI or menu. Declining keeps the active project. An agent receives an immediate error naming the active project. If Screen Recording is missing, the app ends the review and explains how to grant access. A failed page lookup or a non-page window still allows a pixels-only note.

An agent resolves each fix with a summary and leaves unclear notes open. **End review** or quitting review Chrome releases the hotkeys. Saved notes remain available to both agents. M2 introduces the reviewer’s close and reopen actions.
