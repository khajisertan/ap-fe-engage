# Fire Emblem Engage Archipelago player guide

## What does randomization do to this game?

You start in the Somniel with Alear, three randomized allies, and one randomized Emblem. Your starters come with usable gear and cover physical damage, magic damage, and staff healing. The rest of your permanent roster comes from AP deliveries. Recruits can arrive before their usual chapter, come with gear for their assigned class, and join at higher levels as you clear more story maps.

Choose your battles through **Depart**. In a full campaign, Chapters 1–3 are open immediately, and progressive regional keys open later story groups. You can play available maps in any order. Highlight a locked mission to read its requirements. Base-game Emblem trials require the corresponding Emblem, and paralogues can also require regional access or distinct story clears. You can enter a recruitment paralogue before receiving its recruit.

**AP: Skip Cutscenes** in Plugin Settings skips supported mission and exploration scenes before they load. It defaults off each session. During battle, supported movies and puppet scenes are skipped while the surrounding events still run, including reinforcements and boss phase changes. Somniel scenes still play.

**Class randomization** is optional. Set `randomize_alear_class` to `off` (default), `generic`, or `generic_plus_uniques`. `true` is an alias for `generic`. In `generic_plus_uniques`, the seed prepares a gender-compatible class and kit for each avatar. Your New Game choice selects one, with the same companions and Emblem either way. A unique starting line can use its native Master Seal promotion once the usual requirements are met. Standalone classes have no promotion. For the rest of the roster, set `randomize_classes` to `generic` for generic classes or `generic_plus_uniques` to add eligible personal class lines. With the Expansion Pass, the DLC class option can add Enchanter and Mage Cannoneer to later recruit rolls after 10 distinct story clears.

Set `randomize_personal_skills` to `true` to assign Alear and each permanent recruit a seeded personal skill. A unit keeps that skill through reclassing and reloads. Units can roll the same skill, and temporary allies keep their authored skills. Alabaster Duty, Verdant Faith, and Crimson Cheer are eligible for permanent recruits. The Fell Xenologue adds its recruits' personal skills to the pool when enabled. The option defaults to `false`.

**Fell Scion** is a promotion for any unit with access to Veyle’s Fell Child. Reach level 25 in that class and use a Master Seal to gain the black outfit, Fell Spirit and bonuses of 2 HP, 2 Magic, 1 Speed and 1 Resistance. The promotion comes with the Fell Child line in restricted mode.

**Change Class** is available in the Somniel from your first visit in every AP campaign. Class eligibility has its own YAML option. Leave `class_change_eligibility` at `native` for ordinary seal access. Use `unrestricted` for every compatible playable class, or `restricted` for each unit's seeded base plus `restricted_extra_base_classes` additional bases (default 5). Each extra opens a different class family first. For example, a seeded Sword Cavalier already covers the Cavalier family. Higher counts can add the other weapon variants after all eligible families are covered. Zero keeps just the seeded line. Each base includes all its valid native promotions. The full class list shows your eligible lines even before you have the required seal, level, or proficiency. To promote into another eligible line, reclass into its base first. Level, proficiency, gender, DLC, and seal requirements still apply.

**Reward pool.** Master Seals and Second Seals arrive as standalone rewards. Supply Caches deliver three Vulneraries and a Novice Book at 0–4 distinct story clears, two Elixirs and an Adept Book at 5–14, or three Elixirs and an Expert Book at 15+. Permanent recruits join with at least 300 SP plus 100 per distinct story clear, up to a floor of 2,000 SP. Recruits keep their native starting SP if it is higher. Full-length seeds also include ten permanent stat boosters and twelve named Bond Rings. You can equip a delivered Bond Ring even before receiving its associated Emblem.

## What is the goal of this game when randomized?

- **Defeat Sombron** is the default. Set `final_goal: story_clears`. Chapter 26 opens after 20 distinct story clears by default. Change that number with `final_goal_threshold`. Select **Final Battle** in **Depart** to see your progress.
- **Clear Through Chapter** is an abbreviated campaign. Set `final_goal: clear_through_chapter` and choose `victory_chapter` from 1–25. Clear each story chapter from Chapter 1 through that chapter, in any available order. The seed omits later story checks and trims the item pool to fit the shorter run. Eligible paralogues can hold required progression, and only story clears count toward the goal.

## What non-randomized changes are there from vanilla?

### Replays, guests, and Emblems

