use one_world::skeleton::{Body, Bone, Source, added, metres, transfer};

type V = [f32; 3];

/// The image of each axis, as the game makes a matrix from a bone.
fn axes(q: &[f32]) -> [V; 3] {
    let [x, y, z, w] = [q[0], q[1], q[2], q[3]];
    [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y + w * z),
            2.0 * (x * z - w * y),
        ],
        [
            2.0 * (x * y - w * z),
            1.0 - 2.0 * (z * z + x * x),
            2.0 * (y * z + w * x),
        ],
        [
            2.0 * (x * z + w * y),
            2.0 * (y * z - w * x),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ]
}

/// `v` seen from the bone.
fn inside(b: &Bone, v: V) -> V {
    let d = [v[0] - b[4], v[1] - b[5], v[2] - b[6]];
    axes(b).map(|a| a[0] * d[0] + a[1] * d[1] + a[2] * d[2])
}

fn bone(q: [f32; 3], at: V, size: f32) -> Bone {
    let w = (1.0 - q.iter().map(|v| v * v).sum::<f32>()).sqrt();
    [
        q[0], q[1], q[2], w, at[0], at[1], at[2], 9.0, size, size, size, 1.0,
    ]
}

fn close(a: V, b: V) {
    assert!(
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5),
        "{a:?} {b:?}"
    );
}

#[test]
fn bones_are_matched_by_bone_not_by_slot() {
    let flat = |k: f32| [k; 12];
    let from = Source {
        pose: vec![flat(1.0), flat(2.0)],
        slots: vec![-1, 1, 0],
        base_bones: 3,
        more: 0,
    };
    let own = [flat(7.0), flat(8.0)];
    let body = Body {
        pose: &own,
        slots: &[0, -1, 1],
        parents: &[-1, 0, 0],
        base_bones: 3,
    };
    let out = transfer(&body, &from).unwrap();
    assert_eq!((out.taken, out.along, out.left), (1, 0, 1));
    assert_eq!(out.pose[0], flat(7.0));
    // Turn and position; the filler and the size stay their own.
    assert_eq!(out.pose[1][..7], [1.0; 7]);
    assert_eq!(out.pose[1][7..], [8.0; 5]);
    assert!(
        transfer(
            &Body {
                base_bones: 1,
                ..body
            },
            &from
        )
        .is_none()
    );
}

/// With the same clothes on, a shirt moves as it does in the other game; with
/// others on, it hangs on the body here.
#[test]
fn a_shirt_moves_as_over_there() {
    let at = |x: f32| bone([0.0; 3], [x, 0.0, 1.0], 1.0);
    let parents = [-1i16, 0, 1];
    let own = [at(0.0), at(0.5), at(0.6)];
    let from = |more: u32| Source {
        pose: vec![at(1.0), at(1.7), at(1.95)],
        slots: vec![0, 1, 2],
        base_bones: 1,
        more,
    };
    let body = Body {
        pose: &own,
        slots: &[0, 1, 2],
        parents: &parents,
        base_bones: 1,
    };
    let same = transfer(&body, &from(added(&parents, 1))).unwrap();
    assert_eq!((same.taken, same.along), (3, 0));
    assert_eq!([1, 2].map(|i| same.pose[i][4]), [1.7, 1.95]);
    let other = transfer(&body, &from(added(&[-1, 0, 0], 1))).unwrap();
    assert_eq!((other.taken, other.along), (1, 2));
    assert_eq!([1, 2].map(|i| other.pose[i][4]), [1.5, 1.6]);
}

/// Bones 0 and 1 are the body, 2 has no matrix, 3 is a hat's on 2 and 4 the
/// hat's brim on 3. 5 hangs on itself.
#[test]
fn clothes_keep_their_place_on_the_body() {
    let head = bone([0.2, 0.1, -0.4], [0.1, 0.2, 1.7], 1.0);
    let hat = bone([-0.3, 0.5, 0.1], [0.15, 0.1, 1.9], 1.1);
    let brim = bone([0.6, 0.0, 0.2], [0.3, 0.3, 1.8], 0.9);
    let own = [bone([0.0; 3], [0.0; 3], 1.0), head, hat, brim, hat];
    let new_head = bone([0.5, -0.3, 0.6], [-0.4, 0.6, 0.9], 1.0);
    let from = Source {
        pose: vec![new_head, own[0]],
        slots: vec![1, 0, -1],
        base_bones: 3,
        more: 0,
    };
    let slots = [0, 1, -1, 2, 3, 4];
    let body = Body {
        pose: &own,
        slots: &slots,
        parents: &[-1, 0, 1, 2, 3, 5],
        base_bones: 3,
    };
    let out = transfer(&body, &from).unwrap();
    assert_eq!((out.taken, out.along, out.left), (2, 2, 1));
    assert_eq!(out.pose[1], new_head);
    assert_eq!(out.pose[4], own[4]);
    for i in [2, 3] {
        let place = |b: &Bone| [b[4], b[5], b[6]];
        close(
            inside(&head, place(&own[i])),
            inside(&new_head, place(&out.pose[i])),
        );
        for a in 0..3 {
            let tip = |b: &Bone| std::array::from_fn(|k| b[4 + k] + axes(b)[a][k]);
            close(
                inside(&head, tip(&own[i])),
                inside(&new_head, tip(&out.pose[i])),
            );
        }
        assert_eq!(out.pose[i][8..], own[i][8..]);
    }
}

#[test]
fn places_count_the_squares() {
    let cell = f32::from_bits(((-3i16 as u16 as u32) << 16) | 2);
    assert_eq!(metres([1.5, 4.0, 9.0, cell]), [65.5, -92.0, 9.0]);
}
