use plugins::testing::Client;

use super::*;

fn client() -> Client<Macros> {
    Client::with(Macros::default())
}

const CTRL: Held = Held {
    ctrl: true,
    alt: false,
    shift: false,
};
const NONE: Held = Held {
    ctrl: false,
    alt: false,
    shift: false,
};

#[test]
fn ctrl_and_a_click_does_not_walk_and_a_click_does() {
    let mut client = client();
    let tile = Tile { x: 4, y: 7 };
    let click = client.happens(Click::new(Target::Tile(tile), Some(tile), CTRL));
    assert!(
        !click.is_cancelled(),
        "the client goes on selecting and picking up"
    );
    assert!(client.walk(tile).is_cancelled());
    assert!(!client.walk(tile).is_cancelled(), "only that step");
    client.click_tile(tile);
    assert!(!client.walk(tile).is_cancelled());
}

#[test]
fn a_ctrl_click_on_somebody_does_not_stop_a_later_step() {
    let mut client = client();
    let pip = client.is_here("Pip");
    client.happens(Click::new(Target::User(pip), None, CTRL));
    client.wait(Duration::from_secs(1));
    assert!(!client.walk((4, 7)).is_cancelled());
}

#[test]
fn the_left_button_uses_a_furni_once_even_when_clicked_twice() {
    let mut client = client();
    let lamp = client.room_has("lamp");
    client
        .open(Macros::PANEL)
        .tab("Clicks")
        .click("Left = double click");
    client.forget();
    assert!(client.click("lamp").is_cancelled());
    assert!(client.did(|| Furniture.click(lamp.id)) && client.did(|| Furniture.use_it(lamp.id)));
    assert!(
        client
            .happens(DoubleClick::new(Target::Furni(lamp), None, NONE))
            .is_cancelled()
    );
    assert!(
        !client.click_tile((3, 3)).is_cancelled(),
        "the floor is walked as usual"
    );
}

#[test]
fn the_right_button_clicks_when_it_is_asked() {
    let mut client = client();
    let tile = Tile { x: 2, y: 5 };
    let right = || RightClick::new(Target::Tile(tile), Some(tile), NONE);
    assert!(!client.happens(right()).is_cancelled());
    client
        .open(Macros::PANEL)
        .tab("Clicks")
        .click("Right = left click");
    client.forget();
    assert!(client.happens(right()).is_cancelled());
    assert!(client.did(|| Pointer.click_tile(tile)));
}

#[test]
fn the_clicks_go_on_while_something_is_placed() {
    let mut client = client();
    client.room_has("lamp");
    client
        .open(Macros::PANEL)
        .tab("Clicks")
        .click("Left = double click");
    client.when(|| Inventory.carried(), Some(Carried::Pet(1)));
    assert!(!client.click("lamp").is_cancelled());
}

#[test]
fn what_is_recorded_is_played_with_its_key_and_its_waits() {
    let mut client = client();
    let lamp = client.room_has("lamp");
    client.press(Key::F9);
    client.click_tile((4, 7));
    client.wait(Duration::from_secs(2));
    client.click("lamp");
    client.click("lamp");
    client.happens(DoubleClick::new(
        Target::Furni(lamp.clone()),
        lamp.tile,
        NONE,
    ));
    client.press(Key::F9);
    let steps = &client.plugin().macros[0].steps;
    assert_eq!(
        steps.iter().map(|step| step.act).collect::<Vec<_>>(),
        [Act::Click, Act::Click, Act::Use]
    );
    assert!((1900..=2100).contains(&steps[1].wait), "{}", steps[1].wait);

    client
        .open(Macros::PANEL)
        .row("Macro 1")
        .click("Choose key");
    client.press_with(Modifier::Ctrl, Key::F6);
    client.forget();
    client.press_with(Modifier::Ctrl, Key::F6);
    client.wait(Duration::from_secs(1));
    assert!(client.did(|| Pointer.click_tile((4, 7))));
    client.wait(Duration::from_secs(3));
    assert!(client.did(|| Furniture.use_it(lamp.id)));
    assert!(client.plugin().run.is_none());
}

