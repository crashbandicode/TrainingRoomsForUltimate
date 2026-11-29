# Saved set-ups

Keep named starts for Guard the Edge, Juggler and Ledge Trap, or make one from a replay frame.

| Part | Built | Shown in Eden |
|---|---|---|
| Named lists: save, load, rename, duplicate, delete | Yes, in review | PENDING |
| A set-up from a replay frame (ZL+A) | In progress | PENDING |
| Scenario marks on the replay timeline (Plus, Minus) | In progress | PENDING |

## Save and load a set-up

![Two ways to make a saved set-up, and how one is played](../diagrams/saved-setups-flow.svg)

*From a placed start or a replay frame to Start.* [Open the diagram](../diagrams/saved-setups-flow.svg)

| Goal | What to do | Shown in Eden |
|---|---|---|
| Make a start | Use **Set up…** in [the game's screen](../menu/practice-games.md#guard-the-edge). | yes (rc.16) |
| Save it | Choose **Save this set-up…** and name it. | PENDING |
| Open the list | **Saved set-ups** lists this game's files for the stage in play. | PENDING |
| Load one | Press A on a file, choose **Load**, then **Start**. | PENDING |
| Rename, copy or remove one | The file's own screen has Rename, Duplicate and Delete. Delete asks once. | PENDING |
| Find one quickly | The five used last come first; the rest follow by name. | PENDING |
| Keep it after closing the game | Files stay on the card in `sd:/ultimate/TrainingRooms/drill_setups/`. | PENDING |

## What a set-up keeps

| Kept in the file | Stays a menu setting |
|---|---|
| Both starts and the CPU's percent | CPU fighter and mode, Reaction |
| Its game, stage, stage form and floor | Attempts, Zoom landing window |
| Guard the Edge: Under the stage, CPU midair jumps | Ledge Trap: Fail after, Round time |
| Ledge Trap: Ledge options | |

Loading writes the kept percent and options into the game's rows, so the rows show what will run (PENDING).

## Make a set-up from a replay

| Goal | What to do | Shown in Eden |
|---|---|---|
| Open a capture | Choose **Replay window**, then a capture ([Crop](recording.md#crop)). | yes (rc.16) |
| Choose your side | D-pad Up/Down picks the fighter you play; the other becomes the CPU. | PENDING |
| Find a moment | Coloured marks sit under the timeline: Off stage, Juggle, Ledge trap. | PENDING |
| Step through marks | Plus jumps to the next mark, Minus to the previous. Both wrap. | PENDING |
| Make the set-up | Press ZL+A on any frame, pick the game, then name it. | PENDING |
| Play it | It is saved first in that game's list; load it there. | PENDING |

| Mark | Colour | Makes a set-up for | The frame qualifies when |
|---|---|---|---|
| Off stage | Orange | Guard the Edge | The other fighter is airborne off stage; you stand near that ledge. |
| Juggle | Blue | Juggler | The other fighter is in hitstun or falling above the stage; you are below. |
| Ledge trap | Violet | Ledge Trap | The other fighter hangs on a ledge; you stand near it. |

## Good to know

| If | Then |
|---|---|
| Load does nothing but show a notice | A set-up loads only on the floor it was made on. |
| The list looks empty | It shows only this game's files for this stage and form. |
| A game can't take the frame | The other fighter isn't off stage, above the stage or at a ledge there. |
| No marks appear | The capture doesn't fit this stage, or holds more or fewer than two fighters. |
| The percent looks wrong | A replay keeps no percent; the game's CPU percent is used (Juggler: 60). |
