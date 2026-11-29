# Release notes

<a id="release-notes-rc17"></a>

## rc.17 · DRAFT, not released

TrainingRooms 0.2.0-rc.17 is the next build on rc.16. A player on a Switch reported clip editor and Ledge Trap faults. Eden film runs exposed a separate Kirby hat fault. The tables below show which fixes have run in Eden. Saved set-ups: the named lists have run in Eden in all three games; a set-up from a replay frame and the scenario marks have run on the third candidate.

**PENDING** marks every line that is not yet shown in Eden. The shipping build is `aa6a5ad0`: the third candidate `8d647ce9` plus two fixes, one to what the clip editor tells you and one to a frozen CPU Joker. A line that names the third candidate was shown on `8d647ce9` with all mods on, in the boots `rc17-smoke-yoga-6`, `rc17-smoke-xps-7` or `tut-8d647ce9-surface-13c`. The two editor refusals ran on `4736ea1d` and carry forward by diff. Joker and eight other buff kinds ran on the shipping file. For results carried from individual branches or the two earlier candidates (`c3c33d88` and `881f1983`), between those builds and the shipping build no line changed in Ledge Trap, the Kirby hats, the stage change, or the saving and loading of set-ups. The two last fixes changed files of the clip editor and of the scenario marks. The marks, Plus, Minus and a set-up from a replay frame were shown before those fixes, on the third candidate, and were not flown again. Nothing in rc.17 has run on a Switch.

### rc.17: draft status

As of 2026-11-29 17:05Z. The shipping build is `aa6a5ad0` on the build branch: the third candidate plus `0947ae56` (the clip editor says why, at once) and `485d9df6` (a CPU Joker no longer freezes after a load with Arsène). All checks pass. The third candidate was `8d647ce9`: the first candidate `c3c33d88` plus three merged fixes. `f697cee7` marks a tall fighter's ledge hang, such as Hero's, and splits the line the editor sends to the test bridge. `f7716177` shows the frame question's refusal once, not twice. `93b352e2` stops one press of Plus from stepping two marks. The second candidate, `881f1983`, had the first two. All checks pass. This table leaves the notes when the build ships.

| Part | Head | Review | On the build branch | Shown in Eden |
| --- | --- | --- | --- | --- |
| Clip editor fixes | `44481fbe` | PASS | Merged (`771206e3`); all checks pass | Yes, on its own head with mods off, and with all mods on on the first candidate: the question is asked, Just CPU switches the CPU, and the editor is drawn again (`rc17-smoke-yoga-3`). Again on the third candidate (`rc17-smoke-yoga-6`) |
| Ledge Trap fixes | `56701af0` | PASS | Merged (`92396752`); all checks pass | Yes, on the build of `5ae2e26c`; the two programs differ only inside the version footer. Again on the first candidate `c3c33d88`, Final Destination, and on the third candidate (`rc17-smoke-xps-7`; stills of `tut-8d647ce9-surface-13c`) |
| First Kirby hat | `0fab5d03`: the fix `b22eb67e` with the reviewer's correction `575fc4d3` | The correction passed review and its checks | Merged (`57b68743`); all checks pass | Falco and Mr. Game & Watch, on `b22eb67e` and on `0fab5d03` with all mods on. Falco again on the first candidate `c3c33d88` |
| Saved set-ups: named lists | `fa2dbc5a`: `b29d7b40` with the reviewer's three fixes | The fixes passed review | Merged with the two parts below | Yes, in Guard the Edge, on the build of `fa2dbc5a` with all mods on: runs `saved-proof-xps-5` and `saved-proof-xps-6`. In all three games on the first candidate (`rc17-smoke-yoga-2`) |
| Saved set-ups: from a replay frame | `b9e856e0` with the reviewer's correction `4c5cdc2c` | Held on one finding: a Ledge Trap frame lost the height of the platform under you. The correction passed the author's review; `f7716177` PASS | Merged with the row above; `f7716177` merged (`881f1983`) | On the first candidate the question opens, and a frame that fits no game is refused with no file made (`rc17-p23-surface-1`). A set-up made at an Off stage mark, loaded and started: on the second candidate and on the third candidate (`rc17-smoke-yoga-4`, `rc17-smoke-yoga-6`, `rc17-smoke-xps-7`). The refusal drawn once: checked by host tests, not yet seen in Eden |
| Saved set-ups: scenario marks | `059f5425` | PASS on the source at `1b61e598`; the tall-fighter fix `f697cee7` PASS | Merged with the rows above; `f697cee7` merged (`10ea89dc`), `93b352e2` merged (`8d647ce9`) | On the third candidate all three kinds of mark are drawn, and each press of Plus or Minus steps one mark (`rc17-smoke-yoga-6`, `rc17-smoke-xps-7`) |
| Saved set-ups, the three parts together | `6a9db6ee` | Each part as above | Merged (`01378428`); all checks pass | Each part as above |
| Tests and size gate on Windows | `3a29ee4c` | PASS | Merged (`7319a791`); all checks pass, on the XPS and natively on the Ally | Not applicable: the plugin's code does not change |
| The combined boot of the whole build, all mods on | `8d647ce9` | | All checks pass | Three boots of the first candidate (`rc17-smoke-yoga-1`, `rc17-smoke-yoga-2`, `rc17-smoke-yoga-3`) and one for the replay-frame part (`rc17-p23-surface-1`). Shown: the Ledge Trap hang on both ledges, the Falco first hat, set-ups loaded and started in all three games, the other-floor refusal, a stage change, Ledge Trap in a waiting room (by stills), the clip editor after Just CPU. The 100 read for 80 in the first boot was a follow-on of a row that had stopped, not a fault. Then two boots of the second candidate (`rc17-smoke-yoga-4`, `rc17-smoke-yoga-5`) and three of the third candidate (`rc17-smoke-yoga-6`, `rc17-smoke-xps-7`, `tut-8d647ce9-surface-13c`): the scenario marks with Plus and Minus, a set-up made from a replay frame then loaded and started, set-ups from an earlier boot, the clip editor and the Ledge Trap hang again. Not shown on any build: the frame question's refusal drawn once |

