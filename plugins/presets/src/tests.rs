use plugins::testing::Client;

use super::*;

const SMALL: &str = r#"{"furni": [
    {"id": 1, "className": "lamp", "location": {"x": 0, "y": 0, "z": 0}, "rotation": 2},
    {"id": 2, "className": "chair", "location": {"x": 1, "y": 0, "z": 1.5}, "rotation": 4}], "wired": {}}"#;

/// Puts it in the room, with what the client knows of it.
fn room_has(client: &mut Client<Presets>, class: &str) -> i32 {
    let id = client.room_has(class).id;
    client.when(|| Wired.furni_values(id), Vec::<FurniValue>::new());
    id.number
}

fn client() -> Client<Presets> {
    let mut client = Client::with(Presets::default());
    for class in build::STACKING_TILES.into_iter().chain(["lamp", "chair", "wf_trg_says_something"]) {
        let known = FurniClass { code: class.into(), name: class.into(), width: 1, length: 1, ..FurniClass::default() };
        client.when(|| Furniture.class_named(class), Some(known));
    }
    client.room_is_mine();
    room_has(&mut client, "tile_stackmagic2");
    client.builders_lend("lamp");
    client
}

fn wait(client: &mut Client<Presets>, seconds: u64) {
    client.wait(Duration::from_secs(seconds));
}

/// With a preset that was left among its files.
fn with_preset() -> Client<Presets> {
    let mut client = client();
    Storage.write_bytes("Small.json", SMALL.as_bytes());
    client.restart();
    choose_row(&mut client, 0);
    wait(&mut client, 4);
    client
}

fn choose_row(client: &mut Client<Presets>, row: i32) {
    client.open(Presets::PANEL).on_canvas("presets").click_canvas((40, 10 + row * 22));
}

#[test]
fn a_file_is_only_read_when_it_is_chosen() {
    let mut client = client();
    for name in ["zebra.json", "Apple_tree.json", "Broken.json"] {
        Storage.write_bytes(name, if name == "Broken.json" { b"hello" } else { SMALL.as_bytes() });
    }
    client.restart();
    wait(&mut client, 4);
    assert!(names(&client).is_empty() && client.plugin().work.is_none(), "nothing is read at the start");
    assert_eq!(line(&client), "3 presets");
    let shown = |client: &Client<Presets>| {
        let Presets { rows, library, .. } = client.plugin();
        rows.iter().map(|row| library.name_of(row).unwrap().to_owned()).collect::<Vec<_>>()
    };
    assert_eq!(shown(&client), ["Apple tree", "Broken", "zebra"]);

    choose_row(&mut client, 2);
    assert_eq!(client.plugin().opening.as_deref(), Some("zebra"));
    client.open(Presets::PANEL).click("stop_button");
    assert!(client.plugin().work.is_none() && Storage.names().contains(&"zebra.json".to_owned()), "it can be chosen again");

    choose_row(&mut client, 2);
    wait(&mut client, 4);
    assert_eq!(names(&client), ["zebra"]);
    assert_eq!(client.plugin().chosen.as_ref().map(|chosen| chosen.name.as_str()), Some("zebra"));
    assert_eq!(shown(&client), ["Apple tree", "Broken", "zebra"], "it stays in its place");
    client.open(Presets::PANEL).write("words", "TREE");
    assert_eq!(shown(&client), ["Apple tree"]);
}

/// Picks something of the menu of the folders.
fn pick_folder(client: &mut Client<Presets>, option: &str) {
    client.open(Presets::PANEL).pick("folder_menu", option);
}

fn line(client: &Client<Presets>) -> String {
    client.plugin().line()
}

fn names(client: &Client<Presets>) -> Vec<String> {
    client.plugin().library.entries.iter().map(|entry| entry.name.clone()).collect()
}

/// The furni of the plugin appear in the room, as when the hotel puts them.
fn appears(client: &mut Client<Presets>, class: &str, tile: (i32, i32)) {
    let mut furni = client.room_has(class);
    furni.tile = Some(tile.into());
    client.happens(FurniAdded { furni });
}

