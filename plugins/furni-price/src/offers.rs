//! The offers of NFTs in the list of the marketplace. The plugins only get the ones in credits, so these are read from the message of
//! the hotel.

use plugins::packets::Fields;

const FLOOR: i32 = 1;
const WALL: i32 = 2;
const UNIQUE: i32 = 3;
const USABLE: i32 = 4;
const NFT: i32 = 5;
/// The furni has a number of its own, after its state.
const NUMBERED: i32 = 256;

/// The number of a kind of furni in this hotel. The floor and the wall count apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Number {
    pub on_wall: bool,
    pub id: i32,
}

/// An NFT that is for sale, with its cheapest price, in emeralds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NftOffer {
    /// The code of its product, which can be another one than the code of the furni.
    pub code: String,
    pub number: Number,
    pub price: i32,
    pub average: i32,
    pub count: i32,
}

/// Nothing when the message is not as expected.
pub fn nft_offers(mut fields: Fields) -> Option<Vec<NftOffer>> {
    let mut found = Vec::new();
    for _ in 0..fields.take::<i32>()? {
        let (_offer, _status, kind) = fields.take::<(i32, i32, i32)>()?;
        let mut nft = None;
        match kind {
            FLOOR | USABLE => {
                fields.take::<i32>()?;
                skip_state(&mut fields)?;
                if kind == USABLE {
                    fields.take::<bool>()?;
                }
            }
            WALL => drop(fields.take::<(i32, String)>()?),
            UNIQUE => drop(fields.take::<(i32, i32, i32)>()?),
            NFT => nft = Some(fields.take::<(String, i32, i32)>()?),
            _ => {}
        }
        let (price, _minutes, average, count) = fields.take::<(i32, i32, i32, i32)>()?;
        if let Some((code, id, place)) = nft {
            found.push(NftOffer { code, number: Number { on_wall: place == WALL, id }, price, average, count });
        }
    }
    Some(found)
}

/// The number of the furni in a message with its prices, which are its average, how many are for sale, the days and the price of each one.
pub fn number_of(mut fields: Fields) -> Option<Number> {
    fields.take::<(i32, i32, i32)>()?;
    for _ in 0..fields.take::<i32>()? {
        fields.take::<(i32, i32, i32)>()?;
    }
    let (place, id) = fields.take::<(i32, i32)>()?;
    Some(Number { on_wall: place == WALL, id })
}

/// Goes past the state of a furni, which is written in a way of its own for each kind.
fn skip_state(fields: &mut Fields) -> Option<()> {
    let word = fields.take::<i32>()?;
    let kind = word & 0xFF;
    match kind {
        0 => drop(fields.take::<String>()?),
        1 => drop(fields.take::<Vec<(String, String)>>()?),
        2 => drop(fields.take::<Vec<String>>()?),
        3 => drop(fields.take::<(String, i32)>()?),
        5 => drop(fields.take::<Vec<i32>>()?),
        6 => drop(fields.take::<(String, i32, i32, Vec<(i32, Vec<String>)>)>()?),
        7 => drop(fields.take::<(String, i32, i32)>()?),
        _ => {}
    }
    if kind != 6 && word & NUMBERED != 0 {
        fields.take::<(i32, i32)>()?;
    }
    Some(())
}
