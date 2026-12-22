<div align="center">

<img src="docs/icon.png" alt="" width="96">

# Tarkov Compass

Your quests on the map, the way to them and the price of every item, right next to Escape from Tarkov.

**[Download for Windows](https://github.com/hazukame/tarkov-compass/releases/latest/download/Tarkov.Compass.exe)**

</div>

![Three quests on Customs, with a line from the player to a room in the dorms](docs/map.png)

## What it does

- Shows your quests on the map, with the keys and items you need
- Leads you to an objective, an extract or any spot you pick
- Puts a minimap on top of the game
- Shows the best price of the item you point at, who pays it and if it's worth taking
- Shows extracts and what they require, locks, containers, loot, minefields and spawns
- Connects to TarkovTracker and your tarkov.dev profile, if you want

| <img src="docs/minimap.png" alt="The minimap with a line to the quest" width="380"> | <img src="docs/price-card.png" alt="Three price cards: take it, keep it for a quest, leave it" width="380"> |
| :---: | :---: |
| The minimap stays on top of the game. | The price appears above the item's name. |

## How to start

1. Run the program, there is nothing to install. It isn't signed, so if Windows stops it, click "More info", then "Run anyway".
2. Set the game to English and to Borderless, or prices and the minimap won't work.
3. Open the traders screen in the game once, so that prices fit your level and traders.
4. In a raid, press the game's screenshot key. The game puts your position in the name of the file, so the map shows where you are. Press it again when you move.
5. Click "Go" next to an objective, or right-click any spot on the map.

The game doesn't log every quest you accept. Add the missing ones in the Quests tab, by name or from a screenshot of the TASKS tab.

## Is it a cheat?

Compass reads the game's logs, your screenshots and text on the screen. It never saves or sends a picture of your screen, and it doesn't touch the game's process, memory or keyboard. Battlestate Games hasn't approved any program like this one, though, so nobody can promise you that it's allowed.

## Build it yourself

You need [Rust](https://rustup.rs) and Visual Studio Build Tools with the Windows SDK.

```powershell
cargo build --release
```

To keep your Windows user name out of a build that you share, see the note in [Cargo.toml](Cargo.toml).

## License

Tarkov Compass is free software under the [GNU General Public License, version 3](LICENSE.txt). Copyright (C) 2026 the Tarkov Compass authors.

Maps, items and prices come from [tarkov.dev](https://tarkov.dev). Some parts have their own licenses:

- Maps, also in the pictures above: Shebuka, TarkovBOT.eu and tarkov.dev, [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/)
- What containers can hold and the rules of extracts: [Escape from Tarkov Wiki](https://escapefromtarkov.fandom.com), [CC BY-NC-SA 3.0](https://creativecommons.org/licenses/by-nc-sa/3.0/)
- Icons, the font and libraries: [assets/library-licenses.txt](assets/library-licenses.txt)

Tarkov Compass is not affiliated with Battlestate Games.
