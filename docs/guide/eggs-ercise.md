# Eggs-ercise

## Break a flying target

![Eggs-ercise: Quiz and Keep until hit.](../media/055-eggs-quiz-root.webp)

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/d146fc36a0ab8dacc74690ea1c4e9dd700ddb96d" autoplay muted loop playsinline controls></video>

*Start Eggs-ercise, watch the target appear, then stop.* [Open the clip](../media/tut-practice-start-stop.mp4)

| Step | What to do |
|---|---|
| 1. Pick a goal | [Practice games](../menu/practice-games.md) → **Eggs-ercise → Session**: one minute, 10 or 20 targets, or free practice. |
| 2. Play | Choose Start and break targets with attacks allowed by **Breaks on**. |
| Lock-on moves in Training | Aim at the visible disc, including beneath a platform. |
| 3. Compare your best | One minute: most targets broken. Target count: fastest finish. |
| Aim off stage | Under [Target flight](../media/055-eggs-flight.webp) → Spawn area, check Off stage. B reveals Off-stage zone…. |
| Set the zone | Move each edge with the stick; A advances, B backs up, X previews defaults. |
| From Preview | A or Plus applies the zone. |
| Earn an offstage point | From stage, hits score immediately. From offstage, return to the main floor or ledge. |

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/5115f5f7f1c21a692d8196e7a162fe8f17959637" autoplay muted loop playsinline controls></video>

*Platform cast, floor disc intact · 2026-12-02 · db944e2e.* [Open the clip](../media/030-eggs-autoreticle-platform.mp4)

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/2f72d4fdf3545f545384d736157ec44880eb9836" autoplay muted loop playsinline controls></video>

*Floor cast, disc hit · 2026-12-02 · db944e2e.* [Open the clip](../media/030-eggs-autoreticle-aimed.mp4)

## Choose which hitbox breaks an egg

Open [Hitboxes](../media/055-eggs-hitboxes.webp) → **Record Trace**.

| Action | Control or result | Clip |
|---|---|---|
| Record your move | Press Record, perform the move as Player 1, then press Record again. |  |
| Find the hitbox | Left/Right steps through frames. Up/Down browses numbered hitboxes. |  |
| Select a hitbox | Press A when its number is highlighted. |  |
| Edit the list | L/R browses choices. A removes the focused choice. Y twice clears. |  |
| Play or review | B pauses playback or returns when paused. **Start** plays. **Review Trace** edits. |  |
| Hit rule → Any selected | Any chosen hitbox breaks the egg if **Breaks on** also allows it. | <video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/3c43e79dc163fa7978f18cff30fa035b70a08587" autoplay muted loop playsinline controls></video> [Clip](../media/eggs-hitbox-disc.mp4) |
| Quiz (formerly Random per target) | Only the requested hitbox can break this egg. |  |
| Any hit | Allows ordinary hits and keeps your choices. |  |
| Projectiles break targets | Allows eligible projectiles from Player 1. |  |
| Wrong hit flash | Wrong hits leave the egg in play. The optional flash marks contact. |  |
| Accuracy tracking | Shows valid hits, wrong hits and precision. |  |
| First selection | With default rule and feedback settings, your first choice enables flash and accuracy. |  |
| Y on Hitboxes | Restores saved choices, projectile setting and feedback without changing Hit rule. |  |
| Y on Hit rule | Restores only the saved rule. |  |
| Saved settings | Eggs keeps separate choices, projectile settings and saved defaults. |  |
| Session best | Fighter, goal, chosen hitboxes, requirement and projectile setting determine which scores compete. |  |
| Review Trace | Frames keep recorded positions. Stage changes end Review, preserving choices. |  |
| Known limit | Raw trace Review can show a left-facing recording facing right. This also occurs in v0.5.4. |  |
| [Run settings](../media/055-eggs-run.webp) | Change Hit streak or CPU during a game. |  |

### Read and name a Quiz choice

