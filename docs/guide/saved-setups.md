# Saved set-ups

The named lists have run in Eden in all three games; a set-up from a replay is **PENDING**, and the scenario marks are shown in part.

| Part | Built | Shown in Eden |
|---|---|---|
| Named lists: save, load, rename, duplicate, delete | Yes, reviewed | Yes, in all three games |
| A set-up from a replay frame (ZL+A) | Yes, reviewed | The question and a refusal: yes. A set-up made: PENDING |
| Scenario marks on the replay timeline (Plus, Minus) | Yes, reviewed | Off stage, Juggle: yes. Ledge trap, Plus, Minus: PENDING |

## Save and load a set-up

![Two ways to make a saved set-up, and how one is played](../diagrams/saved-setups-flow.svg)

*From a placed start or a replay frame to Start.* [Open the diagram](../diagrams/saved-setups-flow.svg)

| Goal | What to do | Shown in Eden |
|---|---|---|
| Make a start | Use **Set up…** in the game's screen ([Practice games](../menu/practice-games.md#guard-the-edge-and-juggler)). | yes (rc.16) |
| Save it | Choose **Save this set-up…** and name it. | yes |
| Open the list | **Saved set-ups** lists this game's files for the stage in play. | yes |
| Load one | Press A on a file, choose **Load**, then **Start**. | yes |
| Rename, copy or remove one | The file's own screen has Rename, Duplicate and Delete. Delete asks once. | yes |
| Find one quickly | The five used last come first; the rest follow by name. | yes for the last used; by name PENDING |
| Keep it after closing the game | Files stay on the card in `sd:/ultimate/TrainingRooms/drill_setups/`. | yes: files from an earlier boot loaded |

Every yes above is from Guard the Edge on Final Destination; save and Load then Start also ran in Juggler and Ledge Trap.

## What a set-up keeps

| Kept in the file | Stays a menu setting |
|---|---|
| Both starts and the CPU's percent | All three games: Attempts |
| Its game, stage, stage form and floor | Guard the Edge, Juggler: CPU fighter and mode, Reaction, Zoom landing window |
| Guard the Edge: Under the stage, CPU midair jumps | Ledge Trap: CPU fighter and level, Fail after, Round time |
| Ledge Trap: Ledge options | |

Loading writes the kept percent (shown in Eden) and options (PENDING) into the game's rows; Juggler has no percent row, so its percent stays in the set-up.

## Make a set-up from a replay

Recordings made before rc.17 don't store their stage, so stages with the same main floor, such as Battlefield and Final Destination, aren't told apart.

| Goal | What to do | Shown in Eden |
|---|---|---|
| Open a capture | Choose **Replay window**, then a capture ([Crop](recording.md#crop)). | yes (rc.16) |
| Choose your side | D-pad Up/Down picks the fighter you play; the other becomes the CPU. | PENDING |
| Find a moment | Coloured marks sit under the timeline: Off stage, Juggle, Ledge trap. | yes for Off stage and Juggle; Ledge trap PENDING |
| Step through marks | Plus jumps to the next mark, Minus to the previous. Both wrap. | PENDING |
| Make the set-up | Press ZL+A or ZR+A (GameCube: Z+A), pick a game the frame fits, then name it. | PENDING |
| On a mark | The question opens with that mark's game selected; without a mark, pick one. | PENDING |
| Play it | It is saved first in that game's list; load it there. | PENDING |

| Mark | Colour | Makes a set-up for | In short, a frame qualifies when |
|---|---|---|---|
| Off stage | Orange | Guard the Edge | The other fighter is airborne off stage or under it; you stand near that ledge. |
| Juggle | Blue | Juggler | The other fighter is in hitstun or falling, 20 units up; you are below, nearby. |
| Ledge trap | Violet | Ledge Trap | The other fighter hangs on an open ledge; you stand near it on that floor. |

## Good to know

| If | Then |
|---|---|
| Load does nothing but show a notice | A set-up loads only on the floor it was made on. |
| The list looks empty | It shows only this game's files for this stage and form. |
| A game can't take the frame | The other fighter's place doesn't fit that game, or no floor is under you. |
| No marks appear | No moment qualifies, the capture doesn't fit this stage, or it isn't two fighters. |
| The percent looks wrong | A replay keeps no percent; the game's CPU percent is used (Juggler: 60). |