Replay maps to train units or pick up missed checks. Successful story replays pay repeatable gold, while the large story payouts are first-clear rewards. Map difficulty stays tied to the mission, so a newly opened chapter can be a big jump for your party. The Somniel’s shops expand their ordinary stock as you clear different story chapters.

With **Fell Xenologue** enabled, the armory also sells dragonstones as ordinary purchases. They cost gold and don’t count as Shopsanity checks. Each milestone counts different story chapters cleared, so replays won’t restock the shop.

| Story clears | New armory stock |
| --- | --- |
| 0 | One Fell Stone (1,000 G) |
| 4 | One Fell Slaystone and one Fell Weightstone (3,000 G each) |
| 7 | One Fell Magicstone (3,000 G) |
| 10 | Unlimited Fell Stones |
| 13 | One Fell Ruinstone (5,000 G) |
| 16 | One more of each of the four specialty stones, in addition to any unsold copies |

**Purple allies are temporary units under your control.** Some maps bring them in as scripted reinforcements. They can fight and collect checks, and they leave with their loaned gear at the end of the attempt. Guests cannot trade or equip Emblems. If AP later sends you the same character, they join with their own starting level and kit.

Alear can handle AP recruitment Talks alongside the usual talkers. If you miss one, you can go back for it on a replay. Emblems you own stay available through the story events that normally take them away.

### Retreat, defeat, and Classic

Use **Retreat** from preparations or the player-turn battle menu to head back to the Somniel. On regular maps, earned EXP and ordinary loot carry over, and consumed items stay spent. Fell Xenologue exits restore the permanent party from its pre-mission state.

In **Classic**, a victory makes any remaining permanent-unit losses stick. When you retreat, the confirmation names fallen allies who will return alive. Retrying after defeat and choosing **Restore party and return to the Somniel** also restore allies lost during that attempt. Earlier permanent losses still apply, and you can reassign a fallen ally’s Emblem.

Set `fabrication_backfill: true` in your YAML to enable **Fabrication Backfill** for Classic. It defaults to off. When enabled, temporary purple Fabrications can fill gaps left by permanent casualties. In preparations, the game counts your living deployable units, including benched units, against the mission’s intended roster size minus two. The number of Fabrications is capped by your eligible permanent losses. An early mission key or a smaller deployment earns no replacements on its own. Fabrications leave with their loaned gear at the end of the attempt.

With **DeathLink** enabled, a local battle defeat sends a DeathLink. An incoming DeathLink can defeat you during an active battle and bring up the usual defeat choices. Retreats and individual Casual knockouts do not send one. Use **AP: DeathLink** to follow the seed setting or override it for your current slot.

### EngageLink

**EngageLink lets Alear fight alongside another Engage slot’s Alear for three turns.** Borrowing is enabled by default. In a room with another Engage slot, find the **EngageLink Ring** to unlock the command. Alear can use it with or without an Emblem equipped. With an Emblem equipped, you can choose between ordinary Engage and EngageLink.

1. **Fill Alear’s Engage meter**, then select **EngageLink**. Use **L/R** to browse partners and preview their class bonus and loan gear. A partner can be available even before they first connect, using their seed’s starting class and loadout. Your choices are fixed when you deploy, so start a new attempt to pick up newer builds.
2. **Choose a partner and commit an action.** Backing out before committing preserves your charge and your once-per-attempt use. While linked, equipped passive bonuses stay active, and Alear gains the partner’s class bonus and eligible carried gear. Use loan weapons for normal attacks and counters, even outside Alear’s usual proficiencies. The gear goes away when the link ends.
3. **Use Link Strike against an adjacent enemy.** Choose one action for each Alear. Weapon hits or supported staff effects resolve before the shared magic beam. Check the forecast for damage and staff effects before committing. You get one Link Strike per activation, and both Alears need an eligible selection.

Borrowing has no effect on the other player’s battle or inventory. A slot can still lend its Alear after opting out of borrowing. Your Time Crystal can rewind an activation or strike. You can borrow from the same deployment’s partner list again if you rewind to before activation.

### Alear’s appearance

Set Alear’s two hair colors independently in your YAML with `alear_hair_primary` and `alear_hair_secondary`. Each accepts `native`, `random` for a seed-selected color, a preset such as `ice_blue` or `ember`, or a single-quoted hex color like `'#44CCFF'`. Your choices apply to local and borrowed Alear. Ordinary Engage temporarily uses the Emblem’s primary color.

