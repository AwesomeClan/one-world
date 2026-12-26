use one_world::effect::{Act, Effect, View};
use std::time::{Duration, Instant};

fn run(near: bool, view: impl Fn(u64) -> View) -> Vec<(u64, Act)> {
    let start = Instant::now();
    let mut effect = Effect::default();
    effect.begin(7, near, start);
    let mut acts = Vec::new();
    for ms in (0..60_000).step_by(16) {
        let now = start + Duration::from_millis(ms);
        acts.extend(effect.step(view(ms), now).into_iter().map(|a| (ms, a)));
    }
    assert!(!effect.busy(), "it always ends");
    acts
}

fn at(going: bool, swept: i32, up: i32) -> View {
    View { going, swept, up }
}

#[test]
fn the_change_comes_once_whatever_the_game_does() {
    // As it should be.
    let acts = run(true, |ms| at(ms < 3000, (ms > 1000).into(), 0));
    assert_eq!(acts, [(1008, Act::Change(7))]);
    let acts = run(false, |ms| at(ms < 12_000, 0, (ms / 500) as i32));
    assert_eq!(acts, [(5008, Act::Change(7)), (5008, Act::Down)]);
    // Never started, stuck on the way, stuck after the change.
    let acts = run(true, |_| at(false, 5, 0));
    assert_eq!(acts, [(1008, Act::Change(7))]);
    for near in [true, false] {
        let acts = run(near, |_| at(true, 0, 0));
        assert_eq!(acts.len(), 2);
        assert_eq!((acts[0].1, acts[1].1), (Act::Stop, Act::Change(7)));
        let acts = run(near, |_| at(true, 1, 10));
        assert_eq!(acts.last().unwrap().1, Act::Stop);
        assert_eq!(acts.iter().filter(|a| a.1 == Act::Change(7)).count(), 1);
    }
}