<a id="release-notes-rc17--changes"></a>

### rc.17: what was reported and what changed

The first five reports are from a Switch on rc.16, quoted or summarized below. The sixth is from film runs in Eden.

| Reported | What was wrong | What changed | Shown in Eden |
| --- | --- | --- | --- |
| Clip editor: "when we switch the character from the prompt that's when it isn't visible anymore", handheld and on the TV | After the switch the editor came back in a state the screen never drew. It still took L, Right and B. | The editor is drawn again as soon as the fighter has loaded. | Yes after Just CPU: docked, handheld mode and a waiting room. All mods **PENDING** |
| Clip editor: "it's also not applying the right fighters. It should prompt for p1 and or cpu as well as give the option to switch them later with a button combination" | The question could only keep or switch one fighter. | When the question opens, it names the capture's fighter for each role and offers only what applies: None, Just P1, Just CPU, Both. ZL+L and ZL+R switch later. What makes the question open is unchanged. | Yes for Just CPU and Both. None ran. The three-second check afterwards is **PENDING**. Just P1 alone **PENDING** |
| Clip editor: the other fighter turned into a yellow body while scrubbing | Yellow is an intangible hurtbox. Posing a frame inside an intangible move left the body intangible on every later frame. | The scrub resets the body's hit status before each pose. A frame whose move really is intangible still shows yellow. | Yes: the reported frame is grey |
| Ledge Trap: "it doesn't spawn them at the ledge itself but hovering near it" | The start point was in the air beside the ledge, and the CPU was held asleep there. | The CPU is dropped beside the ledge, catches it with the game's own catch and is held hanging. Ready counts only while it hangs. | Yes: Final Destination and Battlefield in Training, and a waiting room. Both ledges of Final Destination and a waiting room again on the first candidate `c3c33d88`; Final Destination again on the third candidate |
| Ledge Trap: "picking the side subsequently doesn't show them on either ledge. The cursor does go to the other side" | The sleeping body was moved through the stage's collision, and the stage's end stopped it. | A side change places the CPU again from scratch. Guard the Edge's side change does the same. | Yes: both directions on Final Destination, left to right on Battlefield, both in a waiting room. Left to right again on the first candidate `c3c33d88` and on the third candidate |
| Not from a Switch. Film runs in Eden: at Ready Hats 0 a Falco hat never came, then "Kirby hat could not be loaded" | For five hats the build waited for a part that loads only after the hat's source is asked for, and asked for the source afterwards. | It asks for the source first. The hats are Falco, Mr. Game & Watch, Wii Fit Trainer, Steve and Kazuya. | Yes: Falco and Mr. Game & Watch; Falco again on the first candidate `c3c33d88`. The other three **PENDING** |
| Not from a Switch. Test boots: a replay made on another stage showed no scenario marks and did not say why | The strip stayed empty when the stage did not fit | The strip reads “No scenario marks: another stage”, and “Finding scenario marks…” while it scans | The still shows the other-stage message and the bridge recorded the scan text, on the build of `4736ea1d` (the shipping build less the Joker fix), run `refusal-proof-yoga-1`; carried by diff |
| Not from a Switch. Test boots: when Make macro…, Make combo… or Make drill… could not run on a replay, the explanation came only after the menu closed | The explanation was drawn where the open menu covers it | It shows at once on the replay's own screen, and is not shown again after the menu closes | Yes for Make macro… while Guard the Edge runs, on the same build and run; carried by diff. Make combo… and Make drill… share that code and were not run |
| Not from a Switch. Test boots: with **Saves → Buffs on load** set to Arsène, loading a save state left a CPU Joker frozen. rc.16 has the fault too | After the buff was applied the CPU Joker had no status and did not act | The buff step hands the game the fighter's current status | Yes, on the shipping file (`rc17-buffs-surface-1`): Joker with Arsène, and eight more buff kinds, each acting after the load |

Found while proving the Ledge Trap fix, and fixed with it:

| Fault | Change |
| --- | --- |
| The hanging CPU let go every 6 seconds | The game's ledge timer is topped up while the CPU is held |
| A placement straight after a hang missed once | The game normally makes the CPU wait before it can grab the ledge again. That wait is cleared when the CPU is placed |

### rc.17: saved set-ups

New in Guard the Edge, Juggler and Ledge Trap. [Saved set-ups guide](guide/saved-setups.md). The named lists have run in Eden in Guard the Edge on Final Destination, on the build of `fa2dbc5a` with all mods on (runs `saved-proof-xps-5` and `saved-proof-xps-6`), and in all three games on the first candidate `c3c33d88` (`rc17-smoke-yoga-2`). A set-up from a replay frame and the scenario marks have run on the third candidate (`rc17-smoke-yoga-6`, `rc17-smoke-xps-7`).

| New | How | State |
| --- | --- | --- |
| A named list for each game and stage | **Saved set-ups** and **Save this set-up…**, right after **Set up…** in each game | Shown in Eden in all three games: two saves and the list in Guard the Edge; a save and a load in Juggler and Ledge Trap on the first candidate |
| Load, Rename, Duplicate, Delete | On a file's own screen; the five used last come first | Shown in Eden: Load, then Start puts both fighters at the saved starts with the CPU at 80%; Rename, Duplicate and Delete |
| A set-up from a replay frame | ZL+A or ZR+A in the clip editor (GameCube: Z+A), pick a game the frame fits, name it. On a mark, that mark's game is selected first; no mark is needed | Shown in Eden on the third candidate: ZL+A on an Off stage mark makes a Guard the Edge set-up, and Load then Start puts both fighters at its points. A refusal is shown on the first candidate |
| Scenario marks on the replay timeline | Off stage, Juggle and Ledge trap marks; Plus and Minus step through them | Shown in Eden on the third candidate: all three kinds of mark are drawn, and each press of Plus or Minus steps one mark |

