//! Says what the selected furni costs in the marketplace, in the shop and as an NFT.

use std::collections::{BTreeMap, HashMap};

use plugins::prelude::*;

mod codes;
mod emeralds;
mod json;
mod market;
mod nft;
mod offers;
mod shop;
mod table;
#[cfg(test)]
mod tests;

use emeralds::{Emeralds, InList, Marketplace};
use nft::{Nfts, dollars, in_credits, is_nft, page_of, sale_label};
use shop::{QUESTION, Reading, ShopPrice, written};
use table::{NOTHING, Paper, Table, WAITING, fold_line, market_button, refresh_button, secure_button};

/// How long a price is good, in seconds: after that, it is asked for again when its furni is looked at.
const FRESH: i64 = 120;
/// How long to wait for a price before saying that it does not come, in seconds.
const PATIENCE: i64 = 15;
/// What the client needs to show the page of the marketplace, once the hotel has sent it.
const SETTLE: Duration = Duration::from_millis(600);

/// How long the hotel has to answer about a furni before it is asked again, in seconds.
const AGAIN: i64 = 5;
/// How long the prices of a furni are asked for after the player wants them, with the tries that it may need, in seconds.
const REQUEST: i64 = 60;
/// How long until they can be wanted again.
const REQUEST_PAUSE: i64 = 4;
/// How long a count of the furni of the room is good, in seconds. The client gives all of them each time, which is a lot of work in a room
/// with hundreds of the same one.
const COUNTED: i64 = 10;
/// How long the shop has to say which pages it has, after the button.
const PAGES_WAIT: Duration = Duration::from_secs(8);
/// How long the window of the marketplace has to get the list of the furni, before it is looked for once more.
const LIST_WAIT: Duration = Duration::from_millis(2500);
/// The order of the search in the window: what sells most goes first.
const MOST_SOLD: i32 = 3;
const ANY_PRICE: i32 = -1;

/// The furni that the player wants to see in the window of the marketplace.
struct Showing {
    name: String,
    /// The search of the window has left with its name.
    is_sent: bool,
    /// How many lists have arrived in that window since then.
    lists: i32,
}

/// What the marketplace says of a kind of furni.
struct Quote {
    /// When it was asked for the first time since the last answer, and the last time.
    since: i64,
    asked: i64,
    is_answered: bool,
    found: Option<MarketPrices>,
}

#[plugin]
struct FurniPrice {
    /// By the code of the furni.
    #[skip]
    prices: HashMap<String, Quote>,
    /// The page of the shop with the offers of the marketplace, once it is known.
    #[skip]
    page: Option<i32>,
    /// The player wants to see that page, once it is known.
    #[skip]
    is_market_wanted: bool,
    #[skip]
    showing: Option<Showing>,
    #[skip]
    showing_clock: Timer,
    /// How many of each furni there are in the room and when they were counted, by their code.
    #[skip]
    counts: HashMap<String, (i64, usize)>,
    /// When the prices of the shop were read, in seconds since 1970. It is 0 until then.
    read_at: i64,
    /// The language of the hotel they were read in: the names are of that one.
    read_in: String,
    /// The prices of the shop that have been looked at, by the number of their file.
    #[skip]
    shelves: HashMap<usize, HashMap<String, Vec<Price>>>,
    #[skip]
    reading: Option<Reading>,
    /// The next step of the reading, or the end of the wait for an answer.
    #[skip]
    clock: Timer,
    /// What a gold bar costs in each hotel, in dollars.
    gold_bars: BTreeMap<String, f64>,
    /// The player has folded the prices, everywhere and until they unfold them.
    is_folded: bool,
    /// The prices are only asked for with a button.
    is_on_request: bool,
    /// When the player wanted the prices of each furni, by its code.
    #[skip]
    requests: HashMap<String, i64>,
    #[skip]
    nfts: Nfts,
    #[skip]
    marketplace: Marketplace,
    /// The furni of the wall that is selected.
    #[skip]
    on_wall: Option<FurniId>,
    /// Its window opens the next time, unless the client has a panel for it.
    #[skip]
    is_window_due: bool,
    #[skip]
    has_wall_panel: bool,
}

