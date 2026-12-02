# Practice games

On Fighters & Stages, A on a game opens its screen: Start first, then the settings below.

## Eggs-ercise

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/d146fc36a0ab8dacc74690ea1c4e9dd700ddb96d" autoplay muted loop playsinline controls></video>
*A opens Eggs-ercise; Start begins it, Stop ends it.* [Open the clip](../media/tut-practice-start-stop.mp4)

Break the targets that appear ([guide](../guide/eggs-ercise.md)).

| Setting | Values (default in bold) | What it does |
| --- | --- | --- |
| Start, Stop | | Starts the game and closes the menu. Stop ends it. [A target hit](../media/tut-eggs-hit.mp4) |
| Eggs-ercise | **1 minute**, 10 targets, 20 targets, Free practice | The goal or the time limit. |
| Breaks on | **Any attack**, Aerials, Hits of 12%+ | Which of your hits break a target, projectiles included. |
| Target | **Disc**, CPU | CPU flies like a disc. With [Hide CPU](cpu.md#hide-cpu) on, a disc replaces it. |
| Target speed | **Normal**, Slow, Fast | Slow is half speed. Fast is one and a half times as fast. |
| Spawn area | **In view**, Whole stage, Off stage | Each checked area has the same chance. |
| Off-stage zone… | Opens the zone editor | The edges of this stage's off-stage area. |
| Moving paths | Axe, Galaxian, Boomerang, Homing Missile, **Pop up** | Each checked flight path has the same chance. |
| Target expiry | **Off**, 1 to 10 seconds | Replaces an unhit target after that time. |
| Hit streak | **Off**, On | Shows your streak and session best. A whiff resets it. |
| CPU during a game | **Hide**, Show | Hides the opponent during Eggs-ercise unless it is the target. |

## Break the Targets

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/b59c1016982ffa00de0ac1e7ef767e10babde83b" autoplay muted loop playsinline controls></video>

*The run ends with the purple target still standing.* [Open the clip](../media/tut-btt-purple.mp4)

Place up to 30 targets, break red against the clock and avoid purple ([guide](../guide/break-the-targets.md)).

| Setting | Values (default in bold) | What it does |
| --- | --- | --- |
| Start, Stop | | With no red targets on this stage, Start opens placement. [Clip](../media/tut-btt-place-start-stop.mp4) |
| Record Trace | Player 1 | Start and stop with your Record chord. |
| Review Trace | Last trace | Step to an active frame. A selects or removes the highlighted hitbox. |
| Projectiles break targets | Off, **On** | Includes your fighter’s projectiles, even Pikachu’s Thunder bolt. |
| Place targets | Opens the placing view | A places, B undoes, X switches red / purple, Plus starts. |
| Saved layouts | Opens this stage's layouts | The five used last come first. |
| Purple targets | Purple bands, dark rings | Breaking one starts the run over. |
| Start from save state | **Off**, On | On loads your [Load save state](saves.md) at Start, failure and finish. |
| Target requirements | **Any selected**, Random per target | Random assigns a selected hitbox number to each red target. |
| Wrong hit flash | Off, On | Flashes the target when a wrong hitbox touches it. |
| Accuracy tracking | Off, On | Shows valid hits, wrong hits and precision. |
| Course saved with On | | Remembers the bound save; loading the course binds it again. |
| Deleted course save | | Load stays on its current save. |
| Hit streak | **Off**, On | As in Eggs-ercise. |
| CPU during a game | **Hide**, Show | The same setting as in Eggs-ercise. |

## Tech practice

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/2ce004caee45dc588b48d099ef80e596c43116b0" autoplay muted loop playsinline controls></video>

*A tech lands and is graded Perfect.* [Open the clip](../media/tut-tech-lands.mp4)

Tech a launch at a chosen or random surface; Set uses the low end of a range ([guide](../guide/tech-practice.md)).

| Setting | Values (default in bold) | What it does |
| --- | --- | --- |
| Start, Stop | | Start launches practice. Tech wizard and Tech point open separate setup views. |
| Tech practice | **20 attempts**, 10 attempts, 1 minute, 3 minutes, Free practice | How long a session lasts. |
| Tech wizard | Opens the wizard | Choose a spot, angle, start distance and hit. |
| Surface | **Any**, Floor, Wall, Ceiling (underside), Chosen point | Where each launch is aimed. |
| Tech point | Opens the crosshair | Stick moves, A sets the point, X starts. |
| Damage, Damage range | **Set**, Random; 0 to 150% by 5, **60%** | Your percent before the hit. |
| Launch speed, its range | **Set**, Random; knockback 80 to 250 by 10, **100** | The launch's strength. |
| Hit damage, its range | **Set**, Random; 1 to 30%, **12%** | The percent the hit adds. It also sets the freeze. |
| Angle, Angle range | **Auto (approximate)**, Set, Random; **0 to 355°**, steps of 5° | World launch angle: right is 0°, up is 90°. |
| Start position, Start range | **Auto (approximate)**, Set, Random; -120 to 120 units, **-40 to 40** | Your start offset from the point. |
| Time to contact, Time range | Set, **Random**; 10 to 60 frames, **20 to 40** | With Auto start, knockback limits the random draw: 20–38 frames at factory settings. |
| DI, DI direction | **Off**, Player, Set, Random; a direction, **Neutral** | Off is neutral. Player reads your stick. |
| Facing | **Toward the point**, Left, Right, Random | Which way you face at the start. |
| Delay before launch, Delay range | **Set**, Random; 10 to 90 frames, **30** | The wait at the start. Player 1 is held meanwhile. |
| Camera | **Follow**, Whole stage | Follow the attempt, or frame the whole stage. |
| Skip wizard preview | On, **Off** | On: A after Hit starts at once, without the Preview step. |

## Mash out and Parry practice

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/48415ed2d8d2476130d914666584abf824135ae4" autoplay muted loop playsinline controls></video>

*Mash out: Good at 30 frames, Poor at 90.* [Open the clip](../media/tut-mash-out.mp4)

Escape a capture, or parry the CPU's recorded move ([Mash out](../guide/mash-out.md), [Parry practice](../guide/parry-practice.md)).

| Setting | Values (default in bold) | What it does |
| --- | --- | --- |
| <a id="mash-out"></a>Mash out: Start, Stop | | It runs until Stop. |
| Mash out: Fighter and move | A fighter and its move, or Random; **Mario · Grab, Standing** | The capture to escape. |
| <a id="parry-practice"></a>Parry practice: Start, Stop | | Play the CPU's macro as usual. Every hit is one attempt. [Clip](../media/tut-parry-lands.mp4) |
| Parry practice | **10 attempts**, Free practice | Ten attempts end a set with a summary. |
| Saved parry practices | Opens your saved practices | Use one to start on menu close with its CPU macro and Loop. |
| Save this parry practice | | Saves the CPU's active macro and Loop as a practice. |

## Guard the Edge and Juggler

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/4f617bfcf12709db297f3a6d204e1dc029aef9b4" autoplay muted loop playsinline controls></video>

*Guard the Edge: Set up…, the placing view, three attempts.* [Open the clip](../media/tut-guard-edge-setup-and-score.mp4)

Keep the CPU off stage, or in the air ([Guard the Edge](../guide/guard-the-edge.md), [Juggler](../guide/juggler.md)).

| Setting | Values (default in bold) | What it does |
| --- | --- | --- |
| <a id="guard-the-edge"></a><a id="juggler"></a>Start, Stop | | Reuses your set-up on the floor it was made on. Otherwise the set-up opens. |
| CPU fighter and mode | **Current CPU**, or a fighter; **CPU 9**, CPU 1 to 8, Perfect, Hero's Zoom | The CPU's fighter and how it recovers or escapes. |
| Reaction | Frame-perfect, **Human 12 f**, Custom 1 to 30 frames | The CPU's reaction delay. Greyed unless the mode is Perfect. |
| Set up… ([Clip](../media/tut-place-crosshair.mp4)) | Opens the set-up | Place the CPU first, then yourself. [Juggler](../guide/juggler.md) also asks for CPU percent. |
| Saved set-ups | Opens this game's set-ups on this stage | Load, rename, duplicate or delete; also made from a replay frame. Loading checks the floor. |
| Save this set-up… | Opens the name keyboard | In all three games: saves the starts, percent and start options. |
| Attempts | **10**, 20, Free | How many attempts are scored. |
| <a id="zoom-landing-window"></a>Zoom landing window | 1 to 30 frames, **10** | Hit or grab Hero during descent or within this many frames after touchdown. |
| Guard the Edge: Under the stage | On, **Off** | On: the CPU's start may be under the stage. |
| Guard the Edge: CPU percent | 0 to 300%, **100%** | The CPU's damage at the start of each attempt. |
| Guard the Edge: CPU midair jumps | **Kept**, Used | Used: the CPU starts with every midair jump already spent. |
| <a id="ledge-trap"></a>Ledge Trap | A practice game | The CPU takes ledge options; keep it off stage. |

## Good to know

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/37c5bfc34a34e2b10cdb124a7c96faaff3838dcb" autoplay muted loop playsinline controls></video>
*Stopping Eggs-ercise changes its first row back to Start.* [Open the clip](../media/rc15-practice-menu-stop.mp4)

| If | Then |
| --- | --- |
| You start a second game | The first one stops. Only one game runs at a time. |
| You close the menu with B after browsing settings | Browsing alone starts nothing; using a saved parry practice starts it on close. |
| You change a setting while a game runs | It applies at the next Start. |
| A Guard the Edge KO does not count | Check the [ground or ledge return window](../guide/guard-the-edge.md). |
| Start reopens a saved set-up | Different floor, or Guard the Edge saved an under-stage start now disallowed. |