#[test]
fn an_endless_macro_repeats_until_escape() {
    let words = Step {
        goal: Goal::Words,
        name: "hello".into(),
        ..Step::default()
    };
    let one = Macro {
        name: "Hi".into(),
        steps: vec![words],
        is_endless: true,
        pause: 1000,
        ..Macro::default()
    };
    let mut client = Client::with(Macros {
        macros: vec![one],
        ..Macros::default()
    });
    client.command("macro hi");
    client.wait(Duration::from_secs(5));
    assert!(
        client
            .done()
            .iter()
            .filter(|done| done.contains("hello"))
            .count()
            >= 4,
        "{:?}",
        client.done()
    );
    assert!(client.draws("Hi is running. Escape stops it"));
    client.press(Key::Escape);
    client.forget();
    client.wait(Duration::from_secs(5));
    assert!(client.done().iter().all(|done| !done.contains("hello")));
}

#[test]
fn a_macro_stops_when_its_furni_is_gone_or_the_room_is_left() {
    let step = Step {
        goal: Goal::Furni,
        act: Act::Use,
        furni: Some(FurniId {
            number: 999,
            on_wall: false,
        }),
        name: "Lamp".into(),
        ..Step::default()
    };
    let one = Macro {
        name: "Hi".into(),
        steps: vec![step.clone(), step],
        is_endless: true,
        ..Macro::default()
    };
    let mut client = Client::with(Macros {
        macros: vec![one],
        ..Macros::default()
    });
    client.command("macro hi");
    client.wait(Duration::from_secs(1));
    assert!(client.plugin().run.is_none());
    assert!(client.did(|| Chat.notice("The macro has stopped: Lamp is not here")));
    client.command("macro hi");
    client.enter_room("The cave");
    assert!(client.plugin().run.is_none());
}

#[test]
fn a_key_of_the_browser_is_not_taken_and_one_key_has_one_macro() {
    let mut client = client();
    client
        .open(Macros::PANEL)
        .click("New macro")
        .click("New macro");
    let mut bind = |name: &str, key| {
        client.open(Macros::PANEL).row(name).click("Choose key");
        client.press_with(Modifier::Ctrl, key);
        client.press(Key::Escape);
        client
            .plugin()
            .macros
            .iter()
            .map(|one| one.key.map(|key| key.to_string()))
            .collect::<Vec<_>>()
    };
    assert_eq!(bind("Macro 1", Key::W), [None, None]);
    assert_eq!(bind("Macro 1", Key::F6), [Some("Ctrl + F6".into()), None]);
    assert_eq!(bind("Macro 2", Key::F6), [None, Some("Ctrl + F6".into())]);
}

#[test]
fn the_click_that_leaves_a_furni_being_moved_goes_on() {
    let mut client = client();
    client.room_is_mine();
    let lamp = client.room_has("lamp");
    client
        .open(Macros::PANEL)
        .tab("Clicks")
        .click("Left = double click");
    client.when(|| Furniture.selected(), Some(lamp));
    client.happens(Click::new(Target::Window, None, NONE));
    assert!(!client.click("lamp").is_cancelled());
    assert!(client.click("lamp").is_cancelled(), "only that one");
}

#[test]
fn the_links_of_a_step_do_not_touch_the_macro_in_the_same_place() {
    let step = Step {
        goal: Goal::Tile,
        act: Act::Click,
        tile: Some(Tile { x: 5, y: 1 }),
        ..Step::default()
    };
    let one = Macro {
        name: "One".into(),
        steps: vec![step],
        ..Macro::default()
    };
    let mut client = Client::with(Macros {
        macros: vec![one],
        ..Macros::default()
    });
    client.open(Macros::PANEL).row("One").click("Edit");
    client.open(Macros::PANEL).click("Up");
    assert_eq!(client.plugin().open, Some(0), "it goes on being edited");
    client.open(Macros::PANEL).click("Remove");
    let left: Vec<_> = client
        .plugin()
        .macros
        .iter()
        .map(|one| (one.name.as_str(), one.steps.len()))
        .collect();
    assert_eq!(left, [("One", 0)]);
    client.open(Macros::PANEL).click("Delete");
    assert!(client.plugin().macros.is_empty());
}

fn quoted(story: &str) -> Vec<String> {
    story
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect()
}