#[events]
impl Events for FurniPrice {
    /// It arrives right after its message, which has the number of the furni.
    fn market_prices(&mut self, prices: &MarketPrices) {
        self.marketplace.code_arrives(&prices.class);
        if let Some(price) = self.prices.get_mut(&prices.class) {
            price.found = Some(prices.clone());
            price.is_answered = true;
        }
    }

    /// They arrive before `market_found` and `market_prices`, which have neither the NFTs nor the number of the furni.
    #[packets(Incoming::MarketPlaceOffers, Incoming::MarketplaceItemStats)]
    fn packet_in(&mut self, packet: &mut PacketIn) {
        if packet.name == Incoming::MarketPlaceOffers {
            self.marketplace.list_arrives(packet.fields());
            self.count_list(1);
        } else {
            self.marketplace.number_arrives(packet.fields());
        }
    }

    fn market_found(&mut self, found: &MarketFound) {
        self.marketplace.found(found);
        // This one was not for the window.
        self.count_list(-1);
    }

    /// The window of the marketplace begins with a search without a name. After the button, that search is the one of the furni.
    #[packets(Outgoing::GetMarketplaceOffers)]
    fn packet_out(&mut self, packet: &mut PacketOut) {
        if self.is_market_wanted {
            return;
        }
        if let Some(showing) = self.showing.as_mut().filter(|showing| !showing.is_sent)
            && let Some((least, most, name, order, is_together, kind)) = packet.read::<(i32, i32, String, i32, bool, i32)>()
            && name.is_empty()
        {
            showing.is_sent = true;
            packet.write((least, most, &*showing.name, order, is_together, kind));
        }
    }

    fn room_left(&mut self, _: &RoomLeft) {
        self.counts.clear();
    }

    fn web_page(&mut self, page: &WebPage) {
        self.nfts.page(page);
    }

    fn answered(&mut self, answer: &Answered) {
        if answer.is_yes_to(QUESTION) {
            self.start_reading();
        }
    }

    fn shop_pages(&mut self, shop: &ShopPages) {
        self.begin_pages(&shop.pages);
        self.page = market::page_of_offers(&shop.pages, &market::Words::of_the_hotel());
        if self.page.is_some() {
            // The client gets its own list of pages right after this one.
            Clock.after(SETTLE, Self::open_page);
            self.showing_clock.after(SETTLE + LIST_WAIT, Self::search_in_window);
        } else if std::mem::take(&mut self.is_market_wanted) {
            self.showing = None;
            Chat.notice("The marketplace was not found in the shop");
        }
    }

    fn shop_offers(&mut self, shop: &ShopOffers) {
        self.read_page(shop);
    }
}

impl FurniPrice {
    /// Asks for the price of a furni, unless it is known or on its way.
    fn ask(&mut self, code: &str) {
        let now = Clock.seconds();
        let known = self.prices.get(code);
        let good_for = if known.is_some_and(|known| known.is_answered) { FRESH } else { AGAIN };
        if known.is_some_and(|known| now - known.asked < good_for) {
            return;
        }
        let since = known.filter(|known| !known.is_answered).map_or(now, |known| known.since);
        let found = known.and_then(|known| known.found.clone());
        self.prices.insert(code.to_owned(), Quote { since, asked: now, is_answered: false, found });
        Market.ask_prices(code);
    }

    fn count(&mut self, class: &FurniClass) -> usize {
        let now = Clock.seconds();
        match self.counts.get(&class.code) {
            // The more there are, the longer it lasts.
            Some((counted, count)) if now - counted < COUNTED + (*count / 20) as i64 => *count,
            _ => {
                let count = class.in_room().len();
                self.counts.insert(class.code.clone(), (now, count));
                count
            }
        }
    }

    /// Opens the marketplace with the offers of a furni.
    fn open_market(&mut self, name: &str) {
        self.is_market_wanted = true;
        self.showing = Some(Showing { name: name.to_owned(), is_sent: false, lists: 0 });
        if self.page.is_some() {
            self.open_page();
            self.showing_clock.after(LIST_WAIT, Self::search_in_window);
        } else {
            Page::Catalog.open();
            Shop.ask_pages();
            // The pages put another wait in the place of this one.
            self.showing_clock.after(PAGES_WAIT, Self::give_up_on_the_shop);
        }
    }

