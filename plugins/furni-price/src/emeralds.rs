//! What the NFTs cost in emeralds in the marketplace of the hotel. Its list of offers is the only place that says it, and the hotel does
//! not answer when it is searched too often: only one name at a time is looked for, and again when there was no answer.

use std::collections::HashMap;

use plugins::packets::Fields;
use plugins::prelude::*;

use crate::codes::other_code;
use crate::nft::is_nft;
use crate::offers::{NftOffer, Number, nft_offers, number_of};

/// How long a price is good, in seconds.
const FRESH: i64 = 300;
/// The least time between two searches.
const PAUSE: i64 = 2;
/// How long to wait for an answer, how many times it is asked for, and how long until it is tried anew after all of them.
const WAIT: i64 = 4;
const TRIES: i64 = 3;
const REST: i64 = 60;

/// What is known of the price of an NFT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Emeralds {
    Coming,
    Silent,
    /// The cheapest one, or nothing when nobody sells it.
    Cost(Option<i32>),
}

/// What the list of offers says of a furni in credits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Listed {
    pub price: i32,
    pub average: i32,
    pub count: i32,
}

/// What is known of a furni in the list of offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InList {
    Coming,
    Silent,
    Nobody,
    Found(Listed),
}

#[derive(Default)]
struct Sought {
    name: String,
    asked: i64,
    /// How many times it was asked for since the last answer.
    tries: i64,
    answered: Option<i64>,
    /// The NFTs of the last list, which can be of other furni too: their numbers may arrive later than the list.
    offers: Vec<NftOffer>,
}

impl Sought {
    fn is_answered(&mut self, offers: Vec<NftOffer>) {
        (self.offers, self.answered, self.tries) = (offers, Some(Clock.seconds()), 0);
    }

    fn is_silent(&self) -> bool {
        self.tries >= TRIES && Clock.seconds() - self.asked >= WAIT
    }
}

#[derive(Default)]
pub struct Marketplace {
    /// By the code of the furni.
    sought: HashMap<String, Sought>,
    /// The furni that each NFT is made from, by the codes of both.
    made_from: HashMap<String, String>,
    /// What the list says of each furni in credits, by its code.
    listed: HashMap<String, Listed>,
    /// The number of each furni in this hotel, by its code: the offers of NFTs only say that one.
    numbers: HashMap<String, Number>,
    /// The number in the prices that have just arrived. The event that comes right after them says the code.
    arrived: Option<Number>,
    /// The NFTs of the list that has just arrived. The event that comes right after it says what was looked for.
    list: Option<Vec<NftOffer>>,
    last: i64,
}

impl Marketplace {
    /// A furni is on the screen: the list with its name is asked for when it is time. An NFT comes with the furni it is made from.
    pub fn look_for(&mut self, class: &FurniClass, made_from: Option<&FurniClass>) {
        if class.name.is_empty() {
            return;
        }
        let now = Clock.seconds();
        if let Some(normal) = made_from {
            self.made_from.entry(class.code.clone()).or_insert_with(|| normal.code.clone());
        }
        let sought = self.sought.entry(class.code.clone()).or_default();
        let since = now - sought.asked;
        let is_time = match sought.answered {
            Some(answered) if sought.tries == 0 => now - answered >= FRESH,
            _ if sought.tries >= TRIES => since >= REST,
            _ => sought.tries == 0 || since >= WAIT * sought.tries,
        };
        if !is_time || now - self.last < PAUSE {
            return;
        }
        sought.name.clone_from(&class.name);
        sought.asked = now;
        sought.tries = if sought.tries >= TRIES { 1 } else { sought.tries + 1 };
        self.last = now;
        // The answer has its number, which is how the list calls it.
        if is_nft(&class.code) && !self.numbers.contains_key(&class.code) {
            Market.ask_prices(&class.code);
        }
        Market.ask(&MarketSearch::named(&class.name));
    }

