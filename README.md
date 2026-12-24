<img src="assets/campfire.svg" width="76" alt="Campfire logo">

# Campfire

Campfire automatically saves a local checkpoint history for **Slay the Spire** on Steam. Find the floor before a boss fight, see how your deck changed, or load an earlier checkpoint and try a different route.

Campfire works with the original game. It captures autosaves while it’s open, so you can revisit a saved room or combat state. It can’t rewind individual turns.

## Build and run

You’ll need the Steam version of Slay the Spire, stable Rust with Cargo, and the native build tools for your platform. The first build fetches a pinned revision of [Rune](https://github.com/anomalyco/rune) and the remaining dependencies.

| Platform | Build tools | Run from the repository root | Output |
| --- | --- | --- | --- |
| macOS | Xcode Command Line Tools | `bash build-mac.command` | `dist/Campfire.app` |
| Windows | Visual Studio C++ Build Tools and Windows SDK | `build-windows.cmd` | `dist\Campfire.exe` |

The macOS app is ad hoc signed. Windows has passed cross-platform type checking and still needs runtime testing. For development, run `cargo run --locked`.

## Your first run

1. Open Campfire and keep it running while you play. New checkpoints appear in **History** as the game saves.
2. Pick a character or search by card, relic, room, floor, seed, or note. Select a checkpoint to inspect HP, gold, deck, and relics.
3. Choose **Compare** and select a second checkpoint in the sidebar. Use **Swap sides** to reverse the comparison and **Done** to return to the deck.

### Load a checkpoint

> **Quit Slay the Spire and wait for Steam to finish syncing first.** Clicking **Load checkpoint** immediately replaces the original character and profile’s autosave and its backup. Keep a separate backup of saves you care about.

Campfire copies existing files into `Before restore`, verifies each write, and attempts rollback if a write fails. A notification shows the loaded floor and HP. Relaunch the game, choose the same profile, and select **Continue**.

If Campfire can’t verify that the game is closed, it stops the restore. Other Java applications can sometimes trigger this check.

## Explore a run

- **Run history** groups checkpoints by character, profile, seed, ascension, and daily challenge date. The newest run opens by default. Search expands matching runs. Repeated attempts with identical settings can appear together.
- **Comparison** pins the first checkpoint while you browse, search, or switch between History and Archived. Choose **From** or **To** above the list to replace either checkpoint. The table always compares HP, gold, cards, and relics side by side. The Relics icon represents the character’s starter relic, even if it was traded away. Hover over a changed item to inspect it. Right-click a checkpoint for **Compare from here** or **Compare with previous checkpoint**. The latter uses the preceding capture in the same group, including archived and filtered entries.
- **Same run** shows an HP or gold graph spanning the selected checkpoints in capture order, including filtered and archived captures. Each dot represents a checkpoint, so a floor can appear more than once. With intermediate checkpoints, switch between **Changes** and **Floor by floor**. Changes are inferred from snapshots, so replaying a floor or replacing a card with an upgraded copy can affect the result.
- **Different runs** compares two independent snapshots without a graph or timeline. Campfire groups captures by character, profile, seed, ascension, and daily date. Autosaves lack a unique run ID, so repeated attempts with identical settings can appear together.
- **Deck views** default to illustrated rows. Hover over a row or focus it with the keyboard to see the full card. The two icons beside Deck switch between rows and a grid of full cards. Duplicate cards stack with a count. Campfire remembers the view on this computer.
- **Deck and relics** support independent filters. Hover over a rarity or upgrade count to highlight matching items. Click to filter, then click again to reset. Rarity totals include duplicate cards. Unique entries group cards by name, upgrade level, and saved value.
- **Previews** open on hover or keyboard focus for illustrated rows and relics. Campfire reads English text, art, frames, and fonts from your local game installation. When artwork is unavailable, Campfire uses built-in character emblems, a card icon, and a pendant beside relic names. Unknown items retain their save IDs. Card previews show out-of-combat values.
- **Notes** are searchable and limited to 100 characters. Right-click a checkpoint to add or edit one. Clear the text and choose **Remove note** to delete it.

| Action | macOS | Windows |
| --- | --- | --- |
| Search | ⌘F | Ctrl+F |
| Add or edit a note | ⌘N | Ctrl+N |
| Move between visible checkpoints | ↑ / ↓ | ↑ / ↓ |
| Clear focused search, reset filters, or close comparison | Esc | Esc |

## Manage checkpoints

**Archive checkpoint** moves an entry to **Archived**. Click **Undo** within five seconds or use **Return to history** later. Bulk archiving skips collapsed runs and checkpoints with notes. Archived files still take up disk space.

**Delete X checkpoints** in Archived permanently removes matching checkpoints in expanded runs and their notes after confirmation. There’s no Undo. Game saves and recovery copies stay intact. Campfire remembers deleted IDs so unchanged autosaves don’t reappear. Explicitly importing another copy can bring a checkpoint back.

**Open Campfire folder** opens the local data directory. It contains `Checkpoints`, `labels.json` for notes and archive state, and any recovery copies in `Before restore`. Timestamps are UTC. Campfire doesn’t sync this folder across devices.

## Finding Slay the Spire

Campfire checks Steam’s libraries automatically, including libraries on other drives. On Windows it reads Steam’s registry entries, then checks each library for the Slay the Spire manifest. On macOS it starts with Steam in Application Support.

If Campfire can’t find the game, click **Choose Folder…** and select the installation folder, such as `D:\SteamLibrary\steamapps\common\SlayTheSpire`. To change it later, use **File → Locate Game…**. Campfire remembers your choice in `game-folder.json` in the archive. If that location disappears, Campfire checks Steam again and retries every ten seconds while the game is missing. You can still browse archived checkpoints.

## Paths

- Archive on macOS — ~/Library/Application Support/Campfire
- Archive on Windows — %LOCALAPPDATA%\Campfire
- Default game folder on macOS — ~/Library/Application Support/Steam/steamapps/common/SlayTheSpire/SlayTheSpire.app/Contents/Resources
- Default game folder on Windows — %ProgramFiles(x86)%\Steam\steamapps\common\SlayTheSpire

Campfire reads a copy of each save using the Java runtime bundled with Slay the Spire. If the runtime is missing, verify the game files in Steam.

To transfer history and labels between machines, close Campfire and copy the entire archive to an empty destination. Do not overwrite an existing archive.

## Advanced configuration

All three environment variables are optional. Use absolute paths and restart Campfire after changing them.

| Variable | Purpose |
| --- | --- |
| `CAMPFIRE_HOME` | Stores checkpoints, preferences, and recovery copies in the specified folder. |
| `CAMPFIRE_GAME_PATH` | Selects a trusted Slay the Spire installation. Takes priority over the saved location and Steam discovery. Unset it to use the folder picker or automatic discovery. |
| `CAMPFIRE_TEST_SAVE` | Supplies a copy of a Watcher save for the integration test only. |

## Command line

Close the desktop app first. Both interfaces lock the same data directory. Run these commands from the repository root. The optional import copies verified SpireKeeper checkpoints, skips duplicates, and leaves the originals untouched.

```sh
cargo run --locked --manifest-path core/Cargo.toml -- list "Floor 14"
cargo run --locked --manifest-path core/Cargo.toml -- import "$HOME/Library/Application Support/SpireKeeper/Checkpoints"
```

Replace the arguments after `--` with `scan`, `watch`, `label ID "Heart practice"`, `clear ID`, `cleared`, or `recover ID`. Use the full ID from the first column of `list`. The CLI calls archiving `clear`. The command `restore ID --confirm` writes to the game’s matching profile. Only run it deliberately with the game closed.

## Development

```sh
cargo test --release --locked
cargo test --locked --manifest-path core/Cargo.toml
```

With the game installed, run `cargo test --release --locked -- --include-ignored` for asset and preview tests. For the save round-trip test, set `CAMPFIRE_TEST_SAVE` to the absolute path of a **copy** of a Watcher save and run `cargo test --locked --manifest-path core/Cargo.toml -- --include-ignored`. The test writes to a temporary directory.

### macOS icon

To regenerate the Dock and Finder icon after changing the campfire artwork, run `swift assets/Icon.swift target/Campfire.iconset`, then `iconutil -c icns -o assets/Campfire.icns target/Campfire.iconset` and rebuild the app.

Campfire is an independent fan project unaffiliated with Mega Crit. Game artwork and the game itself are not bundled.