    /// The shop has not said which pages it has. The prices are asked for again, which waited for the window.
    fn give_up_on_the_shop(&mut self) {
        self.is_market_wanted = false;
        self.showing = None;
        Chat.notice("The shop does not answer. Try it again later");
    }

    fn open_page(&mut self) {
        if let Some(page) = self.page
            && std::mem::take(&mut self.is_market_wanted)
        {
            Shop.open(page);
        }
    }

    fn count_list(&mut self, more: i32) {
        if let Some(showing) = self.showing.as_mut().filter(|showing| showing.is_sent) {
            showing.lists += more;
        }
    }

    /// The window has no list of the furni yet: the hotel did not answer, or the page was open already and looked for nothing. It is
    /// looked for once, as the window does, and the client shows the answer there because this plugin does not wait for it.
    fn search_in_window(&mut self) {
        let Some(showing) = self.showing.as_mut().filter(|showing| showing.lists <= 0 && Page::Catalog.is_open()) else {
            self.showing = None;
            return;
        };
        (showing.is_sent, showing.lists) = (true, 0);
        // Furni with a number of their own go together, and there are NFTs too.
        Outgoing::GetMarketplaceOffers.send((ANY_PRICE, ANY_PRICE, &*showing.name, MOST_SOLD, true, 0));
        self.showing_clock.after(LIST_WAIT, Self::end_showing);
    }

    fn end_showing(&mut self) {
        if self.showing.take().is_some_and(|showing| showing.lists <= 0) && Page::Catalog.is_open() {
            Chat.notice("The marketplace does not answer");
        }
    }

    /// Whether it is time to ask for what a furni costs: always, or for a while after the player presses the button.
    fn may_ask(&self, code: &str) -> bool {
        !self.is_on_request || self.requests.get(code).is_some_and(|wanted| Clock.seconds() - wanted < REQUEST)
    }

    /// The player wants the prices of these furni now, and what was known of them is not good any more.
    fn request(&mut self, classes: &[Option<&FurniClass>]) {
        for class in classes.iter().flatten() {
            self.prices.remove(&class.code);
            self.nfts.forget(&class.code);
            self.marketplace.forget(&class.code);
            self.requests.insert(class.code.clone(), Clock.seconds());
        }
    }

    fn draw(&mut self, ui: &mut Ui, class: &FurniClass, paper: Paper) {
        if fold_line(ui, self.is_folded, paper) {
            self.is_folded = !self.is_folded;
        }
        // Nothing is asked for while it is folded.
        if self.is_folded {
            return;
        }
        let other = self.nfts.other_version(class);
        let (normal, nft) = if is_nft(&class.code) { (other.as_ref(), Some(class)) } else { (Some(class), other.as_ref()) };
        let mut table = Table::default();
        table.line("In this room", self.count(class).to_string());
        let may_ask = self.may_ask(&class.code);
        if may_ask {
            self.look_for(normal, nft);
        }
        let is_known = may_ask
            || normal.is_some_and(|normal| self.prices.contains_key(&normal.code))
            || nft.is_some_and(|nft| self.nfts.is_known(&nft.code));
        // The one that is selected goes first, and both always have the same rows.
        for is_nft in [is_nft(&class.code), !is_nft(&class.code)] {
            match (is_nft, normal, nft) {
                (true, _, Some(nft)) if is_known => {
                    table.title("NFT version");
                    self.add_nft(&mut table, nft, may_ask);
                }
                (false, Some(normal), _) => {
                    if nft.is_some() && is_known {
                        table.title("Normal version");
                    }
                    self.add_normal(&mut table, normal, may_ask);
                }
                _ => {}
            }
        }
        match table.draw(ui, paper) {
            Some(table::Click::SetGoldBar) => Self::GOLD_BAR_WINDOW.open(),
            Some(table::Click::ReadShop) => Windows.confirm(QUESTION),
            None => {}
        }
        if !is_nft(&class.code) && self.are_shop_prices_old() && ui.link("Update the shop prices").clicked() {
            Windows.confirm(QUESTION);
        }
        if self.is_on_request {
            let is_waiting = self.requests.get(&class.code).is_some_and(|wanted| Clock.seconds() - wanted < REQUEST_PAUSE);
            if refresh_button(ui, is_known, is_waiting) {
                self.request(&[normal, nft]);
            }
        }
        if market_button(ui) {
            self.open_market(&class.name);
        }
        if let Some(nft) = nft.filter(|nft| self.nfts.is_outside(&nft.code))
            && secure_button(ui)
        {
            Web.open(page_of(&nft.code));
        }
    }

