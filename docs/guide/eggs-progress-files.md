# Eggs-ercise progress files

Look in `sd:/ultimate/TrainingRooms/progress/`. Each fighter has a CSV named with the game’s numeric fighter kind, for example `0.csv` for Mario. The number stays the same when a caption changes. `adaptive.json` holds the cell scores for all fighters. Back up both before editing. Edit between runs; the next explicit Start reads the weights again.

### Spreadsheet rows

The CSV is UTF-8, comma-separated, with a header; the final quoted caption can contain commas. Use a CSV reader, not a split on commas. The game appends one completed session at a time. It never rotates these files. To graph the same thing as Progress, filter on fighter, rule and hitbox, group by `session`, and take a median within each group. Keep the last 20 eligible group medians for the bars.

| Columns | Meaning |
|---|---|
| `session`, `target`, `start_utc_epoch_s` | Session number within the fighter file, 1-based target number, and UTC Start time in Unix seconds. Resets can share a date. `target=0` is metadata only: exclude it from all graphs. |
| `fighter`, `rule`, `hitbox` | Local P1 kind; `any`, `selected` or `quiz`; then `any`, `unassigned` or the stable key `issuer:motion:slot:part:line:ordinal`. Motion and line are hex. Use the entire key, including the saved qualification on legacy keys. |
| `trace_number`, `display_name` | The number and caption from Start, for display rather than grouping. |
| `cell`, `frames`, `expired` | Birth cell, simulation frames to contact (or full lifetime), expiry flag (`1` or `0`). `low`, `mid` and `high` rows each have `left`, `middle` and `right`; the other cells are `off_left` and `off_right`. |
| `accuracy_tracked`, `valid_hits`, `wrong_hits` | Only use hit counts when tracking was enabled; otherwise they are blank. Divide valid by valid plus wrong for each target, skipping zero denominators. |
| `truncated`, `omitted_nonlocal` | The same session metadata is repeated on its rows: do not sum it by target. A truncated session retains its first 4,096 targets. Unverified or nonlocal CPU breaks never become hits or expiries in the file. |

### Hand-set a spawn weight

Find the matching `series` in `groups` by fighter, rule and hitbox. Inside its `cells`, each observed metric (`speed` or `accuracy`) holds `score` and `samples`. `score` is a moving average, not a session median. In a cell object, add `"weight": 0` to mute it, or a positive number to give it that many even-share units before normalization. Leave `weight` absent for automatic weighting. To force one cell, give it a positive weight and mute all the other reachable cells for that hitbox. All muted gives equal shares and a notice, without rewriting the edits.

`limits` contains the editable defaults: `alpha: 0.25`, `sparse_samples: 3`, `sparse_bonus: 0.25`, `min_even_share: 0.5`, `max_even_share: 3`. For N reachable cells, automatic probabilities lie between `0.5/N` and `3/N` before manual overrides. The sparse bonus is added to raw weight, not final probability. A cell must be reachable with the chosen path and stage geometry to win.

If the JSON is malformed or exceeds 1 MiB, the run uses equal shares, the original file is preserved, and the CSV can still be saved. A full card causes the writer to undo a partial CSV append and name the file that failed. Free space and keep practice open for a retry. If two ended runs still occupy both buffers at a new reset, that new run is untracked; the game remains playable.
