# Saved set-ups

Name a start in Guard the Edge, Juggler or Ledge Trap and load it later, or make one from a replay frame.

## Save and load a set-up

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/6c4b57065d8b1194866931942d0e2aac5116bc2a" autoplay muted loop playsinline controls></video>

*Saved set-ups: pick a file, Load, then Start.* [Open the clip](../media/tut-saved-setups-load.mp4)

| Goal | What to do |
|---|---|
| Make a start | Use **Set up…** in the game's screen ([Practice games](../menu/practice-games.md#guard-the-edge-and-juggler)). |
| Save it | Choose **Save this set-up…** and name it. |
| Open the list | **Saved set-ups** lists this game's files for the stage in play. |
| Load one | Press A on a file, choose **Load**, then **Start**. [Clip](../media/tut-ledge-trap-setup-play.mp4) *rc.17, 2026-12-01* |
| Rename, copy or remove one | The file's own screen has Rename, Duplicate and Delete. Delete asks once. |
| Find one quickly | The five used last come first; the rest follow by name. |
| Keep it after closing the game | Files stay on the card in `sd:/ultimate/TrainingRooms/drill_setups/`. |

## What a set-up keeps

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/9092068791db95311050dc56a84cacfa5a49d5a5" autoplay muted loop playsinline controls></video>

*Load writes the set-up's CPU percent into the row.* [Open the clip](../media/tut-saved-setups-keeps.mp4)

| Kept in the file | Stays a menu setting |
|---|---|
| Both starts and the CPU's percent | All three games: Attempts |
| Its game, stage, stage form and floor | Guard the Edge, Juggler: CPU fighter and mode, Reaction, Zoom landing window |
| Guard the Edge: Under the stage, CPU midair jumps | Ledge Trap: CPU fighter and level, Fail after, Round time |
| Ledge Trap: Ledge options | |

Loading writes the kept percent and options into the game's rows; Juggler has no percent row, so its percent stays in the set-up.

## Make a set-up from a replay

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/7337298763b8d68980b0118221dcee4610a75a38" autoplay muted loop playsinline controls></video>

*A Juggle mark becomes a saved Juggler set-up.* [Open the clip](../media/tut-setup-from-replay.mp4)

![Two ways to make a saved set-up, and how one is played](../diagrams/saved-setups-flow.svg)

*From a placed start or a replay frame to Start.* [Open the diagram](../diagrams/saved-setups-flow.svg)

Recordings made before rc.17 don't store their stage, so stages with the same main floor, such as Battlefield and Final Destination, aren't told apart.

| Goal | What to do |
|---|---|
| Open a capture | Choose **Replay window**, then a capture ([Crop](recording.md#crop)). |
| Choose your side | D-pad Up/Down picks the fighter you play; the other becomes the CPU. |
| Find a moment | Coloured marks sit under the timeline: Off stage, Juggle, Ledge trap. |
| Step through marks | Plus jumps to the next mark, Minus to the previous. Both wrap. |
| Make the set-up | Press ZL+A or ZR+A (GameCube: Z+A), pick a game the frame fits, then name it. |
| On a mark | A mark preselects its game; without one, pick a game. [Clip](../media/tut-ledge-trap-from-replay.mp4) *rc.17, 2026-12-01* |
| Play it | It is saved first in that game's list; load it there. |

### Replay marks and qualifying frames

| Mark | Colour | Makes a set-up for | In short, a frame qualifies when |
|---|---|---|---|
| Off stage | Orange | Guard the Edge | The other fighter is airborne off stage or under it; you stand near that ledge. |
| Juggle | Blue | Juggler | The other fighter is in hitstun or falling, 20 units up; you are below, nearby. |
| Ledge trap | Violet | Ledge Trap | The other fighter hangs on an open ledge; you stand near it on that floor. |

## Good to know

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/1d9a0b1f25655bb29144da08ff1540566f12bb4e" autoplay muted loop playsinline controls></video>

*Juggler's list is empty; Guard the Edge's holds the file.* [Open the clip](../media/tut-saved-setups-lists.mp4)

| If | Then |
|---|---|
| Load does nothing but show a notice | A set-up loads only on the floor it was made on. |
| The list looks empty | It shows only this game's files for this stage and form. |
| A game can't take the frame | The other fighter's place doesn't fit that game, or no floor is under you. |
| No marks appear | No moment qualifies, the capture doesn't fit this stage, or it isn't two fighters. |
| The percent looks wrong | A replay keeps no percent; the game's CPU percent is used (Juggler: 60). |