#[test]
fn the_windows_are_said_in_every_language() {
    let step = |goal, act, name: &str| Step {
        goal,
        act,
        name: name.into(),
        ..Step::default()
    };
    let steps = vec![
        Step {
            tile: Some(Tile { x: 5, y: 1 }),
            ..step(Goal::Tile, Act::Click, "")
        },
        step(Goal::Furni, Act::Double, "4321"),
        step(Goal::Words, Act::Click, ""),
        step(Goal::Pointer, Act::Click, ""),
        step(Goal::Page, Act::Click, ""),
    ];
    let filled = Macros {
        macros: vec![Macro {
            name: "777".into(),
            steps,
            ..Macro::default()
        }],
        open: Some(0),
        ..Macros::default()
    };
    let binding = Macros {
        macros: filled.macros.clone(),
        binding: Some(0),
        ..Macros::default()
    };
    let mut seen = 0;
    for state in [Macros::default(), filled, binding] {
        let mut client = Client::with(state);
        for tab in ["Macros", "Clicks"] {
            client.hotel_speaks("en");
            let english = quoted(&client.open(Macros::PANEL).tab(tab).story());
            for language in ["es", "de", "fr", "it", "pt", "nl", "fi", "tr"] {
                let file = std::fs::read(format!("texts/{language}.json")).unwrap();
                let phrases = plugins::phrases::Phrases::new(plugins::phrases::read(&file).texts);
                client.hotel_speaks(language);
                let said = quoted(&client.open(Macros::PANEL).tab(&phrases.say(tab)).story());
                assert_eq!(english.len(), said.len(), "{language}");
                for (english, said) in english.iter().zip(&said) {
                    let is_same_word = phrases.say(english) == *english
                        && file
                            .windows(english.len())
                            .any(|part| part == english.as_bytes());
                    let has_words = english
                        .split(|c: char| !c.is_alphabetic())
                        .any(|word| word.chars().count() > 1);
                    assert!(
                        english != said || !has_words || is_same_word,
                        "{language} leaves {english:?} in English"
                    );
                    seen += 1;
                }
            }
        }
    }
    assert!(seen > 400, "only {seen} texts were looked at");
}

#[test]
#[should_panic = "the bottom bar has no icon"]
fn the_icon_is_hidden_at_first() {
    Client::<Macros>::with(Macros::default()).click_icon("Macros and clicks");
}

#[test]
fn the_icon_is_shown_when_it_is_asked() {
    let mut client = Client::with(Macros::default());
    client
        .open(Macros::PANEL)
        .tab("Clicks")
        .toggle("Show the icon in the bottom bar");
    assert!(client.plugin().has_icon);
    assert!(!client.is_active("Macros and clicks"));
    client
        .open(Macros::PANEL)
        .tab("Clicks")
        .toggle("Show the icon in the bottom bar");
    assert!(!client.plugin().has_icon);
}

const SHIFT: Held = Held {
    ctrl: false,
    alt: false,
    shift: true,
};

#[test]
fn a_click_without_walking_never_turns_or_picks_up() {
    let mut macros = Macros::default();
    (macros.clicks.left.shift, macros.clicks.left.ctrl) = (Act::Stay, Act::Stay);
    let mut client = Client::with(macros);
    client.room_is_mine();
    let lamp = client.room_has("lamp");
    for held in [SHIFT, CTRL] {
        client.forget();
        let click = client.happens(Click::new(Target::Furni(lamp.clone()), None, held));
        assert!(
            click.is_cancelled(),
            "or the client turns it or picks it up"
        );
        assert!(client.did(|| Furniture.click(lamp.id)));
        assert!(!client.did(|| lamp.turn()) && !client.did(|| lamp.pick_up()));
    }
}

#[test]
fn a_click_on_a_window_does_not_let_shift_turn_the_furni() {
    let mut macros = Macros::default();
    macros.clicks.left.shift = Act::Stay;
    let mut client = Client::with(macros);
    client.room_is_mine();
    let lamp = client.room_has("lamp");
    client.when(|| Furniture.selected(), Some(lamp.clone()));
    client.happens(Click::new(Target::Window, None, NONE));
    assert!(
        client
            .happens(Click::new(Target::Furni(lamp), None, SHIFT))
            .is_cancelled()
    );
}

#[test]
fn ctrl_goes_on_picking_furni_up_at_first() {
    let mut client = client();
    client.room_is_mine();
    let lamp = client.room_has("lamp");
    assert!(
        !client
            .happens(Click::new(Target::Furni(lamp), None, CTRL))
            .is_cancelled()
    );
}

