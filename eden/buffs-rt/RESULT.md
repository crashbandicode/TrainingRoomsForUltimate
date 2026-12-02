# buffs-rt Eden proof (2026-12-02): drill starts apply the selected buffs once (PASS; waiting room Natural only)

- Build: `p23/buffs-rt` `76d22682`, release NRO `11139240223a0104…` (Yoga gate `gate-76d22682`). XPS, Eden release 5
  `2510fc6a…`, full card lineup, muted, stub-on boot, base = XPS shared base without `trace`. P1 Hero (four spells),
  CPU Joker (Arsene), Final Destination; set through `routes:tr_settings` (row `buffs-fixture`). Read-back: the bridge's
  `[TrainingRooms] state buff_done entry=<e> kind=<k>` lines counted per start, and a still per start.
- `brt-76d22682-xps-1` (Up 06:25Z, Down 06:44Z): rt-lra PASS (Joker frame 21155, Hero 21172; still: Hero's spell
  aura, MP 47; Joker with Arsene out), rt-tech PASS (Hero 21591; Tech's first placement notice 21666), rt-eggs-off
  PASS (Save States Off; Hero 22653). rt-btt applied once (Hero 23240) but its stop lost a bridge reply (ROUTE); then
  the in-game bridge stopped answering requests at frame 44340 while the game ran at 60 fps: Down, stated cause.
  First launch refused before Up (trace base); run 1 rows saw `[]` (the go base pins its own settings file).
- `brt-76d22682-xps-2` (go 06:46Z, Down 06:57Z): 9/9 PASS. rt-gte (wizard; Joker 4225, Hero 4242), rt-real-load (Load
  chord 6 frames after L+R+A: no buff completed before the load request, one `save_state loaded`, then the load's
  own Joker 4786 / Hero 4807), rt-mash (Hero once at Reload; the attacker was not Joker), room, rt-lobby (room P1 and
  partner are Simon, no buff choice: a Tech start asked nothing and ran; the quick reset landed once).
- Not shown in Eden: a non-Natural direct buff in the waiting room (host tests only). Carried by boot 1: rt-lra,
  rt-tech, rt-eggs-off, rt-btt (skip rule: same build).
- Console: 0 `panic|abort|crash|Unmapped` in both. Down: cleanup_failures=[], released=True; work, snapshots, post-run
  copies and stage copies removed (23.3 GB, 23.2 GB). Receipts: `run/brt-76d22682-xps-{1,2}/`.