#[test]
fn a_file_that_was_left_becomes_a_preset_and_stays() {
    let mut client = with_preset();
    assert_eq!(names(&client), ["Small"]);
    assert!(!Storage.names().contains(&"Small.json".to_owned()), "it is kept with the others now");
    assert!(client.plugin().chosen.is_some());
    let drawn = |client: &mut Client<Presets>, canvas: &str| {
        let figures = client.open(Presets::PANEL).on_canvas(canvas).canvas();
        format!("{figures:?}")
    };
    assert!(drawn(&mut client, "heading").contains("2 furni, 0 wired, 2 x 1 tiles"));
    assert!(drawn(&mut client, "needs").contains("0 of 1"), "there is no chair");
    assert!(drawn(&mut client, "presets").contains("1 KB"));
    client.restart();
    wait(&mut client, 4);
    assert_eq!(names(&client), ["Small"]);
}

#[test]
fn a_file_that_is_not_a_preset_stays_where_it_is() {
    let mut client = client();
    Storage.write_bytes("One.json", b"hello");
    client.restart();
    choose_row(&mut client, 0);
    wait(&mut client, 4);
    assert!(names(&client).is_empty() && Storage.names().contains(&"One.json".to_owned()));
    assert_eq!(line(&client), "\"One.json\" is not a preset.");
}

#[test]
fn a_preset_goes_to_another_folder_and_is_deleted_after_asking() {
    let mut client = with_preset();
    pick_folder(&mut client, "New folder...");
    client.open(Presets::PANEL).write("folder_name", "Games/Mazes").click("folder_done");
    assert_eq!(names(&client), ["Games/Mazes/Small"]);
    assert_eq!(client.plugin().rows.len(), 3, "its folders are open");
    pick_folder(&mut client, "No folder");
    assert_eq!(names(&client), ["Small"]);
    pick_folder(&mut client, "Games/Mazes");
    pick_folder(&mut client, "Delete this preset...");
    assert_eq!(names(&client), ["Games/Mazes/Small"], "it asks first");
    client.say_yes();
    assert!(names(&client).is_empty() && client.plugin().chosen.is_none());
}

#[test]
fn the_sides_of_the_window_take_the_place_of_one_another() {
    let mut client = with_preset();
    client.open(Presets::PANEL).click("settings_button");
    assert_eq!(client.plugin().side, Side::Settings);
    client.open(Presets::PANEL).pick("moving_menu", "100 ms").pick("tile_menu", "2 x 2").toggle("wired_checkbox");
    let settings = client.plugin().settings.clone();
    assert_eq!((settings.moving, settings.tile, settings.sets_wired), (100, Some((2, 2)), false));
    client.open(Presets::PANEL).click("usual_button");
    assert_eq!((client.plugin().settings.moving, client.plugin().settings.sets_wired), (60, true));
    client.open(Presets::PANEL).click("log_button");
    assert_eq!(client.plugin().side, Side::Log);
    client.open(Presets::PANEL).click("log_button");
    assert_eq!(client.plugin().side, Side::Preview);
}

#[test]
fn it_shows_the_preset_under_the_pointer_and_builds_it_where_you_click() {
    let mut client = with_preset();
    client.has_furni("chair");
    client.when(|| Pointer.tile(), Some(Tile { x: 4, y: 5 }));
    client.open(Presets::PANEL).click("build_button");
    wait(&mut client, 1);
    assert!(!client.is_open(Presets::PANEL));
    assert!(client.is_open(Presets::PICKER));
    assert!(client.open(Presets::PICKER).shows("Click the tile where the preset begins."));
    let ghost = |code, tile, direction, height| {
        Ghost::new(code, tile).direction(direction).height(height).opacity(65).show();
    };
    assert!(client.did(|| ghost("lamp", (4, 5), Direction::East, 0.0)));
    assert!(client.did(|| ghost("chair", (5, 5), Direction::South, 1.5)));
    assert!(client.click_tile((4, 5)).is_cancelled(), "you do not walk there");
    assert!(client.did(|| Scenery.remove_ghosts()));

    wait(&mut client, 2);
    let told = client.done().join("\n");
    assert!(told.contains("Inventory.place_lent_at(\"lamp\""), "{told}");
    assert!(told.contains("Inventory.place_looking("), "{told}");
    let piles: Vec<_> = client.done().iter().filter(|call| call.contains("place_l")).cloned().collect();
    assert_eq!(piles.len(), 2, "{piles:?}");
    appears(&mut client, "lamp", pile(&piles[0]));
    appears(&mut client, "chair", pile(&piles[1]));
    wait(&mut client, 60);
    assert!(client.plugin().work.is_none(), "it ends");
    let told = "Preset built: 2 of 2 furni. Furni that could not be moved to their place: 2.";
    assert!(client.did(|| Notifications.show(told)), "the pretend hotel moves nothing");
}

