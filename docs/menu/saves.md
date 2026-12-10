# Saves

Retry positions with [save states](../guide/save-states.md), or keep named setups without overwriting your bound save.

## Save states

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/2f0394ea36fb533c09e157925c016b4e369ab2a6" autoplay muted loop playsinline controls></video>

*Load returns both fighters after two jabs.* [Open the clip](../media/tut-save-load.mp4)

| Setting | Choices; default in bold | What it does |
| --- | --- | --- |
| <a id="save-states-1"></a>Save States | **On**, Off | Enables Save and Load; turning it off cancels a pending load. |
| <a id="mirroring"></a>Mirroring | **None**, Alternate, Random | Flips positions and facing; Alternate flips the first load after saving, then every other. |
| <a id="auto-load-on-death"></a>Auto-load on death | On, **Off** | KO loads the bound save or chosen setup; without either, the fighter respawns. |

## Damage on load

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/f3c84adb409c0422d29bcf0f85696d8e143511d9" autoplay muted loop playsinline controls></video>

*Load at zero damage or restore the saved percentages.* [Open the clip](../media/rc11-damage-on-load.mp4)

Choose damage per fighter, with editable ranges for Random Value.

| Setting | Choices; default in bold | What it does |
| --- | --- | --- |
| <a id="player-damage-on-load"></a>Player damage on load | **Default (0%)**, Save State, Random Value | Starts Player 1 at zero, saved damage, or a random percentage. |
| <a id="player-damage-range"></a>Player damage range | 0-255%, half-percent steps; **0-150%** | Sets the minimum and maximum for Player 1's random damage. |
| <a id="cpu-damage-on-load"></a>CPU damage on load | **Default (0%)**, Save State, Random Value | Chooses how much damage the CPU starts with. |
| <a id="cpu-damage-range"></a>CPU damage range | 0-150%, half-percent steps; **0-150%** | Sets the minimum and maximum for the CPU's random damage. |

## Character buffs

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/be5af3cbd9b438fe261c0cd4877c5b64a5fd0995" autoplay muted loop playsinline controls></video>

*Earlier build · Load summons Arsène for Joker.* [Open the clip](../media/rc11-buffs-on-load.mp4)

**Natural** leaves each fighter’s mechanic alone.

