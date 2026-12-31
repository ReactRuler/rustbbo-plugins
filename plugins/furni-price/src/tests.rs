use plugins::packets::{Fields, Write};
use plugins::testing::Client;

use super::*;
use crate::market::{Words, page_of_offers};
use crate::offers::NftOffer;

const LAMP: &str = "rare_dragonlamp";

fn page(id: i32, name: &str, parent: Option<i32>, offers: u32) -> ShopPage {
    ShopPage { id, name: name.to_owned(), parent, offers }
}

fn prices(class: &str, average: i32, lowest: i32, offers: i32) -> MarketPrices {
    MarketPrices { name: class.to_owned(), class: class.to_owned(), average, lowest, offers, days: Vec::new() }
}

fn spanish() -> Words {
    Words::new("Mercadillo", &["Mis ofertas públicas", "Mis ofertas privadas"])
}

/// A client in a hotel where no furni has another version, unless the test says it later.
fn in_a_hotel() -> Client<FurniPrice> {
    let mut client = Client::with(FurniPrice::default());
    for code in [LAMP, BUS, "nft_redhologram", "hc_wall_lamp"] {
        let other = code.strip_prefix("nft_").map_or_else(|| format!("nft_{code}"), str::to_owned);
        client.when(|| Furniture.class_named(&other), None);
        let name = Client::with(FurniPrice::default()).room_has(code).class.name;
        client.when(|| Furniture.search_classes(&name), Vec::new());
    }
    client
}

/// A client in the English hotel, with a lamp in the room.
fn with_a_lamp() -> Client<FurniPrice> {
    let mut client = in_a_hotel();
    let words = [
        ("shop.marketplace.title", "Marketplace"),
        ("shop.marketplace.my.public.offers", "My public offers"),
        ("shop.marketplace.my.private.offers", "My private offers"),
    ];
    for (key, text) in words {
        client.when(|| Hotel.text(key), Some(text.to_owned()));
    }
    client.room_has(LAMP);
    client
}

#[test]
fn the_offers_are_the_page_inside_of_the_marketplace_that_is_not_mine() {
    let sales_first = [
        page(1, "Furnis", None, 0),
        page(2, "Sillas", Some(1), 12),
        page(3, "Mercadillo", None, 0),
        page(4, "Mis ventas", Some(3), 0),
        page(5, "Ofertas", Some(3), 0),
    ];
    assert_eq!(page_of_offers(&sales_first, &spanish()), Some(5));
}

#[test]
fn the_offers_can_be_called_as_the_marketplace_and_have_no_folder() {
    let words = Words::new("Marketplace", &["My public offers", "My private offers"]);
    let alone = [page(20, "Beds", None, 3), page(40, "Marketplace", None, 0), page(41, "My public offers", None, 0)];
    assert_eq!(page_of_offers(&alone, &words), Some(40));
    let named = [page(3, "Marketplace", None, 0), page(4, "Help", Some(3), 0), page(5, "Marketplace offers", Some(3), 0)];
    assert_eq!(page_of_offers(&named, &words), Some(5));
}

#[test]
fn a_page_that_sells_furni_is_never_the_marketplace() {
    let pages = [page(1, "Lote Mercadillo Callejero", None, 4), page(2, "Mis ventas", None, 0)];
    assert_eq!(page_of_offers(&pages, &spanish()), None);
}

#[test]
fn a_furni_says_what_it_costs_and_is_asked_for_once() {
    let mut client = in_a_hotel();
    client.room_has(LAMP);
    client.room_has(LAMP);
    assert!(client.open_on(FurniPrice::OF_FURNI, LAMP).shows("…"));
    client.happens(prices(LAMP, 28, 30, 7));
    let mut window = client.open_on(FurniPrice::OF_FURNI, LAMP);
    for text in ["28 credits", "30 credits", "7", "2"] {
        assert!(window.shows(text), "{text} is not in {}", window.story());
    }
    client.wait(Duration::from_secs(5));
    let asked = client.done().iter().filter(|done| done.contains("ask_prices")).count();
    assert_eq!(asked, 1, "{:?}", client.done());
}

#[test]
fn what_nobody_sells_has_no_price() {
    let mut client = in_a_hotel();
    client.room_has(LAMP);
    client.open_on(FurniPrice::OF_FURNI, LAMP);
    client.happens(prices(LAMP, 0, -1, 0));
    let mut window = client.open_on(FurniPrice::OF_FURNI, LAMP);
    assert!(window.shows("-") && !window.shows("credits"), "{}", window.story());
}