    /// Looks for both versions in the list of the marketplace, but not while its window waits for one.
    fn look_for(&mut self, normal: Option<&FurniClass>, nft: Option<&FurniClass>) {
        if self.showing.is_some() {
            return;
        }
        if let Some(nft) = nft {
            self.marketplace.look_for(nft, normal);
        }
        // They nearly always have the same name, and then one search finds both.
        if let Some(normal) = normal.filter(|normal| nft.is_none_or(|nft| nft.name.to_lowercase() != normal.name.to_lowercase())) {
            self.marketplace.look_for(normal, None);
        }
    }

    /// What a furni that is not an NFT costs, in credits.
    fn add_normal(&mut self, table: &mut Table, class: &FurniClass, may_ask: bool) {
        if may_ask {
            self.ask(&class.code);
        }
        add_market(table, self.prices.get(&class.code), self.marketplace.in_list(&class.code));
        self.add_shop(table, class);
    }

    /// What an NFT costs: in emeralds in the marketplace of the hotel, and in dollars outside of it.
    fn add_nft(&mut self, table: &mut Table, class: &FurniClass, may_ask: bool) {
        let cost = self.marketplace.cost_of(&class.code);
        let written = match cost {
            Emeralds::Coming => WAITING.to_owned(),
            Emeralds::Cost(Some(lowest)) => format!("{lowest} emeralds"),
            Emeralds::Cost(None) | Emeralds::Silent => NOTHING.to_owned(),
        };
        table.line("Marketplace", written);
        self.add_outside(table, &class.code, may_ask);
        if cost == Emeralds::Silent {
            table.note("The marketplace does not answer");
        }
    }

    /// The price of an NFT outside of the hotel.
    fn add_outside(&mut self, table: &mut Table, code: &str, may_ask: bool) {
        let answer = self.nfts.outside(code, may_ask);
        let outside = answer.flatten().unwrap_or_default();
        let price = |price: Option<f64>| if answer.is_none() { WAITING.to_owned() } else { price.map_or_else(|| NOTHING.to_owned(), dollars) };
        table.line("Immutable", price(outside.lowest));
        if let Some((sold, day)) = outside.sold {
            table.line(sale_label(day), dollars(sold));
        }
        let gold_bar = self.gold_bar();
        if let Some(gold_bar) = gold_bar {
            let worth = outside.lowest.or(outside.sold.map(|(sold, _)| sold));
            table.line("In credits", worth.map_or_else(|| price(None), |worth| credits(in_credits(worth, gold_bar))));
        }
        table.link("Gold bar", gold_bar.map_or_else(|| "Set its price".to_owned(), dollars), table::Click::SetGoldBar);
        if matches!(answer, Some(None)) {
            table.note("Immutable does not answer");
        }
    }

    fn add_shop(&mut self, table: &mut Table, class: &FurniClass) {
        match self.shop_price(class) {
            ShopPrice::Costs(prices) => table.line("In the shop", written(&prices)),
            ShopPrice::Missing => table.line("In the shop", NOTHING),
            ShopPrice::Reading { done, total } => table.line("Reading the shop", format!("{done} / {total}")),
            ShopPrice::Unread => table.link("In the shop", "Read prices", table::Click::ReadShop),
        }
    }
}

