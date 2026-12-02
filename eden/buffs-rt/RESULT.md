# buffs-rt Eden proof (2026-12-02)

- Both runs tested `p23/buffs-rt` at `76d22682`, release NRO `11139240223a0104…` (Yoga gate `gate-76d22682`). They used
  Eden release 5 `2510fc6a…` on XPS, the full card lineup, volume 0 and the GDB stub. The Training fixture set
  P1 Hero (four spells) and CPU Joker (Arsène) on Final Destination. The rows count `buff_done` events from the bridge.
- `brt-76d22682-xps-1` (Up 06:25Z, Down 06:44Z) passed `rt-lra`, `rt-tech` and `rt-eggs-off` after the live
  fixture correction. `rt-btt` recorded one Hero completion at frame 23240, then failed in teardown when the
  bridge reply timed out. The still shows Training's native pause menu. BTT Ready timing remains unverified.
  The last complete bridge state reply was at frame 44340. The stream kept reporting about 60 FPS as later
  requests went unanswered. The request stall prompted Down.
- `brt-76d22682-xps-2` (go 06:46Z, Down 06:57Z) passed all nine rows. Guard the Edge recorded Joker 4225 and Hero
  4242 after wizard confirmation. Mash out recorded Hero once (5723) with Mario as the attacker.
  `rt-real-load` sent Load six frames after L+R+A. The load request at 4776 preceded both buff completions
  (Joker 4786, Hero 4807) and one restored landing at 4807. The direct cast's start before Load remains unverified.
  The Natural lobby row ran Tech with Simon in both roles. No buff completion was logged during Tech
  or quick reset, and the reset landed once. A non-Natural lobby buff remains unverified in Eden.
- Both console scans found zero `panic|abort|crash|Unmapped` matches. Both Downs released their claims and
  reported no cleanup failures. See `run/brt-76d22682-xps-{1,2}/` for receipts.