#[test]
fn the_button_opens_the_marketplace_on_the_furni() {
    let mut client = with_a_lamp();
    let name = client.room_has(LAMP).class.name;
    client.open_on(FurniPrice::OF_FURNI, LAMP).click("market");
    assert!(client.did(|| Page::Catalog.open()) && client.did(|| Shop.ask_pages()));

    client.happens(ShopPages { pages: vec![page(40, "Marketplace", None, 0)] });
    client.wait(Duration::from_secs(1));
    assert!(client.did(|| Shop.open(40)) && client.did(|| Shop.ask_offers(40)));

    client.happens(ShopOffers { page: 40, offers: Vec::new() });
    client.wait(Duration::from_secs(1));
    let search = MarketSearch { least: Some(-1), ..MarketSearch::named(&name) };
    assert!(client.did(|| Market.ask(&search)), "{:?}", client.done());
    let before = searches(&client);
    client.wait(Duration::from_secs(3));
    assert_eq!(searches(&client), before + 1, "the hotel did not answer, so it is asked again");
    search_leaves(&mut client, &name);
    client.happens(PacketIn::new(Incoming::MarketPlaceOffers, list_of(&[])));
    client.wait(Duration::from_secs(3));
    assert_eq!(searches(&client), before + 1, "the list is in the window");

    client.forget();
    client.open_on(FurniPrice::OF_FURNI, LAMP).click("market");
    assert!(client.did(|| Shop.open(40)), "the page is already known");
}

#[test]
fn a_shop_without_marketplace_says_so() {
    let mut client = with_a_lamp();
    client.open_on(FurniPrice::OF_FURNI, LAMP).click("market");
    client.happens(ShopPages { pages: vec![page(20, "Beds", None, 3)] });
    assert!(client.did(|| Chat.notice("The marketplace was not found in the shop")));
}

#[test]
fn a_furni_of_the_wall_has_a_window_that_follows_it() {
    let mut client = in_a_hotel();
    let mut lamp = client.room_has("hc_wall_lamp");
    lamp.id.on_wall = true;
    let tick = |client: &mut Client<FurniPrice>| {
        client.forget();
        client.wait(Duration::from_secs(1));
    };
    client.when(|| Furniture.selected(), None);
    tick(&mut client);
    assert!(!client.did(|| FurniPrice::OF_WALL.open()));
    client.when(|| Furniture.selected(), Some(lamp.clone()));
    tick(&mut client);
    assert!(client.did(|| FurniPrice::OF_WALL.open()), "{:?}", client.done());
    assert!(client.open(FurniPrice::OF_WALL).shows("…"));
    tick(&mut client);
    assert!(!client.did(|| FurniPrice::OF_WALL.open()), "the player can close it");
    lamp.id.number += 1;
    client.when(|| Furniture.selected(), Some(lamp.clone()));
    tick(&mut client);
    assert!(client.did(|| FurniPrice::OF_WALL.open()), "it is another one");
    lamp.id.on_wall = false;
    client.when(|| Furniture.selected(), Some(lamp));
    tick(&mut client);
    assert!(client.did(|| FurniPrice::OF_WALL.close()), "{:?}", client.done());
}

#[test]
fn a_client_with_a_panel_for_the_wall_needs_no_window() {
    let mut client = in_a_hotel();
    let mut lamp = client.room_has("hc_wall_lamp");
    lamp.id.on_wall = true;
    client.when(|| Furniture.selected(), Some(lamp.clone()));
    let mut window = client.open_on(FurniPrice::OF_FURNI, &lamp);
    assert!(window.shows("Average price"), "{}", window.story());
    client.forget();
    client.wait(Duration::from_secs(2));
    assert!(!client.did(|| FurniPrice::OF_WALL.open()), "{:?}", client.done());
}

#[test]
fn it_speaks_spanish() {
    let mut client = in_a_hotel();
    client.hotel_speaks("es");
    client.room_has(LAMP);
    client.open_on(FurniPrice::OF_FURNI, LAMP);
    client.happens(prices(LAMP, 28, 1, 7));
    let mut window = client.open_on(FurniPrice::OF_FURNI, LAMP);
    for text in ["Precio medio", "28 créditos", "1 crédito", "Ver en el Mercadillo"] {
        assert!(window.shows(text), "{text} is not in {}", window.story());
    }
}