#[test]
fn nothing_walks_with_shift_when_it_is_chosen_not_to() {
    let floor = Tile { x: 3, y: 3 };
    for act in [
        Act::Stay,
        Act::Still,
        Act::DoubleStay,
        Act::Use,
        Act::Nothing,
    ] {
        let mut macros = Macros::default();
        macros.clicks.left.shift = act;
        let mut client = Client::with(macros);
        let lamp = client.room_has("lamp");
        for target in [Target::Tile(floor), Target::Furni(lamp)] {
            let click = client.happens(Click::new(target, Some(floor), SHIFT));
            assert!(!client.did(|| Me.walk(floor)));
            let is_stopped = click.is_cancelled() || client.walk(floor).is_cancelled();
            assert!(is_stopped, "{act:?} walks");
        }
    }
}

#[test]
fn a_double_click_without_walking_uses_the_furni_once() {
    let mut macros = Macros::default();
    macros.clicks.left.shift = Act::DoubleStay;
    let mut client = Client::with(macros);
    let lamp = client.room_has("lamp");
    assert!(
        client
            .happens(Click::new(Target::Furni(lamp.clone()), None, SHIFT))
            .is_cancelled()
    );
    assert!(client.did(|| Furniture.click(lamp.id)) && client.did(|| Furniture.use_it(lamp.id)));
    assert!(
        client.walk((3, 3)).is_cancelled(),
        "a chair is walked to when it is clicked"
    );
    assert!(
        client
            .happens(DoubleClick::new(Target::Furni(lamp), None, SHIFT))
            .is_cancelled()
    );
}

#[test]
fn only_using_furni_walks_on_the_floor_without_a_key() {
    let mut macros = Macros::default();
    macros.clicks.left.alone = Act::Use;
    let mut client = Client::with(macros);
    assert!(!client.click_tile((3, 3)).is_cancelled());
    assert!(!client.walk((3, 3)).is_cancelled());
}

#[test]
fn people_cannot_be_touched_while_clicks_go_through_them() {
    let mut client = client();
    client
        .open(Macros::PANEL)
        .tab("Clicks")
        .toggle("Click through people");
    assert!(
        client.did(|| Things::Users.click_through()) && client.did(|| Things::Me.click_through())
    );
    client.forget();
    client
        .open(Macros::PANEL)
        .tab("Clicks")
        .toggle("Click through people");
    assert!(client.did(|| Things::Users.clean()) && client.did(|| Things::Me.clean()));
}

#[test]
fn clicks_go_through_people_from_the_start_when_it_was_saved() {
    let mut macros = Macros::default();
    macros.clicks.goes_through = true;
    let client = Client::with(macros);
    assert!(client.did(|| Things::Users.click_through()));
}

#[test]
fn the_head_stays_with_the_body_until_a_step() {
    let mut macros = Macros::default();
    macros.clicks.never_turns = true;
    let mut client = Client::with(macros);
    let me = client.me();
    let spot = |direction, pose| Spot {
        tile: Tile { x: 4, y: 5 },
        height: 0.0,
        direction,
        pose,
    };
    client.when(|| me.spot(), Some(spot(Direction::South, Pose::Stand)));
    client.wait(Duration::from_secs(1));
    assert!(client.did(|| Things::Me.pretend_direction(Direction::South)));
    client.forget();
    client.wait(Duration::from_secs(1));
    assert!(
        !client.did(|| Things::Me.clean()),
        "nothing to do while it is the same"
    );
    client.when(|| me.spot(), Some(spot(Direction::South, Pose::Walk)));
    client.happens(Moved {
        from: Tile { x: 4, y: 5 },
        to: Tile { x: 5, y: 5 },
        is_walking: true,
    });
    assert!(client.did(|| Things::Me.clean()));
    client.forget();
    client.wait(Duration::from_secs(1));
    assert!(
        !client.did(|| Things::Me.pretend_direction(Direction::South)),
        "a walk is seen as it is"
    );
    client.when(|| me.spot(), Some(spot(Direction::East, Pose::Sit)));
    client.wait(Duration::from_secs(1));
    assert!(client.did(|| Things::Me.pretend_direction(Direction::East)));
    client.forget();
    client
        .open(Macros::PANEL)
        .tab("Clicks")
        .toggle("Never turn to look");
    assert!(client.did(|| Things::Me.clean()));
}
