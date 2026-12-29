use super::*;
use pulse_native::settings::Settings;

/// The Mac's 16" laptop turned the right way down, with a taskbar below: what
/// its tests call the Dock.
const SCREEN: Area = Area {
    x: 0,
    y: 0,
    width: 1800,
    height: 1169,
};
const WORK: Area = Area {
    height: 1097,
    ..SCREEN
};
const ACROSS: (i32, i32) = (900, 80);
const UPRIGHT: (i32, i32) = (64, 700);

fn screen(name: &str, x: i32, scale: f64) -> Screen {
    Screen {
        name: name.into(),
        primary: x == 0,
        bounds: Area { x, ..SCREEN },
        work: Area { x, ..WORK },
        scale,
        bar: None,
    }
}

fn rail(change: impl Fn(&mut RailView)) -> RailView {
    let mut rail = crate::service::rail(&Settings::default());
    // At which the measures below are written.
    rail.size = 1.;
    change(&mut rail);
    rail
}

fn lay(rail: RailView, count: usize, screens: Vec<Screen>, hold: Option<Hold>) -> Laid {
    let ask = Ask::Rail {
        rail,
        count,
        screens,
        hold,
    };
    match answer(&ask) {
        Some(Answer::Rail(laid)) => laid,
        _ => panic!("nothing was laid"),
    }
}

fn at(dock: Dock, count: usize) -> Laid {
    lay(
        rail(|rail| rail.dock = dock),
        count,
        vec![screen("one", 0, 1.)],
        None,
    )
}

pub fn samples() -> (serde_json::Value, serde_json::Value) {
    (
        serde_json::to_value(at(Dock::Right, 1)).unwrap(),
        serde_json::to_value(card(Dock::Right, WORK, 9, 9.)).unwrap(),
    )
}

/// `y` counts down here, up on the Mac.
fn land(pointer: (i32, i32), rail: (i32, i32), size: (i32, i32), now: Dock, snaps: bool) -> Dock {
    let rail = Area {
        x: rail.0,
        y: rail.1,
        width: size.0,
        height: size.1,
    };
    landing(pointer, rail, WORK, now, snaps, 32)
}

// DragDockTests.acrossStaysAcrossInACorner
#[test]
fn a_rail_lying_across_stays_so_in_a_corner() {
    let end_at_the_side = land((1350, 980), (900, 940), ACROSS, Dock::Across, true);
    assert_eq!(end_at_the_side, Dock::Across);
}

// DragDockTests.acrossDocksToASideByThePointer, uprightDocksByItsEdge
#[test]
fn the_sides_go_by_the_pointer_or_by_the_rail_itself() {
    assert_eq!(
        land((1790, 600), (900, 560), ACROSS, Dock::Across, true),
        Dock::Right
    );
    assert_eq!(
        land((10, 600), (0, 560), ACROSS, Dock::Top, true),
        Dock::Left
    );
    assert_eq!(
        land((1750, 500), (1720, 150), UPRIGHT, Dock::Upright, true),
        Dock::Right
    );
}

// DragDockTests.topAndBottomUnchanged, less the line above the Dock: a rail at
// the bottom stands on the taskbar here, not beside it.
#[test]
fn the_top_and_the_bottom_go_by_the_pointer() {
    let far = (870, 300);
    let land = |y| land((900, y), far, UPRIGHT, Dock::Upright, true);
    assert_eq!(land(20), Dock::Top);
    assert_eq!(land(600), Dock::Upright);
    assert_eq!(land(1070), Dock::Bottom);
    assert_eq!(land(1160), Dock::Bottom);
}

#[test]
fn a_rail_at_the_top_or_the_bottom_is_not_let_go_by_holding_a_ring() {
    let hold = |y, rail, now| land((900, y), (450, rail), ACROSS, now, true);
    assert_eq!(hold(45, 5, Dock::Top), Dock::Top);
    assert_eq!(hold(80, 40, Dock::Top), Dock::Across);
    // Brought there, it has to reach the edge first.
    assert_eq!(hold(45, 5, Dock::Across), Dock::Across);
    assert_eq!(hold(1050, 1010, Dock::Bottom), Dock::Bottom);
    assert_eq!(hold(1000, 960, Dock::Bottom), Dock::Across);
}

