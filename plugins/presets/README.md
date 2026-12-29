# Presets

Saves parts of a room with their wired, and builds them again in another room.

Made by -Habbito. It needs Rustbbo 1.5.0 or later.

## Save

Open the window with its icon in the bar or with `:presets`, write a name and choose an area of the room or the whole room. A name such as
`Games/Mazes/Small` puts it in folders.

The furni are saved with their place, height, direction, state and colour, and the wired with their settings and variables. Where you may
not see the wired of the room, they are saved without their settings, and the window says so.

## Build

1. Choose a preset. You see its furni, how many you are missing and a picture of it. Drag the picture to move it, and use the wheel to come
   closer.
2. Choose where the furni come from: your inventory, the Builders Club, or both and which one first.
3. Press "Build in this room" and click the tile where it begins. You see all of it in the room before you click.

It drops the furni, sets up the wired, moves everything to its place with the stacking tile, and checks the result. The log says what
happens to each furni, and what is missing at the end.

- You need rights in the room, and a stacking tile in it. 2 x 2 or larger is best.
- "Choose where the furni drop" keeps a tile for each room where they wait until they are moved.
- The gear has the times between furni, moves and wired, the size of the stacking tile, and how many times the result is checked.
- When furni of the Builders Club would hide the room from others, it asks you once before placing them.
- "Stop", `:abort` or leaving the room ends it.

| | |
|---|---|
| `:presets` | opens the window |
| `:ip` | builds the chosen preset where you click, or `:ip 4 7` from a tile |
| `:ep name` | saves an area with that name |
| `:abort` | stops |

## Presets from other tools

It starts with no presets. It also reads the `.json` files of G-Presets: put them in the folder `presets.data`, beside the plugin, and start
the client again. They are in the list at once, and each one is only read when you choose it. Then its file is deleted, so keep a copy.

- The client only reads names with letters without accents, numbers, dashes, dots and `_`, and nothing inside other folders.
- All the files together can have 8 MB. With more, choose some of them and start the client again.
- The first time, a large file takes a while: about a minute and a half for 1.5 MB. After that it opens much faster.

## What to know

- Large presets take a while: about four furni a second, and the times of the hotel for the moves and the wired.
- When the hotel refuses a Builders Club block of one colour, the block that can be painted is placed in that colour.
- The picture shows the painted blocks in white. They are built in their colour.
- From far away, the picture of a large preset is made of simple blocks. Come closer to see the furni.

## Languages

English, Spanish, German, French, Italian, Portuguese, Dutch, Finnish and Turkish.
