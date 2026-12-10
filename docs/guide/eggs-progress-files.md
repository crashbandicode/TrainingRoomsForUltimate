{% raw %}
# Eggs-ercise progress files

Back up `sd:/ultimate/TrainingRooms/progress/` before editing between runs.

![Selected hitbox captions in the Eggs-ercise menu](../media/055-eggs-jab-names.webp)

*Read the caption; group sessions by the hitbox key.*

| File | Contents |
|---|---|
| `<fighter>.csv` | One fighter’s history, named by numeric kind (Mario: `0.csv`); no automatic rotation. |
| `adaptive.json` | Cell scores and overrides for every fighter; reread at explicit Start. |

## Spreadsheet rows

Import UTF-8 CSV with quoted fields: a caption can contain commas, quotes or newlines.

| Column | Use |
|---|---|
| `session`, `target` | Session number and capture index. Skipped rows leave gaps; exclude metadata rows (`target=0`). |
| `start_utc_epoch_s` | Unix seconds at Start; blank if the clock failed. Resets reuse it. Sort by `session`. |
| `fighter`, `rule` | Local P1 kind and effective rule: `any`, `selected` or `quiz`. |
| `hitbox` | `any`, `unassigned` or `issuer:motion:slot:part:line:ordinal`; motion and line are hexadecimal. |
| `trace_number`, `display_name` | Start-time metadata, not part of the grouping key. |
| `cell` | Birth row (`low/mid/high`) and column (`left/middle/right`), or `off_left`/`off_right`. |
| `frames`, `expired` | Completed simulation ticks before contact, excluding recovery; expiry uses the full lifetime. |
| `accuracy_tracked` | Any hit never counts Accuracy. With counting off, both hit counts are blank. |
| `valid_hits`, `wrong_hits` | Per-target Accuracy: valid / (valid + wrong); exclude zero denominators. |
| `truncated` | Only the first 4,096 targets fit; count this flag once per session. |
| `omitted_nonlocal` | Unverified/nonlocal breaks omitted; repeated session total, not additional expiries. |
| `incomplete` | A precision observation was missed. Count the target; exclude it from both grades and Adaptive. |

## Reproduce Progress

| Step | Calculation |
|---|---|
| Contact timing | Sampling before the keeper advances can put a hit one frame earlier. |
| Filter | Match fighter, rule and complete hitbox key. Never combine the three rules. |
| Selected | A break credits its winner; expiry credits the sole choice, otherwise `unassigned`. |
| Quiz | A break or expiry credits the requested hitbox. |
| Chart | Take each eligible session’s median; show the last twenty by session number. |
| Best / baseline | Best matching median ever / median of the first five eligible medians, with count. |

## Hand-set spawn weights

In `groups`, find the CSV identity (for example `"8,any,any"`), then edit its named cells.

| Field or edit | Meaning |
|---|---|
| `speed`, `accuracy` | Each metric holds a moving-average `score` and its `samples` count. |
| `limits.alpha` | New observation’s share of the average; default `0.25`. |
| `sparse_samples`, `sparse_bonus` | Below 3 samples, add 0.25 to raw automatic weight. |
| `min_even_share`, `max_even_share` | Automatic shares range from 0.5/N to 3/N across N reachable cells. |
| No `weight` | Use the automatic share. |
| `"weight": 0` | Mute this cell; if all reachable cells are muted, shares become even. |
| `"weight": 2` | Two even-share units before normalization; manual weights override automatic bounds. |
| Force a cell | Give it positive weight and mute the other reachable cells for this hitbox. |
| Quiz / Selected | Quiz draws the hitbox first; Selected averages the enabled choices’ lotteries. |

## If saving fails

Finished runs stay in memory while waiting to save.

| What happened | What to do |
|---|---|
| Invalid JSON or over 1 MiB | Play continues with even shares and CSV saves; repair the preserved original. |
| Card busy reading JSON | The CSV saves, but that session adds no scores to the book. |
| Torn or edited CSV | Original: `<fighter>.csv.unreadable-<n>`. Numbering continues after the last readable session, otherwise at 1. |
| Card full or busy | After three busy retries or a permanent error, fix the card and press Start. |
| Left practice | Saves resume in practice or an ordinary local match, never online. Quitting loses pending saves. |
| Two saves pending at reset | This run stays playable but untracked. Start again after a save completes. |

{% endraw %}