#[test]
fn every_language_has_every_text() {
    let english = ["Average price", "Lowest price", "For sale", "In this room", "28 credits", "See in marketplace"];
    let alone = ["In the shop", "Read prices", "Average price", "Lowest price"];
    for language in ["es", "de", "fr", "it", "pt", "nl", "fi", "tr"] {
        let mut client = in_a_hotel();
        client.hotel_speaks(language);
        client.room_has(LAMP);
        let waiting = client.open_on(FurniPrice::OF_FURNI, LAMP).story();
        client.happens(prices(LAMP, 28, 30, 7));
        let priced = client.open_on(FurniPrice::OF_FURNI, LAMP).story();
        client.happens(prices(LAMP, 0, 0, 0));
        let unsold = client.open_on(FurniPrice::OF_FURNI, LAMP).story();
        let shown = [waiting, priced, unsold].join("\n");
        for text in english.iter().chain(&alone) {
            // Dutch says "credits" too.
            let is_the_same = language == "nl" && text.ends_with("credits");
            assert!(is_the_same || !shown.contains(text), "{language} leaves {text:?} in English:\n{shown}");
        }
    }
}

fn offer(class: &str, name: &str, count: i32, price: &[(i32, Currency)]) -> Offer {
    Offer {
        id: 1,
        page: 7,
        name: name.to_owned(),
        class: Some(class.to_owned()),
        count,
        price: price.iter().map(|&(amount, currency)| Price { amount, currency }).collect(),
        is_only_for_the_club: false,
        can_be_a_gift: true,
        left: None,
    }
}

/// Reads a shop of two pages, the second one with these offers.
fn read_shop(client: &mut Client<FurniPrice>, offers: Vec<Offer>) {
    client.open_on(FurniPrice::OF_FURNI, LAMP).click("region");
    assert!(!client.did(|| Shop.ask_pages()), "it asks the player first");
    client.say_yes();
    client.happens(ShopPages { pages: vec![page(6, "Chairs", None, 1), page(7, "Lamps", None, 2), page(8, "News", None, 0)] });
    client.wait(Duration::from_secs(1));
    client.happens(ShopOffers { page: 6, offers: Vec::new() });
    assert!(client.open_on(FurniPrice::OF_FURNI, LAMP).shows("1 / 2"));
    client.wait(Duration::from_secs(1));
    client.happens(ShopOffers { page: 7, offers });
    client.wait(Duration::from_secs(8));
    assert!(client.did(|| Chat.notice("The prices of the shop are ready")));
    assert!(!client.did(|| Shop.ask_offers(8)), "a page without offers is not asked for");
}

#[test]
fn the_shop_price_is_read_once_and_kept() {
    let mut client = with_a_lamp();
    let name = client.room_has(LAMP).class.name;
    let pack = offer(LAMP, "Ten lamps and a sofa", 1, &[(1, Currency::Credits)]);
    let many = offer(LAMP, &name, 5, &[(9, Currency::Credits)]);
    let alone = offer(LAMP, &name, 1, &[(25, Currency::Credits), (10, Currency::Diamonds)]);
    read_shop(&mut client, vec![pack, many, alone]);
    assert!(client.open_on(FurniPrice::OF_FURNI, LAMP).shows("25 credits + 10 diamonds"));

    client.restart();
    client.room_has(LAMP);
    assert!(client.open_on(FurniPrice::OF_FURNI, LAMP).shows("25 credits + 10 diamonds"));
}

#[test]
fn a_furni_that_the_shop_does_not_have_says_so() {
    let mut client = with_a_lamp();
    read_shop(&mut client, vec![offer("throne", "Throne", 1, &[(25, Currency::Credits)])]);
    assert!(client.open_on(FurniPrice::OF_FURNI, LAMP).shows("-"));
}

#[test]
fn a_shop_that_does_not_answer_is_left_alone() {
    let mut client = with_a_lamp();
    client.open_on(FurniPrice::OF_FURNI, LAMP).click("region");
    client.say_yes();
    client.happens(ShopPages { pages: (1..9).map(|id| page(id, "Chairs", None, 1)).collect() });
    client.wait(Duration::from_secs(60));
    let asked = client.done().iter().filter(|done| done.contains("ask_offers")).count();
    assert_eq!(asked, 3, "{:?}", client.done());
    assert!(client.did(|| Chat.notice("The shop does not answer. Try it again later")));
    assert!(client.open_on(FurniPrice::OF_FURNI, LAMP).shows("Read prices"));
}

#[test]
fn an_average_that_the_hotel_leaves_out_comes_from_the_days() {
    let mut client = with_a_lamp();
    client.open_on(FurniPrice::OF_FURNI, LAMP);
    let day = |ago, average, sold| MarketDay { ago, average, sold };
    client.happens(MarketPrices { days: vec![day(20, 10, 1), day(12, 20, 3), day(2, 0, 0)], ..prices(LAMP, 0, 17, 7) });
    let mut window = client.open_on(FurniPrice::OF_FURNI, LAMP);
    assert!(window.shows("Average, 20 days") && window.shows("18 credits"), "{}", window.story());
}

