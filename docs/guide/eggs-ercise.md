# Eggs-ercise

## Break a flying target

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/d146fc36a0ab8dacc74690ea1c4e9dd700ddb96d" autoplay muted loop playsinline controls></video>

*Start Eggs-ercise, watch the target appear, then stop.* [Open the clip](../media/tut-practice-start-stop.mp4)

| Step | What to do |
|---|---|
| 1. Pick a goal | Open [Practice games](../menu/practice-games.md) → **Eggs-ercise**. Choose one minute, 10 targets, 20 targets or free practice. |
| 2. Play | Choose Start and break targets with attacks allowed by **Breaks on**. |
| Lock-on moves in Training | Aim at the visible disc, including beneath a platform. |
| 3. Compare your best | One minute: most targets broken. Target count: fastest finish. |
| Aim off stage | Check **Off stage** under **Spawn area**, then open **Off-stage zone…**. |
| Set the zone | Move each edge with the stick; A advances, B backs up, X previews defaults. |
| From Preview | A or Plus applies the zone. |
| Earn an offstage point | From stage, hits score immediately. From offstage, return to the main floor or ledge. |

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/5115f5f7f1c21a692d8196e7a162fe8f17959637" autoplay muted loop playsinline controls></video>

*Platform cast, floor disc intact · 2026-12-02 · db944e2e.* [Open the clip](../media/030-eggs-autoreticle-platform.mp4)

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/2f72d4fdf3545f545384d736157ec44880eb9836" autoplay muted loop playsinline controls></video>

*Floor cast, disc hit · 2026-12-02 · db944e2e.* [Open the clip](../media/030-eggs-autoreticle-aimed.mp4)

## Choose which hitbox breaks an egg

In the v0.5.1 pre-release, open **Eggs-ercise → Hitboxes → Record Trace**. Press your Record chord, perform the move as Player 1, then press the chord again. The editor shows the move's hitboxes one frame at a time.

| In the trace editor | Control |
| --- | --- |
| Find the part of the move you want, such as the tip of a blade | Left/Right steps through frames. Up/Down moves between numbered hitboxes on the frame. |
| Select it | Press A on that hitbox. Its number identifies the selection. |
| Check or change the list | L/R browses your selections. A removes the highlighted choice. Y twice clears the list. |
| Go back and play | B returns from the paused editor. Choose **Start** on the Eggs-ercise page. **Review Trace** reopens the recorded move. |

**Any selected** accepts any hitbox you picked. **Random per target** gives each new egg one required hitbox and shows its number beside it. **Any hit** suspends the selection and keeps the list for later. **Breaks on** still applies, and **Projectiles break targets** controls whether your projectiles count.

A wrong hit leaves the egg in play. **Wrong hit flash** marks the contact and **Accuracy tracking** shows valid hits, wrong hits and precision. Both turn on with the first choice in a fresh setup. Eggs-ercise keeps its choices and projectile setting separately from Break the Targets. The numbered list persists in settings and saved defaults. The recording lasts for the current practice session.
