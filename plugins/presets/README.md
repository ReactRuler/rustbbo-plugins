# Presets

Saves parts of a room with their wired, and builds them again in another room.

Made by -Habbito. It needs Rustbbo 1.5.0 or later.

## Save

Open the window with its icon in the bar or with `:presets`, write a name and choose an area of the room, the furni one by one or the
whole room. A name such as `Games/Mazes/Small` puts it in folders.

- "An area": click two corners.
- "Pick furni": click each furni, also those on the walls, and again to leave it out. With Shift, all those of the tile. Then press "Save".

The furni are saved with their place, height, direction, state and colour, and the wired with their settings and variables. Where you may
not see the wired of the room, they are saved without their settings, and the window says so.

With "With the walls" the furni that hang on the walls over the area are saved too, each with its place, its state and which one it is, such
as the picture of a photo. The hotel tells where they hang only when you enter the room, so the window may ask you to go out and come back.
Sticky notes are not saved.

The windows that the wired show are saved with their texts and options too: notification, warning, confirmation, keyboard and scene options.
So are the texts of the labels. The hotel tells them only when you enter the room, so if the plugin was not there yet, the window asks you
to go out and come back.
Two scene windows of a room cannot have the same identifier, so when you build the preset twice in a room the second one is `intro_2` and its
triggers wait for that one.
The contracts are placed, but only you can set them up, so the window says how many there are.

## Build

1. Choose a preset. You see its furni, how many you are missing and a picture of it. Drag the picture to move it, and use the wheel to come
   closer.
2. Choose where the furni come from: your inventory, the Builders Club, or both and which one first.
3. Press "Build in this room" and click the tile where it begins. You see all of it in the room before you click. A dot
   says where a furni of the walls really goes when its ghost cannot be shown exactly there.

Two more menus say what is built and how:

- "Build" has the floor and the walls, the floor and the walls by hand, or only one of the two.
- The other one turns the preset. While you choose the tile you can turn it too: with the button of the small window, with the wheel over
  that window or, with Ctrl, over the room. The wired that say a direction or an area turn too.

### Walls by hand

The plugin asks where the furni of the walls go when you choose it, when the preset has nothing else, and when there is no wall in its
place. A small window shows exactly how they will hang together. In the room the client only shows them in the middle of a tile, so there a
dot marks the exact place of the others.

- "Mouse": click a wall, and the others of that wall go with it. Or click the floor, and all of them go there, away from the walls.
- "Arrows": click the floor to put them there, move them with the arrows and press "Build". Hold an arrow to keep moving them, or drag from
  the middle. They can go outside the room.
- "Turn" makes them look to the other side, "Altitude" hangs them higher, and "Steps" is how much each click on an arrow is.

### While it builds

It drops the furni, sets up the wired, moves everything to its place with the stacking tile, and checks the result. The log says what
happens to each furni, and what is missing at the end.

- You need rights in the room, and a stacking tile in it. 2 x 2 or larger is best.
- "Choose where the furni drop" keeps a tile for each room where they wait until they are moved.
- The gear has the times between furni, moves and wired, the size of the stacking tile, and how many times the result is checked.
- When furni of the Builders Club would hide the room from others, it asks you once before placing them.
- Of the furni that look the same in the inventory, like photos, it hangs one after another until it finds the one of the preset, and then
  picks up those that it hung and are another one, also after "Stop". If you leave the room before, they stay there. It never picks up
  what was there before.
- The first time that a furni of the Builders Club goes on a wall, you hang it: click any wall and it goes to its place. Then it knows how.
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
- Each room has two walls. When a preset is turned so that a wall of it ends where a room has none, you say where its furni go.
- What hangs on a wall and a wired moved while you were in the room is saved where it was when you came in.
- When you save a preset again and the hotel has not told what hangs on the walls or the texts of the labels, the old one stays as it was.
- Movements that a wired takes from a variable are not turned, and neither is the picture of the window.
- The areas of the wired go with the preset if it was saved with 1.1.0 or later.
- The picture shows the painted blocks in white. They are built in their colour.
- From far away, the picture of a large preset is made of simple blocks. Come closer to see the furni.

## Languages

English, Spanish, German, French, Italian, Portuguese, Dutch, Finnish and Turkish.