const BUS: &str = "nft_h22_silver2decker";

/// An answer of Immutable with two stacks of the same furni, as it writes it.
const STACKS: &str = r#"{"page":{"next_cursor":null},"result":[
    {"bids":[],"listings":[],"market":{"floor_listing":null,"last_trade":{"created_at":"2026-10-01T15:49:12.079022Z","price_details":[{"amount":"9","converted_prices":{"ETH":"0.99","USD":"2677.07"}}]},"top_bid":null},"stack":{"name":"Bus"},"stack_count":13},
    {"bids":[],"listings":[],"market":{"floor_listing":{"price_details":{"amount":"1","converted_prices":{"ETH":"1.28","USD":"2083.22"}}},"last_trade":{"created_at":"2026-12-03T10:00:00Z","price_details":[{"amount":"7","converted_prices":{"USD":"1524.41"}}]}},"stack_count":27},
    {"market":null}
]}"#;

/// The fields as they are written in a message.
fn bytes_of(fields: &impl Write) -> Vec<u8> {
    let mut packet = PacketIn::new(Incoming::MarketPlaceOffers, Vec::new());
    packet.write(fields);
    packet.fields().rest().to_vec()
}

const NOBODY: Number = Number { on_wall: false, id: 1 };

fn nft_offer(code: &str, id: i32, price: i32, average: i32, count: i32) -> NftOffer {
    NftOffer { code: code.to_owned(), number: Number { on_wall: false, id }, price, average, count }
}

/// The list of the marketplace as the hotel sends it: furni of all kinds in credits and then these NFTs.
fn list_of(nfts: &[NftOffer]) -> Vec<u8> {
    let mut body = bytes_of(&(8 + nfts.len() as i32));
    let mut add = |item: Vec<u8>| {
        body.extend(bytes_of(&(77, 1)));
        body.extend(item);
    };
    let price = (138, 60, 136, 7);
    add(bytes_of(&((1, 295), (0, "0"), price)));
    add(bytes_of(&((1, 295), (256, "0", 12, 100), price)));
    add(bytes_of(&((1, 295), (1, vec![("state", "1")]), price)));
    add(bytes_of(&((1, 295), (2, vec!["a", "b"]), price)));
    add(bytes_of(&((4, 295), (5, vec![1, 2]), true, price)));
    add(bytes_of(&((1, 295), (6, "1", 0, 0, vec![(3, vec!["Ana"])]), price)));
    add(bytes_of(&((2, 4001, "7"), price)));
    add(bytes_of(&((3, 296, 5, 500), price)));
    for nft in nfts {
        add(bytes_of(&((5, &nft.code, nft.number.id, if nft.number.on_wall { 2 } else { 1 }), (nft.price, 60, nft.average, nft.count))));
    }
    body.extend(bytes_of(&9));
    body
}

/// The hotel answers a search with these NFTs, besides the furni in credits.
fn list_arrives(client: &mut Client<FurniPrice>, name: &str, offers: Vec<MarketOffer>, nfts: &[NftOffer]) {
    search_leaves(client, name);
    let packet = client.happens(PacketIn::new(Incoming::MarketPlaceOffers, list_of(nfts)));
    assert!(!packet.is_cancelled(), "the client may need it");
    client.happens(MarketFound { search: MarketSearch::named(name), offers });
}

/// A search leaves for the hotel, of the plugin or of the player.
fn search_leaves(client: &mut Client<FurniPrice>, name: &str) {
    let mut packet = PacketOut::new(Outgoing::GetMarketplaceOffers, Vec::new());
    packet.write((-1, -1, name));
    assert!(!client.happens(packet).is_cancelled());
}

/// The question about the prices of a furni leaves for the hotel.
fn number_leaves(client: &mut Client<FurniPrice>, id: i32) -> PacketOut {
    let mut packet = PacketOut::new(Outgoing::GetMarketplaceItemStats, Vec::new());
    packet.write((1, id));
    client.happens(packet)
}

fn searches(client: &Client<FurniPrice>) -> usize {
    client.done().iter().filter(|done| done.contains("Market.ask(")).count()
}

fn with_a_bus() -> Client<FurniPrice> {
    let mut client = in_a_hotel();
    client.room_has(BUS);
    client.open_on(FurniPrice::OF_FURNI, BUS);
    client
}

#[test]
fn the_nfts_of_a_list_are_read_past_every_other_furni() {
    let nfts = [nft_offer("one", 14906, 1999, 0, 1), NftOffer { number: Number { on_wall: true, id: 5 }, ..nft_offer("two", 5, 3, 4, 5) }];
    let body = list_of(&nfts);
    assert_eq!(offers::nft_offers(Fields::new(body.clone())), Some(nfts.to_vec()));
    assert_eq!(offers::nft_offers(Fields::new(body[..body.len() - 20].to_vec())), None, "one that is cut is not read");
}

