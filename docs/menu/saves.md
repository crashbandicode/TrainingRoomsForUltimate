# Saves

Use [save states](../guide/save-states.md) to retry a position, or keep named setups without overwriting your bound save.

## Save states

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/2f0394ea36fb533c09e157925c016b4e369ab2a6" autoplay muted loop playsinline controls></video>

*Load returns both fighters after two jabs.* [Open the clip](../media/tut-save-load.mp4)

| Setting | Choices; default in bold | What it does |
| --- | --- | --- |
| <a id="save-states-1"></a>Save States | **On**, Off | Enables Save and Load; turning it off cancels a pending load. |
| <a id="mirroring"></a>Mirroring | **None**, Alternate, Random | Flips positions and facing; Alternate flips the first load after saving, then every other. |
| <a id="auto-load-on-death"></a>Auto-load on death | On, **Off** | KO loads the bound save or chosen setup; without either, the fighter respawns. |

## Damage on load

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/f3c84adb409c0422d29bcf0f85696d8e143511d9" autoplay muted loop playsinline controls></video>

*Load at zero damage or restore the saved percentages.* [Open the clip](../media/rc11-damage-on-load.mp4)

Choose damage separately for each fighter; a range is editable only with Random Value selected.

| Setting | Choices; default in bold | What it does |
| --- | --- | --- |
| <a id="player-damage-on-load"></a>Player damage on load | **Default (0%)**, Save State, Random Value | Starts Player 1 at zero, saved damage, or a random percentage. |
| <a id="player-damage-range"></a>Player damage range | 0-255%, half-percent steps; **0-150%** | Sets the minimum and maximum for Player 1's random damage. |
| <a id="cpu-damage-on-load"></a>CPU damage on load | **Default (0%)**, Save State, Random Value | Chooses how much damage the CPU starts with. |
| <a id="cpu-damage-range"></a>CPU damage range | 0-150%, half-percent steps; **0-150%** | Sets the minimum and maximum for the CPU's random damage. |

## Character buffs

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/be5af3cbd9b438fe261c0cd4877c5b64a5fd0995" autoplay muted loop playsinline controls></video>

*Earlier build · Load summons Arsène for Joker.* [Open the clip](../media/rc11-buffs-on-load.mp4)

For all 25 fighters, **Natural** leaves the mechanic alone.

