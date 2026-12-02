{% raw %}
# ARCropolis fork: what it changes

TrainingRooms v0.2.0 runs with [ARCropolis v4.1.2-patched.6](https://git.syntaxbyexample.com/intpa/ARCropolis/releases/tag/v4.1.2-patched.6),
upstream ARCropolis 4.1.2 plus the fork's changes below. Each release keeps everything the earlier ones changed.
Release pages: [the fork's releases](https://git.syntaxbyexample.com/intpa/ARCropolis/releases).

## patched.6 (November 30, 2026)

- Built on upstream 4.1.2.
- Updates come only from this fork's release list; an upstream build is never offered.
- Only a newer fork release with `release.zip` is offered.
- An update offer waits for the ARCropolis menus instead of stopping the boot before the title screen.

## patched.5 (November 28, 2026)

- A mod texture shorter than its 176-byte footer is refused instead of crashing the game (error 2-0069).
- A texture up to 175 bytes short loads correctly.
- The panic dialog's Details text ends where it should.

## patched.4 (November 28, 2026)

- A mod file larger than the game's buffer is refused instead of cut; the stock file loads.
- A stream file or cached patch whose size changed since boot is refused, not cut.
- Each refusal is logged to `sd:/ultimate/arcropolis/replace-errors.log`, even with file logging off.
- Other plugins can check this guarantee through `arcrop_refuses_cut_files`.

## patched.3 (November 13, 2026)

- `reject.log` is capped at 64 KiB, so repeated cache errors cannot fill the card.

## patched.2 (November 7, 2026)

- Shared-file tables are rebuilt when the mod list changes.
- Cached files are read completely and directory entries are checked before use.

## patched (November 7, 2026)

- Invalid cache files are rebuilt, and rejected copies are kept for inspection.
- After a cache error you can continue or close the game.
- The title screen shows the fork's version.

{% endraw %}