#[test]
fn an_nft_says_its_price_in_emeralds_and_in_dollars() {
    let mut client = with_a_bus();
    let name = client.room_has(BUS).class.name;
    assert_eq!(searches(&client), 1);
    assert!(number_leaves(&mut client, 14906).is_cancelled(), "the hotel is not asked for its price in credits");
    list_arrives(&mut client, &name, Vec::new(), &[nft_offer("unknown", 14906, 1999, 1900, 1), nft_offer("another", 3, 5, 5, 5)]);
    client.page_answers(&nft::address_of(BUS), STACKS);
    let mut window = client.open_on(FurniPrice::OF_FURNI, BUS);
    for text in ["1999 emeralds", "$2083", "$1524", "Set its price"] {
        assert!(window.shows(text), "{text} is not in {}", window.story());
    }
    assert!(!window.shows("In the shop"));
    assert_eq!(searches(&client), 1, "it is looked for once");
    // While it stays on the screen it is looked for again, because the price may have changed.
    let seconds = (1..=305).find(|_| {
        client.wait(Duration::from_secs(1));
        searches(&client) == 2
    });
    assert!(seconds.is_some_and(|seconds| seconds >= 295), "{seconds:?}");
    list_arrives(&mut client, &name, Vec::new(), &[]);
    assert!(!client.open_on(FurniPrice::OF_FURNI, BUS).shows("emeralds"), "it has been sold");
}

#[test]
fn a_gold_bar_turns_the_dollars_into_credits() {
    let mut client = with_a_bus();
    client.page_answers(&nft::address_of(BUS), STACKS);
    client.open(FurniPrice::GOLD_BAR_WINDOW).number("A gold bar costs, in dollars", 2.5);
    let mut window = client.open_on(FurniPrice::OF_FURNI, BUS);
    assert!(window.shows("41664 credits") && window.shows("$2.50"), "{}", window.story());
    client.restart();
    assert_eq!(client.plugin().gold_bar(), Some(2.5), "it is kept");
    client.hotel_speaks("de");
    client.when(|| Hotel.name(), Some(HotelName::De));
    client.open(FurniPrice::GOLD_BAR_WINDOW);
    assert_eq!(client.plugin().gold_bars.len(), 1, "another hotel has none yet");
}

#[test]
fn what_the_client_asks_for_goes_on() {
    let mut client = with_a_bus();
    let name = client.room_has(BUS).class.name;
    assert!(number_leaves(&mut client, 14906).is_cancelled());
    assert!(!number_leaves(&mut client, 20).is_cancelled(), "the client asked for this one");
    list_arrives(&mut client, "another search", Vec::new(), &[nft_offer("x", 3, 7, 7, 7)]);
    assert!(!client.open_on(FurniPrice::OF_FURNI, BUS).shows("7 emeralds"), "it is of another furni");
    list_arrives(&mut client, "another search", Vec::new(), &[nft_offer("x", 14906, 7, 7, 7)]);
    assert!(client.open_on(FurniPrice::OF_FURNI, BUS).shows("7 emeralds"), "any list that has it is good");
    list_arrives(&mut client, &name, Vec::new(), &[nft_offer("x", 14906, 6, 5, 7), nft_offer("x", 14906, 9, 5, 1)]);
    let mut window = client.open_on(FurniPrice::OF_FURNI, BUS);
    assert!(window.shows("6 emeralds"), "the cheapest of all of them: {}", window.story());
}

/// A client with a lamp that has an NFT with this name, when the lamp has been clicked.
fn with_a_twin(name: Option<&str>) -> (Client<FurniPrice>, String) {
    let mut client = in_a_hotel();
    let twin = format!("nft_{LAMP}");
    let mut class = client.room_has(LAMP).class;
    let normal = class.name.clone();
    class.code.clone_from(&twin);
    if let Some(name) = name {
        name.clone_into(&mut class.name);
    }
    client.when(|| Furniture.class_named(&twin), Some(class));
    client.open_on(FurniPrice::OF_FURNI, LAMP);
    client.happens(prices(LAMP, 203, 204, 18));
    (client, normal)
}

