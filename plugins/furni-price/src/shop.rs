//! What the furni cost in the shop. The hotel only tells the prices of a whole page, so they are read once, when the player asks for
//! it, and saved.

use std::collections::HashMap;

use plugins::prelude::*;

use crate::FurniPrice;

/// The wait between two pages, not to ask for them faster than somebody who looks through the shop.
const PAUSE: Duration = Duration::from_millis(400);
/// How long to wait for a page.
const PATIENCE: Duration = Duration::from_secs(10);
/// So many pages in a row without an answer end it.
const MOST_SILENT: u32 = 3;
/// The prices are saved in so many files, to open only a small one for each furni.
const FILES: usize = 32;
const SAVE_PAUSE: Duration = Duration::from_millis(100);
/// After so many seconds the prices may have changed: two weeks.
const OLD: i64 = 14 * 24 * 60 * 60;
pub const QUESTION: &str = "Read the prices of the whole shop? It takes some minutes, and you can go on playing.";

type Prices = HashMap<String, Vec<Price>>;

/// The shop while it is read.
#[derive(Default)]
pub struct Reading {
    left: Vec<i32>,
    total: usize,
    has_pages: bool,
    asked: Option<i32>,
    silent: u32,
    files: Vec<Prices>,
}

/// What is known of the price of a furni in the shop.
pub enum ShopPrice {
    Unread,
    Reading { done: usize, total: usize },
    Missing,
    Costs(Vec<Price>),
}

/// The name goes too: a pack has the class of its first furni, but a name of its own.
fn key(class: &str, name: &str) -> String {
    format!("{class}|{name}")
}

fn file_of(key: &str) -> usize {
    key.bytes().fold(0_usize, |sum, byte| (sum * 31 + usize::from(byte)) % 65_521) % FILES
}

fn file_name(file: usize) -> String {
    format!("shop-{file}.json")
}

/// The cheapest one, when both cost the same currency.
fn keep(prices: &mut Prices, key: String, price: &[Price]) {
    let known = prices.entry(key).or_insert_with(|| price.to_vec());
    if let ([known], [new]) = (known.as_mut_slice(), price)
        && known.currency == new.currency
    {
        known.amount = known.amount.min(new.amount);
    }
}

pub fn written(prices: &[Price]) -> String {
    let texts: Vec<String> = prices.iter().map(|price| one(*price)).collect();
    texts.join(" + ")
}

fn one(Price { amount, currency }: Price) -> String {
    let text = match currency {
        Currency::Credits => format!("{amount} credits"),
        Currency::Duckets => format!("{amount} duckets"),
        Currency::Diamonds => format!("{amount} diamonds"),
        Currency::Silver => format!("{amount} silver"),
        Currency::Emeralds => format!("{amount} emeralds"),
        _ => return format!("{amount} {}", Hotel.text("purse.seasonal.currency").unwrap_or_default()),
    };
    Hotel.translate(text)
}

impl FurniPrice {
    pub fn is_reading(&self) -> bool {
        self.reading.is_some()
    }

    fn has_read(&self) -> bool {
        self.read_at > 0 && self.read_in == Hotel.language()
    }

    pub fn are_shop_prices_old(&self) -> bool {
        self.has_read() && !self.is_reading() && Clock.seconds() - self.read_at > OLD
    }

    pub fn shop_price(&mut self, class: &FurniClass) -> ShopPrice {
        let key = key(&class.code, &class.name);
        let file = file_of(&key);
        if let Some(price) = self.reading.as_ref().and_then(|reading| reading.files.get(file)?.get(&key)) {
            return ShopPrice::Costs(price.clone());
        }
        if self.has_read() {
            let prices = self.shelves.entry(file).or_insert_with(|| Storage.load(file_name(file)).unwrap_or_default());
            if let Some(price) = prices.get(&key) {
                return ShopPrice::Costs(price.clone());
            }
        }
        match &self.reading {
            Some(reading) => ShopPrice::Reading { done: reading.total - reading.left.len(), total: reading.total },
            None if self.has_read() => ShopPrice::Missing,
            None => ShopPrice::Unread,
        }
    }

    pub fn start_reading(&mut self) {
        if self.reading.is_none() {
            self.reading = Some(Reading { files: vec![Prices::new(); FILES], ..Reading::default() });
            Shop.ask_pages();
            self.clock.after(PATIENCE, Self::give_up);
        }
    }

    pub fn stop_reading(&mut self) {
        self.reading = None;
        self.clock.stop();
    }

    fn give_up(&mut self) {
        self.stop_reading();
        Chat.notice("The shop does not answer. Try it again later");
    }

    /// The list of pages has arrived.
    pub fn begin_pages(&mut self, pages: &[ShopPage]) {
        let Some(reading) = self.reading.as_mut().filter(|reading| !reading.has_pages) else { return };
        reading.has_pages = true;
        reading.left = pages.iter().rev().filter(|page| page.offers > 0).map(|page| page.id).collect();
        reading.total = reading.left.len();
        self.clock.after(PAUSE, Self::next_page);
    }

    fn next_page(&mut self) {
        let Some(reading) = &mut self.reading else { return };
        reading.asked = reading.left.pop();
        match reading.asked {
            Some(page) => {
                Shop.ask_offers(page);
                self.clock.after(PATIENCE, Self::skip_page);
            }
            None => self.save_file(0),
        }
    }

    fn skip_page(&mut self) {
        let Some(reading) = &mut self.reading else { return };
        reading.silent += 1;
        if reading.silent < MOST_SILENT { self.next_page() } else { self.give_up() }
    }

    /// A page has arrived.
    pub fn read_page(&mut self, page: &ShopOffers) {
        let Some(reading) = self.reading.as_mut().filter(|reading| reading.asked == Some(page.page)) else { return };
        reading.asked = None;
        reading.silent = 0;
        for offer in page.offers.iter().filter(|offer| offer.count == 1 && !offer.price.is_empty()) {
            let Some(class) = &offer.class else { continue };
            let key = key(class, &offer.name);
            keep(&mut reading.files[file_of(&key)], key, &offer.price);
        }
        self.clock.after(PAUSE, Self::next_page);
    }

    /// One file each time, not to stop the client.
    fn save_file(&mut self, file: usize) {
        let Some(reading) = &self.reading else { return };
        if let Some(prices) = reading.files.get(file) {
            Storage.save(file_name(file), prices);
            self.clock.after(SAVE_PAUSE, move |plugin: &mut Self| plugin.save_file(file + 1));
            return;
        }
        self.shelves.clear();
        self.read_at = Clock.seconds();
        self.read_in = Hotel.language();
        self.stop_reading();
        Chat.notice("The prices of the shop are ready");
    }
}
