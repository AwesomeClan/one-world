use one_world::car::{self, Matrix, carried, moved, packed, place_of, turn_of};
use one_world::garage::{Press, Wish};
use one_world::skeleton::metres;
use std::time::{Duration, Instant};

const FLAT: Matrix = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0; 4],
];

fn same(a: &[f32], b: &[f32], by: f32) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < by)
}

/// Turns of every kind, upside down and on the side too.
fn turns() -> impl Iterator<Item = [f32; 4]> {
    (0..625).filter_map(|i| {
        let q = [i % 5, i / 5 % 5, i / 25 % 5, i / 125].map(|v| v as f32 - 2.0);
        car::normal(q)
    })
}

#[test]
fn places_and_turns_go_there_and_back() {
    for [x, y] in [
        [0.0, 0.0],
        [-1300.3, 1500.7],
        [15.99, -16.01],
        [9000.0, -9000.0],
    ] {
        let v = packed([x, y, 7.5]);
        assert!(v[0].abs() <= 16.0 && v[1].abs() <= 16.0, "{v:?}");
        assert!(same(&metres(v), &[x, y, 7.5], 0.001));
    }
    for q in turns() {
        let m = moved(&FLAT, [50.0, 60.0, 7.0], q);
        let back = turn_of(&m);
        let dot: f32 = (0..4).map(|i| q[i] * back[i]).sum();
        assert!(dot.abs() > 0.99999, "{q:?} {back:?}");
        assert!(same(&place_of(&m), &[50.0, 60.0, 7.0], 0.001));
    }
}

#[test]
fn a_quarter_to_the_left_faces_west() {
    let half = std::f32::consts::FRAC_PI_4;
    let m = moved(&FLAT, [0.0; 3], [0.0, 0.0, half.sin(), half.cos()]);
    assert!(same(&m[0][..3], &[0.0, 1.0, 0.0], 1e-6), "right is north");
    assert!(same(&m[1][..3], &[-1.0, 0.0, 0.0], 1e-6), "forward is west");
}

#[test]
fn riders_keep_their_seat() {
    let before = moved(&FLAT, [100.0, 200.0, 5.0], [0.0, 0.0, 0.0, 1.0]);
    // Half a metre left, a little forward and up.
    let rider = moved(&FLAT, [99.5, 200.3, 5.4], [0.0, 0.0, 0.0, 1.0]);
    for q in turns() {
        let after = moved(&before, [131.0, 170.0, 6.0], q);
        let sits = carried(&rider, &before, &after);
        let (seat, place) = (place_of(&sits), place_of(&after));
        let seen: Vec<f32> = (0..3)
            .map(|i| (0..3).map(|k| (seat[k] - place[k]) * after[i][k]).sum())
            .collect();
        assert!(same(&seen, &[-0.5, 0.3, 0.4], 0.001), "{seen:?}");
        for i in 0..3 {
            assert!(same(&sits[i][..3], &after[i][..3], 1e-4));
        }
    }
}

#[test]
fn a_short_press_rides_and_a_long_one_takes() {
    let start = Instant::now();
    // Held for so many milliseconds; the game's own way in ends halfway.
    let press = |long: u64| {
        let mut press = Press::default();
        let ask = |t: u64| press.step(t < 200, t < long, start + Duration::from_millis(t));
        let wishes: Vec<_> = (0..=long.min(600) / 20).map(|i| i * 20).map(ask).collect();
        wishes.into_iter().flatten().next()
    };
    assert_eq!(press(0), Some(Wish::Ride), "let go before it was seen");
    assert_eq!(press(300), Some(Wish::Ride));
    assert_eq!(press(2000), Some(Wish::Take));
    assert_eq!(Press::default().step(false, true, start), None, "no door");
}