// DragDockTests.snappingOff
#[test]
fn without_snapping_nothing_docks_or_turns() {
    for (pointer, from, size, now, expected) in [
        ((900, 9), (450, 0), ACROSS, Dock::Across, Dock::Across),
        ((1790, 600), (900, 560), ACROSS, Dock::Across, Dock::Across),
        (
            (900, 1159),
            (868, 400),
            UPRIGHT,
            Dock::Upright,
            Dock::Upright,
        ),
        (
            (1790, 500),
            (1736, 150),
            UPRIGHT,
            Dock::Right,
            Dock::Upright,
        ),
        ((900, 9), (450, 0), ACROSS, Dock::Top, Dock::Across),
    ] {
        assert_eq!(land(pointer, from, size, now, false), expected);
    }
}

#[test]
fn each_edge_holds_the_rail_and_opens_the_card_away_from_it() {
    let middle = |place: Area| place.x + place.width / 2;
    let left = at(Dock::Left, 3);
    assert_eq!((left.place.x, left.edge), (0, Dock::Left));
    assert_eq!(at(Dock::Right, 3).place.right(), 1800);
    let top = lay(
        rail(|rail| (rail.dock, rail.across) = (Dock::Top, 0.5)),
        3,
        vec![screen("one", 0, 1.)],
        None,
    );
    assert_eq!((top.place.y, middle(top.place)), (0, 900));
    assert!(top.lies && top.docked);
    // On the taskbar rather than under it.
    let bottom = at(Dock::Bottom, 3);
    assert_eq!((bottom.place.bottom(), bottom.edge), (1097, Dock::Bottom));

    let free = |dock, across, down| {
        let rail = rail(|rail| (rail.dock, rail.across, rail.down) = (dock, across, down));
        lay(rail, 3, vec![screen("one", 0, 1.)], None)
    };
    assert_eq!(free(Dock::Across, 0.9, 0.4).edge, Dock::Top);
    assert_eq!(free(Dock::Across, 0.9, 0.5).edge, Dock::Bottom);
    assert_eq!(free(Dock::Upright, 0.4, 0.9).edge, Dock::Left);
    let kept_off = free(Dock::Upright, 1., 0.5);
    assert_eq!(kept_off.edge, Dock::Right);
    assert_eq!(kept_off.place.right(), 1800 - 32);
    // One that lies across is not kept off the sides.
    assert_eq!(free(Dock::Across, 1., 0.5).place.right(), 1800);
}

#[test]
fn without_snapping_a_free_rail_may_cover_the_taskbar() {
    let corner = |dock| {
        let rail = rail(|rail| {
            (rail.dock, rail.across, rail.down, rail.snaps) = (dock, 1., 1., false);
        });
        let place = lay(rail, 2, vec![screen("one", 0, 1.)], None).place;
        (place.right(), place.bottom())
    };
    assert_eq!(corner(Dock::Across), (1800, 1169));
    assert_eq!(corner(Dock::Upright), (1800, 1169));
    assert_eq!(corner(Dock::Right), (1800, 1097));
}

#[test]
fn a_taskbar_that_hides_itself_can_still_be_reached() {
    let mut hiding = screen("one", 0, 1.);
    hiding.work = hiding.bounds;
    hiding.bar = Some(Dock::Bottom);
    let place = |dock| {
        let rail = rail(|rail| rail.dock = dock);
        lay(rail, 2, vec![hiding.clone()], None).place
    };
    assert_eq!(place(Dock::Bottom).bottom(), 1169 - 2);
    assert_eq!(place(Dock::Top).y, 0);
    assert_eq!(place(Dock::Right).right(), 1800);
}

