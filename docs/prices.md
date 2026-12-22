# How Compass finds the best price

Checked on 22 December 2026 against the data of tarkov.dev (5,462 items, 25,688 trader offers per game mode) and the patch notes of 1.1.0.0. The code is in `src/prices/rules.rs`.

## What traders pay

Every item has a base price. A trader pays a fixed part of it, rounded down:

| Trader | Pays | Buys (items) | Pays the most for (items) |
|---|---|---|---|
| Therapist | 51% | 705 | 698 |
| Ragman | 50% | 858 | 824 |
| Jaeger | 48% | 1,625 | 900 |
| Mechanic | 45% | 3,425 | 2,444 |
| Ref | 40%, 45%, 45%, 50% | 3,077 | 0 on level 1 |
| Prapor | 40% | 3,487 | 24 |
| Skier | 39% | 3,965 | 0 |
| Peacekeeper | 36%, in whole dollars | 3,797 | 2 |
| Fence | 24% | 4,749 | 4 |

- **Loyalty.** Only Ref pays more on higher levels. For all other traders the level changes what they sell and what their services cost, not what they pay you.
- **Game mode.** PvP, PvE and seasonal use the same percentages.
- **Weapons.** A weapon is worth the sum of its parts. Compass counts the standard set of parts.
- **Armor.** Plates have their own price, and you can't see from the name which ones are inside, so the card says "Plates not counted".
- **Ammo packs.** Compass counts the box and the rounds inside.
- Nobody buys 566 of the items. Lightkeeper, the BTR driver and the other characters don't buy anything.

Patch 1.1.0.0 (3 August 2026) lowered what traders pay by 20% on average, so older guides show higher numbers.

## Which traders you have

Therapist, Fence and Ragman trade with everyone. The rest open through quests: Skier on Customs, Prapor, Mechanic and Peacekeeper in the story, Jaeger after "Introduction", Ref after "Easy Money - Part 1".

| Trader | Level 2 | Level 3 | Level 4 |
|---|---|---|---|
| Prapor | 6 / 0.7 | 21 / 2.7 | 36 / 7.9 |
| Therapist | 5 / 0.6 | 18 / 2.1 | 37 / 5.8 |
| Skier | 7 / 0.6 | 22 / 2.1 | 38 / 5.8 |
| Peacekeeper | 8 / 0.5 | 19 / 2.2 | 37 / 6 |
| Mechanic | 12 / 0.6 | 26 / 2.3 | 40 / 7.6 |
| Ragman | 12 / 0.5 | 27 / 2 | 42 / 6.5 |
| Jaeger | 9 / 0.6 | 17 / 2.1 | 33 / 7.3 |
| Ref | 15 / 0.25 | 25 / 0.5 | 35 / 1.2 |

The first number is your level, the second is your reputation with the trader. Seasonal needs only the reputation. Since 1.1.0.0 the money you spent there no longer matters. Fence has two levels, and the second needs a reputation of 6.

## The flea market

- It opens on level 15 in PvP and PvE, and on level 1 in seasonal.
- Many items have their own level on top of that: 929 items need level 20, 1,125 need 25, 115 need 30, 25 need 35 and 41 need 40, for example the graphics card. 1,520 items can't be listed at all, including all loose ammo.
- Items don't have to be found in raid.
- You pay a fee when you list an item. `V0` is the base price and `VR` the price you ask:

  ```
  fee = V0 * 0.05 * 4^P0 + VR * 0.05 * 4^PR
  P0  = log10(V0 / VR)
  PR  = log10(VR / V0)
  ```

  The positive one of `P0` and `PR` is raised to the power of 1.08, and the result is rounded up. Level 3 of the Intelligence center makes the fee 30% lower.
- Compass takes the lower of the last lowest offer and the average of the last 24 hours, then takes off the fee. Asking for more usually means waiting.

After the fee the flea market pays more than the best trader for 3,243 of the 3,545 items that have a price there.

## Whether an item is worth taking

Compass sorts all barter items by the price per slot that you can get right now, and cuts the list into three equal parts. The top part is "Take it", the middle "If you have room", the rest "Leave it". A new player sees the limits 3,800 and 15,000 roubles per slot, a player on level 45 about 11,000 and 23,000. A big item that is worth more than the upper limit as a whole is never "Leave it", because you can carry a weapon on your back.

An item that one of your active quests still needs shows "Keep for" and the name of the quest instead.

## Where your level comes from

The game doesn't write your level or loyalty into its logs. Compass reads both from the row of traders at the top of the traders screen when you open it. You can also set everything in the Prices tab. If you connected your tarkov.dev profile, Compass uses the level from there when it's newer.

Until then Compass counts only what it can be sure of: Therapist, Fence, Ragman and the traders whose stock the game has already loaded (that is in the logs), all on level 1. Your level comes from your tarkov.dev profile or from TarkovTracker, and without them the flea market stays closed. The card then says "Open Traders once to get your prices".

## What Compass doesn't know

- How worn or how full an item is. A key with few uses left, an opened medkit or a damaged weapon is worth less than the card says.
- Which parts a modified weapon has.
- Which of several items you see when they share a short name. Then the card shows the range of prices.

## Sources

- Patch 1.1.0.0, the official notes: https://steamcommunity.com/games/3932890/announcements/detail/686386819418294181
- Data: https://json.tarkov.dev, made by https://github.com/the-hideout/tarkov-data-manager
- The fee: https://github.com/the-hideout/tarkov-dev/blob/main/src/modules/flea-market-fee.mjs and https://github.com/sp-tarkov/server-csharp
- Found in raid no longer needed: https://x.com/tarkov/status/1789584602551534007
- How traders open: https://thegameslayer.com/guides/tarkov-1-0-how-to-get-all-traders-maps/
