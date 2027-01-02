use one_world::arms::Arms;
use one_world::hook::hook_guns::Arm;
use one_world::looks::{Kept, Saved};
use one_world::wire::Clothes;

#[test]
fn what_is_kept_comes_back_whole_or_not_at_all() {
    let wears = Clothes {
        items: vec![[1, 0xFFFF_FFFF], [2, 3]],
        marks: vec![[4, 5, 6]],
    };
    let own = Clothes {
        items: vec![[7, 8]],
        marks: Vec::new(),
    };
    let mut saved = Saved {
        place: Some([-1200.5, 34.25, 8.0]),
        ..Saved::default()
    };
    saved.who.insert(
        9,
        Kept {
            wears,
            own,
            guise: Some((
                0xFEDC_BA98_7654_3210,
                Clothes {
                    items: vec![[3, 4]],
                    marks: Vec::new(),
                },
            )),
            cash: Some(1250),
            arms: Some(Arms {
                guns: vec![
                    Arm {
                        kind: 5,
                        parts: vec![6, 7],
                    },
                    Arm {
                        kind: 0xA0,
                        parts: Vec::new(),
                    },
                ],
                bullets: vec![[8, 120]],
            }),
        },
    );
    let text = saved.text();
    assert_eq!(Saved::read(&text), Some(saved));
    assert_eq!(Saved::read(&text[..text.len() - 5]), None, "cut off");
    assert_eq!(Saved::read(""), None);
    assert_eq!(
        Saved::read("one world me 1\nplace NaN 0 0\nend\n")
            .unwrap()
            .place,
        None
    );
}