// The Mac's figures, `DockLayout` at the standard size.
#[test]
fn everything_on_the_rail_has_its_measured_place() {
    let laid = |change: fn(&mut RailView)| lay(rail(change), 2, vec![screen("one", 0, 1.)], None);
    let side = laid(|_| {});
    assert_eq!((side.width, side.height), (64., 46. * 2. + 58. * 2. + 30.));
    assert_eq!(side.rings[0], Spot { x: 32., y: 64. });
    assert_eq!(side.rings[1].y, 64. + 88.);
    assert_eq!((side.figures[0].x, side.figures[0].y), (4., 46. + 42. - 1.));
    assert_eq!(side.middles[1], 46. + 88. + 29.);

    let round = laid(|rail| (rail.round, rail.label_above, rail.clock) = (true, true, true));
    assert_eq!(round.height, 54. * 2. + 63. * 2. + 30.);
    // The figure first, then the ring, further apart for the arc.
    assert_eq!(round.figures[0].y, 54. - 1.);
    assert_eq!(round.rings[0].y, 54. + 16. + 11. + 18.);
    assert_eq!((round.corner, round.flare, round.reach), (32., 32., 32.));

    // Bare across, unless figures are asked for there.
    let top = laid(|rail| rail.dock = Dock::Top);
    assert_eq!((top.width, top.height), (92. + 72. + 30., 64.));
    assert!(top.figures.is_empty());
    let top = laid(|rail| (rail.dock, rail.figures_across) = (Dock::Top, true));
    assert_eq!((top.width, top.height), (92. + 76. + 30., 58. + 20.));
    assert_eq!(top.rings[0], Spot { x: 65., y: 28. });
    assert_eq!((top.figures[0].x, top.figures[0].y), (46., 10. + 42. - 1.));

    // The arc needs more room on the ring's side only.
    let timed = laid(|rail| {
        (rail.dock, rail.figures_across, rail.clock) = (Dock::Top, true, true);
    });
    assert_eq!((timed.height, timed.rings[0].y), (63. + 30., 38.));

    let free = laid(|rail| (rail.dock, rail.figures_across) = (Dock::Across, true));
    assert_eq!((free.width, free.height), (44. + 76. + 20., 58. + 28.));
    assert_eq!((free.corner, free.flare), (43., 0.));
    let beside = laid(|rail| {
        (rail.dock, rail.figures_across, rail.figures_beside) = (Dock::Across, true, true);
    });
    assert_eq!((beside.width, beside.height), (44. + 160. + 18., 64.));
    assert!(beside.beside);
    assert_eq!(beside.rings[0], Spot { x: 40., y: 32. });
    assert_eq!(beside.figures[0].x, 22. + 42.);
    // Beside the rings only where there is no edge.
    let docked = laid(|rail| {
        (rail.dock, rail.figures_across, rail.figures_beside) = (Dock::Bottom, true, true);
    });
    assert!(!docked.beside);
}

/// Otherwise the text on it, which is drawn for whole pixels, would be blurred.
#[test]
fn every_size_is_a_whole_number_of_pixels_across() {
    for (size, across) in [("small", 46), ("standard", 52), ("large", 64)] {
        let mut settings = Settings::default();
        settings.look.size = Some(size.into());
        let rail = crate::service::rail(&settings);
        let laid = lay(rail, 3, vec![screen("one", 0, 1.)], None);
        assert_eq!(laid.place.width, across, "{size}");
        assert!((64. * laid.scale - f64::from(across)).abs() < 1e-9);
    }
}

#[test]
fn rings_move_together_before_any_is_left_out() {
    let mut low = screen("one", 0, 1.);
    low.work.height = 600;
    let on = |count| lay(rail(|_| {}), count, vec![low.clone()], None);
    assert_eq!(on(5).step, 88.);
    let close = on(7);
    assert_eq!(close.count, 7);
    assert!(close.step < 88. && close.place.height <= 600);
    let full = on(20);
    assert_eq!(
        (full.count, full.rings.len(), full.figures.len()),
        (7, 7, 7)
    );
    assert!(full.place.height <= 600);
    assert_eq!(on(0).count, 1);
}

#[test]
fn its_own_screen_then_the_main_one() {
    let screens = || vec![screen("two", 1800, 2.), screen("one", 0, 1.)];
    let on = |name: Option<&str>| {
        lay(
            rail(|rail| rail.screen = name.map(str::to_owned)),
            2,
            screens(),
            None,
        )
    };
    assert_eq!(on(Some("two")).screen, "two");
    assert_eq!(on(Some("two")).place.right(), 3600);
    // Twice the pixels on the screen with twice the scale.
    assert_eq!(on(Some("two")).place.width, 128);
    assert_eq!(on(Some("gone")).screen, "one");
    assert_eq!(on(None).screen, "one");
    let ask = Ask::Rail {
        rail: rail(|_| {}),
        count: 1,
        screens: Vec::new(),
        hold: None,
    };
    assert!(answer(&ask).is_none());
}