## What items and locations get shuffled?

**Items** include progressive regional keys, permanent recruits, Emblems, a selection of weapons and staves, and caches of gold, bond fragments, refinement materials, and supplies. The **Draconic Time Crystal** is in the pool by default. With **Start with Time Crystal**, you begin with it. Your difficulty’s usual use limits apply once it’s unlocked. The **EngageLink Ring** is in the pool if borrowing is enabled for your slot and there is another Engage slot in the room.

**Locations** include story and paralogue clears, recruitment events, Emblem acquisitions, and selected chests, villages, and enemy drops. Look for the AP icon. A marked enemy drop can still be a weapon the enemy uses, and a hint or scout can reveal its recipient and reward.

- **Shopsanity** adds one-time **Archipelago Check** purchases in the Somniel weapon and item shops. A full campaign has ten checks available from the start. With **Clear Through Chapter**, stock that unlocks before your cutoff becomes available as you reach its story-clear requirement. You can buy available checks in any order you can afford. Reloading a save from before a purchase keeps the check and reapplies the cost. If you’re short on gold, future gold in the Somniel pays down the balance.
- **Divine Paralogues and DLC Emblems** adds seven DLC bracelets to the pool and their acquisition checks to your run. The Divine maps open at their own story-clear milestones, and you can play them before receiving the corresponding bracelet. Requires the Expansion Pass.
- **Fell Xenologue** adds five permanent DLC recruit items and six independently unlockable maps with clear checks. Each map opens at its own story-clear milestone. Requires the Expansion Pass.

**Finish the mission to record battle checks.** They stay pending until victory. A battle save keeps its pending checks. Rewinding can undo a pickup, and retreating or restarting abandons that attempt’s pending checks. Checks from post-battle exploration, the hub, and AP shop purchases are recorded when collected. Recorded checks stay checked across replays and older saves. The client sends them when connected.

## Which of my items can be in another player’s world?

Anything in your shuffled item pool can be placed in another player’s world, including a different game. That includes regional keys, recruits, Emblems, the Time Crystal, the EngageLink Ring, equipment, and caches. Your seed’s Archipelago item placement settings still apply, including any items you’ve set to stay local.

Your starting allies, starting Emblem, and their starting gear are granted at the start. The same applies to the Time Crystal if you select **Start with Time Crystal**.

## Getting connected and using the in-game AP menus

Start a **New Game** for each AP run and choose your difficulty and **Casual** or **Classic** mode during setup. Select **Archipelago** under the **Network** section, enter your room address, slot name, and password if required, then connect before confirming **Start the game**. Keep using that campaign’s saves when you return to the room. See the [installation and save transfer guide](INSTALL.md).

- **Open Archipelago in the Somniel or battle menu.** The **Deliveries**, **Items**, **Locations**, and **Hints** tabs show your progress and what is waiting. Some deliveries wait until you return to the Somniel or make room for them. When a delivery is blocked, its details tell you what space or resources to free up.
- **Check Depart before starting a mission.** Region and mission rows show their remaining check counts in brackets. A checkmark or `[Done]` means every check on that row is complete. An available mission with checks remaining is highlighted in blue.
- **Press L3 for Log / Chat** while walking in the Somniel, exploring a cleared battlefield, or moving the free cursor on your turn. The native button guide shows a left-stick click beside **Log / Chat** when available. Use it to review AP messages and send chat with the in-game keyboard.
- **Resume from your existing save.** The game tries to reconnect to its room on load. If the room is offline, you can keep playing with deliveries you already have, and completed checks can wait for reconnection.

### Universal Tracker

Install Universal Tracker and the Fire Emblem Engage APWorld used to generate your room, then connect the tracker to your Engage slot. It rebuilds the room's logic directly from slot data, so you can connect without the original player YAML.

With **Shopsanity**, Universal Tracker marks checks in logic as soon as the shop stocks them. The spoiler log can also list a purchase before you have enough gold. The generator verifies that there’s a route through the campaign using only starting gold and first-clear payouts for shop checks. To avoid replaying missions for gold, you may need to buy checks in a different order from the spoiler log.

## Battle Data credits

When you defeat Sombron, the Battle Data roll shows when each delivered recruit joined your army. Their card shows their sprite, who sent them, and the game and check they came from. The roll ends with a card for each slot whose checks sent you items, including your own. Each source check counts once. The highlight shows a recruit who earned battle MVP after joining, or a notable item that slot sent.
