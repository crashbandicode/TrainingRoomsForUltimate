# Released hitbox-trace seek check

One muted full-lineup boot (`ts054-y`, 2026-12-07/08 UTC). `rows.json`, `seek.py` and `symbols.json` correspond to the exact packet flown. The shared packet inputs, including the three macros, come from `ssbu-mod-playbook` commit `02783bde21ec82095b85acc712f3ed8e5aff5a55`, `tools/eden-runner/library/packets/hw-eggs` via `tr-smoke/materialize.py`. Materialize that packet with instance `offline`, this directory’s `card-pins.json`, and the source commit and NRO SHA in `rows.json`. Overlay the three named files in the resulting packet before the canonical runner dry-run. On another checkout, point the two target trees at clones containing the specified commits. Use the matching v0.5.4 release ELF (SHA in `symbols.json`); do not reuse its offsets on another build.

| Rows | Result on v0.5.4 |
| --- | --- |
| `training`, `control` | Pikachu vs Link, Battlefield. Reopened Eggs trace: 34/60 shows the jab and three numbered hitboxes, 33 has none, 34 restores the jab. |
| `reenter` | Quit to top-level Main and re-enter with the same fighters and stage. Neither game offers Review. Eggs retains the selection settings. |
| `stage` | Record through BTT; change Battlefield to Final Destination in Training. Both games reopen the same 61-frame take. On both, 34 → 33 → 34 shows the jab, no hitboxes, then the same jab again. |
| `fighter` | Record through Eggs; replace Pikachu with Mario without changing Final Destination or Link. Neither menu offers Review. |
| `btt-control`, `return-main` | Fresh Mario BTT trace: 32/60 → 31 → 32 restores the pose and hitboxes. Native top-level Main reached. |

No mis-seek observed for these inputs. `last_sample_count` is the capture counter, not proof that a take still exists. Re-entry advanced the practice session from 2049 to 8193 and trace epoch from 1 to 3; Change Stage changed neither. Fighter replacement kept 8193 but advanced the trace epoch to 4. No product change follows from this check.