fn carried(rail: RailView, x: i32, y: i32, grip: Spot) -> Laid {
    let screens = vec![screen("one", 0, 1.), screen("two", 1800, 2.)];
    lay(rail, 3, screens, Some(Hold { x, y, grip }))
}

#[test]
fn the_rail_follows_the_hand_and_the_rings_stay_under_it() {
    let docked = at(Dock::Right, 3);
    let ring = docked.rings[1];
    let free = carried(rail(|_| {}), 1200, 500, ring);
    assert_eq!(free.dock, Dock::Upright);
    // Shorter at each end, and still held by the same ring.
    assert!(free.height < docked.height);
    let grip = free.grip.unwrap();
    assert_eq!(grip, free.rings[1]);
    assert_eq!(free.place.y, 500 - grip.y as i32);
    assert_eq!(free.place.x, 1200 - 32);

    // The next step begins with what this one answered.
    let next = rail(|rail| {
        (rail.dock, rail.across, rail.down) = (free.dock, free.across, free.down);
    });
    let turned = carried(next, 900, 10, grip);
    assert_eq!((turned.dock, turned.place.y), (Dock::Top, 0));
    let middle = turned.place.x + turned.place.width / 2;
    assert!((middle - 900).abs() <= 1);
    assert_eq!(turned.down, 0.);
}

#[test]
fn it_is_held_by_the_same_place_on_a_screen_of_another_scale() {
    let grip = at(Dock::Right, 3).rings[0];
    let there = carried(rail(|_| {}), 2700, 600, grip);
    assert_eq!((there.screen.as_str(), there.scale), ("two", 2.));
    let ring = there.rings[0];
    assert_eq!(there.place.x + (ring.x * 2.) as i32, 2700);
    assert_eq!(there.place.y + (ring.y * 2.) as i32, 600);
    // Between two screens, the nearer one.
    assert_eq!(carried(rail(|_| {}), 9000, 600, grip).screen, "two");
}

fn card(edge: Dock, rail: Area, ring: i32, height: f64) -> CardPlace {
    let ask = Ask::Card(CardAsk {
        edge,
        rail,
        area: WORK,
        scale: 1.,
        ring,
        width: 280.,
        height,
        tail: 18.,
        gap: 6.,
    });
    match answer(&ask) {
        Some(Answer::Card(place)) => place,
        _ => panic!("no card"),
    }
}

#[test]
fn the_card_opens_away_from_the_edge_within_the_screen() {
    let rail = Area {
        x: 1736,
        y: 300,
        width: 64,
        height: 400,
    };
    let place = card(Dock::Right, rail, 400, 200.);
    assert_eq!(
        place.window,
        Area {
            x: 1432,
            y: 0,
            width: 298,
            height: 1097
        }
    );
    assert_eq!((place.x, place.y, place.tip), (0., 300., 400.));
    assert_eq!(
        place.reach,
        Area {
            x: 1432,
            y: 300,
            width: 304,
            height: 200
        }
    );
    // Its tail comes first on the other side.
    let left = Area { x: 0, ..rail };
    let place = card(Dock::Left, left, 20, 200.);
    assert_eq!((place.window.x, place.x), (70, 18.));
    assert_eq!((place.y, place.tip), (8., 20.));
    // Never taller than the screen.
    assert_eq!(card(Dock::Left, left, 20, 5000.).height, 1097. - 16.);
}

