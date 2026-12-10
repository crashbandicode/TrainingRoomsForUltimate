# Eggs-ercise

## Break a flying target

![Eggs-ercise: Quiz and Keep until hit.](../media/055-eggs-quiz-root.webp)

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/d146fc36a0ab8dacc74690ea1c4e9dd700ddb96d" autoplay muted loop playsinline controls></video>

*Start Eggs-ercise, watch the target appear, then stop.* [Open the clip](../media/tut-practice-start-stop.mp4)

| Step | What to do |
|---|---|
| Goal | [Practice games](../menu/practice-games.md) → Eggs-ercise → Session: one minute, 10/20 targets, or free practice. |
| Start | Break discs with attacks allowed by **Breaks on**. Lock-on aims at the disc. |
| Best | Most breaks in one minute, or fastest finish for a target count. |
| Offstage | [Target flight](../media/055-eggs-flight.webp) → Spawn area → Off stage; B reveals the zone editor. |
| Zone edges | Stick moves, A advances, B backs up, X previews defaults; A/Plus applies Preview. |
| Offstage hit | From offstage, return to the main floor or ledge to score. |

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/5115f5f7f1c21a692d8196e7a162fe8f17959637" autoplay muted loop playsinline controls></video>

*Platform cast, floor disc intact · 2026-12-02 · db944e2e.* [Open the clip](../media/030-eggs-autoreticle-platform.mp4)

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/2f72d4fdf3545f545384d736157ec44880eb9836" autoplay muted loop playsinline controls></video>

*Floor cast, disc hit · 2026-12-02 · db944e2e.* [Open the clip](../media/030-eggs-autoreticle-aimed.mp4)

## Choose which hitbox breaks an egg

Open [Hitboxes](../media/055-eggs-hitboxes.webp) → **Record Trace**.

| Action | Control or result | Clip |
|---|---|---|
| Record | Press Record, perform P1’s move, press Record again. |  |
| Select | Left/Right: frame. Up/Down: number. A selects. |  |
| Edit | L/R browses, A removes, Y twice clears. |  |
| Playback | Start plays; B pauses or returns. Review Trace edits. |  |
| Hit rule → Any selected | Any chosen hitbox breaks the egg if **Breaks on** also allows it. | <video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/3c43e79dc163fa7978f18cff30fa035b70a08587" autoplay muted loop playsinline controls></video> [Clip](../media/eggs-hitbox-disc.mp4) |
| Quiz / Any hit | Requested hitbox only / ordinary hits without clearing choices. |  |
| Feedback | Wrong hits can flash; Accuracy counts valid and wrong hits. |  |
| First choice | Enables flash and Accuracy with default settings. |  |
| Y | Hitboxes restores choices, projectiles and feedback; Hit rule restores only the rule. |  |
| Session best | Groups by fighter, goal, choices, requirement and projectiles. |  |
| Review Trace | Stage changes preserve choices; left-facing recordings can appear reversed. |  |
| [Run settings](../media/055-eggs-run.webp) | Hit streak and CPU visibility. |  |

### Read and name a Quiz choice

| What you see | What it means |
|---|---|
| `bair 1 · #4` | First selected back-air; trace number 4. |
| `bair 2` | Keeps its name if you remove `bair 1`. |
| `move 1` / `projectile 1` | Unidentified move. |
| [Selected names](../media/055-eggs-jab-names.webp) | Rename adds a reminder; Use default restores the caption. |

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/9ea545dea2d95f9b804ccc4fed309e654523333a" autoplay muted loop playsinline controls></video>

*Name at the egg · 2026-12-07 · f6c3b870.* [Open the clip](../media/055-quiz-egg.mp4)

### Choose when Quiz draws again

Choose **Quiz** under **Hit rule**.

| Quiz draw | After a break | After an egg expires |
|---|---|---|
| **Any, repeats allowed** | Any choice | Any choice |
| **No repeats** | Remaining choices, refilling when empty | Return choice before drawing |
| **Keep until hit** | Any choice | Same choice |

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/a6413a3faaa1ee52ff4cd6e7d34d113c3f71eecd" autoplay muted loop playsinline controls></video>

*Choose No repeats · 2026-12-07 · f6c3b870.* [Open the clip](../media/055-quiz-draw.mp4)

| While playing Quiz | Result |
|---|---|
| Scoring | Breaks on and projectiles still apply; each draw policy has its own best. |
| Cue | At the egg by default; [pin above P1](../media/055-eggs-jab-pin.webp) locally, including in Lobby Practice. |
| Screen edge | Pin clamps at top; full cue returns to egg when P1 leaves view. |

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/56910c269d051be34bf83932ea5bf07c52ebafed" autoplay muted loop playsinline controls></video>

*Earlier pin with a renamed cue · 2026-12-07 · f6c3b870.* [Open the clip](../media/055-quiz-pin.mp4)

## Track one hitbox over several sessions

Changing the move data or picking a different occurrence of its hitbox starts a new series; renaming it does not.

| Action | Result |
|---|---|
| Session → Track progress → Start | Tracks local P1 in Training or Lobby Practice. |
| Finish or Stop | Saves completed targets; reset restarts, leaving discards unfinished work. |
| Progress (even when tracking is off) | Up/Down fighter, L/R hitbox, Y rule, X view, B back. |
| Bars | Last 20 session medians, oldest first. Best spans all; baseline uses up to five. |
| Speed ↓ | Frames to contact, excluding recovery; expiries take the full lifetime. |
| Accuracy ↑ | Valid ÷ all contacts; requires counters and a nonzero denominator. |
| Separate grades | Selected credits the winner; Quiz the request; empty requirements use Any. |

## Practise weaker spawn cells

Medium uses the limits in adaptive.json; Low and High set the upper limit to 2x and 5x for the run.

| Setting | Result |
|---|---|
| Target flight → Spawn area → Adaptive | With tracking on, weaker and rarely sampled reachable cells get more turns. |
| Adapt to | Speed, or Accuracy with counters enabled. Adaptive has its own Session best. |
| Adaptive strength | Low, Medium (default), High. |
| Automatic placement | Targets avoid shown panels unless no clear spot is found. |
| Moving camera | A live target can drift under a panel; its path stays unchanged. |
| Cell map | Moving average at birth; dash means no sample. Offstage adds two cells. |
| [Progress files](eggs-progress-files.md) | Graph the CSV or edit weights between runs. |
