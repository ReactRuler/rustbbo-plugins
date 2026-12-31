//! What the NFTs cost in emeralds in the marketplace of the hotel. Its list of offers is the only place that says it, and the hotel does
//! not answer when it is searched too often: only one name at a time is looked for, and again when there was no answer.

use std::collections::{HashMap, VecDeque};

use plugins::packets::Fields;
use plugins::prelude::*;

use crate::PATIENCE;
use crate::codes::other_code;
use crate::nft::is_nft;
use crate::offers::{NftOffer, Number, nft_offers};

/// How long a price is good, in seconds.
const FRESH: i64 = 300;
/// The least time between two searches, also after one of the player.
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

#[derive(Default)]
struct Sought {
    name: String,
    asked: i64,
    /// How many times it was asked for since the last answer.
    tries: i64,
    answered: Option<i64>,
    lowest: Option<i32>,
}

#[derive(Default)]
pub struct Marketplace {
    /// By the code of the furni.
    sought: HashMap<String, Sought>,
    /// The furni that each NFT is made from, by the codes of both.
    made_from: HashMap<String, String>,
    /// What the list of offers says that each furni costs on average, by its code. It is the one that the player sees there.
    pub averages: HashMap<String, i32>,
    /// The number of each furni in this hotel, by its code: the offers of NFTs only say that one.
    numbers: HashMap<String, Number>,
    /// The furni whose prices are being asked for, in order: that message says their number.
    leaving: VecDeque<(String, i64)>,
    /// The searches that have left and have no answer yet, also the ones of the player.
    searches: VecDeque<(String, i64)>,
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
        if is_nft(&class.code) && !self.numbers.contains_key(&class.code) {
            self.prices_are_asked(&class.code);
            Market.ask_prices(&class.code);
        }
        Market.ask(&MarketSearch::named(&class.name));
    }

    /// The price of an NFT is not good any more.
    pub fn forget(&mut self, code: &str) {
        self.sought.remove(code);
    }

    pub fn cost_of(&self, code: &str) -> Emeralds {
        match self.sought.get(code) {
            Some(Sought { answered: Some(_), lowest, .. }) => Emeralds::Cost(*lowest),
            Some(sought) if sought.tries >= TRIES && Clock.seconds() - sought.asked >= WAIT => Emeralds::Silent,
            Some(_) => Emeralds::Coming,
            None => Emeralds::Cost(None),
        }
    }

    /// The prices of a furni are about to be asked for.
    pub fn prices_are_asked(&mut self, code: &str) {
        self.leaving.push_back((code.to_owned(), Clock.seconds()));
    }

    /// The question about the prices of a furni leaves with its number. It says whether the hotel does not have to answer it: for an NFT
    /// it is only made to know the number.
    pub fn number_leaves(&mut self, number: Number) -> bool {
        let now = Clock.seconds();
        self.leaving.retain(|(_, asked)| now - asked < PATIENCE);
        let Some((code, _)) = self.leaving.pop_front() else { return false };
        let is_nft = is_nft(&code);
        self.numbers.insert(code, number);
        is_nft
    }

    /// A search leaves, of this plugin or of the player.
    pub fn search_leaves(&mut self, name: String) {
        self.last = Clock.seconds();
        self.searches.push_back((name, self.last));
    }

    /// A list of offers arrives, whoever asked for it. It does not say what was looked for, so the NFTs are known by their numbers.
    pub fn list_arrives(&mut self, fields: Fields) {
        let now = Clock.seconds();
        self.searches.retain(|(_, asked)| now - asked < PATIENCE);
        // When all the searches on their way are for the same name, it is the answer to that one, also when it is empty.
        let first = self.searches.pop_front().map(|(name, _)| name);
        let name = first.filter(|first| self.searches.iter().all(|(name, _)| name == first));
        let Some(offers) = nft_offers(fields) else { return };
        let found: Vec<(String, Option<i32>)> = self
            .sought
            .iter()
            .filter_map(|(code, sought)| {
                let lowest = offers.iter().filter(|offer| self.is_of(offer, code)).map(|offer| offer.price).min();
                (lowest.is_some() || (sought.tries > 0 && name.as_ref() == Some(&sought.name))).then(|| (code.clone(), lowest))
            })
            .collect();
        for (code, lowest) in found {
            let sought = self.sought.entry(code).or_default();
            (sought.lowest, sought.answered, sought.tries) = (lowest, Some(now), 0);
        }
    }

    pub fn found(&mut self, found: &MarketFound) {
        for offer in &found.offers {
            // A rare with numbers can be several times in the list.
            if found.offers.iter().filter(|other| other.class == offer.class).count() == 1 {
                self.averages.insert(offer.class.clone(), offer.average);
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