/// The tile of a call, as it is written: `Inventory.place_looking(1002, (0, 1), North)`.
fn pile(call: &str) -> (i32, i32) {
    let (x, y) = call.split_once(", (").and_then(|(_, rest)| rest.split_once(')')?.0.split_once(", ")).unwrap();
    (x.parse().unwrap(), y.parse().unwrap())
}

#[test]
fn escape_and_the_right_button_leave_everything_as_it_was() {
    let mut client = with_preset();
    client.command("ip");
    assert!(client.plugin().picking.is_some());
    client.press(Key::Escape);
    assert!(client.plugin().picking.is_none() && client.is_open(Presets::PANEL));
    assert!(!client.click_tile((4, 5)).is_cancelled() && client.plugin().work.is_none());
}

#[test]
fn an_area_is_saved_with_two_clicks() {
    let mut client = client();
    room_has(&mut client, "chair");
    client.command("ep Corner");
    client.click_tile((9, 9));
    client.click_tile((0, 0));
    wait(&mut client, 3);
    assert_eq!(names(&client), ["Corner"]);
    assert!(client.did(|| Notifications.show("The preset \"Corner\" is saved.")));
}

fn text(text: &str) -> Vec<u8> {
    [(text.len() as u16).to_be_bytes().as_slice(), text.as_bytes()].concat()
}

fn numbers(all: &[i32]) -> Vec<u8> {
    all.iter().flat_map(|number| number.to_be_bytes()).collect()
}

fn arrives(client: &mut Client<Presets>, name: Incoming, body: Vec<u8>) -> bool {
    client.happens(PacketIn::new(name, body)).is_cancelled()
}

#[test]
fn the_club_is_asked_about_once_and_everything_waits_for_it() {
    let mut client = with_preset();
    client.when(|| Hotel.text(CLUB_QUESTION), None);
    client.command("ip 4 5");
    client.wait(Duration::from_millis(200));
    let warning = |offer| [numbers(&[0, 7, offer]), text(""), numbers(&[2, 3, 0])].concat();
    assert!(arrives(&mut client, Incoming::BuildersClubPlacementWarning, warning(8)));
    assert_eq!(client.question().as_deref(), Some(CLUB_WORDS));
    client.forget();
    wait(&mut client, 20);
    assert!(client.done().is_empty(), "{:?}", client.done());
    client.say_yes();
    let placed = |offer| Outgoing::BuildersClubPlaceRoomItem.send((7, offer, String::new(), 2, 3, 0, true));
    assert!(client.did(|| placed(8)));
    assert!(arrives(&mut client, Incoming::BuildersClubPlacementWarning, warning(9)));
    assert!(client.question().is_none() && client.did(|| placed(9)));
}

#[test]
fn a_no_about_the_club_stops_the_building() {
    let mut client = with_preset();
    client.when(|| Hotel.text(CLUB_QUESTION), None);
    client.command("ip 4 5");
    client.wait(Duration::from_millis(200));
    let warning = [numbers(&[0, 7, 8]), text(""), numbers(&[2, 3, 0])].concat();
    arrives(&mut client, Incoming::BuildersClubPlacementWarning, warning.clone());
    client.say_no();
    assert!(client.plugin().work.is_none() && client.did(|| Notifications.show(STOPPED)));
    assert!(!arrives(&mut client, Incoming::BuildersClubPlacementWarning, warning), "now it is for the client");
}

/// The settings of a trigger, as the hotel sends them.
fn trigger(id: i32) -> Vec<u8> {
    [numbers(&[5, 0, 0, 0, id]), text("hello"), numbers(&[1, 3, 0, 0, 0, 6, 0])].concat()
}

