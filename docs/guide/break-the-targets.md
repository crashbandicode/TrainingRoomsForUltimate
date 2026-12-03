# Break the Targets

## Choose which hitbox breaks a target

This works with every fighter and every move, including body attacks, projectiles, and anything those projectiles launch.

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/f0deb75561a23a45d91cc03c9990bfd2b5804bb6" autoplay muted loop playsinline controls></video>

*Choose a jab hitbox, then step to Thunder’s hitbox.* [Open the clip](../media/break-the-targets-trace-selector.mp4)

| Step | What to do |
| --- | --- |
| 1. Record | Open **Record Trace**. Start recording before the move. Press Record again to finish. |
| Repeated hitboxes | Mid-move traces count from the first observed write. Only the chosen occurrence counts. |
| 2. Find a hit | Step left or right to an active frame. Up or Down highlights a numbered hitbox. |
| 3. Select | A toggles the highlighted hitbox. Choose several if needed. B returns to the menu. |
| 4. Start | Place targets and start. **Any selected** accepts every chosen hitbox. |
| Random per target | Each red target shows its required number. Retry keeps the numbers. |
| Early and late hits | Changing hitboxes have separate numbers on their active frames, like Thunder’s spike and bolt. |
| Projectiles with no hitbox selected | With projectiles enabled, every hit breaks a target. For example, either part of Thunder works. |
| Wrong hit flash | The target flashes where the wrong hit connected. |
| Accuracy tracking | Counts valid and wrong hits. Lingering attacks count again only when they can rehit. |
| Review Trace | Reopen the recording until you replace it or leave the session. |
| Save the layout | Load restores choices and options. Record again to inspect the move next session. |

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/a74bdbdeb7f52c13a144d04628e5acc84d3c0de3" autoplay muted loop playsinline controls></video>

*Thunder makes the target flash. The selected jab breaks it.* [Open the clip](../media/break-the-targets-wrong-hit.mp4)

### Early and late hits

**Example: Pikachu’s Thunder**

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/0b312101b0c7dc9bf92ed0d67c7bf4d27909de0c" autoplay muted loop playsinline controls></video>

*The target survives the bolt and breaks on the spike.* [Open the clip](../media/break-the-targets-thunder-spike-vs-bolt.mp4)

### Practice with several hitboxes

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/01e970f2ee505a61068fbfce7ecbcab2dd8cdb0d" autoplay muted loop playsinline controls></video>

*Jab and Thunder each break the same target after a retry.* [Open the clip](../media/break-the-targets-allowed-hitboxes.mp4)

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/db81742f396667b373f15948bc296cf70e87f203" autoplay muted loop playsinline controls></video>

*Retry clears the counts and keeps each target’s number.* [Open the clip](../media/break-the-targets-random-retry.mp4)

### Save and load a course

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/2c7c8c818388f52508f5eeba6ac6cda92aa3a7dc" autoplay muted loop playsinline controls></video>

*Save Layout 2, then load it to restore both targets.* [Open the clip](../media/break-the-targets-save-and-load.mp4)

### In a waiting room

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/3f3bb53a591ebdb4b274a72d9b26b96fc7f33583" autoplay muted loop playsinline controls></video>

*Simon breaks the target with his selected jab.* [Open the clip](../media/break-the-targets-waiting-room.mp4)

## Place targets and race the clock

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/19abf9694f4aafea687f9e5c1f00076cfa015643" autoplay muted loop playsinline controls></video>

*Place a target, start the clock, then stop the game.* [Open the clip](../media/tut-btt-place-start-stop.mp4)

| Step | What to do |
|---|---|
| 1. Open placement | Open [Practice games](../menu/practice-games.md) → **Break the Targets** → **Place targets**. Start opens placement without targets. |
| 2. Lay out the course | Stick or D-pad moves the crosshair; A places a target, up to 30. |
| Solid stage | Targets appear immediately. The next frame removes new targets inside solid stage. |
| Choose a kind | X switches red and purple. Purple has purple bands and dark rings. |
| 3. Undo | B removes the last target; press Y twice to clear all. |
| 4. Race | Press Plus; your first gameplay input starts the clock. |
| Win | Break every red target to stop the clock. |
| Purple failure | Breaking purple fails the run and starts over. |
| Keep this course | Use the Save chord while placing; edited layouts save as new layouts. |
| Recall a course | ZL + Left/Right selects a recent layout; the Load chord loads it. |
| Start from save state | On loads your [Load save state](../menu/saves.md) at Start and after each run. |
| Clock with On | Inputs start the clock only after the load has landed or was refused. |
| Random slots | A course start loads the bound save, not a random slot. |
| Save with On | The course remembers the save bound when you save it. |
| Load a course | Its remembered save is bound again; Load goes there. |
| Deleted save | The binding stays as it is; Load uses the current save. |
| Off | Fighters stay where they are on a restart. |
| Remove a layout | While placing, press ZL + Y twice on the selected layout. |
| Purple failure clip | PENDING. |
| Course win clip | PENDING. |

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/703a9092edfa9ab9fe550774daef5a1bd1eca254" autoplay muted loop playsinline controls></video>

*Solid stage rejected · 2026-12-02 · 0.3.0 606497f3.* [Open the clip](../media/battlefield-target-placement.mp4)
