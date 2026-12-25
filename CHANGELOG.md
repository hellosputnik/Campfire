# Campfire Changelog

## 0.3.0

- Bookmark a checkpoint with the ribbon beside its title. Existing practice marks count as bookmarks. Preserve earlier restore and visit metadata without manual replay management.
- Load checkpoints in parallel and render only the visible portion of the history sidebar for large archives.
- Find **Capture & Recovery** in the **File** menu.
- Move Timeline beside Compare, Archive and Load checkpoint. Keep comparisons in capture order, including returns to lower floors and comparisons across runs.
- Group adjacent checkpoints by floor in **Timeline** and list each revisit separately. Show checkpoint links and badges directly beneath the recorded outcomes.
- Show all recorded card and boss relic options together and emphasize the chosen item in bold.
- Show resolved rooms and HP and gold changes where recorded. Match histories across the run even when opening an early checkpoint, and keep manually opened histories separate.
- Move **Open Run History…** (`⌘O` / `Ctrl+O`) and **Export…** (`⇧⌘E` / `Ctrl+Shift+E`) to the **File** menu and **Edit Collection…** to the checkpoint contextual menu, removing the Timeline toolbar buttons while transitioning to Timeline for context.
- Preview recorded card rewards, relic and boss relic offers, purchases, removals and potions on Timeline hover or keyboard focus using the installed game’s illustrations and descriptions; keep encounters as plain text.
- Show recorded routes, resolved mystery rooms, rewards, events, purchases and campfire actions from checkpoint metrics. Discover local `.run` files by profile and check their recorded histories before displaying a match. Keep manual inspection for uncertain attempts.
- Mark restored checkpoints and differing card picks when matching offers are recorded before and after a single restore.
- Preview run summaries and export text and CSV files without seeds, profiles, timestamps, notes or raw identifiers.
- Export a private collection as a portable checkpoint archive with labels and links between included captures.
- Preserve unknown per-tag and per-attempt JSON metadata in `labels.json` across edits and private archive exports, keeping malformed known fields read-only.
- Add synthetic historical fixtures, cross-version upgrade/rollback regression tests, release manifest validation and non-latest prerelease drafting in CI.
- Identify development builds as `0.3.0-dev+<commit>[.dirty]` in **About Campfire**, `--version`, and versioned local packaging archives, show `Campfire — 0.3.0-dev` in dev window titles on macOS and Windows, and derive macOS numeric `CFBundleShortVersionString` from `Cargo.toml`.

## 0.2.1

- Preserve unknown per-tag JSON metadata in `labels.json` across note, archive, recover, collection and bookmark edits, including on unrelated entries and when removing the last known field.
- Prune edited tags back to empty only when no known or unknown fields remain, keeping malformed known fields read-only.
- Add synthetic historical fixtures, cross-version upgrade/rollback regression tests and release validation checks in CI.
- Document archive compatibility policy, supported 0.2.1 rollback scope and the unsupported 0.2.0 downgrade warning.

## 0.2.0

- Navigate recorded runs in capture order. See coverage, gaps, repeated floors, and HP and gold trends.
- Split or combine attempts with matching settings in named collections. Bookmark checkpoints and find them with `is:bookmark`.
- Open a matching `.run` file to inspect the recorded path, card choices and boss relic offers.
- Compare permanent card values and search for additions, removals, upgrades and numeric changes.
- Check capture health, review recovery copies and confirm both destination files before loading a checkpoint.
- Keep previews and selection intact during search focus changes.

## 0.1.1

- Continue browsing healthy checkpoints when another save or index is damaged. Preserve unreadable labels in a read-only archive.
- Keep scanning other profiles after capture errors. Limit Java decoding time and delay retries for unchanged failures.
- Verify both game files after a restore and flag interrupted restores for manual recovery.
- Keep note drafts available after a failed save and show the error in the editor.
- Run headless desktop tests and formatting checks on pull requests and builds.

## 0.1.0

- Capture, inspect, compare and restore local Slay the Spire checkpoints.
- Search by character, cards, relics, floor, seed and notes. Archive checkpoints and inspect illustrated decks.
- Discover Steam libraries on Windows and macOS and package desktop builds for both platforms.
