//! Finds the marketplace among the pages of the shop, which only have a name and no word of what they are.

use std::collections::HashSet;

use plugins::prelude::*;

/// How the hotel calls the marketplace, in its language.
pub struct Words {
    title: String,
    /// The first words of the pages with what the player sells, such as "My" or "Mis".
    mine: Vec<String>,
}

impl Words {
    pub fn new(title: &str, my_offers: &[&str]) -> Self {
        Self { title: title.trim().to_lowercase(), mine: my_offers.iter().filter_map(|name| first_word(name)).collect() }
    }

    pub fn of_the_hotel() -> Self {
        let text = |key: &str| Hotel.text(key).unwrap_or_default();
        let title = Hotel.text("shop.marketplace.title").filter(|title| !title.trim().is_empty());
        let mine = [text("shop.marketplace.my.public.offers"), text("shop.marketplace.my.private.offers")];
        Self::new(title.as_deref().unwrap_or("Marketplace"), &[&mine[0], &mine[1]])
    }

    fn is_title(&self, page: &ShopPage) -> bool {
        page.name.to_lowercase().contains(&self.title)
    }

    fn is_mine(&self, page: &ShopPage) -> bool {
        first_word(&page.name).is_some_and(|word| self.mine.contains(&word))
    }
}

fn first_word(name: &str) -> Option<String> {
    name.split_whitespace().next().map(str::to_lowercase)
}

/// The page with everybody's offers: one called as the marketplace, or the first one inside of it that is not of what the player sells.
pub fn page_of_offers(pages: &[ShopPage], words: &Words) -> Option<i32> {
    // A shop has many pages, so each one is only looked at a few times.
    let folders: HashSet<i32> = pages.iter().filter_map(|page| page.parent).collect();
    let is_folder_or_end = |page: &&ShopPage| page.offers == 0 || folders.contains(&page.id);
    let titled: HashSet<i32> = pages.iter().filter(is_folder_or_end).filter(|page| words.is_title(page)).map(|page| page.id).collect();
    // The offers of the marketplace are not of the shop, which says that the page has none.
    let ends = || pages.iter().filter(|page| page.offers == 0 && !folders.contains(&page.id) && !words.is_mine(page));
    let inside = || ends().filter(|page| page.parent.is_some_and(|parent| titled.contains(&parent)));
    let is_titled = |page: &&ShopPage| titled.contains(&page.id);
    inside().find(is_titled).or_else(|| inside().next()).or_else(|| ends().find(is_titled)).map(|page| page.id)
}
