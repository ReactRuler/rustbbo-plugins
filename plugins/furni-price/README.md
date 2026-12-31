# Furni price

Shows what a furni of the room costs in the marketplace and in the shop, inside of its information.

Made by -Habbito.

Click a furni and you read:

- its average price of the last days, the same one as in the list of the marketplace, or of all the days the hotel remembers when it gives none
- the lowest price now, and how many are for sale
- what it costs in the shop, once its prices are read
- when it has an NFT version: what it costs in emeralds, in dollars on Immutable, and in credits
- how many like it there are in the room, counted again every few seconds

It is a table: a `-` means that there is no price, and `…` that it is on its way.

**Hide prices** folds all of it, and it stays folded for every furni until you press **Show prices**. While it is folded, no price is asked for.

In the settings of the plugin, turn off **Get the prices automatically** to have a button instead: **Get prices** asks for the ones of that furni, and **Update prices** asks again. What it has found stays there until then, or until you close the client.

**See in marketplace** opens the shop on the marketplace, and looks for that furni there. Its search field stays empty, because a plugin cannot write in the windows of the client. The search is by name, so furni with a similar name can be in the list too.

**See on SecureHabbo** is there for an NFT, or for a furni that has one. It opens the page of that NFT in your browser, after asking you. The plugin reads nothing from that page.

A furni of the wall has the same in its information too, if your client is newer than 1.7.0. In the ones before, which let no plugin add to it, there is a small window: it opens when you select one and closes when you select something else. Put it where you like, and it stays there.

## NFTs

A furni that is an NFT shows other prices:

- the lowest price in the marketplace of the hotel, in emeralds
- what the furni it is made from costs in credits, below **Normal version**
- the lowest price on Immutable, where they are sold outside of the hotel, and the last sale, in dollars
- its price in credits, once you say what a gold bar costs in your hotel. Press the price next to **Gold bar** to change it. Each hotel keeps its own

The classic ones, such as the dragons or the Hologirl, have another code outside of the hotel. The plugin knows those of 183, in `src/codes.rs`; a new one with another code would need to be added there.

The price in credits is the lowest one of Immutable, or the last sale when nobody sells it, divided by what a gold bar costs, times 50.

## Good to know

- The hotel does not tell the shop price of a single furni. **Read prices** goes through all the pages of the shop once, which takes some minutes, and saves them. After two weeks it offers to update them.
- It never buys or sells anything. Its permissions ask for prices and look for a furni in the marketplace:
  - `shop`: the marketplace and the shop
  - `packets`: the prices in emeralds, which `market_found` leaves out. It reads the list of offers for that, and the number of each furni in the answer with its prices, because an offer of an NFT only says that number. It reads nothing else and stops nothing. When you press **See in marketplace** it puts the name of the furni in the search that the window opens with, or sends that search once if the window makes none
  - `web`: `api.immutable.com`, to which it only sends the code of the NFT
- A price in credits is asked for once, and again after two minutes if you look at the furni again. One in emeralds, after five.
- The hotel may leave a search of the marketplace without an answer when there are several in a row. The plugin waits two seconds between two of them and tries again when there is no answer, three times at most.
- The marketplace is searched by name, and other furni can have similar names. The plugin takes only the offers with the code of the furni you clicked, and an NFT is only shown with the furni that has its same code.

## Languages

English, Spanish, German, French, Italian, Portuguese, Dutch, Finnish and Turkish.