#[test]
fn a_furni_says_what_its_nft_costs() {
    // The offer can have the number of the NFT or the one of the furni it is made from.
    for id in [16620, 295] {
        let (mut client, name) = with_a_twin(None);
        assert!(client.open_on(FurniPrice::OF_FURNI, LAMP).shows("NFT version"));
        assert_eq!(searches(&client), 1, "one search finds both");
        assert!(number_leaves(&mut client, 16620).is_cancelled());
        assert!(!number_leaves(&mut client, 295).is_cancelled());
        let listed = MarketOffer { id: 1, name: name.clone(), class: LAMP.to_owned(), is_wall: false, price: 204, average: 198, count: 18 };
        list_arrives(&mut client, &name, vec![listed], &[nft_offer("unknown", id, 220, 0, 1)]);
        let mut window = client.open_on(FurniPrice::OF_FURNI, LAMP);
        for text in ["198 credits", "204 credits", "NFT version", "220 emeralds"] {
            assert!(window.shows(text), "{text} is not in {}", window.story());
        }
        assert!(!window.shows("203 credits"), "the average is the one of the list");
        assert!(window.shows("Immutable") && window.shows("Set its price"), "{}", window.story());
        client.page_answers(&nft::address_of(&format!("nft_{LAMP}")), STACKS);
        client.open(FurniPrice::GOLD_BAR_WINDOW).number("A gold bar costs, in dollars", 2.5);
        let mut window = client.open_on(FurniPrice::OF_FURNI, LAMP);
        for text in ["$2083", "$1524", "41664 credits", "Gold bar", "$2.50"] {
            assert!(window.shows(text), "the NFT has the same as in its own information: {text} is not in {}", window.story());
        }
    }
}

