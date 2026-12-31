//! Finds the marketplace among the pages of the shop, which only have a name and no word of what they are.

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
    let is_folder = |page: &ShopPage| pages.iter().any(|other| other.parent == Some(page.id));
    // The offers of the marketplace are not of the shop, which says that the page has none.
    let ends: Vec<&ShopPage> = pages.iter().filter(|page| page.offers == 0 && !words.is_mine(page) && !is_folder(page)).collect();
    let is_inside = |page: &ShopPage| pages.iter().any(|folder| page.parent == Some(folder.id) && words.is_title(folder));
    let inside = || ends.iter().filter(|page| is_inside(page));
    let found = inside().find(|page| words.is_title(page)).or_else(|| inside().next()).or_else(|| ends.iter().find(|page| words.is_title(page)));
    found.map(|page| page.id)
}
