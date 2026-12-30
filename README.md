# Onslaught

A vertical crowd-runner shooter written in Rust with macroquad, compiled to WebAssembly.
Steer your squad left and right, grow it through gates, grab weapon crates, squeeze
through walls and mazes, and survive the horde and its bosses.

## Play

Open the GitHub Pages site in Safari on an iPad, then Share → Add to Home Screen.
After the first visit it works offline.

## Build

    ./build.sh      # builds the wasm, then writes the single-file bundle to docs/
    ./serve.sh      # serves web/ on the local network for quick testing

Commit and push `docs/` to publish: GitHub Pages serves main:/docs.

## Credits

Font: [Midnight Letters](https://ggbot.net) by GGBotNet, licensed under the
SIL Open Font License 1.1 (see `fonts/MidnightLetters-OFL.txt`).
