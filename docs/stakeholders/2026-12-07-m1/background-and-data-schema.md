# Background and data schema

Notes belong to a project across review sessions and coding agents. A human-readable Markdown file and three PNG files preserve what the reviewer saw. The file store serves as the project’s database.

## Files and relationships

[M1 file schema diagram](../../diagrams/2026-12-07-m1-note-storage.md)

In a repository, `.ainotate/` holds `state.json`, `notes/` and `archive/`. A subdirectory resolves to the same Git root. Outside Git, the supplied directory becomes the root. Menu captures use the global inbox at `~/.ainotate/inbox/`. The app adds `.ainotate/` once to the repo’s local Git exclude file.

## Note record

| Group | Stored values and rules |
| --- | --- |
| Identity and text | Frontmatter holds `id`, `created`, `kind`, `status` and `crop`. Reviewer text follows. IDs are numeric, project-scoped and never reused. Folders use zero padding, such as `0007`. M1 creates `annotate` or `screen` notes in `open` status. |
| Environment | `app` identifies review Chrome or the captured app and window. Page notes may add `url`, `viewport` dimensions, pixel ratio and scroll offsets, `color_scheme` and `reduced_motion`. Crops use viewport CSS pixels, or window/display-relative points in fallback. |
| Element and source | Optional `target` holds selector, tag, text, bounds, hover state and styles. Optional `source` holds the Astro file and available line, column and component. Project files use root-relative paths. External paths stay absolute. |
| Images | `crop.png` shows the issue. `context.png` marks the crop on a smaller reference image. Both have a maximum long edge of 1568 px. `viewport.png` keeps the clean native-resolution reference. |

## Write ownership and lifecycle

The app writes the store on behalf of both clients. It replaces `state.json` atomically. Resolution changes an open or reopened note to `resolved` and writes an Agent section in `note.md`. Reviewer close, reopen, after-screenshots and moving closed notes to `archive/` arrive in M2.
