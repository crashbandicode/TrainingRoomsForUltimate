# Eggs-ercise

## Break a flying target

![Eggs-ercise with three hitboxes selected. Hit rule is Quiz, Pin name above P1 is On, and Quiz draw is Keep until hit.](../media/055-eggs-quiz-root.webp)

*Choose the allowed attacks in **Breaks on**, then choose the matching rule in **Hit rule**. Training, v0.5.5.* [Hitboxes](../media/055-eggs-hitboxes.webp) · [Target flight](../media/055-eggs-flight.webp) · [Run settings](../media/055-eggs-run.webp)

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/d146fc36a0ab8dacc74690ea1c4e9dd700ddb96d" autoplay muted loop playsinline controls></video>

*Start Eggs-ercise, watch the target appear, then stop.* [Open the clip](../media/tut-practice-start-stop.mp4)

| Step | What to do |
|---|---|
| 1. Pick a goal | [Practice games](../menu/practice-games.md) → **Eggs-ercise → Session**: one minute, 10 or 20 targets, or free practice. |
| 2. Play | Choose Start and break targets with attacks allowed by **Breaks on**. |
| Lock-on moves in Training | Aim at the visible disc, including beneath a platform. |
| 3. Compare your best | One minute: most targets broken. Target count: fastest finish. |
| Aim off stage | Under **Target flight → Spawn area**, check **Off stage**. B reveals **Off-stage zone…**. |
| Set the zone | Move each edge with the stick; A advances, B backs up, X previews defaults. |
| From Preview | A or Plus applies the zone. |
| Earn an offstage point | From stage, hits score immediately. From offstage, return to the main floor or ledge. |

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/5115f5f7f1c21a692d8196e7a162fe8f17959637" autoplay muted loop playsinline controls></video>

*Platform cast, floor disc intact · 2026-12-02 · db944e2e.* [Open the clip](../media/030-eggs-autoreticle-platform.mp4)

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/2f72d4fdf3545f545384d736157ec44880eb9836" autoplay muted loop playsinline controls></video>

*Floor cast, disc hit · 2026-12-02 · db944e2e.* [Open the clip](../media/030-eggs-autoreticle-aimed.mp4)

## Choose which hitbox breaks an egg

Open **Eggs-ercise → Hitboxes → Record Trace** to choose which part of a move counts.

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
| Recording | Available until you leave the practice session. |  |
| Run settings | Change Hit streak or CPU during a game. |  |

### Read and name a Quiz choice

Pikachu’s two recorded Jab parts appear as [`jab1 1 · #0` and `jab1 2 · #1` in Selected names](../media/055-eggs-jab-names.webp). With the [name pinned above P1](../media/055-eggs-jab-pin.webp), match the number on the egg to the name above your tag.

| What you see | What it means |
|---|---|
| `bair 1 · #4` | Your first selected back-air hitbox, numbered `#4` in the trace. |
| `bair 2` | A second back-air hitbox. Removing `bair 1` leaves this name alone. |
| `move 1` or `projectile 1` | The trace couldn’t identify the move. |
| **Hitboxes → Selected names → Rename** | Pick a choice and type a reminder like `tip`. The same hit still counts. |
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
| Pin off (default) | Read the name and trace number at the egg. |
| **Pin name above P1** | Read the full cue above your fighter. The egg still shows its number. |
| P1 outside the view | Look at the egg for the full cue again. |
| Lobby Practice | Only the local player sees the pin. |

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/56910c269d051be34bf83932ea5bf07c52ebafed" autoplay muted loop playsinline controls></video>

*Pin follows P1 · 2026-12-07 · f6c3b870.* [Open the clip](../media/055-quiz-pin.mp4)