| In Buffs | What to do |
| --- | --- |
| <a id="buffs"></a>Open a fighter card | A opens the fighter’s pop-up over the grid. The cursor skips grey portraits. |
| Read the grid | Grey means unsupported. Red `+` marks Player overrides, blue `+` CPU. Both can appear. |
| Switch roles | ZR switches the editing role, Player or CPU, in the grid or on the card. |
| Move or preview a form | Use the D-pad to move. On the grid, X previews a shared portrait's next form. |
| Edit a tick box or choice | A ticks or cycles forward. X cycles backward. An empty tick box means Natural. |
| Edit a number | A starts editing. Up or Down changes the value. A or B finishes. X decrements. |
| Swap Pikmin slots | A swaps the two slots' colour and maturity settings. |
| Reset this fighter | Y returns all settings for this fighter and role to Natural, even while editing. |
| Go back | B closes the card when no number is being edited. |
| Choose a hat or item | Open [Kirby Hats](fighters-and-stages.md#kirby-hats) or [Give item](fighters-and-stages.md#give-item) under **Fighters & Stages → Extras**. |

| When buffs apply | How it works |
| --- | --- |
| Save-state load or waiting-room quick reset | Both matching fighters receive their selected buffs after the restore. |
| [L+R+A Reset](display-and-controls.md#l-r-a-reset) in Training | With no drill running, both matching fighters receive their selected buffs. |
| Eggs-ercise and Break the Targets | Player 1 and the CPU when the CPU participates. |
| Tech practice | Player 1, after confirming the point or wizard if used. |
| Mash out, Guard the Edge, Juggler, and Ledge Trap | Both fighters once the drill's pair is ready. |
| Drill starts without a restore | Buffs apply before play, even with Save States Off. |
| Parry macro restore or Break the Targets with **Start from save state** | The restore applies the buffs once. |
| Terry and Lucario damage presets | Presets adjust damage on restore, drill start and Training reset. A notice marks changes. |
| CPU in Guard the Edge, Juggler, Ledge Trap; Eggs-ercise target CPU; Player 1 in Tech | The drill's own percent applies. Set it to get GO or the Aura. |
| After buffs apply | Play as usual. Buffs can wear off and resources can be spent. |

| Fighter | Setting | Values | Clip |
| --- | --- | --- | --- |
| Hero | Acceleratle, Oomph, Psyche Up, Bounce<br> MP | **Natural**, ticked (cast each)<br> **Natural**, 0–100 MP (set after casting) | |
| Joker | Arsène<br> Rebel Gauge | **Natural**, Off, On<br> **Natural**, 0–99% with Arsène Off, 0–100% with Arsène On | |
| Wii Fit Trainer | Deep Breathing | **Natural**, Off, Active | |
| Cloud | Limit | **Natural**, 0–100% | |
| Little Mac | KO Meter | **Natural**, 0–100% | |
| Sephiroth | Wing | **Natural**, Off, Active | |
| Shulk | Monado Arts<br> Jump, Speed, Shield, Buster, Smash | **Natural**, ticked (randomly pick one ticked Art) | |
| Min Min | Power Dragon<br> Right ARM | **Natural**, Off, Active<br> **Natural**, Ramram, Megawatt, Dragon | |
| Wario | Waft | **Natural**, Empty, Mini, Half, Full | |
| Kazuya | Rage | **Natural**, Off (used for this stock), Active | |
| Incineroar | Revenge | **Natural**, 1x (clears Revenge), 1.5x, 2x, 2.5x, 3x | |
| Mr. Game & Watch | Oil Panic | **Natural**, Empty, 1, 2, Full | |
| Sora | Magic | **Natural**, Fire, Thunder, Blizzard | |
| Terry | GO | **Natural**, Off (below the GO threshold), Active (at or above the threshold) | |
| Lucario | Aura | **Natural**, Minimum, Normal, Maximum (the game's three aura damage points) | |
| Olimar | Colour and maturity, slots 1–3 (1 attacks next)<br> Swap 1-2, Swap 2-3<br> Next to pluck | **Natural**<br> Red, Yellow, Blue, White, Purple, None (slots only)<br> Leaf, Bud, Flower (maturity) | |
| Rosalina & Luma | Luma<br> Luma health<br> Luma respawn (when Absent) | **Natural**, Present, Absent<br> **Natural**, 1–40 HP<br> **Natural**, 1–10 s | |
| Ice Climbers | Nana damage | **Natural**, 0–150%. To play as Popo alone, see [Solo Popo](fighters-and-stages.md#solo-popo-original-ice-climbers). | |
| Banjo & Kazooie | Wonderwings | **Natural**, 0–5 feathers | |
| Steve (materials) | Dirt, Wood, Stone, Iron, Gold, Diamond, Redstone | **Natural**, Dirt/Wood/Stone/Iron 0–100 (100 combined)<br> Gold 0–12, Diamond 0–5, Redstone 0–15 | |
| Steve (tools) | Sword, Pickaxe, Axe<br> Tool durability | **Natural**, Wood, Stone, Iron, Gold, Diamond<br> **Natural**, Full, Half, Broken | |
| Robin | Levin Sword, Thunder, Arcfire, Elwind, Nosferatu | **Natural**, 0–8, 0–20, 0–6, 0–10, 0–3 uses respectively (0 starts recharge) | |
| R.O.B. | Fuel, Laser | **Natural**, 0–100% each | |
| Inkling | Ink, Opponent ink | **Natural**, 0–100% each | |
| King K. Rool | Belly armor | **Natural**, 1–100% | |
| Piranha Plant | Poison Breath | **Natural**, 0–100% | |

### Hero's MP

Tick any combination of Hero's four spells and set any MP from 0 to 100, such as Oomph and Bounce at 0 MP.

### Joker's Rebel Gauge

| Arsène | Gauge set to Natural | Gauge set to a percentage | After the start |
| --- | --- | --- | --- |
| Natural | Keep current state | Keep current state | The game controls both Arsène and his gauge. |
| Off | Start empty | Set up to 99% | A live Arsène leaves after about a second, then the gauge starts refilling. |
| On | Full remaining time | Set remaining time | At 0%, Arsène leaves on his next timer tick. |

| Drill damage | Gauge afterward |
| --- | --- |
| A drill sets Joker's damage, as for the Guard the Edge CPU | Damage changes the gauge as in a match. The setting applies once per start. |

### Olimar's Pikmin

| Slot setting | What you see |
| --- | --- |
| Colour | A box in the chosen colour. Natural and None use a neutral box. |
| Leaf, Bud or Flower | The matching shape beside a coloured box. White and Purple show pink buds and flowers. |
| Natural maturity | The box alone. |

### Steve's materials

Steve's card shows the game's seven material item icons while Steve is in the match and colour swatches otherwise.

## Setup library

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/62b6ca8fd32422444644ea39c81aed38a224a6bb" autoplay muted loop playsinline controls></video>

*Save setup here… adds Corner trap to the Setup library.* [Open the clip](../media/rc14-save-setup-here.mp4)

Keep a [named setup](../guide/save-states.md#making-a-setup) from the fighters' current positions or the positions Load would restore.

| Setting | Input | What it does |
| --- | --- | --- |
| <a id="save-setup-here"></a>Save setup here... | Name, up to 48 characters | Saves both fighters where they stand without changing the bound save. |
| <a id="save-setup-from-bound-save"></a>Save setup from bound save... | Name, up to 48 characters | Copies both fighters' saved spots. They must have been saved on the same stage. |
| <a id="setup-library-1"></a>Setup library | Choose a named setup | Opens its actions; the footer shows both fighters, stage and spots. |

## A setup's own screen

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/6e8758ca241dbc8d09cc524cf7427b2bb47a224a" autoplay muted loop playsinline controls></video>

*Choosing the setup changes the next Load, not this spot.* [Open the clip](../media/rc14-setup-load-target.mp4)

| Action | Result |
| --- | --- |
| Restore here | Moves both fighters on close; later Load still uses the bound save. |
| Make Load use it | Sets this setup as the Load and Auto-load target without moving either fighter. |
| Rename | Changes the setup's name, not its identity. |
| Delete | Asks before removing the setup; your saves stay intact. |

## Good to know

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/2424854e2dc29b8427a5a56989fb14195ba67d0f" autoplay muted loop playsinline controls></video>

*Save is refused until Save States is turned on.* [Open the clip](../media/tut-notice-save-states-off.mp4)

| If | Then |
| --- | --- |
| Looking for the save files themselves? | Open [Save states & Macros](recording.md#save-states-macros) on Recording. |
| Rebound Save or Load conflicts with [Online Deluxe](../guide/controls.md#online-deluxe)? | Close its settings page before using that chord. |
| Restore here is refused | Check the [restore requirements](../guide/save-states.md#using-a-setup). |
| Respawn on platform is greyed | [Auto-load takes priority](fighters-and-stages.md#respawn-on-platform) while Save States is also On. |
| <a id="reset-page-to-defaults"></a>Reset page to defaults | Confirm to restore this page's [saved defaults](../guide/using-the-menu.md#your-defaults). |
