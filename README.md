<img src="assets/campfire.svg" width="76" alt="Campfire logo">

# Campfire

Campfire automatically saves a local checkpoint history for **Slay the Spire** on Steam. Find the floor before a boss fight, see how your deck changed, or load an earlier checkpoint and try a different route.

Campfire works with the original game. It captures autosaves while it’s open, so you can revisit a saved room or combat state. It can’t rewind individual turns.

<p align="center">
  <img src="docs/screenshots/grid.png" width="840" alt="Full cards in the Watcher’s deck with duplicate copies stacked together"><br>
  <em>The Watcher’s deck before the Floor 55 boss fight.</em>
</p>

## Installation

Install the original Slay the Spire through Steam. Download the ZIP for your computer from [Campfire Releases](https://github.com/hellosputnik/Campfire/releases).

| Platform | Download | Installation |
| --- | --- | --- |
| Windows x64 | `Campfire-Windows-x64.zip` | Extract the ZIP and open `Campfire.exe`. |
| macOS on Apple silicon | `Campfire-macOS-arm64.zip` | Extract the ZIP, move `Campfire.app` to Applications, and open it. |

The Windows executable is unsigned. The Mac app is ad hoc signed and has not been notarized. Your operating system may warn you on first launch.

## Getting Started

1. Open Campfire and keep it running while you play. New checkpoints appear in **History** as the game saves.
2. Pick a character or search by card, relic, room, floor, seed, or note. Select a checkpoint to inspect HP, gold, deck, and relics.

**Run history** groups checkpoints by character, profile, seed, ascension, and daily challenge date. The newest run opens by default. Search expands matching runs. Repeated attempts with identical settings can appear together.

Open **Timeline** on a checkpoint to see the entire recorded group, including archived and filtered captures. Below the progression graph, Timeline groups adjacent captures on the same floor in capture order and lists revisits separately. Each visit shows its checkpoints with their stage, note, bookmark, restored, and archived status. Select a checkpoint link to return to it. Floors with recorded outcomes alone have no checkpoint links. Campfire cannot recreate saves from before it started.

To split attempts, right-click the first checkpoint of the later attempt (or focus it and press **Shift+F10** / the **Menu** key), choose **Edit Collection…**, enter a collection name, and choose **From here onward**. You can also move one checkpoint or the whole group, or choose **Cancel** / press **Esc** to return to Timeline. Reuse a name to merge captures with the same run settings. Leave the name blank to return captures to automatic grouping. Only existing captures move; new captures join the automatic group. Search by collection name or use `is:bookmark` to find bookmarked checkpoints. Toggle the ribbon beside the checkpoint title with a click or keyboard focus and Space. A filled amber ribbon marks the checkpoint in History and Timeline. Older practice marks count as bookmarks; removing the bookmark clears the old mark too.

- **Notes** are searchable and limited to 100 characters. Right-click a checkpoint to add or edit one. Clear the text and choose **Remove note** to delete it.

### Recorded Paths and Rewards

Timeline uses a verified local `.run` file or the most informative compatible checkpoint metrics across the group, even when opened from an earlier floor. Each floor shows the room, recorded encounters, events and choices, campfire actions, purchases, removals, relics, and potions. HP and gold changes appear when supported by per-floor stats or same-floor captures.

Card and boss relic offers list all recorded options together. The chosen item appears in **bold**. If no pick was recorded, all options appear in muted text. Boss relic offers without a floor number appear at the end. If no decisions are available, use **File → Open Run History…** to inspect a run manually.

Hover over a card, relic, or potion in Timeline or focus it with the keyboard to preview its illustration and description from the installed game. Encounters remain plain text.

Floor numbers follow `path_per_floor`. When map steps align, **Mystery → Treasure** or **Mystery → Event** notes a mystery room whose resolved room or recorded event is known; an unresolved mystery room remains **Mystery**. Campfire never predicts rewards, invents missing choices, mixes conflicting attempts, or attributes HP/gold deltas across gaps without evidence.

Campfire reads existing and new histories in the located game’s `runs/<character>` folder, including numbered profiles such as `runs/1_THE_SILENT`. It rebuilds matches from the original files on restart. It does not copy those files. If you move a history or a match is uncertain, choose **File → Open Run History…** (`⌘O` on macOS, `Ctrl+O` on Windows) from a selected checkpoint or Timeline. Campfire opens Timeline for context and starts the picker in the matching `runs/<character>` folder when available. Manual `.run` inspection opens in a distinct panel separate from captured checkpoints and checks character, signed seed, and ascension only; verify the profile and attempt yourself. Choose **Back to Timeline**, press **Esc**, or leave Timeline to dismiss it.

**Restored** marks a checkpoint loaded by Campfire. When the same card offer has different recorded picks before and after a single restore, Timeline can flag the alternate pick on the selected capture. A restore alone cannot prove that play continued. Ambiguous visits stay unclassified. Existing private visit metadata is preserved. See [record sources and matching safeguards](docs/recorded-history.md).

### Share a Run or Export a Collection

Choose **File → Export…** (`⇧⌘E` on macOS, `Ctrl+Shift+E` on Windows) from a selected checkpoint or Timeline. Campfire opens Timeline for context, and both options include the entire current group, including filtered and archived captures. Pick a destination folder, or choose **Back to Timeline** / press **Esc** to return without exporting. Campfire creates a new subfolder and adds a number if the name is taken.

- **Save summary & CSV…** creates `summary.txt` and `timeline.csv` from a fixed list of game terms and numbers. Review the first and last snapshots, largest HP drop between captures, and observed room order. The files omit seeds, profiles, timestamps, names of collections and files, notes, IDs, saves, and attached `.run` data. Only share the two files, since the on-screen timeline still shows private details.
- **Export private archive…** copies verified checkpoint pairs and their labels, including notes, bookmarks, legacy marks and restore links within the group. This contains private game data. To browse it independently, close Campfire and set `CAMPFIRE_HOME` to the new folder. To merge just checkpoints into an existing archive, use the CLI `import` command on the exported `Checkpoints` subfolder; labels do not merge. No game files are changed by an export.

| Action | macOS | Windows |
| --- | --- | --- |
| Search | ⌘F | Ctrl+F |
| Add or edit a note | ⌘N | Ctrl+N |
| Open a manual `.run` history | ⌘O | Ctrl+O |
| Export the current run group | ⇧⌘E | Ctrl+Shift+E |
| Move between visible checkpoints | ↑ / ↓ | ↑ / ↓ |
| Open focused checkpoint contextual menu | Shift+F10 | Shift+F10 / Menu |
| Clear focused search, reset filters, or close a panel or comparison | Esc | Esc |

## Managing Checkpoints

### Load a Checkpoint

> **Quit Slay the Spire and wait for Steam to finish syncing first.** Click **Load checkpoint** to review the character, profile, destination, and current save. Only **Replace both saves** writes the checkpoint to the autosave and its backup. If either destination changes after preview, review it again. Keep a separate backup of saves you care about.

Campfire copies existing files into `Before restore`, verifies each write, and attempts rollback if a write fails. A notification shows the loaded floor and HP. Relaunch the game, choose the same profile, and select **Continue**.

If a restore is interrupted, Campfire checks for `restore-pending.json` in the recovery folders at startup and before loading another checkpoint. It blocks further loads until you resolve the warning. It will never replay an interrupted restore automatically.

If Campfire can’t verify that the game is closed, it stops the restore. Other Java applications can sometimes trigger this check.

### Capture Health and Recovery

Open **File → Capture & Recovery** to see the active installation, last scan and last successful scan this session, newest checkpoint, and any warnings. Click **Refresh** for a fresh snapshot. Scanning continues while this page is open.

The **Before restore** list includes original autosaves and backups. Campfire checks new copies against the hashes recorded at the time of replacement. Older copies display **No original checksum**. Choose **Review** to inspect one copy, then **Replace both saves** to load that file into both slots. This creates a fresh recovery folder. If a restore was interrupted, resolve the warning first.

### Archive and Delete Checkpoints

**Archive** moves an entry to **Archived**. Click **Undo** within five seconds or use **Return to history** later. Bulk archiving skips collapsed runs, bookmarks and checkpoints with notes. Archived files still take up disk space.

**Delete X checkpoints** in Archived permanently removes matching checkpoints in expanded runs and their notes after confirmation. There’s no Undo. Game saves and recovery copies stay intact. Campfire remembers deleted IDs so unchanged autosaves don’t reappear. Explicitly importing another copy can bring a checkpoint back.

**Open Campfire folder** opens the local data directory. It contains `Checkpoints`, `labels.json` for notes, archive state, collections, bookmarks, legacy marks and restore history, and any recovery copies in `Before restore`. Timestamps are UTC. Campfire doesn’t sync this folder across devices.

### Archive Compatibility Policy

- **Scope** — Campfire upgrades `Checkpoints` and `labels.json` in place. Starting with **0.2.1** and continuing in upcoming releases, Campfire preserves unknown per-tag (and, from 0.3.0 onward, per-attempt) JSON metadata fields in `labels.json` across note, archive, recover, collection, bookmark, restore and private archive export edits, including on unrelated entries and when removing the last known field. Older compatible versions do not display or interpret newer fields, Campfire does not create automatic metadata backups or extra persistent files for `labels.json`, and permanently deleting an archived checkpoint still removes its metadata. Existing game restore safeguards in `Before restore` remain unchanged. Malformed known fields or unreadable JSON put the archive into read-only mode without modifying `labels.json`.
- **Supported upgrades and rollback** — Upgrades from `0.2.0` to `0.2.1` and upcoming `0.3.x` releases are supported. **Campfire 0.2.1** is the minimum supported rollback target for an archive opened in `0.3.0-rc.1` or newer. Copy your Campfire folder manually before testing prereleases or switching versions.
- **Unsupported 0.2.0 downgrade** — Do not downgrade to **Campfire 0.2.0** (or **0.1.0**) after using `0.3.0-rc.1` or newer. Writing any note, archive, collection or bookmark edit in `0.2.0` rewrites `labels.json` and permanently drops practice marks, replay history and any newer fields.

## Comparing Checkpoints

Choose **Compare**, then select a second checkpoint in History or Archived. Use **From** or **To** to replace either selection and **Done** to return to the deck. The earlier capture always appears first, even across runs or after returning to a lower floor. Checkpoint IDs break timestamp ties. The selected side follows the checkpoint you just picked. You can also right-click a checkpoint and choose **Compare from here** or **Compare with previous checkpoint**. The previous capture can be archived or hidden by a filter.

The table compares HP, gold, cards, and relics. The Relics icon represents the character’s starter relic even if you traded it away. Hover over a changed item to inspect it.

- **Same run** — Switch between HP and gold on the graph. Each dot represents a capture, including archived and filtered checkpoints. A floor can appear more than once. When there are intermediate checkpoints, choose **Floor by floor** to inspect each step or **Changes** for the overall difference.
- **Different runs** — Compare two snapshots side by side. The graph and timeline appear only for checkpoints in the same run.

<p align="center">
  <img src="docs/screenshots/comparison.png" width="840" alt="Gold falls from 409 to 168 between Floors 37 and 41. The deck gains three cards and loses a Strike."><br>
  <em>Four floors later, the Watcher reaches the campfire with two more cards and a Gremlin Horn.</em>
</p>

Campfire infers changes from snapshots. Replaying a floor or replacing a card with an upgraded copy can affect the result.

Search the desktop history for `gained:Lantern`, `lost:Strike`, `upgraded:Bash`, `value:Genetic Algorithm`, `hp:-24`, or `gold:+50`. Each result compares against the preceding capture in the same collection, including hidden and archived captures. HP and gold use exact signed changes. Card comparisons match identical copies first and display changes in the card’s saved `misc` value, including permanent growth.

## Exploring Your Deck

- **Deck views** default to illustrated rows. Hover over a row or focus it with the keyboard to see the full card. The two icons beside Deck switch between rows and a grid of full cards. Duplicate cards stack with a count. Campfire remembers the view on this computer.
- **Deck and relics** support independent filters. Hover over a rarity or upgrade count to highlight matching items. Click to filter, then click again to reset. Rarity totals include duplicate cards. Unique entries group cards by name, upgrade level, and saved value.
- **Previews** open on hover or keyboard focus for illustrated rows and relics. Campfire reads English text, art, frames, and fonts from your local game installation. When artwork is unavailable, Campfire uses built-in character emblems, a card icon, and a pendant beside relic names. Unknown items retain their save IDs. Card previews show out-of-combat values.

<p align="center">
  <img src="docs/screenshots/list.png" width="840" alt="Illustrated rows showing card effects and duplicate counts in the Floor 55 deck"><br>
  <em>The same Floor 55 deck in compact rows, with three copies of Mental Fortress+.</em>
</p>

## Finding Slay the Spire

Campfire checks Steam’s libraries automatically, including libraries on other drives. On Windows it reads Steam’s registry entries, then checks each library for the Slay the Spire manifest. On macOS it starts with Steam in Application Support.

If Campfire can’t find the game, click **Choose Folder…** and select the installation folder, such as `D:\SteamLibrary\steamapps\common\SlayTheSpire`. To change it later, use **File → Locate Game…**. Campfire remembers your choice in `game-folder.json` in the archive. If that location disappears, Campfire checks Steam again and retries every ten seconds while the game is missing. You can still browse archived checkpoints.

### Default Locations

- Archive on macOS — ~/Library/Application Support/Campfire
- Archive on Windows — %LOCALAPPDATA%\Campfire
- Default game folder on macOS — ~/Library/Application Support/Steam/steamapps/common/SlayTheSpire/SlayTheSpire.app/Contents/Resources
- Default game folder on Windows — %ProgramFiles(x86)%\Steam\steamapps\common\SlayTheSpire

Campfire reads a copy of each save using the Java runtime bundled with Slay the Spire. If the runtime is missing, verify the game files in Steam.

To transfer history and labels between machines, close Campfire and copy the entire archive to an empty destination. Do not overwrite an existing archive.

## Troubleshooting

**Campfire won’t open.** Download the ZIP and `SHA256SUMS` from the same release. In your downloads folder, run `Get-FileHash .\Campfire-Windows-x64.zip -Algorithm SHA256` in PowerShell or `shasum -a 256 Campfire-macOS-arm64.zip` in Terminal. If the hash differs from the corresponding entry, discard the ZIP. If macOS blocks the app, review [Apple’s guidance](https://support.apple.com/en-us/102445). Only proceed if you trust the download.

**No new checkpoints appear.** Check [the game location](#finding-slay-the-spire), clear search and character filters, and open **History**. Enter another room with Campfire running so the game creates a fresh autosave.

**Capture warning.** Campfire continues scanning other files when a save fails. The Java decoder has a ten-second timeout per attempt. Campfire waits 30 seconds before retrying the same unreadable contents, and checks changed contents on the next scan.

**Skipped checkpoints or read-only archive.** Open the Campfire folder, close Campfire, and copy the archive somewhere safe before repairing it. Healthy checkpoint pairs remain browsable. To see all startup warnings, use the CLI `list` command below. Recover damaged `.json` and `.save` pairs from a trusted backup. If `labels.json` is unreadable, notes and archive status are unavailable and capture, imports, edits, and loading are paused. Restore that file from backup and restart Campfire. Deleting it would also forget which checkpoints you permanently removed.

**Restore unfinished.** Quit the game, wait for Steam sync, and close Campfire. Preserve separate copies of the current saves and the indicated `Before restore` folder. Inspect `restore-pending.json` for the target folder, filename, and SHA-256 hashes. A `null` prior hash means that file was absent. Verify both the autosave and `.backUp` against the intended version. The recovery folder holds the original files that existed before the attempt. If either current file has unexpected changes, preserve it before deciding which version to keep. Once both files are resolved, rename the marker to `resolved.json` and restart Campfire.

**Continue opens the wrong floor.** Check the selected profile. If Steam Cloud reports a conflict, preserve both copies before choosing which to keep. Quit the game, wait for sync to finish, then load the checkpoint again. You can find copies of the files Campfire replaced under **Open Campfire folder → Before restore**.

## Advanced Configuration

All three environment variables are optional. Use absolute paths and restart Campfire after changing them.

| Variable | Purpose |
| --- | --- |
| `CAMPFIRE_HOME` | Stores checkpoints, preferences, and recovery copies in the specified folder. |
| `CAMPFIRE_GAME_PATH` | Selects a trusted Slay the Spire installation. Takes priority over the saved location and Steam discovery. Unset it to use the folder picker or automatic discovery. |
| `CAMPFIRE_TEST_SAVE` | Supplies a copy of a Watcher save for the integration test only. |

## Command Line

Close the desktop app first. Both interfaces lock the same data directory. Run these commands from the repository root. The optional import copies verified SpireKeeper checkpoints, skips duplicates, and leaves the originals untouched.

```sh
cargo run --locked --manifest-path core/Cargo.toml -- list "Floor 14"
cargo run --locked --manifest-path core/Cargo.toml -- import "$HOME/Library/Application Support/SpireKeeper/Checkpoints"
```

Replace the arguments after `--` with `scan`, `watch`, `label ID "Heart practice"`, `clear ID`, `cleared`, or `recover ID`. Use the full ID from the first column of `list`. The CLI calls archiving `clear`. The command `restore ID --confirm` writes to the game’s matching profile. Only run it deliberately with the game closed.

## Building From Source

You’ll need the Steam version of Slay the Spire, current stable Rust with Cargo, and the native build tools for your platform. The first build fetches a pinned revision of [Rune](https://github.com/anomalyco/rune) and the remaining dependencies. Rune specifies Rust 1.99.1; older Cargo versions such as 1.93.1 may report that the `rune` package is missing.

| Platform | Build tools | Run from the repository root | Output |
| --- | --- | --- | --- |
| macOS | Xcode Command Line Tools | `bash build-mac.command` | `dist/Campfire.app` (plus `dist/Campfire-<build-id>-macOS-arm64.zip` on `-dev` builds) |
| Windows | Visual Studio C++ Build Tools and Windows SDK | `build-windows.cmd` | `dist\Campfire.exe` (plus `dist\Campfire-<build-id>-Windows-x64.zip` on `-dev` builds) |

For development, run `cargo run --locked`.

### Development Build Identification

- **Version conventions** — Development branches keep `X.Y.Z-dev` (such as `0.3.0-dev`) in `Cargo.toml`, `core/Cargo.toml`, and their lockfiles. At build time, desktop `-dev` builds derive `X.Y.Z-dev+<short commit>` from the Campfire repository and append `.dirty` when there are staged, unstaged, or untracked non-ignored changes. Ignored build outputs do not mark a build dirty. Source exports built without a Campfire `.git` directory fall back to `X.Y.Z-dev` without inheriting a parent repository's commit. Stable (`X.Y.Z`) and release candidate (`X.Y.Z-rc.N`) builds keep their exact package version with no injected commit hash.
- **In-app visibility** — Open **About Campfire** (`Campfire → About Campfire` on macOS, `Help → About Campfire` on Windows) to see the full build identifier and the **Development build** designation on `-dev` builds (or run `campfire --version`). On macOS and Windows, `-dev` builds also title the window `Campfire — 0.3.0-dev` while preserving any additional title context; stable and RC builds keep the standard `Campfire` window title. Development builds keep the same app name, icon, bundle identifier, and local archive folder.
- **Local vs. CI archives** — Running `build-mac.command` or `build-windows.cmd` locally refreshes the standard `dist/Campfire.app` or `dist\Campfire.exe` and, on `-dev` builds, writes a versioned archive such as `dist/Campfire-0.3.0-dev+7337395-macOS-arm64.zip` or `dist\Campfire-0.3.0-dev+7337395-Windows-x64.zip`. In GitHub Actions, `CAMPFIRE_ARCHIVE_PATH` produces the standard `Campfire-macOS-arm64.zip` and `Campfire-Windows-x64.zip` filenames expected by CI and releases. On macOS, `Info.plist` derives the numeric `CFBundleShortVersionString` (`0.3.0`) from `Cargo.toml` and keeps the numeric `CFBundleVersion` build number separate from the human-readable build identifier.

## Development

```sh
cargo test --release --locked
cargo test --locked --manifest-path core/Cargo.toml
```

With the game installed, run `cargo test --release --locked -- --include-ignored` for asset and preview tests. For the save round-trip test, set `CAMPFIRE_TEST_SAVE` to the absolute path of a **copy** of a Watcher save and run `cargo test --locked --manifest-path core/Cargo.toml -- --include-ignored`. The test writes to a temporary directory.

### macOS Icon

To regenerate the Dock and Finder icon after changing the campfire artwork, run `swift assets/Icon.swift target/Campfire.iconset`, then `iconutil -c icns -o assets/Campfire.icns target/Campfire.iconset` and rebuild the app.

### Preparing a Release

After dependency changes, run `cargo fetch --locked` and `python3 scripts/notices.py`. Review the updated [third-party notices](THIRD_PARTY_NOTICES.txt) before packaging.

For a Windows smoke test, use a spare profile with Steam on C: and the game on D:. Start with no saved folder or game path override. Verify automatic discovery, capture two floors, then quit the game and wait for Steam Cloud. Load the earlier checkpoint and check for a recovery copy in `Before restore`. Relaunch the game and confirm **Continue** opens the expected floor with the recorded HP.

Run **Build Campfire** manually in GitHub Actions for development builds. To prepare a release:

1. Replace the `-dev` version in `Cargo.toml`, `core/Cargo.toml`, `Cargo.lock`, and `core/Cargo.lock` with the exact release or prerelease version (for example `0.3.0-rc.2` or `0.3.0`). Stable and RC builds omit commit hashes and the development window-title suffix automatically.
2. Increment the numeric `BUNDLE_VERSION` in `build-mac.command`. `CFBundleShortVersionString` is derived automatically from `Cargo.toml` as the numeric `X.Y.Z` base version.
3. Update `CHANGELOG.md` and add release notes in `.github/releases/<tag>.md`, then push the matching tag (`v0.3.0-rc.2` or `v0.3.0`). **Release Campfire** rejects `-dev` tags, validates versions and notes, runs core, cross-version, and desktop tests on both platforms, verifies the macOS bundle plist, and attaches `Campfire-Windows-x64.zip`, `Campfire-macOS-arm64.zip`, and `SHA256SUMS` to a draft. Prerelease tags are drafted with `--prerelease --latest=false` so they never replace the latest stable release.
4. Review the draft and test the downloads before publishing. Afterward, keep the development branch on the next `X.Y.Z-dev` version in manifests and lockfiles so local builds remain identifiable as development builds.

## Acknowledgments

Campfire is an independent fan project unaffiliated with Mega Crit. The app reads game artwork from your local installation.

## License

Campfire’s original code and artwork are available under the [MIT License](LICENSE). See [Third-Party Notices](THIRD_PARTY_NOTICES.txt) for dependencies. Slay the Spire artwork shown in the screenshots belongs to its respective owners and is excluded from Campfire’s MIT license.
