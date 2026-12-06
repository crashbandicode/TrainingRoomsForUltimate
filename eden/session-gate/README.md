# Session Gate Eden proof packet

This packet is scoped to TrainingRooms Ultimate 13.0.5 and uses two single-seat boots. The audited reference is `2bbc02fa280794a8809da5654a4c12341b061a2b`. The playbook pin is `676d2cfe339bbd6f600129319639ad45ddeb1825`.

| Boot / row | Required evidence |
| --- | --- |
| Training / training-reset | A moving CPU take is active before L+R+A. Same-boot bridge reads show capture cleared, the CPU back at its initial coordinates and the library idle. File hashes match and the log records TrainingReset. |
| Training / training-quit | A fresh CPU take is active before Quit Training. Native Training CSS precedes the Mario/Kazuya visit. Re-entry and the reopened library are idle and file hashes match. The re-entry stage load runs with Training Hazards Off. |
| Training / ko-fixture | Native Save creates a named two-role binding and native Load places it. Save States and Auto-load on death both remain On. Infinite Shield writes zero in Training and the real R+Up popup applies 1/2. The Hazards Off StageLoad loan and the distinct Training slow-slot held/original words are captured through return to Main. |
| Training / local-smash-ko | Real pad input reaches a stock two-stock local VS against one CPU. P1 loses one stock and respawns; no SaveStateLoad or placement marker occurs and the save and recording files match. The first initialized fighter diagnostic shows original shield bits and Training speed values, and stock Hazards On. Review the film for CPU/stock identity, shield damage and break, Smashville's moving platform and the KO. |
| Local Wireless / waiting-reset | Stock Main opens Local Wireless and creates a one-occupant host room. The native Quick Reset discards a moving take and relocates it. Same-boot reads and both position/log samples corroborate the restore. The library is idle and files match. |
| Local Wireless / waiting-end | Leave the solo waiting room while a fresh take is active. Pass through Rooms List and Main. Re-enter only from Local Wireless. Native room reads and the reopened library show idle on re-entry and files match. |

Full card lineup includes all mods, ARCropolis assets and matching bridge/tile plugins. The preload checks mounted plugin hashes, a private single-seat claimed profile, candidate NRO pin and muted volume before title load. Both takes use Eden's built-in recorder. Preserve each original MP4, screenshot, native receipt, runner log and console.

## Stock route calibration

Supply `--stock-route` when a qualified calibration exists for the pinned Training run. The JSON uses `schema: 1`, a `calibration` field identifying the approved same-lineup raw native capture and original film, bridge and tile `plugins` SHA-256s, the stock pad shoulder binding in `guard`, `walk` as -1 or 1 for the intended P1 walk-off, and a list of `steps`. Each step identifies one positively owned `ui` observation and one named real pad `press`. Copy stable fields only from the captured `ssbu.ui` reply. For picker screens add the matching settled `tile.cursor` fields in `tile`; record the native layout and relevant hovered or placed values. Omit boot and generation from the reusable gate. The runner fences boot, connection and native layout from current samples. Use a `capture` cue on stock two-stock rules with Hazards On, normal Smashville selection and CPU-ready CSS. The last key is `plus`, with P1 placed. The packet never dispatches input from an unqualified, ambiguous, wireless or Online screen. It sends at most 24 taps and checks a newly armed observation before every tap.

Collect calibration on an authorized offline stock run with the same bridge and tile provider. Retain the raw `ssbu.ui`/`tile.cursor` provider replies before each real controller input and frame the two-stock/Hazards On ruleset and the P1 + CPU slot in the built-in recorder. Replay the qualified sequence by supplying its JSON. Export the example from `test_stock.py --write-fixture` to inspect the schema. The example's identifiers are synthetic and the materializer rejects it for a pinned proof. The pinned playbook provides the Main and tile observations but contains no qualified forward stock-SMASH rules and CPU-slot route. Some frozen bridge revisions report only a generic Rules screen or picker hover, without a ruleset or CPU placement selector. The calibrated route uses native ruleset and slot fields. The attended route below uses same-step visual evidence for fields the bridge omits.

## Ice Climbers S-09

The Training boot runs five Ice Climbers rows after quit/re-entry and before the save and stock match setup. All use the same original real-controller segment. It moves the leader briefly to create separation and then presses the mapped attack once in each of three widely spaced windows.

- The human row selects Mario as CPU, then native P1 Ice Climbers. It verifies both roles and Nana in a fresh roster sample. The original film and raw evidence capture ordinary native partner timing as the control.
- The P1 record/play row retains the same fighters and pad segment. It qualifies P1 capture and commits the original P1 take, then watches the native Play P1 chord complete without manual attack inputs. Use the human control timing for both phases.
- The CPU row restores P1 Mario, selects CPU Ice Climbers, and applies the same segment while the native recording menu reports CPU capture. The active library entry must be new, belong to Ice Climbers and contain the exact three mapped attack edges and the directed stick pulse. After the native Play CPU chord, the CPU playback indicator and follow-through are collected with no human attack pressed.
- The reaction row puts the two fighters at a qualified grounded jab distance. A native P1 hit triggers CPU Forward Air in each trial. Compare the control with Aerial Drift unset to the trial with In as the sole direction. The native pad witness must isolate the drift contribution and the partner's later own input.
- The solo row temporarily enables Solo Popo for CPU, changes fighter and reselects Ice Climbers. The bridge must positively and freshly report Nana absent before and after the same CPU capture. The receipt includes both exact serialized mapped-frame sequences and their inner byte hashes. Chord timing outside the first and last nonneutral frame is excluded from this comparison.

