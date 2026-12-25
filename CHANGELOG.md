# Campfire Changelog

## 0.1.1

- Continue browsing healthy checkpoints when another save or index is damaged. Preserve unreadable labels in a read-only archive.
- Keep scanning other profiles after capture errors. Limit Java decoding time and delay retries for unchanged failures.
- Verify both game files after a restore and flag interrupted restores for manual recovery.
- Keep note drafts available after a failed save and show the error in the editor.
- Preserve unknown metadata fields in labels.json when editing notes or archiving and returning checkpoints.
- Run headless desktop tests and formatting checks on pull requests and builds.

## 0.1.0

- Capture, inspect, compare and restore local Slay the Spire checkpoints.
- Search by character, cards, relics, floor, seed and notes. Archive checkpoints and inspect illustrated decks.
- Discover Steam libraries on Windows and macOS and package desktop builds for both platforms.
