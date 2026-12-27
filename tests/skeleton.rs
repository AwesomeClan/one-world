use one_world::skeleton::{Body, Bone, Piece, Sewn, Skeleton, Source, follows, metres, transfer};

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
        pieces: Vec::new(),
    };
    let own = [flat(7.0), flat(8.0)];
    let body = Body {
        pose: &own,
        slots: &[0, -1, 1],
        parents: &[-1, 0, 0],
        base_bones: 3,
        pieces: &[],
        follows: &[],
        rests: &[],
        moved: false,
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
    let shirt = Piece { kind: 5, bones: 2 };
    let from = |pieces| Source {
        pose: vec![at(1.0), at(1.7), at(1.95)],
        slots: vec![0, 1, 2],
        base_bones: 1,
        pieces,
    };
    let body = Body {
        pose: &own,
        slots: &[0, 1, 2],
        parents: &parents,
        base_bones: 1,
        pieces: &[shirt],
        follows: &[0, 0],
        rests: &[],
        moved: false,
    };
    let same = transfer(&body, &from(vec![shirt])).unwrap();
    assert_eq!((same.taken, same.worn, same.along), (3, 2, 0));
    assert_eq!([1, 2].map(|i| same.pose[i][4]), [1.7, 1.95]);
    let mut stretched = from(vec![shirt]);
    stretched.pose[1][4] = 4.;
    let fixed = one_world::skeleton::render_pose(&body, &stretched).unwrap();
    assert_eq!(fixed.pose[1][4], 1.5);
    assert_eq!(fixed.pose[2][4], 1.95);
    let coat = Piece { kind: 6, bones: 2 };
    let other = transfer(&body, &from(vec![coat])).unwrap();
    assert_eq!((other.taken, other.worn, other.along), (1, 0, 2));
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
        pieces: Vec::new(),
    };
    let slots = [0, 1, -1, 2, 3, 4];
    let body = Body {
        pose: &own,
        slots: &slots,
        parents: &[-1, 0, 1, 2, 3, 5],
        base_bones: 3,
        pieces: &[],
        follows: &follows(&[], &[], &[-1, 0, 1, 2, 3, 5], 3),
        rests: &[],
        moved: false,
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

fn piece(kind: u32, bones: u16) -> Piece {
    Piece { kind, bones }
}

/// The two games put clothes on in another order, and one has a cap more: a
/// shirt still finds the shirt, and both socks find a sock each.
#[test]
fn clothes_are_matched_piece_by_piece() {
    let at = |x: f32| bone([0.0; 3], [x, 0.0, 1.0], 1.0);
    let (shirt, scarf, cap, sock) = (piece(1, 2), piece(2, 2), piece(3, 1), piece(4, 1));
    let own: Vec<Bone> = (0..8).map(|i| at(i as f32)).collect();
    let slots: Vec<i16> = (0..8).collect();
    let body = Body {
        pose: &own,
        slots: &slots,
        parents: &[-1, 0, 0, 0, 0, 0, 0, 0],
        base_bones: 1,
        pieces: &[shirt, sock, scarf, sock, cap],
        follows: &[0; 7],
        rests: &[],
        moved: false,
    };
    let from = Source {
        pose: (0..7).map(|i| at(100.0 + i as f32)).collect(),
        slots: (0..7).collect(),
        base_bones: 1,
        pieces: vec![scarf, sock, sock, shirt],
    };
    let out = transfer(&body, &from).unwrap();
    assert_eq!((out.taken, out.worn, out.along), (7, 6, 1));
    let x: Vec<f32> = out.pose.iter().map(|b| b[4]).collect();
    // The body, the shirt, a sock, the scarf, the other sock; the cap goes along.
    assert_eq!(x, [100.0, 105.0, 106.0, 103.0, 101.0, 102.0, 104.0, 107.0]);
    // The same number for something of another size is not the same piece.
    let other = Source {
        pieces: vec![scarf, sock, sock, piece(1, 1), cap],
        ..from
    };
    let out = transfer(&body, &other).unwrap();
    assert_eq!((out.taken, out.worn, out.along), (6, 5, 2));
}

const ROOT: usize = 0;
const HIPS: usize = 1;
const BACK: usize = 2;
const NECK: usize = 3;
/// Where a hand is to go: on the root, and nothing hangs on it. 4 is the hand.
const HAND_GOAL: usize = 5;
/// Upwards, forwards, in metres.
const REST: [[f32; 2]; 6] = [
    [0.0, 0.0],
    [1.0, 0.0],
    [1.4, 0.0],
    [1.6, 0.0],
    [1.0, 0.45],
    [1.37, -0.1],
];
const UP: [i16; 6] = [-1, 0, 1, 2, 2, 0];

fn sewn(name: u32, to: u32, [up, on]: [f32; 2]) -> Sewn {
    Sewn {
        name,
        to,
        place: Some([on, 0.0, up]),
    }
}

/// A shirt: its own root at the hips, the back and the hem on that. A scarf's
/// end, which the game leaves at the root. A cap, sewn to the neck.
fn worn() -> ([Sewn; 6], [Sewn; 5], Vec<i16>) {
    let body = std::array::from_fn(|i| sewn(100 + i as u32, 0, REST[i]));
    let more = [
        sewn(1, 101, [1.0, 0.0]),
        sewn(2, 0, [1.38, -0.1]),
        sewn(3, 0, [0.95, -0.12]),
        sewn(4, 0, [1.55, -0.12]),
        sewn(5, 103, [1.78, 0.0]),
    ];
    let mut parents = UP.to_vec();
    parents.extend([HIPS as i16, 6, 6, 0, NECK as i16]);
    (body, more, parents)
}

/// Seen in 0.11.0: the player leans forward, and the back of the shirt
/// and the ends of the scarf stay where they are on somebody who stands.
#[test]
fn a_shirt_bends_with_the_back() {
    let (body, more, parents) = worn();
    let on = follows(&body, &more, &parents, 6);
    let bones = [HIPS, BACK, HIPS, NECK, NECK].map(|b| b as i16);
    assert_eq!(on, bones, "the goal of the hand carries nothing");

    let put = |places: Vec<[f32; 3]>| -> Vec<Bone> {
        places.iter().map(|p| bone([0.0; 3], *p, 1.0)).collect()
    };
    let own = put(body.iter().chain(&more).filter_map(|b| b.place).collect());
    // Leans over by 60 degrees from the hips on.
    let (sin, cos) = 60f32.to_radians().sin_cos();
    let lean = |p: V| {
        let up = p[2] - 1.0;
        [p[0] * cos + up * sin, 0.0, 1.0 - p[0] * sin + up * cos]
    };
    let half = 30f32.to_radians().sin();
    let there: Vec<Bone> = (0..6)
        .map(|i| {
            let p = body[i].place.unwrap();
            match i {
                ROOT | HIPS | HAND_GOAL => bone([0.0; 3], p, 1.0),
                _ => bone([0.0, half, 0.0], lean(p), 1.0),
            }
        })
        .collect();
    let from = Source {
        pose: there,
        slots: (0..6).collect(),
        base_bones: 6,
        pieces: Vec::new(),
    };
    let slots: Vec<i16> = (0..11).collect();
    let off = |follows: &[i16]| {
        let shown = Body {
            pose: &own,
            slots: &slots,
            parents: &parents,
            base_bones: 6,
            pieces: &[],
            follows,
            rests: &[],
            moved: false,
        };
        let out = transfer(&shown, &from).unwrap();
        assert_eq!((out.taken, out.along, out.left), (6, 5, 0));
        // The back of the shirt, the end of the scarf, the cap.
        [7, 9, 10].map(|i| {
            let right = lean([own[i][4], own[i][5], own[i][6]]);
            let is = &out.pose[i][4..7];
            (0..3)
                .map(|k| (is[k] - right[k]).powi(2))
                .sum::<f32>()
                .sqrt()
        })
    };
    let now = off(&on);
    assert!(now.iter().all(|v| *v < 1e-4), "{now:?}");
    // As it was: by the bones above, which lead to the hips and the root.
    let before = off(&follows(&[], &[], &parents, 6));
    assert!(before[0] > 0.35 && before[1] > 0.5, "{before:?}");
    assert!(before[2] < 1e-4, "a cap was right before: {before:?}");
}

/// A skeleton in memory as the game has it: the body and what they wear.
struct Fake {
    all: Vec<Vec<u128>>,
}

impl Fake {
    fn room(&mut self, bytes: usize) -> *mut u8 {
        self.all.push(vec![0; bytes.div_ceil(16)]);
        self.all.last_mut().unwrap().as_mut_ptr().cast()
    }

    /// The matrix that leads from the body to a bone at rest.
    unsafe fn rests(&mut self, bones: &[Sewn]) -> *mut u8 {
        let all = self.room(bones.len() * 64);
        for (i, b) in bones.iter().enumerate() {
            // A quarter turn, so that rows and columns are not the same.
            let [x, y, z] = b.place.unwrap();
            let m: [[f32; 4]; 4] = [
                [0.0, -1.0, 0.0, 0.0],
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [-y, x, -z, 1.0],
            ];
            unsafe { all.add(i * 64).cast::<[[f32; 4]; 4]>().write(m) };
        }
        all
    }

    unsafe fn file(&mut self, bones: &[Sewn], up: &[i16]) -> *mut u8 {
        let (file, own) = (self.room(0x80), self.room(bones.len() * 0x50));
        let ups = self.room(up.len() * 2);
        unsafe {
            for (i, b) in bones.iter().enumerate() {
                own.add(i * 0x50 + 0x1C).cast::<u32>().write(b.name);
                own.add(i * 0x50 + 0x2C).cast::<u32>().write(b.to);
                own.add(i * 0x50 + 0x46).cast::<i16>().write(up[i]);
                ups.add(i * 2).cast::<i16>().write(up[i]);
            }
            file.add(0x28).cast::<*mut u8>().write(own);
            let rests = self.rests(bones);
            file.add(0x30).cast::<*mut u8>().write(rests);
            file.add(0x40).cast::<*mut u8>().write(ups);
            file.add(0x6C).cast::<u16>().write(bones.len() as u16);
        }
        file
    }

    /// Puts these on: each piece with its bones and their parents in the whole.
    unsafe fn wear(&mut self, at: *mut u8, pieces: &[(*mut u8, &[Sewn], &[i16])], from: u64) {
        let bones: Vec<Sewn> = pieces.iter().flat_map(|p| p.1).copied().collect();
        let parents: Vec<i16> = pieces.iter().flat_map(|p| p.2).copied().collect();
        unsafe {
            let rests = self.rests(&bones);
            let more = self.room(parents.len() * 2);
            more.cast::<i16>()
                .copy_from_nonoverlapping(parents.as_ptr(), parents.len());
            at.add(0x14).cast::<i32>().write(1 + pieces.len() as i32);
            for (i, p) in pieces.iter().enumerate() {
                at.add(0x20 + i * 8).cast::<*mut u8>().write(p.0);
            }
            at.add(0x198).cast::<*mut u8>().write(more);
            at.add(0x1A0).cast::<*mut u8>().write(rests);
            at.add(0x1C8).cast::<u64>().write(from);
            let all = 6 + bones.len() as i32;
            at.add(0x1D4).cast::<i32>().write(all);
            at.add(0x1D8).cast::<i32>().write(all);
        }
    }
}

#[test]
fn what_they_wear_is_read_from_the_game() {
    let (body, more, _) = worn();
    let mut game = Fake { all: Vec::new() };
    unsafe {
        let at = game.room(0x200);
        let (buffer, matrix) = (game.room(48 * 40), game.room(64));
        at.cast::<*mut u8>().write(buffer);
        at.add(8).cast::<*mut u8>().write(matrix);
        at.add(0x1D0).cast::<i32>().write(6);
        let own = game.file(&body, &UP);
        at.add(0x18).cast::<*mut u8>().write(own);
        let shirt = game.file(&more[..3], &[-1, 0, 0]);
        let scarf = game.file(&more[3..4], &[-1]);
        let cap = game.file(&more[4..], &[-1]);

        let (a, b, c) = (&more[..3], &more[3..4], &more[4..]);
        game.wear(
            at,
            &[(shirt, a, &[1, 6, 6]), (scarf, b, &[0]), (cap, c, &[3])],
            1,
        );
        let first = Skeleton::read(at).unwrap().layout();
        assert_eq!(first.parents, [-1, 0, 1, 2, 2, 0, 1, 6, 6, 0, 3]);
        assert_eq!(
            first.follows,
            [HIPS, BACK, HIPS, NECK, NECK].map(|b| b as i16)
        );
        assert_eq!(
            first.pieces.iter().map(|p| p.bones).collect::<Vec<_>>(),
            [3, 1, 1]
        );
        // Not read again while nothing changes.
        let again = Skeleton::read(at).unwrap().layout();
        assert!(std::sync::Arc::ptr_eq(&first, &again));

        // Put on the other way round, the pieces keep their numbers.
        game.wear(
            at,
            &[(cap, c, &[3]), (shirt, a, &[1, 7, 7]), (scarf, b, &[0])],
            2,
        );
        let other = Skeleton::read(at).unwrap().layout();
        let [x, y, z] = first.pieces[..] else {
            panic!("{:?}", first.pieces)
        };
        assert_eq!(other.pieces, [z, x, y]);
        assert!(x.kind != y.kind && y.kind != z.kind && x.kind != z.kind);
        assert_eq!(
            other.follows,
            [NECK, HIPS, BACK, HIPS, NECK].map(|b| b as i16)
        );

        // Files that do not make up this skeleton are left alone.
        at.add(0x14).cast::<i32>().write(3);
        let odd = Skeleton::read(at).unwrap().layout();
        assert!(odd.pieces.is_empty() && odd.follows == [3, 1, 1, 1, 0]);
        at.add(0x14).cast::<i32>().write(-1);
        assert!(Skeleton::read(at).unwrap().layout().pieces.is_empty());
    }
}
