use plugins::prelude::*;

use crate::act::Act;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Choice)]
pub enum Goal {
    #[default]
    Pointer,
    Tile,
    Furni,
    Person,
    Words,
    Page,
}

#[saved]
pub struct Step {
    pub wait: u32,
    pub goal: Goal,
    pub act: Act,
    pub tile: Option<Tile>,
    pub furni: Option<FurniId>,
    pub name: String,
    #[default(Page::Inventory)]
    pub page: Page,
}

impl Step {
    pub fn on(target: &Target, tile: Option<Tile>, act: Act) -> Option<Self> {
        let (goal, name, furni) = match target {
            Target::Tile(_) => (Goal::Tile, String::new(), None),
            Target::Furni(furni) => (Goal::Furni, furni.class.name.clone(), Some(furni.id)),
            Target::User(user) => (Goal::Person, user.name.clone(), None),
            Target::Bot(bot) => (Goal::Person, bot.name.clone(), None),
            Target::Pet(pet) => (Goal::Person, pet.name.clone(), None),
            Target::Nothing | Target::Wall | Target::Window => return None,
        };
        let tile = if let Target::Tile(tile) = target {
            Some(*tile)
        } else {
            tile
        };
        Some(Self {
            goal,
            act,
            tile,
            furni,
            name,
            ..Self::default()
        })
    }

    /// Where it is done now, or nothing when it is not in the room any more.
    pub fn target(&self) -> Option<(Target, Option<Tile>)> {
        let target = match self.goal {
            Goal::Tile => Target::Tile(self.tile?),
            Goal::Furni => Target::Furni(Furniture.with_id(self.furni?)?),
            Goal::Person => person(&self.name)?,
            Goal::Pointer => return Some((Pointer.target(), Pointer.tile())),
            Goal::Words | Goal::Page => return None,
        };
        Some((target, self.tile))
    }

    pub fn told(&self) -> String {
        let place = match (self.goal, self.tile) {
            (Goal::Tile, Some(tile)) => format!("{}, {}", tile.x, tile.y),
            _ => self.name.clone(),
        };
        format!("{}: {place}", Hotel.translate(self.act.label()))
    }
}

fn person(name: &str) -> Option<Target> {
    let is_named = |other: &str| other.eq_ignore_ascii_case(name);
    let bot = || {
        Room.bots()
            .into_iter()
            .find(|bot| is_named(&bot.name))
            .map(Target::Bot)
    };
    let pet = || {
        Room.pets()
            .into_iter()
            .find(|pet| is_named(&pet.name))
            .map(Target::Pet)
    };
    Users
        .named(name)
        .map(Target::User)
        .or_else(bot)
        .or_else(pet)
}

#[saved]
pub struct Macro {
    pub name: String,
    pub key: Option<Shortcut>,
    pub steps: Vec<Step>,
    #[default(1)]
    pub times: u32,
    pub is_endless: bool,
    #[default(500)]
    pub pause: u32,
}