#[test]
fn the_wired_of_the_room_are_read_without_opening_their_windows() {
    let mut client = client();
    let id = room_has(&mut client, "wf_trg_says_something");
    assert!(!arrives(&mut client, Incoming::WiredFurniTrigger, trigger(id)), "it is of the player");
    client.open(Presets::PANEL).write("new_name", "Wired").click("room_button");
    wait(&mut client, 1);
    assert!(client.did(|| Outgoing::Open.send(id)));
    assert!(arrives(&mut client, Incoming::WiredFurniTrigger, trigger(id)));
    wait(&mut client, 1);
    assert!(client.did(|| Outgoing::WiredGetAllVariablesDiffs.send(0)));
    let variable = [numbers(&[9]), text("915"), numbers(&[0]), text("points"), numbers(&[0, 0]), vec![0; 10]].concat();
    let variables = [numbers(&[4]), vec![1], numbers(&[0, 1]), variable].concat();
    assert!(!arrives(&mut client, Incoming::WiredAllVariablesDiffs, variables));
    wait(&mut client, 1);
    let preset = library::tests::read(&client.plugin().library, "Wired").unwrap();
    let wired = &preset.wired.triggers[0];
    assert_eq!((wired.config.as_str(), wired.options.as_slice()), ("hello", [3].as_slice()));
    assert_eq!(preset.wired.variables_map["points"], "915");
}

#[test]
fn leaving_the_room_stops_it() {
    let mut client = with_preset();
    client.command("ip 4 5");
    client.wait(Duration::from_millis(200));
    client.enter_room("The cave");
    assert!(client.plugin().work.is_none());
    assert!(client.did(|| Notifications.show("Stopped: you left the room.")));
}

#[test]
fn each_room_has_its_own_tile_to_drop_the_furni() {
    let mut client = client();
    client.open(Presets::PANEL).click("drop_button");
    client.click_tile((3, 4));
    assert!(client.open(Presets::PANEL).shows("Furni drop at 3, 4"));
    assert_eq!(line(&client), "In this room the furni of a preset drop at 3, 4.");
    client.enter_room("The cave");
    assert!(client.open(Presets::PANEL).shows("Choose where the furni drop"));
}

#[test]
fn closing_the_small_window_stops_the_choosing() {
    let mut client = with_preset();
    client.command("ip");
    wait(&mut client, 3);
    assert!(client.plugin().picking.is_some(), "it goes on while the window is open");
    client.close(Presets::PICKER);
    wait(&mut client, 3);
    assert!(client.plugin().picking.is_none() && client.is_open(Presets::PANEL));
}