| What you see | What it means |
|---|---|
| `bair 1 · #4` | Your first selected back-air hitbox, numbered `#4` in the trace. |
| `bair 2` | A second back-air hitbox. Removing `bair 1` leaves this name alone. |
| `move 1` or `projectile 1` | The trace couldn’t identify the move. |
| Hitboxes → [Selected names](../media/055-eggs-jab-names.webp) → Rename | Type a reminder like `tip`. The same hit counts. |
| **Use default** | Restore the move name and suffix. |

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/9ea545dea2d95f9b804ccc4fed309e654523333a" autoplay muted loop playsinline controls></video>

*Name at the egg · 2026-12-07 · f6c3b870.* [Open the clip](../media/055-quiz-egg.mp4)

### Choose when Quiz draws again

Choose **Quiz** under **Hit rule** to show **Pin name above P1** and **Quiz draw**.

| Quiz draw | After a break | After an egg expires |
|---|---|---|
| **Any, repeats allowed** (default) | Draw from all choices. | Draw from all choices. |
| **No repeats** | Draw from what remains; refill when every choice has been used. | Put the choice back before drawing. |
| **Keep until hit** | Draw from all choices. | Ask for the same hit again. |

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/a6413a3faaa1ee52ff4cd6e7d34d113c3f71eecd" autoplay muted loop playsinline controls></video>

*Choose No repeats · 2026-12-07 · f6c3b870.* [Open the clip](../media/055-quiz-draw.mp4)

| While playing Quiz | Result |
|---|---|
| Breaks on and projectile settings | Both still apply to the requested hit. |
| No choices | Start plays ordinary Eggs. |
| Best scores | Each draw policy scores separately. Changing the caption or pin keeps your best. |
| Pin off (default) | Read the [name and trace number at the egg](../media/055-quiz-egg.mp4). |
| [Pin name above P1](../media/055-eggs-jab-pin.webp) | Above P1’s tag, or above the head without a tag. |
| Top edge | Cue clamps; egg keeps its number. |
| P1 outside the view | Look at the egg for the full cue again. |
| Lobby Practice | Only the local player sees the pin. |

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/56910c269d051be34bf83932ea5bf07c52ebafed" autoplay muted loop playsinline controls></video>

*Earlier pin with a renamed cue · 2026-12-07 · f6c3b870.* [Open the clip](../media/055-quiz-pin.mp4)

## Track one hitbox over several sessions

Open **Session**, turn on **Track progress**, and choose **Start**. Finish the goal, or choose **Stop** after the targets you want to keep. A reset discards the unfinished run and starts a fresh one; leaving practice discards the unfinished run. Only local Player 1 is tracked, in Training or Lobby Practice. Tracking is off by default.

Open **Eggs-ercise → Progress** even with tracking off. Up/Down changes fighter, L/R changes historical hitbox, Y changes hit rule, X switches between Speed and recorded Accuracy, and B returns. Each bar is one session’s median, oldest to newest, for the last 20 matching sessions. **Best** covers the whole matching history. **First** shows how many of the first five sessions contributed to the baseline and their median.

- **Speed:** lower is better. Frames run from appearance to contact, including for offstage hits that score only after recovery. An expired egg counts at its full lifetime.
- **Accuracy:** higher is better. A target’s value is valid hits divided by valid plus wrong hits. No contact gives no Accuracy sample. Only sessions started with **Accuracy tracking** on contribute.
- **Any hit**, **Selected hitbox** and **Quiz** have separate grades. Selected records the winning choice; a multi-choice expiry belongs to **Unassigned** and the Selected overview. Quiz keeps the requested choice even on expiry. With no effective requirement the run uses Any hit.

Changing the move data or picking a different occurrence of its hitbox starts a new series; renaming it does not.

## Practise weaker spawn cells

With tracking on, open **Target flight → Spawn area** and turn on **Adaptive**. Keep your usual geographic areas checked. **Adapt to** offers Speed and, with Accuracy tracking enabled, Accuracy. The map shows the selected hitbox’s moving average for each birth cell: nine onstage and up to two offstage. A flying target belongs to the cell where it appeared. A dash means it has no sample for this view.

Within the reachable area, slower or less accurate cells get more turns, as do cells with fewer than three observations. In Quiz the draw picks one hitbox before the cell; in Selected the enabled hitboxes get equal say in the lottery. Adaptive runs have their own Session best.

For spreadsheet columns, hand-set weights, size limits and save notices, see [Eggs-ercise progress files](eggs-progress-files.md).
