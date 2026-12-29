# Responsive Cockpit and keyboard focus

Page **06 - Responsive Cockpit & Focus** in the [FigCraft master](plugin-agent.figcraft) extends page 03, screen 09. Use it for [#284](https://github.com/TerraSurya/plugin-agent/issues/284) and the desktop resize check in [#255](https://github.com/TerraSurya/plugin-agent/issues/255). These frames are the reference for desktop review. See the [Cockpit guide](../cockpit-guide.md) for the implemented file browser and editing controls. [#243](https://github.com/TerraSurya/plugin-agent/issues/243) owns responsive behavior and keyboard support. [#242](https://github.com/TerraSurya/plugin-agent/issues/242) covers contrast and feedback inside dialogs.

## Resize with an unsaved edit

Start with the **review-notes** skill selected, the caret at the end of the last line and both panes open. Read the top row from left to right for Dark and the second row for Light. The widths below are logical window widths. The heights are examples, not breakpoint conditions.

| Frame | Width | What stays on screen |
| --- | --- | --- |
| 01 · 1280 × 800 | 1280 and wider | Keep the project rail, inventory and inspector. The 556 px inspector fits a 360 px editor beside a 196 px file tree. Filters wrap onto two rows in the narrower inventory. |
| 02 · 960 × 640 | 960–1279 | Fold the rail into **Projects** and the file tree into **Files**. Keep the inventory and 360 px inspector side by side. Open the rail or tree over its underlying content when space is tight. |
| 03 · 640 × 460 | 640–959 | Give the workspace the full width. Keep **Projects**, **Editor · Unsaved**, Overview, Components and Diff reachable. Open one pane at a time over the workspace. |
| 04–07 · 640 × 460 | Same narrow window | Restore the draft in Source, read it in Preview, toggle Files or request close. The full-width inspector fits the tree beside the document. |

The inventory, document and file list scroll separately. Keep navigation and the action bar visible. Wrap long component names and filters before they collide with Inspect or Reset. At short heights, scroll the filters with the rows if needed to keep at least one row reachable. Fold the tree before shrinking the editor below 360 px. Restore only panes the user had open when space returns.

## File inspector

The page 06 prototype below records the original v0.9.0 interaction. For the updated desktop behavior in [#299](https://github.com/TerraSurya/plugin-agent/issues/299), follow the [Read and edit guide](../cockpit-guide.md#read-and-edit). The upper-right pen opens Edit. The book saves a changed draft before returning to Read. Failure keeps Edit active. Closing the window with unsaved text requires a choice. [#305](https://github.com/TerraSurya/plugin-agent/issues/305) tracks the corresponding frame updates.

### Original prototype

- Keep document tabs, the project-relative breadcrumb, **Preview / Source** and **Files** above the document. Preview reads the same draft. Selecting a view never writes to disk. Files exposes a filter and the project tree. A changed-file count describes file changes, separate from the unsaved buffer.
- Pin **Unsaved**, **Revert** and **Save** below the document, independent of tree scrolling. Use the active file only. Confirm before reverting edits. Disable unavailable actions with an explanation for read-only files. Keep the existing project and permission checks for every file.
- These file tabs and the tree describe the design direction. The prototype uses sample content. It does not browse the filesystem, create tabs, save, discard or implement keyboard handling.

## Keyboard journey in the v0.9.0 reference

1. Use Tab and Shift+Tab in visual order through project navigation, the folded editor trigger when present, project tabs, filters, rows, file tabs, view controls, document and edit actions. Skip hidden controls. Within a tab strip, use Left and Right to move and Enter or Space to activate. Keep focus visible when a region scrolls.
2. Use Ctrl+B for Projects and Ctrl+Shift+B or Ctrl+\ for the inspector. Focus the active project or restore the editor caret. On first open, focus the selected file tab. Files focuses its filter. Escape closes the innermost overlay and restores its trigger. An open modal takes precedence over pane shortcuts.
3. Resize through both breakpoints. Preserve the active file, draft, selection, caret and scroll positions. If focus would disappear, move it to the visible Projects, Files or Editor control. Otherwise leave focus alone. Never prompt, save or discard on resize. Reopening the editor restores the caret. Widening alone must not steal focus.
4. Ctrl+S saves an eligible draft in place. A deliberate close or navigation away from a dirty file opens the prompt in frame 07. Focus **Cancel** and cycle within the prompt using Tab and Shift+Tab. **Cancel** or Escape resumes editing. **Discard Changes** drops only this draft. **Save & Continue** completes the pending action only after a successful save. Announce a failure in the dialog, focus the error, retain the draft and allow retry.
5. After dismissal, return to the invoking Inspect button or the Editor trigger. If the row disappeared and the trigger is hidden, focus the active project tab. For a successful file switch, focus the destination tab. On resize with a prompt open, keep the prompt and its focus.

## Reproduce the review

In FigCraft, start **Recover a draft** in either mode. Choose **Editor · Unsaved**, Preview, Source, Files and Files again. Close SKILL.md and choose Cancel. Expect frame 04 with the original draft. The linked path illustrates these transitions only.

From the repository root, export each reference at its native size.

```bash
out=$(mktemp -d)
figcraft-cli export --no-system-fonts --page '06 - Responsive Cockpit & Focus' \
  --out "$out" docs/design/plugin-agent.figcraft
```

For desktop sign-off, record the application revision, theme and viewport. Repeat the journey with a disposable editable file and a long component name. Test each prompt choice separately, including a failed save. Compare the visible panes, text wrapping, focus and on-disk contents with the expected results. Record mismatches on the implementation issue before signing off.