#[test]
fn no_message_is_sent_faster_than_the_hotel_hears_them() {
    let mut client = client();
    let furni: Vec<_> = (0..80)
        .map(|id| format!(r#"{{"id": {}, "className": "lamp", "location": {{"x": 0, "y": 0, "z": {id}}}, "rotation": 0}}"#, id + 1))
        .collect();
    Storage.write_bytes("Tower.json", format!(r#"{{"furni": [{}], "wired": {{}}}}"#, furni.join(",")).as_bytes());
    client.restart();
    choose_row(&mut client, 0);
    wait(&mut client, 4);
    client.open(Presets::PANEL).click("settings_button").pick("placing_menu", "100 ms");
    client.forget();
    client.command("ip 4 5");
    wait(&mut client, 5);
    let sent = client.done().iter().filter(|call| call.contains("place_lent_at")).count();
    assert!((40..=78).contains(&sent), "{sent}");
}

/// Joins a folder of presets, with its folders, as the plugin keeps them: `PRESETS_FROM=… PRESETS_TO=… cargo test --release joins -- --ignored`.
#[test]
#[ignore = "it needs a folder with presets"]
fn joins_a_folder_of_presets() {
    fn all(folder: &std::path::Path, within: &str, found: &mut Vec<(String, std::path::PathBuf)>) {
        for file in std::fs::read_dir(folder).unwrap().map(|file| file.unwrap().path()) {
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            if file.is_dir() {
                all(&file, &library::within(within, &name), found);
            } else if let Some(title) = title_of(&name) {
                found.push((library::within(within, &title), file));
            }
        }
    }
    let folder = |name| std::path::PathBuf::from(std::env::var(name).unwrap());
    let (from, to) = (folder("PRESETS_FROM"), folder("PRESETS_TO"));
    let mut client = client();
    let (mut found, mut library) = (Vec::new(), Library::default());
    all(&from, "", &mut found);
    found.sort();
    client.when(|| Storage.names(), Vec::<String>::new());
    for (name, file) in &found {
        let text = String::from_utf8_lossy(&std::fs::read(file).unwrap()).into_owned();
        let length = std::fs::metadata(file).unwrap().len();
        match script::tests::finish(|hand| format::read(hand, text)) {
            Ok(preset) => assert!(library.write(&library.free_name(name), &preset, crate::pack::pack_now(&preset), length), "{name}"),
            Err(why) => println!("not joined: {name}: {why:?}"),
        }
    }
    std::fs::create_dir_all(&to).unwrap();
    let files = library.entries.iter().map(|entry| library::file_named(entry.file)).chain([library::INDEX.to_owned()]);
    let files: BTreeSet<String> = files.collect();
    let mut whole = 0;
    for name in &files {
        let bytes = Storage.read_bytes(name).unwrap();
        whole += bytes.len();
        std::fs::write(to.join(name), bytes).unwrap();
    }
    println!("{} of {} presets in {} files, {} KB", library.entries.len(), found.len(), files.len(), whole / 1_024);
}

fn long_log() -> Journal {
    let mut journal = Journal::default();
    for line in 0..720 {
        journal.add(&Note { weight: Weight::Line, text: format!("Line {line}") });
    }
    journal
}

#[test]
fn the_log_is_written_while_it_grows() {
    let client = client();
    let journal = long_log();
    assert_eq!((journal.count(), journal.before(720, 500).len(), journal.before(100, 500).len()), (720, 500, 100));
    let logs: Vec<_> = Storage.names().into_iter().filter(|name| name.starts_with("log-")).collect();
    let lines_of = |name| Storage.read_bytes(name).unwrap().iter().filter(|byte| **byte == b'\n').count();
    assert_eq!(logs.iter().map(lines_of).collect::<Vec<_>>(), [300, 300, 100], "a stop loses only the last ones");
    drop(client);
}

#[test]
fn the_log_rests_after_each_step_and_shows_only_the_last_lines() {
    drop(client());
    let mut client = Client::with(Presets { journal: long_log(), ..Presets::default() });
    client.open(Presets::PANEL).click("log_button");
    let seen = |client: &mut Client<Presets>| format!("{:?}", client.open(Presets::PANEL).on_canvas("log_lines").canvas());
    let listens = |client: &mut Client<Presets>| {
        let turn = std::panic::AssertUnwindSafe(|| _ = client.open(Presets::PANEL).on_canvas("log_lines").turn_wheel((20, 20), 1));
        std::panic::catch_unwind(turn).is_ok()
    };
    assert!(seen(&mut client).contains("Line 719"));
    assert!(listens(&mut client) && !listens(&mut client));
    assert!(!seen(&mut client).contains("Line 719"));
    wait(&mut client, 1);
    assert!(listens(&mut client));
    client.open(Presets::PANEL).on_canvas("log_lines").drag_canvas([(296, 350), (296, 200), (290, -200)]);
    let first = seen(&mut client);
    assert!(first.contains("Line 220") && !first.contains("Line 219"), "{first}");
}

#[test]
fn the_boxes_say_that_a_preset_is_being_read() {
    let seen = |client: &mut Client<Presets>, canvas: &str| format!("{:?}", client.open(Presets::PANEL).on_canvas(canvas).canvas());
    drop(client());
    let mut client = Client::with(Presets { opening: Some("Small".into()), ..Presets::default() });
    assert!(["needs", "preview"].into_iter().all(|canvas| seen(&mut client, canvas).contains("Loading...")));
    assert!(seen(&mut client, "heading").contains("Small"));
    let mut client = with_preset();
    client.open(Presets::PANEL).on_canvas("presets").click_canvas((40, 11));
    wait(&mut client, 10);
    assert!(client.plugin().opening.is_none() && client.plugin().chosen.is_some());
    assert!(["needs", "preview"].into_iter().all(|canvas| !seen(&mut client, canvas).contains("Loading...")));
}