#[test]
fn a_button_opens_the_page_of_the_nft() {
    let (mut client, _) = with_a_twin(None);
    let address = nft::address_of(&format!("nft_{LAMP}"));
    assert!(!client.open_on(FurniPrice::OF_FURNI, LAMP).shows("SecureHabbo"), "it is not known yet whether it has one");
    client.page_answers(&address, STACKS);
    client.open_on(FurniPrice::OF_FURNI, LAMP).click("secure");
    let page = format!("https://www.securehabbo.com/market/nft_{LAMP}");
    assert!(client.did(|| Web.open(&page)), "{:?}", client.done());

    let mut client = with_a_bus();
    client.page_answers(&nft::address_of(BUS), r#"{"result":[]}"#);
    assert!(!client.open_on(FurniPrice::OF_FURNI, BUS).shows("SecureHabbo"), "it has no page");

    for (code, page) in [
        ("nft_rare_dragonlamp*1", "nft_a2_rare_dragonlamp"),
        ("nft_rare_elephant_statue*1", "nft_A0_rarelephantsilver"),
        ("nft_rare_colourable_dragonlamp*3", "nft_rare_colourable_dragonlamp_3"),
    ] {
        assert_eq!(nft::page_of(code), format!("https://www.securehabbo.com/market/{page}"));
    }
}

#[test]
fn an_nft_says_what_its_furni_costs() {
    let nft = format!("nft_{LAMP}");
    for id in [16620, 295] {
        let mut client = in_a_hotel();
        let class = client.room_has(&nft).class;
        let normal = FurniClass { code: LAMP.to_owned(), ..class.clone() };
        client.when(|| Furniture.class_named(LAMP), Some(normal));
        client.open_on(FurniPrice::OF_FURNI, &*nft);
        assert_eq!(searches(&client), 1, "one search finds both");
        assert!(number_leaves(&mut client, 16620).is_cancelled());
        assert!(!number_leaves(&mut client, 295).is_cancelled());
        client.happens(prices(LAMP, 203, 204, 18));
        let listed = MarketOffer { id: 1, name: class.name.clone(), class: LAMP.to_owned(), is_wall: false, price: 204, average: 198, count: 18 };
        list_arrives(&mut client, &class.name, vec![listed], &[nft_offer("unknown", id, 220, 0, 1)]);
        let mut window = client.open_on(FurniPrice::OF_FURNI, &*nft);
        for text in ["220 emeralds", "Immutable", "Normal version", "198 credits", "204 credits", "18"] {
            assert!(window.shows(text), "{text} is not in {}", window.story());
        }
        assert!(window.shows("NFT version"));
    }
}

#[test]
fn an_nft_with_another_name_is_looked_for_with_its_own() {
    let (mut client, name) = with_a_twin(Some("Doormat"));
    assert_eq!(searches(&client), 1, "the hotel does not answer two at once");
    client.wait(Duration::from_secs(3));
    client.open_on(FurniPrice::OF_FURNI, LAMP);
    assert_eq!(searches(&client), 2);
    number_leaves(&mut client, 16620);
    list_arrives(&mut client, &name, Vec::new(), &[]);
    list_arrives(&mut client, "Doormat", Vec::new(), &[nft_offer("unknown", 16620, 31, 0, 1)]);
    let mut window = client.open_on(FurniPrice::OF_FURNI, LAMP);
    assert!(window.shows("31 emeralds") && window.shows("203 credits"), "{}", window.story());
}

#[test]
fn an_nft_that_nobody_sells_has_a_line_without_price() {
    let (mut client, name) = with_a_twin(None);
    list_arrives(&mut client, &name, Vec::new(), &[NftOffer { number: NOBODY, ..nft_offer("other", 1, 5, 5, 5) }]);
    let mut window = client.open_on(FurniPrice::OF_FURNI, LAMP);
    assert!(window.shows("NFT version") && !window.shows("emeralds"), "{}", window.story());
}

#[test]
fn a_search_without_answer_is_done_again_and_then_left() {
    let mut client = with_a_bus();
    let name = client.room_has(BUS).class.name;
    for _ in 1..=40 {
        client.wait(Duration::from_secs(1));
    }
    assert_eq!(searches(&client), 3, "the panel only stays open");
    assert!(client.open_on(FurniPrice::OF_FURNI, BUS).shows("The marketplace does not answer"));
    list_arrives(&mut client, &name, Vec::new(), &[nft_offer(BUS, 1, 44, 0, 1)]);
    let mut window = client.open_on(FurniPrice::OF_FURNI, BUS);
    assert!(window.shows("44 emeralds") && !window.shows("The marketplace does not answer"), "{}", window.story());
}

#[test]
fn a_page_that_fails_says_so_and_the_rest_goes_on() {
    let mut client = with_a_bus();
    client.page_fails(&nft::address_of(BUS));
    let mut window = client.open_on(FurniPrice::OF_FURNI, BUS);
    assert!(window.shows("Immutable does not answer") && window.shows("-"), "{}", window.story());
}

#[test]
fn a_colour_is_asked_for_as_both_write_it() {
    let address = nft::address_of("nft_rare_colourable_dragonlamp*3");
    assert!(address.ends_with("%22nft_rare_colourable_dragonlamp%2A3%22%2C%22nft_rare_colourable_dragonlamp_3%22%5D%2C%22condition%22%3A%22eq%22%7D%7D"));
    assert!(!nft::address_of("nft_a\"b&c").contains("b&c"));
}

#[test]
fn the_nft_texts_are_in_every_language() {
    for language in ["es", "de", "fr", "it", "pt", "nl", "fi", "tr"] {
        let mut client = with_a_bus();
        client.hotel_speaks(language);
        let waiting = client.open_on(FurniPrice::OF_FURNI, BUS).story();
        client.page_answers(&nft::address_of(BUS), STACKS);
        let priced = client.open_on(FurniPrice::OF_FURNI, BUS).story();
        let mut client = with_a_bus();
        client.page_answers(&nft::address_of(BUS), STACKS);
        client.open(FurniPrice::GOLD_BAR_WINDOW).number("A gold bar costs, in dollars", 2.0);
        client.hotel_speaks(language);
        let gold_bar = client.open(FurniPrice::GOLD_BAR_WINDOW).story();
        let valued = client.open_on(FurniPrice::OF_FURNI, BUS).story();
        assert!(valued.contains("52081") || valued.contains("52080"), "{valued}");
        let shown = [waiting, priced, gold_bar, valued].join("\n");
        for text in ["Sold ", "days ago", "In credits", "Gold bar", "Set its price", "A gold bar costs", "It turns the price"] {
            assert!(!shown.contains(text), "{language} leaves {text:?} in English:\n{shown}");
        }
    }
}

#[test]
fn a_classic_nft_is_known_by_both_of_its_codes() {
    const HOLO: &str = "nft_redhologram";
    let mut client = in_a_hotel();
    let name = client.room_has(HOLO).class.name;
    client.open_on(FurniPrice::OF_FURNI, HOLO);
    list_arrives(&mut client, &name, Vec::new(), &[nft_offer("nft_a2_holoholo", 9, 35, 40, 4)]);
    assert!(client.open_on(FurniPrice::OF_FURNI, HOLO).shows("35 emeralds"), "even when its number is not known");
    let address = nft::address_of(HOLO);
    assert!(address.contains("%22nft_redhologram%22%2C%22nft_a2_holoholo%22"), "{address}");
    client.page_answers(&address, STACKS);
    assert!(client.open_on(FurniPrice::OF_FURNI, HOLO).shows("$2083"));
}

#[test]
fn every_other_code_is_found() {
    assert_eq!(codes::other_code("nft_rare_dragonlamp*1"), Some("nft_a2_rare_dragonlamp"));
    assert_eq!(codes::other_code("nft_pillow*10"), Some("nft_habbo15_pillow"));
    assert_eq!(codes::other_code(BUS), None);
    assert!(codes::CODES.is_sorted_by(|one, next| one.0 < next.0), "it is searched by halves");
    assert!(codes::CODES.iter().all(|(code, _)| codes::other_code(code).is_some()));
}

#[test]
fn the_prices_stay_folded_and_ask_for_nothing() {
    let mut client = in_a_hotel();
    client.room_has(LAMP);
    client.open_on(FurniPrice::OF_FURNI, LAMP).click("fold");
    client.restart();
    client.room_has(LAMP);
    client.forget();
    let mut window = client.open_on(FurniPrice::OF_FURNI, LAMP);
    assert!(window.shows("Show prices") && !window.shows("Average price"), "{}", window.story());
    client.wait(Duration::from_secs(5));
    assert!(!client.done().iter().any(|done| done.contains("ask")), "{:?}", client.done());
    client.open_on(FurniPrice::OF_FURNI, LAMP).click("fold");
    let mut window = client.open_on(FurniPrice::OF_FURNI, LAMP);
    assert!(window.shows("Hide prices") && window.shows("Average price"), "{}", window.story());
}

#[test]
fn the_prices_can_wait_for_a_button() {
    let mut client = in_a_hotel();
    let twin = format!("nft_{LAMP}");
    let class = FurniClass { code: twin.clone(), ..client.room_has(LAMP).class };
    client.when(|| Furniture.class_named(&twin), Some(class));
    client.open(FurniPrice::OPTIONS).toggle("Get the prices automatically");
    client.restart();
    client.room_has(LAMP);
    client.forget();
    let asked = |client: &Client<FurniPrice>| client.done().iter().filter(|done| done.contains("ask")).count();
    let mut window = client.open_on(FurniPrice::OF_FURNI, LAMP);
    assert!(window.shows("In this room") && window.shows("Get prices") && !window.shows("Average price"), "{}", window.story());
    client.wait(Duration::from_secs(5));
    assert_eq!(asked(&client), 0, "{:?}", client.done());

    client.open_on(FurniPrice::OF_FURNI, LAMP).click("refresh");
    client.open_on(FurniPrice::OF_FURNI, LAMP);
    assert!(client.did(|| Market.ask_prices(LAMP)) && client.did(|| Web.ask(nft::address_of(&twin))), "{:?}", client.done());
    client.happens(prices(LAMP, 28, 30, 7));
    client.page_answers(&nft::address_of(&twin), STACKS);
    let name = client.room_has(LAMP).class.name;
    list_arrives(&mut client, &name, Vec::new(), &[nft_offer(&twin, 1, 44, 0, 1)]);
    client.wait(Duration::from_secs(REQUEST as u64 + 5));
    client.forget();
    client.wait(Duration::from_secs(900));
    let mut window = client.open_on(FurniPrice::OF_FURNI, LAMP);
    for text in ["28 credits", "44 emeralds", "$2083", "Update prices"] {
        assert!(window.shows(text), "what is known stays: {text} is not in {}", window.story());
    }
    assert_eq!(asked(&client), 0, "it does not get old alone: {:?}", client.done());
    client.open_on(FurniPrice::OF_FURNI, LAMP).click("refresh");
    let mut window = client.open_on(FurniPrice::OF_FURNI, LAMP);
    assert!(window.shows("…") && !window.shows("28 credits"), "{}", window.story());
    assert!(client.did(|| Market.ask_prices(LAMP)), "{:?}", client.done());
}

#[test]
fn the_new_texts_are_in_every_language() {
    for language in ["es", "de", "fr", "it", "pt", "nl", "fi", "tr"] {
        let mut client = in_a_hotel();
        client.room_has(LAMP);
        client.open(FurniPrice::OPTIONS).toggle("Get the prices automatically");
        client.hotel_speaks(language);
        let options = client.open(FurniPrice::OPTIONS).story();
        let first = client.open_on(FurniPrice::OF_FURNI, LAMP).story();
        client.open_on(FurniPrice::OF_FURNI, LAMP).click("refresh");
        let next = client.open_on(FurniPrice::OF_FURNI, LAMP).story();
        client.open_on(FurniPrice::OF_FURNI, LAMP).click("fold");
        let folded = client.open_on(FurniPrice::OF_FURNI, LAMP).story();
        let shown = [options, first, next, folded].join("\n");
        for text in ["Hide prices", "Show prices", "Get prices", "Update prices", "automatically", "When it is off"] {
            assert!(!shown.contains(text), "{language} leaves {text:?} in English:\n{shown}");
        }
    }
}