Review the untrimmed native films for leader and partner pose and whether each actor's own stick motion and separate attack follow the observed human timing. A roster presence sample alone proves object existence. An absent Nana after intentional Solo Popo proves that control path; if there is no separately observed disappearance in the paired take, record natural partner loss as unverified. A masked movement without independent partner evidence, models occluding the follow-through, or a failed paired native-read witness leaves that subcase unverified. Use the candidate's native action diagnostics and frame/input receipt together with the film before completing the row.

For a live candidate whose harness is held in the detached worktree, pass `--source-tree /home/intpa/session-gate` (or the approved clean candidate checkout) to `materialize.py`. The packet source pin is validated against that exact checkout. The harness derives from the detached worktree. The solo waiting boot has no Ice Climbers rows.

## Attended stock Smash

The 00:53:22Z ruling permits a bounded, attended offline route. S-28's observed one-stock Battlefield route supplies the stock Rules Settings and CPU token controls below. The attended path starts from the current Main observation and collects fresh evidence for the required two-stock Smashville variation. Materialize with `--attended-stock --guard $Guard --walk $Walk`, using the admitted P1 pad's guard shoulder and a planned ledge direction. The runner operates only the mapped Eden P1 controller. Do not send separate controller input during the row.

Once `run` reaches `local-smash-ko`, inspect the current challenge from another terminal on that executor. Copy or open the original PNG identified in `still_path`. Describe what the still shows, including the currently selected item or cursor target. Submit one direction, A, B or Plus from the allowed set as appropriate. Use `abort` for an unexpected screen. Inspect the next challenge for every step. The runner re-reads native UI and available tile fields before sending the single pad tap; screen changes, provider disagreement, expired answers and Online/Local Wireless state block dispatch.

```powershell
& /usr/bin/python3 -I -B "$Repo/eden/session-gate/attend.py" "$Run/out/local-smash-ko"
& /usr/bin/python3 -I -B "$Repo/eden/session-gate/attend.py" "$Run/out/local-smash-ko" --id $ObservationId --press $Press --description $ObservedFocus
```

Use X from the stock Rulesets list to edit a selected preset. In Rules Settings, move from Style to Stock and set the count to 2 while keeping the seven-minute timer. Use `--witness stock-two-stock` on a still that shows the final stock count. Inspect the stock Advanced settings for Stage Hazards, set them to On if necessary, and use `--witness stock-hazards-on` on the still showing On. A single still showing both can use `--witness stock-rules-hazards-on`. Witness the values after editing and keep them through Start. The stock Rules Save action uses Plus. If Save opens Eden's modal naming applet, the runner checks that it is active with a stable, prefilled name, sends one stock Plus to keep that name and verifies closure. Choose the saved ruleset from its current Rulesets still.

On Stage Select, follow the current cursor on the Normal grid. S-28 used one fresh still per tile press, then selected its stage. Commit normal Smashville with A and `--witness stock-smashville`. On CSS, place P1 and the CPU and verify one CPU slot. The ordinary stick controls and the longer `css-left-long` and `css-down-left` pulses used by S-28 are available when the current still calls for them. Use `--witness stock-cpu-ready` on the final Plus and record the P1 and CPU fighters and CPU level. The runner allows up to 40 attended inputs, with 32 seconds for each answer and a 400-second route deadline. It retains native samples, challenge and response IDs, original stills, screenshot hashes and the built-in MP4. See the lane's S-28 receipt for the original captures used here.

The candidate records `[SessionGate] first_fighter` before the first native fighter callback in an initialized mode tuple. Save raw lines from the cold Training entry and from immediately before stock Start through respawn. Match the stock line to the bridge's `local_vs` mode and melee words. Require exact nonzero original shield f32 bits, identical rate code, update rate and step bits, and stock Hazard byte 1. A missing value or marker blocks that check. `first-native-vs-frame.json` keeps the exact lines and the separately timestamped earliest host poll. The bridge's latest fighter sample and aggregate speed meter cannot locate that first callback or read shield HP. `ko-fixture.json` records `slow_slot` release table/slot, held and original bytes and the StageLoad borrow and its release before the stock Start. No new hazard borrow is admitted during local VS.

