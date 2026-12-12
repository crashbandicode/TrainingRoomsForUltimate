{% raw %}
# Eggs-ercise

## Break a flying target

![Eggs-ercise: Quiz and Keep until hit.](../media/055-eggs-quiz-root.webp)

<video width="640" src="../media/tut-practice-start-stop.mp4" autoplay muted loop playsinline controls></video>

*Start Eggs-ercise, watch the target appear, then stop.* [Open the clip](../media/tut-practice-start-stop.mp4)

| Step | What to do |
|---|---|
| Goal | [Practice games](../menu/practice-games.md) → Eggs-ercise → Session: one minute, 10/20 targets, or free practice. |
| Start | One disc per qualifying attack; repeats cost nothing. Fast spheres count between frames. Lock-on aims. |
| Best | Most breaks in one minute, or fastest target count. |
| Offstage | [Target flight](../media/055-eggs-flight.webp) → Spawn area → Off stage; B reveals the zone editor. |
| Zone edges | Stick moves, A advances, B backs up, X previews defaults; A/Plus applies Preview. |
| Offstage hit | Return to the main floor or ledge to score. |

<video width="640" src="../media/030-eggs-autoreticle-platform.mp4" autoplay muted loop playsinline controls></video>

*Platform cast, floor disc intact · 2026-12-02 · db944e2e.* [Open the clip](../media/030-eggs-autoreticle-platform.mp4)

<video width="640" src="../media/030-eggs-autoreticle-aimed.mp4" autoplay muted loop playsinline controls></video>

*Floor cast, disc hit · 2026-12-02 · db944e2e.* [Open the clip](../media/030-eggs-autoreticle-aimed.mp4)

<video width="640" src="../media/059-eggs-onehit.mp4" autoplay muted loop playsinline controls></video>

*Selected Jolt breaks one disc · 2026-12-11 · 04c804da.* [Clip](../media/059-eggs-onehit.mp4)

<video width="640" src="../media/0510-hidden-cpu-shield.mp4" autoplay muted loop playsinline controls></video>

*Jolt passes the hidden CPU · 2026-12-11 · a59b17b5.* [Clip](../media/0510-hidden-cpu-shield.mp4)

## Choose which hitbox breaks an egg

Open [Hitboxes](../media/055-eggs-hitboxes.webp) → **Record Trace**.

| Action | Control or result | Clip |
|---|---|---|
| Record | Press Record, perform P1’s move, press Record again. |  |
| Select | Left/Right: frame. Up/Down: number. A selects. |  |
| Edit | L/R browses, A removes, Y twice clears. |  |
| Playback | Start plays; B pauses or returns. Review Trace edits. |  |
| Hit rule → Any selected | Any chosen hitbox breaks the egg if **Breaks on** allows it. | <video width="640" src="../media/eggs-hitbox-disc.mp4" autoplay muted loop playsinline controls></video> [Clip](../media/eggs-hitbox-disc.mp4) |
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

<video width="640" src="../media/055-quiz-egg.mp4" autoplay muted loop playsinline controls></video>

*Name at the egg · 2026-12-07 · f6c3b870.* [Open the clip](../media/055-quiz-egg.mp4)

### Choose when Quiz draws again

Choose **Quiz** under **Hit rule**.

| Quiz draw | After a break | After an egg expires |
|---|---|---|
| **Any, repeats allowed** | Any choice | Any choice |
| **No repeats** | Remaining choices, refilling when empty | Return choice before drawing |
| **Keep until hit** | Any choice | Same choice |

<video width="640" src="../media/055-quiz-draw.mp4" autoplay muted loop playsinline controls></video>

*Choose No repeats · 2026-12-07 · f6c3b870.* [Open the clip](../media/055-quiz-draw.mp4)

| While playing Quiz | Result |
|---|---|
| Scoring | Breaks on and projectiles still apply; each draw policy has its own best. |
| Cue | At the egg by default; [pin above P1](../media/055-eggs-jab-pin.webp) locally, including in Lobby Practice. |
| Screen edge | Pin clamps at top; full cue returns to egg when P1 leaves view. |

<video width="640" src="../media/055-quiz-pin.mp4" autoplay muted loop playsinline controls></video>

*Earlier pin with a renamed cue · 2026-12-07 · f6c3b870.* [Open the clip](../media/055-quiz-pin.mp4)

## Track one hitbox over several sessions

<video width="640" src="../media/057-eggs-progress.mp4" autoplay muted loop playsinline controls></video>

*Six Jab sessions · 2026-12-10 · 1af98c15.* [Clip](../media/057-eggs-progress.mp4)

Changing moves or hitbox occurrences starts a series; renaming preserves it.

| Action | Result |
|---|---|
| Session → Track progress → Start | Tracks local P1 in Training or Lobby Practice. |
| Finish or Stop | Saves completed targets; reset restarts, leaving discards unfinished work. |
| Progress (tracking on or off) | Up/Down fighter, L/R hitbox, Y rule, X view, B back; says why when empty. |
| Bars | Last 20 medians, oldest first; best overall, baseline from up to five. |
| Speed ↓ | Contact frames exclude recovery; expiry uses full lifetime. |
| Accuracy ↑ | Valid ÷ all contacts; requires counters and a nonzero denominator. |
| Separate grades | Selected credits the winner; Quiz the request; empty requirements use Any. |

## Practise weaker spawn cells

<video width="640" src="../media/057-eggs-adaptive.mp4" autoplay muted loop playsinline controls></video>

*Adaptive strength: High · 2026-12-10 · 9ef9117f.* [Clip](../media/057-eggs-adaptive.mp4)

| First 60 births in this round | Left | Middle | Right |
|---|---:|---:|---:|
| High | 7 | 7 | 5 |
| Mid | 2 | 4 | 10 |
| Low | 17 | 2 | 6 |

Automatic share: Medium uses file limits; Low caps at 2× even, High at 5×.

| Setting | Result |
|---|---|
| Target flight → Spawn area → Adaptive | Tracking favours weak or rarely sampled reachable cells. |
| Adapt to | Speed or counted Accuracy; separate Adaptive best. |
| Adaptive strength | Low, Medium (default), High. |
| Automatic placement | Clear space first. Random: equal floor shares, three in four airborne. |
| Moving camera | Camera motion can carry a live target under a panel. |
| Cell map | Birth average; dash means unsampled. Two extra cells offstage. |
| [Progress files](eggs-progress-files.md) | Graph the CSV or edit weights between runs. |

<video width="640" src="../media/057-eggs-panels.mp4" autoplay muted loop playsinline controls></video>

*Clear of both panels · 2026-12-10 · 9ef9117f.* [Clip](../media/057-eggs-panels.mp4)

<video width="640" src="../media/058-eggs-spread.mp4" autoplay muted loop playsinline controls></video>

*Discs above the platforms · 2026-12-10 · 9bb5d75e.* [Clip](../media/058-eggs-spread.mp4)

{% endraw %}