    /// The prices of a furni are not good any more.
    pub fn forget(&mut self, code: &str) {
        self.sought.remove(code);
        self.listed.remove(code);
    }

    #[cfg(test)]
    pub fn number(&self, code: &str) -> Option<Number> {
        self.numbers.get(code).copied()
    }

    pub fn cost_of(&self, code: &str) -> Emeralds {
        match self.sought.get(code) {
            Some(Sought { answered: Some(_), offers, .. }) => {
                Emeralds::Cost(offers.iter().filter(|offer| self.is_of(offer, code)).map(|offer| offer.price).min())
            }
            Some(sought) if sought.is_silent() => Emeralds::Silent,
            Some(_) => Emeralds::Coming,
            None => Emeralds::Cost(None),
        }
    }

    /// What the list says of a furni in credits. It is found by its code, so the ones with a similar name do not count.
    pub fn in_list(&self, code: &str) -> InList {
        if let Some(listed) = self.listed.get(code) {
            return InList::Found(*listed);
        }
        // With an NFT of the same name, one search is for both.
        let nft = || self.made_from.iter().find(|(_, normal)| *normal == code).and_then(|(nft, _)| self.sought.get(nft));
        match self.sought.get(code).or_else(nft) {
            Some(sought) if sought.answered.is_some() => InList::Nobody,
            Some(sought) if sought.is_silent() => InList::Silent,
            _ => InList::Coming,
        }
    }

    /// The prices of a furni arrive, whoever asked for them, with its number.
    pub fn number_arrives(&mut self, fields: Fields) {
        self.arrived = number_of(fields);
    }

    /// And then its code, if this plugin asked for them.
    pub fn code_arrives(&mut self, code: &str) {
        if let Some(number) = self.arrived.take() {
            self.numbers.insert(code.to_owned(), number);
        }
    }

    /// A list of offers arrives, whoever asked for it. It does not say what was looked for.
    pub fn list_arrives(&mut self, fields: Fields) {
        let offers = nft_offers(fields);
        if let Some(offers) = offers.as_ref().filter(|offers| !offers.is_empty()) {
            let is_there = |code: &String| offers.iter().any(|offer| self.is_of(offer, code));
            let codes: Vec<String> = self.sought.keys().filter(|code| is_nft(code) && is_there(code)).cloned().collect();
            for code in codes {
                self.sought.entry(code).or_default().is_answered(offers.clone());
            }
        }
        self.list = offers;
    }

    /// The same list, when this plugin asked for it: now with what was looked for and the furni in credits.
    pub fn found(&mut self, found: &MarketFound) {
        let Some(offers) = self.list.take() else { return };
        let mut codes = Vec::new();
        for (code, sought) in self.sought.iter_mut().filter(|(_, sought)| sought.name == found.search.name) {
            sought.is_answered(offers.clone());
            codes.push(code.clone());
            codes.extend(self.made_from.get(code).cloned());
        }
        for code in codes {
            // A rare with numbers can be several times in the list: the cheapest one counts, and its average is of no use.
            let same = || found.offers.iter().filter(|offer| offer.class == code);
            let is_alone = same().count() == 1;
            let count = same().map(|offer| offer.count).sum();
            match same().min_by_key(|offer| offer.price) {
                Some(offer) => {
                    let average = if is_alone { offer.average } else { 0 };
                    self.listed.insert(code, Listed { price: offer.price, average, count });
                }
                None => drop(self.listed.remove(&code)),
            }
        }
    }

    /// Whether an offer is of this NFT: by its number, by the one of the furni it is made from, or by its code.
    fn is_of(&self, offer: &NftOffer, code: &str) -> bool {
        let of_code = |code: &str| self.numbers.get(code) == Some(&offer.number);
        let is_made_from = self.made_from.get(code).is_some_and(|normal| of_code(normal));
        offer.code == code || other_code(code) == Some(&*offer.code) || of_code(code) || is_made_from
    }
}
