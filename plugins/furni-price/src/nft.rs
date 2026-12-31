//! The furni that are NFTs, and what they cost in dollars in Immutable, where they are sold outside of the hotel.

use std::collections::HashMap;

use plugins::prelude::*;

use crate::codes::other_code;
use crate::json;
use crate::{FurniPrice, PATIENCE};

const MARK: &str = "nft_";
/// The credits of a gold bar.
const GOLD_BAR: f64 = 50.0;
/// How long a price of Immutable is good, and how long until it is asked for again when it did not answer, in seconds.
const FRESH: i64 = 600;
const RETRY: i64 = 60;
const DAY: i64 = 24 * 60 * 60;
/// The collections of Habbo: furni, clothes, pets, add-ons and tokens.
const COLLECTIONS: [&str; 5] = [
    "0x33976ee1477c75171b2b34814d75ebc37413e589",
    "0xdbf185750d135ea5581f9853db9f9657fb843a62",
    "0xb7727da90019d072a5f8fdd58ff4522f796a20c5",
    "0x2da5094f8c6cd42f5b3b24803f998a28b40a398f",
    "0xe06f06a4128373ecc5444881a6a26fc18723487a",
];

/// The dollars of a price of Immutable, which says it in several currencies.
fn dollars_of(price: &[u8]) -> Option<f64> {
    let dollars: f64 = json::text(json::value(json::value(price, "converted_prices")?, "USD")?)?.parse().ok()?;
    (dollars.is_finite() && dollars > 0.0).then_some(dollars)
}

/// What an NFT costs in Immutable, in dollars.
#[derive(Default, Clone, Copy)]
pub struct Outside {
    /// Whether it exists there: some NFTs of the hotel do not.
    pub is_there: bool,
    pub lowest: Option<f64>,
    /// The last sale, and its day since 1970.
    pub sold: Option<(f64, i64)>,
}

impl Outside {
    /// What a page of Immutable says. The same furni can be in several stacks.
    fn of(page: &[u8]) -> Option<Self> {
        let stacks = json::items(json::value(page, "result")?)?;
        let mut last: Option<(&str, &[u8])> = None;
        let mut lowest: Option<f64> = None;
        for market in stacks.iter().filter_map(|stack| json::value(stack, "market")) {
            let price = json::value(market, "floor_listing").and_then(|listing| dollars_of(json::value(listing, "price_details")?));
            lowest = lowest.into_iter().chain(price).reduce(f64::min);
            let trade = json::value(market, "last_trade").and_then(|trade| Some((json::text(json::value(trade, "created_at")?)?, trade)));
            last = last.into_iter().chain(trade).max_by_key(|(date, _)| *date);
        }
        let sold = last.and_then(|(date, trade)| {
            let prices = json::items(json::value(trade, "price_details")?)?;
            Some((dollars_of(prices.first()?)?, day_of(date)?))
        });
        Some(Self { is_there: !stacks.is_empty(), lowest, sold })
    }
}

