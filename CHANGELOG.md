# Campfire Changelog

## Unreleased

- Mark and find practice checkpoints independently of bookmarks and notes.
- Record successful checkpoint loads as replay starts. Link visits explicitly and compare observed outcomes from consecutive attempts.
- Preview run summaries and export text and CSV files without seeds, profiles, timestamps, notes or raw identifiers.
- Export a private collection as a portable checkpoint archive with labels and links between included captures.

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