| Rule | What it means |
| --- | --- |
| One game, one stage, one floor | A set-up loads only on the floor it was made on; otherwise a notice, and nothing changes |
| What a file keeps | Both starts, the CPU's percent and the start options. The CPU fighter stays a menu setting |
| A replay keeps no percent | A set-up made from a frame takes the game's CPU percent (Juggler: 60) |
| A replay made on another stage | Recordings made in rc.17 store their stage: checked by host tests, not yet seen in Eden. No fit: no marks, and ZL+A makes nothing |
| An older recording | It stores no stage and is judged by the floor check: where the fighters stood. Stages with the same main floor, such as Battlefield and Final Destination, are not told apart |
| Ledge Trap from a frame | Your start keeps the height of the platform you stood on |
| Where the files are | `sd:/ultimate/TrainingRooms/drill_setups/`; marks are cached in `replay_marks/` |

### rc.17: what you need

Unchanged from rc.16 (**PENDING**: confirm against the third candidate's plugin list).

| Thing | Upstream | Our fork | What the fork changes |
| --- | --- | --- | --- |
| Switch firmware | [latest](https://en-americas-support.nintendo.com/app/answers/detail/a_id/22525) | — | — |
| Atmosphère | [latest](https://github.com/Atmosphere-NX/Atmosphere/releases/latest) | [Atmosphère fork](https://git.syntaxbyexample.com/intpa/atmosphere-ro-cleanup-p1) | Unmaps plugin memory when loading fails. |
| Super Smash Bros. Ultimate | 13.0.5 | — | — |
| Skyline | [latest](https://github.com/skyline-dev/skyline/releases/latest) | none | — |
| ARCropolis | [latest](https://github.com/Raytwo/ARCropolis/releases/latest) | [ARCropolis fork](https://git.syntaxbyexample.com/intpa/ARCropolis) | Rebuilds damaged mod caches and refreshes lookup tables after mod changes. |

TrainingRooms needs neither libnro_hook nor libparam_hook.

### rc.17: install

1. Close Smash. Open `sd:/atmosphere/contents/01006A800016E000/romfs/skyline/plugins/`.
2. Copy `libtraining_rooms.nro` from the rc.17 download into that folder, replacing the previous copy.
3. Keep `manifest.json` and `SHA256SUMS.txt` on your computer to verify the download; keep settings and recordings in `sd:/ultimate/TrainingRooms/`.
4. Remove `libtraining_modpack.nro` (the old Training Modpack) if present. Never install both.
5. Optional: delete `libnro_hook.nro`. If you use FX Control, the tile cursor or dispatcher-backoff, first update them to [FX Control 0.3.1](https://git.syntaxbyexample.com/intpa/ssbu-fx-control/releases/tag/v0.3.1), [tile cursor 0.1.0+frame-repeat.2](https://git.syntaxbyexample.com/intpa/ssbu-tile-cursor/releases/tag/v0.1.0+frame-repeat.2) and [dispatcher-backoff 0.1.2](https://git.syntaxbyexample.com/intpa/ssbu-dispatcher-backoff/releases/tag/v0.1.2), which no longer ask for it.

Keep `libnro_hook.nro` or `libparam_hook.nro` only if another mod of yours needs it.

To update, replace only `libtraining_rooms.nro`. To uninstall, remove only that file and keep saved data. Saved set-ups made in rc.17 stay on the card.

### rc.17: what's new since rc.16

| Change | Read more |
| --- | --- |
| See the clip editor again after switching fighters from its question | [What changed](#release-notes-rc17--changes) |
| Answer None, Just P1, Just CPU or Both to the clip editor's fighter question | [Guide](guide/recording.md#fighter-mismatch) |
| Scrub without the other fighter staying yellow | [What changed](#release-notes-rc17--changes) |
| Start Ledge Trap with the CPU hanging on the ledge, on either side | [Guide](guide/ledge-trap.md) |
| Load the first hat at Ready Hats 0 (Falco and Mr. Game & Watch shown in Eden; Wii Fit Trainer, Steve and Kazuya **PENDING**) | [What changed](#release-notes-rc17--changes) |
| Save and load named set-ups in Guard the Edge, Juggler and Ledge Trap (shown in Eden in all three games) | [Guide](guide/saved-setups.md) |
| Make a set-up from a replay frame, and step through scenario marks (shown in Eden on the third candidate) | [Guide](guide/saved-setups.md#make-a-set-up-from-a-replay) |
| See on the strip why a replay has no scenario marks, and see at once why Make macro… could not run | [What changed](#release-notes-rc17--changes) |
| Load a save state with Buffs on load set to Arsène without freezing a CPU Joker | [What changed](#release-notes-rc17--changes) |

### rc.17: tested on

| Feature | Hardware (Switch) | Eden |
| --- | --- | --- |
| The clip editor after a fighter switch | no | yes, mods off; with all mods on after Just CPU, on the first candidate (`rc17-smoke-yoga-3`) and on the third candidate (`rc17-smoke-yoga-6`) |
| None, Just P1, Just CPU, Both | no | yes for Just CPU and Both; the three-second check after None is **PENDING**; Just P1 alone **PENDING** |
| Scrubbing no longer leaves a yellow body | no | yes |
| Ledge Trap: the CPU hangs on the ledge | no | yes: Final Destination, Battlefield, a waiting room; both ledges of Final Destination and a waiting room also on the first candidate (`rc17-smoke-yoga-2`); Final Destination also on the third candidate (`rc17-smoke-xps-7`) |
| Ledge Trap: the other side | no | yes: the same stages |
| First Kirby hat at Ready Hats 0 | no | yes: Falco, Mr. Game & Watch; Falco also on the first candidate `c3c33d88`; three hats **PENDING** |
| Saved set-ups: two saves, the list, Load then Start | no | yes: Guard the Edge on Final Destination (`saved-proof-xps-5`, `saved-proof-xps-6`); again on the first candidate (`rc17-smoke-yoga-2`); one save, the list and Load then Start on the third candidate, read from stills (`tut-8d647ce9-surface-13c`) |
| Saved set-ups: Rename, Duplicate, Delete | no | yes (`saved-proof-xps-6`) |
| Saved set-ups: Save with nothing to save is refused | no | yes, in Juggler and in a waiting room (`saved-proof-xps-5`) |
| Saved set-ups in a waiting room | no | the list opens there; a save and a load there **PENDING** |
| Saved set-ups in Juggler and Ledge Trap: save, Load then Start | no | yes, on the first candidate (`rc17-smoke-yoga-1`, `rc17-smoke-yoga-2`) |
| Saved set-ups: a load on another floor is refused | no | yes, on the first candidate, with a file edited to name another floor (`rc17-smoke-yoga-2`) |
| Saved set-ups: files from an earlier boot load | no | yes, on the first candidate: the two files of `saved-proof-xps-6`, carried over byte for byte (`rc17-smoke-yoga-2`); again on the third candidate (`rc17-smoke-yoga-6`) |
| The other saved-file lists keep their order (layouts, save states, macros, recordings) | no | yes (`saved-proof-xps-6`) |
| A set-up from a replay frame | no | yes, on the third candidate: made at an Off stage mark for Guard the Edge, then Load and Start (`rc17-smoke-yoga-6`, `rc17-smoke-xps-7`). A frame no game fits is refused, on the first candidate (`rc17-p23-surface-1`) |
| The frame question's refusal is drawn once | no | not yet seen in Eden; checked by host tests |
| Scenario marks, Plus and Minus | no | yes, on the third candidate: all three kinds drawn; ten presses of Plus and one of Minus each stepped one mark (`rc17-smoke-yoga-6`), and again in `rc17-smoke-xps-7` |
| Recordings made in rc.17 store their stage | no | not yet seen in Eden; checked by host tests. Older recordings use the floor check |
| The strip says why a replay has no marks | no | yes, on the build of `4736ea1d` (`refusal-proof-yoga-1`); carried by diff to the shipping build |
| Make macro… that cannot run says why at once | no | yes, on the same build and run; carried by diff. Make combo… and Make drill… were not run |
| Buffs on load: a CPU Joker with Arsène acts after a load | no | yes, on the shipping file (`rc17-buffs-surface-1`) |
| Buffs on load: the other eight kinds | no | yes, on the shipping file: each fighter keeps a status and acts. Sephiroth's wing in the first seconds and Wario's waft were not confirmed by eye |
| The shipping build `aa6a5ad0` with all mods on | no | the Joker fix and the buffs only; everything else is carried from the candidates |

“No” means a passing run is unconfirmed for this release. A “yes” is from a part's own branch unless the row names another build or the shipping file. What is carried from the earlier candidates is said at the top of these notes.

### rc.17: size

Each fix is measured alone against rc.16, on its own branch. The saved set-ups parts were built on top of one another, so each of their rows says what it is measured against. The NRO file grows in steps of 4,096 B, so the parts do not add up.

| Part | Counted lines | NRO file | `.text` | `.bss` |
| --- | ---: | ---: | ---: | ---: |
| rc.16, the base | 211,583 | 5,451,776 B | 2,808,864 B | 1,716,904 B |
| Clip editor fixes | +242 | +4,096 B | +2,080 B (one commit before its head) | 0 |
| Ledge Trap fixes | +324 | +4,096 B | +3,424 B | +16 B |
| First Kirby hat | +11 | 0 | **PENDING** (+208 B before the reviewer's correction) | 0 |
| **The three fixes together**, merged (`57b68743`) | +577 | +8,192 B | +5,776 B | +16 B |
| Saved set-ups: named lists | +718 before the reviewer's fixes; with them **PENDING** | −8,192 B before the fixes and with them (`fa2dbc5a`); the merged head **PENDING** | −13,984 B before the fixes | +16 B before the fixes |
| Saved set-ups: from a replay frame | +634 on top of the named lists | +16,384 B on top of the named lists, together with the Ledge Trap fixes | not measured alone | +320 B, together with the Ledge Trap fixes' 16 B |
| Saved set-ups: scenario marks | +1,349 on top of the named lists | +16,384 B on top of the named lists | +15,040 B on top of the named lists | 0 |
| **Saved set-ups, the three parts together** (`6a9db6ee`), with the Ledge Trap fixes that branch carries | +3,110 | +24,576 B | +13,504 B | +336 B |
| Tests and size gate on Windows | 0 | 0 | 0 | 0 |
| The first candidate (`c3c33d88`) | +3,363 | +28,672 B | +15,920 B | +336 B |
| The second candidate (`881f1983`) | +3,404 | +28,672 B | +16,528 B | +336 B |
| The third candidate (`8d647ce9`) | +3,435 | +28,672 B | +16,816 B | +352 B |
| **rc.17, the shipping build** (`aa6a5ad0`) | +3,529 | +28,672 B | not measured for this file | not measured for this file |
| **rc.17, the totals** | 215,112 | 5,480,448 B | not measured | not measured |

- The named lists shrink the file because four sorting and reading routines are now shared by every saved-file list.
- Saved set-ups without the Ledge Trap fixes' 324 lines: +2,786 counted lines. The branch counts 214,693 lines of 214,693 granted. Its NRO is 5,476,352 B, sha256 `71d3805b37b07cb63ca23ee5e9886871455cae329e550fad56480e335c248408`.
- Of the +336 B of `.bss`, 280 B is the one slot that carries a ZL+A request to the game.
- The three fixes together count 212,160 lines of 212,180 granted. Their NRO is 5,459,968 B, sha256 `c3165686f1dc6ab9c95f73f1171516103ce1d9efcc87ca1d6df81f60848c7652`.
- With the Windows test changes merged (`7319a791`) the code is the same. That NRO's sha256 is `ce8fd971750ff970e8f6e9b41eaa0f8eb7a1cf3031fc8437113aa5333c54a9b2`; only the commit id it carries differs.
- The shipping build counts 215,112 lines of 215,115 granted. Its section sizes were posted only for a build made on another host, so they are left out.
- The file that ships, once it is tagged: `libtraining_rooms.nro`, 5,480,448 B, sha256 `5175a45a6ec32a7ea12ba95ad663b003fa8811fc7e8fa805bd4ee0738af5b3c1`, built on the XPS. Its menu footer reads `0.2.0-rc.17 · rc17 aa6a5ad0`.
- The third candidate's file: sha256 `c329daea945bd5fdae8b6d6fba437a900717597d8eba8d03a95ded3779d6a0d6`, footer `0.2.0-rc.17 · rc17 8d647ce9`. The build of `4736ea1d`, on which the clip editor's new texts were checked: 5,476,352 B, sha256 `d9cad81a71fa7d86eded3b6afe773071b01be2c91a890b3ea1f10d8689efb818`.
- A build of `aa6a5ad0` made on the Ally has another sha256, `c4d6c32941cae5baafbcb728fb771606a00ba31adae5f92de97574a8bbece24c`, because it embeds Windows source paths. It flew the first Joker check (`rc17-jokerfix-yoga-1`) and is not the released file.
- The earlier candidates' files have the same size. The first: sha256 `8d098e29359fc8a565e89729bdde7d6a13843594776cb6fb25293c58d885f074`, footer `0.2.0-rc.17 · rc17 c3c33d88`. The second: sha256 `e94f40c5d1047afb33f81e27ad427067caf149c6f8c6044c40f304a8dcd9ec75`, footer `0.2.0-rc.17 · rc17 881f1983`. Against the second, the third candidate's `.text` is 288 B larger and its `.bss` 16 B larger.
- Before the version was raised, the same source built to sha256 `784a119c3194b7c8b368a0d5f7e24f264a80a71f5bac8e0f11179df7bd0de376`. Raising it made `.text` 16 B shorter.

### rc.17: known limits

- **A freeze is not fixed.** In one Eden test run of rc.16, swapping Player 1 from a Kirby wearing a copy hat to another fighter through Player Character froze the game (Ready Fighters 2, Ready Hats 5). It did not happen again in six further attempts, five of them with the hat, and its cause is not known. It was never reported from a Switch. rc.17 does not change this.
- **Ledge Trap** was not run on Pokémon Stadium 2, Small Battlefield, Smashville or Town and City, and only with Mario (Simon in the waiting room). A fighter with a short ledge reach was not tried.
- **Clip editor**, not run: a Mii through Both; the question raised by changing track or capture inside the editor; B while a switch loads; the question from Play on a macro with the menu closed.
- **Kirby hats:** two cases were not run: both of the game's helper slots already held, and a lobby reset while a hat is loading.
- **Saved set-ups:** a stage whose floor moves can fail the floor match. A capture with more or fewer than two fighters gets no marks. The named lists were run on Final Destination only, with Mario. The other-floor refusal was shown with a file edited to name another floor, not with one saved on another floor. The frame question's refusal was shown before the fix that draws it once; that fix is checked by host tests and not yet seen in Eden.
- **Older recordings:** a recording made before rc.17 does not store its stage. Recordings from stages with the same main floor, such as Battlefield and Final Destination, are not told apart, so such a recording gets marks as if it were made on the stage in play. Recordings made in rc.17 store their stage; that is checked by host tests and not yet seen in Eden.
- **Buffs on load:** not run: Shulk's other Monado Arts, Wario's two lower waft levels, a buff applied to a fighter in the air, and most of the buffed fighters as Player 1.
- **Clip editor texts:** “No scenario marks: stage unreadable” was not seen in Eden; it goes through the same code as the text for another stage.

<a id="release-notes-rc16"></a>

## rc.16 · November 28, 2026

TrainingRooms 0.2.0-rc.16 is the November 28, 2026 fix build on rc.15 for players practising against the CPU and editing recordings. It needs one plugin fewer. It has not been tested on a Switch yet.

### What you need

| Thing | Upstream | Our fork | What the fork changes |
| --- | --- | --- | --- |
| Switch firmware | [latest](https://en-americas-support.nintendo.com/app/answers/detail/a_id/22525) | — | — |
| Atmosphère | [latest](https://github.com/Atmosphere-NX/Atmosphere/releases/latest) | [Atmosphère fork](https://git.syntaxbyexample.com/intpa/atmosphere-ro-cleanup-p1) | Unmaps plugin memory when loading fails. |
| Super Smash Bros. Ultimate | 13.0.5 | — | — |
| Skyline | [latest](https://github.com/skyline-dev/skyline/releases/latest) | none | — |
| ARCropolis | [latest](https://github.com/Raytwo/ARCropolis/releases/latest) | [ARCropolis fork](https://git.syntaxbyexample.com/intpa/ARCropolis) | Rebuilds damaged mod caches and refreshes lookup tables after mod changes. |

libnro_hook and libparam_hook are not needed.

### Install

1. Close Smash. Open `sd:/atmosphere/contents/01006A800016E000/romfs/skyline/plugins/`.
2. Copy `libtraining_rooms.nro` from the rc.16 download into that folder, replacing the previous copy.
3. Keep `manifest.json` and `SHA256SUMS.txt` on your computer to verify the download; keep settings and recordings in `sd:/ultimate/TrainingRooms/`.
4. Remove `libtraining_modpack.nro` (the old Training Modpack) if present. Never install both.
5. Optional: delete `libnro_hook.nro`. If you use FX Control, the tile cursor or dispatcher-backoff, first update them to [FX Control 0.3.1](https://git.syntaxbyexample.com/intpa/ssbu-fx-control/releases/tag/v0.3.1), [tile cursor 0.1.0+frame-repeat.2](https://git.syntaxbyexample.com/intpa/ssbu-tile-cursor/releases/tag/v0.1.0+frame-repeat.2) and [dispatcher-backoff 0.1.2](https://git.syntaxbyexample.com/intpa/ssbu-dispatcher-backoff/releases/tag/v0.1.2), which no longer ask for it.

TrainingRooms no longer uses `libnro_hook.nro`, and never used `libparam_hook.nro`. Keep either file only if another mod of yours needs it.

To update, replace only `libtraining_rooms.nro`. To uninstall, remove only that file and keep saved data.

### What's new since rc.15

| Change | Read more |
| --- | --- |
| Run without `libnro_hook.nro` | [Install](#install) |
| Refuse a Tech practice Set or Random start that reaches no surface | [Guide](guide/tech-practice.md) |
| Draw every hitbox overlay box without waiting on the plugin | [Menu](menu/display-and-controls.md#hitbox-visualization) |
| Hold less memory while a live match is recorded | [Guide](guide/recording.md) |
| Practise Ledge Trap against CPU ledge options | [Menu](menu/practice-games.md#ledge-trap) |
| Record detected cut files for troubleshooting | [Guide](guide/troubleshooting.md#where-the-logs-are-and-what-to-send) |

### Tested on

| Feature | Hardware (Switch) | Eden |
| --- | --- | --- |
| Run without `libnro_hook.nro` | no | yes |
| Refuse a Tech practice Set or Random start that reaches no surface | no | yes |
| Draw every hitbox overlay box without waiting on the plugin | no | yes |
| Hold less memory while a live match is recorded | no | yes |
| Ledge Trap practice | no | yes |
| Cut-file diagnostic boot | no | yes |

“No” means a passing run is unconfirmed for this release.

### Known limits

- No successful tech was produced in the Eden runs of Tech practice with a Set start; launches and grading ran.
- When scrubbing a recording without pose data, you see only the fighters’ recorded positions. [Practice restrictions](RESTRICTIONS.md).

The TrainingRooms menu footer shows the release and build.

<a id="release-notes-rc15"></a>

## rc.15 · November 27, 2026

[Download TrainingRooms rc.15](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.15).

TrainingRooms 0.2.0-rc.15 is the November 27, 2026 hardware-tested release for players editing recordings, practising against the CPU, and using practice tools.

### What you need

| Thing | Upstream | Our fork | What the fork changes |
| --- | --- | --- | --- |
| Switch firmware | [latest](https://en-americas-support.nintendo.com/app/answers/detail/a_id/22525) | — | — |
| Atmosphère | [latest](https://github.com/Atmosphere-NX/Atmosphere/releases/latest) | [Atmosphère fork](https://git.syntaxbyexample.com/intpa/atmosphere-ro-cleanup-p1) | Unmaps plugin memory when loading fails. |
| Super Smash Bros. Ultimate | 13.0.5 | — | — |
| Skyline | [latest](https://github.com/skyline-dev/skyline/releases/latest) | none | — |
| ARCropolis | [latest](https://github.com/Raytwo/ARCropolis/releases/latest) | [ARCropolis fork](https://git.syntaxbyexample.com/intpa/ARCropolis) | Rebuilds damaged mod caches and refreshes lookup tables after mod changes. |

### Install

1. Close Smash. Open `sd:/atmosphere/contents/01006A800016E000/romfs/skyline/plugins/`.
2. Put libnro_hook.nro there if missing.
3. Copy `libtraining_rooms.nro` from this download into that folder, replacing the previous copy.
4. Keep `manifest.json` and `SHA256SUMS.txt` on your computer to verify the download; keep settings and recordings in `sd:/ultimate/TrainingRooms/`.
5. Remove `libtraining_modpack.nro` (the old Training Modpack) if present. Never install both.

libparam_hook is not needed (an older page said it was; you can keep or remove it).

To update, replace only `libtraining_rooms.nro`. To uninstall, remove only that file and keep shared hooks and saved data.

### What's new since rc.13

| Change | Read more |
| --- | --- |
| <a id="release-notes-rc15--install-5"></a><a id="release-notes-rc15--record-works-while-an-ai-plays-player-1"></a>Record while an AI controls Player 1 | [Guide](guide/recording.md) |
| Switch recorded fighters after loading finishes | [Guide](guide/recording.md) |
| Return fighters to their spots after scrubbing a pose | [Guide](guide/recording.md) |
| Scrub recorded poses on matching fighters | [Guide](guide/recording.md) |
| Move the playhead freely or snap In to a move | [Guide](guide/recording.md) |
| <a id="release-notes-rc15--install-4"></a>Trim recordings and edit clips over the game | [Guide](guide/recording.md) |
| <a id="release-notes-rc15--combo-reader-through-a945b0c1"></a>Save named grabs and throws | [Guide](guide/combos.md) |
| <a id="release-notes-rc15--the-input-display"></a>Scroll back through the input display | [Guide](guide/frame-strip.md) |
| Stop the practice partner in waiting rooms | [Guide](guide/waiting-rooms.md) |
| Back out of a chain without saving | [Guide](guide/combos.md) |
| Show the active recording role | [Guide](guide/recording.md) |
| Edit clips and practise input drills | [Guide](guide/recording.md) |
| Explain loading and extra fighter groups | [Guide](menu/fighters-and-stages.md#loading) |
| Clarify what L+R+A does in Training | [Guide](guide/controls.md) |
| Read the CPU-first setup order in Guard the Edge | [Guide](guide/guard-the-edge.md) |
| Count Tech practice attempts with factory launch settings | [Guide](guide/tech-practice.md) |

<a id="release-notes-rc15--fixed-build"></a>

### Tested on

| Feature | Hardware (Switch) | Eden |
| --- | --- | --- |
| Record while an AI controls Player 1 | yes | yes |
| Switch recorded fighters after loading finishes | yes | no |
| Return fighters to their spots after scrubbing a pose | yes | no |
| Scrub recorded poses on matching fighters | yes | yes |
| Move the playhead freely or snap In to a move | yes | yes |
| Trim recordings and edit clips over the game | yes | yes |
| Save named grabs and throws | yes | no |
| Scroll back through the input display | yes | yes |
| Stop the practice partner in waiting rooms | yes | yes |
| Back out of a chain without saving | yes | no |
| Show the active recording role | yes | yes |
| Edit clips and practise input drills | yes | yes |
| Explain loading and extra fighter groups | yes | no |
| Clarify what L+R+A does in Training | yes | no |
| Read the CPU-first setup order in Guard the Edge | yes | yes |
| Count Tech practice attempts with factory launch settings | yes | yes |

### Known limits

- Some hitbox-overlay hooks can wait on a plugin lock. The docs audit found this; it was not seen in play, and a fix is in progress for the next build.
- When scrubbing a recording without pose data, you see only the fighters’ recorded positions. [Practice restrictions](RESTRICTIONS.md).


<a id="release-notes-rc13"></a>

## rc.13 · November 14, 2026

[Download, installation steps, changes and testing for v0.2.0-rc.13](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.13).

<a id="release-notes-rc12"></a>

## rc.12 · November 13, 2026

[Download, installation steps, changes and testing for v0.2.0-rc.12](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.12).

<a id="release-notes-rc9"></a>

## rc.9 · November 2026

For players sharing controller shortcuts with Online Deluxe 0.10.5 and CPU Pilot 0.2.4.

### What you need

| Thing | Upstream | Our fork | What the fork changes |
| --- | --- | --- | --- |
| Switch firmware | [latest](https://en-americas-support.nintendo.com/app/answers/detail/a_id/22525) | — | — |
| Atmosphère | [latest](https://github.com/Atmosphere-NX/Atmosphere/releases/latest) | [Atmosphère fork](https://git.syntaxbyexample.com/intpa/atmosphere-ro-cleanup-p1) | Unmaps plugin memory when loading fails. |
| Super Smash Bros. Ultimate | 13.0.5 | — | — |
| Skyline | [latest](https://github.com/skyline-dev/skyline/releases/latest) | none | — |
| ARCropolis | [latest](https://github.com/Raytwo/ARCropolis/releases/latest) | [ARCropolis fork](https://git.syntaxbyexample.com/intpa/ARCropolis) | Rebuilds damaged mod caches and refreshes lookup tables after mod changes. |

### Install

1. Close Smash. Open `sd:/atmosphere/contents/01006A800016E000/romfs/skyline/plugins/`.
2. Keep the shared hook plugins in that folder. Remove `libtraining_modpack.nro` if present.
3. Copy your release's `libtraining_rooms.nro` there. Replace the previous copy to update.
4. Keep your settings and recordings in `sd:/ultimate/TrainingRooms/`.

To uninstall, remove only `libtraining_rooms.nro`. Keep saved data and shared hooks.

### What changed

| Change | Read more |
| --- | --- |
| Keep D-pad chords separate from Online Deluxe menu navigation | [Guide](guide/controls.md) |
| Suppress TrainingRooms chords when both GameCube triggers are held | [Guide](guide/controls.md) |
| Refuse Play on Player 1 and Quick Reset while CPU Pilot controls Player 1 | [Guide](guide/recording.md) |

### Tested on

| Feature | Hardware | Eden |
| --- | --- | --- |
| D-pad chord separation | no | no |
| Suppress TrainingRooms chords when both GameCube triggers are held | no | no |
| CPU Pilot shortcut refusals | no | no |

A passing run on rc.9 is unconfirmed. Eden verified D-pad separation on rc.10 and rc.11, and CPU Pilot shortcut refusals on rc.10.

### Known limits

- Close the TrainingRooms menu before choosing Leave Battle in Quickplay.
- [Practice restrictions](RESTRICTIONS.md)

<a id="release-notes-rc8"></a>

## rc.8 · November 2026

For players changing input display and game speed during practice.

### What you need

| Thing | Upstream | Our fork | What the fork changes |
| --- | --- | --- | --- |
| Switch firmware | [latest](https://en-americas-support.nintendo.com/app/answers/detail/a_id/22525) | — | — |
| Atmosphère | [latest](https://github.com/Atmosphere-NX/Atmosphere/releases/latest) | [Atmosphère fork](https://git.syntaxbyexample.com/intpa/atmosphere-ro-cleanup-p1) | Unmaps plugin memory when loading fails. |
| Super Smash Bros. Ultimate | 13.0.5 | — | — |
| Skyline | [latest](https://github.com/skyline-dev/skyline/releases/latest) | none | — |
| ARCropolis | [latest](https://github.com/Raytwo/ARCropolis/releases/latest) | [ARCropolis fork](https://git.syntaxbyexample.com/intpa/ARCropolis) | Rebuilds damaged mod caches and refreshes lookup tables after mod changes. |

### Install

1. Close Smash. Open `sd:/atmosphere/contents/01006A800016E000/romfs/skyline/plugins/`.
2. Keep the shared hook plugins in that folder. Remove `libtraining_modpack.nro` if present.
3. Copy your release's `libtraining_rooms.nro` there. Replace the previous copy to update.
4. Keep your settings and recordings in `sd:/ultimate/TrainingRooms/`.

To uninstall, remove only `libtraining_rooms.nro`. Keep saved data and shared hooks.

<a id="release-notes-rc8--a-rare-freeze-as-the-menu-closes"></a>

### What changed

| Change | Read more |
| --- | --- |
| Toggle the input display with R and D-pad Down | [Guide](guide/frame-strip.md) |
| Hold R and D-pad Up, then press Left or Right to change speed | [Guide](guide/game-speed.md) |
| Show the current speed when it differs from normal | [Guide](guide/game-speed.md) |
| Show the build name in the menu footer | [Guide](guide/using-the-menu.md) |
| Refuse Record while CPU Pilot controls Player 1 | [Guide](guide/recording.md) |
| Close the menu without freezing | [Guide](guide/using-the-menu.md) |

### Tested on

| Feature | Hardware | Eden |
| --- | --- | --- |
| Toggle the input display with R and D-pad Down | no | yes |
| Hold R and D-pad Up, then press Left or Right to change speed | no | yes |
| Show the current speed when it differs from normal | no | yes |
| Show the build name in the menu footer | no | yes |
| Refuse Record while CPU Pilot controls Player 1 | no | yes |
| Close the menu without freezing | no | no |

“No” means a passing run is unconfirmed for this release.

### Known limits

- Recording is unavailable while CPU Pilot drives Player 1.
- [Practice restrictions](RESTRICTIONS.md)

<a id="release-notes-rc6"></a>

## rc.6 · November 2026

For players drilling combos and cycling through practice partners.

### What you need

| Thing | Upstream | Our fork | What the fork changes |
| --- | --- | --- | --- |
| Switch firmware | [latest](https://en-americas-support.nintendo.com/app/answers/detail/a_id/22525) | — | — |
| Atmosphère | [latest](https://github.com/Atmosphere-NX/Atmosphere/releases/latest) | [Atmosphère fork](https://git.syntaxbyexample.com/intpa/atmosphere-ro-cleanup-p1) | Unmaps plugin memory when loading fails. |
| Super Smash Bros. Ultimate | 13.0.5 | — | — |
| Skyline | [latest](https://github.com/skyline-dev/skyline/releases/latest) | none | — |
| ARCropolis | [latest](https://github.com/Raytwo/ARCropolis/releases/latest) | [ARCropolis fork](https://git.syntaxbyexample.com/intpa/ARCropolis) | Rebuilds damaged mod caches and refreshes lookup tables after mod changes. |

### Install

1. Close Smash. Open `sd:/atmosphere/contents/01006A800016E000/romfs/skyline/plugins/`.
2. Keep the shared hook plugins in that folder. Remove `libtraining_modpack.nro` if present.
3. Copy your release's `libtraining_rooms.nro` there. Replace the previous copy to update.
4. Keep your settings and recordings in `sd:/ultimate/TrainingRooms/`.

To uninstall, remove only `libtraining_rooms.nro`. Keep saved data and shared hooks.

<a id="release-notes-rc6--fighters-load-hot"></a>

### What changed

| Change | Read more |
| --- | --- |
| Practise an ordered sequence of combos | [Guide](guide/combos.md) |
| Save the combo you just landed | [Guide](guide/combos.md) |
| Open the recording pop-up over the match | [Guide](guide/recording.md) |
| Switch faster between ready fighters | [Guide](guide/fighter-cycles.md) |
| Apply cycle order changes immediately | [Guide](guide/fighter-cycles.md) |
| Select extra CPUs from the cycle list | [Guide](guide/fighter-cycles.md) |
| Tell whether a Mii is identical to an existing entry | [Guide](guide/mii.md) |
| Keep waiting-room practice partners between visits | [Guide](guide/waiting-rooms.md) |
| Set the practice CPU's level | [Guide](menu/cpu.md) |

### Tested on

| Feature | Hardware | Eden |
| --- | --- | --- |
| Practise an ordered sequence of combos | no | yes |
| Save the combo you just landed | no | yes |
| Open the recording pop-up over the match | no | yes |
| Switch faster between ready fighters | no | yes |
| Apply cycle order changes immediately | no | yes |
| Select extra CPUs from the cycle list | no | yes |
| Tell whether a Mii is identical to an existing entry | no | yes |
| Keep waiting-room practice partners between visits | no | yes |
| Set the practice CPU's level | no | yes |

“No” means a passing run is unconfirmed for this release.

### Known limits

- Cold fighter switches can take longer than switches between ready fighters.
- [Practice restrictions](RESTRICTIONS.md)

<a id="release-notes-rc5"></a>

## rc.5 · November 2026

Withdrawn before console play. Its recording tools shipped in rc.6.

### Install

There is no public rc.5 download. For a playable build, follow the [current release installation steps](CURRENT-RELEASE.md#install).

### What changed

| Change | Read more |
| --- | --- |
| See both fighters' inputs and combo timing on the frame strip | [Guide](guide/frame-strip.md) |
| Record named macros and play them on either fighter | [Guide](guide/recording.md) |
| Chain recordings and edit combo sequences | [Guide](guide/combos.md) |
| Bind a save to the recording pop-up | [Guide](guide/save-states.md) |
| Migrate old save slots into named files | [Guide](guide/save-states.md) |

### Tested on

| Feature | Hardware | Eden |
| --- | --- | --- |
| See both fighters' inputs and combo timing on the frame strip | no | no |
| Record named macros and play them on either fighter | no | no |
| Chain recordings and edit combo sequences | no | no |
| Bind a save to the recording pop-up | no | no |
| Migrate old save slots into named files | no | no |

“No” means a passing run is unconfirmed for this release.

### Known limits

- Sequence drills and saving the last combo arrived in [rc.6](#release-notes-rc6).
- [Practice restrictions](RESTRICTIONS.md)

<a id="release-notes-rc3.1"></a>

## rc.3.1 · November 6, 2026

[Download, installation steps, changes and testing for v0.2.0-rc.3.1](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.3.1).

<a id="release-notes-rc3"></a>

## rc.3 · November 5, 2026

[Download, installation steps, changes and testing for v0.2.0-rc.3](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.3).

<a id="release-notes-rc2"></a>

## rc.2 · November 5, 2026

[Download, installation steps, changes and testing for v0.2.0-rc.2](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.2).

<a id="release-notes-rc1"></a>

## rc.1 · November 5, 2026

[Download, installation steps, changes and testing for v0.2.0-rc.1](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.1).

<a id="release-notes-rc0"></a>

## 0.1.0 · November 4, 2026

[Download, installation steps, changes and testing for v0.1.0](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.1.0).