/// The days from 1970 to a date such as `2026-12-31T…`.
fn day_of(date: &str) -> Option<i64> {
    let mut parts = date.get(..10)?.split('-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    // The year begins in March, so that the leap day is its last one.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    Some(year * 365 + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + (month * 153 + 2) / 5 + day - 1 - 719_468)
}

pub struct Answered {
    asked: i64,
    /// Nothing until it answers, and then what it said, if it said something.
    answer: Option<Option<Outside>>,
}

#[derive(Default)]
pub struct Nfts {
    /// The other version of each furni that has been shown, if there is any: its NFT, or the furni that an NFT is made from.
    others: HashMap<String, Option<FurniClass>>,
    /// In dollars, by the code of the furni.
    outside: HashMap<String, Answered>,
}

impl Nfts {
    /// The NFT of a furni that is not one, or the furni that an NFT is made from.
    pub fn other_version(&mut self, class: &FurniClass) -> Option<FurniClass> {
        self.others.entry(class.code.clone()).or_insert_with(|| other_version_of(class)).clone()
    }

    pub fn is_known(&self, code: &str) -> bool {
        self.outside.contains_key(code)
    }

    pub fn forget(&mut self, code: &str) {
        self.outside.remove(code);
    }

    /// What Immutable says of it, which is asked for when it is not known and it may be.
    pub fn outside(&mut self, code: &str, may_ask: bool) -> Option<Option<Outside>> {
        let now = Clock.seconds();
        let known = self.outside.get(code);
        let is_good = known.is_some_and(|known| now - known.asked < if matches!(known.answer, Some(None)) { RETRY } else { FRESH });
        if !is_good && may_ask {
            let answer = known.and_then(|known| known.answer).filter(Option::is_some);
            self.outside.insert(code.to_owned(), Answered { asked: now, answer });
            Web.ask(address_of(code));
        }
        let known = self.outside.get(code)?;
        known.answer.or_else(|| (now - known.asked >= PATIENCE).then_some(None))
    }

    pub fn is_outside(&self, code: &str) -> bool {
        self.outside.get(code).and_then(|known| known.answer.flatten()).is_some_and(|outside| outside.is_there)
    }

    pub fn page(&mut self, page: &WebPage) {
        if let Some((_, waiting)) = self.outside.iter_mut().find(|(code, _)| address_of(code) == page.address) {
            waiting.answer = Some(if let Answer::Fine(body) = &page.answer { Outside::of(body) } else { None });
        }
    }
}

/// The hotel writes the colour of a furni as `*1`, and Immutable as `_1`. The classic ones have another code there.
pub fn address_of(code: &str) -> String {
    let plain: String = code.chars().filter(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '_' | '-' | '*' | '.')).collect();
    let mut codes = vec![plain.replace('*', "%2A")];
    codes.extend(plain.contains('*').then(|| plain.replace('*', "_")));
    codes.extend(other_code(code).map(str::to_owned));
    let codes = codes.iter().map(|code| format!("%22{code}%22")).collect::<Vec<_>>().join("%2C");
    let collections: String = COLLECTIONS.iter().map(|collection| format!("&contract_address={collection}")).collect();
    let traits = format!("%7B%22productCode%22%3A%7B%22values%22%3A%5B{codes}%5D%2C%22condition%22%3A%22eq%22%7D%7D");
    format!("https://api.immutable.com/v1/chains/imtbl-zkevm-mainnet/search/stacks?page_size=200&sort_by=cheapest_first{collections}&traits={traits}")
}

/// The page of an NFT in SecureHabbo, which uses the codes of Immutable. It is only opened for the player, and never read.
pub fn page_of(code: &str) -> String {
    format!("https://www.securehabbo.com/market/{}", other_code(code).map_or_else(|| code.replace('*', "_"), str::to_owned))
}

pub fn is_nft(code: &str) -> bool {
    code.starts_with(MARK)
}

/// The NFT of a furni, such as `nft_throne` for `throne`, or the other way round. Only by the code: other furni can have the same name,
/// as the gold bar of 50 credits and an NFT do in some languages.
fn other_version_of(class: &FurniClass) -> Option<FurniClass> {
    let code = class.code.strip_prefix(MARK).map_or_else(|| format!("{MARK}{}", class.code), str::to_owned);
    Furniture.class_named(&code).filter(|other| other.code == code)
}

pub fn dollars(amount: f64) -> String {
    if amount < 100.0 { format!("${amount:.2}") } else { format!("${amount:.0}") }
}

/// Its price in credits, by what a gold bar costs.
pub fn in_credits(dollars: f64, gold_bar: f64) -> i32 {
    // Too much for an `i32` stays at the largest one.
    (dollars / gold_bar * GOLD_BAR).round() as i32
}

pub fn sale_label(day: i64) -> String {
    match Clock.seconds() / DAY - day {
        ..=0 => "Sold today".to_owned(),
        1 => "Sold yesterday".to_owned(),
        days => format!("Sold {days} days ago"),
    }
}

impl FurniPrice {
    fn hotel() -> String {
        Hotel.name().map_or_else(|| Hotel.language(), |hotel| hotel.name().to_owned())
    }

    /// What a gold bar costs in this hotel, in dollars, when the player has said it.
    pub fn gold_bar(&self) -> Option<f64> {
        self.gold_bars.get(&Self::hotel()).copied().filter(|price| *price > 0.0)
    }

    pub fn edit_gold_bar(&mut self, ui: &mut Ui) {
        let mut price = self.gold_bar().unwrap_or_default();
        if ui.number("A gold bar costs, in dollars", &mut price, 0.0..=10_000.0).changed() {
            self.gold_bars.insert(Self::hotel(), price);
        }
        ui.text("It turns the price of an NFT into credits: a gold bar is 50. Each hotel has its own price.").small();
    }
}
