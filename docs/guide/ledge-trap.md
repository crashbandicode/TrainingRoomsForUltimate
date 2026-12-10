# Ledge Trap

## Keep the CPU off the stage

![Ledge Trap with CPU level directly below Start and Round rules at the bottom.](../media/055-trap-root.webp)

*CPU level wraps from 9 to 1.*

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/0efe3cf261fcd828bc112098bc06d90bc7a55da2" autoplay muted loop playsinline controls></video>

*Set up…: the CPU hangs left, then Y moves it right.* [Open the clip](../media/tut-ledge-trap-hang.mp4)

| Step | What to do |
|---|---|
| 1. Choose a floor | Stand on the floor to guard. Open [Practice games](../menu/practice-games.md#ledge-trap) → **Ledge Trap**. |
| 2. Pick the CPU's ledge | In **Set up…** the CPU hangs on a ledge. Y takes the other; A accepts. |
| 3. Pick your spot | Move with the stick or D-pad, then press A. |
| 4. Start | Preview marks both starts. A or Plus starts; B goes back a page. |
| 5. Wait for Ready | The CPU keeps hanging while Ready counts, then takes a ledge option. |
| 6. Trap it | Hit or grab the CPU before it has stood on the stage too long. |
| Retry | **Start** reuses the set-up on the same stage and floor; otherwise Set up… opens. |
| [Round rules](../media/055-trap-rules.webp) | Set CPU percent, Ledge Delay and the two timers. |
| Keep a set-up for later | See [Saved set-ups](saved-setups.md). |

## How a round ends

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/0cdb9e1c45923b562b0d00a5f7d92892b48994f1" autoplay muted loop playsinline controls></video>

*Each round is scored on the HUD, then Ready returns.* [Open the clip](../media/tut-ledge-trap-round-end-alt.mp4)

| Result | When |
|---|---|
| Kept off · KO | The CPU is KO'd after it was hit or grabbed. [A getup caught](../media/tut-ledge-trap-catch.mp4) |
| Kept off · time | **Round time** runs out before a KO or On stage. |
| On stage | The CPU's standing time within your floor's ends reaches **Time allowed on stage**. |
| P1 KO | You are KO'd before the CPU is. |
| Unresolved | The CPU is KO'd untouched. |
| Unresolved after 2 seconds | Since release, the CPU hasn't touched ground, hung, been hit or been grabbed. |

## The timers

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/ceaa2531e8c3fbebeee94cbb3ef967b73c7d4059" autoplay muted loop playsinline controls></video>

*“Fail after” is now Round rules → Time allowed on stage.* [Open the clip](../media/tut-ledge-trap-timers.mp4)

| Timer | Values (default in bold) | What it does |
|---|---|---|
| Time allowed on stage | **2.0 s**, 2.5 s, 3.0 s | How long the CPU may stand within your floor's ends. |
| Standing timer, paused | | Within the floor's ends: airborne, hitlag, hitstun or down after a hit. |
| Standing timer, reset | | A grab, a ledge hang, or going beyond the floor's ends restarts it. |
| Round time | 20 s, **30 s**, 60 s, Until KO | When it ends, the round counts as kept off. |
| The hang | | Once caught, the CPU stays hanging through Set up… and Ready. |

## Settings

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/18d524c6478e01c731eca12c9d9d77efc031abaa" autoplay muted loop playsinline controls></video>

*The Ledge options checklist, then CPU percent.* [Open the clip](../media/tut-ledge-trap-settings.mp4)

| Setting | Values (default in bold) | What it does |
|---|---|---|
| Ledge options | **Neutral Getup, Roll, Jump, Getup Attack** | Random among ticked options. With none ticked, all four are available. |
| Round rules → Ledge Delay | 0 to 300 frames in steps of 10, **no wait** | Frames before the option; shared with [CPU → Ledge Delay](../menu/cpu.md#ledge-delay). |
| Round rules → CPU percent | 0 to 300%, **60%** | The CPU's damage at the start of each attempt. |
| Session | **10 attempts**, 20 attempts, Free practice | How many attempts are scored; Unresolved ones aren't counted. |
| CPU level | 1 to **9** | Press Left/Right below Start, or A to open the level list. |
| CPU fighter | **Current CPU**, or a fighter | X previews forms. A selects the highlighted portrait. |

## Good to know

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/747c6f9013e6eadb736a4d192a46e3758edc3191" autoplay muted loop playsinline controls></video>

*On Battlefield, Y moves the CPU to the other ledge.* [Open the clip](../media/tut-ledge-trap-battlefield.mp4)

| If | Then |
|---|---|
| You play another stage | Set up… offers that floor's ledges; Y takes the other one. |
| Y changes nothing | The floor has only one usable ledge. |
| You practise in a waiting room | Ledge Trap runs there too, with the same hang. |
| The CPU was beside the ledge before | rc.16 held it in the air there; it now hangs. |
