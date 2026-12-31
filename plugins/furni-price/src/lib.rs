//! Says what the selected furni costs in the marketplace, in the shop and as an NFT, and opens the marketplace on it.

use std::collections::{BTreeMap, HashMap};

use plugins::prelude::*;

mod codes;
mod emeralds;
mod market;
mod nft;
mod offers;
mod shop;
mod table;
#[cfg(test)]
mod tests;

use emeralds::{Emeralds, Marketplace};
use nft::{Nfts, dollars, in_credits, is_nft, page_of, sale_label};
use offers::Number;
use shop::{QUESTION, Reading, ShopPrice, written};
use table::{NOTHING, Paper, Table, WAITING, fold_line, market_button, refresh_button, secure_button};

/// How long a price is good, in seconds: after that, it is asked for again when its furni is looked at.
const FRESH: i64 = 120;
/// How long to wait for a price before saying that it does not come, in seconds.
const PATIENCE: i64 = 15;
/// What the client needs to show the page of the marketplace, once the hotel has sent it.
const SETTLE: Duration = Duration::from_millis(600);

/// How the hotel writes that a furni hangs on a wall.
const ON_WALL: i32 = 2;

/// How long the hotel has to answer about a furni before it is asked again, in seconds.
const AGAIN: i64 = 5;
/// How long the prices of a furni are asked for after the player wants them, with the tries that it may need, in seconds.
const REQUEST: i64 = 60;
/// How long until they can be wanted again.
const REQUEST_PAUSE: i64 = 4;
/// How long the list has to appear in the window of the marketplace, and how many times it is asked for.
const LIST_WAIT: Duration = Duration::from_millis(2500);
const LIST_TRIES: u32 = 4;

/// What the marketplace says of a kind of furni.
struct Quote {
    /// When it was asked for the first time since the last answer, and the last time.
    since: i64,
    asked: i64,
    is_answered: bool,
    found: Option<MarketPrices>,
}

/// The list of offers that the window of the marketplace has to show.
struct Filling {
    name: String,
    tries: u32,
    /// How many lists have arrived in that window since the last try.
    lists: i32,
}

#[plugin]
struct FurniPrice {
    /// By the code of the furni.
    #[skip]
    prices: HashMap<String, Quote>,
    /// The page of the shop with the offers of the marketplace, once it is known.
    #[skip]
    page: Option<i32>,
    /// The name of the furni the marketplace has to show when its page is open.
    #[skip]
    wanted: Option<String>,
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
    #[skip]
    filling: Option<Filling>,
    #[skip]
    filling_clock: Timer,
}

#[events]
impl Events for FurniPrice {
    fn market_prices(&mut self, prices: &MarketPrices) {
        if let Some(price) = self.prices.get_mut(&prices.class) {
            price.found = Some(prices.clone());
            price.is_answered = true;
        }
    }

    /// It arrives before `market_found`, which does not have the NFTs.
    #[packets(Incoming::MarketPlaceOffers)]
    fn packet_in(&mut self, packet: &mut PacketIn) {
        self.marketplace.list_arrives(packet.fields());
        if let Some(filling) = &mut self.filling {
            filling.lists += 1;
        }
    }

    /// Only the lists that are kept from the window of the client arrive here.
    fn market_found(&mut self, found: &MarketFound) {
        self.marketplace.found(found);
        if let Some(filling) = &mut self.filling {
            filling.lists -= 1;
        }
    }

    #[packets(Outgoing::GetMarketplaceItemStats, Outgoing::GetMarketplaceOffers)]
    fn packet_out(&mut self, packet: &mut PacketOut) {
        if packet.name == Outgoing::GetMarketplaceOffers {
            if let Some((_, _, name)) = packet.read::<(i32, i32, String)>() {
                self.marketplace.search_leaves(name);
            }
        } else if let Some((place, id)) = packet.read::<(i32, i32)>()
            && self.marketplace.number_leaves(Number { on_wall: place == ON_WALL, id })
        {
            packet.cancel();
        }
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
        } else if self.wanted.take().is_some() {
            Chat.notice("The marketplace was not found in the shop");
        }
    }

    fn shop_offers(&mut self, shop: &ShopOffers) {
        self.read_page(shop);
        if self.page == Some(shop.page) && self.wanted.is_some() {
            // The client gets the same page right after this one, and then shows all the offers.
            Clock.after(SETTLE, Self::show_wanted);
        }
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
        self.marketplace.prices_are_asked(code);
        Market.ask_prices(code);
    }

    /// Opens the marketplace with the offers of a furni.
    fn open_market(&mut self, name: &str) {
        self.wanted = Some(name.to_owned());
        if self.page.is_some() {
            self.open_page();
        } else {
            Page::Catalog.open();
            Shop.ask_pages();
        }
    }

    fn open_page(&mut self) {
        if let Some(page) = self.page.filter(|_| self.wanted.is_some()) {
            Shop.ask_offers(page);
            Shop.open(page);
            // When the shop does not say that the page is there, it is tried all the same.
            self.filling_clock.after(LIST_WAIT, Self::show_wanted);
        }
    }

    fn show_wanted(&mut self) {
        if let Some(name) = self.wanted.take() {
            self.filling = Some(Filling { name, tries: 0, lists: 0 });
            self.fill();
        }
    }

    /// Asks for the list that the window has to show, and looks later whether it is there.
    fn fill(&mut self) {
        let Some(filling) = &mut self.filling else { return };
        filling.tries += 1;
        filling.lists = 0;
        // The client keeps the answer to a plugin from its window. The hotel is told no price here, so for the client the answer is to
        // another search than this one, and it shows it.
        Market.ask(&MarketSearch { least: Some(-1), ..MarketSearch::named(&filling.name) });
        self.filling_clock.after(LIST_WAIT, Self::check_filled);
    }

    fn check_filled(&mut self) {
        let Some(filling) = &self.filling else { return };
        if filling.lists <= 0 && filling.tries < LIST_TRIES && Page::Catalog.is_open() {
            self.fill();
            return;
        }
        if filling.lists <= 0 && Page::Catalog.is_open() {
            Chat.notice("The marketplace does not answer");
        }
        self.filling = None;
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
        table.line("In this room", class.in_room().len().to_string());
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

    /// Looks for both versions in the list of the marketplace, but not while its window waits for the same list.
    fn look_for(&mut self, normal: Option<&FurniClass>, nft: Option<&FurniClass>) {
        if self.filling.is_some() || self.wanted.is_some() {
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
        let average = self.marketplace.averages.get(&class.code).copied();
        add_market(table, self.prices.get(&class.code), average);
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

/// The rows of what the marketplace says. The average of its list goes first: it is the one that the player sees there.
fn add_market(table: &mut Table, quote: Option<&Quote>, listed: Option<i32>) {
    let Some(quote) = quote else { return };
    let Some(found) = &quote.found else {
        let is_late = Clock.seconds() - quote.since >= PATIENCE;
        for label in ["Average price", "Lowest price", "For sale"] {
            table.line(label, if is_late { NOTHING } else { WAITING });
        }
        if is_late {
            table.note("The marketplace does not answer");
        }
        return;
    };
    let average = listed.filter(|average| *average > 0).unwrap_or(found.average);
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
