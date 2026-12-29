//! What the work asks for, done with the calls of the client.

use plugins::prelude::*;

use crate::look::Place;
use crate::script::Order;

/// The number the wired have for the state of a furni, the same in every room.
const STATE: &str = "-110";
const CENTIMETERS: f32 = 100.0;

/// The whole list of the variables, and not what changed since another one.
const NOTHING_KNOWN: i32 = 0;

pub fn carry_out(order: Order) {
    let tile = |place: Place| Tile { x: place.x, y: place.y };
    match order {
        Order::OpenWired(id) => Outgoing::Open.send(id),
        Order::AskVariables => Outgoing::WiredGetAllVariablesDiffs.send(NOTHING_KNOWN),
        Order::SaveWired(kind, settings) => settings.save(kind),
        Order::PlaceOwned { item, place } => Inventory.place_looking(item, tile(place), place.looks_to()),
        Order::PlaceLent { class, place, colour } => {
            let color = colour.map(|[red, green, blue]| Color::rgb(red, green, blue));
            let look = FurniLook { direction: Some(place.looks_to()), state: None, color };
            Inventory.place_lent_at(&class, tile(place), look);
        }
        // `Furniture.move_to` leaves out what the client would not let the player do by hand.
        Order::Move { id, place } => Outgoing::MoveObject.send((id, place.x, place.y, place.direction)),
        Order::Raise { id, centimeters } => Furniture.set_stack_height(id.into(), centimeters as f32 / CENTIMETERS),
        Order::Use(id) => Furniture.use_it(id.into()),
        Order::SetState { id, state } => Wired.set_value(WiredOwner::Furni(id.into()), STATE, state),
        Order::Paint { id, colour: [red, green, blue] } => Furniture.recolor(id.into(), Color::rgb(red, green, blue)),
        Order::SetBackground { id, values } => {
            let values: Vec<String> = values.into_iter().flat_map(|(key, value)| [key, value]).collect();
            Outgoing::SetObjectData.send((id, values));
        }
    }
}