In the original local Smash MP4, start with the rules, `stock-smashville` and `stock-cpu-ready` cues. Confirm one CPU slot, two stocks and motion of Smashville's normal central platform. At `native-p1-held-guard`, confirm an actual CPU hit on P1's intact shield and visible shield damage before the shield shatters and P1 enters the break stun. If the bridge emits named `GUARD_DAMAGE` and `GUARD_BREAK` statuses, use their samples as corroboration. Simple release, a body hit, loss of shield from passive drain alone, a KO, or a missed visual read leaves the shield requirement unverified. Keep the raw samples and full clip even if no break occurs in the bounded attempt.

## Commands after lane approval

Use `/usr/bin/pwsh -NoLogo -NoProfile -NonInteractive` and one logical command per call. The operator must provide an admitted build host, exact clean source `$CandidateTree` and `$CandidateCommit`, its diagnostic `$Nro` and shipped `$ShippedNro`, full card `$Card`, `$ProfileId` (the host name used by the playbook), and exclusive host admission. Use either `$StockRoute` or the attended pad settings. Set `$Lane` to `/home/intpa/smash-training-lobby/artifacts/phase23/session-gate` and `$Repo` to `/home/intpa/session-gate`. Use an exact local playbook checkout as `$Playbook`. The verified stamp is `/home/intpa/smash-training-lobby/artifacts/phase23/card-lineup/20261201-1249Z`. It includes Tile Cursor. The Eden host's base separately supplies its pinned read-only bridge and built-in recorder. Set `exclusive_host = true` in a run-owned copy of that host's normal base JSON, `$Admission`. If the build receipt uses a commit-suffixed diagnostic filename, copy the verified file to a fresh run-owned directory as `libtraining_rooms.nro` and check the copy against the recorded SHA-256. This is the only TrainingRooms plugin name used in the full-card boot.

```powershell
& /usr/bin/git -C $CandidateTree rev-parse HEAD
& cargo skyline build --release --features diag
Get-FileHash -Algorithm SHA256 -LiteralPath $Nro
& /usr/bin/python3 -I -B "$Repo/eden/session-gate/materialize.py" --boot training-and-ko --out "$Lane/pinned-training-and-ko" --playbook $Playbook --source-commit $CandidateCommit --nro $Nro --attended-stock --guard $Guard --walk $Walk
& /usr/bin/python3 -I -B "$Repo/eden/session-gate/materialize.py" --boot solo-waiting --out "$Lane/pinned-solo-waiting" --playbook $Playbook --source-commit $CandidateCommit --nro $Nro
& /usr/bin/python3 -I -B "$Playbook/tools/eden-runner/runner.py" dry-run "$Lane/pinned-training-and-ko/rows.json"
& /usr/bin/python3 -I -B "$Playbook/tools/eden-runner/runner.py" dry-run "$Lane/pinned-solo-waiting/rows.json"
```

Require `result = READY` and `packet_gate.result = OK` on each pinned packet. For the calibrated run use `--stock-route $StockRoute` in place of the three attended options. Use distinct labels for the two boots. Supply `$LocalInterface` as the booked non-loopback network interface for solo waiting. Keep `$Run` set to the absolute path printed by Prepare for the current boot. Verify Down released the first claim before starting the second boot.

```powershell
& /usr/bin/python3 -I -B "$Playbook/tools/eden-test/eden_test.py" go --prepare --from $Admission --no-lobby --host $ProfileId --owner $Owner --label $TrainingLabel --nro $Nro --card-lineup $Card --rows "$Lane/pinned-training-and-ko"
& /usr/bin/python3 -I -B "$Playbook/tools/eden-test/eden_test.py" go --prepare --from $Admission --network-interface $LocalInterface --host $ProfileId --owner $Owner --label $WaitingLabel --nro $Nro --card-lineup $Card --rows "$Lane/pinned-solo-waiting"
& /usr/bin/python3 -I -B "$Playbook/tools/eden-test/eden_test.py" check $Run
& /usr/bin/python3 -I -B "$Playbook/tools/eden-lifecycle/lifecycle.py" preflight "$Run/config.json"
& /usr/bin/python3 -I -B "$Playbook/tools/eden-lifecycle/lifecycle.py" reserve "$Run/config.json" --approver $Approver --execute
& /usr/bin/python3 -I -B "$Playbook/tools/eden-test/eden_test.py" up $Run
& /usr/bin/python3 -I -B "$Playbook/tools/eden-test/eden_test.py" run $Run
& /usr/bin/python3 -I -B "$Playbook/tools/eden-test/eden_test.py" down $Run
& /usr/bin/python3 -I -B "$Playbook/tools/eden-test/eden_test.py" report $Run
& /usr/bin/python3 -I -B "$Repo/eden/session-gate/scan.py" $ConsoleLog --window $ActivityStartSeconds $ActivityEndSeconds
& /usr/bin/python3 -I -B "$Playbook/tools/check/compliance.py" $CandidateTree --base 2bbc02fa280794a8809da5654a4c12341b061a2b --nro $ShippedNro --out "$Lane/candidate-compliance.md"
```

The structural rehearsals use synthetic or attended route manifests without a candidate target. Admission, on-device timing, first callback values, visible shield damage/break, stage behavior, every actual KO/room assertion and Down/release remain live evidence obligations.