| Control | In Buffs |
| --- | --- |
| <a id="buffs"></a>D-pad | Move between portraits or card controls. The cursor skips grey portraits. |
| Role marks | Red `+` marks Player settings, blue `+` CPU settings. |
| ZR | Switch between Player and CPU on either screen. |
| A | Open the card. Tick, cycle forward or swap two Pikmin slots with their maturities. |
| X | On the tile, preview the next [form](fighters-and-stages.md#fighter-forms). On the card, cycle backward or decrement. |
| Numbers | A edits, Up/Down adjusts, A/B finishes. |
| Y | Reset this fighter and role to Natural, including during numeric editing. |
| B | Close the card outside numeric editing. |
| Hats and items | **Fighters & Stages → Extras** has [Kirby Hats](fighters-and-stages.md#kirby-hats) and [Give item](fighters-and-stages.md#give-item). |

### When buffs apply

| When buffs apply | Who receives them |
| --- | --- |
| Load, waiting-room quick reset, Training [L+R+A](display-and-controls.md#l-r-a-reset) | Both matching fighters. |
| Eggs-ercise and Break the Targets | Player and participating CPU. |
| Tech practice | Player, after point or wizard confirmation if used. |
| Mash out, Guard the Edge, Juggler, Ledge Trap | Both fighters when the pair is ready. |
| Direct drill starts | Apply before play, including with Save States Off. |
| Parry macro restore or Break the Targets **Start from save state** | Apply once through the restore. |
| Terry and Lucario | Damage presets show a notice when they change the starting percent. |
| Guard the Edge, Juggler or Ledge Trap CPU; Eggs CPU target; Tech Player | For GO or Aura, set the drill's percent. |

### Fighter buffs

| Fighter | Setting | Values | Clip |
| --- | --- | --- | --- |
| Hero | Acceleratle, Oomph, Psyche Up, Bounce<br> MP | **Natural**, ticked (cast each)<br> **Natural**, 0–100 MP (set after casting) | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/850da5e87ca593d575faf3b2889ba37507e490a0" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-hero.mp4) |
| Joker | Arsène<br> Rebel Gauge | **Natural**, Off, On<br> **Natural**, 0–99% with Arsène Off, 0–100% with Arsène On | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/4a78b4d806689034228aadce666068d1a02f710d" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-joker.mp4) |
| Wii Fit Trainer | Deep Breathing | **Natural**, Off, Active | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/0533d8afd15236bc19437565865d4705cb208784" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-wii-fit-trainer.mp4) |
| Cloud | Limit | **Natural**, 0–100% | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/0ac1c10aa56b3b404b0c801dc568fcc7541c208d" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-cloud.mp4) |
| Little Mac | KO Meter | **Natural**, 0–100% | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/d8e61895655d72195826257f031350c1c105db61" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-little-mac.mp4) |
| Sephiroth | Wing | **Natural**, Off, Active | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/a2b7badaea9a211cb58a6f1cf4ee2923cae32ca2" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-sephiroth.mp4) |
| Shulk | Monado Arts | Tick coloured Arts to activate one at random, or leave all unticked for **Natural**. | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/80708ffe0e9cd39673d8aad885ab9b48484c72a2" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-shulk.mp4) |
| Min Min | Power Dragon<br> Right ARM | **Natural**, Off, Active<br> **Natural**, Ramram, Megawatt, Dragon | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/a6ce1f3b3e9478586305d38d803c1d7a71e74233" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-min-min.mp4) |
| Wario | Waft | **Natural**, Empty, Mini, Half, Full | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/f332612b83fffa38b44c6d81c809aa6d96e20be1" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-wario.mp4) |
| Kazuya | Rage | **Natural**, Off (used for this stock), Active | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/cd4a90589e4f76da2e8525303983169a79d28e00" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-kazuya.mp4) |
| Incineroar | Revenge | **Natural**, 1x (clears Revenge), 1.5x, 2x, 2.5x, 3x | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/f7e993b45f8da4f64c30959c2d92bbfaa2ae1463" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-incineroar.mp4) |
| Mr. Game & Watch | Oil Panic | **Natural**, Empty, 1, 2, Full | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/3b1a3c95603d1b7a116e2bfc4ec6083dc9ee389f" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-mr-game-and-watch.mp4) |
| Sora | Magic | **Natural**, Fire, Thunder, Blizzard | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/58db85883a63c73477db1c04cb0ccb28bbbb3225" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-sora.mp4) |
| Terry | GO | **Natural**, Off (below the GO threshold), Active (at or above the threshold) | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/97ff04a266a60355477cd3a5e461a988629d4c0c" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-terry.mp4) |
| Lucario | Aura | **Natural**, Minimum, Normal, Maximum (the game's three aura damage points) | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/1d448d15c113ec7f769c0733c634a7b6231eaad8" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-lucario.mp4) |
| Olimar | Colour and maturity, slots 1–3 (1 attacks next)<br> Swap 1-2, Swap 2-3<br> Next to pluck | **Natural**<br> Red, Yellow, Blue, White, Purple, None (slots only)<br> Leaf, Bud, Flower (maturity) | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/77b19a8a9900b4042ffa903f8540387a28833343" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-olimar.mp4) |
| Rosalina & Luma | Luma<br> Luma health<br> Luma respawn (when Absent) | **Natural**, Present, Absent<br> **Natural**, 1–40 HP<br> **Natural**, 1–10 s | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/3585b881491007dfc45c945258b08083add7abcf" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-rosalina.mp4) |
| Ice Climbers | Partner damage | **Natural**, 0–150% for the follower. [Solo](fighters-and-stages.md#solo-popo-original-ice-climbers) has no partner. | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/e4b43d7f21bc8bc8abeedd39118a00b88ff602ce" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-ice-climbers.mp4) |
| Banjo & Kazooie | Wonderwings | **Natural**, 0–5 feathers | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/701f31e7fb0866a162e559219a84758eafa95ff0" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-banjo.mp4) |
| Steve (materials) | Dirt, Wood, Stone, Iron, Gold, Diamond, Redstone | **Natural**, Dirt/Wood/Stone/Iron 0–100 (100 combined)<br> Gold 0–12, Diamond 0–5, Redstone 0–15 | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/33a4c184687e4685a8477a200fed027918125c05" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-steve-materials.mp4) |
| Steve (tools) | Sword, Pickaxe, Axe<br> Tool durability | **Natural**, Wood, Stone, Iron, Gold, Diamond<br> **Natural**, Full, Half, Broken | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/b938a2fca07f5c0a871cbf1cc115b5269cb3eedc" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-steve-tools.mp4) |
| Robin | Levin Sword, Thunder, Arcfire, Elwind, Nosferatu | **Natural**, 0–8, 0–20, 0–6, 0–10, 0–3 uses respectively (0 starts recharge) | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/ecdadbb3cfeed79869a814dc29e8d2b77a2bb15b" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-robin.mp4) |
| R.O.B. | Fuel, Laser | **Natural**, 0–100% each | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/7d4cb6889e1d803ec61c2a892c20cac326541a3d" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-rob.mp4) |
| Inkling | Ink, Opponent ink | **Natural**, 0–100% each | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/652b1970a2af75a7038cd92e915d9b463d29a777" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-inkling.mp4) |
| King K. Rool | Belly armor | **Natural**, 1–100% | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/8273ce4489ddcefd903db4ecc0b8cd349b563cdb" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-king-k-rool.mp4) |
| Piranha Plant | Poison Breath | **Natural**, 0–100% | <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/f043906e081520701d5773e7b967e171a1cfe670" autoplay muted loop playsinline controls></video> [Open the clip](../media/buff-piranha-plant.mp4) |

### Hero's MP

Any spell combination can coexist with 0–100 MP, including Oomph and Bounce at zero.

### Joker's Rebel Gauge

| Arsène | Rebel Gauge |
| --- | --- |
| Natural | Keep both unchanged. |
| Off | Natural starts empty. Otherwise set up to 99%. Arsène leaves, then the gauge refills. |
| On | Percent sets remaining time. Natural gives full time; 0% expires next tick. |
| Live Off | Departure takes about a second. |
| Drill damage | The preset applies once. Drill damage then affects the gauge as in a match. |

### Olimar's Pikmin

| Slot | Appearance |
| --- | --- |
| Colour | A matching box, neutral for Natural or None. |
| Maturity | An adjacent shape for Leaf, Bud or Flower, empty for Natural. |
| White and Purple | Pink buds and flowers. |

### Steve's materials

Steve’s seven materials show icons during his matches and colour swatches otherwise.

## Setup library

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/62b6ca8fd32422444644ea39c81aed38a224a6bb" autoplay muted loop playsinline controls></video>

*Save setup here… adds Corner trap to the Setup library.* [Open the clip](../media/rc14-save-setup-here.mp4)

Keep a [named setup](../guide/save-states.md#making-a-setup) from current or Load-restored fighter positions.

| Setting | Input | What it does |
| --- | --- | --- |
| <a id="save-setup-here"></a>Save setup here... | Name, up to 48 characters | Saves both fighters where they stand without changing the bound save. |
| <a id="save-setup-from-bound-save"></a>Save setup from bound save... | Name, up to 48 characters | Copies both fighters' saved spots. They must have been saved on the same stage. |
| <a id="setup-library-1"></a>Setup library | Choose a named setup | Opens its actions; the footer shows both fighters, stage and spots. |

## A setup's own screen

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/6e8758ca241dbc8d09cc524cf7427b2bb47a224a" autoplay muted loop playsinline controls></video>

*Choosing the setup changes the next Load, not this spot.* [Open the clip](../media/rc14-setup-load-target.mp4)

| Action | Result |
| --- | --- |
| Restore here | Moves both fighters on close; later Load still uses the bound save. |
| Make Load use it | Sets this setup as the Load and Auto-load target without moving either fighter. |
| Rename | Changes the setup's name, not its identity. |
| Delete | Asks before removing the setup; your saves stay intact. |

## Good to know

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/2424854e2dc29b8427a5a56989fb14195ba67d0f" autoplay muted loop playsinline controls></video>

*Save is refused until Save States is turned on.* [Open the clip](../media/tut-notice-save-states-off.mp4)

| If | Then |
| --- | --- |
| Looking for the save files themselves? | Open [Save states & Macros](recording.md#save-states-macros) on Recording. |
| Rebound Save or Load conflicts with [Online Deluxe](../guide/controls.md#online-deluxe)? | Close its settings page before using that chord. |
| Restore here is refused | Check the [restore requirements](../guide/save-states.md#using-a-setup). |
| Respawn on platform is greyed | [Auto-load takes priority](fighters-and-stages.md#respawn-on-platform) while Save States is also On. |
| <a id="reset-page-to-defaults"></a>Reset page to defaults | Confirm to restore this page's [saved defaults](../guide/using-the-menu.md#your-defaults). |
