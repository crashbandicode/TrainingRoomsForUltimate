# Session Gate Eden proof packet

Use the exact shipped TrainingRooms Ultimate release NRO and its original linked ELF for both SSBU 13.0.5 boots. The audited reference is `2bbc02fa280794a8809da5654a4c12341b061a2b`. The playbook pin for compliance is `676d2cfe339bbd6f600129319639ad45ddeb1825`. Use the approved runner and full card lineup, including mods, ARCropolis resources, bridge and Tile Cursor.

| Boot / rows | Required evidence |
| --- | --- |
| Training / reset, quit and external Load | A take is active before each real pad event. Native displacement and restored pose corroborate accepted reset and external Load. Native Training CSS precedes quit re-entry. Later capture, playback and library reads are idle and the relevant stored files match. The external Load uses a separately reserved, pad-created two-role save. |
| Training / Ice Climbers | Compare native human P1, P1 record and playback, CPU record and playback, and control versus fixed In Aerial Drift. Require native activity by both linked bodies, measurable input and action delay, separation, and a live present-to-absent transition while the same leader continues to act. Verify Solo Popo separately and compare fixed mapped input bytes with the paired take. |
| Training / CPU Lockout | Show stock CPU input before admission onstage and offstage, then 30 consecutive neutral delivered CPU polls in each case and resumed normal ownership after Stop. Preserve native pad and status observations and the film. |
| Training / native loans and local VS | Compare original shield, step, update and rate values with active Infinite Shield, 1/2 speed and first eligible offline VS values. Observe the exact slow-slot and StageLoad hazard bytes while held and restored. Collect an actual one-stock KO in each direction and show that the bound Training save never places either fighter in stock VS. |
| Local Wireless / reset | From stock Main, enter Local Wireless and create a one-occupant host room. The native L+R+A reset discards a moving P1 take and restores the original P1 position. Use fresh complete native Bridge v2 fighter responses within the same room visit. Verify idle library and unchanged stored files. |
| Local Wireless / close and re-entry | Leave the one-occupant host room during a fresh take. Native Room List and Main precede fresh Local Wireless re-entry. Room ownership, idle library state and unchanged file hashes corroborate discard. |

Both boots mute volume before title load and keep the GDB stub off. Configure persistent tracing before launch and use one entry-only once-per-game-frame point for frame counts. Retain raw point, address, register and byte receipts, native bridge observations, runner and console logs and the original untrimmed MP4s from Eden's built-in recorder. Keep one input driver, using stock offline routes. When a usable guest encounters a recoverable route error, retain the failed interval and retry on the same boot. Record an incomplete observation as unverified.

Capture the earliest eligible native VS values and the independently fresh bridge response as separate receipts. Correlate native `local_vs` and initialized mode facts. For shields, require `GUARD_DAMAGE` followed by a native `GUARD_BREAK_*` status. In the uninterrupted film, verify a CPU hit on the held P1 shield before damage, shatter and stun. For the StageLoad case, compare actual held and restored bytes and verify normal Smashville platform motion in the film. Direct observations must cover the absence interval around both KOs, through Results, with exact saved poses distinguishable from the native live and terminal poses.

## Version the release evidence package

`materialize.py` uses `release_steps.py` for all live rows and requires both binary pins plus a SHA-256-pinned evidence spec. The spec has `schema: 1`, an `artifact` with `profile: "release"`, `commit`, `nro_sha256` and `elf_sha256`, a `files` object mapping local Python and JSON basenames to SHA-256, and a `routes` object mapping row functions to `[module, function]`. Put observation and route dependencies beside the spec and list them in `files`. Keep exact guest address maps and shared row pins in this versioned package. Runtime checks the spec and files before calling these functions. Training requires every route named in `release_evidence.py`. Waiting uses its own native bridge route.

Historical diagnostic parsers remain available for old receipts and have no role in a release run.

## Materialize and rehearse

Use explicit `/usr/bin/pwsh -NoLogo -NoProfile -NonInteractive` and one logical command per call. The files must be named `libtraining_rooms.nro` and `libtraining_rooms.so` for the runner. Use separate empty packet and run directories. The verified full-card source is `/home/intpa/smash-training-lobby/artifacts/phase23/card-lineup/20261201-1249Z`.

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath $Nro
Get-FileHash -Algorithm SHA256 -LiteralPath $Elf
& /usr/bin/python3 -I -B "$Repo/eden/session-gate/materialize.py" --boot training-and-ko --out $TrainingPacket --playbook $Playbook --source-tree $CandidateTree --source-commit $CandidateCommit --nro $Nro --elf $Elf --release-spec $Spec --release-spec-sha256 $SpecHash --attended-stock --guard $Guard --walk $Walk
& /usr/bin/python3 -I -B "$Repo/eden/session-gate/materialize.py" --boot solo-waiting --out $WaitingPacket --playbook $Playbook --source-tree $CandidateTree --source-commit $CandidateCommit --nro $Nro --elf $Elf --release-spec $Spec --release-spec-sha256 $SpecHash
& /usr/bin/python3 -I -B "$Runner/tools/eden-runner/runner.py" dry-run "$TrainingPacket/rows.json"
& /usr/bin/python3 -I -B "$Runner/tools/eden-runner/runner.py" dry-run "$WaitingPacket/rows.json"
```

Use the sealed shared one-stock route. The attended fallback uses one bounded reply to the current hashed PNG and rechecks native UI and Tile Cursor fields before each real P1 action. The live adapter defines the current challenge path. A calibrated route requires positive same-lineup stock evidence and uses `--stock-route`. Synthetic fixtures are eligible for structure-only rehearsal.

## Execute on the admitted host

Use the private lifecycle base with `core.use_gdbstub=false` and the evidence package's verified trace seed. Supply the booked local non-loopback network interface for the waiting boot. Check the mounted release and ELF pins, mute, memory, disk and ledger before admission. Use separate labels and verify Down released Boot 1 before admitting Boot 2.

```powershell
& /usr/bin/python3 -I -B "$Runner/tools/eden-test/eden_test.py" go --prepare --from $Admission --no-lobby --host $ProfileId --owner $Owner --label $TrainingLabel --nro $Nro --elf $Elf --trace-point $TraceSeed --card-lineup $Card --rows $TrainingPacket
& /usr/bin/python3 -I -B "$Runner/tools/eden-test/eden_test.py" go --prepare --from $Admission --network-interface $LocalInterface --host $ProfileId --owner $Owner --label $WaitingLabel --nro $Nro --elf $Elf --trace-point $TraceSeed --card-lineup $Card --rows $WaitingPacket
& /usr/bin/python3 -I -B "$Runner/tools/eden-test/eden_test.py" check $Run
& /usr/bin/python3 -I -B "$Runner/tools/eden-lifecycle/lifecycle.py" preflight "$Run/config.json"
& /usr/bin/python3 -I -B "$Runner/tools/eden-lifecycle/lifecycle.py" reserve "$Run/config.json" --approver $Approver --execute
& /usr/bin/python3 -I -B "$Runner/tools/eden-test/eden_test.py" up $Run
& /usr/bin/python3 -I -B "$Runner/tools/eden-test/eden_test.py" run $Run
& /usr/bin/python3 -I -B "$Runner/tools/eden-test/eden_test.py" down $Run
& /usr/bin/python3 -I -B "$Runner/tools/eden-test/eden_test.py" report $Run
& /usr/bin/python3 -I -B "$Playbook/tools/check/compliance.py" $CandidateTree --base 2bbc02fa280794a8809da5654a4c12341b061a2b --nro $Nro --out $Compliance
```