/// The rows of what the marketplace says. The average of its list goes first: it is the one that the player sees there. The list has it
/// all for the posters too, for which the hotel is not asked in clients of 1.7.0 and before.
fn add_market(table: &mut Table, quote: Option<&Quote>, in_list: InList) {
    let Some(quote) = quote else { return };
    let listed = if let InList::Found(listed) = in_list { Some(listed) } else { None };
    let Some(found) = &quote.found else {
        if let Some(listed) = listed {
            table.line("Average price", credits(listed.average));
            table.line("Lowest price", credits(listed.price));
            table.line("For sale", listed.count.to_string());
            return;
        }
        let is_late = Clock.seconds() - quote.since >= PATIENCE;
        let is_over = is_late || in_list == InList::Nobody;
        for label in ["Average price", "Lowest price", "For sale"] {
            table.line(label, if is_over { NOTHING } else { WAITING });
        }
        if is_late && in_list != InList::Nobody {
            table.note("The marketplace does not answer");
        }
        return;
    };
    let average = listed.map(|listed| listed.average).filter(|average| *average > 0).unwrap_or(found.average);
    match average_of_days(&found.days).filter(|_| average <= 0) {
        Some((average, days)) => table.line(format!("Average, {days} days"), credits(average)),
        None => table.line("Average price", credits(average)),
    }
    table.line("Lowest price", credits(if found.offers > 0 { found.lowest } else { 0 }));
    table.line("For sale", found.offers.max(0).to_string());
}

/// What it has cost for as long as the hotel remembers, and how many days ago the first of those sales was.
fn average_of_days(days: &[MarketDay]) -> Option<(i32, i32)> {
    let sales = || days.iter().filter(|day| day.sold > 0 && day.average > 0);
    let sold: i64 = sales().map(|day| i64::from(day.sold)).sum();
    let paid: i64 = sales().map(|day| i64::from(day.sold) * i64::from(day.average)).sum();
    let average = i32::try_from((paid + sold / 2).checked_div(sold)?).ok()?;
    Some((average, sales().map(|day| day.ago).max()?.max(1)))
}

fn credits(amount: i32) -> String {
    if amount > 0 { format!("{amount} credits") } else { NOTHING.to_owned() }
}

fn selected_on_wall() -> Option<Furni> {
    Furniture.selected().filter(|furni| furni.id.on_wall && !furni.class.name.is_empty())
}

#[actions]
impl FurniPrice {
    #[window("Gold bar", width = 260)]
    fn gold_bar_window(&mut self, ui: &mut Ui) {
        self.edit_gold_bar(ui);
    }

    #[settings]
    fn options(&mut self, ui: &mut Ui) {
        let mut is_automatic = !self.is_on_request;
        if ui.toggle("Get the prices automatically", &mut is_automatic).changed() {
            self.is_on_request = !is_automatic;
        }
        ui.text("When it is off, a button in the information of each furni asks for its prices, and nothing is asked for before.").small();
        ui.separator();
        self.edit_gold_bar(ui);
        ui.separator();
        ui.text("The hotel does not tell the shop price of a single furni, so the plugin reads all the pages of the shop once and keeps their prices.");
        if self.is_reading() {
            if ui.button("Stop reading").clicked() {
                self.stop_reading();
            }
        } else if ui.button("Read the shop prices").clicked() {
            Windows.confirm(QUESTION);
        }
    }

    /// Clients of 1.7.0 and before only show it for a furni of the floor, and the next ones for one of the wall too.
    #[panel(Panel::Furni, "Prices", if !furni.class.name.is_empty())]
    fn of_furni(&mut self, ui: &mut Ui, furni: Furni) {
        self.has_wall_panel |= furni.id.on_wall;
        self.draw(ui, &furni.class, Paper::Dark);
    }

    /// For a furni of the wall in a client that has no panel for it.
    #[window("Prices", width = 200)]
    fn of_wall(&mut self, ui: &mut Ui) {
        if let Some(furni) = selected_on_wall() {
            ui.text(&furni.class.name).bold();
            self.draw(ui, &furni.class, Paper::Light);
        }
    }

    /// Opens that window a moment after a furni of the wall is selected, when the client has not drawn the panel by then, and closes it
    /// when it is not selected any more. If the player closes it, it stays closed until another one is selected.
    #[every(Duration::from_millis(200))]
    fn follow_wall(&mut self) {
        let selected = selected_on_wall().map(|furni| furni.id);
        if selected != self.on_wall {
            self.on_wall = selected;
            self.is_window_due = selected.is_some();
            if selected.is_none() {
                Self::OF_WALL.close();
            }
        } else if std::mem::take(&mut self.is_window_due) && !self.has_wall_panel {
            Self::OF_WALL.open();
        }
    }
}