#[test]
fn the_card_of_a_rail_that_lies_across_opens_up_or_down() {
    let rail = Area {
        x: 500,
        y: 0,
        width: 400,
        height: 64,
    };
    let first = card(Dock::Top, rail, 560, 300.);
    assert_eq!((first.y, first.height), (18., 300.));
    assert_eq!(first.window.y, 70);
    assert_eq!(
        first.reach,
        Area {
            x: 420,
            y: 64,
            width: 280,
            height: 324
        }
    );
    assert_eq!(first.window.x + first.tip as i32, 560);
    // The window does not move from ring to ring.
    let last = card(Dock::Top, rail, 840, 100.);
    assert_eq!(last.window, first.window);
    for place in [&first, &last] {
        assert!(place.x >= 0. && place.x + 280. <= f64::from(place.window.width));
    }

    let low = Area { y: 1033, ..rail };
    let up = card(Dock::Bottom, low, 560, 300.);
    assert_eq!(up.window.bottom(), 1027);
    assert_eq!(up.y + up.height + 18., f64::from(up.window.height));
    assert_eq!(up.reach.bottom(), 1033);

    // In a corner it stays on the screen, all of it in its window.
    let corner = Area {
        x: 0,
        width: 80,
        ..rail
    };
    let place = card(Dock::Top, corner, 40, 300.);
    assert_eq!((place.reach.x, place.window.x), (8, 0));
    assert!(place.window.width >= 288);
    // And no taller than the room there is.
    let high = Area { y: 100, ..rail };
    assert_eq!(card(Dock::Bottom, high, 560, 300.).height, 94. - 18. - 8.);
}

/// As `Placement.cs` writes them.
#[test]
fn the_window_can_ask_in_json() {
    let area = serde_json::json!({"x": 0, "y": 0, "width": 1800, "height": 1000});
    let screen = serde_json::json!({
        "name": "one", "primary": true, "bounds": area, "work": area, "scale": 1.5, "bar": "left"
    });
    let mut ask = serde_json::json!({
        "what": "rail", "rail": rail(|rail| rail.alert = Some(crate::view::Tone::Spent)),
        "count": 2, "screens": [screen], "hold": null
    });
    let answered = |ask: &serde_json::Value| {
        let ask: Ask = serde_json::from_value(ask.clone()).unwrap();
        serde_json::to_value(answer(&ask)).unwrap()
    };
    assert_eq!(answered(&ask)["dock"], "right");
    ask["hold"] = serde_json::json!({"x": 900, "y": 500, "grip": {"x": 3, "y": 4.5}});
    assert_eq!(answered(&ask)["dock"], "upright");
    let card = serde_json::json!({
        "what": "card", "edge": "top", "rail": area, "area": area, "scale": 1.5, "ring": 20,
        "width": 280, "height": 90, "tail": 18, "gap": 6
    });
    assert!(answered(&card)["window"]["width"].is_number());
}

#[test]
fn utilities_follow_the_accounts_with_a_line_between() {
    let without = at(Dock::Right, 2);
    assert_eq!(
        (without.count, without.tools, without.divider),
        (2, 0, None)
    );
    let with = lay(
        rail(|rail| {
            rail.dock = Dock::Right;
            rail.tools = 3;
        }),
        2,
        vec![screen("one", 0, 1.)],
        None,
    );
    assert_eq!((with.count, with.tools), (2, 3));
    assert_eq!((with.rings.len(), with.figures.len()), (5, 5));
    assert_eq!(with.middles.len(), 5);
    // The usual gap is wide enough for the line.
    assert_eq!(with.rings[2].y - with.rings[1].y, with.step);
    let line = with.divider.unwrap();
    assert!(line.y > with.rings[1].y && line.y < with.rings[2].y);
    assert_eq!(line.x, with.width / 2.);
}

#[test]
fn a_tight_rail_makes_room_for_the_line() {
    let tight = lay(
        rail(|rail| {
            rail.tools = 2;
            rail.spacing = 0.6;
        }),
        2,
        vec![screen("one", 0, 1.)],
        None,
    );
    let ring = |index: usize| tight.rings[index].y;
    assert_eq!(ring(1) - ring(0), tight.step);
    assert_eq!(ring(2) - ring(1), tight.step + 10.);
}

#[test]
fn utilities_alone_have_no_line() {
    let alone = lay(
        rail(|rail| rail.tools = 2),
        0,
        vec![screen("one", 0, 1.)],
        None,
    );
    assert_eq!((alone.count, alone.tools, alone.divider), (0, 2, None));
    assert_eq!(alone.rings.len(), 2);
}

#[test]
fn accounts_are_left_out_before_utilities() {
    let full = lay(
        rail(|rail| rail.tools = 5),
        40,
        vec![screen("one", 0, 1.)],
        None,
    );
    assert_eq!(full.tools, 5);
    assert!(full.count < 40 && full.count > 0);
    assert_eq!(full.rings.len(), full.count + full.tools);
    assert!(f64::from(full.place.height) <= 1097.);
}
