//! Finds the game in this process and takes two places in it: the function
//! every entity's bones go through on their way to the picture, and the step
//! of a frame that runs the scripts.

use crate::car::{self, Car, Lamps, Look, MOST_WHEELS, Matrix, PRESET, Slip};
use crate::cash::{Account, Change, Stack};
use crate::doors::{MOST as MOST_DOORS, Order};
use crate::effect::View;
use crate::fight::{
    Blast, Bleeding, Blood, Front, Glass, Hit, Hurt, KEPT, NOBODY, Shot, Song, Track, Verdict,
};
use crate::garage::Someone;
use crate::lights::{Held, Light};
use crate::map;
use crate::marks::{MOST_CHANGES, Mark};
use crate::skeleton::{Stance, apart, metres};
use crate::wire::{Clothes, Gun, MOST_MARKS, MOST_WORN, Thing};
use crate::world::{MOST_GOAL, MOST_STARS, Weather, World};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

// world
#[path = "hook_catch.rs"]
mod hook_catch;
#[path = "hook_click.rs"]
pub mod hook_click;
#[path = "hook_engine.rs"]
pub mod hook_engine;
#[path = "hook_fire.rs"]
pub mod hook_fire;
#[path = "hook_fit.rs"]
pub mod hook_fit;
#[path = "hook_guns.rs"]
pub mod hook_guns;
#[path = "hook_hands.rs"]
pub mod hook_hands;
#[path = "hook_keep.rs"]
pub mod hook_keep;
#[path = "hook_locks.rs"]
pub mod hook_locks;
#[path = "hook_makers.rs"]
pub mod hook_makers;
#[path = "hook_menus.rs"]
pub mod hook_menus;
#[path = "hook_noise.rs"]
pub mod hook_noise;
#[path = "hook_places.rs"]
mod hook_places;
#[path = "hook_player.rs"]
pub mod hook_player;
#[path = "hook_scenes.rs"]
pub mod hook_scenes;
#[path = "hook_screens.rs"]
pub mod hook_screens;
#[path = "hook_shapes.rs"]
pub mod hook_shapes;
#[path = "hook_stage.rs"]
pub mod hook_stage;
#[path = "hook_stuck.rs"]
pub mod hook_stuck;
#[path = "hook_tiny.rs"]
pub mod hook_tiny;
#[path = "hook_world.rs"]
pub mod hook_world;

pub const TIMESTAMP: u32 = 1_794_606_036;
const IMAGE_SIZE: u32 = 0xB06_D000;

/// `fn(drawable, flags)`: null does nothing, without flag 2 `PREPARE` comes
/// first, then `COPY`. Reached by three callers.
const HAND_OVER: usize = 0x4E3_4640;
const PREPARE: usize = 0x4E3_4670;
const COPY: usize = 0x3_4470;
/// `fn(entity id) -> bool`: the person is a player.
const IS_PLAYER: usize = 0x4E5_2860;
/// `fn(entity id) -> vehicle`: null for a person who is in none.
const VEHICLE: usize = 0x4DD_7510;

/// The step of a frame that runs the scripts: only a jump to `SCRIPTS_BODY`.
const SCRIPTS: usize = 0xB1_AE00;
const SCRIPTS_BODY: usize = 0xB1_AE10;
/// `fn(lock)` and the lock script functions hold while they work.
/// Not checked: larp puts its own `LOCK` there.
const LOCK: usize = 0x4B40;
const UNLOCK: usize = 0x4D9_DAB0;
const SCRIPT_LOCK: usize = 0xAAD_44E0;
/// Script functions, all `fn(call)`.
const SET_CLOCK_TIME: usize = 0x3CD_69A0;
const START_PLAYER_TELEPORT: usize = 0x450_9330;
const UPDATE_PLAYER_TELEPORT: usize = 0x450_AC70;
/// `fn(person, x, y, z, flags, .., .., heading)`: what a listed move of a
/// person ends in. The heading is in radians.
const PLACE: usize = 0x59B_F440;
/// What the game keeps for the poses of a thing, by its number, and which of
/// two frames is being made.
const POSES: usize = 0x4D9_FA40;
const POSE_FRAME: usize = 0x9E4_0E88;
/// Without this flag `PLACE` leaves the heading alone.
const TURN: u32 = 0x40;
/// With this flag `PLACE` does not end what they are doing.
const KEEP_TASKS: u32 = 0x10;
/// Set by the game for moves of 20 metres and more.
const FAR: u32 = 2;

/// `fn(name) -> definition`: one of the game's lasting characters, whose
/// character is at `CHARACTER_AT`, whose body in turn is at `BODY_AT`.
const DEFINITION: usize = 0x4FC_D1C0;
const CHARACTER_AT: usize = 0x180;
const BODY_AT: usize = 0x38;
/// `fn(body) -> person`: null while they are not in the world.
const PERSON_OF: usize = 0x4FD_EC90;
/// `fn(character, 1)`: has them brought into the world.
const BRING: usize = 0x16C_3F40;
/// `fn(player 0) -> name` of who is played.
const PLAYED: usize = 0x20F_4D80;
/// `fn() -> bool`: the story lets the player have the other character.
const AVAILABLE: usize = 0x43E_FC20;
/// What the script function for changing characters does: tell the rest of the
/// game with an event, then `fn(switcher, name, .., .., .., task)`. Scripts
/// mostly pass 1, 1, 0; the task is only for a script that waits.
const SWITCH: usize = 0x284_AA10;
const SWITCHER: usize = 0x550_6990;
const NEWS: usize = 0x5CC_9AC0;
const NEWS_END: usize = 0x529_F910;
const NEWS_DESK: usize = 0xAB7_F658;
/// `fn(person, out, 2)`: the 16 bytes scripts know a person by.
const HANDLE: usize = 0x2A_6520;
/// `SCRIPT_PART` finds what a thing has besides, in the list at `EXTRAS` in it.
/// Of the kind at `NAME`, the first handle is at +8.
const EXTRAS: usize = 0x10;
const NAME: usize = 0x744_5E14;
/// Where names come from. There are 1850, and the game stops itself without.
const NAMES: usize = 0x98F_84A0;
/// This many are left to the game.
const NAMES_LEFT: u32 = 300;
/// The same for what can wait: how the street looks in detail.
const NAMES_SPARE: u32 = 700;
/// Script functions, `(handle, on)`.
const SET_INVINCIBLE: usize = 0x3C1_4370;
/// They no longer react to what happens around them.
const SET_CALM: usize = 0x4BD_5CB0;
/// `CLEAR_PED_TASKS(person, no)`, `TASK_STAND_STILL(person, milliseconds)` and
/// `TASK_PERSISTENT_CHARACTER(person)`: what a main character does by itself.
const CLEAR_TASKS: usize = 0x44B_D630;
const STAND_STILL: usize = 0x44C_84E0;
const OWN_LIFE: usize = 0x44C_7850;
const HOURS: usize = 0x3CE_3130;
const MINUTES: usize = 0x3CE_3120;
const SECONDS: usize = 0x3CE_3100;
/// `fn(0) -> person`: the player.
const PLAYER: usize = 0x4B_0330;
/// `fn(handle) -> vehicle`, null when it is gone.
const VEHICLE_BY: usize = 0xD3_5050;
/// `fn(handle) -> name` of the model.
const MODEL: usize = 0xC5_1630;
/// `fn(person) -> seat`: -1 at the wheel, -3 for none.
const SEAT: usize = 0x214_6820;
/// Script functions: `(person, car, seat)`, `(thing, on)`, `(pointer to handle)`.
const SIT: usize = 0x4BF_8EA0;
/// Walks to a car and gets in: `(person, car, wait, seat, speed, how)`.
const ENTER: usize = 0x4BF_A020;
const ENTERING: usize = 0x4BF_4FC0;
const MAX_PASSENGERS: usize = 0x4A8_4370;
const FREE_SEAT: usize = 0x4A8_A720;
const SEAT_AHEAD: usize = 0x4BC_E880;
const JACKING: usize = 0x4BD_0E20;
/// `fn(who, by whom, 0)`: what somebody of the street does about a player.
const ANSWERS_THREAT: usize = 0x4BC_B330;
const ANSWERS_GREETING: usize = 0x4BC_B3E0;
const INTIMIDATED: usize = 0x4BD_0D20;
const THREATENED: usize = 0x4BD_16B0;
const BEING_JACKED: usize = 0x4BC_FCC0;
const BEING_ARRESTED: usize = 0x44C_0500;
const CUFFED: usize = 0x44C_05E0;
const STEALTH_KILLED: usize = 0x4BC_FD40;
const STUNNED: usize = 0x4BC_FDC0;
const CARRIES: usize = 0x4BC_FE40;
const FALLS: usize = 0x4BD_0500;
const RAGDOLL: usize = 0x4BD_1410;
/// Makes somebody fall by the physics, in one of a few ways and for so long.
const GO_LIMP: usize = 0x4BD_49E0;
const SHOOTS: usize = 0x4BD_1930;
const GRAPPLED: usize = 0x4BC_CDB0;
const GRAPPLES: usize = 0x4BC_CF40;
/// The other one of the two in a grip.
const GRIP_OTHER: usize = 0x4BC_C800;
const SPEAKS: usize = 0x4BF_5580;
/// What somebody does right now: codes of 32 bits, how many, and what says which
/// of them count. See `0x4E92640`.
const DOING: usize = 0x350;
/// Orders one after the other: those for nobody go into the list until it is
/// closed `(list)`, then somebody does them `(person, list)`.
const CLOSE_LIST: usize = 0x44B_D930;
const DO_LIST: usize = 0x44C_77F0;
/// Weapons a script hands out: `(person, which ones, why)`.
const ARM: usize = 0x4A8_7EA0;
/// `(person, which, on)` and `(person, which) -> on`.
const SET_FLAG: usize = 0x4BD_8670;
const GET_FLAG: usize = 0x4BC_C150;
/// There are no more of those than this.
pub const FLAGS: u16 = 0x45C;
const FREEZE: usize = 0x3C0_8A00;
/// `fn(person) -> part` that deals with vehicles, and `fn(part, how)`: out of
/// the car at once, as before someone is put into another one.
const RIDER: usize = 0x1B6_1240;
const GET_OUT: usize = 0x78_D0C0;
const AT_ONCE: u64 = 0x4_0000_0000;

/// A new car, as the script function for it does it (`0x4AB82C0`), without the
/// task a script would wait for. `fn(settings, null) -> bool` for the first two.
const CAR_PLACE_OK: usize = 0x4AB_8720;
const CAR_MODEL_OK: usize = 0x4AB_8800;
const ORDER_NEW: usize = 0x528_5AB0;
/// `fn(settings, order, script)`: 0 = no script.
const ORDER_FILL: usize = 0x4AB_8920;
/// `fn(done, failed, order, still wanted) -> number`, -1 when refused.
const ORDER_SEND: usize = 0x79_20B0;
/// What is left of an order after sending: `fn(part)`.
const ORDER_END: usize = 0x528_58A0;
const ORDER_LIST_END: usize = 0x522_4170;
const FREE: usize = 0x4D9_C130;

/// What a script does after giving something another turn (`0x3C25B40`): the
/// thing's own `fn(thing, matrix, 1, 1, 0)`, then its physics are told.
const SET_MATRIX: usize = 0x170;
const CAR_PART: usize = 0xA6_DDA0;
const CAR_PART_MOVED: usize = 0x1A5_7510;
const PHYSICS: usize = 0x50B_B780;
const PHYSICS_MOVED: usize = 0x208_0950;

/// Script functions for the effect of changing characters. The first two take a
/// pointer to what they need, the next three nothing.
const SWEEP: usize = 0x446_3300;
const SKY: usize = 0x446_2F30;
const EFFECT_STOP: usize = 0x446_4E70;
const SKY_DOWN: usize = 0x445_CC70;
const SKY_END: usize = 0x445_CB70;
/// `(from, to) -> kind`: 3 is near enough for the sweep.
const SWITCH_KIND: usize = 0x445_E100;
/// How far it is, each without anything to pass.
const EFFECT_ON: usize = 0x445_FE00;
const SWEPT: usize = 0x445_E7D0;
const SKY_UP: usize = 0x445_E820;

/// Script functions: `(character) -> model`, `(model)`, `(model) -> bool` and
/// `(pointer to handle)`.
const MODEL_OF: usize = 0x4BC_DF30;
/// The number of the name a character is shown with, and the text of a number.
const SHOWN_NAME: usize = 0x214_52E0;
const TEXT_OF: usize = 0x10F_BF80;
/// The game's characters (0x4FCD1C0) and its models (0xBF810).
const CHARACTERS: usize = 0x78B_0DC0;
const MODELS: usize = 0x76D_5C98;
const LOAD_MODEL: usize = 0x446_1060;
const MODEL_LOADED: usize = 0x446_95E0;
/// `fn(handle) -> person`, null when they are gone.
const PERSON_BY: usize = 0x526_E340;
/// Someone new, as the script function does it (`0x115B2F0`), without its task.
/// `fn(model, its number, 0) -> what the game knows of it`.
const MODEL_INFO: usize = 0xB_F810;
/// `fn(order, number of the model, matrix)`.
const PERSON_ORDER: usize = 0x9A_C2E0;
/// `fn(done, failed, still wanted, order, 1, 32 zero bytes) -> number`, or -1.
const PERSON_SEND: usize = 0xC4_FF40;
/// `fn(person, 2, 1, 1)`: they are to be seen. What keeps the game from clearing
/// them away is what they were made for, see `A_SCRIPTS`.
const KEEP: usize = 0xB1_9CC0;

/// The names of the two main characters, as the game's numbers.
pub const JASON: u32 = 0x072B_3FF4;
pub const LUCIA: u32 = 0xD058_819F;

/// The other main character, `None` for anyone else.
pub fn other_than(name: u32) -> Option<u32> {
    match name {
        JASON => Some(LUCIA),
        LUCIA => Some(JASON),
        _ => None,
    }
}

/// What a car was made to look like, by its id.
const LOOK_OF: usize = 0x4A_90C0;
/// The part of a car that knows its present look.
const PAINT_OF: usize = 0x4E6_8150;
/// Script functions: another ready-made look for a car, a new list of clothes, all
/// that someone wears into a list, the end of a list.
const PAINT: usize = 0x4A7_E950;
const NEW_LIST: usize = 0x3E8_F4A0;
const COPY_WORN: usize = 0x3E8_3710;
const END_LIST: usize = 0x3E8_EE50;
/// What is in a list of clothes, and adding to it.
const LIST: usize = 0x277_2490;
const ADD_WORN: usize = 0x1D8_E120;
const ADD_MARKS: usize = 0x277_5100;
/// Script function: what someone has in one of the places for things.
const HELD: usize = 0x3C0_98B0;
/// An object by its handle.
const OBJECT_BY: usize = 0x133_BBD0;
/// An order for an object, sending it, and finding the room it stands in.
const OBJECT_ORDER: usize = 0x86_E840;
const OBJECT_SEND: usize = 0x127_6FA0;
const OBJECT_ROOM: usize = 0x509_CE30;
/// `fn(wish, script, done, failed) -> number`: a weapon or another item that
/// lies in the world for whoever takes it, -1 for none.
const WORLD_ITEM: usize = 0x4AB_7600;
/// `fn(object, 5)`: it stays until it is taken away.
const KEEP_OBJECT: usize = 0x121_5FE0;
/// `fn(thing) -> task` of one that somebody can pick up; the task has a pointer
/// to the way it is carried, which has its name.
const CARRY_TASK: usize = 0xB0_7760;
const CARRY_WAY: usize = 0x150;
/// Script functions: get a way to carry (`way, thing`), whether it is there,
/// make something fit to be picked up, let go of it, and what someone carries.
const CARRY_ASK: usize = 0x44C_22E0;
const CARRY_READY: usize = 0x44B_F900;
const CARRIABLE: usize = 0x44C_45B0;
const LET_GO: usize = 0x4BC_9330;
const CARRIED: usize = 0x4BC_AD20;
/// Script functions for objects.
const COLLISION: usize = 0x3C1_34D0;
/// `SET_ENTITY_VELOCITY(thing, speed)`.
const SET_VELOCITY: usize = 0x3C1_4F10;
/// Makes a list ready to be worn, and puts it on someone.
const BUILD: usize = 0x277_3C10;
const WEAR: usize = 0x277_82F0;

/// `fn(from, to, part)`: writes the present weather there.
const WEATHER: usize = 0x3EA_F0F0;
/// How many kinds of weather are loaded, and which two are on now.
const WEATHERS: usize = 0xAB4_5E80;
const WEATHER_NOW: usize = 0xAB4_6190;
/// Script functions: `(from, to, part, hold)` and `(hold)`. While it is held the
/// game changes nothing about it.
const SET_WEATHER: usize = 0x3E9_2010;
const HOLD_WEATHER: usize = 0x3E9_1FC0;
/// What those two end in, only to know the build by.
const WEATHER_STORE: usize = 0x237_0DB0;
const WEATHER_NUMBER: usize = 0x1CD_5210;
/// Script function for how fast time runs, what it ends in, and where that
/// keeps what the scripts asked for.
const SET_PACE: usize = 0x3E9_1720;
const PACE_STORE: usize = 0x3E9_57B0;
const PACE: usize = 0x6DD_88F4;
/// `fn() -> goal`: the goal on the screen. Its words, the milliseconds left (less
/// than none: until taken away) and whether it is shown.
const GOAL: usize = 0x26_BB00;
const GOAL_WORDS: usize = 0x130;
const GOAL_SHOWN: usize = 0x535;
/// `fn(goal, words)`, `fn(goal, milliseconds)` and `fn(goal)`.
const SHOW_GOAL: usize = 0x150_4870;
const KEEP_GOAL: usize = 0x150_3450;
const HIDE_GOAL: usize = 0x1A3_09E0;

/// `fn(mission, out) -> answer`: every wish for a mission or another event goes
/// through it, from scripts and from the game itself. Below 5 there is none.
const MISSION: usize = 0x1B9_BA00;
/// Its first three instructions, which have to go elsewhere for the jump.
const MISSION_BEGIN: usize = 6;
/// What the scripts take as a plain no.
const REFUSED: u32 = 3;

/// Everything in the world, by kind: a list each.
const LISTS: usize = 0xABB_E7C0;
/// The table of a thing has the way to its skeleton here.
const SKELETON_OF: usize = 0xA8;
/// From the number of a model to what is known about it; its name is there.
const ENTITY_MODEL: usize = 0x4E9_29D0;
/// What a script that holds on to an entity has put on it.
const SCRIPT_PART: usize = 0x4E8_F430;
const SCRIPT_PART_KIND: usize = 0xAAE_383C;
/// The game's own ways to take people and cars out of the world.
const REMOVE_PERSON: usize = 0x1A2_3380;
const REMOVE_OBJECT: usize = 0x136_3EA0;
const REMOVE_CAR: usize = 0x9E_A7E0;
/// `fn(person, what they are made for)`, see `made_for`: also tells the parts of
/// them that go by that. Only for people: it asks what only a person has, and the
/// game falls over with a car.
const SET_MADE_FOR: usize = 0xCD_D5C0;
/// The same for every kind of car, which the game also counts by that.
const SET_CAR_MADE_FOR: usize = 0xCB_6F80;
/// The table of a thing has the right one of the two here; for people it is a
/// jump to theirs.
const MADE_FOR_OF: usize = 0x310;
const TO_SET_MADE_FOR: usize = 0xCD_D5B0;
/// How many the game makes by itself, for one frame each.
const FEW_PEOPLE: usize = 0x4BD_8960;
const FEW_SCENES: usize = 0x4BD_B5E0;
const FEW_WALKERS: usize = 0x4BD_BD40;
const FEW_CARS: usize = 0x4A9_2990;
const FEW_DRIVERS: usize = 0x4A9_0FD0;
const FEW_PARKED: usize = 0x4A9_08C0;

/// Works out what a hit on a person does, whoever or whatever did it, and how
/// much of its beginning has to go elsewhere for the jump. Falls, cars and
/// scripts get here one way, and bullets and fists another.
const HIT: usize = 0x172_B5C0;
const HIT_BEGIN: usize = 6;
/// Every bullet that a person or a car fires.
const SHOT: usize = 0x141_7D80;
const SHOT_BEGIN: usize = 8;
/// Every explosion.
const BLAST: usize = 0x1C5_81A0;
const BLAST_BEGIN: usize = 6;
/// Makes a hit with any weapon.
const HURT: usize = 0x14F_DAF0;
const CAR_BODY: usize = 0x4E9_8AF0;
const CONTROLS_OF: usize = 0xA3_35D0;
/// `fn(what it knows)`, every frame: asks for what is needed around a place.
const LOADS_AROUND: usize = 0x227_9E50;
const CONTROL_OFF: usize = 0x198_C8A0;
const CAR_HARM: usize = 0x4DB_7A10;
/// `fn()`: the time the game goes by, in thousandths of a second, as it is
/// without slow motion.
const REAL_TIME: usize = 0x7_08D0;
const CAR_DENTED: usize = 0x1A4_4210;
/// `fn(body)`: 17 bytes, for the car and 16 parts of it, whether it may have
/// dents now. The game gives that out in every frame to those that move by
/// themselves, up to so many; a car that was frozen from the start never has it.
const MAY_DENT: usize = 0x1B_CBF0;
/// How many dented cars there may be at once, and what counts them.
const MOST_DENTED: usize = 0x6BC_E960;
const DENTED: usize = 0xABB_F348;
/// The lock around the shapes of everything that moves: the physics hold it on
/// other threads while they work with them. `fn(lock)`, `fn(&lock)`.
const SHAPES_LOCK: usize = 0xA95_DE00;
/// The one around the parts they are made of. Who needs both takes it first.
const PARTS_LOCK: usize = 0xAAD_4568;
const SHAPES_TAKE: usize = 0xF_D6E0;
const SHAPES_FREE: usize = 0x98_CF70;
/// From the place of a hit to the bone's name.
const HIT_BONE: usize = 0x30_2820;
/// Health of a person now and at most, and whether they live.
const HEALTH: usize = 0x62_DE50;
const MOST_HEALTH: usize = 0x88_B860;
const LIFE: usize = 0x4E2_3940;
const SET_HEALTH: usize = 0x3C1_3BE0;
const REVIVE: usize = 0x4BD_5680;
/// `SET_VEHICLE_DOOR_OPEN(car, door, loose, at once)` and
/// `SET_VEHICLE_DOOR_SHUT(car, door, at once)`.
const DOOR_SWING: usize = 0x4A9_2E20;
const DOOR_CLOSE: usize = 0x4A9_2E90;
const CAN_FALL: usize = 0x4BD_83B0;
/// What scripts ask about somebody, `person` first: `IS_ENTITY_A_MISSION_ENTITY`,
/// `GET_BEST_PED_WEAPON(.., 0, 1)`, `IS_PED_ARMED(.., 4)`, a gun in the hand,
/// `IS_PED_USING_ANY_SCENARIO(.., 0)`, `IS_PED_HUMAN`,
/// `_IS_PED_IN_ANY_CONVERSATION(.., 0)` and `GET_PED_RELATIONSHIP_GROUP_HASH`.
const OF_MISSION: usize = 0x3C0_D820;
const BEST_WEAPON: usize = 0x4A8_21A0;
/// What `VI_GIVE_ITEM_TO_PED_ASYNC` does, without the task it makes for the
/// script that asks: fills in what to add, and adds it.
const ADD_REQUEST: usize = 0x192_DA80;
const ADD_ITEM: usize = 0x192_D2A0;
/// The number of no item.
const NO_ITEM: usize = 0xAB3_CD80;
const TAKE_UP: usize = 0x4A8_ECA0;
const DROPS_GUNS: usize = 0x4A8_DF90;
const ARMED: usize = 0x4A8_9230;
const IN_SCENARIO: usize = 0x445_FC30;
const IS_MALE: usize = 0x4BD_10A0;
const IS_HUMAN: usize = 0x4BD_0A10;
const IN_CONVERSATION: usize = 0x4BF_5E10;
const LIKES_AS: usize = 0x4BC_D6A0;
/// `SET_PED_RELATIONSHIP_GROUP_HASH(person, group)` and
/// `TASK_WANDER_STANDARD(person, heading, 0)`.
const SET_GROUP: usize = 0x4BD_A5D0;
const WANDER: usize = 0x44C_A780;
/// The weapon of those who have none.
const FISTS: u32 = 0x5595_784F;
/// `IS_PED_IN_COMBAT(person, with whom)`, `IS_PED_FLEEING(person)` and
/// `IS_PED_IN_MELEE_COMBAT(person)`.
const IN_COMBAT: usize = 0x3CD_46A0;
const FLEES: usize = 0x4BD_05E0;
/// `TASK_FLEE_PED(person, from whom, 5, 0)`: 5 is what most scripts give.
const FLEE: usize = 0x44C_5260;
const IN_FIST_FIGHT: usize = 0x4BD_0AF0;
/// `GET_MELEE_TARGET_FOR_PED(person)` and `TASK_COMBAT_PED(person, whom, 0, 0,
/// for how long, 0)`, which most scripts give no end.
const FIST_TARGET: usize = 0x4BC_B5B0;
/// `fn(number of a person)`: what they do and want, null without it.
const MIND: usize = 0x4DA_10F0;
const FIGHT: usize = 0x44C_4990;
/// `IS_ENTITY_TOUCHING_ENTITY(one, other)`.
const TOUCH: usize = 0x3C0_E5A0;
/// In the flags of a hit: by hand, or with something in it.
pub const BY_HAND: u64 = 2;
/// Body, engine and tank of a car, from 0 to 1.
const CAR_HEALTH: [usize; 3] = [0x4A8_6150, 0x4A8_65D0, 0x4A8_7020];
const SET_CAR_HEALTH: [usize; 3] = [0x4A9_1FD0, 0x4A9_3100, 0x4A9_4170];
const CAR_WRECKED: usize = 0x4A8_AC90;
const WRECK: usize = 0x4A8_1600;
const TYRE_FLAT: usize = 0x4A8_AAF0;
const FLATTEN: usize = 0x4A9_4C70;
const MEND_TYRE: usize = 0x4A9_4CE0;
const EXPLODE: usize = 0x3C0_4930;
const EXPLODE_AS: usize = 0x3C0_4BB0;
const FIRE: usize = 0x3E8_44A0;

/// What scripts call to put somebody or something in a place.
const PUT_HEADING: usize = 0x3C1_3640;
const PUT_HEADING_EXACT: usize = 0x3C1_35B0;
const PUT: usize = 0x3C1_3760;
const PUT_EXACT: usize = 0x3C1_36D0;
/// Scripts ask here whether one hurt the other: a person, by whom, in which
/// ways, one yes or no.
const HURT_BY: usize = 0x3C0_81B0;
/// The last thing the story does when a mission fails, and when that is
/// cleared away. Both change the screen; nobody else calls them.
const FAILED: usize = 0x446_4300;
const FAIL_OVER: usize = 0x446_4340;
/// Each part of a mission says so when it begins.
const SECTION: usize = 0x446_5BB0;
/// Every mission and event gives its name here as it starts.
const NAMED: usize = 0x446_8310;
const ON_FIRE: usize = 0x3C0_E2C0;
const START_FIRE: usize = 0x3C1_6D70;
const STOP_FIRE: usize = 0x3C1_7470;
const SHOW_GUN: usize = 0x4A9_0A10;
/// The thing that is somebody's weapon, by hand.
const GUN_OF: usize = 0x4A8_2850;
/// `(thing)` and `(thing, which)`: its paint, of those its model has.
const TINT: usize = 0x4C1_3950;
const SET_TINT: usize = 0x4C1_76F0;
/// `(person, place on the body, shown)` for a weapon carried there.
const SHOW_PLACE: usize = 0x4A9_0C90;
/// The places on the body, of `GUN_OF` too: hips and back.
pub const HOLSTERS: [u64; 4] = [2, 3, 9, 10];
/// `fn(thing's number) -> what makes it a weapon`, null for others.
const WEAPON: usize = 0x523_F870;
const STARS: usize = 0x3E8_85A0;
const SET_STARS: usize = 0x3E9_1DB0;
/// The points the stars come from, or -1 for somebody without a record.
const SCORE: usize = 0x3E8_8620;
const NO_STARS: usize = 0x3E8_3400;
const MARK_AT: usize = 0x44B_BFE0;
const MARK_ON: usize = 0x44B_C040;
const MARK_ROUND: usize = 0x44B_C1C0;
const MARK_PLAIN: usize = 0x44B_C230;
const MARK_VOLUME: usize = 0x44B_C290;
const MARK_MORE: usize = 0x44B_C2F0;
const MARK_LESS: usize = 0x44B_C550;
const MARK_STYLE: usize = 0x44B_C630;
const MARK_LABEL: usize = 0x44B_C690;
const MARK_SPRITE: usize = 0x44C_29C0;
const MARK_SCALE: usize = 0x44B_CE30;
const MARK_PLACE: usize = 0x44B_E560;
const MOVE_MARK: usize = 0x44C_28C0;
const FIND_MARK: usize = 0x154_46D0;
/// `fn(marker, &(text, its number))`: what is written at it. The game copies
/// the text.
const NAME_MARK: usize = 0xC1_B770;
const NEW_MARK: usize = 0xC1_C150;
const ALLOC: usize = 0x4F9_7130;
const DROP_MARK: usize = 0x1F_1400;
/// All markers, the two kinds of places they can have, and their number.
const MARKS: usize = 0x999_ABD0;
const POINT: usize = 0x66E_0090;
const CIRCLE: usize = 0x662_47C0;
const MARK_ID: usize = 0x140;
/// Whether a person, car or thing has a part in an animated scene.
const IN_SCENE: usize = 0x3C0_E450;
const GAME_CAM: usize = 0x3CD_4260;
const FINAL_PLACE: usize = 0x3CD_2F10;
/// `fn(thing, how much of it is seen, for this frame only) -> bool`
const UNSEEN: usize = 0x25F_65E0;
const FINAL_TURN: usize = 0x3CD_3090;
const FINAL_WIDE: usize = 0x3CD_2FD0;
const CAMERA_PLACE: usize = 0x3CD_6540;
const CAMERA_TURN: usize = 0x3CD_67E0;
const CAMERA_WIDE: usize = 0x3CD_6640;
const SHOW_CAMERAS: usize = 0x3CD_5EE0;
/// Whether a camera is in the list of those in use, and whether it is the one
/// that has the picture.
const CAMERA_ACTIVE: usize = 0x3CD_3AE0;
const CAMERA_SHOWN: usize = 0x3CD_3BA0;
const END_CAMERAS: usize = 0x8A_7790;
const MAKE_CAMERA: usize = 0x5A7_34C0;
const USE_CAMERA: usize = 0x5A7_3410;
const DROP_CAMERA: usize = 0x57F_3240;
/// Whether a file with kinds of cameras is there or on its way, and to ask for
/// one.
const CAMERAS_THERE: usize = 0x3CD_3C60;
const CAMERAS_COMING: usize = 0x3CD_3CC0;
const LOAD_CAMERAS: usize = 0x3CD_4C30;
/// `fn(name, 0) -> what the game knows of this kind of camera`, or nothing.
const CAMERA_KIND: usize = 0x11C_5EA0;
/// 1 while the game makes cameras at all.
const CAMERAS_ON: usize = 0xAB7_F998;
/// The room for cameras: how many fit is at +0xC, how many there are at +0x10.
const CAMERA_ROOM: usize = 0x9A6_31F0;
/// Who has all cameras of the scripts.
const DIRECTOR: usize = 0x99F_ECF0;
/// What scripts do with doors of buildings.
const DOOR_OPEN: usize = 0x3CD_6E50;
const DOOR_FLAGS: usize = 0x3CD_5FF0;
const DOOR_FREE: usize = 0x3CC_E120;
const DOOR_USE: usize = 0x3CD_6E00;
const DOOR_BY: usize = 0x135_EE10;
/// `fn(car) -> what plays its radio`, null when it has none.
const RADIO: usize = 0x183_B4C0;
/// Station and on or off for one car, as scripts ask for it.
const TUNE: usize = 0x4BF_73E0;
/// `fn(car, request) -> bool`: the inner half of it, for this car alone.
const TUNE_CAR: usize = 0x197_6F50;
/// `fn(all stations, name) -> station`, `fn(station) -> what it plays`, and of
/// that where it is and how long it is, in seconds; then the place set by name.
const STATIONS: usize = 0xAB5_CDF8;
const STATION_BY: usize = 0x9C_9040;
const PLAYS: usize = 0x7_4630;
const SONG_AT: usize = 0x51D_3B90;
const SONG_LONG: usize = 0x4FC_4550;
const MOVE_SONG: usize = 0x4BF_97B0;
/// The junctions that are there now: a table by their node in the road map,
/// in groups of 16 with a byte for each place in front.
const JUNCTIONS: usize = 0xA1E_78C0;
/// Milliseconds the junctions go by.
const LIGHT_CLOCK: usize = 0xA95_5174;
/// In a junction: its node, how long its round is, how far that is moved,
/// what it is held to (how, which ways, for how long, since when), and
/// whether it is in use.
const JUNCTION_NODE: usize = 0xBE0;
const JUNCTION_ROUND: usize = 0xBE4;
const JUNCTION_MOVED: usize = 0xBE8;
const JUNCTION_HELD: usize = 0xC30;
const JUNCTION_WAYS: usize = 0xC34;
const JUNCTION_HOLDS: usize = 0xC38;
const JUNCTION_SINCE: usize = 0xC3C;
const JUNCTION_USED: usize = 0xC64;
/// `fn(node) -> junction`, null when it is not in use.
const JUNCTION_BY: usize = 0x154_5C40;
/// `fn(round, moved) -> where in the round`: here for its clock.
const JUNCTION_AT: usize = 0x51E_BB90;
/// `fn(station, seconds)`: ahead, also into the next song.
const SKIP_SONG: usize = 0x243_D2D0;
/// `fn(station, request)` decides what comes next and writes it down, and
/// `fn(station) -> bool` whether that is needed now.
const PICK_SONG: usize = 0x245_DDB0;
const NEED_SONG: usize = 0x51C_C9A0;
/// `fn(2) -> where data is found`, `fn(that, name, type) -> data`.
const DATA_FROM: usize = 0x4DD_B100;
const DATA_BY: usize = 0x4E7_E0F0;
const KIND_TYPE: u32 = 0x1C;
const TRACK_TYPE: u32 = 0xF;
/// In a station: how much is lined up, where, and the lock for it.
const LINED_UP: usize = 0x14;
const LINE: usize = 0x18;
const LINE_LOCK: usize = 0x158;
/// In what is lined up: how it is doing (6 is over), what for, and its data.
const TRACK_STATE: usize = 0x54;
const TRACK_FOR: usize = 0x90;
const TRACK_KIND: usize = 0x2F0;
/// `fn(number) -> the part of a carriage`: its kind of train at +0x18, which
/// carriage it is at +0x19. The kinds are 0x48 bytes each, their names first.
const CARRIAGE: usize = 0x5E_F460;
/// `fn(vehicle) -> vehicle` for the first carriage of its train, and
/// `fn(first, how many further) -> vehicle`.
const FIRST_CARRIAGE: usize = 0x58D_AB70;
const NEXT_CARRIAGE: usize = 0x383_2900;
/// `fn(person's number) -> part` that knows what they stand on, `fn(u32) ->
/// entity` for the short handle in it, and `fn(entity) -> entity` for the last
/// one that something is fastened to, itself if to none.
const GROUND_PART: usize = 0x4E6_3D10;
const STANDS: usize = 0xB79;
const STANDS_ON: usize = 0x688;
const BY_SHORT: usize = 0x500_21B0;
const FASTENED_TO: usize = 0x4F5_15E0;
const TRAIN_KINDS: usize = 0xA4A_03D0;
const TRAIN_KINDS_COUNT: usize = 0xA4A_03D8;
/// Is there room for one, how fast it runs, and where it is.
const TRAIN_OK: usize = 0x4A8_8310;
const RUN_TRAIN: usize = 0x4A9_16D0;
const PUT_TRAIN: usize = 0x4A9_0660;
/// A new train, as `0x4AB94C0` has it made: an order for it, `fn(settings,
/// order)`, `fn(back, order, done, failed, task, number, _, _)`, and away with
/// the whole of it, `fn(first carriage)`.
const TRAIN_ORDER_NEW: usize = 0x5DA_F980;
const TRAIN_ORDER_FILL: usize = 0x4AB_97E0;
const TRAIN_ORDER_SEND: usize = 0x311_8320;
const REMOVE_TRAIN: usize = 0x311_A040;
/// Does the horn of a car sound; `fn(car, how, milliseconds)` with 0 for held
/// down, as scripts have it, and `fn(car, 0)` for the end of it.
const HORN_SOUNDS: usize = 0xFE_6E70;
const HORN: usize = 0x4AA_58D0;
const NO_HORN: usize = 0x158_B360;
/// `fn(number) -> what a person did when`: when they honked is at +0x324, in
/// the game's milliseconds. Missions look there (`0x4BD1390`).
const DONE_BY: usize = 0x4F3_AEF0;
const HONKED: usize = 0x10 + 0xC5 * 4;
const GAME_TIME: usize = 0xABB_EF40;
/// `fn(person, set of wounds, two numbers, three yes or no)`: every wound and
/// stain on a person comes from here. And all of it off again.
const BLEED: usize = 0x156_4C90;
const WASH: usize = 0x5E8_F500;
/// `fn(hit)`: the wound, the stain and the spray of blood of one hit. A bullet
/// calls it (`0x1150770`) where it goes in and out, whatever harm it does.
const SPRAY: usize = 0x108_AD20;
/// `fn(out, person, name of a bone)`: what a hit on it is known by.
const BONE_PART: usize = 0x16_A100;
/// `fn(out matrix, person, name of a bone, 0, 0)`: where it is.
const BONE_PLACE: usize = 0x5_7C80;
/// `fn(job)`: moves the clothes and the hair of one person by themselves, on
/// one of the game's own threads. What it does is in the job.
const CLOTH: usize = 0x48B_0590;
const CLOTH_OF: usize = 0x40;
/// `fn(pose, skeleton, rows, bones)`: makes the pose ready to be asked for
/// bones, with none worked out yet.
const POSE_MADE: usize = 0x508_94C0;
/// The matrix in the part of the entity that clothes belong to. That part starts
/// with its table of functions and knows the list of all parts, which starts
/// with the entity.
const WORN_MATRIX: usize = 0x60;
const PART_MATRIX: usize = 0x20;
const PART_OF: usize = 8;
const CLOTH_PART: usize = 0x633_BD40;
/// Makes it hang as at rest again: the game does that itself when somebody is
/// put somewhere else.
const HANG_ANEW: usize = 0x205;
/// `fn(pane, kind of hit, place, push, what for)`: every hit on glass, by
/// bullets, cars or scripts. Panes lie in one list; a pane that can break has
/// its shape and is not broken yet.
const GLASS: usize = 0x4BA_C770;
const PANES: usize = 0xA95_86A0;
const PANE_COUNT: usize = 0xA95_86A8;
const PANE_SIZE: usize = 0x410;
const PANE_PLACE: usize = 0x60;
const PANE_SHAPE: usize = 0x360;
const PANE_GONE: usize = 0x390;
/// `fn(number) -> the part with how marked a person looks`: one level from 0
/// to 1 that hits and time raise. And `fn(person, level)`, as scripts set it.
const LOOKS: usize = 0x4F1_2500;
const LEVEL: usize = 0x970;
const SET_LEVEL: usize = 0x5E8_ED30;
/// `fn(number) -> the part with how sweaty and how wet a person is`. The game
/// itself takes these four over when it makes the same person again.
const SKIN: usize = 0x4E7_26B0;
const WET: [usize; 4] = [0x374, 0x3A0, 0x3AC, 0x3A4];
/// What somebody said last outside of conversations, and to have them say it.
const LAST_WORDS: usize = 0x4BF_44A0;
const SAY: usize = 0x4BF_3050;
const SAYS: usize = 0x4BF_5270;
/// `fn(person and more, their voice, how)`: groans and screams all go through it.
const GROAN: usize = 0x206_8E30;
/// `(person, which kind, how much it hurt, flag)`
const JACKED: usize = 0x4BC_FCC0;
const PLAY_PAIN: usize = 0x4BF_2E40;
/// `fn(number) -> the skin of a car`, and dust and mud on it, 0 to 1.
const SKIN_OF: usize = 0x4EC_8C40;
const DIRT_AT: [usize; 2] = [0xA4, 0xBC];
const SET_DIRT: [usize; 2] = [0x4A9_2AA0, 0x4A9_06D0];
/// Makes a car like new.
const REPAIR: usize = 0x4A9_3300;
/// Windows of cars: is one whole, and take one out.
const WINDOW_WHOLE: usize = 0x4A8_ABD0;
const NO_WINDOW: usize = 0x4A8_D2D0;
/// `(car, which)`
const WINDOW_DOWN: usize = 0x4A8_DA70;
const WINDOW_UP: usize = 0x4A8_DB30;
/// `fn(car's number) -> part`: what is known of the windows, `fn(part, bone)`
/// whether one moves like a door, `fn(bone) -> name` of that, and
/// `fn(car's number, name)` what moves it.
const PANES_OF: usize = 0x4F1_BF10;
const PANE_MOVES: usize = 0x528_A800;
const PANE_NAME: usize = 0x31_E9D0;
const PANE_MOVER: usize = 0x117_56D0;
/// `fn(part)`: something about them is another now.
const PANES_NEWS: usize = 0xF9_9670;
/// Takes a door off a car, as the game does it: then nobody can use it either.
const DOOR_OFF: usize = 0x4A9_2BC0;
/// The group of parts that a bone of a thing belongs to.
const GROUP_OF: usize = 0x4E2_5CF0;
/// The doors and the wheels of a car.
const CAR_DOORS: usize = 0x4F1_BF10;
const CAR_WHEELS: usize = 0x515_D910;
/// Breaks off a wheel; the wheel itself hears of it, unlike with the next two.
const WHEEL_OFF: usize = 0x5A3_EBB0;
/// Breaks a group of parts off a thing: as a piece that falls, or just gone.
const GROUP_FALLS: usize = 0xF4_58B0;
const GROUP_GONE: usize = 0x149_A140;
/// Breaks one part off a thing.
const BREAK_PART: usize = 0x4C1_2D80;
/// `fn(body, group, health, by whom, 0, 0)`: below zero is damaged.
const WEAR_PART: usize = 0x269_0870;
/// `fn(body, how)`: something that stands still begins to move, also off its
/// base when `how` says so.
const SET_LOOSE: usize = 0x53F_8770;
/// `fn(body, by whom)`: takes a thing off its base, as a hard hit does. It is
/// no longer fixed then, counts as off, and its physics start.
const OFF_BASE: usize = 0x153_25D0;
/// Script functions: how fast something moves; push it, spin it.
/// How fast the body of something moves: `fn(its physics, out)`.
const PUSH_OF: usize = 0x4E4_0A00;
/// What stands first in something the game is still making or already taking
/// apart. It is in the game's list, but none of its functions work.
const BARE: usize = 0x66C_7160;
const PUSH: usize = 0x3C1_4F10;
const SPIN: usize = 0x3C1_2E90;
/// Script functions: how long this step of the game is, whether the ground
/// around something is there, whether two go through each other, and how well a
/// car's tyres hold (below zero: as they are).
const FRAME_TIME: usize = 0x3E8_5740;
/// `GET_ENTITY_ATTACHED_TO_CARGOBOB(car)`: it doesn't ask what kind of car it
/// is, so it has what hangs on a tow truck as well.
const ON_THE_HOOK: usize = 0x4A8_2F40;
/// What a car has to pull or lift others with, by its number.
const HOLDS: usize = 0x4E4_F2E0;
/// `fn(number, 0)`: a car lets go of what is on its hook.
const RELEASE_HOOK: usize = 0x386_7F10;
/// `fn(thing's number) -> what makes it something to pick up`, null for others.
/// Guns, food, drinks, money: everything that can be taken has it.
const PICKUP_PART: usize = 0xAD_FB80;
/// `fn(that part, person, how, why not, 0, 0) -> whether they may take it`: the
/// game asks it for the prompt too. `how` is 1 for walking there, 7 by hand.
const MAY_TAKE: usize = 0xD0_F490;
const CREATE_PICKUP: usize = 0x4C1_2CA0;
/// `fn(thing, person, 0, 0, 0) -> whether it is theirs now`: what the game does
/// at the moment a hand is on it. It asks `MAY_TAKE` with 7 itself.
const TAKE_IT: usize = 0x2F9_14A0;
/// Resource manager of the current script. May be absent after scripts run.
const SCRIPT_RESOURCES: usize = 0xA5_4D90;
const PICKUP_OBJECT: usize = 0x4C1_3B20;
/// `BLOCK_PICKUP_FROM_PLAYER_COLLECTION`: the thing, on or off.
const KEEP_FROM: usize = 0x4C1_7810;
/// `_GET_ITEM_INTERACTION_ENTITY_FROM_PED`: the person, 0.
const ITEM_IN_USE: usize = 0x44B_EEB0;
/// `TASK_VEHICLE_DRIVE_WANDER`: the person, the car, how fast, how, 0.
const DRIVE_WANDER: usize = 0x44C_9430;
const BONE_BY_NAME: usize = 0x3C0_9B00;
const MARK_OF: usize = 0x44C_C350;
const GROUND_LOADED: usize = 0x3C0_CE60;
const PASS_THROUGH: usize = 0x3C1_4850;
const GRIP: usize = 0x4A9_3420;
/// What scripts change about the map, in the order of `map`.
const MAP: [usize; 9] = [
    0x446_9F30, 0x446_9D40, 0x3E8_2440, 0x3E9_3140, 0x3C0_6BC0, 0x3C0_6B50, 0x3C1_1140, 0x3C0_6C30,
    0x3C1_11B0,
];
/// `fn(building, place, name)`, and the building with that name at a place.
const BUILDING: usize = 0x3EB_14B0;
const BUILDING_AT: usize = 0x3E8_5CE0;
/// `fn(person, also when it only begins)`: whether they are being arrested.
const ARRESTED: usize = 0x20A_0A80;
/// `fn(number) -> what it is fastened to`.
const FASTENED: usize = 0x4DE_6230;
/// Conversations: ask for one by its number, give a role to a person, load it
/// and let it be said, end it; and `fn(it, line)` goes on with that line.
const TALK_MAKE: usize = 0x4BF_3360;
const TALK_ROLE: usize = 0x4BF_0B50;
const TALK_RUN: usize = 0x4BF_7140;
const TALK_END: usize = 0x4BF_06D0;
const TALK_GO: usize = 0x2AA_4160;
/// All that there are now: how many, which, and of each its number, how far
/// it is, its line, and its cast with a role and a person each.
const TALKS: usize = 0xAB7_39C0;
const TALK_COUNT: usize = 0xB78;
const TALK_LIST: usize = 0xA58;
const TALK_ID: usize = 0x188;
const TALK_STATE: usize = 0x19C;
const TALK_LINE: usize = 0x1E4;
const TALK_CAST: usize = 0x38;
const TALK_CAST_COUNT: usize = 0x40;
const CAST_SIZE: usize = 0x90;
const CAST_WHO: usize = 0x58;
const CAST_ROLE: usize = 0x6C;
/// The list that the numbers of a cast are places of.
const PERSONS: usize = 0xABB_6918;
/// Starts, changes or ends the music of a mission: one number says which.
const MUSIC: usize = 0x4BF_A2B0;
/// `(0 Jason, 1 Lucia; the word for how they are)`: the script that keeps when
/// they last slept and ate says it on loading and when it changes.
const STATUS: usize = 0x446_3490;
/// What the characters own: from the character to a number, from that to a
/// list, and what scripts call to add to it or use something up.
const ALL_OWNED: usize = 0xA92_2BD8;
const OWNS_NUMBER: usize = 0x3EA_84F0;
const OWNS_BY: usize = 0xB4_4D50;
const OWNS_LIST: usize = 0x2EB_75F0;
const OWNS_ADD: usize = 0x3E8_9270;
const OWNS_USE: usize = 0x3E8_B8B0;
const OWNS_LEVEL: usize = 0x3E8_D6A0;
/// From a car to what it owns as a boot, and the number of whose list that is in.
const BOOT_OF: usize = 0x16A_4570;
/// From the number of a thing to its part as a door, if it is one.
const DOOR_PART: usize = 0x4FB_BE70;
const FOCUS: usize = 0x446_A220;
const NO_FOCUS: usize = 0x445_C750;
const DARK: usize = 0x3CD_4910;
const DARKENS: usize = 0x3CD_49B0;
const GO_DARK: usize = 0x3CD_38F0;
const GO_LIGHT: usize = 0x3CD_6350;
const VOLUME_ENDS: usize = 0x4A8_75C0;
const RANDOM_COPS: usize = 0x4BD_5F60;
const RANDOM_BOATS: usize = 0x4A9_0F30;
const RANDOM_TRAINS: usize = 0x4A9_0F80;
const IS_TRAIN: usize = 0x213_BC50;
/// Where the last three of those keep what was set; the one for trains is set
/// when there are none.
const HAS_COPS: usize = 0x6DD_58AA;
const HAS_BOATS: usize = 0xA21_B754;
const NO_TRAINS: usize = 0x8FE_C900;
/// Everything thrown or fired that flies or lies there: whose, and the thing.
const FLYING: usize = 0x99A_AF70;
const FLYING_THING: usize = 8;
const FLYING_OWNER: usize = 0x2C;
/// Written where it is set up (0x3B01160).
const FLYING_WEAPON: usize = 0x168;
/// The lamps of a car: which groups there are, which of them are on, and what
/// the siren does.
const LAMPS_OF: usize = 0x4E9_DBE0;
const SET_LAMP: usize = 0x6_BE10;
const SET_SIREN: usize = 0x4A8_F360;
const LAMPS_ON: usize = 0x20;
const LAMPS_SIREN: usize = 0x60;
const LAMPS_COUNT: usize = 0x6C;
const LAMPS_LIST: usize = 0x70;
const LAMP_SIZE: usize = 0x28;
const ENGINE_OF: usize = 0x505_72A0;
const SET_ENGINE: usize = 0x4A9_3160;
/// It runs, or is just being started.
const ENGINE_RUNS: u32 = 0b1100;
const THIS_THREAD: usize = 0x117_12A0;
const THREAD_LIVES: usize = 0x446_9A40;

/// The start of each function, so that another build is left alone.
/// The makers of the game's own notices, see `toast`. `TOAST` itself is only
/// checked, it names the two tables.
const TOAST: usize = 0x23C_08E0;
const FEED_BASE: usize = 0x58B_8960;
const PICTURE: usize = 0x587_B200;
const COPY_WORDS: usize = 0x4FB_5BF0;
const POST_FEED: usize = 0x1CA_1CD0;
const FEEDS: usize = 0x139_0610;
const HAS_MARKER: usize = 0x44C_0DE0;
const MARKER: usize = 0x44B_E440;
const TOAST_WAYS: usize = 0x63A_7C80;
const TOAST_WAYS_2: usize = 0x61C_9A18;

/// `fn(part for effects, vehicle)`: what the wheels of a car in sight do to the
/// ground, and `fn(what is known of the wheel)`: the same for one of them.
const WHEELS_ON_GROUND: usize = 0x4F8_4B90;
const WHEEL_ON_GROUND: usize = 0x339_F3A0;
/// `fn(sounds of the wheel, body, wheels, part, f32)`: what it sounds like now.
const WHEEL_SOUNDS: usize = 0x4E_DDE0;
/// `fn(body, u32, which parts)`: brings the shape of a body in line with its
/// parts, on the threads of the physics.
const FIT_SHAPE: usize = 0x2_EB40;

const SEE_CACHED: usize = 0x4BC73B0;
const HEAR_TARGET: usize = 0x4BC7150;
const SENSES_OF: usize = 0x4F20050;
const SENSE_ENTRY: usize = 0x4FFA120;
const CLEAR_LINE: usize = 0x3C0D2C0;
const EVENTS_BLOCKED: usize = 0x4BCA690;
const DUCKING_NOW: usize = 0x4BD0260;
const RUNNING_NOW: usize = 0x44C1430;
const SPRINTING_NOW: usize = 0x44C14B0;
const EXPECTED: [(usize, &[u8]); 542] = [
    (
        UNSEEN,
        &[
            0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x28, 0x44, 0x8b, 0x0d, 0xad, 0x7c, 0x5d,
            0x08, 0xbf,
        ],
    ),
    (
        hook_guns::PARTS_ON,
        &[
            0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec, 0xa0, 0x00, 0x00, 0x00, 0x48,
            0x85, 0xc9,
        ],
    ),
    (
        SEE_CACHED,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x49, 0x48,
        ],
    ),
    (
        HEAR_TARGET,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x4a, 0x48,
        ],
    ),
    (
        SENSES_OF,
        &[
            0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d, 0x00, 0x00, 0x06, 0x00, 0x75, 0x3a,
            0x81, 0xe1,
        ],
    ),
    (
        SENSE_ENTRY,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83,
            0xec, 0x28,
        ],
    ),
    (
        CLEAR_LINE,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x40, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce,
            0x78, 0x7a,
        ],
    ),
    (
        EVENTS_BLOCKED,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3c, 0x48,
        ],
    ),
    (
        DUCKING_NOW,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x56,
            0x48, 0x8d,
        ],
    ),
    (
        RUNNING_NOW,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x56,
            0x48, 0x8d,
        ],
    ),
    (
        SPRINTING_NOW,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x56,
            0x48, 0x8d,
        ],
    ),
    (
        END_CAMERAS,
        &[
            0x53, 0x48, 0x83, 0xec, 0x20, 0x89, 0xcb, 0xe8, 0x54, 0, 0, 0, 0xc6, 0x05, 0xf5, 0x81,
        ],
    ),
    (
        OF_MISSION,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3c, 0x48,
        ],
    ),
    (
        WANDER,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3b, 0x48,
        ],
    ),
    (
        BEST_WEAPON,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce,
            0x78, 0x68,
        ],
    ),
    (
        ARMED,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x5c, 0x48,
        ],
    ),
    (
        IN_SCENARIO,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x5f, 0x48,
        ],
    ),
    (
        IS_HUMAN,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3c, 0x48,
        ],
    ),
    (
        IN_CONVERSATION,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x5f, 0x48,
        ],
    ),
    (
        LIKES_AS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3b, 0x48,
        ],
    ),
    (
        SET_GROUP,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x35, 0x48,
        ],
    ),
    (
        WORLD_ITEM,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xec, 0xa8,
        ],
    ),
    (
        KEEP_OBJECT,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x8b, 0x99, 0xb4, 0x00, 0x00, 0x00, 0x89,
            0xd6, 0x8b,
        ],
    ),
    (
        IN_COMBAT,
        &[
            0x56, 0x48, 0x83, 0xec, 0x40, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x66,
            0x48, 0x8d,
        ],
    ),
    (
        FLEES,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x56,
            0x48, 0x8d,
        ],
    ),
    (
        IN_FIST_FIGHT,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x56,
            0x48, 0x8d,
        ],
    ),
    (
        FIT_SHAPE,
        &[
            0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81,
            0xec, 0x48,
        ],
    ),
    (
        WHEELS_ON_GROUND,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0xf6, 0x81, 0x55, 0x02, 0x00, 0x00, 0x10, 0x75,
            0x41, 0x48,
        ],
    ),
    (
        WHEEL_ON_GROUND,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xec, 0xb8,
        ],
    ),
    (
        WHEEL_SOUNDS,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xec, 0x28,
        ],
    ),
    (
        LOADS_AROUND,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83,
            0xec, 0x58,
        ],
    ),
    (
        CONTROLS_OF,
        &[
            0x85, 0xc9, 0x75, 0x07, 0x31, 0xc9, 0xe9, 0x15, 0x00, 0x00, 0x00, 0x83, 0xf9, 0x01,
            0x75, 0x07,
        ],
    ),
    (
        CONTROL_OFF,
        &[
            0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28, 0x48, 0x8d, 0x71, 0x08, 0x48,
            0x89, 0xcf,
        ],
    ),
    (
        CAR_BODY,
        &[
            0x48, 0x83, 0xec, 0x28, 0x48, 0x83, 0xe1, 0xf0, 0x8b, 0x89, 0x9c, 0x00, 0x00, 0x00,
            0xe8, 0x8d,
        ],
    ),
    (
        CAR_HARM,
        &[
            0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d, 0x00, 0x00, 0x04, 0x00, 0x75, 0x33,
            0x81, 0xe1,
        ],
    ),
    (
        SHAPES_TAKE,
        &[
            65, 87, 65, 86, 65, 85, 65, 84, 86, 87, 83, 72, 131, 236, 48, 72,
        ],
    ),
    (
        SHAPES_FREE,
        &[
            65, 87, 65, 86, 65, 84, 86, 87, 85, 83, 72, 131, 236, 48, 72, 139,
        ],
    ),
    (
        CAR_DENTED,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x48, 0x8b, 0x59, 0x08, 0x48, 0x89, 0xce,
            0x48, 0x89,
        ],
    ),
    (
        ENTERING,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x6a, 0x48,
        ],
    ),
    (
        TOAST,
        &[
            0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x50, 0x4d, 0x8b, 0x48,
            0x20, 0x48, 0x89, 0xd3, 0x4c, 0x89, 0xc7, 0xba, 0x0c, 0x00, 0x00, 0x00, 0x48, 0x89,
            0xce, 0x49, 0x89, 0xd8, 0xe8, 0x5b, 0x80, 0x4f, 0x03, 0x48, 0x8d, 0x05, 0x74, 0x73,
            0xfe, 0x03, 0x48, 0x8d, 0x0d, 0x05, 0x91, 0xe0, 0x03, 0x4c, 0x8d, 0x76, 0x58, 0x48,
            0x89, 0x06, 0x48, 0x89, 0x4e, 0x10, 0x4c, 0x89,
        ],
    ),
    (
        FEED_BASE,
        &[
            0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x50, 0xc5, 0xf8, 0x29, 0x74,
            0x24, 0x40,
        ],
    ),
    (
        PICTURE,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce, 0x48, 0x83, 0xc1, 0x18, 0xc5, 0xf8,
            0x57, 0xc0,
        ],
    ),
    (
        COPY_WORDS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x48, 0x85, 0xc9, 0x74, 0x38, 0x48, 0x89, 0xce,
            0x85, 0xd2,
        ],
    ),
    (
        POST_FEED,
        &[
            0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x38, 0x4c, 0x89, 0xc6, 0x45, 0x8b, 0x40,
            0x34, 0x89,
        ],
    ),
    (FEEDS, &[0x48, 0x8b, 0x05, 0x99, 0x43, 0xa9, 0x08, 0xc3]),
    (
        HAS_MARKER,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x2c, 0x48,
        ],
    ),
    (
        MARKER,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce,
            0x78, 0x37,
        ],
    ),
    (
        SCORE,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x55,
            0x48, 0x8d,
        ],
    ),
    (
        CLOSE_LIST,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x27, 0x48,
        ],
    ),
    (
        DO_LIST,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x35, 0x48,
        ],
    ),
    (
        ARM,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x58, 0x48,
        ],
    ),
    (
        ENTER,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x58, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x5c, 0x48,
        ],
    ),
    (
        SET_FLAG,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3d, 0x48,
        ],
    ),
    (
        GET_FLAG,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3f, 0x48,
        ],
    ),
    (
        JUNCTION_BY,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x66, 0x83, 0xf9, 0xff, 0x0f, 0x84, 0xf6, 0x00,
            0x00, 0x00,
        ],
    ),
    (
        JUNCTION_AT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x89, 0xd6, 0x89, 0xcf, 0xe8, 0x21, 0x98, 0xde,
            0xff, 0x01,
        ],
    ),
    (
        SKIP_SONG,
        &[
            0x8a, 0x81, 0x50, 0x06, 0x00, 0x00, 0x84, 0xc0, 0x75, 0x10, 0xc5, 0xf3, 0x58, 0x81,
            0xa8, 0x03,
        ],
    ),
    (
        PICK_SONG,
        &[
            0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0xb8, 0x00, 0x00, 0x00, 0x48, 0x8b,
            0x05, 0x35,
        ],
    ),
    (
        NEED_SONG,
        &[
            0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x20, 0x48, 0x8d, 0xb1, 0x58,
            0x01, 0x00,
        ],
    ),
    (
        DATA_FROM,
        &[
            0x48, 0x63, 0xc1, 0x48, 0x8d, 0x15, 0x96, 0x32, 0x87, 0x02, 0x48, 0x8b, 0x04, 0xc2,
            0xc3, 0xcc,
        ],
    ),
    (
        DATA_BY,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x45, 0x31, 0xc9, 0x44, 0x89, 0xc7, 0x48,
            0x89, 0xcb,
        ],
    ),
    (
        GROUND_PART,
        &[
            0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d, 0x00, 0x00, 0x06, 0x00, 0x75, 0x3a,
            0x81, 0xe1,
        ],
    ),
    (
        BY_SHORT,
        &[
            0x48, 0x8b, 0x15, 0x91, 0xd1, 0xbb, 0x05, 0x0f, 0xb7, 0xc1, 0x41, 0x89, 0xc8, 0x41,
            0xc1, 0xe8,
        ],
    ),
    (
        FASTENED_TO,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce, 0x8b, 0x89, 0x9c, 0x00, 0x00, 0x00,
            0xe8, 0x5d,
        ],
    ),
    (
        FIRST_CARRIAGE,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce, 0x8b, 0x89, 0x9c, 0x00, 0x00, 0x00,
            0xe8, 0x9d,
        ],
    ),
    (
        NEXT_CARRIAGE,
        &[
            0x53, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xc8, 0x84, 0xd2, 0x74, 0x1e, 0x89, 0xd3,
            0x8b, 0x88,
        ],
    ),
    (
        CARRY_TASK,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce, 0xe8, 0x63, 0xeb, 0x45, 0x04, 0x84,
            0xc0, 0x75,
        ],
    ),
    (
        CARRY_ASK,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x35, 0x48,
        ],
    ),
    (
        CARRY_READY,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3f, 0x48,
        ],
    ),
    (
        CARRIABLE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x58, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x51, 0x48,
        ],
    ),
    (
        LET_GO,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x39, 0x48,
        ],
    ),
    (
        CARRIED,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x61, 0x48,
        ],
    ),
    (
        HURT_BY,
        &[
            0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89,
            0xce, 0x0f,
        ],
    ),
    (
        SKIN,
        &[
            0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d, 0x00, 0x00, 0x06, 0x00, 0x75, 0x3a,
            0x81, 0xe1,
        ],
    ),
    (
        GLASS,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83,
            0xec, 0x58,
        ],
    ),
    (
        LOOKS,
        &[
            0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d, 0x00, 0x00, 0x06, 0x00, 0x75, 0x34,
            0x81, 0xe1,
        ],
    ),
    (
        SET_LEVEL,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0xc5, 0xf8, 0x29, 0x74, 0x24, 0x30, 0x48, 0x85,
            0xc9, 0x74,
        ],
    ),
    (
        BLEED,
        &[
            0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x68, 0xc5, 0xf8,
            0x29, 0x7c,
        ],
    ),
    (
        WASH,
        &[
            0x48, 0x83, 0xec, 0x28, 0x48, 0x85, 0xc9, 0x74, 0x10, 0x8b, 0x89, 0x9c, 0x00, 0x00,
            0x00, 0xe8,
        ],
    ),
    (
        DONE_BY,
        &[
            0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d, 0x00, 0x00, 0x06, 0x00, 0x75, 0x3a,
            0x81, 0xe1,
        ],
    ),
    (
        HORN_SOUNDS,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x85, 0xc9, 0x74, 0x4e, 0x8b, 0x89, 0x9c, 0x00,
            0x00, 0x00,
        ],
    ),
    (
        HORN,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x89, 0xd3, 0x31, 0xd2, 0x44, 0x89, 0xc7,
            0x48, 0x89,
        ],
    ),
    (
        NO_HORN,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x50, 0x48, 0x85, 0xc9, 0x0f, 0x84, 0xa8, 0x00,
            0x00, 0x00,
        ],
    ),
    (
        CARRIAGE,
        &[
            0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d, 0x00, 0x00, 0x04, 0x00, 0x75, 0x34,
            0x81, 0xe1,
        ],
    ),
    (
        TRAIN_OK,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x31, 0x48,
        ],
    ),
    (
        RUN_TRAIN,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x37, 0x48,
        ],
    ),
    (
        PUT_TRAIN,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x45, 0x48,
        ],
    ),
    (
        TRAIN_ORDER_NEW,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce, 0xe8, 0x23, 0x61, 0x4d, 0xff, 0x31,
            0xc0, 0xc5,
        ],
    ),
    (
        TRAIN_ORDER_FILL,
        &[
            0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0x80, 0x00, 0x00, 0x00, 0xc5, 0x78, 0x29, 0x5c,
            0x24, 0x70,
        ],
    ),
    (
        TRAIN_ORDER_SEND,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xec, 0x98,
        ],
    ),
    (
        REMOVE_TRAIN,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce, 0x8b, 0x89, 0x9c, 0x00, 0x00, 0x00,
            0xe8, 0xcd,
        ],
    ),
    (
        STATION_BY,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x81, 0xfa, 0x68, 0x35, 0xe2, 0xeb, 0x75, 0x30, 0x48,
            0x8b, 0x05,
        ],
    ),
    (
        PLAYS,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x8b, 0x05, 0xf1, 0x44, 0xd9, 0x06, 0x65, 0x48, 0x8b,
            0x14, 0x25,
        ],
    ),
    (
        SONG_AT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0xc5, 0xf8, 0x29, 0x74, 0x24, 0x20, 0xc5, 0xfb,
            0x10, 0xb1,
        ],
    ),
    (
        SONG_LONG,
        &[
            0x48, 0x83, 0xec, 0x38, 0xc5, 0xf8, 0x29, 0x74, 0x24, 0x20, 0xc5, 0xfb, 0x10, 0xb1,
            0x50, 0x03,
        ],
    ),
    (
        MOVE_SONG,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x36, 0x48,
        ],
    ),
    (
        SKIN_OF,
        &[
            0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d, 0x00, 0x00, 0x04, 0x00, 0x75, 0x3a,
            0x81, 0xe1,
        ],
    ),
    (
        SET_DIRT[0],
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x37, 0x48,
        ],
    ),
    (
        SET_DIRT[1],
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x37, 0x48,
        ],
    ),
    (
        LAST_WORDS,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x55,
            0x48, 0x8d,
        ],
    ),
    (
        SAY,
        &[
            0x56, 0x48, 0x83, 0xec, 0x40, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x0f, 0x88,
            0xa2, 0x00,
        ],
    ),
    (
        REPAIR,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x32, 0x48,
        ],
    ),
    (
        RADIO,
        &[
            0x48, 0x85, 0xc9, 0x74, 0x3f, 0x0f, 0xb6, 0x41, 0x30, 0x49, 0x89, 0xc8, 0x83, 0xf8,
            0x02, 0x75,
        ],
    ),
    (
        TUNE,
        &[
            0x56, 0x48, 0x83, 0xec, 0x40, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x0f, 0x88,
            0x9e, 0x00,
        ],
    ),
    (
        WINDOW_WHOLE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3f, 0x48,
        ],
    ),
    (
        NO_WINDOW,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x35, 0x48,
        ],
    ),
    (
        DOOR_OFF,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3d, 0x48,
        ],
    ),
    (
        GROUP_OF,
        &[
            0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28, 0x66, 0xb8, 0xff, 0xff, 0x83,
            0xfa, 0xff,
        ],
    ),
    (
        CAR_DOORS,
        &[
            0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d, 0x00, 0x00, 0x04, 0x00, 0x75, 0x23,
            0x81, 0xe1,
        ],
    ),
    (
        CAR_WHEELS,
        &[
            0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d, 0x00, 0x00, 0x04, 0x00, 0x75, 0x3a,
            0x81, 0xe1,
        ],
    ),
    (
        WHEEL_OFF,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xec, 0x88,
        ],
    ),
    (
        GROUP_FALLS,
        &[
            0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83,
            0xec, 0x38,
        ],
    ),
    (
        GROUP_GONE,
        &[
            0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53, 0xb8, 0x00, 0x12, 0x00,
            0x00, 0xe8,
        ],
    ),
    (
        WEAR_PART,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec, 0xe0,
            0x00, 0x00,
        ],
    ),
    (
        SET_LOOSE,
        &[
            0x41, 0xb0, 0x01, 0xe9, 0xb8, 0xda, 0x33, 0xfb, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc,
            0xcc, 0xcc,
        ],
    ),
    (
        PUSH_OF,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xec, 0xf8,
        ],
    ),
    (
        PUSH,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x40, 0x48,
        ],
    ),
    (
        SPIN,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x40, 0x48,
        ],
    ),
    (
        BREAK_PART,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x35, 0x48,
        ],
    ),
    (
        MAP[0],
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x28, 0x48,
        ],
    ),
    (
        MAP[1],
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x28, 0x48,
        ],
    ),
    (
        MAP[2],
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x36, 0x48,
        ],
    ),
    (
        MAP[3],
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x32, 0x48,
        ],
    ),
    (
        MAP[4],
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x4d, 0x48,
        ],
    ),
    (
        MAP[5],
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x43, 0x48,
        ],
    ),
    (
        MAP[6],
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x43, 0x48,
        ],
    ),
    (
        MAP[7],
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x49, 0x48,
        ],
    ),
    (
        MAP[8],
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x48, 0x48,
        ],
    ),
    (
        BUILDING,
        &[
            0xc5, 0xf8, 0x57, 0xc0, 0x89, 0xc8, 0xc5, 0xf8, 0x29, 0x02, 0x49, 0xc7, 0x00, 0x00,
            0x00, 0x00,
        ],
    ),
    (
        BUILDING_AT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3f, 0x48,
        ],
    ),
    (
        FASTENED,
        &[
            0x48, 0x83, 0xec, 0x28, 0xe8, 0x17, 0x00, 0x00, 0x00, 0x48, 0x85, 0xc0, 0x75, 0x07,
            0x31, 0xc0,
        ],
    ),
    (
        TALK_MAKE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x31, 0x48,
        ],
    ),
    (
        TALK_ROLE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x39, 0x48,
        ],
    ),
    (
        TALK_RUN,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x30, 0x48,
        ],
    ),
    (
        TALK_END,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3f, 0x48,
        ],
    ),
    (
        TALK_GO,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x83, 0xb9, 0x9c, 0x01, 0x00, 0x00, 0x03,
            0x7c, 0x6f,
        ],
    ),
    (
        MUSIC,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x31, 0x48,
        ],
    ),
    (
        OWNS_NUMBER,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x89, 0xce, 0xe8, 0x14, 0xda, 0x12, 0x01, 0x89, 0xc1,
            0xb8, 0xff,
        ],
    ),
    (
        OWNS_BY,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x48, 0x8d, 0xb1, 0x00, 0x78, 0x00, 0x00,
            0x48, 0x89,
        ],
    ),
    (
        OWNS_LIST,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x81, 0xfa, 0x00, 0x21, 0x21, 0xa1, 0x48, 0x89, 0xce,
            0x0f, 0x95,
        ],
    ),
    (
        OWNS_ADD,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x0f, 0x88,
            0x92, 0x00,
        ],
    ),
    (
        OWNS_USE,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x0f, 0x88,
            0x92, 0x00,
        ],
    ),
    (
        OWNS_LEVEL,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x37, 0x48,
        ],
    ),
    (
        DOOR_PART,
        &[
            0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d, 0x00, 0x00, 0x08, 0x00, 0x75, 0x23,
            0x81, 0xe1,
        ],
    ),
    (
        ENGINE_OF,
        &[
            0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d, 0x00, 0x00, 0x04, 0x00, 0x75, 0x3a,
            0x81, 0xe1,
        ],
    ),
    (
        SET_ENGINE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x49, 0x48,
        ],
    ),
    (
        LAMPS_OF,
        &[
            0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d, 0x00, 0x00, 0x04, 0x00, 0x75, 0x3a,
            0x81, 0xe1,
        ],
    ),
    (
        SET_LAMP,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xec, 0xb8,
        ],
    ),
    (
        SET_SIREN,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3d, 0x48,
        ],
    ),
    (
        VOLUME_ENDS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x2f, 0x48,
        ],
    ),
    (
        RANDOM_COPS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x2b, 0x48,
        ],
    ),
    (
        RANDOM_BOATS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x2b, 0x48,
        ],
    ),
    (
        RANDOM_TRAINS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x2b, 0x48,
        ],
    ),
    (
        IS_TRAIN,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x31, 0xd2, 0x45, 0x31, 0xc0, 0x31, 0xf6, 0xe8, 0xaf,
            0x3b, 0xf8,
        ],
    ),
    (
        FOCUS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x40, 0x48,
        ],
    ),
    (
        NO_FOCUS,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x83, 0x79, 0x10, 0x00, 0x78, 0x21, 0x48, 0x8d, 0x35,
            0x7e, 0x7d,
        ],
    ),
    (
        DARK,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x2c, 0x48,
        ],
    ),
    (
        DARKENS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x2c, 0x48,
        ],
    ),
    (
        GO_DARK,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x54, 0x48,
        ],
    ),
    (
        GO_LIGHT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x2e, 0x48,
        ],
    ),
    (
        DOOR_OPEN,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x39, 0x48,
        ],
    ),
    (
        DOOR_FLAGS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x40, 0x48,
        ],
    ),
    (
        DOOR_FREE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x2f, 0x48,
        ],
    ),
    (
        DOOR_USE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x2b, 0x48,
        ],
    ),
    (
        DOOR_BY,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x85, 0xc9, 0x74, 0x1a, 0x48, 0x89, 0xce, 0xe8,
            0xde, 0x78,
        ],
    ),
    (
        IN_SCENE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x4e, 0x48,
        ],
    ),
    (
        GAME_CAM,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x2c, 0x48,
        ],
    ),
    (
        FINAL_PLACE,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce,
            0x78, 0x37,
        ],
    ),
    (
        FINAL_TURN,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce,
            0x78, 0x3c,
        ],
    ),
    (
        FINAL_WIDE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x35, 0x48,
        ],
    ),
    (
        CAMERA_PLACE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3d, 0x48,
        ],
    ),
    (
        CAMERA_TURN,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x41, 0x48,
        ],
    ),
    (
        CAMERA_WIDE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x2c, 0x48,
        ],
    ),
    (
        SHOW_CAMERAS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x50, 0x48,
        ],
    ),
    (
        MAKE_CAMERA,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x80, 0x3d, 0xcb, 0xc4, 0x10, 0x05, 0x01, 0x75,
            0x66, 0x48,
        ],
    ),
    (
        USE_CAMERA,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x89, 0xd7, 0x48, 0x89, 0xce, 0xe8, 0x30, 0x00,
            0x00, 0x00,
        ],
    ),
    (
        DROP_CAMERA,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x48, 0x89, 0xce, 0x89, 0xd1, 0xe8, 0x8f,
            0x77, 0x34,
        ],
    ),
    (
        STARS,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x55,
            0x48, 0x8d,
        ],
    ),
    (
        SET_STARS,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x51,
            0x48, 0x8d,
        ],
    ),
    (
        NO_STARS,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x4c,
            0x48, 0x8d,
        ],
    ),
    (
        MARK_AT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3e, 0x48,
        ],
    ),
    (
        MARK_ON,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x58, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x66, 0x48,
        ],
    ),
    (
        MARK_ROUND,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x4b, 0x48,
        ],
    ),
    (
        MARK_PLAIN,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x30, 0x48,
        ],
    ),
    (
        MARK_VOLUME,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3b, 0x48,
        ],
    ),
    (
        MARK_MORE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x34, 0x48,
        ],
    ),
    (
        MARK_LESS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x34, 0x48,
        ],
    ),
    (
        MARK_STYLE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x34, 0x48,
        ],
    ),
    (
        MARK_LABEL,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x2a, 0x48,
        ],
    ),
    (
        MARK_SPRITE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x32, 0x48,
        ],
    ),
    (
        MARK_SCALE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x36, 0x48,
        ],
    ),
    (
        MARK_PLACE,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce,
            0x78, 0x3e,
        ],
    ),
    (
        MOVE_MARK,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3f, 0x48,
        ],
    ),
    (
        FIND_MARK,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x89, 0xce, 0xe8, 0x64, 0x44, 0x98, 0x03, 0xe8, 0x5f,
            0x61, 0x6d,
        ],
    ),
    (
        NEW_MARK,
        &[
            0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28, 0x49, 0x83, 0x38, 0x00, 0x0f,
            0x84, 0x01,
        ],
    ),
    (
        ALLOC,
        &[
            0xba, 0x10, 0x00, 0x00, 0x00, 0xe9, 0x36, 0x50, 0xe0, 0xff, 0xcc, 0xcc, 0xcc, 0xcc,
            0xcc, 0xcc,
        ],
    ),
    (
        DROP_MARK,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x8b, 0x01, 0x48, 0x89, 0xd6, 0xff, 0x50, 0x40,
            0x48, 0x85,
        ],
    ),
    (
        TINT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3b, 0x48,
        ],
    ),
    (
        SET_TINT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x35, 0x48,
        ],
    ),
    (
        SHOW_PLACE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x5b, 0x48,
        ],
    ),
    (
        WEAPON,
        &[
            0x48, 0x83, 0xec, 0x28, 0xe8, 0x57, 0xa7, 0xcf, 0xff, 0x48, 0x85, 0xc0, 0x74, 0x0c,
            0x48, 0x8b,
        ],
    ),
    (
        GUN_OF,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce,
            0x78, 0x68,
        ],
    ),
    (
        SHOW_GUN,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x49, 0x48,
        ],
    ),
    (
        STOP_FIRE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x41, 0x48,
        ],
    ),
    (
        START_FIRE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0xc5, 0xf8, 0x29, 0x74, 0x24, 0x30, 0x83, 0x79,
            0x10, 0x00,
        ],
    ),
    (
        ON_FIRE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3c, 0x48,
        ],
    ),
    (
        NAMED,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x32, 0x48,
        ],
    ),
    (
        PUT_HEADING,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x58, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x64, 0x48,
        ],
    ),
    (
        PUT_HEADING_EXACT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x58, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x64, 0x48,
        ],
    ),
    (
        PUT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x68, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xcf, 0x78,
            0x73, 0x48,
        ],
    ),
    (
        PUT_EXACT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x58, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x67, 0x48,
        ],
    ),
    (
        FAILED,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x83, 0x79, 0x10, 0x00, 0x78, 0x21, 0x48, 0x8d, 0x35,
            0xce, 0x01,
        ],
    ),
    (
        FAIL_OVER,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x83, 0x79, 0x10, 0x00, 0x78, 0x21, 0x48, 0x8d, 0x35,
            0x8e, 0x01,
        ],
    ),
    (
        SECTION,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x39, 0x48,
        ],
    ),
    (
        THIS_THREAD,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x48, 0x8d, 0x74, 0x24, 0x2c, 0x48, 0x89, 0xf1, 0xe8,
            0xce, 0x0b,
        ],
    ),
    (
        THREAD_LIVES,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x21,
            0x48, 0x8b,
        ],
    ),
    (
        HIT,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xec, 0x38,
        ],
    ),
    (
        SHOT,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xec, 0x18,
        ],
    ),
    (
        BLAST,
        &[
            0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x60, 0x44, 0x89, 0xc6,
            0x8b, 0x05,
        ],
    ),
    (
        HURT,
        &[
            0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x58, 0xc5, 0xf8,
            0x29, 0x74,
        ],
    ),
    (
        HIT_BONE,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x48, 0x8b, 0x05, 0x1a, 0xcb, 0x8b, 0x0a,
            0x44, 0x0f,
        ],
    ),
    (
        HEALTH,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83,
            0xec, 0x48,
        ],
    ),
    (
        MOST_HEALTH,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce, 0x8b, 0x89, 0x9c, 0x00, 0x00, 0x00,
            0xe8, 0x0d,
        ],
    ),
    (LIFE, &[0xe9, 0x0b, 0x00, 0x00, 0x00]),
    (
        SET_HEALTH,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x58, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x58, 0x48,
        ],
    ),
    (
        REVIVE,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x4c,
            0x48, 0x8d,
        ],
    ),
    (
        CAN_FALL,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x54,
            0x48, 0x8d,
        ],
    ),
    (
        CAR_HEALTH[0],
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x45, 0x48,
        ],
    ),
    (
        CAR_HEALTH[1],
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x45, 0x48,
        ],
    ),
    (
        CAR_HEALTH[2],
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x45, 0x48,
        ],
    ),
    (
        SET_CAR_HEALTH[0],
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x37, 0x48,
        ],
    ),
    (
        SET_CAR_HEALTH[1],
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x37, 0x48,
        ],
    ),
    (
        SET_CAR_HEALTH[2],
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x37, 0x48,
        ],
    ),
    (
        CAR_WRECKED,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3c, 0x48,
        ],
    ),
    (
        WRECK,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x48, 0x48,
        ],
    ),
    (
        TYRE_FLAT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x47, 0x48,
        ],
    ),
    (
        FLATTEN,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x42, 0x48,
        ],
    ),
    (
        MEND_TYRE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x35, 0x48,
        ],
    ),
    (
        EXPLODE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x59, 0x48,
        ],
    ),
    (
        EXPLODE_AS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x68, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x6c, 0x48,
        ],
    ),
    (
        FIRE,
        &[
            0x56, 0x57, 0x48, 0x81, 0xec, 0x88, 0x00, 0x00, 0x00, 0x83, 0x79, 0x10, 0x00, 0x48,
            0x89, 0xcf,
        ],
    ),
    (
        ENTITY_MODEL,
        &[
            0x81, 0xe1, 0xff, 0xff, 0x3f, 0x00, 0x81, 0xf9, 0xff, 0xff, 0x3f, 0x00, 0x74, 0x3b,
        ],
    ),
    (SCRIPT_PART, &[0xe9, 0x0b, 0x00, 0x00, 0x00]),
    (
        REMOVE_PERSON,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x8b, 0xb9, 0x9c, 0x00, 0x00, 0x00, 0x48, 0x89,
            0xce, 0x89,
        ],
    ),
    (
        REMOVE_OBJECT,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x48, 0x89, 0x4c, 0x24, 0x28, 0x48, 0x85,
            0xc9, 0x0f, 0x84, 0x94,
        ],
    ),
    (
        REMOVE_CAR,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce, 0x8b, 0x89, 0x9c, 0x00, 0x00, 0x00,
            0xe8, 0x4d, 0xbb, 0x3c,
        ],
    ),
    (
        FEW_PEOPLE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x29, 0x48, 0x8d, 0x3d,
        ],
    ),
    (
        FEW_SCENES,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x29, 0x48, 0x8d, 0x3d,
        ],
    ),
    (
        FEW_WALKERS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x29, 0x48, 0x8d, 0x3d,
        ],
    ),
    (
        FEW_CARS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x29, 0x48, 0x8d, 0x3d,
        ],
    ),
    (
        FEW_DRIVERS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x29, 0x48, 0x8d, 0x3d,
        ],
    ),
    (
        FEW_PARKED,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x29, 0x48, 0x8d, 0x3d,
        ],
    ),
    (
        MISSION,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xec, 0xc8, 0x00, 0x00, 0x00, 0xc5, 0xf9, 0x7f, 0xb4, 0x24, 0xb0, 0x00, 0x00, 0x00,
            0x83, 0x3d, 0x45, 0x73, 0xd8, 0x08, 0x00, 0x48, 0x89, 0xd6, 0x0f, 0x84,
        ],
    ),
    (
        WEATHER,
        &[
            0x8b, 0x05, 0x9a, 0x70, 0xc9, 0x06, 0x4c, 0x8b, 0x0d, 0xbb, 0x6d, 0xc9, 0x06, 0x48,
            0x6b, 0xc0, 0x38, 0x41, 0x8b, 0x04, 0x01, 0x89, 0x01, 0x8b, 0x05, 0x87, 0x70, 0xc9,
            0x06, 0x48,
        ],
    ),
    (
        SET_WEATHER,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x37, 0x48, 0x8d, 0x3d, 0xba, 0x24, 0xc4, 0x06,
        ],
    ),
    (
        HOLD_WEATHER,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x2b, 0x48, 0x8d, 0x3d, 0x0a, 0x25, 0xc4, 0x06,
        ],
    ),
    (
        WEATHER_STORE,
        &[
            0x89, 0x0d, 0x32, 0x54, 0x7d, 0x08, 0x89, 0x15, 0x30, 0x54, 0x7d, 0x08, 0xc5, 0xfa,
            0x11, 0x15, 0x2c, 0x54, 0x7d, 0x08, 0x48, 0xc7, 0x05, 0x25, 0x54, 0x7d, 0x08, 0x00,
            0x00, 0x70, 0x42, 0x44, 0x88, 0x0d, 0xfa, 0x53, 0x7d, 0x08, 0x8b, 0x05, 0xa4, 0x50,
            0x7d, 0x08, 0x39, 0xc8, 0x76, 0x06,
        ],
    ),
    (
        WEATHER_NUMBER,
        &[
            0x8b, 0x05, 0xbe, 0x0c, 0xe7, 0x08, 0x48, 0x85, 0xc0, 0x74, 0x1d, 0x48, 0x8b, 0x15,
        ],
    ),
    (
        SET_PACE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x29, 0x48, 0x8d, 0x3d, 0xaa, 0x2d, 0xc4, 0x06,
        ],
    ),
    (
        PACE_STORE,
        &[
            0x48, 0x83, 0xec, 0x18, 0xc5, 0xf8, 0x29, 0x34, 0x24, 0x80, 0x3d, 0xb8, 0x2a, 0xa6,
            0x05, 0x00, 0x75, 0x7b, 0xc5, 0xfa, 0x11, 0x05, 0x2a, 0x31, 0xf4, 0x02,
        ],
    ),
    (GOAL, &[0x48, 0x8b, 0x05, 0xe1, 0x92, 0xbb, 0x09, 0xc3]),
    (
        SHOW_GOAL,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x48, 0x8d, 0x44, 0x24, 0x20, 0x48, 0x8d, 0xb9,
            0x30, 0x01, 0x00, 0x00, 0x48, 0x89, 0xce, 0x41, 0xb8, 0x00,
        ],
    ),
    (
        KEEP_GOAL,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x48, 0x89, 0xce, 0x8a, 0x89, 0x30, 0x01, 0x00,
            0x00, 0x89, 0xd7, 0xe8,
        ],
    ),
    (
        HIDE_GOAL,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x80, 0xb9, 0x30, 0x01, 0x00, 0x00, 0x00, 0x74, 0x18,
            0x48, 0x8d, 0x81, 0x30,
        ],
    ),
    (
        SWEEP,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x28, 0x48, 0x8d, 0x3d,
        ],
    ),
    (
        SKY,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x28, 0x48, 0x8d, 0x3d,
        ],
    ),
    (
        EFFECT_STOP,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x83, 0x79, 0x10, 0x00, 0x78, 0x21, 0x48, 0x8d, 0x35,
            0x5e, 0xf6, 0x66, 0x06,
        ],
    ),
    (
        SKY_DOWN,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x83, 0x79, 0x10, 0x00, 0x78, 0x21, 0x48, 0x8d, 0x35,
            0x5e, 0x78, 0x67, 0x06,
        ],
    ),
    (
        SKY_END,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x83, 0x79, 0x10, 0x00, 0x78, 0x21, 0x48, 0x8d, 0x35,
            0x5e, 0x79, 0x67, 0x06,
        ],
    ),
    (
        SWITCH_KIND,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x49, 0x48, 0x8d, 0x3d,
        ],
    ),
    (
        EFFECT_ON,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x2c, 0x48, 0x8d, 0x3d,
        ],
    ),
    (
        SWEPT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x2b, 0x48, 0x8d, 0x3d,
        ],
    ),
    (
        SKY_UP,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x2b, 0x48, 0x8d, 0x3d,
        ],
    ),
    (
        MODEL_OF,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x2e, 0x48, 0x8d, 0x3d,
        ],
    ),
    (
        LOAD_MODEL,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x28, 0x48, 0x8d, 0x3d,
        ],
    ),
    (
        MODEL_LOADED,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x32, 0x48, 0x8d, 0x3d,
        ],
    ),
    (
        PERSON_BY,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0xe8, 0x86, 0x8f, 0x1c, 0xfb, 0x48, 0x85, 0xc0, 0x74,
            0x1e, 0x48, 0x89, 0xc6,
        ],
    ),
    (
        MODEL_INFO,
        &[
            0x56, 0x57, 0x55, 0x53, 0x48, 0x85, 0xc9, 0x74, 0x4b, 0x44, 0x8b, 0x15, 0xb4, 0x64,
            0x61, 0x07, 0x4d, 0x85,
        ],
    ),
    (
        PERSON_ORDER,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0xc5, 0xf8, 0x29, 0x74, 0x24, 0x20, 0x31, 0xff,
            0x48, 0x89, 0xce, 0x66,
        ],
    ),
    (
        PERSON_SEND,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xec, 0x78, 0x02, 0x00,
        ],
    ),
    (
        KEEP,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x50,
            0x45, 0x89, 0xce, 0x44,
        ],
    ),
    (
        CLEAR_TASKS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xEC, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xCE, 0x78,
            0x39, 0x48,
        ],
    ),
    (
        STAND_STILL,
        &[
            0x56, 0x57, 0x48, 0x83, 0xEC, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xCE, 0x78,
            0x35, 0x48,
        ],
    ),
    (
        OWN_LIFE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xEC, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xCE, 0x78,
            0x32, 0x48,
        ],
    ),
    (PLAYER, &[0x84, 0xC9, 0x75, 0x08, 0x48, 0x8B, 0x05]),
    (
        VEHICLE_BY,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0xe8, 0x76, 0x22, 0x70, 0xff, 0x48, 0x85, 0xc0, 0x74,
            0x1e, 0x48,
        ],
    ),
    (
        MODEL,
        &[
            0x48, 0x83, 0xec, 0x38, 0x48, 0x8b, 0x1, 0x48, 0x8b, 0x49, 0x8, 0x48, 0x89, 0x44, 0x24,
            0x28,
        ],
    ),
    (
        ORDER_NEW,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0xc5, 0xf8, 0x29, 0x74, 0x24, 0x20, 0x31,
            0xc0, 0xc5,
        ],
    ),
    (
        CAR_PLACE_OK,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x48, 0x89, 0xcf, 0x48, 0x8d, 0x5c, 0x24,
            0x28, 0x48,
        ],
    ),
    (
        CAR_MODEL_OK,
        &[
            0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0xf0, 0x0, 0x0, 0x0, 0x48, 0x89, 0xcf, 0x48, 0x89,
            0xd6,
        ],
    ),
    (
        ORDER_FILL,
        &[
            0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec, 0x90, 0x0, 0x0, 0x0, 0xc5, 0x78,
            0x29,
        ],
    ),
    (
        ORDER_SEND,
        &[
            0x48, 0x81, 0xec, 0x88, 0x0, 0x0, 0x0, 0xc4, 0xc1, 0x7c, 0x10, 0x1, 0x4c, 0x8d, 0x4c,
            0x24,
        ],
    ),
    (ORDER_END, &[0xe9, 0x2b, 0x0, 0x0, 0x0]),
    (
        ORDER_LIST_END,
        &[0x48, 0x85, 0xc9, 0xf, 0x85, 0x7, 0x0, 0x0, 0x0, 0xc3],
    ),
    (FREE, &[0xe9, 0x1b, 0x0, 0x0, 0x0]),
    (
        CAR_PART,
        &[
            0x89, 0xc8, 0x25, 0x0, 0x0, 0x3e, 0x0, 0x3d, 0x0, 0x0, 0x4, 0x0, 0x75, 0x3a, 0x81, 0xe1,
        ],
    ),
    (
        CAR_PART_MOVED,
        &[0xba, 0x7, 0x0, 0x0, 0x0, 0xe9, 0x6, 0x0, 0x0, 0x0],
    ),
    (
        PHYSICS,
        &[
            0xb8, 0x11, 0x5, 0x0, 0x0, 0x48, 0x8d, 0x15, 0x24, 0x3c, 0xb0, 0x5, 0xc4, 0xe2, 0x78,
            0xf7,
        ],
    ),
    (
        PHYSICS_MOVED,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x48, 0x8b, 0x41, 0x8, 0x48, 0x89, 0xc2, 0x48,
            0x83, 0xe2,
        ],
    ),
    (
        SEAT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0xbf, 0xfd, 0xff, 0xff, 0xff, 0x48, 0x85, 0xc9,
            0x74, 0x2e,
        ],
    ),
    (
        SIT,
        &[
            0x56, 0x48, 0x83, 0xec, 0x40, 0x83, 0x79, 0x10, 0x0, 0x48, 0x89, 0xce, 0x78, 0x62,
            0x48, 0x8d,
        ],
    ),
    (
        FREEZE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x0, 0x48, 0x89, 0xce, 0x78,
            0x39, 0x48,
        ],
    ),
    (
        RIDER,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x8b, 0xb9, 0x9c, 0x0, 0x0, 0x0, 0x48, 0x89, 0xce,
            0x89,
        ],
    ),
    (
        GET_OUT,
        &[
            0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x40, 0x48, 0x8b, 0x79,
            0x8, 0x48,
        ],
    ),
    (
        HAND_OVER,
        &[
            0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x85, 0xC9, 0x75, 0x06, 0x48, 0x83, 0xC4, 0x20,
            0x5E, 0xC3, 0xF6, 0xC2, 0x02, 0x75, 0x0B, 0x48, 0x89, 0xCE, 0xE8, 0x13, 0, 0, 0, 0x48,
            0x89, 0xF1, 0x48, 0x83, 0xC4, 0x20, 0x5E, 0xE9, 0x06, 0xFE, 0x1F, 0xFB,
        ],
    ),
    (SCRIPTS, &[0xe9, 0x0b, 0x00, 0x00, 0x00, 0xcc, 0xcc, 0xcc]),
    (
        SCRIPTS_BODY,
        &[0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x48, 0x8d, 0x0d],
    ),
    (
        SET_CLOCK_TIME,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x36, 0x48, 0x8d, 0x3d, 0x2a, 0xdb, 0xdf, 0x06,
        ],
    ),
    (
        START_PLAYER_TELEPORT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x58, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xcf, 0x78,
            0x70, 0x48, 0x8d, 0x35, 0x9a, 0xb1, 0x5c, 0x06,
        ],
    ),
    (
        UPDATE_PLAYER_TELEPORT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x31, 0x48, 0x8d, 0x3d, 0x5a, 0x98, 0x5c, 0x06,
        ],
    ),
    (
        PLACE,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xEC, 0xE8, 0, 0, 0, 0xC5, 0x78, 0x29, 0x9C, 0x24,
        ],
    ),
    (
        IS_PLAYER,
        &[
            0x89, 0xC8, 0x25, 0, 0, 0x3E, 0, 0x3D, 0, 0, 0x06, 0, 0x75, 0x1E, 0x81, 0xE1,
        ],
    ),
    (
        VEHICLE,
        &[
            0x48, 0x83, 0xEC, 0x28, 0xE8, 0x27, 0, 0, 0, 0x48, 0x85, 0xC0, 0x74, 0x0F, 0xF6, 0x40,
            0x10, 0x20, 0x74, 0x09, 0x48, 0x8B, 0x80, 0x98,
        ],
    ),
    (
        DEFINITION,
        &[
            0x56, 0x44, 0x8b, 0x05, 0xf8, 0x3b, 0x8e, 0x02, 0x45, 0x85, 0xc0, 0x0f, 0x84, 0x95,
            0x00, 0x00, 0x00,
        ],
    ),
    (
        PERSON_OF,
        &[
            0x48, 0x85, 0xc9, 0x74, 0x5f, 0x8b, 0x91, 0xb0, 0x01, 0x00, 0x00, 0x48, 0x81, 0xfa,
            0xff, 0xff, 0x01, 0x00,
        ],
    ),
    (
        BRING,
        &[
            0x88, 0x91, 0xd9, 0x00, 0x00, 0x00, 0x48, 0x8b, 0x41, 0x48, 0x48, 0x85, 0xc0, 0x0f,
            0x84, 0x0d, 0x00, 0x00, 0x00,
        ],
    ),
    (
        SWITCH,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83,
            0xec, 0x28,
        ],
    ),
    (
        SWITCHER,
        &[
            0xb8, 0x58, 0x01, 0x00, 0x00, 0x48, 0x03, 0x05, 0x0c, 0x4e, 0x44, 0x05, 0xc3,
        ],
    ),
    (
        PLAYED,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0xe8, 0xa6, 0xb5, 0x3b, 0xfe, 0x31, 0xf6, 0x48, 0x85,
            0xc0, 0x74, 0x16,
        ],
    ),
    (
        AVAILABLE,
        &[
            0x48, 0x8b, 0x05, 0x81, 0xbb, 0x55, 0x06, 0x48, 0x85, 0xc0, 0x74, 0x07, 0x8a, 0x80,
            0x3c, 0x01, 0x00, 0x00,
        ],
    ),
    (
        HANDLE,
        &[
            0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x38, 0xc5, 0xf8, 0x57, 0xc0, 0x48,
            0x89, 0xd6,
        ],
    ),
    (
        SET_INVINCIBLE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x39, 0x48, 0x8d, 0x3d, 0x5a, 0x01, 0xec, 0x06,
        ],
    ),
    (
        SET_CALM,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x39, 0x48, 0x8d, 0x3d, 0x1a, 0xe8, 0xef, 0x05,
        ],
    ),
    (
        NEWS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x89, 0xd6, 0x48, 0x89, 0xcf, 0xe8, 0x00, 0x61,
            0x73, 0xff,
        ],
    ),
    (
        NEWS_END,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x8d, 0x05, 0x64, 0x9f, 0xf6, 0x00, 0x48, 0x89,
            0xce, 0x48, 0x89, 0x01,
        ],
    ),
    (HOURS, &[0x8b, 0x05, 0x9a, 0x9c, 0xe7, 0x06, 0xc3]),
    (MINUTES, &[0x8b, 0x05, 0xae, 0x9c, 0xe7, 0x06, 0xc3]),
    (SECONDS, &[0x8b, 0x05, 0xd2, 0x9c, 0xe7, 0x06, 0xc3]),
    (
        LOOK_OF,
        &[0x48, 0x83, 0xec, 0x28, 0xe8, 0x77, 0xd2, 0x90, 0x04, 0x48],
    ),
    (
        PAINT_OF,
        &[
            0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d, 0x00, 0x00, 0x04, 0x00,
        ],
    ),
    (
        PAINT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x35,
        ],
    ),
    (
        NEW_LIST,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce,
            0x78, 0x33,
        ],
    ),
    (
        COPY_WORN,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3f,
        ],
    ),
    (
        END_LIST,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x27,
        ],
    ),
    (
        LIST,
        &[
            0x0f, 0xb7, 0xc1, 0x3b, 0x05, 0x3b, 0x10, 0x13, 0x05, 0x73, 0x21, 0xc1, 0xe0, 0x07,
            0x48,
        ],
    ),
    (
        ADD_WORN,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83,
            0xec, 0x28,
        ],
    ),
    (
        ADD_MARKS,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83,
            0xec, 0x28,
        ],
    ),
    (
        BUILD,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xec, 0xa8,
        ],
    ),
    (
        WEAR,
        &[
            0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec, 0x80, 0x00, 0x00, 0x00,
        ],
    ),
    (
        HELD,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x40, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce,
            0x78, 0x4b,
        ],
    ),
    (
        OBJECT_BY,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0xe8, 0xf6, 0xb6, 0x0f, 0xff, 0x48, 0x85, 0xc0, 0x74,
            0x1e, 0x48,
        ],
    ),
    (
        OBJECT_ORDER,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x48, 0x89, 0xd6, 0xba, 0xff, 0xff, 0x3f, 0x00,
            0x48, 0x89,
        ],
    ),
    (
        OBJECT_SEND,
        &[
            0x48, 0x81, 0xec, 0xb8, 0x00, 0x00, 0x00, 0x4c, 0x8b, 0x94, 0x24, 0xe0, 0x00, 0x00,
            0x00, 0x48,
        ],
    ),
    (
        OBJECT_ROOM,
        &[
            0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec, 0xf8, 0x00, 0x00,
            0x00, 0x44,
        ],
    ),
    (
        COLLISION,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x49, 0x48,
        ],
    ),
    (
        STORE_NEAR,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x52, 0x48,
        ],
    ),
    (
        STORE_STATE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x35, 0x48,
        ],
    ),
    (
        STORE_HAS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x33, 0x48,
        ],
    ),
    (
        STORE_READ,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x38, 0x48,
        ],
    ),
    // world
    (
        hook_world::KEY_OF,
        &[
            0x48, 0x83, 0xec, 0x38, 0xc5, 0xf8, 0x28, 0x01, 0x48, 0x89, 0xd0, 0x48, 0x8d, 0x54,
            0x24, 0x20,
        ],
    ),
    (
        hook_world::CHARACTER_BY,
        &[
            0x48, 0x83, 0xec, 0x28, 0xe8, 0xe7, 0x3e, 0x77, 0x04, 0x48, 0x85, 0xc0, 0x75, 0x07,
            0x31, 0xc0,
        ],
    ),
    (
        hook_world::SEEN,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x39, 0x48,
        ],
    ),
    (
        hook_world::SET_LOOTED,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x39, 0x48,
        ],
    ),
    (
        hook_world::STORE_WRITE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x38, 0x48,
        ],
    ),
    (
        hook_player::CONTROL,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83,
            0xec, 0x68,
        ],
    ),
    (
        hook_player::ATTACH,
        &[
            0x44, 0x8b, 0x81, 0x9c, 0x00, 0x00, 0x00, 0x49, 0x89, 0xd1, 0x48, 0x89, 0xca, 0x48,
            0x8b, 0x0d,
        ],
    ),
    (
        hook_player::DETACH,
        &[
            0xe9, 0x0b, 0x00, 0x00, 0x00, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc,
            0xcc, 0xcc,
        ],
    ),
    (
        hook_player::MAKE_PART,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83,
            0xec, 0x78,
        ],
    ),
    (
        hook_player::END_PART,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x89, 0xd7, 0x48, 0x89, 0xce, 0xe8, 0x7f,
            0x03, 0x00,
        ],
    ),
    (
        hook_player::POOL_USE,
        &[
            0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xd7,
            0x48, 0x2b,
        ],
    ),
    (
        hook_player::SIGNED_IN,
        &[
            0x48, 0x83, 0xec, 0x28, 0xe8, 0x17, 0x00, 0x00, 0x00, 0x31, 0xc9, 0x48, 0x8d, 0x15,
            0x46, 0x05,
        ],
    ),
    (
        hook_player::NAME_PART,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x48, 0x85, 0xd2, 0x0f, 0x84, 0xa6, 0x00, 0x00,
            0x00, 0xc5,
        ],
    ),
    (
        hook_player::PLAYER_PART,
        &[
            0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d, 0x00, 0x00, 0x06, 0x00, 0x75, 0x3a,
            0x81, 0xe1,
        ],
    ),
    (
        hook_player::AT_THIS_PC,
        &[
            0x81, 0xe1, 0xff, 0xff, 0x01, 0x00, 0x81, 0xf9, 0xff, 0xff, 0x01, 0x00, 0x74, 0x13,
            0x48, 0x8b,
        ],
    ),
    (
        hook_player::EITHER_PLAYER,
        &[
            0x81, 0xe1, 0xff, 0xff, 0x01, 0x00, 0x81, 0xf9, 0xff, 0xff, 0x01, 0x00, 0x74, 0x10,
            0x48, 0x8b,
        ],
    ),
    (
        hook_player::POLICE_PART,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x50, 0x8b, 0x99, 0x9c, 0x00, 0x00, 0x00, 0x48,
            0x8b, 0x3d,
        ],
    ),
    (
        hook_player::CHANGE,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xec, 0x78,
        ],
    ),
    (
        hook_player::END,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x0f, 0xb6, 0x41, 0x30, 0x83, 0xf8, 0x04, 0x75, 0x0c,
            0x31, 0xd2,
        ],
    ),
    (
        hook_player::LEAVE,
        &[
            0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x38, 0x4c, 0x89, 0xcf, 0x44, 0x89, 0xc5,
            0x89, 0xd3,
        ],
    ),
    (
        hook_player::WATCH,
        &[
            0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28, 0x8b, 0xb2, 0x9c, 0x00, 0x00,
            0x00, 0x48,
        ],
    ),
    (
        hook_player::CAN_WATCH,
        &[
            0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d, 0x00, 0x00, 0x06, 0x00, 0x75, 0x31,
            0x81, 0xe1,
        ],
    ),
    (
        hook_player::MAY_WATCH,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x78, 0xc5, 0xf8, 0x29, 0x74, 0x24, 0x60, 0x4c, 0x39,
            0xc2, 0x74,
        ],
    ),
    (
        hook_player::DO_WATCH,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28, 0x48,
            0x89, 0xcf,
        ],
    ),
    (
        FLEE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x48, 0x48,
        ],
    ),
    (
        SPRAY,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xec, 0x98,
        ],
    ),
    (
        BONE_PART,
        &[
            0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28, 0x48, 0x89, 0xce, 0x48, 0x89,
            0xd1, 0x44,
        ],
    ),
    (
        BONE_PLACE,
        &[
            0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x38, 0x0f, 0xb6,
            0x42, 0x30,
        ],
    ),
    (
        CLOTH,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0xb8, 0x38,
            0x84, 0x00,
        ],
    ),
    (
        FIST_TARGET,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x61, 0x48,
        ],
    ),
    (
        FIGHT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x58, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x5a, 0x48,
        ],
    ),
    (
        TOUCH,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x4a, 0x48,
        ],
    ),
    (
        ADD_REQUEST,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xec, 0x28,
        ],
    ),
    (
        ADD_ITEM,
        &[
            0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0xa8, 0x01, 0x00, 0x00, 0x48, 0x89,
            0xcb, 0x48,
        ],
    ),
    (
        TAKE_UP,
        &[
            0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x48, 0x83, 0x79,
            0x10, 0x00,
        ],
    ),
    (
        DROPS_GUNS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x39, 0x48,
        ],
    ),
    (
        POSE_MADE,
        &[
            0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28, 0x48, 0x89, 0xd7, 0x48, 0x8b,
            0x52, 0x40,
        ],
    ),
    (
        MIND,
        &[
            0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d, 0x00, 0x00, 0x06, 0x00, 0x75, 0x3a,
            0x81, 0xe1,
        ],
    ),
    (
        NAME_MARK,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x8a, 0x81, 0x4b, 0x01, 0x00, 0x00, 0x48,
            0x89, 0xd7,
        ],
    ),
    (
        SHOWN_NAME,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0xe8, 0xd5, 0x7e, 0xe8, 0x02, 0x48, 0x89, 0xc6,
            0x31, 0xc0,
        ],
    ),
    (
        TEXT_OF,
        &[
            0x48, 0x83, 0xec, 0x28, 0x41, 0x89, 0xd0, 0x89, 0xca, 0x48, 0x8d, 0x4c, 0x24, 0x20,
            0x48, 0xb8,
        ],
    ),
    (
        BODY_PART,
        &[
            0xb8, 0x11, 0x05, 0x00, 0x00, 0x48, 0x8d, 0x15, 0x14, 0x9a, 0xd9, 0x05, 0xc4, 0xe2,
            0x78, 0xf7,
        ],
    ),
    (
        HANG_SOFT,
        &[
            0x48, 0x85, 0xc9, 0x74, 0x0d, 0xf6, 0x81, 0x6e, 0x02, 0x00, 0x00, 0x02, 0x0f, 0x85,
            0x6e, 0x27,
        ],
    ),
    (
        HANGS_ON,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x4a, 0x48,
        ],
    ),
    (
        COME_OFF,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x41, 0x48,
        ],
    ),
    (
        hook_guns::OWNED,
        &[
            0x48, 0x83, 0xec, 0x28, 0xe8, 0x17, 0x00, 0x00, 0x00, 0x48, 0x85, 0xc0, 0x74, 0x09,
            0x48, 0x8b,
        ],
    ),
    (
        hook_guns::OWN_ONE,
        &[
            0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0xa8, 0x01, 0x00, 0x00, 0x48, 0x89,
            0xcb, 0x48,
        ],
    ),
    (
        hook_guns::TAKE_GUN,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x43, 0x48,
        ],
    ),
    (
        hook_guns::AMMO,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3e, 0x48,
        ],
    ),
    (
        hook_guns::SET_AMMO,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3d, 0x48,
        ],
    ),
    (
        IS_MALE,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x56,
            0x48, 0x8d,
        ],
    ),
    (
        MAX_PASSENGERS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3b, 0x48,
        ],
    ),
    (
        FREE_SEAT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3f, 0x48,
        ],
    ),
    (
        SEAT_AHEAD,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3b, 0x48,
        ],
    ),
    (
        JACKING,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x56,
            0x48, 0x8d,
        ],
    ),
    (
        ANSWERS_THREAT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x0f,
            0x88, 0x85,
        ],
    ),
    (
        ANSWERS_GREETING,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x0f,
            0x88, 0x85,
        ],
    ),
    (
        THREATENED,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x56,
            0x48, 0x8d,
        ],
    ),
    (
        INTIMIDATED,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x56,
            0x48, 0x8d,
        ],
    ),
    (
        BEING_JACKED,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x56,
            0x48, 0x8d,
        ],
    ),
    (
        BEING_ARRESTED,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x4b,
            0x48, 0x8d,
        ],
    ),
    (
        CUFFED,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x56,
            0x48, 0x8d,
        ],
    ),
    (
        STEALTH_KILLED,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x56,
            0x48, 0x8d,
        ],
    ),
    (
        STUNNED,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x5c, 0x48,
        ],
    ),
    (
        CARRIES,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x5c, 0x48,
        ],
    ),
    (
        FALLS,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x56,
            0x48, 0x8d,
        ],
    ),
    (
        RAGDOLL,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3c, 0x48,
        ],
    ),
    (
        SHOOTS,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x56,
            0x48, 0x8d,
        ],
    ),
    (
        GRAPPLED,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x56,
            0x48, 0x8d,
        ],
    ),
    (
        GRAPPLES,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x56,
            0x48, 0x8d,
        ],
    ),
    (
        SPEAKS,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x56,
            0x48, 0x8d,
        ],
    ),
    (
        STATUS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x2a, 0x48,
        ],
    ),
    (
        BOOT_OF,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x48, 0x89, 0xd6, 0x48, 0x89, 0xcf, 0xc7, 0x02,
            0xff, 0xff,
        ],
    ),
    (
        POSES,
        &[
            0x48, 0x83, 0xec, 0x28, 0xe8, 0x17, 0x00, 0x00, 0x00, 0x48, 0x85, 0xc0, 0x74, 0x09,
            0x48, 0x8b,
        ],
    ),
    (
        SET_VELOCITY,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x40, 0x48,
        ],
    ),
    (
        TUNE_CAR,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xd6, 0xe8, 0x63, 0x45, 0xec, 0xff, 0x48,
            0x85, 0xc0,
        ],
    ),
    (
        MAY_DENT,
        &[
            0x48, 0x83, 0xec, 0x28, 0x48, 0x85, 0xc9, 0x74, 0x2e, 0xf6, 0x81, 0x54, 0x01, 0x00,
            0x00, 0x01,
        ],
    ),
    (
        REAL_TIME,
        &[
            0x8b, 0x05, 0x92, 0x2e, 0x8d, 0x0a, 0xc3, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc,
            0xcc, 0xcc,
        ],
    ),
    (
        GO_LIMP,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x5e, 0x48,
        ],
    ),
    (
        OFF_BASE,
        &[
            0x55, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x89, 0xe5, 0x48, 0x8b, 0x81, 0xa8, 0x01,
            0x00, 0x00,
        ],
    ),
    (
        FRAME_TIME,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x1e,
            0xe8, 0xcd,
        ],
    ),
    (
        GROUND_LOADED,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3c, 0x48,
        ],
    ),
    (
        PASS_THROUGH,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x48, 0x48,
        ],
    ),
    (
        GRIP,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x37, 0x48,
        ],
    ),
    (
        ON_THE_HOOK,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x40, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce,
            0x78, 0x47,
        ],
    ),
    (
        HOLDS,
        &[
            0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d, 0x00, 0x00, 0x04, 0x00, 0x75, 0x23,
            0x81, 0xe1,
        ],
    ),
    (
        hook_tiny::NEWS,
        &[
            0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x80, 0x3d, 0xf6,
            0x66, 0xf4,
        ],
    ),
    (
        hook_tiny::HOLD[0],
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xec, 0x88,
        ],
    ),
    (
        hook_tiny::HOLD[1],
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x30,
            0x8a, 0x81,
        ],
    ),
    (
        hook_tiny::HOLD[2],
        &[
            0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x20, 0x48, 0x8b, 0xb9, 0x88,
            0x00, 0x00,
        ],
    ),
    (
        hook_tiny::THREAD_NOW,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x48, 0x8d, 0x7c, 0x24, 0x2c, 0x48, 0x89,
            0xce, 0x48,
        ],
    ),
    (
        hook_tiny::THREAD,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x85, 0xc9, 0x75, 0x08, 0x31, 0xc0, 0x48, 0x83, 0xc4,
            0x20, 0x5e,
        ],
    ),
    (
        WINDOW_DOWN,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x35, 0x48,
        ],
    ),
    (
        WINDOW_UP,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x35, 0x48,
        ],
    ),
    (
        PANES_OF,
        &[
            0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d, 0x00, 0x00, 0x04, 0x00, 0x75, 0x23,
            0x81, 0xe1,
        ],
    ),
    (
        PANE_MOVES,
        &[
            0x8d, 0x42, 0xad, 0x83, 0xf8, 0x0b, 0x77, 0x0c, 0x89, 0xd0, 0x48, 0x29, 0xc1, 0x8a,
            0x81, 0x2a,
        ],
    ),
    (
        PANE_NAME,
        &[
            0x83, 0xc1, 0xad, 0x31, 0xc0, 0x83, 0xf9, 0x03, 0x77, 0x0c, 0x89, 0xc8, 0x48, 0x8d,
            0x15, 0x0d,
        ],
    ),
    (
        PANE_MOVER,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0xe8, 0x36, 0x00, 0x00, 0x00, 0x48, 0x85, 0xc0, 0x74,
            0x22, 0x4c,
        ],
    ),
    (
        SAYS,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x56,
            0x48, 0x8d,
        ],
    ),
    (
        GROAN,
        &[
            0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x58, 0x48, 0x89, 0xce, 0x4c, 0x89, 0xc7,
            0x48, 0x89,
        ],
    ),
    (
        PLAY_PAIN,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x42, 0x48,
        ],
    ),
    (
        JACKED,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x56,
            0x48, 0x8d,
        ],
    ),
    (
        RELEASE_HOOK,
        &[
            0x56, 0x53, 0x48, 0x83, 0xec, 0x28, 0x89, 0xd3, 0xe8, 0xc3, 0x73, 0x5e, 0x01, 0x48,
            0x85, 0xc0,
        ],
    ),
    (
        PICKUP_PART,
        &[
            0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d, 0x00, 0x00, 0x08, 0x00, 0x75, 0x23,
            0x81, 0xe1,
        ],
    ),
    (
        MAY_TAKE,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0xb8, 0x18,
            0x12, 0x00,
        ],
    ),
    (
        CAMERA_ACTIVE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x31, 0x48,
        ],
    ),
    (
        CAMERA_SHOWN,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x31, 0x48,
        ],
    ),
    (
        GRIP_OTHER,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x61, 0x48,
        ],
    ),
    (
        hook_world::STORE_ACT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x62, 0x48,
        ],
    ),
    (
        hook_world::STORE_PART,
        &[
            0x83, 0xfa, 0x01, 0x75, 0x1a, 0x0f, 0xb7, 0x51, 0x58, 0xb8, 0x50, 0x00, 0x00, 0x00,
            0x44, 0x39,
        ],
    ),
    (
        hook_world::HANDS_UP,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x58, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x51, 0x48,
        ],
    ),
    (
        SCRIPT_RESOURCES,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x48, 0x8d, 0x74, 0x24, 0x2c, 0x48, 0x89, 0xf1, 0xe8,
            0xde, 0xd0,
        ],
    ),
    (
        CAMERAS_THERE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x31, 0x48,
        ],
    ),
    (
        CAMERAS_COMING,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x31, 0x48,
        ],
    ),
    (
        LOAD_CAMERAS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x27, 0x48,
        ],
    ),
    (
        CAMERA_KIND,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x8b, 0x05, 0xe4, 0x71, 0x99, 0x09, 0x48, 0x89,
            0xd6, 0x41,
        ],
    ),
    (
        DOOR_SWING,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x45, 0x48,
        ],
    ),
    (
        DOOR_CLOSE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x3d, 0x48,
        ],
    ),
    (
        hook_world::STORE_ROB,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x2b, 0x48,
        ],
    ),
    (
        SET_MADE_FOR,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x8b, 0x81, 0xe8, 0x00, 0x00, 0x00, 0x48,
            0x89, 0xce,
        ],
    ),
    (TO_SET_MADE_FOR, &[0xe9, 0x0b, 0x00, 0x00, 0x00]),
    (
        SET_CAR_MADE_FOR,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x8b, 0x81, 0xe8, 0x00, 0x00, 0x00, 0x41,
            0xb8, 0x12,
        ],
    ),
    (
        hook_engine::MOTOR,
        &[
            0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x28, 0x48, 0x8b,
            0x41, 0x10,
        ],
    ),
    (
        hook_engine::SOUNDS_OF,
        &[
            0xe9, 0x0b, 0x00, 0x00, 0x00, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc,
            0xcc, 0xcc,
        ],
    ),
    (
        hook_locks::DOORS_OF,
        &[
            0xb8, 0x11, 0x05, 0x00, 0x00, 0x48, 0x8d, 0x15, 0x24, 0xbc, 0xd0, 0x05, 0xc4, 0xe2,
            0x78, 0xf7,
        ],
    ),
    (
        hook_locks::SET_LOCK,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x35, 0x48,
        ],
    ),
    (
        hook_locks::OWNED,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x39, 0x48,
        ],
    ),
    (
        hook_locks::HALT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x4c, 0x48,
        ],
    ),
    (
        hook_locks::NO_HALT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x32, 0x48,
        ],
    ),
    (
        hook_locks::WAILS,
        &[
            0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x28, 0x44, 0x8b,
            0x3d, 0x6d,
        ],
    ),
    (
        hook_locks::HAS_ALARM,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x39, 0x48,
        ],
    ),
    (
        hook_locks::SET_OFF,
        &[
            0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x30, 0x48, 0x85, 0xc9, 0x74,
            0x6c, 0x89,
        ],
    ),
    (
        hook_locks::SILENCE,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x84, 0xd2, 0x75, 0x0f, 0x31, 0xd2, 0x45, 0x31, 0xc0,
            0x48, 0x83,
        ],
    ),
    (
        hook_screens::IS_OPEN,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x89, 0xce, 0xe8, 0x24, 0x6a, 0xd0, 0xfb, 0x48, 0x85,
            0xc0, 0x74,
        ],
    ),
    (
        hook_screens::SET_RAIN,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x29, 0x48,
        ],
    ),
    (
        hook_screens::SET_WIND,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x29, 0x48,
        ],
    ),
    (
        hook_screens::SET_WATER,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x29, 0x48,
        ],
    ),
    (
        hook_screens::SET_WAVES,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x29, 0x48,
        ],
    ),
    (
        hook_screens::SET_DATE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x2e, 0x48,
        ],
    ),
    (
        hook_scenes::READ_LOCK,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec,
            0x30, 0x48,
        ],
    ),
    (
        hook_scenes::READ_DONE,
        &[
            0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x28, 0x48, 0x8b,
            0x79, 0x18,
        ],
    ),
    (
        hook_fire::MAKE_WEAPON,
        &[
            0x48, 0x83, 0xec, 0x38, 0x45, 0x31, 0xc0, 0x48, 0x83, 0xfa, 0x01, 0x49, 0x89, 0xd1,
            0xba, 0x01,
        ],
    ),
    (
        hook_fire::FLASH,
        &[
            0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x78, 0x31, 0xff, 0x83, 0xba, 0xd0,
            0x00, 0x00,
        ],
    ),
    (
        hook_fire::FLASH_BONES,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x48, 0x89, 0xce, 0x48, 0x8b, 0x89, 0x40,
            0x03, 0x00,
        ],
    ),
    (
        hook_fire::FITTING,
        &[
            0x56, 0x57, 0x53, 0x4c, 0x8b, 0x0d, 0x1e, 0x37, 0x46, 0x0a, 0x4d, 0x85, 0xc9, 0x0f,
            0x94, 0xc0,
        ],
    ),
    (
        hook_fire::ABLE,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28, 0x85,
            0xc9, 0x74,
        ],
    ),
    (
        hook_fire::LIGHT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x39, 0x48,
        ],
    ),
    (
        hook_fit::FIT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x35, 0x48,
        ],
    ),
    (
        hook_fit::TAKE_OFF,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x35, 0x48,
        ],
    ),
    (
        hook_hands::CHUTE,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x85, 0xc9, 0x74, 0x30, 0x48, 0x89, 0xce, 0x8b,
            0x89, 0x9c,
        ],
    ),
    (
        hook_noise::NEW_FIRE,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xec, 0x18,
        ],
    ),
    (
        hook_noise::NO_FIRE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x37, 0x48,
        ],
    ),
    (
        hook_noise::GET_SET,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xec, 0x98,
        ],
    ),
    (
        hook_noise::LOAD_SET,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x89, 0xce, 0xe8, 0x64, 0xe3, 0xc4, 0xfb, 0x48, 0x89,
            0x05, 0x85,
        ],
    ),
    (
        hook_noise::HAS_SET,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x89, 0xce, 0xe8, 0x24, 0xe3, 0xc4, 0xfb, 0x89, 0xf1,
            0x48, 0x89,
        ],
    ),
    (
        hook_noise::END_SET,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x89, 0xce, 0xe8, 0x44, 0x7b, 0x99, 0xff, 0x48, 0x89,
            0x05, 0x65,
        ],
    ),
    (
        hook_noise::NEW_SOUND,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x4c, 0x89, 0xc6, 0x89, 0xd7, 0x89, 0xcb,
            0xe8, 0xed,
        ],
    ),
    (
        hook_noise::PLAY_SOUND,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x48, 0x89, 0xd6, 0x89, 0xcf, 0xe8, 0xc0, 0xbe,
            0x27, 0xfc,
        ],
    ),
    (
        hook_noise::STOP_SOUND,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x89, 0xd6, 0x89, 0xcf, 0xe8, 0x21, 0xfc, 0xec,
            0xfc, 0x48,
        ],
    ),
    (
        hook_noise::END_SOUND,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x89, 0xce, 0xe8, 0xb4, 0xe3, 0xc4, 0xfb, 0x48, 0x89,
            0x05, 0xdd,
        ],
    ),
    (
        hook_noise::PLAYS,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x89, 0xce, 0xe8, 0x34, 0xfa, 0xec, 0xfc, 0x48, 0x89,
            0x05, 0x5d,
        ],
    ),
    (
        PANES_NEWS,
        &[
            0x8a, 0x81, 0x52, 0x05, 0x00, 0x00, 0xc6, 0x81, 0x52, 0x05, 0x00, 0x00, 0x01, 0x80,
            0xb9, 0x51,
        ],
    ),
    (
        TAKE_IT,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83,
            0xec, 0x68,
        ],
    ),
    (
        hook_click::WHICH,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xec, 0x38,
        ],
    ),
    (
        hook_click::PLAY,
        &[
            0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0xc0, 0x03, 0x00, 0x00,
            0x48, 0x8d,
        ],
    ),
    (
        hook_click::PLAIN,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x48, 0x89, 0xcf, 0x8b, 0x49, 0x04, 0x48,
            0x89, 0xd6,
        ],
    ),
    (
        hook_click::HOW,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0xc5, 0xfa, 0x10, 0x0d, 0x5a, 0x3e, 0xd1, 0x00,
            0xc5, 0xf8,
        ],
    ),
    (
        hook_fire::LOUD,
        &[
            0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0x18, 0x01, 0x00, 0x00, 0x48, 0x85,
            0xc9, 0x0f,
        ],
    ),
    (
        hook_fire::ABOUT,
        &[
            0x56, 0x85, 0xc9, 0x0f, 0x84, 0x59, 0x01, 0x00, 0x00, 0x48, 0x8b, 0x15, 0xa0, 0x17,
            0x78, 0x0a,
        ],
    ),
    (
        ARRESTED,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x85, 0xc9, 0x74, 0x38, 0x8b, 0xb1, 0x9c, 0x00,
            0x00, 0x00,
        ],
    ),
    (
        hook_scenes::SCENE_LOAD,
        &[
            0x56, 0x48, 0x83, 0xec, 0x40, 0x48, 0x8d, 0x74, 0x24, 0x28, 0x48, 0x89, 0xca, 0x48,
            0x89, 0xf1,
        ],
    ),
    (
        hook_scenes::SCENE_LOADED,
        &[
            0x56, 0x48, 0x83, 0xec, 0x40, 0x48, 0x8d, 0x74, 0x24, 0x28, 0x48, 0x89, 0xca, 0x48,
            0x89, 0xf1,
        ],
    ),
    (
        hook_scenes::SCENE_START,
        &[
            0x56, 0x48, 0x83, 0xec, 0x40, 0x48, 0x8d, 0x74, 0x24, 0x28, 0x48, 0x89, 0xca, 0x48,
            0x89, 0xf1,
        ],
    ),
    (
        hook_scenes::SCENE_ABORT,
        &[
            0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x48, 0x4c, 0x8d, 0x74, 0x24, 0x30,
            0x89, 0xd7,
        ],
    ),
    (
        hook_scenes::SCENE_PAUSE,
        &[
            0x56, 0x53, 0x48, 0x83, 0xec, 0x38, 0x48, 0x8d, 0x74, 0x24, 0x20, 0x89, 0xd3, 0x48,
            0x89, 0xca,
        ],
    ),
    (
        hook_scenes::SCENE_RATE,
        &[
            0x56, 0x48, 0x83, 0xec, 0x50, 0xc5, 0xf8, 0x29, 0x74, 0x24, 0x40, 0x48, 0x8d, 0x74,
            0x24, 0x28,
        ],
    ),
    (
        hook_scenes::SCENE_PUT,
        &[
            0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x68, 0x4c, 0x8d, 0x74, 0x24, 0x28,
            0x48, 0x89,
        ],
    ),
    (
        hook_scenes::SCENE_PLACE,
        &[
            0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0xc8, 0x00, 0x00, 0x00, 0xc5, 0x78,
            0x29, 0x8c,
        ],
    ),
    (
        hook_scenes::SCENE_GIVE,
        &[
            0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x50, 0x4c, 0x8d, 0x74, 0x24,
            0x38, 0x89,
        ],
    ),
    (
        hook_scenes::SCENE_HOLDER,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce, 0xe8, 0xb3, 0xf3, 0xf2, 0xfd, 0x48,
            0x8d, 0x05,
        ],
    ),
    (
        hook_scenes::SCENE_MAKE,
        &[
            0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x50, 0xc7, 0x42, 0x24, 0x01, 0x00, 0x00, 0x00,
            0x48, 0x89,
        ],
    ),
    (
        hook_scenes::SCENE_KEEP,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x89, 0xce, 0x48, 0x8d, 0x15, 0x9a, 0x0a, 0xae, 0x07,
            0x48, 0x8d,
        ],
    ),
    (
        hook_scenes::SCENE_LET_GO,
        &[
            0x56, 0x48, 0x83, 0xec, 0x30, 0x89, 0xce, 0x48, 0x8d, 0x15, 0xba, 0xd0, 0x27, 0x07,
            0x48, 0x8d,
        ],
    ),
    (
        hook_scenes::SCENE_READ,
        &[
            0x65, 0x48, 0x8b, 0x04, 0x25, 0x58, 0x00, 0x00, 0x00, 0x48, 0x8b, 0x00, 0x80, 0xb8,
            0x30, 0x14,
        ],
    ),
    (
        hook_scenes::SCENE_READ_DONE,
        &[
            0x65, 0x48, 0x8b, 0x04, 0x25, 0x58, 0x00, 0x00, 0x00, 0x48, 0x8b, 0x00, 0x80, 0xb8,
            0x30, 0x14,
        ],
    ),
    (
        hook_keep::STEP,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xec, 0x38,
        ],
    ),
    (
        hook_keep::WHOLE,
        &[
            0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x30, 0x44, 0x8a, 0xb4, 0x24,
            0x80, 0x00,
        ],
    ),
    (
        hook_keep::PLACE_ONLY,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83,
            0xec, 0x58,
        ],
    ),
    (
        hook_keep::HEADING_ONLY,
        &[
            0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0x50, 0x01, 0x00, 0x00, 0xc5, 0x78, 0x29, 0xbc,
            0x24, 0x40,
        ],
    ),
    (
        hook_makers::PERSON,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xec, 0x78,
        ],
    ),
    (
        hook_makers::CAR_OF_SOME,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x48, 0x89, 0xcf, 0x0f, 0xb7, 0x09, 0x48, 0x89,
            0xd6, 0x48,
        ],
    ),
    (
        hook_menus::STOPS,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0xf6, 0x41, 0x1d, 0x04, 0x75, 0x06, 0x48, 0x83, 0xc4,
            0x20, 0x5e,
        ],
    ),
    (
        hook_shapes::SHAPES,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec,
            0xf0, 0x00,
        ],
    ),
];

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn K32EnumProcessModules(
        process: *mut c_void,
        out: *mut usize,
        bytes: u32,
        needed: *mut u32,
    ) -> i32;
    fn VirtualQuery(at: *const c_void, to: *mut [u64; 6], size: usize) -> usize;
    fn VirtualAlloc(at: *const c_void, size: usize, kind: u32, protect: u32) -> *mut c_void;
    fn VirtualProtect(at: *const c_void, size: usize, protect: u32, old: *mut u32) -> i32;
    fn FlushInstructionCache(process: *mut c_void, at: *const c_void, size: usize) -> i32;
    fn AddVectoredExceptionHandler(first: u32, handler: Trouble) -> *mut c_void;
}

type Trouble = unsafe extern "system" fn(*const Crash) -> i32;

/// What happened, and the state of the thread it happened to.
#[repr(C)]
struct Crash {
    what: *const Exception,
    thread: *mut u8,
}

#[repr(C)]
struct Exception {
    code: u32,
    flags: u32,
    next: *const Exception,
    at: usize,
}

thread_local! {
    /// While the mod works on this thread, and the game's function it asked for last.
    static BUSY: Cell<bool> = const { Cell::new(false) };
    static ASKED_LAST: Cell<usize> = const { Cell::new(0) };
}

/// Does a piece of the mod's own work. If the game crashes in the middle of
/// it, the log says where.
pub fn busy<T>(work: impl FnOnce() -> T) -> T {
    let before = BUSY.replace(true);
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
    BUSY.set(before);
    done.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

/// Writes it down. If the mod asked for what crashed, that ends there and the
/// game goes on; anything else is as without the mod.
unsafe extern "system" fn trouble(crash: *const Crash) -> i32 {
    const GO_ON: i32 = -1;
    const NO_SUCH_MEMORY: u32 = 0xC000_0005;
    const NO_SUCH_CODE: u32 = 0xC000_001D;
    const MOST: u32 = 12;
    static WRITTEN: AtomicU32 = AtomicU32::new(0);
    let Exception { code, at, .. } = unsafe { &*(*crash).what };
    let ours = matches!(*code, NO_SUCH_MEMORY | NO_SUCH_CODE);
    if ours && BUSY.replace(false) && WRITTEN.fetch_add(1, Ordering::Relaxed) < MOST {
        crate::say(&format!(
            "TROUBLE {code:x} at {:x} of the game, after asking {:x}",
            at.wrapping_sub(BASE.load(Ordering::Relaxed)),
            ASKED_LAST.get()
        ));
    }
    if ours && unsafe { hook_catch::catch((*crash).thread) } {
        BUSY.set(true);
        return GO_ON;
    }
    0
}

const COMMIT_RESERVE: u32 = 0x3000;
const READWRITE: u32 = 0x04;
const EXECUTE_READ: u32 = 0x20;
const EXECUTE_READWRITE: u32 = 0x40;

static BASE: AtomicUsize = AtomicUsize::new(0);

/// For tests that call the functions here without `install`.
#[doc(hidden)]
pub fn stand_at(base: usize) {
    BASE.store(base, Ordering::Release);
    for (at, _, _, back) in fights() {
        back.store(base + at, Ordering::Release);
    }
}

/// What stands in place of a function of the game, for tests.
#[doc(hidden)]
pub fn in_place_of(at: usize) -> Option<usize> {
    fights().iter().find(|f| f.0 == at).map(|f| f.2)
}

/// The game's image, once it is loaded.
pub fn find_game() -> Option<usize> {
    let mut modules = [0usize; 1024];
    let mut needed = 0u32;
    let bytes = size_of_val(&modules) as u32;
    // SAFETY: the buffer and its size match.
    if unsafe {
        K32EnumProcessModules(
            GetCurrentProcess(),
            modules.as_mut_ptr(),
            bytes,
            &mut needed,
        )
    } == 0
    {
        return None;
    }
    let count = (needed as usize / size_of::<usize>()).min(modules.len());
    modules[..count].iter().copied().find(|&base| {
        // SAFETY: a loaded module starts with its headers.
        unsafe {
            let pe = base + (base as *const u8).add(0x3C).cast::<u32>().read_unaligned() as usize;
            let stamp = ((pe + 8) as *const u32).read_unaligned();
            let size = ((pe + 0x50) as *const u32).read_unaligned();
            stamp == TIMESTAMP && size == IMAGE_SIZE
        }
    })
}

/// The functions whose code is not the expected one.
pub fn mismatches(base: usize) -> Vec<usize> {
    let wrong = EXPECTED.iter().filter(|(rva, code)| {
        // SAFETY: inside the image found by `find_game`.
        let found = unsafe { std::slice::from_raw_parts((base + rva) as *const u8, code.len()) };
        !as_loaded(found, code)
    });
    wrong.map(|one| one.0).collect()
}

/// The same code, also after larp loaded it: wherever the game reads what a
/// thread has of its own (`mov ?, gs:[0x58]`), larp puts a call that does the
/// same and fills up with a long nop.
fn as_loaded(found: &[u8], code: &[u8]) -> bool {
    const LONG: usize = 9;
    let reads_own = |c: &[u8]| matches!(c, [0x65, 0x48 | 0x4C, 0x8B, _, 0x25, 0x58, 0, 0, 0]);
    let calls_larp = |c: &[u8]| matches!(c, [0xE8, _, _, _, _, 0x0F, 0x1F, 0x40, 0]);
    let mut at = 0;
    while at < code.len() {
        let whole = at..at + LONG;
        let swapped = code.get(whole.clone()).is_some_and(reads_own)
            && found.get(whole).is_some_and(calls_larp);
        if !swapped && found.get(at) != Some(&code[at]) {
            return false;
        }
        at += if swapped { LONG } else { 1 };
    }
    true
}

/// A page the five-byte jump at `from` can reach.
fn page_near(from: usize, size: usize) -> Option<*mut u8> {
    const STEP: usize = 0x1_0000;
    let start = from & !(STEP - 1);
    (1..0x7000usize)
        .flat_map(|i| [start.checked_sub(i * STEP), start.checked_add(i * STEP)])
        .flatten()
        .find_map(|at| {
            // SAFETY: asks for a free page; null when the place is taken.
            let page = unsafe { VirtualAlloc(at as _, size, COMMIT_RESERVE, READWRITE) };
            (!page.is_null()).then_some(page.cast())
        })
}

/// In place of `HAND_OVER`.
pub type Drawn = unsafe extern "system" fn(*const u8, u8);
/// In place of `SCRIPTS`.
pub type Scripts = unsafe extern "system" fn();

fn jump_to(to: usize) -> Vec<u8> {
    let mut code = vec![0xFF, 0x25, 0, 0, 0, 0];
    code.extend(to.to_le_bytes());
    code
}

/// Where the game's own function for missions goes on.
static OWN_MISSION: AtomicUsize = AtomicUsize::new(0);
/// This game starts nothing by itself: the host's story counts.
static HELD_BACK: AtomicBool = AtomicBool::new(false);
static REFUSALS: AtomicU32 = AtomicU32::new(0);

/// In place of `MISSION`.
unsafe extern "system" fn mission(wish: *const c_void, out: *mut u64) -> u32 {
    if HELD_BACK.load(Ordering::Relaxed) {
        REFUSALS.fetch_add(1, Ordering::Relaxed);
        unsafe { out.write(0) };
        return REFUSED;
    }
    // world: what this game may start by itself, told apart by what it is.
    if !unsafe { hook_world::may_start(wish) } {
        REFUSALS.fetch_add(1, Ordering::Relaxed);
        unsafe { out.write(0) };
        return REFUSED;
    }
    type Own = unsafe extern "system" fn(*const c_void, *mut u64) -> u32;
    let own = OWN_MISSION.load(Ordering::Acquire);
    unsafe { std::mem::transmute::<usize, Own>(own)(wish, out) }
}

/// Whether this game may start missions. Those under way go on.
pub fn hold_missions(hold: bool) {
    HELD_BACK.store(hold, Ordering::Relaxed);
}

/// How many wishes were refused since the last time.
pub fn refusals() -> u32 {
    REFUSALS.swap(0, Ordering::Relaxed)
}

/// Takes the places.
pub fn install(base: usize, drawn: Drawn, scripts: Scripts) -> Result<(), String> {
    let page = page_near(base + HAND_OVER, STUBS).ok_or("no free memory near the game's code")?;
    // SAFETY: `page` is ours, and `STUBS` counts every place.
    unsafe {
        for (i, to) in [drawn as usize, scripts as usize].into_iter().enumerate() {
            let code = jump_to(to);
            std::ptr::copy_nonoverlapping(code.as_ptr(), page.add(i * 64), code.len());
        }
        let code = jump_to(mission as *const () as usize);
        std::ptr::copy_nonoverlapping(code.as_ptr(), page.add(128), code.len());
        // The game's own function: its beginning, then the rest where it is.
        let own = (base + MISSION) as *const u8;
        std::ptr::copy_nonoverlapping(own, page.add(192), MISSION_BEGIN);
        let code = jump_to(base + MISSION + MISSION_BEGIN);
        std::ptr::copy_nonoverlapping(code.as_ptr(), page.add(192 + MISSION_BEGIN), code.len());
        OWN_MISSION.store(page as usize + 192, Ordering::Release);
        for (i, (at, begin, to, back)) in fights().into_iter().enumerate() {
            let (jump, own) = (page.add(256 + i * 128), page.add(320 + i * 128));
            let code = jump_to(to);
            std::ptr::copy_nonoverlapping(code.as_ptr(), jump, code.len());
            std::ptr::copy_nonoverlapping((base + at) as *const u8, own, begin);
            let code = jump_to(base + at + begin);
            std::ptr::copy_nonoverlapping(code.as_ptr(), own.add(begin), code.len());
            back.store(own as usize, Ordering::Release);
        }
        let mut old = 0u32;
        if VirtualProtect(page as _, STUBS, EXECUTE_READ, &mut old) == 0 {
            return Err(format!("stubs: {}", std::io::Error::last_os_error()));
        }
        BASE.store(base, Ordering::Release);
        AddVectoredExceptionHandler(1, trouble);
        for (i, (at, ..)) in fights().into_iter().enumerate() {
            redirect(base + at, page as usize + 256 + i * 128)?;
        }
        hook_player::ask_for_either(base)?;
        redirect(base + MISSION, page as usize + 128)?;
        redirect(base + HAND_OVER, page as usize)?;
        redirect(base + SCRIPTS, page as usize + 64)?;
        crate::say(&hook_tiny::begin_all(base));
        Ok(())
    }
}

/// Who is played, 0 for nobody.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn played() -> u32 {
    unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(u8) -> u32>(PLAYED)(0)
    }
}

/// # Safety
/// `at` is the start of a function on 16 bytes, so its first eight are
/// replaced in one store and no thread sees half a jump.
unsafe fn redirect(at: usize, to: usize) -> Result<(), String> {
    let distance =
        i32::try_from(to as isize - (at as isize + 5)).map_err(|_| "stub too far away")?;
    let mut old = 0u32;
    unsafe {
        let mut code = (at as *const [u8; 8]).read();
        code[0] = 0xE9;
        code[1..5].copy_from_slice(&distance.to_le_bytes());
        if VirtualProtect(at as _, 8, EXECUTE_READWRITE, &mut old) == 0 {
            return Err(format!("game code: {}", std::io::Error::last_os_error()));
        }
        (*(at as *const AtomicU64)).store(u64::from_le_bytes(code), Ordering::SeqCst);
        VirtualProtect(at as _, 8, old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), at as _, 8);
    }
    Ok(())
}

/// The game's own scripts for this frame.
///
/// # Safety
/// Called once by the function in place of `SCRIPTS`.
pub unsafe fn scripts() {
    unsafe { game::<Scripts>(SCRIPTS_BODY)() }
}

/// How scripts call the game.
#[repr(C)]
struct Call {
    args: *mut u64,
    back: *mut u64,
    /// Negative: only asks which function this is.
    kind: i32,
}

/// # Safety
/// `at` is a script function that reads no more than `args`.
unsafe fn call(at: usize, args: &mut [u64]) -> u64 {
    let back = unsafe { call_wide(at, args) };
    back[0]
}

/// The same for one that gives more than a number back.
///
/// # Safety
/// See `call`.
unsafe fn call_wide(at: usize, args: &mut [u64]) -> [u64; 4] {
    // The game writes at most a vector back.
    let mut back = [0u64; 4];
    let mut call = Call {
        args: args.as_mut_ptr(),
        back: back.as_mut_ptr(),
        kind: 0,
    };
    let before = BY_MOD.replace(true);
    let whole = unsafe {
        hook_catch::guarded(at, || {
            type Function = unsafe extern "system" fn(*mut Call);
            let own = game::<Function>(at);
            // What this mod asks for is not counted as what the game did.
            match hook_tiny::past(at) {
                0 => own(&mut call),
                past => std::mem::transmute::<usize, Function>(past)(&mut call),
            }
        })
    };
    BY_MOD.set(before);
    if !whole {
        return [0; 4];
    }
    back
}

/// # Safety
/// Runs in place of `SCRIPTS`, like the two below.
pub unsafe fn set_clock(clock: u32) {
    let [h, m, s] = [clock / 3600, clock / 60 % 60, clock % 60].map(u64::from);
    unsafe { call(SET_CLOCK_TIME, &mut [h, m, s, 0]) };
}

/// Without the vehicle, onto the ground.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn start_teleport([x, y, z]: [f32; 3]) {
    let xy = u64::from(x.to_bits()) | u64::from(y.to_bits()) << 32;
    unsafe {
        call(
            START_PLAYER_TELEPORT,
            &mut [0, xy, z.to_bits().into(), 0, 0, 1, 0, 0, 0],
        )
    };
}

/// True once the player is there.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn teleported() -> bool {
    unsafe { call(UPDATE_PLAYER_TELEPORT, &mut [0, 0]) & 0xFF != 0 }
}

/// The game's lock for script functions.
struct ScriptLock;

impl ScriptLock {
    /// # Safety
    /// See `set_clock`.
    unsafe fn take() -> ScriptLock {
        type Lock = unsafe extern "system" fn(usize);
        unsafe { game::<Lock>(LOCK)(BASE.load(Ordering::Acquire) + SCRIPT_LOCK) };
        ScriptLock
    }
}

impl Drop for ScriptLock {
    fn drop(&mut self) {
        type Lock = unsafe extern "system" fn(usize);
        // SAFETY: taken in `take`.
        unsafe { game::<Lock>(UNLOCK)(BASE.load(Ordering::Acquire) + SCRIPT_LOCK) };
    }
}

/// Nobody else reads or changes the shapes of cars meanwhile, or the parts they
/// are made of. After the script lock, the way script functions do it.
struct PhysicsLock(usize);

impl PhysicsLock {
    /// # Safety
    /// `which` is `PARTS_LOCK` or `SHAPES_LOCK`, in this order. See `set_clock`.
    unsafe fn take(which: usize) -> PhysicsLock {
        type Take = unsafe extern "system" fn(usize);
        let lock = BASE.load(Ordering::Acquire) + which;
        unsafe { game::<Take>(SHAPES_TAKE)(lock) };
        PhysicsLock(lock)
    }
}

impl Drop for PhysicsLock {
    fn drop(&mut self) {
        type Free = unsafe extern "system" fn(*const usize);
        let lock = self.0;
        // SAFETY: taken in `take`.
        unsafe { game::<Free>(SHAPES_FREE)(&lock) };
    }
}

/// The game's own clock, in thousandths of a second. It stands still when the
/// game does.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn game_time() -> i32 {
    unsafe { game::<unsafe extern "system" fn() -> i32>(REAL_TIME)() }
}

/// What the mod has to know about the game in each frame.
#[derive(Clone, Copy)]
pub struct Facts {
    /// The player's person, 0 while there is none.
    pub me: usize,
    /// Who is played.
    pub played: u32,
    pub available: bool,
    /// Seconds of the day.
    pub clock: u32,
    /// The other main character, as the game keeps them.
    pub character: usize,
    /// Their body, 0 while they are not in the world.
    pub person: usize,
}

/// # Safety
/// See `set_clock`.
pub unsafe fn facts() -> Facts {
    type Number = unsafe extern "system" fn() -> u32;
    unsafe {
        let _lock = ScriptLock::take();
        let played = game::<unsafe extern "system" fn(u8) -> u32>(PLAYED)(0);
        let clock = [HOURS, MINUTES, SECONDS]
            .iter()
            .fold(0u32, |sum, at| sum * 60 + game::<Number>(*at)() % 60);
        let mut character = 0;
        let mut person = 0;
        if let Some(other) = other_than(played) {
            type Find = unsafe extern "system" fn(u32) -> *const u8;
            let definition = game::<Find>(DEFINITION)(other);
            if !definition.is_null() {
                character = definition.add(CHARACTER_AT).cast::<usize>().read();
            }
            if character != 0 {
                let body = ((character + BODY_AT) as *const *const u8).read();
                person = game::<unsafe extern "system" fn(*const u8) -> usize>(PERSON_OF)(body);
            }
        }
        Facts {
            me: game::<unsafe extern "system" fn(u8) -> usize>(PLAYER)(0),
            played,
            available: game::<unsafe extern "system" fn() -> u8>(AVAILABLE)() != 0,
            clock: clock % 86_400,
            character,
            person,
        }
    }
}
/// What the story does to the world here, and the stars of `who`.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn world(who: Option<Someone>) -> World {
    let stars = who.map_or(0, |w| unsafe { stars(w.handle) });
    let sky = unsafe { hook_screens::sky() };
    unsafe {
        let _lock = ScriptLock::take();
        let at = |rva: usize| (BASE.load(Ordering::Acquire) + rva) as *const u32;
        let kinds = at(WEATHERS).read();
        let now = at(WEATHER_NOW).cast::<[u32; 2]>().read();
        let weather = now.iter().all(|w| *w < kinds).then(|| {
            type Read = unsafe extern "system" fn(*mut u32, *mut u32, *mut f32);
            let (mut from, mut to, mut part) = (0, 0, 0.0);
            game::<Read>(WEATHER)(&mut from, &mut to, &mut part);
            Weather {
                from,
                to,
                part: part.clamp(0.0, 1.0),
            }
        });
        let goal = goal();
        let shown = !goal.is_null() && goal.add(GOAL_SHOWN).read() != 0;
        let words = (0..if shown { MOST_GOAL } else { 0 })
            .map(|i| goal.add(GOAL_WORDS + i).read())
            .take_while(|b| *b != 0)
            .collect();
        World {
            weather,
            pace: at(PACE).cast::<f32>().read().clamp(0.0, 1.0),
            goal: words,
            stars,
            sky,
        }
    }
}

/// # Safety
/// See `set_clock`.
unsafe fn goal() -> *mut u8 {
    unsafe { game::<unsafe extern "system" fn() -> *mut u8>(GOAL)() }
}

/// This weather, and no other until `free_weather`.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn set_weather(to: Weather) {
    let part = to.part.to_bits().into();
    unsafe { call(SET_WEATHER, &mut [to.from.into(), to.to.into(), part, 1]) };
}

/// # Safety
/// See `set_clock`.
pub unsafe fn free_weather() {
    unsafe { call(HOLD_WEATHER, &mut [0]) };
}

/// # Safety
/// See `set_clock`.
pub unsafe fn set_pace(pace: f32) {
    unsafe { call(SET_PACE, &mut [pace.to_bits().into()]) };
}

/// Shows a goal until another one or none comes.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn show_goal(words: &[u8]) {
    let mut text: Vec<u8> = words.iter().copied().filter(|b| *b != 0).collect();
    text.truncate(MOST_GOAL);
    text.push(0);
    unsafe {
        let _lock = ScriptLock::take();
        let goal = goal();
        if text.len() == 1 || goal.is_null() {
            return;
        }
        game::<unsafe extern "system" fn(*mut u8, *const u8)>(SHOW_GOAL)(goal, text.as_ptr());
        game::<unsafe extern "system" fn(*mut u8, i32)>(KEEP_GOAL)(goal, -1);
    }
}

/// # Safety
/// See `set_clock`.
pub unsafe fn hide_goal() {
    unsafe {
        let _lock = ScriptLock::take();
        let goal = goal();
        if !goal.is_null() {
            game::<unsafe extern "system" fn(*mut u8)>(HIDE_GOAL)(goal);
        }
    }
}

/// Has the game bring a main character into the world.
///
/// # Safety
/// `character` is from this frame's `facts`. See `set_clock`.
pub unsafe fn bring(character: usize) {
    unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(usize, u8)>(BRING)(character, 1);
    }
}

/// Changes who is played, as the game's scripts do it.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn switch(name: u32) {
    type Switch = unsafe extern "system" fn(usize, u32, u8, u8, u8, usize);
    type Post = unsafe extern "system" fn(*const c_void, *mut News, u32);
    /// The game has 0xB0 bytes for it.
    #[repr(C, align(32))]
    struct News([u8; 0x100]);
    unsafe {
        let _lock = ScriptLock::take();
        let switcher = game::<unsafe extern "system" fn() -> usize>(SWITCHER)();
        let desk = ((BASE.load(Ordering::Acquire) + NEWS_DESK) as *const *const *const Post).read();
        if switcher < 0x1_0000 || desk.is_null() {
            return;
        }
        let mut news = News([0; 0x100]);
        game::<unsafe extern "system" fn(*mut News, u32)>(NEWS)(&mut news, name);
        (*(*desk).add(1))(desk.cast(), &mut news, 0);
        game::<Switch>(SWITCH)(switcher, name, 1, 1, 0, 0);
        game::<unsafe extern "system" fn(*mut News)>(NEWS_END)(&mut news);
    }
}

/// What scripts know a person by. Stays safe to use when they are gone.
pub type Handle = [u64; 2];

/// Whether the game is neither still making this nor already taking it apart.
///
/// # Safety
/// `thing` is in one of the game's lists. See `set_clock`.
pub unsafe fn is_intact(thing: *const u8) -> bool {
    let functions = unsafe { thing.cast::<usize>().read_volatile() };
    functions != BASE.load(Ordering::Acquire) + BARE
}

/// Whether something has a handle already, as all have that a script uses.
///
/// # Safety
/// `thing` is a living person, vehicle or thing. See `set_clock`.
pub unsafe fn has_handle(thing: *const u8) -> bool {
    type Find = unsafe extern "system" fn(*const u8, u32) -> *const u8;
    unsafe {
        let _lock = ScriptLock::take();
        if !is_intact(thing) {
            return false;
        }
        let kind = ((BASE.load(Ordering::Acquire) + NAME) as *const u32).read();
        let name = game::<Find>(SCRIPT_PART)(thing.add(EXTRAS), kind);
        !name.is_null() && name.add(8).cast::<usize>().read() != 0
    }
}

/// How many handles the game can still make.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn handles_left() -> u32 {
    unsafe {
        let names = ((BASE.load(Ordering::Acquire) + NAMES) as *const *const u8).read();
        if names.is_null() {
            return u32::MAX;
        }
        let number = |at| names.add(at).cast::<u32>().read_volatile();
        number(0xC).saturating_sub(number(0x10))
    }
}

/// Zeros when there are nearly no more, which the game takes for nobody, and
/// for something that is being taken apart.
///
/// # Safety
/// `person` is a living person. See `set_clock`.
pub unsafe fn handle(person: *const u8) -> Handle {
    let mut out = [0u64; 2];
    unsafe {
        if handles_left() < NAMES_LEFT && !has_handle(person) {
            return out;
        }
        let _lock = ScriptLock::take();
        if !is_intact(person) {
            return out;
        }
        game::<unsafe extern "system" fn(*const u8, *mut Handle, u32)>(HANDLE)(person, &mut out, 2);
    }
    out
}

/// The handle of somebody or something of the street, which there may be a
/// hundred of: `None` rather than a new one when the game may need the rest.
///
/// # Safety
/// `thing` is alive in this frame. See `set_clock`.
pub unsafe fn spare_handle(thing: *const u8) -> Option<Handle> {
    unsafe {
        if handles_left() < NAMES_SPARE && !has_handle(thing) {
            return None;
        }
        Some(handle(thing)).filter(|h| *h != Handle::default())
    }
}

/// Nothing hurts them and nothing upsets them, or everything does again.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn protect(who: Handle, on: bool) {
    unsafe { guard(who, on, on) }
}

/// Leave damage reporting active. Front::judge suppresses local damage
/// after forwarding player impacts to the owner of the victim.
/// # Safety
/// Same as protect. Only for mirrored bodies while the hit hook is active.
pub unsafe fn mirror_body(who: Handle) {
    unsafe { guard(who, true, false) }
}

unsafe fn guard([a, b]: Handle, on: bool, invincible: bool) {
    unsafe {
        call(SET_INVINCIBLE, &mut [a, b, invincible.into(), 0]);
        call(SET_CALM, &mut [a, b, on.into(), 0]);
        // They fall where the other game says so, not by themselves.
        call(CAN_FALL, &mut [a, b, (!on).into()]);
    }
}

/// Ends what they were doing, so that the game has nothing of its own for them
/// while they are the friend.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn stand_still([a, b]: Handle) {
    let for_ever = u64::from((-1i32) as u32);
    unsafe {
        call(CLEAR_TASKS, &mut [a, b, 0, 0]);
        call(STAND_STILL, &mut [a, b, for_ever, 0]);
    }
}

/// Back to their own life. Not for the player.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn own_life([a, b]: Handle) {
    unsafe { call(OWN_LIFE, &mut [a, b, 0, 0]) };
}

/// Whether the game still works on somebody's pose. Moving them would wait for
/// that, without an end.
///
/// # Safety
/// `person` is a living person, and this runs in place of `SCRIPTS`.
unsafe fn poses_unfinished(person: *const u8) -> bool {
    // What the move itself looks at, for the frame that is being made.
    const STAGES: [usize; 4] = [0x19, 0x1B, 0x1C, 0x1D];
    const NO_STAGE: u8 = 0x1E;
    const WORK: usize = 0xA0;
    const UNFINISHED: usize = 0xFE;
    type Find = unsafe extern "system" fn(u32) -> *const u8;
    unsafe {
        let poses = game::<Find>(POSES)(person.add(0x9C).cast::<u32>().read());
        if poses.is_null() {
            return false;
        }
        let which = (BASE.load(Ordering::Acquire) + POSE_FRAME) as *const u8;
        let frame = 6 * usize::from(which.read_volatile());
        STAGES.iter().any(|stage| {
            let at = poses.add(stage + frame).read();
            if at >= NO_STAGE {
                return false;
            }
            let work = poses
                .add(WORK + 8 * usize::from(at))
                .cast::<*const u8>()
                .read();
            !work.is_null() && work.add(UNFINISHED).read_volatile() != 0
        })
    }
}

/// Waits for somebody's pose, but not for ever. False when it is not finished.
unsafe fn pose_finished(person: *const u8) -> bool {
    const PATIENCE: Duration = Duration::from_millis(100);
    static LATE: AtomicU32 = AtomicU32::new(0);
    unsafe {
        if !poses_unfinished(person) {
            LATE.store(0, Ordering::Relaxed);
            return true;
        }
        // Once it took that long the next frames don't wait as well.
        let patience = match LATE.load(Ordering::Relaxed) {
            0 => PATIENCE,
            _ => Duration::from_millis(5),
        };
        let since = Instant::now();
        while since.elapsed() < patience {
            std::thread::yield_now();
            if !poses_unfinished(person) {
                return true;
            }
        }
    }
    let late = LATE.fetch_add(1, Ordering::Relaxed);
    if late.is_multiple_of(100) {
        crate::say(&format!(
            "pose: somebody was not moved, the game does not finish their pose ({} times in a row)",
            late + 1
        ));
    }
    false
}

/// Puts a person on foot somewhere, the way a script does it, but they keep
/// doing what they do. Ending that is for the game's own step for
/// such moves only: here another thread may be at it, which crashed the game
/// or left it waiting for ever. False if they were not moved.
///
/// # Safety
/// `person` is a living person, and this runs in place of `SCRIPTS`.
pub unsafe fn place(person: *const u8, [x, y, z]: [f32; 3], heading: f32, far: bool) -> bool {
    type Place = unsafe extern "system" fn(*const u8, f32, f32, f32, u32, u8, u8, f32);
    let mut flags = TURN | KEEP_TASKS;
    if far {
        flags |= FAR;
    }
    unsafe {
        // Without the lock: what is waited for may need it.
        if !pose_finished(person) {
            return false;
        }
        let _lock = ScriptLock::take();
        hook_catch::guarded(PLACE, || {
            game::<Place>(PLACE)(person, x, y, z, flags, 0, 1, heading);
        })
    }
}

fn game<T: Copy>(rva: usize) -> T {
    assert_eq!(size_of::<T>(), size_of::<usize>());
    // The lock is around everything and says nothing.
    if rva != LOCK && rva != UNLOCK {
        ASKED_LAST.set(rva);
    }
    let at = BASE.load(Ordering::Acquire) + rva;
    // SAFETY: only used below, with the types of the functions checked by `mismatch`.
    unsafe { std::mem::transmute_copy(&at) }
}

/// The replaced `HAND_OVER`.
///
/// # Safety
/// The arguments are what the game passed.
pub unsafe fn draw(drawable: *const u8, flags: u8) {
    type Step = unsafe extern "system" fn(*const u8, u8);
    if drawable.is_null() {
        return;
    }
    unsafe {
        if flags & 2 == 0 {
            game::<Step>(PREPARE)(drawable, flags);
        }
        game::<Step>(COPY)(drawable, flags);
    }
}

/// The skeleton `COPY` writes, which is the one that is drawn.
///
/// # Safety
/// `drawable` is what the game passed and not null.
pub unsafe fn picture(drawable: *const u8) -> *const u8 {
    unsafe { drawable.add(0x110).cast::<*const u8>().read() }
}

/// The skeleton `COPY` reads.
///
/// # Safety
/// `drawable` is what the game passed and not null.
pub unsafe fn skeleton(drawable: *const u8) -> *const u8 {
    unsafe {
        let info = drawable.add(0x100).cast::<*const u8>().read();
        info.add(0x1A0).cast::<*const u8>().read()
    }
}

/// Our own player. The friend's body can be a player too, but not this one.
///
/// # Safety
/// `id` belongs to a living person.
pub unsafe fn is_player(id: u32) -> bool {
    unsafe { game::<unsafe extern "system" fn(u32) -> u8>(hook_player::AT_THIS_PC)(id) != 0 }
}

/// # Safety
/// `id` belongs to a living person.
pub unsafe fn vehicle_of(id: u32) -> *const u8 {
    unsafe { game::<unsafe extern "system" fn(u32) -> *const u8>(VEHICLE)(id) }
}

/// The car a handle stands for, null when it is gone.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn vehicle(car: Handle) -> *const u8 {
    if car[0] == 0 {
        return std::ptr::null();
    }
    let _lock = unsafe { ScriptLock::take() };
    unsafe { game::<unsafe extern "system" fn(*const Handle) -> *const u8>(VEHICLE_BY)(&car) }
}

/// # Safety
/// See `set_clock`.
pub unsafe fn model(car: Handle) -> u64 {
    if car[0] == 0 {
        return 0;
    }
    unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(*const Handle) -> u64>(MODEL)(&car)
    }
}

/// # Safety
/// `person` is a living person. See `set_clock`.
pub unsafe fn seat_of(person: *const u8) -> i32 {
    unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(*const u8) -> i32>(SEAT)(person)
    }
}

/// # Safety
/// See `set_clock`.
pub unsafe fn sit([a, b]: Handle, [c, d]: Handle, seat: i8) {
    unsafe { call(SIT, &mut [a, b, c, d, i64::from(seat) as u64]) };
}

/// They leave what they were doing, from where they are.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn let_be([a, b]: Handle) {
    unsafe { call(CLEAR_TASKS, &mut [a, b, 0, 0]) };
}

/// Somebody walks to a car and gets in, to the wheel by dragging out whoever
/// has it.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn get_in([a, b]: Handle, [c, d]: Handle, seat: i8, drag: bool) {
    // Goes on after an interruption, and takes the seat from anybody.
    const RESUME: u64 = 1;
    const DRAG: u64 = 8;
    let how = if drag { RESUME | DRAG } else { RESUME };
    let wait = u64::from(u32::MAX);
    let seat = u64::from(i32::from(seat) as u32);
    let run = u64::from(2.0f32.to_bits());
    unsafe { call(ENTER, &mut [a, b, c, d, wait, seat, run, how]) };
}

/// The seat somebody wants to get into.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn seat_ahead([a, b]: Handle) -> i32 {
    unsafe { call(SEAT_AHEAD, &mut [a, b]) as i32 }
}

/// Whether somebody is being dragged out of a car.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn being_jacked([a, b]: Handle) -> bool {
    unsafe { call(JACKED, &mut [a, b]) & 0xFF != 0 }
}

/// Whether somebody is dragging another out of a car.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn jacking([a, b]: Handle) -> bool {
    unsafe { call(JACKING, &mut [a, b]) & 0xFF != 0 }
}

/// Seat numbers start at zero for passengers. A failed count gives no seats.
/// # Safety
/// See set_clock. The handle must refer to this frame's vehicle.
pub unsafe fn passenger_seat([a, b]: Handle, reserved: i8, preferred: i8) -> Option<i8> {
    let count = unsafe { call(MAX_PASSENGERS, &mut [a, b]) } as i32;
    crate::garage::choose_passenger(count, reserved, preferred, |seat| unsafe {
        call(FREE_SEAT, &mut [a, b, seat as u64, 0]) & 0xff != 0
    })
}

/// Whether the player wants to walk: W, A, S, D or the left stick.
pub fn walks_off() -> bool {
    const KEYS: [i32; 4] = [0x57, 0x41, 0x53, 0x44];
    const FAR: u16 = 12000;
    pressed(&KEYS, |_, stick| {
        stick.iter().any(|s| s.unsigned_abs() > FAR)
    })
}

/// Whether the key for getting into a car is down: F, or Y on a gamepad.
pub fn enter_key() -> bool {
    pressed(&[0x46], |buttons, _| buttons & 0x8000 != 0)
}

/// One of the keys, or something on a gamepad by its buttons and left stick.
fn pressed(keys: &[i32], pad_says: impl Fn(u16, [i16; 2]) -> bool) -> bool {
    #[repr(C)]
    #[derive(Default)]
    struct Pad {
        packet: u32,
        buttons: u16,
        triggers: [u8; 2],
        sticks: [i16; 4],
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetAsyncKeyState(key: i32) -> i16;
    }
    #[link(name = "xinput1_4", kind = "raw-dylib")]
    unsafe extern "system" {
        fn XInputGetState(which: u32, to: *mut Pad) -> u32;
    }
    // SAFETY: plain queries.
    unsafe {
        keys.iter().any(|k| GetAsyncKeyState(*k) < 0)
            || (0..4).any(|i| {
                let mut pad = Pad::default();
                XInputGetState(i, &mut pad) == 0
                    && pad_says(pad.buttons, [pad.sticks[0], pad.sticks[1]])
            })
    }
}

/// The car somebody is on the way into, null without one.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn entering([a, b]: Handle) -> *const u8 {
    if !unsafe { minded([a, b]) } {
        return std::ptr::null();
    }
    unsafe {
        let back = call_wide(ENTERING, &mut [a, b, 0]);
        vehicle([back[0], back[1]])
    }
}

/// # Safety
/// In the script step. Single-player index is zero.
pub unsafe fn aimed_person() -> *const u8 {
    let mut out = [0u64; 4];
    unsafe {
        if call(0x44FF1E0, &mut [0, out.as_mut_ptr() as u64]) != 0 {
            return person([out[0], out[1]]);
        }
    }
    std::ptr::null()
}

/// # Safety
/// Non-mission pedestrians only. Check sight from the NPC towards the guest.
pub(crate) unsafe fn can_notice([a, b]: Handle, [x, y]: Handle) -> bool {
    unsafe { call(0x3C0D820, &mut [a, b]) == 0 && call(CLEAR_LINE, &mut [a, b, x, y, 17, 0]) != 0 }
}
pub(crate) unsafe fn face_guest([a, b]: Handle, [x, y]: Handle) {
    unsafe {
        call(0x44C87F0, &mut [a, b, x, y, 1600, 0, 0]);
    }
}
/// They fight or run away by this game's own will. Anybody may be asked for.
pub(crate) unsafe fn acts(who: Handle) -> bool {
    unsafe { minded(who) && upset(who) }
}
/// They fight or run away, and nobody is to talk them out of it.
pub(crate) unsafe fn upset([a, b]: Handle) -> bool {
    unsafe {
        call(IN_COMBAT, &mut [a, b, 0, 0]) & 0xFF != 0
            || call(FLEES, &mut [a, b]) & 0xFF != 0
            || call(IN_FIST_FIGHT, &mut [a, b]) & 0xFF != 0
    }
}
/// What somebody of the street is up to, for whoever wants to have them.
pub(crate) struct Manner {
    /// A script holds on to them.
    pub kept: bool,
    pub human: bool,
    /// They sit, lean, work or talk to somebody.
    pub busy: bool,
    /// A gun in the hand.
    pub gun: bool,
    /// The best weapon they own, 0 for none.
    pub weapon: u32,
    /// They run from somebody, and fight nobody.
    pub flees: bool,
    /// Whom they are with, for who likes whom.
    pub group: u32,
}

/// # Safety
/// A living person during the script step.
pub(crate) unsafe fn manner([a, b]: Handle) -> Manner {
    let is = |at: usize, args: &mut [u64]| unsafe { call(at, args) } & 0xFF != 0;
    Manner {
        kept: is(OF_MISSION, &mut [a, b]),
        human: is(IS_HUMAN, &mut [a, b]),
        busy: is(IN_SCENARIO, &mut [a, b, 0]) || is(IN_CONVERSATION, &mut [a, b, 0]),
        gun: is(ARMED, &mut [a, b, 4]),
        weapon: unsafe { best_weapon([a, b]) },
        flees: is(FLEES, &mut [a, b])
            && !is(IN_COMBAT, &mut [a, b, 0, 0])
            && !is(IN_FIST_FIGHT, &mut [a, b]),
        group: unsafe { group([a, b]) },
    }
}
/// The best weapon somebody owns, 0 for none.
///
/// # Safety
/// See `manner`.
pub(crate) unsafe fn best_weapon([a, b]: Handle) -> u32 {
    let best = unsafe { call(BEST_WEAPON, &mut [a, b, 0, 1]) } as u32;
    if best == FISTS { 0 } else { best }
}
/// Gives somebody a weapon to own, as the game's scripts do. False when the
/// game does not know it or they cannot have it.
///
/// # Safety
/// See `manner`.
pub(crate) unsafe fn give_weapon([a, b]: Handle, weapon: u32) -> bool {
    /// What a script says about it, 0x30 bytes.
    #[repr(C, align(32))]
    struct Wish([u32; 12]);
    /// What the game makes of that, 0x88 bytes and some to spare.
    #[repr(C, align(32))]
    struct Request([u8; 0xC0]);
    type Fill = unsafe extern "system" fn(*const Handle, *const Wish, *mut Request) -> u8;
    type Add = unsafe extern "system" fn(*mut u32, *const Handle, *mut u32, *mut Request);
    /// "default", the reason most scripts have.
    const REASON: u32 = 0xE4DF_46D5;
    if a == 0 || weapon == 0 {
        return false;
    }
    let mut wish = Wish([0; 12]);
    wish.0[0x10 / 4] = weapon;
    // This many bullets: enough.
    wish.0[0x18 / 4] = 1;
    wish.0[0x1C / 4] = u32::MAX;
    wish.0[0x24 / 4] = REASON;
    // Put away at first.
    wish.0[0x28 / 4] = 1;
    let mut request = Request([0; 0xC0]);
    request.0[0x78..0x7C].copy_from_slice(&0xA121_2100u32.to_le_bytes());
    let who = [a, b];
    unsafe {
        let none = ((BASE.load(Ordering::Acquire) + NO_ITEM) as *const u32).read();
        let (mut item, mut owner) = (none, u32::MAX);
        let _lock = ScriptLock::take();
        if game::<Fill>(ADD_REQUEST)(&who, &wish, &mut request) == 0 {
            return false;
        }
        game::<Add>(ADD_ITEM)(&mut item, &who, &mut owner, &mut request);
        item != none
    }
}
/// Has them take a weapon they own into the hand, or put all away for 0.
///
/// # Safety
/// See `manner`.
pub(crate) unsafe fn take_up([a, b]: Handle, weapon: u32) {
    let which = if weapon == 0 { FISTS } else { weapon };
    unsafe { call(TAKE_UP, &mut [a, b, which.into(), 1, 0, 0, 0, 4]) };
}
/// Whether their weapons lie on the ground once they are dead.
///
/// # Safety
/// See `manner`.
pub(crate) unsafe fn drops_weapons([a, b]: Handle, on: bool) {
    unsafe { call(DROPS_GUNS, &mut [a, b, on.into()]) };
}
/// # Safety
/// See `manner`.
pub(crate) unsafe fn group([a, b]: Handle) -> u32 {
    unsafe { call(LIKES_AS, &mut [a, b]) as u32 }
}
/// # Safety
/// See `manner`.
pub(crate) unsafe fn set_group([a, b]: Handle, to: u32) {
    unsafe { call(SET_GROUP, &mut [a, b, to.into()]) };
}
/// They walk on, this way at first.
///
/// # Safety
/// See `manner`.
pub(crate) unsafe fn wander([a, b]: Handle, heading: f32) {
    unsafe { call(WANDER, &mut [a, b, heading.to_bits().into(), 0]) };
}
/// # Safety
/// Two different living people during the script step.
pub(crate) unsafe fn flee([a, b]: Handle, [x, y]: Handle) {
    unsafe { call(FLEE, &mut [a, b, x, y, 5, 0]) };
}
/// They go for somebody, with what they have.
///
/// # Safety
/// Two different living people during the script step.
pub(crate) unsafe fn fight([a, b]: Handle, [x, y]: Handle) {
    let no_end = u64::from(u32::MAX);
    unsafe { call(FIGHT, &mut [a, b, x, y, 0, 0, no_end, 0]) };
}
/// Whether the game keeps what this person does and wants. It has room for that
/// for some of the people only, and `FIST_TARGET` and `ENTERING` read it without
/// looking: that ended the host's game.
///
/// # Safety
/// See `manner`.
unsafe fn minded(who: Handle) -> bool {
    if who[0] == 0 {
        return false;
    }
    unsafe {
        let person = person(who);
        if person.is_null() {
            return false;
        }
        let number = person.add(0x9C).cast::<u32>().read();
        let _lock = ScriptLock::take();
        !game::<unsafe extern "system" fn(u32) -> *const u8>(MIND)(number).is_null()
    }
}
/// Whom somebody is in a fist fight with, null for nobody.
///
/// # Safety
/// See `manner`.
pub(crate) unsafe fn fist_target([a, b]: Handle) -> *const u8 {
    if !unsafe { minded([a, b]) } {
        return std::ptr::null();
    }
    unsafe {
        let [x, y, ..] = call_wide(FIST_TARGET, &mut [a, b]);
        person([x, y])
    }
}
/// # Safety
/// See `manner`.
pub(crate) unsafe fn touch([a, b]: Handle, [x, y]: Handle) -> bool {
    unsafe { call(TOUCH, &mut [a, b, x, y]) & 0xFF != 0 }
}
/// Whether the police arrest somebody.
///
/// # Safety
/// `person` is a living person of this frame. See `set_clock`.
pub unsafe fn arrested(person: *const u8) -> bool {
    type Asks = unsafe extern "system" fn(*const u8, u8) -> u8;
    unsafe {
        let _lock = ScriptLock::take();
        game::<Asks>(ARRESTED)(person, 1) != 0
    }
}

/// Whether the first is out to hurt the second.
///
/// # Safety
/// See `manner`.
pub(crate) unsafe fn is_after([a, b]: Handle, [x, y]: Handle) -> bool {
    unsafe {
        call(IN_COMBAT, &mut [a, b, x, y]) & 0xFF != 0
            || fist_target([a, b]) == person([x, y]) && x != 0
    }
}
pub(crate) unsafe fn surrendered([a, b]: Handle) -> bool {
    unsafe { call(0x4BD0D20, &mut [a, b]) != 0 }
}
/// Health and the most of it, in the game's own numbers.
///
/// # Safety
/// A living person of this frame, in place of the game's scripts step.
pub(crate) unsafe fn health_of(person: *const u8) -> [f32; 2] {
    type Get = unsafe extern "system" fn(*const u8) -> f32;
    unsafe {
        let _lock = ScriptLock::take();
        [HEALTH, MOST_HEALTH].map(|at| game::<Get>(at)(person))
    }
}

/// What somebody does about the two players, in words for the log.
///
/// # Safety
/// Living people of this frame. In place of the game's scripts step.
pub(crate) unsafe fn mood(who: Handle, me: Handle, friend: Option<Handle>) -> Vec<String> {
    // The game asks what goes on in their head without looking if there is any.
    if !unsafe { minded(who) } {
        return vec!["without a mind".into()];
    }
    let [a, b] = who;
    let is = |at: usize| unsafe { call(at, &mut [a, b, 0, 0]) & 0xFF != 0 };
    let to = |at: usize, [x, y]: Handle| unsafe { call(at, &mut [a, b, x, y, 0, 0]) & 0xFF != 0 };
    let mut out: Vec<String> = Vec::new();
    let mut add = |yes: bool, what: String| {
        if yes {
            out.push(what);
        }
    };
    let players = [(Some(me), "us"), (friend, "the friend")];
    let mut against = false;
    for (one, name) in players {
        let Some(one) = one else { continue };
        let fights = unsafe { is_after(who, one) };
        against |= fights;
        add(fights, format!("fight {name}"));
        add(
            to(ANSWERS_THREAT, one),
            format!("answer a threat of {name}"),
        );
        add(
            to(ANSWERS_GREETING, one),
            format!("answer a greeting of {name}"),
        );
    }
    add(!against && is(IN_COMBAT), "fight somebody else".into());
    add(is(IN_FIST_FIGHT), "with their fists".into());
    add(is(FLEES), "run away".into());
    add(is(INTIMIDATED), "scared, hands up".into());
    add(is(THREATENED), "feel threatened".into());
    let more = [
        (BEING_JACKED, "dragged out of a car"),
        (BEING_ARRESTED, "being arrested"),
        (CUFFED, "cuffed"),
        (STEALTH_KILLED, "killed from behind"),
        (STUNNED, "stunned"),
        (CARRIES, "carry something"),
        (FALLS, "fall"),
        (RAGDOLL, "knocked down"),
        (SHOOTS, "shoot"),
        (GRAPPLED, "grabbed"),
        (GRAPPLES, "grab somebody"),
        (SPEAKS, "speak"),
        (JACKING, "drag somebody out of a car"),
    ];
    for (at, what) in more {
        add(is(at), what.into());
    }
    if let Some(friend) = friend {
        // Only when something goes on: it is asked of many.
        let busy = !out.is_empty();
        if busy && !unsafe { can_notice(who, friend) } {
            out.push("mission entity or no clear line to friend".into());
        }
    }
    out
}

/// The kinds of everything somebody does right now, in the game's own numbers:
/// `cf` runs away, `16e` is scared, `192` feels threatened.
///
/// # Safety
/// `person` is a living person of this frame.
pub(crate) unsafe fn doing(person: *const u8) -> Vec<u16> {
    const MANY: usize = 0x68;
    const COUNTS: usize = 0x78;
    const MOST: i32 = 26;
    unsafe {
        let number = person.add(0x9C).cast::<u32>().read();
        let _lock = ScriptLock::take();
        let mind = game::<unsafe extern "system" fn(u32) -> *const u8>(MIND)(number);
        if mind.is_null() {
            return Vec::new();
        }
        let list = mind.add(DOING);
        let many = list.add(MANY).cast::<i32>().read().clamp(0, MOST);
        (0..many as usize)
            .map(|i| list.cast::<u32>().add(i).read())
            .filter(|c| {
                let now = list.add(COUNTS + (*c >> 12 & 0xF) as usize).read();
                u32::from(now) == *c >> 8 & 0xF
            })
            .map(|c| (c >> 16) as u16)
            .collect()
    }
}

/// Which keys and buttons for dealing with people are down, for the log.
pub(crate) unsafe fn keys() -> String {
    const KEYS: [(i32, &str); 9] = [
        (0x01, "left mouse"),
        (0x02, "right mouse"),
        (0x45, "E"),
        (0x46, "F"),
        (0x47, "G"),
        (0x48, "H"),
        (0x51, "Q"),
        (0x52, "R"),
        (0x58, "X"),
    ];
    const BUTTONS: [(u16, &str); 10] = [
        (0x1, "up"),
        (0x2, "down"),
        (0x4, "left"),
        (0x8, "right"),
        (0x100, "LB"),
        (0x200, "RB"),
        (0x1000, "A"),
        (0x2000, "B"),
        (0x4000, "X button"),
        (0x8000, "Y"),
    ];
    let keys = KEYS.iter().filter(|k| pressed(&[k.0], |_, _| false));
    let buttons = BUTTONS
        .iter()
        .filter(|k| pressed(&[], |now, _| now & k.0 != 0));
    let all: Vec<&str> = keys.map(|k| k.1).chain(buttons.map(|k| k.1)).collect();
    match all.is_empty() {
        true => "none".into(),
        false => all.join("+"),
    }
}

/// The game selects the target with its own input bindings and interaction UI.
/// # Safety
/// In the script step.
pub(crate) unsafe fn focused_person() -> *const u8 {
    let mut target = [0u64; 4];
    unsafe {
        // The last one: also whom they hold right now.
        if call(0x4501370, &mut [0, target.as_mut_ptr() as u64, 0, 1]) != 0 {
            return person([target[0], target[1]]);
        }
    }
    std::ptr::null()
}

/// End only the standing task that the mod assigned, on focus acquisition.
pub(crate) unsafe fn release_copy([a, b]: Handle) {
    unsafe {
        protect([a, b], false);
        call(CLEAR_TASKS, &mut [a, b, 0, 0]);
    }
}

/// Only for live street copies during the script step.
pub(crate) unsafe fn available([a, b]: Handle) {
    unsafe {
        call(SET_CALM, &mut [a, b, 0, 0]);
        call(0x4BDB1A0, &mut [a, b, 0, 0]);
    }
}

/// # Safety
/// Two different live people during the script step.
pub unsafe fn intimidate([a, b]: Handle, [x, y]: Handle) -> bool {
    unsafe {
        if can_notice([a, b], [x, y]) && !surrendered([a, b]) {
            call(0x44C6CE0, &mut [a, b, x, y, 5, 0, 0, 0, 1, 0]);
            return true;
        }
        false
    }
}

/// # Safety
/// Live towing vehicle during the script step.
pub unsafe fn trailer([a, b]: Handle) -> *const u8 {
    let mut out = [0u64; 4];
    unsafe {
        if call(0x4A87240, &mut [a, b, out.as_mut_ptr() as u64]) != 0 {
            return vehicle([out[0], out[1]]);
        }
    }
    std::ptr::null()
}

/// For the log: what kind of thing somebody drives now, and what it can hold.
///
/// # Safety
/// `vehicle` is a car of this frame. See `set_clock`.
pub unsafe fn machine(vehicle: *const u8) -> String {
    unsafe {
        let _lock = ScriptLock::take();
        let holds = game::<unsafe extern "system" fn(u32) -> *const u8>(HOLDS)(number_of(vehicle));
        let (hitch, hook) = if holds.is_null() {
            (false, false)
        } else {
            let there = |at: usize| !holds.add(at).cast::<*const u8>().read().is_null();
            (there(0x88), there(0xD8))
        };
        format!(
            "model {:x}, kind {}, {}, trailer hitch {hitch}, hook {hook}",
            entity_model(vehicle),
            vehicle.add(0xFA).read(),
            if body_of(vehicle).is_some_and(|b| fixed(b)) {
                "held in place"
            } else {
                "free to move"
            }
        )
    }
}

/// The car behind a truck, on the hook of a tow truck or under a helicopter.
///
/// # Safety
/// Live towing vehicle during the script step.
pub unsafe fn towed([a, b]: Handle) -> *const u8 {
    unsafe {
        let behind = trailer([a, b]);
        if !behind.is_null() {
            return behind;
        }
        let back = call_wide(ON_THE_HOOK, &mut [a, b]);
        vehicle([back[0], back[1]])
    }
}

/// Whether it has a hook for others, not the hitch for a trailer.
///
/// # Safety
/// `vehicle` is a car of this frame. See `set_clock`.
pub unsafe fn has_hook(vehicle: *const u8) -> bool {
    unsafe {
        let _lock = ScriptLock::take();
        let holds = game::<unsafe extern "system" fn(u32) -> *const u8>(HOLDS)(number_of(vehicle));
        !holds.is_null() && !holds.add(0xD8).cast::<*const u8>().read().is_null()
    }
}

/// Puts a car on the hook of another. Says 0 when it hangs there, or the
/// game's reason, see `seen::told`.
///
/// # Safety
/// Two cars of this frame, the first with a hook. See `set_clock`.
pub unsafe fn hook_on(truck: *const u8, car: *const u8) -> u32 {
    type Take = unsafe extern "system" fn(*const u8, *const u8, u64, u64, u64) -> u64;
    unsafe {
        let _lock = ScriptLock::take();
        game::<Take>(hook_tiny::HOLD[1])(truck, car, 0, 0, 0) as u32
    }
}

/// # Safety
/// `truck` is a car of this frame with a hook. See `set_clock`.
pub unsafe fn hook_off(truck: *const u8) {
    unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(u32, u8)>(RELEASE_HOOK)(number_of(truck), 0);
    }
}

/// Nothing but the mod moves it, or the game does again.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn freeze([a, b]: Handle, on: bool) {
    unsafe { call(FREEZE, &mut [a, b, on.into()]) };
}

/// A dead body that is put somewhere in every frame: it neither falls nor is in
/// anybody's way meanwhile.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn hold_body(who: Handle) {
    unsafe {
        bump(who, false);
        freeze(who, true);
    }
}

/// The reverse of `hold_body`: it falls and lies by itself again.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn lie_free(who: Handle) {
    unsafe {
        freeze(who, false);
        bump(who, true);
    }
}

/// The calls scripts have for this do nothing here: they only take away what the
/// script that asks owns, and the mod is no script.
///
/// # Safety
/// The car is one of ours. See `set_clock`.
pub unsafe fn delete_car(car: Handle) {
    unsafe {
        let vehicle = vehicle(car);
        if !vehicle.is_null() {
            remove_car(vehicle);
        }
    }
}

/// # Safety
/// `person` is a living person. See `set_clock`.
pub unsafe fn get_out(person: *const u8) {
    unsafe {
        let _lock = ScriptLock::take();
        let part = game::<unsafe extern "system" fn(*const u8) -> usize>(RIDER)(person);
        if part != 0 {
            game::<unsafe extern "system" fn(usize, u64)>(GET_OUT)(part, AT_ONCE);
        }
    }
}

/// # Safety
/// `thing` is a living entity.
pub unsafe fn matrix(thing: *const u8) -> Matrix {
    unsafe { thing.add(0x40).cast::<Matrix>().read_unaligned() }
}

/// Puts an entity somewhere with any turn.
///
/// # Safety
/// `thing` is a living entity. See `set_clock`.
unsafe fn set_matrix(thing: *const u8, to: &Matrix, car: bool) {
    #[repr(C, align(32))]
    struct Aligned(Matrix);
    type Set = unsafe extern "system" fn(*const u8, *const Aligned, u8, u8, u8);
    type Part = unsafe extern "system" fn(u32) -> usize;
    type Told = unsafe extern "system" fn(usize);
    unsafe {
        let set = thing.cast::<*const u8>().read().add(SET_MATRIX);
        set.cast::<Set>().read()(thing, &Aligned(*to), 1, 1, 0);
        let id = thing.add(0x9C).cast::<u32>().read();
        let steps = [(CAR_PART, CAR_PART_MOVED), (PHYSICS, PHYSICS_MOVED)];
        for (find, tell) in steps.into_iter().skip(usize::from(!car)) {
            let part = game::<Part>(find)(id);
            if part != 0 {
                game::<Told>(tell)(part);
            }
        }
    }
}

/// Somebody falls over and lies for this long, in milliseconds. The game's own
/// story does this with our player when a car hits them. False when the game
/// has no use for it now.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn go_limp([a, b]: Handle, long: u32) -> bool {
    /// The name `relax`.
    const RELAX: u64 = 0x4349_E22B;
    #[repr(C, align(16))]
    struct How([u64; 16]);
    let mut how = How([0; 16]);
    // The way, the least and the most of it.
    how.0[0] = RELAX | u64::from(long) << 32;
    how.0[1] = long.into();
    unsafe { call(GO_LIMP, &mut [a, b, (&raw const how) as u64]) & 0xFF != 0 }
}

/// Whether the physics have somebody, falling or lying.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn is_limp([a, b]: Handle) -> bool {
    unsafe { call(RAGDOLL, &mut [a, b]) & 0xFF != 0 }
}

/// `SET_ENTITY_VELOCITY(thing, speed)`, in metres a second.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn set_velocity([a, b]: Handle, [x, y, z]: [f32; 3]) {
    let xy = u64::from(x.to_bits()) | u64::from(y.to_bits()) << 32;
    unsafe { call(SET_VELOCITY, &mut [a, b, xy, z.to_bits().into()]) };
}

/// The same for its spin: radians a second around the world's axes.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn set_spin([a, b]: Handle, [x, y, z]: [f32; 3]) {
    let xy = u64::from(x.to_bits()) | u64::from(y.to_bits()) << 32;
    unsafe { call(SPIN, &mut [a, b, xy, z.to_bits().into()]) };
}

/// How long this step of the game is, in seconds.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn frame_time() -> f32 {
    f32::from_bits(unsafe { call(FRAME_TIME, &mut [0]) } as u32)
}

/// Whether there is something to stand on around it.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn ground_loaded([a, b]: Handle) -> bool {
    unsafe { call(GROUND_LOADED, &mut [a, b]) & 0xFF != 0 }
}

/// These two don't touch each other for now.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn pass_through([a, b]: Handle, [c, d]: Handle) {
    unsafe { call(PASS_THROUGH, &mut [a, b, c, d, 1]) };
}

/// How well the tyres of a car hold, below zero for the game's own way.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn grip([a, b]: Handle, how: f32) {
    unsafe { call(GRIP, &mut [a, b, how.to_bits().into()]) };
}

/// Nothing moves it: the physics leave it out.
///
/// # Safety
/// `thing` is a living thing of this frame. See `set_clock`.
pub unsafe fn is_fixed(thing: *const u8) -> bool {
    unsafe {
        let _lock = ScriptLock::take();
        body_of(thing).is_none_or(|body| fixed(body))
    }
}

/// Puts a person somewhere who does not stand upright.
///
/// # Safety
/// `person` is a living person of this frame. See `set_clock`.
pub unsafe fn lay(person: *const u8, place: [f32; 3], turn: [f32; 4]) {
    unsafe {
        let _lock = ScriptLock::take();
        set_matrix(person, &car::moved(&matrix(person), place, turn), false);
    }
}

/// Moves a car and those who sit in it.
///
/// # Safety
/// All are living entities of this frame. See `set_clock`.
pub unsafe fn drive(vehicle: *const u8, to: &Car, riders: &[*const u8]) {
    unsafe {
        let _lock = ScriptLock::take();
        let before = matrix(vehicle);
        let after = car::moved(&before, to.place, to.turn);
        set_matrix(vehicle, &after, true);
        for rider in riders {
            let sits = matrix(*rider);
            set_matrix(*rider, &car::carried(&sits, &before, &after), false);
        }
    }
}

/// Cars that came, with the number they were ordered under.
static MADE: Mutex<Vec<(u32, Handle)>> = Mutex::new(Vec::new());

pub fn made() -> Vec<(u32, Handle)> {
    std::mem::take(&mut *MADE.lock().unwrap_or_else(PoisonError::into_inner))
}

/// A function the game keeps, with four bytes of its own: `data`, what to call
/// with a copy of it first, how to copy it, how to end it.
#[repr(C)]
struct Later(
    *const u32,
    *const c_void,
    unsafe extern "system" fn(*mut u32, *const u32),
    unsafe extern "system" fn(*mut u32),
);

unsafe extern "system" fn later_copy(to: *mut u32, from: *const u32) {
    if !to.is_null() {
        unsafe { to.write(from.read()) };
    }
}
unsafe extern "system" fn later_end(_: *mut u32) {}

unsafe extern "system" fn car_made(number: *const u32, _: u32, vehicle: *const u8) {
    if number.is_null() || vehicle.is_null() {
        return;
    }
    unsafe { ours_is(vehicle) };
    // The same as the game's own function here does (`0x4AB8FC0`).
    let mut handle = [0u64; 2];
    unsafe {
        game::<unsafe extern "system" fn(*const u8, *mut Handle, u32)>(HANDLE)(
            vehicle,
            &mut handle,
            2,
        );
        MADE.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((number.read(), handle));
    }
}

/// The numbers of the last cars the mod had made here. To the game they are a
/// script's, like those that a script or a menu of this game made.
static OURS: Mutex<std::collections::VecDeque<u32>> = Mutex::new(std::collections::VecDeque::new());

unsafe fn ours_is(vehicle: *const u8) {
    /// Many more than there ever are at once.
    const MOST: usize = 2048;
    if let Some(number) = unsafe { number(vehicle) } {
        let mut ours = OURS.lock().unwrap_or_else(PoisonError::into_inner);
        if ours.len() >= MOST {
            ours.pop_front();
        }
        ours.push_back(number);
    }
}

/// Whether the mod had the car with this number made here.
pub fn is_made_by_us(number: u32) -> bool {
    let ours = OURS.lock().unwrap_or_else(PoisonError::into_inner);
    ours.contains(&number)
}

/// The same for the cars of the street, whose numbers are others.
static MADE_STREET_CARS: Mutex<Vec<(u32, Handle)>> = Mutex::new(Vec::new());

pub fn made_street_cars() -> Vec<(u32, Handle)> {
    std::mem::take(
        &mut *MADE_STREET_CARS
            .lock()
            .unwrap_or_else(PoisonError::into_inner),
    )
}

unsafe extern "system" fn street_car_made(number: *const u32, _: u32, vehicle: *const u8) {
    if number.is_null() || vehicle.is_null() {
        return;
    }
    unsafe { ours_is(vehicle) };
    let made = unsafe { (number.read(), handle(vehicle)) };
    MADE_STREET_CARS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(made);
}
unsafe extern "system" fn car_failed(_: *const u32, _: u32) {}
unsafe extern "system" fn car_wanted(_: *const u32) -> u8 {
    1
}

/// What scripts fill in for a new car, with their usual values.
#[repr(C, align(32))]
pub struct CarSettings {
    model: u64,
    look: u64,
    parts: u64,
    zero: u32,
    paint: i32,
    place: [f32; 4],
    /// In radians: it is brought between -pi and pi in `ORDER_FILL`.
    heading: f32,
    settle: f32,
    flags: [u8; 4],
    group: i32,
    more: [u8; 16],
    extra: f32,
    apart: f32,
    end: [u8; 8],
}

/// Orders a car. It comes some frames later, see `made`. False when the game
/// has no such car.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn order_car(number: u32, car: &Car, heading: f32) -> bool {
    unsafe { have_car_made(number, car, heading, car_made as *const c_void) }
}

/// The same for the street, see `made_street_cars`.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn order_street_car(number: u32, car: &Car, heading: f32) -> bool {
    unsafe { have_car_made(number, car, heading, street_car_made as *const c_void) }
}

unsafe fn have_car_made(number: u32, car: &Car, heading: f32, made: *const c_void) -> bool {
    type Check = unsafe extern "system" fn(*const CarSettings, usize) -> u8;
    type Send =
        unsafe extern "system" fn(*const Later, *const Later, *mut Order, *const Later) -> i32;
    type Part = unsafe extern "system" fn(*mut u8);
    #[repr(C, align(32))]
    struct Order([u8; 0x800]);
    let mut more = [0u8; 16];
    more[8] = 1;
    let mut settings = CarSettings {
        model: car.model,
        look: 0,
        parts: 0,
        zero: 0,
        paint: -1,
        place: [car.place[0], car.place[1], car.place[2], 0.0],
        heading,
        settle: 0.0,
        // Not set on the ground: it goes where the friend's car is.
        flags: [1, 1, 0, 0],
        group: -1,
        more,
        extra: 0.0,
        apart: -1.0,
        end: [0; 8],
    };
    let mut order = Order([0; 0x800]);
    let at = order.0.as_mut_ptr();
    let later = |call: *const c_void| Later(&raw const number, call, later_copy, later_end);
    unsafe {
        let _lock = ScriptLock::take();
        if [CAR_PLACE_OK, CAR_MODEL_OK]
            .iter()
            .any(|check| game::<Check>(*check)(&settings, 0) == 0)
        {
            return false;
        }
        game::<Part>(ORDER_NEW)(at);
        at.add(0x730).cast::<u16>().write(0x10);
        for flag in [0x691, 0x693, 0x694, 0x696] {
            at.add(flag).write(1);
        }
        type Fill = unsafe extern "system" fn(*mut CarSettings, *mut u8, u32);
        game::<Fill>(ORDER_FILL)(&mut settings, at, 0);
        if car.look != [0; 19] {
            at.add(ORDER_LOOK).cast::<Look>().write(car.look);
        }
        let sent = game::<Send>(ORDER_SEND)(
            &later(made),
            &later(car_failed as *const c_void),
            &mut order,
            &later(car_wanted as *const c_void),
        );
        order_end(at);
        sent != -1
    }
}

/// The game's own tidying up after an order was sent, in the same order.
unsafe fn order_end(at: *mut u8) {
    unsafe {
        type Part = unsafe extern "system" fn(*mut u8);
        let list = |ptr: usize| at.add(ptr).cast::<*mut u8>().read();
        at.add(0x350).cast::<u64>().write(0x16);
        game::<Part>(ORDER_END)(at.add(0x280));
        at.add(0x158).cast::<u64>().write(0x10);
        at.add(0x144).cast::<u32>().write(0);
        if !list(0x148).is_null() {
            game::<Part>(FREE)(list(0x148));
        }
        at.add(0x140).cast::<u32>().write(0);
        at.add(0x148).cast::<u64>().write(0);
        game::<Part>(ORDER_LIST_END)(list(0x130));
        at.add(0xCC).cast::<u32>().write(0);
        if !list(0xD0).is_null() {
            game::<Part>(FREE)(list(0xD0));
        }
    }
}

/// Where an order keeps what the car is to look like.
const ORDER_LOOK: usize = 0xD8;

/// What a car looks like now, all zeros for anything else.
///
/// # Safety
/// `vehicle` is a living entity of this frame. See `set_clock`.
pub unsafe fn look(vehicle: *const u8) -> Look {
    type Find = unsafe extern "system" fn(u32) -> *const u8;
    unsafe {
        let id = vehicle.add(0x9C).cast::<u32>().read();
        if id & 0x3E_0000 != 0x4_0000 {
            return [0; 19];
        }
        let _lock = ScriptLock::take();
        let made = game::<Find>(LOOK_OF)(id);
        // A car without this part gives a place right at the start of memory.
        if (made as usize) < 0x1_0000 {
            return [0; 19];
        }
        let mut look = made.cast::<Look>().read_unaligned();
        let now = game::<Find>(PAINT_OF)(id);
        if !now.is_null() {
            let preset = now.add(0x2E4).cast::<u32>().read();
            if preset != 0 {
                // One look by name, not any of a group.
                look[0] = 0;
                look[PRESET] = preset;
            }
        }
        look
    }
}

/// # Safety
/// See `set_clock`.
pub unsafe fn paint([a, b]: Handle, preset: u32) {
    unsafe { call(PAINT, &mut [a, b, preset.into()]) };
}

/// A row the way the game hands one over.
#[repr(C)]
struct Row<T>(u32, u32, *const T);

impl<T> Row<T> {
    fn of(v: &[T]) -> Self {
        Row(v.len() as u32, v.len() as u32, v.as_ptr())
    }
}

/// The game's number for a list of clothes.
pub type List = u32;

unsafe fn new_list() -> Option<List> {
    let list = unsafe { call(NEW_LIST, &mut [0; 1]) } as u32;
    (list as u16 != u16::MAX).then_some(list)
}

/// # Safety
/// See `set_clock`. A list that is gone already is fine.
pub unsafe fn end_list(list: List) {
    unsafe { call(END_LIST, &mut [list.into()]) };
}

/// All that someone wears.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn worn([a, b]: Handle) -> Option<Clothes> {
    type Find = unsafe extern "system" fn(List) -> *const u8;
    unsafe {
        let list = new_list()?;
        let copied = call(COPY_WORN, &mut [a, b, list.into()]) as u8 != 0;
        let at = game::<Find>(LIST)(list);
        let mut out = None;
        if copied && !at.is_null() {
            let _lock = ScriptLock::take();
            let count = |lane: usize| at.add(lane).cast::<u32>().read() as usize;
            let items = at.add(0x50).cast::<*const [u32; 2]>().read();
            let marks = at.add(0x70).cast::<*const [u32; 3]>().read();
            let (n, m) = (count(0x4C), count(0x6C));
            if (1..=MOST_WORN).contains(&n) && !items.is_null() {
                let mut clothes = Clothes {
                    items: std::slice::from_raw_parts(items, n).to_vec(),
                    marks: Vec::new(),
                };
                if (1..=MOST_MARKS).contains(&m) && !marks.is_null() {
                    clothes.marks = std::slice::from_raw_parts(marks, m).to_vec();
                    clothes.marks.retain(|m| m[0] != 0);
                }
                out = Some(clothes);
            }
        }
        end_list(list);
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dressing {
    Ready,
    Worn,
    Failed,
}

static DRESSING: Mutex<Vec<(List, Dressing)>> = Mutex::new(Vec::new());

/// What became of the lists `mine` says yes to since the last time.
pub fn dressing(mine: impl Fn(List) -> bool) -> Vec<(List, Dressing)> {
    let mut all = DRESSING.lock().unwrap_or_else(PoisonError::into_inner);
    let (out, mut left): (Vec<_>, Vec<_>) = all.drain(..).partition(|d| mine(d.0));
    // Lists that were given up have nobody who asks.
    let old = left.len().saturating_sub(64);
    left.drain(..old);
    *all = left;
    out
}

unsafe fn tell(list: *const u32, what: Dressing) {
    if !list.is_null() {
        let list = unsafe { list.read() };
        DRESSING
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((list, what));
    }
}
unsafe extern "system" fn list_ready(list: *const u32) {
    unsafe { tell(list, Dressing::Ready) }
}
unsafe extern "system" fn list_worn(list: *const u32) {
    unsafe { tell(list, Dressing::Worn) }
}
unsafe extern "system" fn list_failed(list: *const u32) {
    unsafe { tell(list, Dressing::Failed) }
}

/// Makes these clothes ready to be worn; `dressing` says when they are.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn build(clothes: &Clothes) -> Option<List> {
    type Add = unsafe extern "system" fn(*const [u32; 2], List, u8, u8) -> u8;
    type Marks = unsafe extern "system" fn(List, *const Row<[u32; 3]>);
    type Build = unsafe extern "system" fn(
        List,
        *const Row<List>,
        *const Row<[u32; 3]>,
        u8,
        u8,
        *const Later,
        *const Later,
    ) -> u8;
    unsafe {
        let from = new_list()?;
        let Some(list) = new_list() else {
            end_list(from);
            return None;
        };
        for item in &clothes.items {
            game::<Add>(ADD_WORN)(item, from, 0, 0);
        }
        if !clothes.marks.is_empty() {
            game::<Marks>(ADD_MARKS)(from, &Row::of(&clothes.marks));
        }
        let later = |call: *const c_void| Later(&raw const list, call, later_copy, later_end);
        let begun = game::<Build>(BUILD)(
            list,
            &Row::of(&[from]),
            &Row(0, 0, std::ptr::null()),
            6,
            0,
            &later(list_ready as *const c_void),
            &later(list_failed as *const c_void),
        );
        end_list(from);
        if begun == 0 {
            end_list(list);
            return None;
        }
        Some(list)
    }
}

/// Puts on what `build` made ready; `dressing` says when it is done.
///
/// # Safety
/// `person` is a living person of this frame. See `set_clock`.
pub unsafe fn wear(person: *const u8, list: List) -> bool {
    type Wear = unsafe extern "system" fn(*const u8, List, *const Later, *const Later) -> u8;
    let later = |call: *const c_void| Later(&raw const list, call, later_copy, later_end);
    unsafe {
        game::<Wear>(WEAR)(
            person,
            list,
            &later(list_worn as *const c_void),
            &later(list_failed as *const c_void),
        ) != 0
    }
}

/// What someone has in one of the places for things, zeros for nothing.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn held([a, b]: Handle, spot: u32) -> Handle {
    let back = unsafe { call_wide(HELD, &mut [a, b, spot.into()]) };
    [back[0], back[1]]
}

/// Null when it is gone or something else than an object.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn object(thing: Handle) -> *const u8 {
    if thing[0] == 0 {
        return std::ptr::null();
    }
    let _lock = unsafe { ScriptLock::take() };
    unsafe { game::<unsafe extern "system" fn(*const Handle) -> *const u8>(OBJECT_BY)(&thing) }
}

/// The game does not show it in this frame. Only the picture changes, and what
/// it holds is still seen. False when the game has no room for one more.
///
/// # Safety
/// `entity` is a living entity of this frame. See `set_clock`.
pub unsafe fn unseen(entity: *const u8) -> bool {
    type Show = unsafe extern "system" fn(*const u8, u32, u8) -> u8;
    unsafe {
        let _lock = ScriptLock::take();
        game::<Show>(UNSEEN)(entity, 0, 1) != 0
    }
}

/// Whether it was left out of the last picture.
///
/// # Safety
/// `entity` is a living entity of this frame.
pub unsafe fn was_unseen(entity: *const u8) -> bool {
    unsafe { entity.add(0x90).read_volatile() == 0 }
}

/// Where the picture is taken from.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn eye() -> [f32; 3] {
    let to = unsafe { call_wide(FINAL_PLACE, &mut [0]) };
    let [x, y] = [to[0], to[0] >> 32].map(|v| f32::from_bits(v as u32));
    [x, y, f32::from_bits(to[1] as u32)]
}

/// # Safety
/// `entity` is a living entity of this frame.
pub unsafe fn visible(entity: *const u8) -> bool {
    unsafe { entity.add(0x34).read() & 1 != 0 }
}

/// # Safety
/// `object` is a living object of this frame. See `set_clock`.
pub unsafe fn move_object(object: *const u8, place: [f32; 3], turn: [f32; 4]) {
    unsafe {
        let _lock = ScriptLock::take();
        set_matrix(object, &car::moved(&matrix(object), place, turn), false);
    }
}

/// Only shows something: it does not fall and nobody bumps into it.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn hold_still([a, b]: Handle) {
    unsafe {
        call(FREEZE, &mut [a, b, 1]);
    }
    unsafe { bump([a, b], false) };
}

/// It lies in the world like any other thing.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn loosen([a, b]: Handle) {
    unsafe {
        call(FREEZE, &mut [a, b, 0]);
        bump([a, b], true);
    }
}

/// How this is carried when it can be picked up, else 0.
///
/// # Safety
/// `object` is a living object of this frame. See `set_clock`.
pub unsafe fn carry_way(object: *const u8) -> u32 {
    unsafe {
        let _lock = ScriptLock::take();
        let task = game::<unsafe extern "system" fn(*const u8) -> *const u8>(CARRY_TASK)(object);
        if task.is_null() {
            return 0;
        }
        let way = task.add(CARRY_WAY).cast::<*const u8>().read();
        if way.is_null() {
            0
        } else {
            way.add(8).cast::<u32>().read()
        }
    }
}

/// The caller holds ScriptLock. Check on this thread, never cache across frames.
unsafe fn has_script_resources() -> bool {
    unsafe { game::<unsafe extern "system" fn() -> usize>(SCRIPT_RESOURCES)() != 0 }
}

/// Request a carry configuration only when the current script can own it.
/// 44F1DD0 unconditionally dereferences A54D90's result at 44F1E33.
/// A missing manager means defer, without entering the native at all.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn ask_carry([a, b]: Handle, way: u32) -> bool {
    unsafe {
        let _lock = ScriptLock::take();
        if !has_script_resources() || hook_catch::given_up(CARRY_ASK) {
            return false;
        }
        call(CARRY_ASK, &mut [way.into(), a, b]);
        if hook_catch::given_up(CARRY_ASK) {
            return false;
        }
    }
    true
}

/// Makes it fit to be picked up; `false` as long as the game is not ready.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn make_carriable([a, b]: Handle, way: u32) -> bool {
    unsafe {
        let _lock = ScriptLock::take();
        if !has_script_resources() || call(CARRY_READY, &mut [way.into(), a, b]) as u8 == 0 {
            return false;
        }
        call(CARRIABLE, &mut [a, b, way.into(), 0, 0, 0, 0]);
        if hook_catch::given_up(CARRIABLE) {
            return false;
        }
    }
    true
}

/// Out of the hands of whoever has it.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn let_go([a, b]: Handle) {
    unsafe { call(LET_GO, &mut [a, b, 0, 0]) };
}

/// Whom they hold in a grip, and whether that one is held by the game's own
/// word. `None` when it is they who are held.
///
/// # Safety
/// See `manner`.
pub(crate) unsafe fn grips([a, b]: Handle) -> Option<(*const u8, bool)> {
    unsafe {
        if call(GRAPPLES, &mut [a, b]) & 0xFF == 0 {
            return None;
        }
        let [x, y, ..] = call_wide(GRIP_OTHER, &mut [a, b]);
        let who = person([x, y]);
        (!who.is_null()).then(|| (who, call(GRAPPLED, &mut [x, y]) & 0xFF != 0))
    }
}

/// The first thing (or person) that someone carries.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn carried([a, b]: Handle) -> Handle {
    let back = unsafe { call_wide(CARRIED, &mut [a, b]) };
    [back[0], back[1]]
}

/// Whether anybody can touch it.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn bump([a, b]: Handle, on: bool) {
    unsafe { call(COLLISION, &mut [a, b, on.into(), 0, 0]) };
}

/// Whether something is stuck in somebody, or hangs on something.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn hangs_on([a, b]: Handle, [c, d]: Handle) -> bool {
    unsafe { call(HANGS_ON, &mut [a, b, c, d]) as u8 != 0 }
}

/// Lets it fall from where it hangs.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn come_off([a, b]: Handle) {
    unsafe { call(COME_OFF, &mut [a, b, 1, 1]) };
}

/// # Safety
/// See `set_clock`.
pub unsafe fn delete_object(thing: Handle) {
    unsafe {
        let object = object(thing);
        if !object.is_null() {
            let _lock = ScriptLock::take();
            game::<unsafe extern "system" fn(*const u8, u8)>(REMOVE_OBJECT)(object, 0);
        }
    }
}

static MADE_OBJECTS: Mutex<Vec<(u32, Handle)>> = Mutex::new(Vec::new());

/// What came since the last time, with the numbers it was ordered under, of
/// those that are asked for.
pub fn made_objects(which: impl Fn(u32) -> bool) -> Vec<(u32, Handle)> {
    let mut all = MADE_OBJECTS.lock().unwrap_or_else(PoisonError::into_inner);
    let (out, rest) = std::mem::take(&mut *all)
        .into_iter()
        .partition(|m: &(u32, Handle)| which(m.0));
    *all = rest;
    out
}

unsafe extern "system" fn object_made(number: *const u32, _: u32, object: *const u8) {
    if number.is_null() || object.is_null() {
        return;
    }
    // The same as the game's own function here does (`0x4C21D50`).
    let mut handle = [0u64; 2];
    unsafe {
        game::<unsafe extern "system" fn(*const u8, u8, u8, u8) -> u8>(OBJECT_ROOM)(
            object, 0, 0, 0,
        );
        game::<unsafe extern "system" fn(*const u8, *mut Handle, u32)>(HANDLE)(
            object,
            &mut handle,
            2,
        );
        MADE_OBJECTS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((number.read(), handle));
    }
}

/// Why a thing can't be made now. Most models are known only while the part of
/// the map that brings them is there, so it may be made a little later.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NotMade {
    /// Nothing that is here now brings this model.
    Unknown,
    Person,
    Busy,
}

/// Has the game make one more of something. It comes some frames later.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn order_object(thing: &Thing) -> Result<(), NotMade> {
    type Info = unsafe extern "system" fn(u64, *mut u32, u32) -> *const u8;
    type New = unsafe extern "system" fn(*mut u8, u64, u32);
    type Send = unsafe extern "system" fn(
        *mut Order,
        *const Later,
        *const Later,
        *const Later,
        *const Nothing,
    ) -> i32;
    #[repr(C, align(32))]
    struct Order([u8; 0x400]);
    #[repr(C, align(32))]
    struct Nothing([u8; 32]);
    let mut order = Order([0; 0x400]);
    let at = order.0.as_mut_ptr();
    let later = |call: *const c_void| Later(&raw const thing.id, call, later_copy, later_end);
    unsafe {
        let _lock = ScriptLock::take();
        let mut index = [0xFFFFu32, 0];
        let info = game::<Info>(MODEL_INFO)(thing.model, index.as_mut_ptr(), 0);
        if info.is_null() {
            return Err(NotMade::Unknown);
        }
        if info.add(0x99).read() & 7 == 6 {
            return Err(NotMade::Person);
        }
        game::<New>(OBJECT_ORDER)(at, thing.model, 5);
        let place = car::moved(&[[0.0; 4]; 4], thing.place, thing.turn);
        at.cast::<Matrix>().write(place);
        at.add(0x40).write(0);
        at.add(0x64).cast::<u32>().write(0);
        *at.add(0x91) |= 1;
        *at.add(0x92) = *at.add(0x92) & 0xF6 | 1;
        let sent = game::<Send>(OBJECT_SEND)(
            &mut order,
            &later(object_made as *const c_void),
            &later(car_failed as *const c_void),
            &later(car_wanted as *const c_void),
            &Nothing([0; 32]),
        );
        (sent != -1).then_some(()).ok_or(NotMade::Busy)
    }
}

static MADE_GUNS: Mutex<Vec<(u32, Handle)>> = Mutex::new(Vec::new());

/// Weapons that came since the last time, with the numbers from `order_gun`.
/// Only those `mine` says yes to.
pub fn made_guns(mine: impl Fn(u32) -> bool) -> Vec<(u32, Handle)> {
    let mut all = MADE_GUNS.lock().unwrap_or_else(PoisonError::into_inner);
    let (out, left) = all.drain(..).partition(|m| mine(m.0));
    *all = left;
    out
}

unsafe extern "system" fn gun_made(number: *const u32, _: u32, object: *const u8) {
    if number.is_null() || object.is_null() {
        return;
    }
    let mut handle = [0u64; 2];
    unsafe {
        game::<unsafe extern "system" fn(*const u8, *mut Handle, u32)>(HANDLE)(
            object,
            &mut handle,
            2,
        );
        game::<unsafe extern "system" fn(*const u8, u32)>(KEEP_OBJECT)(object, 5);
        MADE_GUNS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((number.read(), handle));
    }
}

/// Has the game put a weapon there, with `take` one that anybody can pick up. It
/// comes some frames later. Parts this game does not know are left out by it.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn order_gun(id: u32, place: [f32; 3], gun: &Gun, take: bool) -> bool {
    unsafe { order_parts(id, place, (gun.kind, gun.loaded), &gun.parts, take) }
}

/// The same with as many parts as the game takes.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn order_parts(
    id: u32,
    [x, y, z]: [f32; 3],
    (kind, loaded): (u32, u16),
    all: &[u32],
    take: bool,
) -> bool {
    const MOST: usize = hook_guns::MOST_ON_IT;
    /// As the game keeps a function with something of its own.
    #[repr(C, align(16))]
    struct Kept {
        own: [u32; 20],
        call: *const c_void,
        copy: unsafe extern "system" fn(*mut u32, *const u32),
        end: unsafe extern "system" fn(*mut u32),
    }
    #[repr(C, align(16))]
    struct Wish([u32; 36]);
    #[repr(C, align(16))]
    struct Parts([u32; 10 + MOST]);
    type Make = unsafe extern "system" fn(*const Wish, u32, *mut Kept, *mut Kept) -> i32;
    let mut parts = Parts([0; 10 + MOST]);
    let some = all.iter().filter(|p| **p != 0).take(MOST);
    let mut count = 0;
    for part in some {
        parts.0[10 + count] = *part;
        count += 1;
    }
    // How many there are, and how many bytes from one to the next.
    (parts.0[2], parts.0[4]) = (count as u32, 4);
    let list = &raw const parts as u64;
    let mut wish = Wish([0; 36]);
    let set = [
        (0x18, kind),
        (0x20, list as u32),
        (0x24, (list >> 32) as u32),
        (0x40, x.to_bits()),
        (0x44, y.to_bits()),
        (0x48, z.to_bits()),
        // Without this it only looks like something to pick up: nobody can.
        (0x78, take.into()),
        (0x7C, loaded.into()),
        (0x80, 1),
    ];
    set.iter().for_each(|(at, value)| wish.0[at / 4] = *value);
    let kept = |call: *const c_void| {
        let mut own = [0; 20];
        own[0] = id;
        Kept {
            own,
            call,
            copy: later_copy,
            end: later_end,
        }
    };
    unsafe {
        let _lock = ScriptLock::take();
        game::<Make>(WORLD_ITEM)(
            &wish,
            0,
            &mut kept(gun_made as *const c_void),
            &mut kept(car_failed as *const c_void),
        ) != -1
    }
}

/// What a weapon that lies there is made of, `None` for other things.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn as_gun(of: Handle) -> Option<Gun> {
    const KIND: usize = 0x28;
    const PARTS: usize = 0x44;
    const LOADS: usize = 0x328;
    const LOAD_COUNT: usize = 0x330;
    const LOAD: usize = 0x338;
    /// The name of a kind of weapon, and of a part.
    const NAME: usize = 0x20;
    unsafe {
        let thing = object(of);
        if thing.is_null() {
            return None;
        }
        let _lock = ScriptLock::take();
        let number = thing.add(0x9C).cast::<u32>().read();
        let weapon = game::<unsafe extern "system" fn(u32) -> *const u8>(WEAPON)(number);
        if weapon.is_null() {
            return None;
        }
        let name = |at: usize| {
            let what = weapon.add(at).cast::<*const u8>().read();
            if what.is_null() {
                0
            } else {
                what.add(NAME).cast::<u32>().read()
            }
        };
        let mut gun = Gun {
            kind: name(KIND),
            ..Gun::default()
        };
        let count = weapon.add(PARTS).cast::<u32>().read() as usize;
        for (i, part) in gun.parts.iter_mut().enumerate().take(count) {
            *part = name(PARTS + 4 + i * 8);
        }
        let loads = weapon.add(LOADS).cast::<*const u8>().read();
        let load = weapon.add(LOAD).cast::<u32>().read();
        if !loads.is_null() && load < weapon.add(LOAD_COUNT).cast::<u16>().read().into() {
            let loaded = loads.add(load as usize * 0x14 + 0xC).cast::<i32>().read();
            gun.loaded = loaded.clamp(0, i32::from(u16::MAX)) as u16;
        }
        (gun.kind != 0).then_some(gun)
    }
}

/// How far the effect of changing characters is.
///
/// # Safety
/// In place of the game's scripts step.
pub unsafe fn effect() -> View {
    unsafe {
        View {
            going: call(EFFECT_ON, &mut [0; 2]) as u8 != 0,
            swept: call(SWEPT, &mut [0; 2]) as i32,
            up: call(SKY_UP, &mut [0; 2]) as i32,
        }
    }
}

/// Whether the game would only sweep over from one place to the other.
///
/// # Safety
/// See `effect`.
pub unsafe fn near_for_effect(from: [f32; 3], to: [f32; 3]) -> bool {
    let [a, b] = [from, to].map(|[x, y, z]| {
        let pair = |a: f32, b: f32| u64::from(a.to_bits()) | u64::from(b.to_bits()) << 32;
        [pair(x, y), pair(z, 0.0)]
    });
    unsafe { call(SWITCH_KIND, &mut [a[0], a[1], b[0], b[1]]) as u32 == 3 }
}

/// Starts the sweep from one person to the other.
///
/// # Safety
/// See `effect`.
pub unsafe fn sweep(from: Handle, to: Handle) {
    #[repr(C, align(16))]
    struct Way(Handle, Handle, [u32; 4]);
    let way = Way(from, to, [0; 4]);
    unsafe { call(SWEEP, &mut [&raw const way as u64, 0]) };
}

/// Starts the way through the sky.
///
/// # Safety
/// See `effect`.
pub unsafe fn sky([x, y, z]: [f32; 3], [a, b, c]: [f32; 3]) {
    #[repr(C, align(16))]
    struct Way {
        from: [f32; 4],
        to: [f32; 4],
        models: [u64; 2],
        heading: f32,
        own: [u8; 4],
        flags: u32,
        kind: u32,
    }
    let way = Way {
        from: [x, y, z, 0.0],
        to: [a, b, c, 0.0],
        models: [0; 2],
        heading: 0.0,
        own: [0; 4],
        // What the scripts always pass.
        flags: 0x1_0200,
        kind: 1,
    };
    unsafe { call(SKY, &mut [&raw const way as u64, 0]) };
}

/// Lets the camera come down out of the sky.
///
/// # Safety
/// See `effect`.
pub unsafe fn come_down() {
    unsafe {
        call(SKY_DOWN, &mut [0; 2]);
        call(SKY_END, &mut [0; 2]);
    }
}

/// Ends the effect at once.
///
/// # Safety
/// See `effect`.
pub unsafe fn stop_effect() {
    unsafe { call(EFFECT_STOP, &mut [0; 2]) };
}

/// The model of a character, 0 when the game has none.
///
/// # Safety
/// See `effect`.
pub unsafe fn model_of(character: u32) -> u64 {
    unsafe { call(MODEL_OF, &mut [character.into(), 0]) }
}

/// Every character the game knows by name: its number, and what it is called on
/// the screen, empty for nothing.
///
/// # Safety
/// See `effect`.
pub unsafe fn characters() -> Vec<(u32, String)> {
    type Shown = unsafe extern "system" fn(u32) -> u32;
    type Text = unsafe extern "system" fn(u32, u32) -> *const std::ffi::c_char;
    const GROUP: usize = 0x110;
    const MOST: u32 = 4096;
    unsafe {
        let _lock = ScriptLock::take();
        let at = (BASE.load(Ordering::Acquire) + CHARACTERS) as *const u8;
        let groups = at.cast::<u32>().read();
        let first = at.add(8).cast::<*const u8>().read();
        if first.is_null() || groups > MOST {
            return Vec::new();
        }
        let mut all = Vec::new();
        for place in 0..groups as usize * 16 {
            let group = first.add(place / 16 * GROUP);
            // The highest bit is set for a place with nobody.
            if group.add(place % 16).read() & 0x80 != 0 {
                continue;
            }
            let number = group.add(16 + place % 16 * 16).cast::<u32>().read();
            let shown = game::<Shown>(SHOWN_NAME)(number);
            let text = match shown {
                0 => std::ptr::null(),
                shown => game::<Text>(TEXT_OF)(shown, 0),
            };
            let text = match text.is_null() {
                true => String::new(),
                false => std::ffi::CStr::from_ptr(text).to_string_lossy().into(),
            };
            all.push((number, text));
        }
        all
    }
}

/// The models of all people the game has right now, without animals.
///
/// # Safety
/// See `effect`.
pub unsafe fn people_models() -> Vec<u64> {
    /// What a model is for, and its kind of person: see `IS_HUMAN`.
    const PERSON: u8 = 6;
    const ANIMAL: u32 = 0xF6A7_0676;
    const MOST: u32 = 0x3F_FFFF;
    unsafe {
        let _lock = ScriptLock::take();
        let at = (BASE.load(Ordering::Acquire) + MODELS) as *const u8;
        let first = at.cast::<*const u8>().read();
        let size = at.add(0x8).cast::<u32>().read() as usize;
        // All places; how many are in use (0x10) says nothing about where.
        let count = at.add(0xC).cast::<u32>().read();
        let used = at.add(0x28).cast::<*const u8>().read();
        if first.is_null() || used.is_null() || count > MOST {
            return Vec::new();
        }
        (0..count)
            .filter_map(|n| {
                if used.add(n as usize / 8).read() >> (n % 8) & 1 == 0 {
                    return None;
                }
                let info = first.add(n as usize * size).cast::<*const u8>().read();
                if info.is_null() || info.add(0x99).read() & 7 != PERSON {
                    return None;
                }
                // Only what is laid out as we think says what kind it is.
                let own = info.add(0x5C).cast::<u32>().read() & MOST == n;
                let animal = own && info.add(0x264).cast::<u32>().read() == ANIMAL;
                (!animal).then(|| info.add(0x60).cast::<u64>().read())
            })
            .filter(|model| *model != 0)
            .collect()
    }
}

/// # Safety
/// See `effect`.
pub unsafe fn is_human([a, b]: Handle) -> bool {
    unsafe { call(IS_HUMAN, &mut [a, b]) & 0xFF != 0 }
}

/// # Safety
/// See `effect`.
pub unsafe fn is_male([a, b]: Handle) -> bool {
    unsafe { call(IS_MALE, &mut [a, b]) & 0xFF != 0 }
}

/// # Safety
/// See `effect`.
pub unsafe fn load_model(model: u64) {
    unsafe { call(LOAD_MODEL, &mut [model, 0]) };
}

/// # Safety
/// See `effect`.
pub unsafe fn model_loaded(model: u64) -> bool {
    unsafe { call(MODEL_LOADED, &mut [model, 0]) as u8 != 0 }
}

/// Null when they are gone.
///
/// # Safety
/// See `effect`.
pub unsafe fn person(who: Handle) -> *const u8 {
    if who[0] == 0 {
        return std::ptr::null();
    }
    let _lock = unsafe { ScriptLock::take() };
    unsafe { game::<unsafe extern "system" fn(*const Handle) -> *const u8>(PERSON_BY)(&who) }
}

/// # Safety
/// See `effect`.
pub unsafe fn delete_person(who: Handle) {
    unsafe {
        let person = person(who);
        if !person.is_null() {
            remove_person(person);
        }
    }
}

/// The last order for someone the game gave up on, and its reason.
static FAILED_PERSON: Mutex<Option<(u32, u32)>> = Mutex::new(None);

pub fn failed_person() -> Option<(u32, u32)> {
    (FAILED_PERSON.lock().unwrap_or_else(PoisonError::into_inner)).take()
}

unsafe extern "system" fn person_failed(number: *const u32, why: u32) {
    if !number.is_null() {
        let failed = Some((unsafe { number.read() }, why));
        *FAILED_PERSON.lock().unwrap_or_else(PoisonError::into_inner) = failed;
    }
}

static OWN_LOADS: AtomicUsize = AtomicUsize::new(0);
/// Milliseconds since the first look: when the game was last seen waiting, and
/// since when, 0 for not.
static WAITS: AtomicU64 = AtomicU64::new(0);
static WAITS_SINCE: AtomicU64 = AtomicU64::new(0);

fn clock() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_millis() as u64
        + 1
}

/// Frames in a row that took as long as one with a picture does.
static DRAWN: AtomicU32 = AtomicU32::new(0);

/// A step of the game came `gap` after the one before.
pub fn frame_seen(gap: std::time::Duration) {
    /// Behind a black loading screen a frame is a thousandth of a second.
    const PICTURE: std::time::Duration = std::time::Duration::from_millis(4);
    if gap < PICTURE {
        DRAWN.store(0, Ordering::Release);
    } else {
        let many = DRAWN.load(Ordering::Acquire);
        DRAWN.store(many.saturating_add(1), Ordering::Release);
    }
}

/// The game waits for things around a place. On a full PC it does so nearly
/// all the time while one plays.
pub fn still_loading() -> bool {
    let last = WAITS.load(Ordering::Acquire);
    last != 0 && clock().saturating_sub(last) < 500
}

/// It waits behind a loading screen, like after a death: nobody may ask it for
/// more then. Not while it is played.
pub fn waits_for_loading() -> bool {
    const PLAYED: u32 = 10;
    still_loading() && DRAWN.load(Ordering::Acquire) < PLAYED
}

/// While it waits, the game counts what does not get on, and ends itself when
/// that is not less after three frames. Without a picture to draw a frame is a
/// thousandth of a second here, so a slow moment was a crash. It gets a minute.
unsafe extern "system" fn loads_around(all: *mut u8) {
    const PATIENCE: u64 = 60_000;
    unsafe {
        let own = OWN_LOADS.load(Ordering::Acquire);
        std::mem::transmute::<usize, unsafe extern "system" fn(*mut u8)>(own)(all);
        // Whether it waits, and the frames without anything new to ask for.
        if all.add(0x4A4).read() != 1 {
            WAITS.store(0, Ordering::Release);
            WAITS_SINCE.store(0, Ordering::Release);
            return;
        }
        let now = clock();
        WAITS.store(now, Ordering::Release);
        let since = match WAITS_SINCE.load(Ordering::Acquire) {
            0 => {
                WAITS_SINCE.store(now, Ordering::Release);
                now
            }
            since => since,
        };
        let frames = all.add(0xDF0).cast::<u32>();
        if now - since < PATIENCE && frames.read() > 2 {
            frames.write(1);
        }
    }
}

/// Nothing the player presses or moves counts in this frame: what scripts do
/// with one control at a time, for all there are.
///
/// # Safety
/// In place of the game's scripts step.
pub unsafe fn no_controls() {
    type Off = unsafe extern "system" fn(*mut u8, *const [u8; 4], u32);
    const MOST: usize = 4096;
    unsafe {
        let _lock = ScriptLock::take();
        let pad = game::<unsafe extern "system" fn(u32) -> *mut u8>(CONTROLS_OF)(0);
        if pad.is_null() {
            return;
        }
        let controls = pad.add(0x2C0);
        let count = controls.add(0x44).cast::<u32>().read() as usize;
        if controls.add(0x48).cast::<usize>().read() == 0 || count > MOST {
            return;
        }
        // Its number, and which making of the list it is of. There is no 0.
        let age = controls.add(0x2785).read();
        for i in 1..count {
            let [low, high] = (i as u16).to_le_bytes();
            game::<Off>(CONTROL_OFF)(controls, &[low, high, age, 0], 0);
        }
    }
}

/// The game's own notice at the edge of the screen, with its sound, as the
/// function behind `0x44C1D30` makes it out of what a script fills in. The
/// picture is the one the phone shows for a sender it doesn't know.
///
/// # Safety
/// In place of the game's scripts step.
pub unsafe fn toast(title: &str, words: &str, seconds: f32) -> bool {
    use crate::menu::number_of;
    type Room = unsafe extern "system" fn(usize) -> *mut u8;
    type Base = unsafe extern "system" fn(*mut u8, u32, *const *const u8, *const u8);
    type Picture = unsafe extern "system" fn(*mut u8);
    type Copy = unsafe extern "system" fn(*const u8, i32) -> *mut u8;
    type Post = unsafe extern "system" fn(*mut u8, u32, *mut u8) -> i32;
    const SIZE: usize = 0xC8;
    const TOASTS: u32 = 0xC;
    const UNKNOWN_SENDER: u64 = 0x2B1E_7A73_8B07_F219;
    let text = |t: &str| -> Vec<u8> { t.bytes().filter(|b| *b != 0).chain([0]).collect() };
    unsafe {
        let _lock = ScriptLock::take();
        let feeds = game::<unsafe extern "system" fn() -> *mut u8>(FEEDS)();
        if feeds.is_null() {
            return false;
        }
        let new = game::<Room>(ALLOC)(SIZE);
        if new.is_null() {
            return false;
        }
        // Without a type to look in, every value starts out empty.
        let nothing = std::ptr::null();
        game::<Base>(FEED_BASE)(new, TOASTS, &nothing, std::ptr::null());
        let base = BASE.load(Ordering::Acquire);
        new.cast::<usize>().write(base + TOAST_WAYS);
        new.add(0x10).cast::<usize>().write(base + TOAST_WAYS_2);
        game::<Picture>(PICTURE)(new.add(0x58));
        new.add(0x90).write_bytes(0, 0xC4 - 0x90);
        let put = |at: usize, name: &str| new.add(at).cast::<u32>().write(number_of(name));
        put(0x34, "toast_feedcat_general");
        put(0x3C, "hud_toast_soundset");
        put(0x40, "collectible_update");
        new.add(0x4C).cast::<f32>().write(seconds);
        new.add(0x58).cast::<u64>().write(UNKNOWN_SENDER);
        for (at, words) in [(0x98, title), (0xA8, words)] {
            let own = game::<Copy>(COPY_WORDS)(text(words).as_ptr(), -1);
            new.add(at).cast::<*mut u8>().write(own);
        }
        new.add(0x48).cast::<u32>().write(TOASTS);
        game::<Post>(POST_FEED)(feeds, TOASTS, new) != 0
    }
}

/// Where the player's marker on the map is. The height may be missing.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn marker() -> Option<[f32; 3]> {
    unsafe {
        if call(HAS_MARKER, &mut [0]) & 0xFF == 0 {
            return None;
        }
        let back = call_wide(MARKER, &mut [0]);
        let at = [back[0], back[0] >> 32, back[1]].map(|v| f32::from_bits(v as u32));
        at.iter().all(|v| v.abs() < 30_000.0).then_some(at)
    }
}

/// # Safety
/// See `set_clock`.
pub unsafe fn repair([a, b]: Handle) {
    unsafe { call(REPAIR, &mut [a, b]) };
}

/// Which way the picture on the screen looks, in radians.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn looking() -> Option<[f32; 3]> {
    let back = unsafe { call_wide(FINAL_TURN, &mut [TURN_ORDER]) };
    let turn = [back[0], back[0] >> 32, back[1]].map(|v| f32::from_bits(v as u32));
    turn.iter().all(|v| v.abs() < 10.0).then_some(turn)
}

static MADE_TEST_CARS: Mutex<Vec<Handle>> = Mutex::new(Vec::new());

unsafe extern "system" fn test_car_made(_: *const u32, _: u32, vehicle: *const u8) {
    if !vehicle.is_null() {
        let car = unsafe { handle(vehicle) };
        (MADE_TEST_CARS
            .lock()
            .unwrap_or_else(PoisonError::into_inner))
        .push(car);
    }
}

pub fn made_test_cars() -> usize {
    std::mem::take(
        &mut *MADE_TEST_CARS
            .lock()
            .unwrap_or_else(PoisonError::into_inner),
    )
    .len()
}

/// A car for the test menu, see `order_car`.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn order_test_car(car: &Car, heading: f32) -> bool {
    unsafe { have_car_made(0, car, heading, test_car_made as *const c_void) }
}

static MADE_PEOPLE: Mutex<Vec<(u32, Handle)>> = Mutex::new(Vec::new());

/// Who came since the last time, with the numbers they were ordered under.
pub fn made_people() -> Vec<(u32, Handle)> {
    std::mem::take(&mut *MADE_PEOPLE.lock().unwrap_or_else(PoisonError::into_inner))
}

/// The same for people of the street, whose numbers are others.
static MADE_STREET_PEOPLE: Mutex<Vec<(u32, Handle)>> = Mutex::new(Vec::new());

pub fn made_street_people() -> Vec<(u32, Handle)> {
    std::mem::take(
        &mut *MADE_STREET_PEOPLE
            .lock()
            .unwrap_or_else(PoisonError::into_inner),
    )
}

unsafe extern "system" fn street_person_made(number: *const u32, _: u32, person: *const u8) {
    unsafe { person_is_made(number, person, &MADE_STREET_PEOPLE) }
}

unsafe extern "system" fn person_made(number: *const u32, _: u32, person: *const u8) {
    unsafe { person_is_made(number, person, &MADE_PEOPLE) }
}

/// The same for people who are only looked at.
static MADE_MODELS: Mutex<Vec<(u32, Handle)>> = Mutex::new(Vec::new());

pub fn made_models() -> Vec<(u32, Handle)> {
    std::mem::take(&mut *MADE_MODELS.lock().unwrap_or_else(PoisonError::into_inner))
}

unsafe extern "system" fn model_made(number: *const u32, _: u32, person: *const u8) {
    unsafe { person_is_made(number, person, &MADE_MODELS) }
}

/// The same for the body that is drawn in place of our own.
static MADE_TWINS: Mutex<Vec<(u32, Handle)>> = Mutex::new(Vec::new());

pub fn made_twins() -> Vec<(u32, Handle)> {
    std::mem::take(&mut *MADE_TWINS.lock().unwrap_or_else(PoisonError::into_inner))
}

unsafe extern "system" fn twin_made(number: *const u32, _: u32, person: *const u8) {
    unsafe {
        // Before anything else of the mod looks who is there.
        if !person.is_null()
            && let Some(number) = number_in_list(person)
        {
            leave_out(number);
        }
        person_is_made(number, person, &MADE_TWINS);
    }
}

/// See `made_twins`.
///
/// # Safety
/// See `effect`.
pub unsafe fn order_twin(number: u32, model: u64, place: [f32; 3]) -> bool {
    unsafe { have_person_made(number, model, place, twin_made as *const c_void) }
}

/// Somebody to look at, see `made_models`.
///
/// # Safety
/// See `effect`.
pub unsafe fn order_model(number: u32, model: u64, place: [f32; 3]) -> bool {
    unsafe { have_person_made(number, model, place, model_made as *const c_void) }
}

unsafe fn person_is_made(number: *const u32, person: *const u8, to: &Mutex<Vec<(u32, Handle)>>) {
    if number.is_null() || person.is_null() {
        return;
    }
    // The same as the game's own function here does (`0x4BED9C0`).
    let mut handle = [0u64; 2];
    unsafe {
        game::<unsafe extern "system" fn(*const u8, *mut Handle, u32)>(HANDLE)(
            person,
            &mut handle,
            2,
        );
        game::<unsafe extern "system" fn(*const u8, u32, u8, u8)>(KEEP)(person, 2, 1, 1);
        to.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((number.read(), handle));
    }
}

/// Has the game make someone new. They come some frames later. The model has to
/// be loaded.
///
/// # Safety
/// See `effect`.
pub unsafe fn order_person(number: u32, model: u64, place: [f32; 3]) -> bool {
    unsafe { have_person_made(number, model, place, person_made as *const c_void) }
}

/// Whether this model is one for people. It has to be loaded.
///
/// # Safety
/// See `effect`.
pub unsafe fn for_people(model: u64) -> bool {
    type Info = unsafe extern "system" fn(u64, *mut u32, u32) -> *const u8;
    let mut index = [0xFFFFu32, 0];
    unsafe {
        let _lock = ScriptLock::take();
        let info = game::<Info>(MODEL_INFO)(model, index.as_mut_ptr(), 0);
        !info.is_null() && info.add(0x99).read() & 7 == 6
    }
}

/// The same for the street, see `made_street_people`.
///
/// # Safety
/// See `effect`.
pub unsafe fn order_street_person(number: u32, model: u64, place: [f32; 3]) -> bool {
    unsafe { have_person_made(number, model, place, street_person_made as *const c_void) }
}

unsafe fn have_person_made(
    number: u32,
    model: u64,
    [x, y, z]: [f32; 3],
    made: *const c_void,
) -> bool {
    type Info = unsafe extern "system" fn(u64, *mut u32, u32) -> *const u8;
    type New = unsafe extern "system" fn(*mut u8, *const u32, *const [[f32; 4]; 4]);
    type Send = unsafe extern "system" fn(
        *const Later,
        *const Later,
        *const Later,
        *mut Order,
        u16,
        *const Nothing,
    ) -> i32;
    #[repr(C, align(32))]
    struct Order([u8; 0x400]);
    #[repr(C, align(32))]
    struct Nothing([u8; 32]);
    #[repr(C, align(32))]
    struct Place([[f32; 4]; 4]);
    let place = Place([
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [x, y, z, 0.0],
    ]);
    let mut order = Order([0; 0x400]);
    let at = order.0.as_mut_ptr();
    let later = |call: *const c_void| Later(&raw const number, call, later_copy, later_end);
    unsafe {
        let _lock = ScriptLock::take();
        let mut index = [0xFFFFu32, 0];
        let info = game::<Info>(MODEL_INFO)(model, index.as_mut_ptr(), 0);
        // Only a model for people.
        if info.is_null() || info.add(0x99).read() & 7 != 6 {
            return false;
        }
        game::<New>(PERSON_ORDER)(at, index.as_ptr(), &place.0);
        at.cast::<u16>().write(1);
        at.add(4).cast::<u32>().write(7);
        at.add(8).write(6);
        for flag in [0x61, 0x62, 0x63, 0x64, 0x6D, 0x73] {
            at.add(flag).write(1);
        }
        let sent = game::<Send>(PERSON_SEND)(
            &later(made),
            &later(person_failed as *const c_void),
            &later(car_wanted as *const c_void),
            &mut order,
            1,
            &Nothing([0; 32]),
        );
        sent != -1
    }
}

/// Who is no person of their own, see `leave_out`. 0 for nobody.
static LEFT_OUT: AtomicU32 = AtomicU32::new(0);

/// `everyone` does not have this one: it is only how we see ourselves.
pub fn leave_out(number: u32) {
    LEFT_OUT.store(number, Ordering::Relaxed);
}

/// Everyone (3) or every car (2) in the world, with their numbers: which place
/// in the list, which kind, and how often the place was used.
///
/// # Safety
/// See `set_clock`. The entities are alive for this frame.
pub unsafe fn everyone(kind: usize) -> Vec<(u32, *const u8)> {
    unsafe {
        let _lock = ScriptLock::take();
        let Some(list) = list_of(kind) else {
            return Vec::new();
        };
        let mut memory = Memory::new();
        let left_out = LEFT_OUT.load(Ordering::Relaxed);
        (0..list.count)
            .filter_map(|at| {
                let used = list.used(at)?;
                let number = at | (kind as u32) << 17 | used << 22;
                if number == left_out {
                    return None;
                }
                let one = list.first.add(at as usize * list.size);
                // The game marks a place as used before there is memory for it.
                (memory.has(one as usize, list.size) && is_intact(one)).then_some((number, one))
            })
            .collect()
    }
}

/// What of the game's memory can be read, as Windows says.
#[derive(Default)]
struct Memory {
    bad: std::ops::Range<usize>,
}

thread_local! {
    /// The stretches that were fine, and since when we know: asking takes long
    /// for a big one, and the lists are gone through many times a frame.
    static FINE: RefCell<(Option<Instant>, Vec<std::ops::Range<usize>>)> =
        const { RefCell::new((None, Vec::new())) };
}

impl Memory {
    fn new() -> Memory {
        const KNOWN: Duration = Duration::from_secs(1);
        FINE.with_borrow_mut(|(since, fine)| {
            if since.is_none_or(|t| t.elapsed() >= KNOWN) {
                *since = Some(Instant::now());
                fine.clear();
            }
        });
        Memory::default()
    }

    fn has(&mut self, at: usize, size: usize) -> bool {
        self.readable(at) && self.readable(at + size - 1)
    }

    fn readable(&mut self, at: usize) -> bool {
        const THERE: u32 = 0x1000;
        const NOT_TO_READ: u32 = 0x101;
        if FINE.with_borrow(|(_, fine)| fine.iter().any(|f| f.contains(&at))) {
            return true;
        }
        if self.bad.contains(&at) {
            return false;
        }
        let mut about = [0u64; 6];
        // SAFETY: a plain question, with room for the answer.
        if unsafe { VirtualQuery(at as _, &mut about, size_of_val(&about)) } == 0 {
            return false;
        }
        let part = about[0] as usize..(about[0] + about[3]) as usize;
        let (state, how) = (about[4] as u32, (about[4] >> 32) as u32);
        let good = state == THERE && how != 0 && how & NOT_TO_READ == 0;
        if good {
            FINE.with_borrow_mut(|(_, fine)| fine.push(part));
        } else {
            self.bad = part;
        }
        good
    }
}

/// One of the game's lists of entities.
struct Everything {
    first: *const u8,
    size: usize,
    count: u32,
    marks: *const u32,
    mask: u32,
}

impl Everything {
    /// How often this place was used, `None` when it is free.
    unsafe fn used(&self, at: u32) -> Option<u32> {
        if at >= self.count {
            return None;
        }
        let mark = unsafe { self.marks.add(at as usize).read() };
        (mark & self.mask == self.mask).then_some(mark >> 17 & 0x3FF)
    }
}

unsafe fn list_of(kind: usize) -> Option<Everything> {
    unsafe {
        let lists = (BASE.load(Ordering::Acquire) + LISTS) as *const *const u8;
        read_list(lists.add(kind).read())
    }
}

unsafe fn read_list(list: *const u8) -> Option<Everything> {
    unsafe {
        if list.is_null() {
            return None;
        }
        let out = Everything {
            first: list.cast::<*const u8>().read(),
            size: list.add(8).cast::<u32>().read() as usize,
            count: list.add(0xC).cast::<u32>().read(),
            marks: list.add(0x28).cast::<*const u32>().read(),
            mask: list.add(0x30).cast::<u32>().read(),
        };
        let sane = !out.first.is_null()
            && !out.marks.is_null()
            && out.mask != 0
            && out.size >= 0x100
            && out.count < 0x1_FFFF;
        sane.then_some(out)
    }
}

/// The number `everyone` gives this one.
///
/// # Safety
/// `entity` is a living entity. See `set_clock`.
pub unsafe fn number(entity: *const u8) -> Option<u32> {
    unsafe {
        let _lock = ScriptLock::take();
        number_in_list(entity)
    }
}

/// See `number`. Without the lock: a list stays where it is, and the entity's
/// own place in it does not change while it lives.
unsafe fn number_in_list(entity: *const u8) -> Option<u32> {
    unsafe {
        let kind = entity.add(0x30).read();
        let list = list_of(kind.into()).filter(|_| kind == 2 || kind == 3)?;
        let at = (entity as usize).checked_sub(list.first as usize)? / list.size;
        let at = u32::try_from(at).ok()?;
        Some(at | u32::from(kind) << 17 | list.used(at)? << 22)
    }
}

/// The other way round, null when they are gone.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn by_number(number: u32) -> *const u8 {
    unsafe {
        let _lock = ScriptLock::take();
        let (at, kind) = (number & 0x1_FFFF, (number >> 17 & 0x1F) as usize);
        list_of(kind)
            .filter(|_| kind == 2 || kind == 3)
            .filter(|l| l.used(at) == Some(number >> 22))
            .map_or(std::ptr::null(), |l| l.first.add(at as usize * l.size))
    }
}

/// The name of an entity's model, 0 when it has none yet.
///
/// # Safety
/// `entity` is a living entity. See `set_clock`.
pub unsafe fn entity_model(entity: *const u8) -> u64 {
    type Find = unsafe extern "system" fn(u32) -> *const u8;
    unsafe {
        let _lock = ScriptLock::take();
        let kind = entity.add(0x20).cast::<*const u8>().read();
        if kind.is_null() {
            return 0;
        }
        let info = game::<Find>(ENTITY_MODEL)(kind.add(0x5C).cast::<u32>().read());
        if info.is_null() {
            return 0;
        }
        info.add(0x60).cast::<u64>().read()
    }
}

/// Their skeleton as it is now, also when nobody looks at them.
///
/// # Safety
/// `entity` is a living entity. See `set_clock`.
pub unsafe fn skeleton_of(entity: *const u8) -> *const u8 {
    type Find = unsafe extern "system" fn(*const u8) -> *const u8;
    unsafe {
        let _lock = ScriptLock::take();
        let way = entity.cast::<*const u8>().read().add(SKELETON_OF);
        way.cast::<Find>().read()(entity)
    }
}

/// The same while something is drawn: another thread may wait for us with the
/// lock in its hands.
///
/// # Safety
/// `entity` is a living entity.
pub unsafe fn skeleton_drawn(entity: *const u8) -> *const u8 {
    type Find = unsafe extern "system" fn(*const u8) -> *const u8;
    unsafe {
        let way = entity.cast::<*const u8>().read().add(SKELETON_OF);
        way.cast::<Find>().read()(entity)
    }
}

/// Whether the game made it to fill the street, and no script holds on to it.
///
/// # Safety
/// `entity` is a living person or car. See `set_clock`.
pub unsafe fn by_chance(entity: *const u8) -> bool {
    type Find = unsafe extern "system" fn(*const u8, u32) -> *const u8;
    unsafe {
        // The game's own test for these kinds, in many places.
        let why = entity.add(0xE8).cast::<u32>().read() >> 18 & 15;
        if !(1..=5).contains(&why) {
            return false;
        }
        let _lock = ScriptLock::take();
        let kind = (BASE.load(Ordering::Acquire) + SCRIPT_PART_KIND) as *const u32;
        game::<Find>(SCRIPT_PART)(entity.add(0x10), kind.read()).is_null()
    }
}

/// What the game made an entity for, in its own numbers, and whether a script
/// holds on to it.
///
/// # Safety
/// `entity` is a living person or car. See `set_clock`.
pub unsafe fn made_for(entity: *const u8) -> (u32, bool) {
    type Find = unsafe extern "system" fn(*const u8, u32) -> *const u8;
    unsafe {
        let why = entity.add(0xE8).cast::<u32>().read() >> 18 & 15;
        let _lock = ScriptLock::take();
        let kind = (BASE.load(Ordering::Acquire) + SCRIPT_PART_KIND) as *const u32;
        let held = !game::<Find>(SCRIPT_PART)(entity.add(0x10), kind.read()).is_null();
        (why, held)
    }
}

/// Of the numbers of `made_for`: 1 to 5 fill the street, and the game takes them
/// away as it likes. This one is a script's, like the cars the mod has made.
pub const A_SCRIPTS: u32 = 7;

/// False, and nothing done, for what is neither a person nor a car.
///
/// # Safety
/// `entity` is a living person or car. See `set_clock`.
pub unsafe fn set_made_for(entity: *const u8, why: u32) -> bool {
    unsafe {
        let way = entity.cast::<*const u8>().read().add(MADE_FOR_OF);
        let way = way.cast::<usize>().read();
        let way = match way.wrapping_sub(BASE.load(Ordering::Acquire)) {
            TO_SET_MADE_FOR => SET_MADE_FOR,
            SET_CAR_MADE_FOR => SET_CAR_MADE_FOR,
            _ => return false,
        };
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(*const u8, u32)>(way)(entity, why);
        true
    }
}

/// Somebody of the street whom the friend's game has: this one must not take
/// them away. What they were made for until now, `None` when there is nothing to do.
///
/// # Safety
/// `entity` is a person of this frame. See `set_clock`.
pub unsafe fn keep(entity: *const u8) -> Option<u32> {
    let (why, script) = unsafe { made_for(entity) };
    if script || !(1..=5).contains(&why) {
        return None;
    }
    unsafe { set_made_for(entity, A_SCRIPTS) }.then_some(why)
}

/// One of the street again, unless a script of the game has them by now.
///
/// # Safety
/// `entity` is a person of this frame. See `set_clock`.
pub unsafe fn keep_no_more(entity: *const u8, why: u32) {
    if unsafe { made_for(entity) } == (A_SCRIPTS, false) {
        unsafe { set_made_for(entity, why) };
    }
}

/// False when the game keeps them for something.
///
/// # Safety
/// `person` is a living person of this frame. See `set_clock`.
pub unsafe fn remove_person(person: *const u8) -> bool {
    unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(*const u8) -> u8>(REMOVE_PERSON)(person) != 0
    }
}

/// # Safety
/// `car` is a living car of this frame with nobody in it. See `set_clock`.
pub unsafe fn remove_car(car: *const u8) -> bool {
    unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(*const u8) -> u8>(REMOVE_CAR)(car) != 0
    }
}

/// The game makes nobody and no car by itself in this frame.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn empty_streets() {
    for at in [
        FEW_PEOPLE,
        FEW_SCENES,
        FEW_WALKERS,
        FEW_CARS,
        FEW_DRIVERS,
        FEW_PARKED,
    ] {
        unsafe { call(at, &mut [0.0f32.to_bits().into(), 0]) };
    }
}

/// What the game had for police, boats and trains before we wanted none.
static STREETS_HAD: Mutex<Option<[bool; 3]>> = Mutex::new(None);

pub fn streets_calm() -> bool {
    STREETS_HAD
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some()
}

/// No police, boats and trains by chance, until it is taken back: these stay
/// set in the game.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn calm_streets(on: bool) {
    let mut had = STREETS_HAD.lock().unwrap_or_else(PoisonError::into_inner);
    if on == had.is_some() {
        return;
    }
    let to = match had.take() {
        Some(had) => had,
        None => {
            let base = BASE.load(Ordering::Acquire);
            let read = |at: usize| unsafe { ((base + at) as *const u8).read() != 0 };
            *had = Some([read(HAS_COPS), read(HAS_BOATS), !read(NO_TRAINS)]);
            [false; 3]
        }
    };
    for (at, to) in [RANDOM_COPS, RANDOM_BOATS, RANDOM_TRAINS]
        .into_iter()
        .zip(to)
    {
        unsafe { call(at, &mut [to.into()]) };
    }
}

/// Which carriage of a train this is, `None` for every other vehicle.
///
/// # Safety
/// `vehicle` is a living vehicle of this frame. See `set_clock`.
pub unsafe fn carriage(vehicle: *const u8) -> Option<u8> {
    Some(unsafe { carriage_part(vehicle)?.add(0x19).read() })
}

unsafe fn carriage_part(vehicle: *const u8) -> Option<*const u8> {
    unsafe {
        if !matches!(vehicle.add(0xFA).read(), 0xC..=0xE) {
            return None;
        }
        let _lock = ScriptLock::take();
        let number = vehicle.add(0x9C).cast::<u32>().read();
        let part = game::<unsafe extern "system" fn(u32) -> *const u8>(CARRIAGE)(number);
        (!part.is_null()).then_some(part)
    }
}

/// All trains, by their first carriage: number, kind, place and heading.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn trains() -> Vec<(u32, u32, [f32; 3], f32)> {
    const VEHICLES: usize = 2;
    let base = BASE.load(Ordering::Acquire);
    let all = unsafe { everyone(VEHICLES) }.into_iter();
    all.filter_map(|(id, vehicle)| unsafe {
        let part = carriage_part(vehicle).filter(|part| part.add(0x19).read() == 0)?;
        let kind = part.add(0x18).read();
        let kinds = ((base + TRAIN_KINDS) as *const *const u8).read();
        let count = ((base + TRAIN_KINDS_COUNT) as *const u16).read();
        if kinds.is_null() || u16::from(kind) >= count {
            return None;
        }
        let kind = kinds.add(usize::from(kind) * 0x48).cast::<u32>().read();
        let at = matrix(vehicle);
        Some((
            id,
            kind,
            crate::car::place_of(&at),
            at[0][1].atan2(at[1][1]),
        ))
    })
    .collect()
}

/// The carriage that someone stands or sits on, or is held by.
///
/// # Safety
/// `person` is a living person of this frame. See `set_clock`.
pub unsafe fn carriage_under(person: *const u8) -> Option<*const u8> {
    type Of = unsafe extern "system" fn(*const u8) -> *const u8;
    let below = unsafe {
        let _lock = ScriptLock::take();
        let number = person.add(0x9C).cast::<u32>().read();
        let part = game::<unsafe extern "system" fn(u32) -> *const u8>(GROUND_PART)(number);
        let mut below = std::ptr::null();
        if !part.is_null() && part.add(STANDS).read() & 8 != 0 {
            let short = part.add(STANDS_ON).cast::<u64>().read();
            below = game::<unsafe extern "system" fn(u64) -> *const u8>(BY_SHORT)(short);
        }
        if below.is_null() {
            below = person;
        }
        game::<Of>(FASTENED_TO)(below)
    };
    let vehicle = !below.is_null() && unsafe { below.add(0x30).read() } == 2;
    (vehicle && unsafe { carriage_part(below) }.is_some()).then_some(below)
}

/// The number and the first carriage of the train this is a part of, and its
/// place in it.
///
/// # Safety
/// `carriage` is a living one of this frame. See `set_clock`.
pub unsafe fn train_of(carriage: *const u8) -> Option<(u32, *const u8, u8)> {
    let at = unsafe { carriage_part(carriage)?.add(0x19).read() };
    let first = unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(*const u8) -> *const u8>(FIRST_CARRIAGE)(carriage)
    };
    if first.is_null() {
        return None;
    }
    Some((unsafe { train_number(first)? }, first, at))
}

unsafe fn train_number(first: *const u8) -> Option<u32> {
    const VEHICLES: usize = 2;
    let all = unsafe { everyone(VEHICLES) };
    all.into_iter().find(|v| v.1 == first).map(|v| v.0)
}

/// The first carriage of the train with this number here.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn train_by(number: u32) -> Option<*const u8> {
    const VEHICLES: usize = 2;
    let all = unsafe { everyone(VEHICLES) };
    let first = all.into_iter().find(|v| v.0 == number)?.1;
    unsafe { carriage_part(first) }.map(|_| first)
}

/// # Safety
/// `first` is the living first carriage of a train. See `set_clock`.
pub unsafe fn further(first: *const u8, at: u8) -> Option<*const u8> {
    let one = unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(*const u8, u8) -> *const u8>(NEXT_CARRIAGE)(first, at)
    };
    (!one.is_null()).then_some(one)
}

static MADE_TRAINS: Mutex<Vec<(i32, Handle)>> = Mutex::new(Vec::new());
/// The first carriages of those the mod has here.
static OUR_TRAINS: Mutex<Vec<Handle>> = Mutex::new(Vec::new());

/// What came since the last time, with the numbers it was ordered under.
pub fn made_trains() -> Vec<(i32, Handle)> {
    std::mem::take(&mut *MADE_TRAINS.lock().unwrap_or_else(PoisonError::into_inner))
}

/// # Safety
/// `first` is a living vehicle of this frame. See `set_clock`.
pub unsafe fn is_our_train(first: *const u8) -> bool {
    let handle = unsafe { handle(first) };
    let ours = OUR_TRAINS.lock().unwrap_or_else(PoisonError::into_inner);
    ours.contains(&handle)
}

unsafe extern "system" fn train_made(_: *mut u8, _: usize, number: i32, first: *const u8) {
    if first.is_null() {
        return;
    }
    let handle = unsafe { handle(first) };
    let lock = |of: &'static Mutex<Vec<Handle>>| of.lock().unwrap_or_else(PoisonError::into_inner);
    lock(&OUR_TRAINS).push(handle);
    MADE_TRAINS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((number, handle));
}
unsafe extern "system" fn train_failed(_: *mut u8, _: usize, _: i32) {}
unsafe extern "system" fn nothing_kept(_: *mut u8, _: *mut u8) {}

/// Orders a train. It comes some frames later, see `made_trains`, under the
/// number that is given back. `None` when the game has no room or no such kind.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn order_train(kind: u32, place: [f32; 3], heading: f32, speed: f32) -> Option<i32> {
    #[repr(C, align(32))]
    struct Settings {
        kind: u32,
        none: [u32; 3],
        place: [f32; 4],
        heading: f32,
        /// Below zero for the one it usually has.
        speed: f32,
        flags: [u8; 4],
        end: u32,
    }
    #[repr(C, align(32))]
    struct Order([u8; 0x800]);
    /// Something to call later; nothing is kept in the first bytes.
    #[repr(C, align(16))]
    struct Call(
        [usize; 10],
        *const c_void,
        unsafe extern "system" fn(*mut u8, *mut u8),
        unsafe extern "system" fn(*mut u8, *mut u8),
        usize,
    );
    type Fill = unsafe extern "system" fn(*const Settings, *mut Order);
    type Send = unsafe extern "system" fn(
        *mut [u64; 4],
        *mut Order,
        *const Call,
        *const Call,
        usize,
        *mut i32,
        *mut u32,
        usize,
    ) -> usize;
    if unsafe { call(TRAIN_OK, &mut [kind.into()]) } as u8 == 0 {
        return None;
    }
    let settings = Settings {
        kind,
        none: [0; 3],
        place: [place[0], place[1], place[2], 0.0],
        heading,
        speed: speed.max(0.0),
        flags: [0; 4],
        end: 0,
    };
    let later = |what: *const c_void| Call([0; 10], what, nothing_kept, nothing_kept, 0);
    let mut order = Order([0; 0x800]);
    let (mut back, mut number, mut none) = ([0u64; 4], -1, 0);
    unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(*mut Order) -> usize>(TRAIN_ORDER_NEW)(&mut order);
        game::<Fill>(TRAIN_ORDER_FILL)(&settings, &mut order);
        game::<Send>(TRAIN_ORDER_SEND)(
            &mut back,
            &mut order,
            &later(train_made as *const c_void),
            &later(train_failed as *const c_void),
            0,
            &mut number,
            &mut none,
            0,
        );
        order_end(order.0.as_mut_ptr());
    }
    (back[0] as u16 != 0 && back[1] != 0 && number != -1).then_some(number)
}

/// # Safety
/// See `set_clock`.
pub unsafe fn run_train([a, b]: Handle, speed: f32) {
    unsafe { call(RUN_TRAIN, &mut [a, b, speed.to_bits().into()]) };
}

/// Puts it on the rails nearest to this place.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn put_train([a, b]: Handle, [x, y, z]: [f32; 3], heading: f32) {
    let two = |a: f32, b: f32| u64::from(a.to_bits()) | u64::from(b.to_bits()) << 32;
    unsafe {
        call(
            PUT_TRAIN,
            &mut [a, b, two(x, y), two(z, 0.0), heading.to_bits().into()],
        )
    };
}

/// # Safety
/// `first` is the living first carriage of a train. See `set_clock`.
pub unsafe fn remove_train(first: *const u8) -> bool {
    let handle = unsafe { handle(first) };
    OUR_TRAINS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .retain(|h| *h != handle);
    unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(*const u8)>(REMOVE_TRAIN)(first);
    }
    true
}

/// Trains run on tracks and are made in a way of their own.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn is_train(model: u64) -> bool {
    unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(u64) -> u8>(IS_TRAIN)(model) != 0
    }
}

/// Where the game's own functions for hits, shots and explosions go on.
static OWN_HIT: AtomicUsize = AtomicUsize::new(0);
static OWN_SHOT: AtomicUsize = AtomicUsize::new(0);
static OWN_BLAST: AtomicUsize = AtomicUsize::new(0);

type Fight = (usize, usize, usize, &'static AtomicUsize);

/// Which function, how much of it moves, what comes in its place, and where
/// the way to the rest of it is kept.
/// What `install` writes: four places of 64 bytes, then two for each hook.
const HOOKS: usize = 84;
const STUBS: usize = (256 + HOOKS * 128).next_multiple_of(4096);

fn fights() -> [Fight; HOOKS] {
    [
        (
            END_CAMERAS,
            5,
            finish_cameras as *const () as usize,
            &OWN_END_CAMERAS,
        ),
        (
            MAP[0],
            6,
            mapping::<0> as *const () as usize,
            &OWN_MAPPING[0],
        ),
        (
            MAP[1],
            6,
            mapping::<1> as *const () as usize,
            &OWN_MAPPING[1],
        ),
        (
            MAP[2],
            6,
            mapping::<2> as *const () as usize,
            &OWN_MAPPING[2],
        ),
        (
            MAP[3],
            6,
            mapping::<3> as *const () as usize,
            &OWN_MAPPING[3],
        ),
        (
            MAP[4],
            6,
            mapping::<4> as *const () as usize,
            &OWN_MAPPING[4],
        ),
        (
            MAP[5],
            6,
            mapping::<5> as *const () as usize,
            &OWN_MAPPING[5],
        ),
        (
            MAP[6],
            6,
            mapping::<6> as *const () as usize,
            &OWN_MAPPING[6],
        ),
        (
            MAP[7],
            6,
            mapping::<7> as *const () as usize,
            &OWN_MAPPING[7],
        ),
        (
            MAP[8],
            6,
            mapping::<8> as *const () as usize,
            &OWN_MAPPING[8],
        ),
        (HURT_BY, 8, hurt_by as *const () as usize, &OWN_HURT_BY),
        (GLASS, 6, glass_hit as *const () as usize, &OWN_GLASS),
        (
            PICK_SONG,
            5,
            pick_song as *const () as usize,
            &OWN_PICK_SONG,
        ),
        (
            NEED_SONG,
            5,
            need_song as *const () as usize,
            &OWN_NEED_SONG,
        ),
        (BLEED, 6, bled as *const () as usize, &OWN_BLEED),
        (WASH, 7, washed as *const () as usize, &OWN_WASH),
        (SPRAY, 6, spray as *const () as usize, &OWN_SPRAY),
        (GROAN, 8, groans as *const () as usize, &OWN_GROAN),
        (CLOTH, 6, cloth as *const () as usize, &OWN_CLOTH),
        (
            POSE_MADE,
            5,
            pose_made as *const () as usize,
            &OWN_POSE_MADE,
        ),
        (
            LOADS_AROUND,
            6,
            loads_around as *const () as usize,
            &OWN_LOADS,
        ),
        (MUSIC, 6, music as *const () as usize, &OWN_MUSIC),
        (STATUS, 6, status as *const () as usize, &OWN_STATUS),
        (HIT, HIT_BEGIN, hit as *const () as usize, &OWN_HIT),
        (SHOT, SHOT_BEGIN, shot as *const () as usize, &OWN_SHOT),
        (
            hook_fire::MAKE_WEAPON,
            hook_fire::MAKE_WEAPON_BEGIN,
            hook_fire::make_weapon as *const () as usize,
            &hook_fire::OWN_MAKE_WEAPON,
        ),
        (
            hook_fire::FLASH,
            hook_fire::FLASH_BEGIN,
            hook_fire::flash as *const () as usize,
            &hook_fire::OWN_FLASH,
        ),
        (BLAST, BLAST_BEGIN, blast as *const () as usize, &OWN_BLAST),
        (
            hook_fire::LOUD,
            hook_fire::LOUD_BEGIN,
            hook_fire::loud as *const () as usize,
            &hook_fire::OWN_LOUD,
        ),
        (
            hook_click::WHICH,
            hook_click::WHICH_BEGIN,
            hook_click::which as *const () as usize,
            &hook_click::OWN_WHICH,
        ),
        (
            hook_click::PLAY,
            hook_click::PLAY_BEGIN,
            hook_click::play as *const () as usize,
            &hook_click::OWN_PLAY,
        ),
        (
            hook_keep::STEP,
            hook_keep::STEP_BEGIN,
            hook_keep::step as *const () as usize,
            &hook_keep::OWN_STEP,
        ),
        (
            hook_keep::WHOLE,
            hook_keep::WHOLE_BEGIN,
            hook_keep::whole as *const () as usize,
            &hook_keep::OWN_WHOLE,
        ),
        (
            hook_keep::PLACE_ONLY,
            hook_keep::PLACE_BEGIN,
            hook_keep::place_only as *const () as usize,
            &hook_keep::OWN_PLACE,
        ),
        (
            hook_keep::HEADING_ONLY,
            hook_keep::HEADING_BEGIN,
            hook_keep::heading_only as *const () as usize,
            &hook_keep::OWN_HEADING,
        ),
        (
            hook_makers::PERSON,
            hook_makers::PERSON_BEGIN,
            hook_makers::person as *const () as usize,
            &hook_makers::OWN_PERSON,
        ),
        (
            hook_makers::CAR,
            hook_makers::CAR_BEGIN,
            hook_makers::car as *const () as usize,
            &hook_makers::OWN_CAR,
        ),
        (
            hook_makers::CAR_OF_SOME,
            hook_makers::CAR_OF_SOME_BEGIN,
            hook_makers::car_of_some as *const () as usize,
            &hook_makers::OWN_CAR_OF_SOME,
        ),
        (
            hook_menus::STOPS,
            hook_menus::STOPS_BEGIN,
            hook_menus::stops as *const () as usize,
            &hook_menus::OWN_STOPS,
        ),
        (
            hook_shapes::SHAPES,
            hook_shapes::SHAPES_BEGIN,
            hook_shapes::shapes as *const () as usize,
            &hook_shapes::OWN_SHAPES,
        ),
        (SIT, 5, story::<0> as *const () as usize, &OWN_STORY[0]),
        (ENTER, 6, enter as *const () as usize, &OWN_ENTER),
        (
            CLOSE_LIST,
            6,
            order_list::<0> as *const () as usize,
            &OWN_LIST[0],
        ),
        (
            DO_LIST,
            6,
            order_list::<1> as *const () as usize,
            &OWN_LIST[1],
        ),
        (ARM, 6, arm as *const () as usize, &OWN_ARM),
        (SET_FLAG, 6, set_flag as *const () as usize, &OWN_SET_FLAG),
        (
            PUT_HEADING,
            6,
            story::<1> as *const () as usize,
            &OWN_STORY[1],
        ),
        (
            PUT_HEADING_EXACT,
            6,
            story::<2> as *const () as usize,
            &OWN_STORY[2],
        ),
        (PUT, 6, story::<3> as *const () as usize, &OWN_STORY[3]),
        (
            PUT_EXACT,
            6,
            story::<4> as *const () as usize,
            &OWN_STORY[4],
        ),
        (
            SET_HEALTH,
            6,
            story::<5> as *const () as usize,
            &OWN_STORY[5],
        ),
        (FAILED, 5, story::<6> as *const () as usize, &OWN_STORY[6]),
        (
            FAIL_OVER,
            5,
            story::<7> as *const () as usize,
            &OWN_STORY[7],
        ),
        (
            SECTION,
            6,
            section::<8> as *const () as usize,
            &OWN_STORY[8],
        ),
        (NAMED, 6, section::<9> as *const () as usize, &OWN_STORY[9]),
        (
            MARK_AT,
            6,
            marking::<0> as *const () as usize,
            &OWN_MARKING[0],
        ),
        (
            MARK_ON,
            6,
            marking::<1> as *const () as usize,
            &OWN_MARKING[1],
        ),
        (
            MARK_ROUND,
            6,
            marking::<2> as *const () as usize,
            &OWN_MARKING[2],
        ),
        (
            MARK_PLAIN,
            6,
            marking::<3> as *const () as usize,
            &OWN_MARKING[3],
        ),
        (
            MARK_VOLUME,
            6,
            marking::<4> as *const () as usize,
            &OWN_MARKING[4],
        ),
        (
            MARK_MORE,
            6,
            marking::<5> as *const () as usize,
            &OWN_MARKING[5],
        ),
        (
            MARK_LESS,
            6,
            marking::<6> as *const () as usize,
            &OWN_MARKING[6],
        ),
        (
            MARK_STYLE,
            6,
            marking::<7> as *const () as usize,
            &OWN_MARKING[7],
        ),
        (
            MARK_LABEL,
            6,
            marking::<8> as *const () as usize,
            &OWN_MARKING[8],
        ),
        (
            MARK_SPRITE,
            6,
            marking::<9> as *const () as usize,
            &OWN_MARKING[9],
        ),
        (
            MARK_SCALE,
            6,
            marking::<10> as *const () as usize,
            &OWN_MARKING[10],
        ),
        (
            DOOR_OPEN,
            6,
            ordering::<0> as *const () as usize,
            &OWN_ORDERING[0],
        ),
        (
            DOOR_FLAGS,
            6,
            ordering::<1> as *const () as usize,
            &OWN_ORDERING[1],
        ),
        (
            DOOR_FREE,
            6,
            ordering::<2> as *const () as usize,
            &OWN_ORDERING[2],
        ),
        (
            DOOR_USE,
            6,
            ordering::<3> as *const () as usize,
            &OWN_ORDERING[3],
        ),
        (
            WHEELS_ON_GROUND,
            6,
            wheels_on_ground as *const () as usize,
            &OWN_WHEELS_ON_GROUND,
        ),
        (
            WHEEL_ON_GROUND,
            6,
            wheel_on_ground as *const () as usize,
            &OWN_WHEEL_ON_GROUND,
        ),
        (
            WHEEL_SOUNDS,
            6,
            wheel_sounds as *const () as usize,
            &OWN_WHEEL_SOUNDS,
        ),
        (
            FIT_SHAPE,
            5,
            fit_shape as *const () as usize,
            &OWN_FIT_SHAPE,
        ),
        (
            hook_player::CHANGE,
            6,
            hook_player::change as *const () as usize,
            &hook_player::OWN_CHANGE,
        ),
        (
            hook_player::END,
            5,
            hook_player::end as *const () as usize,
            &hook_player::OWN_END,
        ),
        (
            hook_player::LEAVE,
            8,
            hook_player::leave as *const () as usize,
            &hook_player::OWN_LEAVE,
        ),
        (
            hook_player::WATCH,
            5,
            hook_player::watch as *const () as usize,
            &hook_player::OWN_WATCH,
        ),
        (
            hook_engine::MOTOR,
            6,
            hook_engine::motor as *const () as usize,
            &hook_engine::OWN_MOTOR,
        ),
        (
            hook_tiny::NEWS,
            5,
            hook_tiny::news as *const () as usize,
            &hook_tiny::OWN_NEWS,
        ),
        (
            hook_tiny::HOLD[0],
            6,
            hook_tiny::hold::<0> as *const () as usize,
            &hook_tiny::OWN_HOLD[0],
        ),
        (
            hook_tiny::HOLD[1],
            6,
            hook_tiny::hold::<1> as *const () as usize,
            &hook_tiny::OWN_HOLD[1],
        ),
        (
            hook_tiny::HOLD[2],
            5,
            hook_tiny::hold::<2> as *const () as usize,
            &hook_tiny::OWN_HOLD[2],
        ),
        (
            hook_guns::PARTS_ON,
            hook_guns::PARTS_ON_BEGIN,
            hook_guns::parts_on as *const () as usize,
            &hook_guns::OWN_PARTS_ON,
        ),
    ]
}

static OWN_FIT_SHAPE: AtomicUsize = AtomicUsize::new(0);
static UNFIT: AtomicU32 = AtomicU32::new(0);

/// How many bodies in pieces were kept from the physics since the last time.
pub fn unfit() -> u32 {
    UNFIT.swap(0, Ordering::Relaxed)
}

/// Whether the game can fit the shape of this body. It makes room for each part
/// there is and looks up the ones in the list there: with no parts at all it
/// asks for 512 MB of stack, and a part that is not there it reads all the same.
unsafe fn is_whole(body: *const u8, all: bool) -> bool {
    const MOST: usize = 4096;
    unsafe {
        let moving = body.add(0x170).cast::<*const u8>().read();
        if moving.is_null() {
            // The game sees this one itself.
            return true;
        }
        let other = moving.add(0x4A0).cast::<*const u8>().read();
        let from = if other.is_null() { moving } else { other };
        let parts = from.add(0x1D4).cast::<u16>().read();
        if parts == 0 {
            return false;
        }
        // Asked for some only, the game may pass over any of them.
        if !all {
            return true;
        }
        let count = moving.add(0x154).cast::<u32>().read() as usize;
        let list = moving.add(0x158).cast::<*const u8>().read();
        if count == 0 {
            return true;
        }
        count <= MOST
            && !list.is_null()
            && (0..count).map(|i| list.add(i * 0x18)).all(|one| {
                let at = |at: usize| one.add(at).cast::<u16>().read();
                at(0xA) >= at(0xC) || at(0x12) < parts
            })
    }
}

/// In place of `FIT_SHAPE`. A body that is just being taken apart keeps the
/// shape it had.
unsafe extern "system" fn fit_shape(body: *const u8, how: u32, which: *const c_void) {
    type Own = unsafe extern "system" fn(*const u8, u32, *const c_void);
    unsafe {
        if !is_whole(body, which.is_null()) {
            UNFIT.fetch_add(1, Ordering::Relaxed);
            return;
        }
        let own = OWN_FIT_SHAPE.load(Ordering::Acquire);
        std::mem::transmute::<usize, Own>(own)(body, how, which)
    }
}

static OWN_WHEELS_ON_GROUND: AtomicUsize = AtomicUsize::new(0);
static OWN_WHEEL_ON_GROUND: AtomicUsize = AtomicUsize::new(0);
static OWN_WHEEL_SOUNDS: AtomicUsize = AtomicUsize::new(0);

/// The friend's car while its wheels slip, 0 otherwise: most cars go past the
/// lock behind this.
static SLIPPING: AtomicUsize = AtomicUsize::new(0);
static SLIPS: Mutex<Option<(Instant, Vec<Slip>)>> = Mutex::new(None);
/// Not told again for this long: the wheels stand.
const SLIPS_LAST: Duration = Duration::from_millis(500);
/// Below this a tyre holds and leaves nothing. It holds best at 1.
const LOOSE: f32 = 0.5;

/// In the part of a car for its wheels: what it does, how many, and the list.
const WHEELS_HOW: usize = 0x58;
const WHEEL_COUNT: usize = 0x94;
const WHEEL_LIST: usize = 0x98;
/// They are looked at one by one even in a car without physics of its own.
const WHEELS_LOOKED_AT: u8 = 2;
/// `IS_ENTITY_ATTACHED_TO_ENTITY(thing, other)` and
/// `DETACH_ENTITY(thing, moves by itself, collides)`.
const HANGS_ON: usize = 0x3C0_DC20;
const COME_OFF: usize = 0x3C0_71E0;
/// The list of all cars, for `everyone`.
pub const CARS: usize = 2;

/// How many cars the game counts when it is asked for one more, see
/// `CAR_PLACE_OK`: a hundred at most.
const CARS_COUNTED: usize = 0xA4A_CA50;
/// `fn(number)`: the part of a thing for its physics.
const BODY_PART: usize = 0x4E2_5990;
/// `fn(soft, part of a body)`: hangs what is soft on that part once more.
const HANG_SOFT: usize = 0x444_D290;
/// In a wheel: what goes for it, and the two groups of the car it is made of.
const WHEEL_IS: usize = 0x1198;
const WHEEL_GROUPS: [usize; 2] = [0x11AA, 0x11AC];
/// Not on the car, or not moved by the game either.
const WHEEL_OUT: u32 = 1 | 1 << 21;

/// In a wheel: what it touches, what of, the slip, the body's way over the
/// ground, its car, its turning, its number, and how fast car and tyre go.
const TOUCHES: usize = 0x220;
const TOUCHED: usize = 0x120;
const WHEEL_SLIP: usize = 0xAE0 + 0x80;
const WHEEL_WAY: usize = 0xB90;
const WHEEL_CAR: usize = 0x1160;
const WHEEL_TURNS: usize = 0x1188;
const WHEEL_SPIN: usize = 0x14;
const WHEEL_NUMBER: usize = 0x11A0;
const WHEEL_MOVES: usize = 0x13B0;
const WHEEL_TREAD: usize = 0x13C0;

/// The wheels of a car that slide or spin over the ground now.
///
/// # Safety
/// `vehicle` is a living car of this frame or null. See `set_clock`.
pub unsafe fn slips(vehicle: *const u8) -> Vec<Slip> {
    if vehicle.is_null() {
        return Vec::new();
    }
    unsafe {
        let _lock = ScriptLock::take();
        let id = vehicle.add(0x9C).cast::<u32>().read();
        let part = game::<unsafe extern "system" fn(u32) -> *const u8>(CAR_WHEELS)(id);
        if part.is_null() {
            return Vec::new();
        }
        let count = part.add(WHEEL_COUNT).cast::<i32>().read().max(0) as usize;
        let list = part.add(WHEEL_LIST).cast::<*const *const u8>().read();
        if list.is_null() {
            return Vec::new();
        }
        (0..count.min(MOST_WHEELS))
            .map(|i| list.add(i).read())
            .filter(|w| !w.is_null() && w.add(TOUCHES).cast::<u32>().read() != 0)
            .map(|w| slip_of(w))
            .filter(|s| s.loose() > LOOSE && s.is_sane())
            .collect()
    }
}

/// Half of a tyre in the physics of its car.
pub struct Tread {
    /// The bone of the wheel.
    pub bone: usize,
    group: u16,
    pub part: u16,
    pub frame: Matrix,
}

/// The game's number for a thing.
///
/// # Safety
/// `thing` is a living entity.
pub unsafe fn number_of(thing: *const u8) -> u32 {
    unsafe { thing.add(0x9C).cast::<u32>().read() }
}

pub fn cars_counted() -> i32 {
    match BASE.load(Ordering::Acquire) {
        0 => 0,
        base => unsafe { ((base + CARS_COUNTED) as *const i32).read_volatile() },
    }
}

/// The physics of a car and the shape made up of its parts, while it has any.
unsafe fn parts_of(vehicle: *const u8) -> Option<(*const u8, *const u8)> {
    type Of = unsafe extern "system" fn(u32) -> *const u8;
    let there = |p: *const u8| (!p.is_null()).then_some(p);
    unsafe {
        let at = |p: *const u8, by: usize| there(p.add(by).cast::<*const u8>().read());
        let part = there(game::<Of>(BODY_PART)(number_of(vehicle)))?;
        let body = at(part, 0x18)?;
        let shape = at(at(body, 8)?, 0x20)?;
        let whole = shape.add(0x10).read() == 6 && body.add(0x10).cast::<u32>().read() != 0;
        whole.then_some((body, shape))
    }
}

/// Where the tyres of a car hang.
///
/// # Safety
/// `vehicle` is a living car of this frame. See `set_clock`.
pub unsafe fn treads(vehicle: *const u8) -> Vec<Tread> {
    type Of = unsafe extern "system" fn(u32) -> *const u8;
    type Part = unsafe extern "system" fn(*const u8, u16) -> u16;
    let mut out = Vec::new();
    unsafe {
        let _lock = ScriptLock::take();
        let Some((body, shape)) = parts_of(vehicle) else {
            return out;
        };
        let holder = game::<Of>(CAR_WHEELS)(number_of(vehicle));
        // The bone of each named part of the car.
        let mut bones = vehicle.add(0x20).cast::<*const u8>().read();
        for by in [0xF8, 0] {
            if bones.is_null() {
                return out;
            }
            bones = bones.add(by).cast::<*const u8>().read();
        }
        if holder.is_null() || bones.is_null() {
            return out;
        }
        let list = holder.add(WHEEL_LIST).cast::<*const *const u8>().read();
        let count = holder.add(WHEEL_COUNT).cast::<i32>().read().max(0) as usize;
        let parts = shape.add(0x9A).cast::<u16>().read();
        let kept = shape.add(0x70).cast::<*const *const u8>().read();
        let frames = shape.add(0x78).cast::<*const Matrix>().read();
        if list.is_null() || kept.is_null() || frames.is_null() {
            return out;
        }
        let part_of = body.cast::<*const u8>().read().add(0x408);
        let part_of = part_of.cast::<Part>().read();
        for i in 0..count.min(MOST_WHEELS) {
            let wheel = list.add(i).read();
            if wheel.is_null() || wheel.add(WHEEL_IS).cast::<u32>().read() & WHEEL_OUT != 0 {
                continue;
            }
            let number = wheel.add(WHEEL_NUMBER).cast::<i16>().read();
            let Ok(number) = usize::try_from(number) else {
                continue;
            };
            let Ok(bone) = usize::try_from(bones.cast::<i16>().add(number).read()) else {
                continue;
            };
            for at in WHEEL_GROUPS {
                let group = wheel.add(at).cast::<u16>().read();
                if group == u16::MAX {
                    continue;
                }
                let part = part_of(body, group);
                if part >= parts || kept.add(part.into()).read().is_null() {
                    continue;
                }
                out.push(Tread {
                    bone,
                    group,
                    part,
                    frame: frames.add(part.into()).read_unaligned(),
                });
            }
        }
    }
    out
}

/// Puts them there, the way the game does it for its own cars (`0x8C5260`).
///
/// # Safety
/// They were read from this car in this frame. See `set_clock`.
pub unsafe fn set_treads(vehicle: *const u8, treads: &[Tread]) {
    unsafe {
        let _lock = ScriptLock::take();
        let Some((body, shape)) = parts_of(vehicle) else {
            return;
        };
        // The physics go through the parts of the car on other threads.
        let _parts = PhysicsLock::take(PARTS_LOCK);
        for tread in treads {
            for list in [0x78, 0x80] {
                let frames = shape.add(list).cast::<*mut Matrix>().read();
                if !frames.is_null() {
                    frames.add(tread.part.into()).write_unaligned(tread.frame);
                }
            }
            let how = &*shape.add(0x9C).cast::<AtomicU8>();
            how.fetch_or(4, Ordering::AcqRel);
            let soft = body.add(0x20).cast::<*const u8>().read();
            let number = u64::from(body.add(0x10).cast::<u32>().read());
            let part = number | u64::from(tread.group) << 32 | 0xFFFF << 48;
            game::<unsafe extern "system" fn(*const u8, u64)>(HANG_SOFT)(soft, part);
        }
    }
}

unsafe fn slip_of(wheel: *const u8) -> Slip {
    unsafe {
        let turns = wheel.add(WHEEL_TURNS).cast::<*const u8>().read();
        let two = |at: usize| wheel.add(WHEEL_SLIP + at).cast::<[f32; 2]>().read();
        Slip {
            wheel: wheel.add(WHEEL_NUMBER).cast::<i16>().read(),
            spin: if turns.is_null() {
                0.0
            } else {
                turns.add(WHEEL_SPIN).cast::<f32>().read()
            },
            moves: wheel.add(WHEEL_MOVES).cast::<[f32; 3]>().read(),
            tread: wheel.add(WHEEL_TREAD).cast::<[f32; 3]>().read(),
            now: two(0),
            best: two(0x10),
            worst: two(0x20),
            ground: wheel.add(TOUCHED).cast::<[u64; 2]>().read(),
        }
    }
}

/// The friend's car and its wheels that slip, in every frame.
pub fn show_slips(vehicle: usize, slips: Vec<Slip>) {
    let on = if slips.is_empty() { 0 } else { vehicle };
    let mut all = SLIPS.lock().unwrap_or_else(PoisonError::into_inner);
    *all = (on != 0).then(|| (Instant::now(), slips));
    SLIPPING.store(on, Ordering::Release);
}

fn slips_shown(vehicle: usize) -> bool {
    vehicle != 0 && SLIPPING.load(Ordering::Acquire) == vehicle
}

fn slip_shown(vehicle: usize, wheel: i16) -> Option<Slip> {
    if !slips_shown(vehicle) {
        return None;
    }
    let all = SLIPS.lock().unwrap_or_else(PoisonError::into_inner);
    let (at, slips) = all.as_ref()?;
    let slips = slips.iter().filter(|_| at.elapsed() < SLIPS_LAST);
    slips.copied().find(|s| s.wheel == wheel)
}

/// Cars of the other game that move by their own weight here. How their tyres
/// slide is only known over there: here they roll.
static ROLLING: Mutex<Vec<usize>> = Mutex::new(Vec::new());
static MANY_ROLL: AtomicUsize = AtomicUsize::new(0);

pub fn set_rolling(cars: Vec<usize>) {
    MANY_ROLL.store(cars.len(), Ordering::Release);
    *ROLLING.lock().unwrap_or_else(PoisonError::into_inner) = cars;
}

fn rolls(vehicle: usize) -> bool {
    MANY_ROLL.load(Ordering::Acquire) != 0
        && ROLLING
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&vehicle)
}

/// In place of `WHEELS_ON_GROUND`, on many threads: each car is on one. The
/// friend's car may have no physics of its own, and the game would leave it out.
unsafe extern "system" fn wheels_on_ground(effects: *mut u8, vehicle: *const u8) {
    type Own = unsafe extern "system" fn(*mut u8, *const u8);
    unsafe {
        let own = std::mem::transmute::<usize, Own>(OWN_WHEELS_ON_GROUND.load(Ordering::Acquire));
        if !slips_shown(vehicle as usize) {
            return own(effects, vehicle);
        }
        let id = vehicle.add(0x9C).cast::<u32>().read();
        let part = game::<unsafe extern "system" fn(u32) -> *const u8>(CAR_WHEELS)(id);
        if part.is_null() {
            return own(effects, vehicle);
        }
        let how = &*part.add(WHEELS_HOW).cast::<AtomicU8>();
        let before = how.fetch_or(WHEELS_LOOKED_AT, Ordering::AcqRel);
        own(effects, vehicle);
        if before & WHEELS_LOOKED_AT == 0 {
            how.fetch_and(!WHEELS_LOOKED_AT, Ordering::AcqRel);
        }
    }
}

/// In place of `WHEEL_ON_GROUND`: what is known of the wheel is the caller's
/// own copy, so the friend's numbers may go in there.
unsafe extern "system" fn wheel_on_ground(known: *mut u8) {
    unsafe {
        let vehicle = known.add(0xB8).cast::<usize>().read();
        let wheel = known.add(0x80).cast::<i32>().read() as i16;
        if let Some(slip) = slip_shown(vehicle, wheel) {
            slip_into(known, &slip);
        } else if rolls(vehicle) {
            // The way it goes is the way the tyre goes.
            let speed = known.add(0x11C).cast::<f32>().read();
            let radius = known.add(0x84).cast::<f32>().read().max(0.05);
            known.add(0x8C).cast::<f32>().write(speed / radius);
            known.add(0x90).cast::<f32>().write(speed);
            known.add(0x1E0).cast::<f32>().write(0.0);
            let way = known.add(0x180).cast::<[f32; 4]>().read();
            known.add(0x190).cast::<[f32; 4]>().write(way);
        }
        let own = OWN_WHEEL_ON_GROUND.load(Ordering::Acquire);
        std::mem::transmute::<usize, unsafe extern "system" fn(*mut u8)>(own)(known);
    }
}

unsafe fn slip_into(known: *mut u8, slip: &Slip) {
    let long = |v: [f32; 3]| v.iter().map(|v| v * v).sum::<f32>().sqrt();
    let four = |[x, y, z]: [f32; 3]| [x, y, z, 0.0];
    unsafe {
        let three = |at: usize| known.add(at).cast::<[f32; 3]>().read();
        let radius = known.add(0x84).cast::<f32>().read();
        let speed = long(slip.moves);
        for (at, v) in [
            (0x8C, slip.spin),
            (0x90, (slip.spin * radius).abs()),
            (0x11C, speed),
            (0x1E0, slip.loose()),
            (0x1E4, speed),
        ] {
            known.add(at).cast::<f32>().write(v);
        }
        for (at, v) in [
            (0x100, slip.moves),
            (0x180, slip.moves),
            (0x190, slip.tread),
        ] {
            known.add(at).cast::<[f32; 4]>().write(four(v));
        }
        // What it touches here counts, unless that is from another place.
        let (hub, hit) = (three(0x60), three(0x160));
        let away = long([0, 1, 2].map(|i| hub[i] - hit[i]));
        if known.add(0x1DC).read() == 0 || away.is_nan() || away > radius * 2.0 {
            let up = three(0xE0);
            let under = [0, 1, 2].map(|i| hub[i] - up[i] * radius);
            known.add(0x140).cast::<usize>().write(0);
            known.add(0x160).cast::<[f32; 4]>().write(four(under));
            known.add(0x170).cast::<[f32; 4]>().write(four(up));
            known.add(0x1C0).cast::<[u64; 2]>().write(slip.ground);
            known.add(0x1D0).cast::<u64>().write(0xFFFF_FFFF_0000_0000);
        }
        // It touches the ground, and counts as one with physics.
        known.add(0x1DC).write(1);
        known.add(0x132).write(1);
        known.add(0xAD).write(0);
    }
}

type Sounds = unsafe extern "system" fn(*mut u8, *const u8, *const u8, *const u8, f32);

/// In place of `WHEEL_SOUNDS`. The game reads the wheel itself here, so the
/// friend's numbers are in it only for as long as that takes.
unsafe extern "system" fn wheel_sounds(
    sounds: *mut u8,
    body: *const u8,
    wheels: *const u8,
    part: *const u8,
    scale: f32,
) {
    unsafe {
        let own = std::mem::transmute::<usize, Sounds>(OWN_WHEEL_SOUNDS.load(Ordering::Acquire));
        let Some((wheel, slip)) = sounding(sounds, wheels) else {
            return own(sounds, body, wheels, part, scale);
        };
        let slides = wheel.add(WHEEL_SLIP).cast::<[[f32; 4]; 3]>();
        let way = wheel.add(WHEEL_WAY).cast::<[f32; 4]>();
        let turns = wheel.add(WHEEL_TURNS).cast::<*mut u8>().read();
        let spin = (!turns.is_null()).then(|| turns.add(WHEEL_SPIN).cast::<f32>());
        let before = (slides.read(), way.read(), spin.map(|s| s.read()));
        slides.write([slip.now, slip.best, slip.worst].map(|[x, y]| [x, y, 0.0, 0.0]));
        // Only how long it is matters there.
        let [x, y, z] = slip.moves;
        way.write([x, y, z, 0.0]);
        if let Some(spin) = spin {
            spin.write(slip.spin);
        }
        own(sounds, body, wheels, part, scale);
        slides.write(before.0);
        way.write(before.1);
        if let (Some(spin), Some(was)) = (spin, before.2) {
            spin.write(was);
        }
    }
}

/// The wheel these sounds are of, if the friend's game has it slip.
unsafe fn sounding(sounds: *const u8, wheels: *const u8) -> Option<(*mut u8, Slip)> {
    if SLIPPING.load(Ordering::Acquire) == 0 && MANY_ROLL.load(Ordering::Acquire) == 0 {
        return None;
    }
    unsafe {
        let which = usize::try_from(sounds.add(0xA2C).cast::<i32>().read()).ok()?;
        let count = wheels.add(WHEEL_COUNT).cast::<i32>().read();
        if sounds.add(0xA28).cast::<i32>().read() == -1 || which >= count.max(0) as usize {
            return None;
        }
        let list = wheels.add(WHEEL_LIST).cast::<*const *mut u8>().read();
        let wheel = list.add(which).read();
        if wheel.is_null() {
            return None;
        }
        let vehicle = wheel.add(WHEEL_CAR).cast::<usize>().read();
        let number = wheel.add(WHEEL_NUMBER).cast::<i16>().read();
        let slip = slip_shown(vehicle, number).or_else(|| {
            rolls(vehicle).then(|| {
                let own = slip_of(wheel);
                Slip {
                    now: [0.0; 2],
                    tread: own.moves,
                    ..own
                }
            })
        });
        Some((wheel, slip?))
    }
}

/// A hit, a shot and an explosion as they were caught: only numbers, since
/// the game may be anywhere in its work then.
pub struct CaughtShot {
    pub shooter: usize,
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub weapon: u32,
    pub quiet: u32,
}

#[derive(Clone, Copy)]
pub struct CaughtBlast {
    /// The entity it is blamed on, only to be recognised.
    pub owner: usize,
    pub blast: Blast,
    /// It did not happen here.
    pub refused: bool,
}

#[derive(Default)]
struct Caught {
    front: Option<Front>,
    hits: Vec<Hit>,
    shots: Vec<CaughtShot>,
    blasts: Vec<CaughtBlast>,
    /// Explosions of the last second.
    fresh: Vec<(Instant, [f32; 3])>,
    /// Those of them in the guest's game that the host told about.
    seen: Vec<(Instant, [f32; 3])>,
    /// When a rocket of the friend's was last fired here once more.
    rocket: Option<Instant>,
    /// Hits that count neither here nor there, for the log.
    refused: Vec<Refused>,
}

pub struct Refused {
    victim: &'static str,
    number: u32,
    attacker: u32,
    amount: f32,
    weapon: u32,
    flags: u64,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "on {} {:x} by {:x}, weapon {:08x}, {:.1}, flags {:x}",
            self.victim, self.number, self.attacker, self.weapon, self.amount, self.flags
        )
    }
}

pub fn take_refused() -> Vec<Refused> {
    caught(|c| std::mem::take(&mut c.refused))
}

static CAUGHT: Mutex<Option<Caught>> = Mutex::new(None);
/// More in one frame than this is not worth telling.
const MOST_CAUGHT: usize = 256;
/// Metres from an explosion where a hit by nobody still comes from it.
const BLAST_REACH: f32 = 40.0;

fn caught<T>(act: impl FnOnce(&mut Caught) -> T) -> T {
    let mut guard = CAUGHT.lock().unwrap_or_else(PoisonError::into_inner);
    act(guard.get_or_insert_default())
}

/// What the mod does itself on this thread now.
#[derive(Clone, Copy, PartialEq)]
enum Own {
    No,
    /// Hits and explosions the other side told about.
    Told,
    /// A car becomes a wreck: its explosion is told apart from it.
    Quiet,
}

thread_local! {
    /// It is the mod that calls a script function now.
    static BY_MOD: Cell<bool> = const { Cell::new(false) };
    static OWN: Cell<Own> = const { Cell::new(Own::No) };
}

fn by_us<T>(own: Own, act: impl FnOnce() -> T) -> T {
    OWN.set(own);
    let out = act();
    OWN.set(Own::No);
    out
}

/// Who is who from now on; `None` leaves everything to the game.
pub fn set_front(front: Option<Front>) {
    caught(|c| {
        if front.is_none() {
            (c.hits, c.shots, c.blasts) = Default::default();
        }
        c.front = front;
        for all in [&mut c.fresh, &mut c.seen] {
            all.retain(|f| f.0.elapsed() < Duration::from_secs(1));
        }
    });
}

/// Hits for the other side, and all shots and explosions since the last time.
pub fn take_caught() -> (Vec<Hit>, Vec<CaughtShot>, Vec<CaughtBlast>) {
    caught(|c| {
        (
            std::mem::take(&mut c.hits),
            std::mem::take(&mut c.shots),
            std::mem::take(&mut c.blasts),
        )
    })
}

static OWN_GLASS: AtomicUsize = AtomicUsize::new(0);
/// Hits on glass here since the last time.
static HIT_GLASS: Mutex<Vec<Glass>> = Mutex::new(Vec::new());
const MOST_GLASS: usize = 32;

type HitGlass = unsafe extern "system" fn(u32, u8, *const [f32; 4], *const [f32; 4], u64);

/// Where the pane is, if it can break.
unsafe fn whole_pane(pane: usize) -> Option<[f32; 3]> {
    let base = BASE.load(Ordering::Acquire);
    unsafe {
        let count = ((base + PANE_COUNT) as *const u16).read();
        let first = ((base + PANES) as *const *const u8).read();
        if pane >= usize::from(count) || first.is_null() {
            return None;
        }
        let at = first.add(pane * PANE_SIZE);
        if at.add(PANE_SHAPE).cast::<usize>().read() == 0 || at.add(PANE_GONE).read() != 0 {
            return None;
        }
        Some(at.add(PANE_PLACE).cast::<[f32; 3]>().read())
    }
}

/// In place of `GLASS`.
unsafe extern "system" fn glass_hit(
    pane: u32,
    how: u8,
    at: *const [f32; 4],
    push: *const [f32; 4],
    extra: u64,
) {
    // Numbers with the highest of 16 bits are panes that fall apart already.
    let whole = pane as u16 & 0x8000 == 0;
    if whole && !BY_MOD.get() && !at.is_null() && !push.is_null() {
        let three = |v: [f32; 4]| [v[0], v[1], v[2]];
        if let Some(place) = unsafe { whole_pane(usize::from(pane as u16)) } {
            let mut all = HIT_GLASS.lock().unwrap_or_else(PoisonError::into_inner);
            if all.len() < MOST_GLASS {
                all.push(Glass {
                    pane: place,
                    how,
                    at: three(unsafe { at.read_unaligned() }),
                    push: three(unsafe { push.read_unaligned() }),
                });
            }
        }
    }
    let own = OWN_GLASS.load(Ordering::Acquire);
    unsafe { std::mem::transmute::<usize, HitGlass>(own)(pane, how, at, push, extra) }
}

pub fn take_glass() -> Vec<Glass> {
    std::mem::take(&mut *HIT_GLASS.lock().unwrap_or_else(PoisonError::into_inner))
}

/// The same hit on the same pane here.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn hit_glass(hit: &Glass) {
    #[repr(align(16))]
    struct Four([f32; 4]);
    let four = |v: [f32; 3]| Four([v[0], v[1], v[2], 0.0]);
    let (at, push) = (four(hit.at), four(hit.push));
    let before = BY_MOD.replace(true);
    unsafe {
        let _lock = ScriptLock::take();
        let count = ((BASE.load(Ordering::Acquire) + PANE_COUNT) as *const u16).read();
        let same = (0..usize::from(count))
            .find(|pane| whole_pane(*pane).is_some_and(|place| apart(place, hit.pane) < 0.1));
        if let Some(pane) = same {
            game::<HitGlass>(GLASS)(pane as u32, hit.how, &at.0, &push.0, 0);
        }
    }
    BY_MOD.set(before);
}

static OWN_BLEED: AtomicUsize = AtomicUsize::new(0);
static OWN_WASH: AtomicUsize = AtomicUsize::new(0);
/// Who bled here, and what of it, since the last time.
static BLOOD: Mutex<Vec<(usize, Blood)>> = Mutex::new(Vec::new());
const MOST_BLOOD: usize = 64;

type Bleed = unsafe extern "system" fn(*const u8, u32, f32, f32, u8, u8, u8);

/// False when the host's game decides about this one.
fn bleeds(person: *const u8, blood: Blood) -> bool {
    if person.is_null() || BY_MOD.get() || SPRAYS.get() {
        return true;
    }
    let copy = |c: &mut Caught| {
        let front = c.front.as_ref()?;
        Some(front.live && front.copies.contains_key(&(person as usize)))
    };
    if caught(copy) == Some(true) {
        return false;
    }
    let mut all = BLOOD.lock().unwrap_or_else(PoisonError::into_inner);
    if all.len() < MOST_BLOOD {
        all.push((person as usize, blood));
    }
    true
}

/// In place of `BLEED`.
unsafe extern "system" fn bled(person: *const u8, pack: u32, a: f32, b: f32, x: u8, y: u8, z: u8) {
    let blood = Blood {
        pack,
        how: [a, b],
        flags: [x, y, z].map(|f| f != 0),
    };
    if pack == 0 || bleeds(person, blood) {
        let own = OWN_BLEED.load(Ordering::Acquire);
        unsafe { std::mem::transmute::<usize, Bleed>(own)(person, pack, a, b, x, y, z) }
    }
}

static OWN_CLOTH: AtomicUsize = AtomicUsize::new(0);
static OWN_POSE_MADE: AtomicUsize = AtomicUsize::new(0);
/// How often clothes were moved with a pose of ours, how often that pose did
/// not fit what the game works with, and how often the game needed none because
/// that piece does not swing now, for the log.
pub static HUNG: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];

/// Who wore the last one that did not fit, and why. Without a reason the game
/// made no pose at all while it moved them.
static MISFIT: Mutex<Option<(usize, Option<Misfit>)>> = Mutex::new(None);

/// The last misfit in words, for the log.
pub fn misfit() -> String {
    let last = MISFIT.lock().unwrap_or_else(PoisonError::into_inner).take();
    match last {
        Some((_, Some(why))) => format!("{why:?}"),
        Some((_, None)) => "no pose was made".into(),
        None => String::new(),
    }
}

/// What of the game's fixed room for models and pictures is taken, and how much
/// there is, in bytes. When it is full the game says that it waits.
pub fn room() -> [u64; 2] {
    const TAKEN: usize = 0x98D_26D8;
    const ROOM: usize = 0x9C3_E060;
    let base = BASE.load(Ordering::Acquire);
    // SAFETY: plain numbers in the game's own data.
    [TAKEN, ROOM].map(|at| unsafe { ((base + at) as *const u64).read_volatile() })
}

/// Someone the mod gives a pose.
struct InPose {
    since: Instant,
    stance: Arc<Stance>,
    /// When their clothes were moved with it last.
    hung: Option<Instant>,
    /// Which clothes started again from this body.
    anew: Vec<usize>,
}
static POSED: Mutex<Option<std::collections::HashMap<usize, InPose>>> = Mutex::new(None);
/// Without a new pose for this long, the game's own counts again.
const POSE_HOLDS: Duration = Duration::from_millis(500);
const MOST_POSED: usize = 1024;

/// Someone was just put into a pose of the other game: their clothes are to
/// move with it.
pub fn posed(entity: usize, stance: Stance) {
    let stance = Arc::new(stance);
    let mut guard = POSED.lock().unwrap_or_else(PoisonError::into_inner);
    let all = guard.get_or_insert_default();
    if all.len() >= MOST_POSED {
        all.retain(|_, held| held.since.elapsed() < POSE_HOLDS);
    }
    let held = all.entry(entity).or_insert_with(|| InPose {
        since: Instant::now(),
        stance: stance.clone(),
        hung: None,
        anew: Vec::new(),
    });
    if held.since.elapsed() >= POSE_HOLDS {
        (held.hung, held.anew) = (None, Vec::new());
    }
    (held.since, held.stance) = (Instant::now(), stance);
}

/// Whether the game moves their clothes with the pose of the mod by now.
pub fn hangs(entity: usize) -> bool {
    let guard = POSED.lock().unwrap_or_else(PoisonError::into_inner);
    let held = guard.as_ref().and_then(|all| all.get(&entity));
    held.and_then(|held| held.hung)
        .is_some_and(|at| at.elapsed() < POSE_HOLDS)
}

/// The clothes this thread moves now.
struct Hanging {
    stance: Arc<Stance>,
    /// What stood in the game's pose before.
    before: Vec<(*mut [u32; 4], [u32; 4])>,
    fits: bool,
    /// What the last pose of the game was like that did not fit.
    why: Option<Misfit>,
}

/// Why a pose of ours can't go where the game has its own.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Misfit {
    /// Nothing was where a pose should be.
    Unknown,
    /// So many bones there, so many in ours.
    Short(i32, usize),
    /// This bone hangs on that one there, and on this one in ours.
    Other(usize, u16, i32),
}

thread_local! {
    static HANGING: RefCell<Option<Hanging>> = const { RefCell::new(None) };
}

/// The pose that clothes are moved with: the bones and how each stands to the
/// one above, in rows of four numbers. The upper bit of a row's number says that
/// it is one for all bones that do not move.
const POSE_BONES: usize = 0;
const POSE_ROWS: usize = 0x18;
const POSE_COUNT: usize = 0x908;
const POSE_BONE: usize = 12;
const BONE_PLACE_ROW: usize = 0x20;
const BONE_TURN_ROW: usize = 0x22;
const BONE_ABOVE: usize = 0x26;
const NO_ROW: u16 = 0x8000;
const NONE_ABOVE: u16 = 0x7FF;

/// In place of `POSE_MADE`.
unsafe extern "system" fn pose_made(pose: *mut u8, skeleton: usize, rows: usize, from: usize) {
    type Made = unsafe extern "system" fn(*mut u8, usize, usize, usize);
    let own = OWN_POSE_MADE.load(Ordering::Acquire);
    unsafe { std::mem::transmute::<usize, Made>(own)(pose, skeleton, rows, from) };
    HANGING.with_borrow_mut(|hanging| {
        if let Some(hanging) = hanging {
            match unsafe { take_stance(pose, &hanging.stance, &mut hanging.before) } {
                Ok(()) => hanging.fits = true,
                Err(why) => hanging.why = Some(why),
            }
        }
    });
}

/// Writes the body's bones as the mod has put them, and keeps what was there.
/// Says why not when the bones are not the same ones. The game may work with
/// fewer of them: the first ones, in the same order.
///
/// # Safety
/// `pose` was just made by the game, on this thread.
unsafe fn take_stance(
    pose: *const u8,
    stance: &Stance,
    before: &mut Vec<(*mut [u32; 4], [u32; 4])>,
) -> Result<(), Misfit> {
    /// With less than a body it is something else.
    const FEWEST: i32 = 20;
    let plausible =
        |p: usize, on: usize| p > 0x1_0000 && p < 0x7FFF_FFFF_0000 && p.is_multiple_of(on);
    unsafe {
        let bones = pose.add(POSE_BONES).cast::<usize>().read();
        let rows = pose.add(POSE_ROWS).cast::<usize>().read();
        let count = pose.add(POSE_COUNT).cast::<i32>().read();
        if !plausible(bones, 4) || !plausible(rows, 16) {
            return Err(Misfit::Unknown);
        }
        if count < FEWEST {
            return Err(Misfit::Short(count, stance.above.len()));
        }
        let many = stance.above.len().min(count as usize);
        let number = |bone: usize, what: usize| {
            ((bones + bone * POSE_BONE + what) as *const u16).read_unaligned()
        };
        let mut all = stance.above.iter().take(many).enumerate();
        let other = all.find(|(bone, above)| {
            let there = number(*bone, BONE_ABOVE) & NONE_ABOVE;
            match u16::try_from(**above) {
                Ok(above) => there != above,
                Err(_) => there != NONE_ABOVE,
            }
        });
        if let Some((bone, above)) = other {
            let there = number(bone, BONE_ABOVE) & NONE_ABOVE;
            return Err(Misfit::Other(bone, there, i32::from(*above)));
        }
        for (bone, joint) in stance.joints.iter().take(many).enumerate() {
            let Some(joint) = joint else { continue };
            let [x, y, z] = joint.place;
            for (what, to, parts) in [
                (BONE_TURN_ROW, joint.turn, 4),
                (BONE_PLACE_ROW, [x, y, z, 0.0], 3),
            ] {
                let row = number(bone, what);
                let at = rows + usize::from(row) * 4;
                if row & NO_ROW != 0 || !at.is_multiple_of(16) {
                    continue;
                }
                let at = at as *mut [u32; 4];
                let old = at.read();
                before.push((at, old));
                let mut new = old;
                (0..parts).for_each(|i| new[i] = to[i].to_bits());
                at.write(new);
            }
        }
        Ok(())
    }
}

/// Who wears it, 0 where that is not known.
///
/// # Safety
/// `cloth` is alive.
unsafe fn worn_by(cloth: *const u8) -> usize {
    let plausible = |p: usize| p > 0x1_0000 && p < 0x7FFF_FFFF_0000 && p.is_multiple_of(8);
    unsafe {
        let matrix = cloth.add(WORN_MATRIX).cast::<usize>().read();
        if !plausible(matrix) {
            return 0;
        }
        // Only this kind of part has the matrix of clothes in it.
        let part = (matrix - PART_MATRIX) as *const usize;
        if part.read() != BASE.load(Ordering::Acquire) + CLOTH_PART {
            return 0;
        }
        let parts = part.byte_add(PART_OF).read();
        if !plausible(parts) {
            return 0;
        }
        (parts as *const usize).read()
    }
}

/// In place of `CLOTH`. The game moves clothes with the pose it made itself, and
/// after that the mod gives the body another one: a jacket stood there upright
/// while its owner lay on the ground, and hems were torn. So the game gets the
/// mod's pose for as long as it moves the clothes.
unsafe extern "system" fn cloth(job: *const u8) -> u64 {
    type OwnCloth = unsafe extern "system" fn(*const u8) -> u64;
    let own = OWN_CLOTH.load(Ordering::Acquire);
    let own = unsafe { std::mem::transmute::<usize, OwnCloth>(own) };
    let worn = unsafe { job.add(CLOTH_OF).cast::<*mut u8>().read() };
    let by = if worn.is_null() {
        0
    } else {
        unsafe { worn_by(worn) }
    };
    let stance = (by != 0).then(|| unsafe { stance_for(worn, by) }).flatten();
    // One step can wait in the middle of another on the same thread.
    let outer = HANGING.replace(stance.map(|stance| Hanging {
        stance,
        before: Vec::new(),
        fits: false,
        why: None,
    }));
    let done = unsafe { own(job) };
    let Some(hanging) = HANGING.replace(outer) else {
        return done;
    };
    // Backwards: the same row may have been written twice.
    for (at, old) in hanging.before.into_iter().rev() {
        unsafe { at.write(old) };
    }
    let what = match (hanging.fits, hanging.why) {
        (true, _) => 0,
        (false, Some(_)) => 1,
        (false, None) => 2,
    };
    HUNG[what].fetch_add(1, Ordering::Relaxed);
    if what == 1 {
        *MISFIT.lock().unwrap_or_else(PoisonError::into_inner) = Some((by, hanging.why));
    }
    if hanging.fits {
        let mut guard = POSED.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(held) = guard.as_mut().and_then(|all| all.get_mut(&by)) {
            held.hung = Some(Instant::now());
        }
    }
    done
}

/// The pose the mod has put somebody in, if it did. Their clothes start again
/// from the body when that begins and when it ends.
///
/// # Safety
/// `worn` is alive and moved by this thread.
unsafe fn stance_for(worn: *mut u8, by: usize) -> Option<Arc<Stance>> {
    let mut guard = POSED.lock().unwrap_or_else(PoisonError::into_inner);
    let all = guard.as_mut()?;
    let held = all.get_mut(&by)?;
    let holds = held.since.elapsed() < POSE_HOLDS;
    if !holds || !held.anew.contains(&(worn as usize)) {
        unsafe { *worn.add(HANG_ANEW) |= 2 };
        held.anew.push(worn as usize);
    }
    if holds {
        return Some(held.stance.clone());
    }
    all.remove(&by);
    None
}

static OWN_SPRAY: AtomicUsize = AtomicUsize::new(0);
/// The game's own words for a hit that bled here, until the next step.
static SPRAYED: Mutex<Vec<HitBlood>> = Mutex::new(Vec::new());
/// Nobody made it: the game's number for no entity.
const BY_NOBODY: u32 = 0x1_FFFF;

thread_local! {
    /// The stains that come with a hit are told with it.
    static SPRAYS: Cell<bool> = const { Cell::new(false) };
}

/// What `SPRAY` reads: places and ways as four numbers each.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct HitBlood([u32; HitBlood::WORDS]);

impl HitBlood {
    const WORDS: usize = 0xD0 / 4;

    fn three(&self, at: usize) -> [f32; 3] {
        [0, 1, 2].map(|i| f32::from_bits(self.0[at / 4 + i]))
    }

    fn set_three(&mut self, at: usize, to: [f32; 3]) {
        (0..3).for_each(|i| self.0[at / 4 + i] = to[i].to_bits());
    }

    fn long(&self, at: usize) -> u64 {
        u64::from(self.0[at / 4]) | u64::from(self.0[at / 4 + 1]) << 32
    }

    fn set_long(&mut self, at: usize, to: u64) {
        self.0[at / 4] = to as u32;
        self.0[at / 4 + 1] = (to >> 32) as u32;
    }

    fn byte(&self, at: usize) -> u8 {
        self.0[at / 4].to_le_bytes()[at % 4]
    }

    fn set_byte(&mut self, at: usize, to: u8) {
        self.0[at / 4] |= u32::from(to) << (at % 4 * 8);
    }
}

/// In place of `SPRAY`. The game in which the shot was fired tells about it; a
/// bullet that is only shown may miss here, so it does not bleed by itself.
unsafe extern "system" fn spray(hit: *const u8) {
    type OwnSpray = unsafe extern "system" fn(*const u8);
    let own = || unsafe {
        std::mem::transmute::<usize, OwnSpray>(OWN_SPRAY.load(Ordering::Acquire))(hit)
    };
    if hit.is_null() || BY_MOD.get() {
        return own();
    }
    // SAFETY: the game reads as much of it.
    let by = unsafe { hit.add(0x70).cast::<u32>().read() };
    let shown = caught(|c| {
        let front = c.front.as_ref()?;
        let friends = [front.friend, front.friend_car];
        let copy = front.live && front.numbers.contains_key(&by);
        Some(
            friends.iter().any(|f| f.0 != 0 && f.1 == by)
                || copy && !front.lent_numbers.contains_key(&by),
        )
    });
    match shown {
        Some(true) => return,
        Some(false) if by != BY_NOBODY => {
            let mut all = SPRAYED.lock().unwrap_or_else(PoisonError::into_inner);
            if all.len() < MOST_BLOOD {
                let mut words = [0; HitBlood::WORDS];
                // Up to 0xC4 is its own.
                for (i, word) in words.iter_mut().enumerate().take(0xC4 / 4) {
                    *word = unsafe { hit.cast::<u32>().add(i).read() };
                }
                all.push(HitBlood(words));
            }
        }
        _ => {}
    }
    let before = SPRAYS.replace(shown.is_some() && by != BY_NOBODY);
    own();
    SPRAYS.set(before);
}

/// Where a bone of theirs is: its three ways, all one long, then its place.
unsafe fn bone_place(person: *const u8, bone: u32) -> Option<[[f32; 3]; 4]> {
    #[repr(C, align(16))]
    struct Out([[f32; 4]; 4]);
    type Place = unsafe extern "system" fn(*mut Out, *const u8, u32, u32, u8) -> i32;
    let mut out = Out([[0.0; 4]; 4]);
    unsafe { game::<Place>(BONE_PLACE)(&mut out, person, bone, 0, 0) };
    let mut rows = out.0.map(|r| [r[0], r[1], r[2]]);
    for row in &mut rows[..3] {
        let long = row.iter().map(|v| v * v).sum::<f32>().sqrt();
        if !(0.01..100.0).contains(&long) {
            return None;
        }
        *row = row.map(|v| v / long);
    }
    rows[3].iter().all(|v| v.is_finite()).then_some(rows)
}

/// The hits that bled here since the last time, with who was hit.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn take_sprays() -> Vec<(*const u8, Bleeding)> {
    let all = std::mem::take(&mut *SPRAYED.lock().unwrap_or_else(PoisonError::into_inner));
    let one = |hit: HitBlood| {
        type Bone = unsafe extern "system" fn(*mut u32, u64);
        let person = unsafe { by_number(hit.0[0x74 / 4]) };
        if person.is_null() || unsafe { person.add(0x30).read() } != 3 {
            return None;
        }
        let mut bone = 0;
        let rows = unsafe {
            let _lock = ScriptLock::take();
            game::<Bone>(HIT_BONE)(&mut bone, hit.long(0x80));
            bone_place(person, bone)?
        };
        let way = |v: [f32; 3]| [0, 1, 2].map(|k| (0..3).map(|i| v[i] * rows[k][i]).sum::<f32>());
        let place = |v: [f32; 3]| way([0, 1, 2].map(|i| v[i] - rows[3][i]));
        let told = Bleeding {
            bone,
            ground: hit.long(0x88),
            with: hit.0[0xB4 / 4],
            kind: hit.0[0xA0 / 4].min(15) as u8,
            end: hit.0[0xB8 / 4].min(11) as u8,
            out: hit.byte(0xBF) != 0,
            dry: hit.byte(0xC1) != 0,
            amount: f32::from_bits(hit.0[0xA4 / 4]),
            at: place(hit.three(0)),
            way: way(hit.three(0x20)),
            off: way(hit.three(0x40)),
            from: place(hit.three(0x50)),
            swing: way(hit.three(0x60)),
        };
        let all = [told.at, told.from, told.way, told.off, told.swing];
        let fine = told.amount.is_finite() && all.iter().flatten().all(|v| v.is_finite());
        fine.then_some((person, told))
    };
    all.into_iter().filter_map(one).collect()
}

/// A hit that bled in the other game, on the same bone here.
///
/// # Safety
/// `person` is a living person of this frame, `by` one too or null. See
/// `set_clock`.
pub unsafe fn bleed_from(person: *const u8, by: *const u8, told: &Bleeding) {
    type Part = unsafe extern "system" fn(*mut [u32; 2], *const u8, u32);
    type Spray = unsafe extern "system" fn(*const HitBlood);
    let by = Some(by).filter(|b| !b.is_null());
    let by = by.and_then(|b| unsafe { number(b) }).unwrap_or(BY_NOBODY);
    let Some(victim) = (unsafe { number(person) }) else {
        return;
    };
    let _lock = unsafe { ScriptLock::take() };
    let Some(rows) = (unsafe { bone_place(person, told.bone) }) else {
        return;
    };
    let way = |v: [f32; 3]| [0, 1, 2].map(|i| (0..3).map(|k| v[k] * rows[k][i]).sum::<f32>());
    let place = |v: [f32; 3]| {
        let v = way(v);
        [0, 1, 2].map(|i| v[i] + rows[3][i])
    };
    let mut part = [0; 2];
    unsafe { game::<Part>(BONE_PART)(&mut part, person, told.bone) };
    if part[0] == 0 {
        return;
    }
    let mut hit = HitBlood([0; HitBlood::WORDS]);
    hit.set_three(0, place(told.at));
    hit.set_three(0x20, way(told.way));
    hit.set_three(0x40, way(told.off));
    hit.set_three(0x50, place(told.from));
    hit.set_three(0x60, way(told.swing));
    hit.0[0x70 / 4] = by;
    hit.0[0x74 / 4] = victim;
    hit.0[0x78 / 4] = BY_NOBODY;
    hit.set_long(0x80, u64::from(part[0]) | u64::from(part[1]) << 32);
    hit.set_long(0x88, told.ground);
    hit.0[0x90 / 4] = (told.ground >> 16 & 0x1F) as u32;
    hit.0[0x94 / 4] = u32::MAX;
    hit.0[0x98 / 4] = (-1.0f32).to_bits();
    hit.0[0x9C / 4] = 1.0f32.to_bits();
    hit.0[0xA0 / 4] = told.kind.into();
    hit.0[0xA4 / 4] = told.amount.to_bits();
    hit.0[0xB4 / 4] = told.with;
    hit.0[0xB8 / 4] = told.end.into();
    hit.set_byte(0xBE, 1);
    hit.set_byte(0xBF, told.out.into());
    hit.set_byte(0xC1, told.dry.into());
    let before = BY_MOD.replace(true);
    unsafe { game::<Spray>(SPRAY)(&hit) };
    BY_MOD.set(before);
}

/// In place of `WASH`.
unsafe extern "system" fn washed(person: *const u8) {
    if bleeds(person, Blood::default()) {
        let own = OWN_WASH.load(Ordering::Acquire);
        unsafe { std::mem::transmute::<usize, unsafe extern "system" fn(*const u8)>(own)(person) }
    }
}

/// How marked, sweaty and wet this person looks, in hundredths.
///
/// # Safety
/// `person` is a living person of this frame. See `set_clock`.
pub unsafe fn marked(person: *const u8) -> Option<[u8; 5]> {
    type Part = unsafe extern "system" fn(u32) -> *const u8;
    let hundredths = |part: *const u8, at: usize| {
        let level = unsafe { part.add(at).cast::<f32>().read() };
        (!level.is_nan()).then(|| (level.clamp(0.0, 1.0) * 100.0).round() as u8)
    };
    unsafe {
        let _lock = ScriptLock::take();
        let number = person.add(0x9C).cast::<u32>().read();
        let (looks, skin) = (game::<Part>(LOOKS)(number), game::<Part>(SKIN)(number));
        if looks.is_null() || skin.is_null() {
            return None;
        }
        let [sweat, a, b, c] = WET.map(|at| hundredths(skin, at));
        Some([hundredths(looks, LEVEL)?, sweat?, a?, b?, c?])
    }
}

/// # Safety
/// See `marked`.
pub unsafe fn mark(person: *const u8, looks: [u8; 5]) {
    type Part = unsafe extern "system" fn(u32) -> *mut u8;
    let Some(now) = (unsafe { marked(person) }) else {
        return;
    };
    unsafe {
        let _lock = ScriptLock::take();
        let level = |of: u8| f32::from(of) / 100.0;
        if now[0] != looks[0] {
            type Set = unsafe extern "system" fn(*const u8, f32);
            game::<Set>(SET_LEVEL)(person, level(looks[0]));
        }
        let skin = game::<Part>(SKIN)(person.add(0x9C).cast::<u32>().read());
        if !skin.is_null() {
            for (at, of) in WET.iter().zip(&looks[1..]) {
                skin.add(*at).cast::<f32>().write(level(*of));
            }
        }
    }
}

pub fn take_blood() -> Vec<(usize, Blood)> {
    std::mem::take(&mut *BLOOD.lock().unwrap_or_else(PoisonError::into_inner))
}

/// # Safety
/// `person` is a living person of this frame. See `set_clock`.
pub unsafe fn bleed(person: *const u8, blood: &Blood) {
    let before = BY_MOD.replace(true);
    unsafe {
        let _lock = ScriptLock::take();
        if blood.pack == 0 {
            game::<unsafe extern "system" fn(*const u8)>(WASH)(person);
        } else {
            let ([a, b], [x, y, z]) = (blood.how, blood.flags.map(u8::from));
            game::<Bleed>(BLEED)(person, blood.pack, a, b, x, y, z);
        }
    }
    BY_MOD.set(before);
}

/// In place of `HIT`.
unsafe extern "system" fn hit(sum: *mut u8, result: *mut u8) -> u8 {
    // One with the mark was worked out before.
    let new = OWN.get() == Own::No
        && !sum.is_null()
        && !result.is_null()
        && unsafe { result.add(8).read() } & 1 == 0;
    let victim = if new {
        unsafe { sum.add(0x20).cast::<*const u8>().read() }
    } else {
        std::ptr::null()
    };
    // Also what the other game says hit us: we look at a menu.
    let spared = !sum.is_null()
        && !result.is_null()
        // SAFETY: the game's own sum of a hit.
        && hook_menus::spares(unsafe { sum.add(0x20).cast::<*const u8>().read() });
    if spared || !victim.is_null() && unsafe { judged(sum, victim) } {
        unsafe { counts_for_nothing(sum, result) };
        return 0;
    }
    type OwnHit = unsafe extern "system" fn(*mut u8, *mut u8) -> u8;
    let own = OWN_HIT.load(Ordering::Acquire);
    unsafe { std::mem::transmute::<usize, OwnHit>(own)(sum, result) }
}

/// Whether a hit is not to happen here. One the other side decides about is
/// told to it.
unsafe fn judged(sum: *const u8, victim: *const u8) -> bool {
    let (attacker, amount) = unsafe {
        (
            sum.add(0x60).cast::<u32>().read(),
            sum.add(0x70).cast::<f32>().read(),
        )
    };
    let mut between = false;
    let verdict = caught(|c| {
        let front = c.front.as_ref()?;
        let near = |all: &[(Instant, [f32; 3])]| {
            !all.is_empty() && {
                let at = car::place_of(&unsafe { matrix(victim) });
                let new = |t: Instant| t.elapsed() < Duration::from_secs(1);
                all.iter().any(|f| new(f.0) && apart(f.1, at) < BLAST_REACH)
            }
        };
        let blown = near(&c.fresh);
        between = front.between_us(victim as usize, attacker);
        // Gas and fire go on for long after what brought them blew up.
        let weapon = unsafe { sum.add(0x7C).cast::<u32>().read() };
        let friend = victim as usize == front.friend.0;
        let lasts = || front.host && unsafe { hook_fire::lasts(weapon, friend) };
        // The host tells what these did, as large as they look here. Fire is
        // not told: it burns in both games.
        if front.only_seen(victim as usize, attacker)
            && (near(&c.seen) || unsafe { hook_fire::lasts(weapon, true) })
        {
            return Some(Verdict::Refuse);
        }
        Some(front.judge(victim as usize, attacker, blown || lasts()))
    });
    if verdict == Some(Verdict::Refuse) && !between {
        const MOST: usize = 16;
        // SAFETY: as above, and the victim is there while it is hit.
        let (number, weapon, flags) = unsafe {
            (
                number_of(victim),
                sum.add(0x7C).cast::<u32>().read(),
                sum.add(0x10).cast::<u64>().read(),
            )
        };
        caught(|c| {
            let is = |one: crate::fight::One| one.0 == victim as usize;
            let who = match &c.front {
                Some(f) if is(f.me) => "us",
                Some(f) if is(f.friend) => "the friend",
                Some(f) if is(f.friend_car) => "the friend's car",
                _ => "a copy",
            };
            if c.refused.len() < MOST {
                c.refused.push(Refused {
                    victim: who,
                    number,
                    attacker,
                    amount,
                    weapon,
                    flags,
                });
            }
        });
    }
    let told = match verdict {
        Some(Verdict::Tell { victim, attacker }) => Some((victim, attacker)),
        Some(Verdict::Keep(victim)) => Some((victim, KEPT)),
        _ if between => Some((crate::fight::YOURS, crate::fight::MINE)),
        _ => None,
    };
    if let Some((victim, attacker)) = told
        && amount.is_finite()
        && amount >= 0.0
    {
        type Bone = unsafe extern "system" fn(*mut u32, u64);
        let mut bone = 0u32;
        // SAFETY: the game asks the same way who was hit where; it checks
        // the number itself.
        let (weapon, flags) = unsafe {
            let at = sum.add(0x68).cast::<u64>().read_unaligned();
            game::<Bone>(HIT_BONE)(&mut bone, at);
            (
                sum.add(0x7C).cast::<u32>().read(),
                sum.add(0x10).cast::<u64>().read(),
            )
        };
        // Of what we do to the friend only a blow is told, to be felt and not to
        // hurt: that is what an amount below zero says.
        let amount = match between {
            true if flags & BY_HAND == 0 => return true,
            true => -amount.max(1.0),
            false => amount,
        };
        caught(|c| {
            if c.hits.len() < MOST_CAUGHT {
                c.hits.push(Hit {
                    victim,
                    attacker,
                    amount,
                    weapon,
                    bone,
                    flags,
                });
            }
        });
    }
    matches!(verdict, Some(Verdict::Tell { .. } | Verdict::Refuse))
}

/// What the game itself leaves behind for a hit on somebody nothing can hurt.
unsafe fn counts_for_nothing(sum: *mut u8, result: *mut u8) {
    unsafe {
        let none = |at: usize, long: usize| result.add(at).write_bytes(0, long);
        let one = 1.0f32.to_bits();
        result.add(8).write(1);
        *result.add(9) &= 4;
        none(0xA, 3);
        *result.add(0xD) &= 0xC0;
        none(0x10, 0x14);
        for at in [0x24, 0x28, 0x3C] {
            result.add(at).cast::<u32>().write_unaligned(one);
        }
        none(0x2C, 0x10);
        none(0x40, 4);
        result
            .add(0x48)
            .cast::<u64>()
            .write_unaligned(0xFFFF_FFFF_0000_0000);
        none(0x50, 0xC);
        none(0x60, 0x1C);
        // Whoever carries hits out leaves this one alone.
        *sum.add(0x58) |= 1;
    }
}

/// Points of shots and explosions with something left over in the last lane,
/// and those of them that `metres` would have put somewhere impossible.
static LEFT_OVER: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

pub fn left_over() -> [u32; 2] {
    [0, 1].map(|i| LEFT_OVER[i].load(Ordering::Relaxed))
}

/// Where a shot or an explosion is. Unlike where people and cars are, this is
/// in metres already: the game counts with it as it is, and what stands in the
/// last lane means nothing. Taken for squares of the map, as `metres` does, it
/// put the ends of shots kilometres away, and the other PC threw them out.
fn plain(v: [f32; 4]) -> [f32; 3] {
    let [x, y, z, rest] = v;
    if rest.to_bits() != 0 {
        LEFT_OVER[0].fetch_add(1, Ordering::Relaxed);
        if metres(v).iter().any(|v| v.abs() > 30_000.0) {
            LEFT_OVER[1].fetch_add(1, Ordering::Relaxed);
        }
    }
    [x, y, z]
}

/// In place of `SHOT`.
unsafe extern "system" fn shot(part: *const u8, shot: *const u8) {
    if !part.is_null() && !shot.is_null() {
        unsafe {
            let shooter = shot.add(8).cast::<usize>().read();
            let weapon = part.add(0x28).cast::<*const u8>().read();
            let place = |at: usize| plain(shot.add(at).cast::<[f32; 4]>().read_unaligned());
            if shooter != 0 && !weapon.is_null() && !hook_fire::flies(part) {
                let now = CaughtShot {
                    shooter,
                    from: place(0x50),
                    to: place(0x60),
                    weapon: weapon.add(0x20).cast::<u32>().read(),
                    quiet: hook_fire::quiet(part),
                };
                caught(|c| {
                    if c.front.is_some() && c.shots.len() < MOST_CAUGHT {
                        c.shots.push(now);
                    }
                });
            }
        }
    }
    type OwnShot = unsafe extern "system" fn(*const u8, *const u8);
    let own = OWN_SHOT.load(Ordering::Acquire);
    unsafe { std::mem::transmute::<usize, OwnShot>(own)(part, shot) }
}

/// In place of `BLAST`.
unsafe extern "system" fn blast(what: *const u8, how: u8, kind: u32) -> u64 {
    let ours = OWN.get();
    if ours == Own::Quiet {
        return 0;
    }
    if !what.is_null() {
        let now = unsafe {
            let float = |at: usize| what.add(at).cast::<f32>().read();
            CaughtBlast {
                owner: what.add(0x28).cast::<usize>().read(),
                blast: Blast {
                    kind: what.cast::<i32>().read(),
                    place: plain(what.add(0x10).cast::<[f32; 4]>().read_unaligned()),
                    scale: float(0x3C),
                    shake: float(0x48),
                    heard: what.add(0x54).read() != 0,
                    unseen: what.add(0x55).read() != 0,
                    owner: NOBODY,
                },
                refused: false,
            }
        };
        let refused = caught(|c| {
            let Some(front) = &c.front else {
                return false;
            };
            // The friend's rocket is only seen here: where it really went off
            // comes as a message.
            let owner = now.owner;
            if ours == Own::No
                && owner != 0
                && owner == front.friend.0
                && c.rocket.is_some_and(|t| t.elapsed() < ROCKET_FLIES)
            {
                return true;
            }
            if !front.host && ours == Own::Told {
                c.seen.push((Instant::now(), now.blast.place));
            }
            // The guest's game makes none of its own while the host's counts.
            let refused = !front.host && front.live && ours == Own::No;
            // The host's come back to the guest, also those they asked for.
            if (front.host || refused) && c.blasts.len() < MOST_CAUGHT {
                c.blasts.push(CaughtBlast { refused, ..now });
            }
            if !refused {
                c.fresh.push((Instant::now(), now.blast.place));
            }
            refused
        });
        if refused {
            return 0;
        }
    }
    type OwnBlast = unsafe extern "system" fn(*const u8, u8, u32) -> u64;
    let own = OWN_BLAST.load(Ordering::Acquire);
    unsafe { std::mem::transmute::<usize, OwnBlast>(own)(what, how, kind) }
}

/// A hit the other side told about, through all the game does with one.
/// The game works out the distance between the two.
///
/// # Safety
/// Both are living entities of this frame. See `set_clock`.
pub unsafe fn hurt(victim: *const u8, attacker: *const u8, hit: &Hit) {
    type Hurt = unsafe extern "system" fn(*const u8, *const u8, f32, *const [u32; 6], u32, u64);
    let weapon = [0, hit.weapon, 0, 0, 0, 0];
    unsafe {
        let _lock = ScriptLock::take();
        by_us(Own::Told, || {
            game::<Hurt>(HURT)(victim, attacker, hit.amount, &weapon, hit.bone, hit.flags);
        });
    }
}

/// The longest a rocket is on its way.
const ROCKET_FLIES: Duration = Duration::from_secs(20);

/// A rocket of the friend's was fired here once more: it must not go off.
pub fn rocket_shown() {
    caught(|c| c.rocket = Some(Instant::now()));
}

/// Something of ours that flies, told like a shot.
pub fn rocket_fired(shot: CaughtShot) {
    caught(|c| {
        if c.front.is_some() && c.shots.len() < MOST_CAUGHT {
            c.shots.push(shot);
        }
    });
}

/// An explosion the other side told about, as large as it was there. What it
/// does to people in the guest's game is refused, see `Front::only_seen`.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn explode(owner: Option<Handle>, b: &Blast) {
    let [x, y, z] = b.place.map(|v| u64::from(v.to_bits()));
    let (xy, scale) = (x | y << 32, u64::from(b.scale.to_bits()));
    let (kind, shake) = (b.kind as u64, u64::from(b.shake.to_bits()));
    let (heard, unseen) = (b.heard.into(), b.unseen.into());
    by_us(Own::Told, || unsafe {
        match owner {
            Some([a, c]) => call(
                EXPLODE_AS,
                &mut [a, c, xy, z, kind, scale, heard, unseen, shake],
            ),
            None => call(EXPLODE, &mut [xy, z, kind, scale, heard, unseen, shake]),
        }
    });
}

/// A bullet that is seen and heard and hurts nobody. `gun`: what it comes from
/// in this game, null when that is not there.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn fire(shooter: Handle, shot: &Shot, gun: *const u8) {
    let vector = |v: [f32; 3]| {
        let [x, y, z] = v.map(|v| u64::from(v.to_bits()));
        [x | y << 32, z]
    };
    let ([a, b], [c, d]) = (vector(shot.from), vector(shot.to));
    let speed = u64::from((-1.0f32).to_bits());
    let [e, f] = shooter;
    let mut with = [a, b, c, d, 0, 1, shot.weapon.into(), e, f, 1, speed, 0];
    let jet = unsafe { hook_fire::is_jet(shot.weapon) };
    hook_fire::again(shot.quiet, gun, jet, || unsafe { call(FIRE, &mut with) });
}

unsafe fn is_dead(person: *const u8) -> bool {
    type Life = unsafe extern "system" fn(u32) -> u32;
    let id = unsafe { person.add(0x9C).cast::<u32>().read() };
    // The state is a byte.
    matches!(unsafe { game::<Life>(LIFE)(id) } & 0xFF, 5 | 6)
}

/// # Safety
/// `person` is a living person of this frame. See `set_clock`.
pub unsafe fn dead(person: *const u8) -> bool {
    let _lock = unsafe { ScriptLock::take() };
    unsafe { is_dead(person) }
}

/// 255 is all, 0 is dead.
///
/// # Safety
/// See `dead`.
pub unsafe fn health(person: *const u8) -> u8 {
    type Get = unsafe extern "system" fn(*const u8) -> f32;
    unsafe {
        let _lock = ScriptLock::take();
        if is_dead(person) {
            return 0;
        }
        let [now, most] = [HEALTH, MOST_HEALTH].map(|at| game::<Get>(at)(person));
        (now / most.max(1.0) * 255.0).round().clamp(1.0, 255.0) as u8
    }
}

/// Makes somebody as well as `to`, dead for 0. True when they were dead and
/// live again, which ends all they were doing.
///
/// # Safety
/// `person` belongs to the handle. See `dead`.
pub unsafe fn set_health(person: *const u8, [a, b]: Handle, to: u8) -> bool {
    type Get = unsafe extern "system" fn(*const u8) -> f32;
    unsafe {
        let was = dead(person);
        if to == 0 {
            if !was {
                // As the game's own scripts do it: a hit like any other, so
                // nothing may keep it off.
                call(SET_INVINCIBLE, &mut [a, b, 0, 0]);
                by_us(Own::Told, || call(SET_HEALTH, &mut [a, b, 0, 0, 0, 1, 1]));
            }
            return false;
        }
        if was {
            call(REVIVE, &mut [a, b]);
        }
        let most = {
            let _lock = ScriptLock::take();
            game::<Get>(MOST_HEALTH)(person)
        };
        let value = (most * f32::from(to) / 255.0).round().max(1.0) as u64;
        call(SET_HEALTH, &mut [a, b, value, 0, 0, 0, 0]);
        was
    }
}

/// Tyres the game tells apart: behind these its list names the first again.
const TYRES: u64 = 6;
const WINDOWS: u64 = 8;

/// `None` without a handle: the game then says of every car that its windows are
/// out, and that went to the other game as damage.
///
/// # Safety
/// The car is alive in this frame. See `set_clock`.
pub unsafe fn car_hurt([a, b]: Handle) -> Option<Hurt> {
    if [a, b] == Handle::default() {
        return None;
    }
    unsafe {
        let part = |at| {
            let part = f32::from_bits(call(at, &mut [a, b]) as u32);
            (part * 255.0).round().clamp(0.0, 255.0) as u8
        };
        // One that is rolled down is not whole either, for the game.
        let car = vehicle([a, b]);
        if car.is_null() {
            return None;
        }
        let panes = windows([a, b], car);
        Some(Hurt {
            parts: CAR_HEALTH.map(part),
            tyres: (0..TYRES)
                .filter(|t| call(TYRE_FLAT, &mut [a, b, *t, 0]) & 0xFF != 0)
                .fold(0, |m, t| m | 1 << t),
            // One it never had counts as well: the same car has it in no game.
            windows: !panes.whole,
            down: panes.down,
            wrecked: call(CAR_WRECKED, &mut [a, b]) & 0xFF != 0,
            burning: burning([a, b]),
        })
    }
}

/// The bones of the windows, in the order scripts count them: `0x1466CEA70`.
const PANE_BONES: [i32; WINDOWS as usize] = [0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x51, 0x52];

/// Which windows of a car are whole, and which of those are rolled down.
///
/// # Safety
/// `vehicle` is the living car of this frame that the handle stands for. See
/// `set_clock`.
pub unsafe fn windows([a, b]: Handle, vehicle: *const u8) -> crate::riding::Windows {
    type Of = unsafe extern "system" fn(u32) -> *const u8;
    type Moves = unsafe extern "system" fn(*const u8, i32) -> u8;
    type Name = unsafe extern "system" fn(i32) -> u32;
    type Mover = unsafe extern "system" fn(u32, u32) -> *const u8;
    if [a, b] == Handle::default() || vehicle.is_null() {
        return Default::default();
    }
    unsafe {
        let whole = (0..WINDOWS)
            .filter(|w| call(WINDOW_WHOLE, &mut [a, b, *w]) & 0xFF != 0)
            .fold(0, |m, w| m | 1 << w);
        let _lock = ScriptLock::take();
        let number = vehicle.add(0x9C).cast::<u32>().read();
        let part = game::<Of>(PANES_OF)(number);
        if part.is_null() {
            return crate::riding::Windows { whole, down: 0 };
        }
        let is_down = |bone: i32| {
            if game::<Moves>(PANE_MOVES)(part, bone) == 0 {
                return pane_mark(part, bone).is_some_and(|m| m.read() != 0);
            }
            let mover = game::<Mover>(PANE_MOVER)(number, game::<Name>(PANE_NAME)(bone));
            if mover.is_null() {
                return false;
            }
            let about = mover.add(0x10).cast::<*const u8>().read();
            if about.is_null() {
                return false;
            }
            // From where to where it goes, and where it is on its way to.
            let [up, down] = [0x28, 0x2C].map(|at| about.add(at).cast::<f32>().read());
            down > up && mover.add(0xF4).cast::<f32>().read() > (up + down) / 2.0
        };
        let down = PANE_BONES.iter().enumerate().filter(|p| is_down(*p.1));
        let down = down.fold(0, |m, (w, _)| m | 1 << w);
        // A marked one counts as gone for `WINDOW_WHOLE`, and one that breaks
        // loses its mark.
        let marked = |bone: i32| {
            game::<Moves>(PANE_MOVES)(part, bone) == 0
                && pane_mark(part, bone).is_some_and(|m| m.read() != 0)
        };
        let marked = PANE_BONES.iter().enumerate().filter(|p| marked(*p.1));
        let whole = marked.fold(whole, |m, (w, _)| m | 1 << w);
        crate::riding::Windows {
            whole,
            down: down & whole,
        }
    }
}

/// Where the game keeps that a window which does not move is down, by its bone:
/// not for the first two.
unsafe fn pane_mark(part: *const u8, bone: i32) -> Option<*mut u8> {
    (bone > 0x52).then(|| unsafe { part.add(0x51E - bone as usize).cast_mut() })
}

/// # Safety
/// See `windows`.
pub unsafe fn roll_window([a, b]: Handle, window: u64, down: bool) {
    type Of = unsafe extern "system" fn(u32) -> *const u8;
    type Moves = unsafe extern "system" fn(*const u8, i32) -> u8;
    let at = if down { WINDOW_DOWN } else { WINDOW_UP };
    let car = unsafe { vehicle([a, b]) };
    if car.is_null() {
        return;
    }
    // The game leaves one that does not move down for good: only without its
    // mark does it show the glass again.
    if !down && let Some(bone) = PANE_BONES.get(window as usize) {
        unsafe {
            let _lock = ScriptLock::take();
            let part = game::<Of>(PANES_OF)(car.add(0x9C).cast::<u32>().read());
            if !part.is_null()
                && game::<Moves>(PANE_MOVES)(part, *bone) == 0
                && let Some(mark) = pane_mark(part, *bone)
                && mark.read() == 1
            {
                mark.write(0);
                game::<unsafe extern "system" fn(*const u8)>(PANES_NEWS)(part);
            }
        }
    }
    unsafe { call(at, &mut [a, b, window]) };
}

const DENTS_KIND: usize = 0x620_9280;

/// The body of a car as the game's physics has it, and its dents; `None` when
/// the car is not among the things that move.
unsafe fn dents_of(car: *const u8) -> Option<(*const u8, *mut u8)> {
    unsafe {
        let body = game::<unsafe extern "system" fn(*const u8) -> *const u8>(CAR_BODY)(car);
        if body.is_null() {
            return None;
        }
        let moving = body.add(0x170).cast::<*const u8>().read();
        if moving.is_null() {
            return None;
        }
        Some((body, moving.add(0x118).cast::<*mut u8>().read()))
    }
}

/// How many points it has, those of this car and those of a new one.
unsafe fn dent_points(dents: *const u8) -> Option<(usize, *mut [f32; 4], *const [f32; 3])> {
    unsafe {
        let kind = BASE.load(Ordering::Acquire) + DENTS_KIND;
        let model = dents.add(0x78).cast::<*const u8>().read();
        let points = dents.add(0x140).cast::<*mut [f32; 4]>().read();
        if dents.cast::<usize>().read() != kind || model.is_null() || points.is_null() {
            return None;
        }
        let new = model.add(0x40).cast::<*const [f32; 3]>().read();
        let count = dents.add(0x13C).cast::<u32>().read() as usize;
        let fits = !new.is_null() && (1..=crate::dented::MOST_POINTS).contains(&count);
        fits.then_some((count, points, new))
    }
}

unsafe fn dents_seen(dents: *const u8) -> [usize; 2] {
    [dents as usize, unsafe {
        dents.add(0xFC).cast::<u32>().read() as usize
    }]
}

/// How far each point of a car's shape is from where it belongs; `None` when
/// it can't be told now.
///
/// # Safety
/// `car` is a car of this frame. See `set_clock`.
pub unsafe fn dents(car: *const u8) -> Option<crate::dented::Now> {
    unsafe {
        let _lock = ScriptLock::take();
        let _shapes = PhysicsLock::take(SHAPES_LOCK);
        let (_, dents) = dents_of(car)?;
        if dents.is_null() {
            return Some(None);
        }
        let (count, points, new) = dent_points(dents)?;
        let moved: Vec<[f32; 3]> = (0..count)
            .map(|i| {
                let (now, was) = (points.add(i).read(), new.add(i).read_unaligned());
                std::array::from_fn(|k| now[k] - was[k])
            })
            .collect();
        let good = moved.iter().flatten().all(|v| v.is_finite());
        good.then(|| Some((dents_seen(dents), moved)))
    }
}

/// Dents a car, as the game does it after a crash: moves the points and has
/// all that follows them made anew. Or why it can't be dented now.
///
/// # Safety
/// See `dents`.
pub unsafe fn set_dents(car: *const u8, to: &[[f32; 3]]) -> Result<[usize; 2], String> {
    type Make = unsafe extern "system" fn(*const u8, u8);
    type Parts = [u32; 8];
    type Follow =
        unsafe extern "system" fn(*mut u8, *const u8, *const Parts, *const Parts, u8, u8, u8, u8);
    unsafe {
        let _lock = ScriptLock::take();
        // Parts of the shape are given back below, and the physics may be at them.
        let _parts = PhysicsLock::take(PARTS_LOCK);
        let _shapes = PhysicsLock::take(SHAPES_LOCK);
        let none = || "no body yet".to_owned();
        let (body, mut dents) = dents_of(car).ok_or_else(none)?;
        if dents.is_null() {
            let id = car.add(0x9C).cast::<u32>().read();
            let harm = game::<unsafe extern "system" fn(u32) -> *const u8>(CAR_HARM)(id);
            // What the game itself asks first.
            if harm.is_null() {
                return Err("no list of damage".into());
            }
            let (kind, may) = (harm.add(0x278).read(), harm.add(0x29C).read());
            let moves = body.add(0x156).read();
            if kind != 1 {
                return Err(format!("the game says no, {kind} {may:x}, moves {moves}"));
            }
            if may & 1 == 0 {
                // As the game does it at `0x388B3C0`.
                let base = BASE.load(Ordering::Acquire);
                let most = ((base + MOST_DENTED) as *const i32).read();
                let physics = ((base + DENTED) as *const *const u8).read();
                if physics.is_null() {
                    return Err("no physics".into());
                }
                let many = i32::from(physics.add(0x110).cast::<u16>().read());
                if many >= most {
                    return Err(format!("{many} cars are dented already, {most} may be"));
                }
                type Can = unsafe extern "system" fn(*const u8) -> u8;
                let can = body.cast::<*const Can>().read().add(0x178 / 8).read();
                if can(body) & 1 == 0 {
                    return Err(format!("not one that can have dents, moves {moves}"));
                }
                type May = unsafe extern "system" fn(*const u8) -> *mut u8;
                let list = game::<May>(MAY_DENT)(body);
                if list.is_null() {
                    return Err("no list of what may be dented".into());
                }
                list.write(1);
                for part in 1..17 {
                    *list.add(part) |= 1;
                }
                let id = car.add(0x9C).cast::<u32>().read();
                crate::say(&format!(
                    "dents: car {id:08x} here may have them now, it is one of {many} of {most}, \
                     moves {moves}"
                ));
            }
            let make = body.cast::<*const Make>().read().add(0x180 / 8).read();
            make(body, 1);
            dents = dents_of(car).ok_or_else(none)?.1;
            if dents.is_null() {
                return Err("the game made no points".into());
            }
            game::<unsafe extern "system" fn(*const u8)>(CAR_DENTED)(harm);
        }
        let points = dent_points(dents);
        let (count, points, new) = points.ok_or("its points are not there")?;
        if count != to.len() {
            return Err(format!("{count} points here, {} there", to.len()));
        }
        // The game keeps what it was after the last crash as well.
        let last = dents.add(0x150).cast::<*mut [f32; 4]>().read();
        let last = Some(last)
            .filter(|l| !l.is_null() && dents.add(0x14C).cast::<u32>().read() as usize == count);
        for (i, by) in to.iter().enumerate() {
            let was = new.add(i).read_unaligned();
            let mut point = points.add(i).read();
            for k in 0..3 {
                point[k] = was[k] + by[k];
            }
            points.add(i).write(point);
            if let Some(last) = last {
                last.add(i).write(point);
            }
        }
        // That it is dented, and two numbers that count the changes.
        let number = |at| dents.add(at).cast::<u32>();
        number(0xF4).write(number(0xF4).read().max(1));
        for at in [0xF8, 0xFC] {
            number(at).write(number(at).read().wrapping_add(1));
        }
        #[repr(align(32))]
        struct Which([Parts; 2]);
        let parts = number(0x12C).read().min(256);
        let mut which = Which([[0; 8], [u32::MAX; 8]]);
        for part in 0..parts {
            which.0[0][part as usize / 32] |= 1 << (part % 32);
        }
        let follow = dents.cast::<*const Follow>().read().add(3).read();
        // The last one: this is not the physics' own work.
        follow(dents, body, &which.0[0], &which.0[1], 1, 0, 0, 1);
        Ok(dents_seen(dents))
    }
}

/// Of the health of a car's parts, the engine's.
const ENGINE: usize = 1;

/// The game takes an engine for dead once a fifth of it is broken, and says how
/// it is by that fifth. It is written by the whole: what was lost came out five
/// times as large in the other game, and engines burned in one of the two only.
pub fn of_engine(told: f32) -> f32 {
    const COUNTS: f32 = 0.2;
    1.0 - (1.0 - told) * COUNTS
}

/// # Safety
/// See `car_hurt`.
pub unsafe fn set_car_hurt([a, b]: Handle, from: &Hurt, to: &Hurt) {
    unsafe {
        if from.burning != to.burning {
            set_burning([a, b], to.burning);
        }
        if to.wrecked {
            if !from.wrecked {
                by_us(Own::Quiet, || call(WRECK, &mut [a, b, 0, 0, 0, 0]));
            }
            return;
        }
        // Windows can't be put back one by one.
        let mended = from.windows & !to.windows != 0;
        if mended {
            call(REPAIR, &mut [a, b]);
        }
        let from = &mended.then(|| car_hurt([a, b])).flatten().unwrap_or(*from);
        for (i, at) in SET_CAR_HEALTH.into_iter().enumerate() {
            if from.parts[i] != to.parts[i] {
                let part = f32::from(to.parts[i]) / 255.0;
                let part = if i == ENGINE { of_engine(part) } else { part };
                call(at, &mut [a, b, part.to_bits().into()]);
            }
        }
        for w in 0..WINDOWS {
            if to.windows & !from.windows & 1 << w != 0 {
                call(NO_WINDOW, &mut [a, b, w]);
            }
        }
        let whole = u64::from(1000.0f32.to_bits());
        for t in 0..TYRES {
            match (from.tyres >> t & 1, to.tyres >> t & 1) {
                (0, 1) => call(FLATTEN, &mut [a, b, t, 0, whole]),
                (1, 0) => call(MEND_TYRE, &mut [a, b, t]),
                _ => 0,
            };
        }
    }
}

/// Something a script did with the friend's body, or with a mission. Cars are
/// told by where they are in memory.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Told {
    Sit(usize, i8),
    /// Told to walk there and get in; -2 is any seat.
    Enter(Handle, i8),
    /// Handed weapons: which ones, and why.
    Arm(u32, u32),
    /// Something a mission sets for both main characters, or no longer.
    Flag(u16, Option<bool>),
    Go {
        car: bool,
        place: [f32; 3],
        heading: Option<f32>,
    },
    Health(u8),
    Failed,
    Over,
}

static OWN_STORY: [AtomicUsize; 10] = [const { AtomicUsize::new(0) }; 10];
static OWN_ENTER: AtomicUsize = AtomicUsize::new(0);
static OWN_LIST: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
static OWN_ARM: AtomicUsize = AtomicUsize::new(0);
static OWN_SET_FLAG: AtomicUsize = AtomicUsize::new(0);
static STORY: Mutex<Vec<Told>> = Mutex::new(Vec::new());
/// The friend's body and the car they drive, while the story is listened to.
static PARTNER: AtomicUsize = AtomicUsize::new(0);
static PARTNER_CAR: AtomicUsize = AtomicUsize::new(0);
/// A script that said it is a mission or an event.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Teller {
    thread: u32,
    /// Nearly all missions have parts, and so do some events and shops.
    parts: bool,
    /// The part it began last.
    part: u32,
    /// Its own name, and the sort and name of what the game started it for.
    script: u32,
    kind: Option<u32>,
    what: u32,
    /// Said in the log already.
    said: bool,
}

impl Teller {
    fn is_mission(&self) -> bool {
        self.parts && self.kind.is_some_and(crate::common::is_mission)
    }
}

/// The newest last.
static MISSIONS: Mutex<Vec<Teller>> = Mutex::new(Vec::new());
const MOST_MISSIONS: usize = 16;
/// Told in one frame; a script that says more than this repeats itself.
const MOST_TOLD: usize = 512;

/// Whose body and car the host's scripts move for the friend; 0 for nobody.
pub fn set_partner(person: usize, car: usize) {
    PARTNER.store(person, Ordering::Relaxed);
    PARTNER_CAR.store(car, Ordering::Relaxed);
}

/// What scripts did since the last time.
pub fn take_story() -> Vec<Told> {
    std::mem::take(&mut *STORY.lock().unwrap_or_else(PoisonError::into_inner))
}

/// A mission has begun and its script still runs.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn mission_runs() -> bool {
    // Copied: the game's code runs while we ask.
    let known = missions().clone();
    let gone: Vec<u32> = known
        .iter()
        .map(|k| k.thread)
        .filter(|t| unsafe { call(THREAD_LIVES, &mut [(*t).into(), 0]) } & 0xFF == 0)
        .collect();
    // What a script is for never changes once it is noted, but it may be noted
    // only after the script began.
    let news: Vec<_> = known
        .iter()
        .filter(|k| k.parts && k.kind.is_none() && !gone.contains(&k.thread))
        .filter_map(|k| Some((k.thread, unsafe { hook_world::script_of(k.thread) }?)))
        .collect();
    let mut all = missions();
    all.retain(|k| !gone.contains(&k.thread));
    for (thread, script) in news {
        let Some(one) = all.iter_mut().find(|k| k.thread == thread) else {
            continue;
        };
        one.script = script.name;
        if let Some(start) = script.start {
            (one.kind, one.what, one.said) = (Some(start.kind), start.name, false);
        }
        if !std::mem::replace(&mut one.said, true) {
            crate::say(&format!(
                "mission: script {thread} ({:x}) has parts, now {:x}; {}",
                one.script,
                one.part,
                match (one.kind, one.is_mission()) {
                    (Some(kind), true) => format!("a REAL mission, {kind:x} {:x}", one.what),
                    (Some(kind), _) => format!("no mission, {kind:x} {:x}", one.what),
                    (None, _) if script.noted => "started for something unknown".into(),
                    (None, _) => "started for nothing of the list, so no mission".into(),
                }
            ));
        }
    }
    shared_flags().retain_mut(|f| {
        if gone.contains(&f.thread) {
            if f.told.is_some() {
                tell_story(Told::Flag(f.which, None));
            }
            return false;
        }
        f.share();
        true
    });
    let now: Vec<_> = all
        .iter()
        .filter(|k| k.is_mission())
        .map(|k| (k.thread, k.what))
        .collect();
    drop(all);
    say_mission(&now);
    !now.is_empty()
}

/// Says once when the first mission begins and when the last one is over. The
/// game's list of what runs is no help: a mission that is only offered on the
/// map stands in it all the time, and the flag never went out.
fn say_mission(now: &[(u32, u32)]) {
    static LAST: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if *last != now {
        crate::say(&match now {
            [] => "mission: over, NONE runs now".to_owned(),
            _ => format!("mission: RUNS, script and name: {now:x?}"),
        });
        *last = now.to_vec();
    }
}

fn missions() -> MutexGuard<'static, Vec<Teller>> {
    MISSIONS.lock().unwrap_or_else(PoisonError::into_inner)
}

unsafe fn this_thread() -> u32 {
    let _lock = unsafe { ScriptLock::take() };
    unsafe { game::<unsafe extern "system" fn() -> u32>(THIS_THREAD)() }
}

static OWN_HURT_BY: AtomicUsize = AtomicUsize::new(0);

/// In place of `HURT_BY`: the two players do not hurt each other, so no
/// mission may fail for it, also when the game noted a hit we refused.
unsafe extern "system" fn hurt_by(asked: *mut Call) {
    let own = OWN_HURT_BY.load(Ordering::Acquire);
    unsafe { std::mem::transmute::<usize, unsafe extern "system" fn(*mut Call)>(own)(asked) };
    let partner = PARTNER.load(Ordering::Relaxed);
    if partner == 0 || unsafe { (*asked).kind } < 0 {
        return;
    }
    unsafe {
        let args = (*asked).args;
        let who = |at: usize| person([args.add(at).read(), args.add(at + 1).read()]);
        let (victim, by) = (who(0), who(2));
        if victim as usize == partner
            && !by.is_null()
            && is_player(by.add(0x9C).cast::<u32>().read())
        {
            (*asked).back.write(0);
        }
    }
}

fn tell_story(told: Told) {
    let mut list = STORY.lock().unwrap_or_else(PoisonError::into_inner);
    if list.len() < MOST_TOLD {
        list.push(told);
    }
}

/// Whether a script of a mission asks, and not the mod.
unsafe fn by_mission(asked: *mut Call) -> Option<u32> {
    if BY_MOD.get() || unsafe { (*asked).kind } < 0 || PARTNER.load(Ordering::Relaxed) == 0 {
        return None;
    }
    let thread = unsafe { this_thread() };
    missions()
        .iter()
        .any(|k| k.thread == thread)
        .then_some(thread)
}

/// In place of `ENTER`. The friend walks themselves.
unsafe extern "system" fn enter(asked: *mut Call) {
    unsafe {
        if let Some(thread) = by_mission(asked) {
            let arg = |at: usize| (*asked).args.add(at).read();
            let car = [arg(2), arg(3)];
            let partner = PARTNER.load(Ordering::Relaxed);
            if let Ok(seat @ -2..) = i8::try_from(arg(5) as i32)
                && !vehicle(car).is_null()
            {
                if arg(0) == 0 {
                    lists().open = Some((thread, car, seat));
                } else if person([arg(0), arg(1)]) as usize == partner {
                    tell_story(Told::Enter(car, seat));
                }
            }
        }
        let own = OWN_ENTER.load(Ordering::Acquire);
        std::mem::transmute::<usize, unsafe extern "system" fn(*mut Call)>(own)(asked);
    }
}

/// Cars to get into, in lists of orders.
struct Lists {
    /// In the one a script writes now.
    open: Option<(u32, Handle, i8)>,
    closed: Vec<(u32, Handle, i8)>,
}
static ORDER_LISTS: Mutex<Lists> = Mutex::new(Lists {
    open: None,
    closed: Vec::new(),
});
const MOST_LISTS: usize = 32;

fn lists() -> MutexGuard<'static, Lists> {
    ORDER_LISTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// In place of `CLOSE_LIST` and `DO_LIST`. Of all the orders in a list, the
/// friend has to know which car to get into.
unsafe extern "system" fn order_list<const WHICH: usize>(asked: *mut Call) {
    unsafe {
        if let Some(thread) = by_mission(asked) {
            let arg = |at: usize| (*asked).args.add(at).read();
            if WHICH == 0 {
                let list = arg(0) as u32;
                let mut lists = lists();
                lists.closed.retain(|l| l.0 != list);
                if let Some((_, car, seat)) = lists.open.take_if(|o| o.0 == thread) {
                    if lists.closed.len() >= MOST_LISTS {
                        lists.closed.remove(0);
                    }
                    lists.closed.push((list, car, seat));
                }
            } else if person([arg(0), arg(1)]) as usize == PARTNER.load(Ordering::Relaxed) {
                let list = arg(2) as u32;
                let known = lists().closed.iter().find(|l| l.0 == list).copied();
                if let Some((_, car, seat)) = known {
                    tell_story(Told::Enter(car, seat));
                }
            }
        }
        let own = OWN_LIST[WHICH].load(Ordering::Acquire);
        std::mem::transmute::<usize, unsafe extern "system" fn(*mut Call)>(own)(asked);
    }
}

/// In place of `ARM`. What it takes away stays with the friend.
unsafe extern "system" fn arm(asked: *mut Call) {
    unsafe {
        if by_mission(asked).is_some() {
            let arg = |at: usize| (*asked).args.add(at).read();
            let partner = PARTNER.load(Ordering::Relaxed);
            let which = arg(2) as u32;
            if which != 0 && person([arg(0), arg(1)]) as usize == partner {
                tell_story(Told::Arm(which, arg(3) as u32));
            }
        }
        let own = OWN_ARM.load(Ordering::Acquire);
        std::mem::transmute::<usize, unsafe extern "system" fn(*mut Call)>(own)(asked);
    }
}

/// # Safety
/// See `set_clock`.
pub unsafe fn hand_weapons([a, b]: Handle, which: u32, why: u32) {
    unsafe { call(ARM, &mut [a, b, which.into(), why.into()]) };
}

/// What a mission set for the friend's body and for our own player.
struct SharedFlag {
    thread: u32,
    which: u16,
    friend: Option<bool>,
    ours: Option<bool>,
    told: Option<bool>,
}
static SHARED_FLAGS: Mutex<Vec<SharedFlag>> = Mutex::new(Vec::new());
const MOST_FLAGS: usize = 256;

fn shared_flags() -> MutexGuard<'static, Vec<SharedFlag>> {
    SHARED_FLAGS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Nobody is there who knows of them any more.
pub fn forget_flags() {
    shared_flags().iter_mut().for_each(|f| f.told = None);
}

impl SharedFlag {
    fn share(&mut self) {
        // Once it is theirs too, only what is done to them counts.
        let shared = self.told.is_some() || self.friend == self.ours;
        if shared && self.friend.is_some() && self.told != self.friend {
            self.told = self.friend;
            tell_story(Told::Flag(self.which, self.friend));
        }
    }
}

/// In place of `SET_FLAG`. What is only for the partner is meant for one that
/// the game itself moves; what our player gets as well is meant for players.
unsafe extern "system" fn set_flag(asked: *mut Call) {
    unsafe {
        if let Some(thread) = by_mission(asked) {
            let arg = |at: usize| (*asked).args.add(at).read();
            let who = person([arg(0), arg(1)]);
            let friend = who as usize == PARTNER.load(Ordering::Relaxed);
            let which = arg(2) as u32;
            if !who.is_null()
                && which < FLAGS.into()
                && (friend || is_player(who.add(0x9C).cast::<u32>().read()))
            {
                share_flag(thread, which as u16, friend, arg(3) as u32 != 0);
            }
        }
        let own = OWN_SET_FLAG.load(Ordering::Acquire);
        std::mem::transmute::<usize, unsafe extern "system" fn(*mut Call)>(own)(asked);
    }
}

fn share_flag(thread: u32, which: u16, friend: bool, on: bool) {
    let mut all = shared_flags();
    let known = all
        .iter()
        .position(|f| (f.thread, f.which) == (thread, which));
    let at = match known {
        Some(at) => at,
        None if all.len() >= MOST_FLAGS => return,
        None => {
            all.push(SharedFlag {
                thread,
                which,
                friend: None,
                ours: None,
                told: None,
            });
            all.len() - 1
        }
    };
    let flag = &mut all[at];
    *(if friend {
        &mut flag.friend
    } else {
        &mut flag.ours
    }) = Some(on);
    flag.share();
}

/// # Safety
/// See `set_clock`.
pub unsafe fn flag([a, b]: Handle, which: u16) -> bool {
    unsafe { call(GET_FLAG, &mut [a, b, which.into()]) & 0xFF != 0 }
}

/// # Safety
/// See `set_clock`.
pub unsafe fn put_flag([a, b]: Handle, which: u16, on: bool) {
    unsafe { call(SET_FLAG, &mut [a, b, which.into(), on.into()]) };
}

/// In place of the script functions the story moves people with.
unsafe extern "system" fn story<const WHICH: usize>(asked: *mut Call) {
    type OwnStory = unsafe extern "system" fn(*mut Call);
    let own = || unsafe {
        let own = OWN_STORY[WHICH].load(Ordering::Acquire);
        std::mem::transmute::<usize, OwnStory>(own)(asked);
    };
    // SAFETY: the game's scripts fill it in, as for the function itself.
    let real = !BY_MOD.get() && unsafe { (*asked).kind } >= 0;
    if !real {
        return own();
    }
    let args = unsafe { (*asked).args };
    let arg = |at: usize| unsafe { args.add(at).read() };
    let float = |v: u64| f32::from_bits(v as u32);
    let say = |told: Told| {
        let mut list = STORY.lock().unwrap_or_else(PoisonError::into_inner);
        if list.len() < MOST_TOLD {
            list.push(told);
        }
    };
    if WHICH >= 6 {
        own();
        if PARTNER.load(Ordering::Relaxed) != 0 {
            say(if WHICH == 6 { Told::Failed } else { Told::Over });
        }
        return;
    }
    let partner = PARTNER.load(Ordering::Relaxed);
    // Only what a mission does: at other times the game's own way of living
    // with the other main character has no say over a real player.
    if partner == 0 {
        return own();
    }
    let thread = unsafe { this_thread() };
    if !missions().iter().any(|k| k.thread == thread) {
        return own();
    }
    let who = [arg(0), arg(1)];
    let is_partner = unsafe { person(who) } as usize == partner;
    if WHICH == 0 {
        if is_partner {
            let car = unsafe { vehicle([arg(2), arg(3)]) };
            if let Ok(seat) = i8::try_from(arg(4) as i32)
                && !car.is_null()
            {
                say(Told::Sit(car as usize, seat));
            }
        }
        return own();
    }
    if WHICH == 5 {
        if !is_partner {
            return own();
        }
        if arg(2) as i32 <= 0 {
            // The story wants them dead: nothing of ours keeps it off.
            unsafe { call(SET_INVINCIBLE, &mut [who[0], who[1], 0, 0]) };
            by_us(Own::Told, own);
            return say(Told::Health(0));
        }
        own();
        return say(Told::Health(unsafe { health(partner as *const u8) }));
    }
    let car = PARTNER_CAR.load(Ordering::Relaxed);
    let is_car = !is_partner && car != 0 && unsafe { vehicle(who) } as usize == car;
    if is_partner || is_car {
        let (xy, z) = (arg(2), arg(3));
        let place = [float(xy), float(xy >> 32), float(z)];
        if place.iter().all(|v| v.is_finite()) {
            let heading = (WHICH <= 2).then(|| float(arg(4)));
            say(Told::Go {
                car: is_car,
                place,
                heading: heading.filter(|h| h.abs() <= 10.0),
            });
        }
    }
    own();
}

/// In place of `SECTION` and `NAMED`: only remembers which script it was.
unsafe extern "system" fn section<const WHICH: usize>(asked: *mut Call) {
    if !BY_MOD.get() && unsafe { (*asked).kind } >= 0 {
        let thread = unsafe { this_thread() };
        // Whoever waits at a till for a gun says so too, near every shop.
        let part = unsafe { (*asked).args.read() } as u32;
        let has_parts = WHICH == 8 && part != crate::common::CASHIER;
        let mut all = missions();
        let was = all.iter().position(|k| k.thread == thread);
        let mut one = was.map(|at| all.remove(at)).unwrap_or(Teller {
            thread,
            ..Teller::default()
        });
        if has_parts {
            one.parts = true;
            if std::mem::replace(&mut one.part, part) != part && one.is_mission() {
                crate::say(&format!("mission: {:x} begins part {part:x}", one.what));
            }
        }
        if all.len() >= MOST_MISSIONS {
            // A mission may be quiet for long; shops are not.
            let at = all.iter().position(|k| !k.is_mission()).unwrap_or(0);
            all.remove(at);
        }
        all.push(one);
    }
    type OwnSection = unsafe extern "system" fn(*mut Call);
    let own = OWN_STORY[WHICH].load(Ordering::Acquire);
    unsafe { std::mem::transmute::<usize, OwnSection>(own)(asked) }
}

/// Puts a car somewhere the way the missions do, with the same settings.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn put([a, b]: Handle, [x, y, z]: [f32; 3], heading: f32) {
    let [x, y, z, turned] = [x, y, z, heading].map(|v| u64::from(v.to_bits()));
    unsafe {
        call(
            PUT_HEADING,
            &mut [
                a,
                b,
                x | y << 32,
                z,
                turned,
                0,
                1,
                u64::from((-1.0f32).to_bits()),
            ],
        )
    };
}

/// Whether a person or a car is on fire.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn burning([a, b]: Handle) -> bool {
    unsafe { call(ON_FIRE, &mut [a, b]) & 0xFF != 0 }
}

/// # Safety
/// See `set_clock`.
pub unsafe fn set_burning([a, b]: Handle, on: bool) {
    unsafe {
        if on {
            call(START_FIRE, &mut [a, b, 1.0f32.to_bits().into(), 0, 0]);
        } else {
            call(STOP_FIRE, &mut [a, b, 0, 0]);
        }
    }
}

/// What someone has as a weapon in the right hand (0) or the left one (1),
/// zeros for none.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn gun([a, b]: Handle, hand: u64) -> Handle {
    let back = unsafe { call_wide(GUN_OF, &mut [a, b, hand]) };
    [back[0], back[1]]
}

/// Which paint a thing has.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn tint([a, b]: Handle) -> u8 {
    u8::try_from(unsafe { call(TINT, &mut [a, b]) } as i32).unwrap_or(0)
}

/// # Safety
/// See `set_clock`.
pub unsafe fn set_tint([a, b]: Handle, which: u8) {
    unsafe { call(SET_TINT, &mut [a, b, which.into()]) };
}

/// Hides what somebody carries at one of the `HOLSTERS`, or shows it again.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn show_holster([a, b]: Handle, place: u64, on: bool) {
    unsafe { call(SHOW_PLACE, &mut [a, b, place, on.into()]) };
}

/// The kinds of parts a weapon has, by the game's own numbers.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn weapon_parts(of: Handle) -> Vec<u32> {
    const COUNT: usize = 0x754;
    const PARTS: usize = 0x758;
    const KIND: usize = 0x10;
    type Kind = unsafe extern "system" fn(*const u8, *mut u32);
    unsafe {
        let thing = object(of);
        if thing.is_null() {
            return Vec::new();
        }
        let _lock = ScriptLock::take();
        let number = thing.add(0x9C).cast::<u32>().read();
        let weapon = game::<unsafe extern "system" fn(u32) -> *const u8>(WEAPON)(number);
        if weapon.is_null() {
            return Vec::new();
        }
        let parts = weapon.add(PARTS).cast::<*const *const u8>().read();
        let count = weapon.add(COUNT).cast::<u32>().read().min(32) as usize;
        if parts.is_null() {
            return Vec::new();
        }
        let kind = |at| {
            let part = parts.add(at).read();
            let ways = part.cast::<*const u8>().read();
            let mut kind = 0;
            ways.add(KIND).cast::<Kind>().read()(part, &mut kind);
            kind
        };
        (0..count).map(kind).collect()
    }
}

/// Hides somebody's own weapon, or shows it again. They keep it.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn show_gun([a, b]: Handle, on: bool) {
    unsafe { call(SHOW_GUN, &mut [a, b, on.into(), 0, 0]) };
}

/// How much the police want somebody, as the game shows it.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn stars([a, b]: Handle) -> u8 {
    let stars = unsafe { call(STARS, &mut [a, b]) } as i32;
    stars.clamp(0, MOST_STARS.into()) as u8
}

/// What the police have on somebody, if the game keeps that for them.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn record([a, b]: Handle) -> Option<crate::law::Record> {
    let score = unsafe { call(SCORE, &mut [a, b]) } as i32;
    (score >= 0).then(|| crate::law::Record {
        stars: unsafe { stars([a, b]) },
        score,
    })
}

/// The stars of our own player from now on.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn set_stars(to: u8) {
    unsafe {
        let me = facts().me as *const u8;
        if me.is_null() {
            return;
        }
        put_stars(handle(me), to);
    }
}

/// The same for anybody.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn put_stars([a, b]: Handle, to: u8) {
    unsafe {
        if to == 0 {
            call(NO_STARS, &mut [a, b]);
        } else {
            call(SET_STARS, &mut [a, b, to.into()]);
        }
    }
}

/// A marker some script made: which script, the game's number for it, whose
/// place it has, and how it looks. Its place is read when it is told.
struct ScriptMark {
    thread: u32,
    id: u32,
    on: Option<Handle>,
    mark: Mark,
}

static SCRIPT_MARKS: Mutex<Vec<ScriptMark>> = Mutex::new(Vec::new());
/// The scripts make some hundreds for shops and the like.
const MOST_MADE: usize = 2_000;
static OWN_MARKING: [AtomicUsize; 11] = [const { AtomicUsize::new(0) }; 11];

fn script_marks() -> MutexGuard<'static, Vec<ScriptMark>> {
    SCRIPT_MARKS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Metres from the middle of an area to its farther side.
unsafe fn half_of(area: u32) -> f32 {
    #[repr(align(16))]
    struct Ends([[f32; 4]; 2]);
    let mut ends = Ends([[0.0; 4]; 2]);
    let [low, high] = [0, 1].map(|i| &raw mut ends.0[i] as u64);
    unsafe { call(VOLUME_ENDS, &mut [area.into(), low, high]) };
    let [low, high] = ends.0;
    let half = (high[0] - low[0]).max(high[1] - low[1]) / 2.0;
    if (0.5..3_000.0).contains(&half) {
        half
    } else {
        0.0
    }
}

/// In place of the script functions for markers, in the order of `fights`: the
/// first five make one, the others change how it looks.
unsafe extern "system" fn marking<const WHICH: usize>(asked: *mut Call) {
    type Own = unsafe extern "system" fn(*mut Call);
    // SAFETY: the game's scripts fill it in, as for the function itself.
    unsafe {
        let real = !BY_MOD.get() && (*asked).kind >= 0;
        let args = (*asked).args;
        let arg = |at: usize| args.add(at).read();
        // Read first: the answer may go where they are.
        let first = [arg(0) as u32, arg(1) as u32];
        let on = (real && WHICH == 1).then(|| [arg(1), arg(2)]);
        let round = match WHICH {
            2 => arg(3) as u32,
            4 if real => half_of(first[1]).to_bits(),
            _ => 0,
        };
        let own = OWN_MARKING[WHICH].load(Ordering::Acquire);
        std::mem::transmute::<usize, Own>(own)(asked);
        if !real {
            return;
        }
        if WHICH < 5 {
            let id = (*asked).back.read() as u32;
            let mut all = script_marks();
            all.retain(|m| m.id != id);
            if all.len() >= MOST_MADE {
                all.retain(|m| mark_exists(m.id));
            }
            if id != 0 && all.len() < MOST_MADE {
                let round = f32::from_bits(round);
                all.push(ScriptMark {
                    thread: this_thread(),
                    id,
                    on,
                    mark: Mark {
                        style: first[0],
                        round: if round.is_finite() { round.abs() } else { 0.0 },
                        ..Mark::default()
                    },
                });
            }
            return;
        }
        let [id, to] = first;
        if let Some(made) = script_marks().iter_mut().find(|m| m.id == id) {
            let mark = &mut made.mark;
            match WHICH {
                5 => {
                    mark.changes.retain(|c| *c != to);
                    if to != 0 && mark.changes.len() < MOST_CHANGES {
                        mark.changes.push(to);
                    }
                }
                6 => mark.changes.retain(|c| *c != to && to != 0),
                7 => mark.style = to,
                8 => mark.label = to,
                9 => mark.sprite = to,
                _ => {
                    let scale = f32::from_bits(to);
                    mark.scale = if (0.0..=100.0).contains(&scale) {
                        scale
                    } else {
                        0.0
                    };
                }
            }
        }
    }
}

/// # Safety
/// See `set_clock`.
unsafe fn mark_by(id: u32) -> *mut u8 {
    unsafe { game::<unsafe extern "system" fn(u32) -> *mut u8>(FIND_MARK)(id) }
}

/// # Safety
/// See `set_clock`.
pub unsafe fn mark_exists(id: u32) -> bool {
    unsafe {
        let _lock = ScriptLock::take();
        !mark_by(id).is_null()
    }
}

/// The markers of the missions and events that run, the ones on the friend's
/// body with our place.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn marks(ours: [f32; 3]) -> Vec<(u32, Mark)> {
    let runs: Vec<u32> = missions().iter().map(|m| m.thread).collect();
    let partner = PARTNER.load(Ordering::Relaxed);
    let mut all = script_marks();
    all.retain(|m| unsafe { mark_exists(m.id) });
    let ours_too = all.iter().filter(|m| runs.contains(&m.thread));
    ours_too
        .filter_map(|m| {
            let on = m.on.map_or(0, |on| unsafe { person(on) } as usize);
            let place = if on != 0 && on == partner {
                ours
            } else {
                let back = unsafe { call_wide(MARK_PLACE, &mut [m.id.into()]) };
                let float = |v: u64| f32::from_bits(v as u32);
                [float(back[0]), float(back[0] >> 32), float(back[1])]
            };
            let good = m.mark.style != 0 && place.iter().all(|v| v.abs() < 30_000.0);
            let mark = Mark {
                place,
                ..m.mark.clone()
            };
            good.then_some((m.id, mark))
        })
        .collect()
}

/// Where a marker is, as the game keeps it: a point, or a circle.
#[repr(C, align(16))]
struct Point {
    kind: usize,
    heading: u64,
    place: [f32; 4],
}

#[repr(C, align(16))]
struct Circle {
    kind: usize,
    zero: u64,
    one: u64,
    flag: u64,
    place: [f32; 4],
    round: [f32; 4],
    heading: u16,
    two: u8,
    rest: [u8; 13],
}

/// What the game writes there for a marker without a heading.
const NO_HEADING: u16 = 0x168;

/// A marker of our own, which no script of the game owns.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn make_mark(mark: &Mark) -> Option<u32> {
    type Alloc = unsafe extern "system" fn(usize) -> *mut u8;
    type Make = unsafe extern "system" fn(*mut u8, u32, *mut *mut u8) -> *mut u8;
    type Free = unsafe extern "system" fn(*mut u8, u32);
    let [x, y, z] = mark.place;
    let place = [x, y, z, 0.0];
    let base = BASE.load(Ordering::Acquire);
    let id = unsafe {
        let _lock = ScriptLock::take();
        let all = ((base + MARKS) as *const *mut u8).read();
        if all.is_null() {
            return None;
        }
        let round = mark.round > 0.0;
        let size = if round {
            size_of::<Circle>()
        } else {
            size_of::<Point>()
        };
        let mut at = game::<Alloc>(ALLOC)(size);
        if at.is_null() {
            return None;
        }
        if round {
            at.cast::<Circle>().write(Circle {
                kind: base + CIRCLE,
                zero: 0,
                one: 1 << 32,
                flag: 0,
                place,
                round: [mark.round; 4],
                heading: NO_HEADING,
                two: 2,
                rest: [0; 13],
            });
        } else {
            at.cast::<Point>().write(Point {
                kind: base + POINT,
                heading: NO_HEADING.into(),
                place,
            });
        }
        let made = game::<Make>(NEW_MARK)(all, mark.style, &mut at);
        if !at.is_null() {
            // It was not taken over.
            let free = at.cast::<*const usize>().read().add(4).read();
            std::mem::transmute::<usize, Free>(free)(at, 1);
        }
        if made.is_null() {
            return None;
        }
        made.add(MARK_ID).cast::<u32>().read()
    };
    let own = u64::from(id);
    unsafe {
        if mark.label != 0 {
            call(MARK_LABEL, &mut [own, mark.label.into()]);
        }
        for change in &mark.changes {
            call(MARK_MORE, &mut [own, (*change).into()]);
        }
        if mark.sprite != 0 {
            call(MARK_SPRITE, &mut [own, mark.sprite.into(), 1]);
        }
        if mark.scale > 0.0 {
            call(MARK_SCALE, &mut [own, mark.scale.to_bits().into()]);
        }
    }
    Some(id)
}

/// # Safety
/// See `set_clock`.
pub unsafe fn move_mark(id: u32, [x, y, z]: [f32; 3]) {
    let xy = u64::from(x.to_bits()) | u64::from(y.to_bits()) << 32;
    unsafe { call(MOVE_MARK, &mut [id.into(), xy, z.to_bits().into(), 0]) };
}

/// Writes a text of our own at a marker, the way the game does with one that
/// is ready to be shown (0x44F85E0).
///
/// # Safety
/// See `set_clock`.
pub unsafe fn name_mark(id: u32, text: &std::ffi::CStr) {
    #[repr(C)]
    struct Label(*const std::ffi::c_char, u32);
    let number = crate::props::name(text.to_str().unwrap_or_default());
    let label = Label(text.as_ptr(), number);
    unsafe {
        let _lock = ScriptLock::take();
        let mark = mark_by(id);
        if !mark.is_null() {
            game::<unsafe extern "system" fn(*mut u8, *const Label)>(NAME_MARK)(mark, &label);
        }
    }
}

/// Takes one of our own away, if the game still has it.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn drop_mark(id: u32) {
    type Drop = unsafe extern "system" fn(*mut u8, *mut u8);
    unsafe {
        let _lock = ScriptLock::take();
        let mark = mark_by(id);
        if !mark.is_null() {
            let all = ((BASE.load(Ordering::Acquire) + MARKS) as *const *mut u8).read();
            game::<Drop>(DROP_MARK)(all, mark);
        }
    }
}

/// What the camera of a scene of the story sees, `None` while the game is
/// played.
///
/// # Safety
/// See `set_clock`.
///
/// `story`: a mission of the story runs, and the friend is with us. Then it is
/// also one when neither of the two has a part in it, but others do: in some the
/// player only sits there while the others talk.
///
/// `mission`: one runs. `near` and `away`: the friend is with us, and how far.
///
/// While a mission runs, a camera of the game's own story scenes is one for
/// both, wherever the parts are: the game does not always count people as part
/// of the scene they are in, and two long ones were not shown for that reason.
pub unsafe fn filmed(
    actors: [Option<Handle>; 2],
    story: bool,
    (mission, near, away): (bool, bool, Option<f32>),
) -> Option<([f32; 3], [f32; 3], f32)> {
    use hook_scenes::Picture;
    // Metres to the friend, further than the world is there for both.
    const REACHES: f32 = 250.0;
    // Frames another camera than the player's has had the picture.
    static OTHER: AtomicU32 = AtomicU32::new(0);
    const SURE: u32 = 8;
    let float = |v: u64| f32::from_bits(v as u32);
    let three = |b: [u64; 4]| [float(b[0]), float(b[0] >> 32), float(b[1])];
    unsafe {
        let [we_act, friend_acts] = actors.map(|a| a.is_some_and(|a| in_scene(a)));
        let other = call(GAME_CAM, &mut [0]) & 0xFF == 0;
        let picture = hook_scenes::picture();
        let scene =
            other && mission && picture == Picture::Story && away.is_some_and(|a| a < REACHES);
        let frames = if other {
            OTHER.load(Ordering::Relaxed).saturating_add(1)
        } else {
            0
        };
        OTHER.store(frames, Ordering::Relaxed);
        // The other camera is not always a story: the game has close views of a
        // case that is smashed or a last shot, and one that stands still for
        // minutes while we sit somewhere. Without a part of the friend's it
        // counts only while others act too and the camera does something.
        let mut others = false;
        if !other {
            stands(None);
        } else if !friend_acts && !scene {
            let may = we_act && (mission || near) || !we_act && story && frames >= SURE;
            let place = three(call_wide(FINAL_PLACE, &mut [0]));
            let turn = three(call_wide(FINAL_TURN, &mut [TURN_ORDER]));
            let stands = stands(Some([place, turn]));
            others = may && !stands && others_act(place);
        }
        // What the host looks at for themselves is no scene.
        let alone = matches!(picture, Picture::Cinema | Picture::Photo)
            || picture == Picture::Switch && !friend_acts;
        let is = other && !alone && (friend_acts || others || scene);
        let mut told = crate::film_log::Host {
            other: is || other && frames >= SURE,
            we_act,
            friend_acts,
            others,
            mission,
            near,
            picture,
            chosen: is,
            good: true,
        };
        // Also asked for one that is not sent: the log says what it saw.
        if !told.other {
            crate::film_log::host(told, away, None);
            return None;
        }
        let place = three(call_wide(FINAL_PLACE, &mut [0]));
        let turn = three(call_wide(FINAL_TURN, &mut [TURN_ORDER]));
        let wide = float(call(FINAL_WIDE, &mut [0]));
        let good = place.iter().all(|v| v.abs() < 30_000.0)
            && turn.iter().all(|v| v.abs() < 10.0)
            && (0.1..180.0).contains(&wide);
        told.good = good;
        crate::film_log::host(told, away, Some((place, turn, wide)));
        (is && good).then_some((place, turn, wide))
    }
}

/// Whether the camera of a scene has not moved at all for longer than a shot of
/// the story lasts. `None` when there is none.
fn stands(view: Option<[[f32; 3]; 2]>) -> bool {
    const LONG: Duration = Duration::from_secs(12);
    static SINCE: Mutex<Option<([[f32; 3]; 2], Instant)>> = Mutex::new(None);
    let mut since = SINCE.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(view) = view else {
        *since = None;
        return false;
    };
    let same = |old: &[[f32; 3]; 2]| apart(old[0], view[0]) < 0.02 && apart(old[1], view[1]) < 0.01;
    match &*since {
        Some((old, at)) if same(old) => at.elapsed() > LONG,
        _ => {
            *since = Some((view, Instant::now()));
            false
        }
    }
}

/// Whether people around there have a part in a scene. Looked up a few times a
/// second.
unsafe fn others_act(place: [f32; 3]) -> bool {
    const PEOPLE: usize = 3;
    const REACH: f32 = 30.0;
    const FRESH: Duration = Duration::from_millis(250);
    static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, is)) = last.filter(|l| l.0.elapsed() < FRESH) {
        return is;
    }
    let is = unsafe { everyone(PEOPLE) }
        .into_iter()
        .any(|(_, who)| unsafe {
            let there = crate::car::place_of(&matrix(who));
            apart(there, place) < REACH && has_handle(who) && {
                let who = handle(who);
                who[0] != 0 && in_scene(who)
            }
        });
    *last = Some((Instant::now(), is));
    is
}

/// The order the scripts name the three turns in.
const TURN_ORDER: u64 = 2;

/// Whether somebody has a part in a scene now.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn in_scene([a, b]: Handle) -> bool {
    // In any part of it, and whichever scene it is.
    const ANY_PART: u64 = 31;
    unsafe { call(IN_SCENE, &mut [a, b, ANY_PART, 0, 0]) & 0xFF != 0 }
}

// The engine accepts new cameras only during its script phase. Create
// there and return the ID to the ordinary frame step for use or disposal.
static OWN_END_CAMERAS: AtomicUsize = AtomicUsize::new(0);
enum PendingCamera {
    Ask(Instant),
    Ready(u32),
    Retry(Instant),
}
static PENDING_CAMERA: Mutex<Option<PendingCamera>> = Mutex::new(None);

pub fn camera_pending() -> bool {
    PENDING_CAMERA
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some()
}

unsafe extern "system" fn finish_cameras(mode: u32) {
    type End = unsafe extern "system" fn(u32);
    type Make = unsafe extern "system" fn(*mut u8, u32) -> u32;
    // Never wait for a mod lock on an engine worker.
    if let Ok(mut pending) = PENDING_CAMERA.try_lock()
        && let Some(PendingCamera::Ask(since)) = *pending
    {
        let base = BASE.load(Ordering::Acquire);
        unsafe {
            let on = ((base + CAMERAS_ON) as *const u8).read() == 1;
            let director = ((base + DIRECTOR) as *const *mut u8).read();
            let room = ((base + CAMERA_ROOM) as *const *const u32).read();
            let id = if on
                && since.elapsed() < Duration::from_millis(500)
                && !director.is_null()
                && !room.is_null()
                && room.add(4).read() < room.add(3).read()
            {
                game::<Make>(MAKE_CAMERA)(director, PLAIN_CAMERA)
            } else {
                0
            };
            *pending = Some(if id as i32 > 0 {
                PendingCamera::Ready(id)
            } else {
                PendingCamera::Retry(Instant::now())
            });
        }
    }
    let original = OWN_END_CAMERAS.load(Ordering::Acquire);
    unsafe { std::mem::transmute::<usize, End>(original)(mode) }
}

/// Our camera for the host's scenes, while there is one.
static CAMERA: Mutex<Option<(u32, Pictured)>> = Mutex::new(None);
/// Place, turn and width of a picture.
type Pictured = ([f32; 3], [f32; 3], f32);
/// Where the world was last asked for on its account.
static FOCUSED: Mutex<Option<[f32; 3]>> = Mutex::new(None);
/// Metres it moves before that is asked anew.
const FOCUS_MOVE: f32 = 5.0;
/// The plain camera of the scripts.
const PLAIN_CAMERA: u32 = 0x0192_86A9;
/// The file scripts load before they make one, when they name no other. The
/// guest's game runs no mission that would.
const USUAL_CAMERAS: u32 = 0x39DD_20A5;

/// Has the file for the host's scenes ready before the first one starts.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn ready_cameras() {
    const AGAIN: Duration = Duration::from_secs(2);
    static ASKED: Mutex<Option<Instant>> = Mutex::new(None);
    let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    if asked.is_some_and(|a| a.elapsed() < AGAIN) {
        return;
    }
    *asked = Some(Instant::now());
    let is = |at| unsafe { call(at, &mut [USUAL_CAMERAS.into()]) & 0xFF != 0 };
    let (there, coming) = (is(CAMERAS_THERE), is(CAMERAS_COMING));
    let ask = !there && !coming;
    if ask {
        unsafe { call(LOAD_CAMERAS, &mut [USUAL_CAMERAS.into()]) };
    }
    crate::film_log::file(there, ask);
}

/// What the game needs to make one, for the log when it does not.
///
/// # Safety
/// See `set_clock`.
unsafe fn camera_needs() -> crate::film_log::Needs {
    type Kind = unsafe extern "system" fn(u32, usize) -> usize;
    let base = BASE.load(Ordering::Acquire);
    unsafe {
        let room = ((base + CAMERA_ROOM) as *const *const u32).read();
        crate::film_log::Needs {
            on: ((base + CAMERAS_ON) as *const u8).read() == 1,
            file: call(CAMERAS_THERE, &mut [USUAL_CAMERAS.into()]) & 0xFF != 0,
            kind: game::<Kind>(CAMERA_KIND)(PLAIN_CAMERA, 0) != 0,
            full: room.is_null() || room.add(3).read() == room.add(4).read(),
        }
    }
}
/// Metres in one frame that are a cut.
const CAMERA_CUT: f32 = 1.0;

/// Whether the picture jumps from the one to the other: it does not move there.
pub fn is_cut(a: Pictured, b: Pictured) -> bool {
    use std::f32::consts::{PI, TAU};
    const TURN: f32 = 0.35;
    const WIDER: f32 = 1.25;
    let turn = |i: usize| ((b.1[i] - a.1[i] + PI).rem_euclid(TAU) - PI).abs();
    let wider = (a.2 / b.2).max(b.2 / a.2);
    apart(a.0, b.0) > CAMERA_CUT || (0..3).any(|i| turn(i) > TURN) || wider > WIDER
}

pub fn films() -> bool {
    CAMERA
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some()
}

/// Shows the picture from there, or gives it back to the game.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn film(shot: Option<([f32; 3], [f32; 3], f32)>) {
    type With = unsafe extern "system" fn(*mut u8, u32);
    let mut camera = CAMERA.lock().unwrap_or_else(PoisonError::into_inner);
    let bits = |v: f32| u64::from(v.to_bits());
    let director =
        || unsafe { ((BASE.load(Ordering::Acquire) + DIRECTOR) as *const *mut u8).read() };
    unsafe {
        let Some((place, turn, wide)) = shot else {
            crate::film_log::over();
            let pending = PENDING_CAMERA
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            if let Some(PendingCamera::Ready(id)) = pending {
                let _lock = ScriptLock::take();
                let director = director();
                if !director.is_null() {
                    game::<With>(DROP_CAMERA)(director, id);
                }
            }
            if let Some((id, _)) = camera.take() {
                crate::say("film: the friend's scene is over, our own camera again");
                call(SHOW_CAMERAS, &mut [0, 0, 0, 1, 0, 0]);
                call(NO_FOCUS, &mut [0]);
                *FOCUSED.lock().unwrap_or_else(PoisonError::into_inner) = None;
                let _lock = ScriptLock::take();
                let director = director();
                if !director.is_null() {
                    game::<With>(DROP_CAMERA)(director, id);
                }
            }
            return;
        };
        let known = *camera;
        if let Some((id, _)) = known {
            // How the last frame's wish came out, before the next one.
            let float = |v: u64| f32::from_bits(v as u32);
            let three = |b: [u64; 4]| [float(b[0]), float(b[0] >> 32), float(b[1])];
            let own = u64::from(id);
            let is = crate::film_log::Shown {
                active: call(CAMERA_ACTIVE, &mut [own]) & 0xFF != 0,
                on_screen: call(CAMERA_SHOWN, &mut [own]) & 0xFF != 0,
                own: call(GAME_CAM, &mut [0]) & 0xFF != 0,
            };
            let place = three(call_wide(FINAL_PLACE, &mut [0]));
            let turn = three(call_wide(FINAL_TURN, &mut [TURN_ORDER]));
            crate::film_log::shown(is, place, turn);
        }
        let id = match known {
            Some((id, _)) => id,
            None => {
                let mut pending = PENDING_CAMERA
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                let id = match *pending {
                    Some(PendingCamera::Ready(id)) => {
                        *pending = None;
                        id
                    }
                    Some(PendingCamera::Retry(at)) if at.elapsed() < Duration::from_millis(250) => {
                        return;
                    }
                    Some(PendingCamera::Ask(at)) if at.elapsed() < Duration::from_millis(500) => {
                        return;
                    }
                    _ => {
                        if waits_for_loading() {
                            return;
                        }
                        let _lock = ScriptLock::take();
                        let needs = camera_needs();
                        let available =
                            needs.file && needs.kind && !needs.full && !director().is_null();
                        if !available || pending.is_some() {
                            crate::film_log::refused(None, needs);
                        }
                        let now = Instant::now();
                        *pending = Some(if available {
                            PendingCamera::Ask(now)
                        } else {
                            PendingCamera::Retry(now)
                        });
                        return;
                    }
                };
                drop(pending);
                let _lock = ScriptLock::take();
                let director = director();
                if director.is_null() {
                    return;
                }
                game::<With>(USE_CAMERA)(director, id);
                id
            }
        };
        let cut = known.is_none_or(|k| is_cut(k.1, (place, turn, wide)));
        *camera = Some((id, (place, turn, wide)));
        crate::film_log::asked(place, turn);
        let own = u64::from(id);
        let pair = |v: [f32; 3]| [bits(v[0]) | bits(v[1]) << 32, bits(v[2])];
        let ([xy, z], [ab, c]) = (pair(place), pair(turn));
        // The world has to be there where it looks, however far from us.
        let mut focused = FOCUSED.lock().unwrap_or_else(PoisonError::into_inner);
        if focused.is_none_or(|f| apart(f, place) > FOCUS_MOVE) {
            call(FOCUS, &mut [xy, z, 0, 0]);
            *focused = Some(place);
        }
        call(CAMERA_PLACE, &mut [own, xy, z, cut.into()]);
        call(CAMERA_TURN, &mut [own, ab, c, TURN_ORDER, cut.into()]);
        call(CAMERA_WIDE, &mut [own, bits(wide)]);
        if known.is_none() {
            let [x, y, z] = place;
            crate::say(&format!(
                "film: asked our game for the friend's scene, from {x:.0} {y:.0} {z:.0}"
            ));
            call(SHOW_CAMERAS, &mut [1, 0, 0, 1, 0, 0]);
        }
    }
}

/// The things that have a part in a scene around here, the nearest first. A
/// script put them there, so they have a handle; the others must not get one.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn scene_things(place: [f32; 3]) -> Vec<Handle> {
    const THINGS: usize = 4;
    const REACH: f32 = 40.0;
    let mut near: Vec<_> = unsafe { everyone(THINGS) }
        .into_iter()
        .filter(|t| unsafe { visible(t.1) })
        .map(|t| {
            let there = crate::car::place_of(&unsafe { matrix(t.1) });
            (apart(there, place), t.1)
        })
        .filter(|t| t.0 < REACH && unsafe { has_handle(t.1) })
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let story = unsafe { hook_scenes::picture() } == hook_scenes::Picture::Story;
    near.into_iter()
        .filter(|t| story && unsafe { moves(t.1) } || unsafe { in_scene(handle(t.1)) })
        .map(|t| unsafe { handle(t.1) })
        .filter(|h| h[0] != 0)
        .take(crate::wire::MOST_THINGS)
        .collect()
}

/// Whether a thing in a scene has moved in the last seconds: then the scene
/// moves it, also when the game does not count it as a part of one.
unsafe fn moves(thing: *const u8) -> bool {
    const RESTS: Duration = Duration::from_secs(5);
    const FORGET: Duration = Duration::from_secs(30);
    struct Was {
        at: Matrix,
        looked: Instant,
        moved: Option<Instant>,
    }
    static WAS: Mutex<Option<std::collections::HashMap<u32, Was>>> = Mutex::new(None);
    let id = unsafe { thing.add(0x9C).cast::<u32>().read() };
    let at = unsafe { matrix(thing) };
    let now = Instant::now();
    let mut was = WAS.lock().unwrap_or_else(PoisonError::into_inner);
    let was = was.get_or_insert_default();
    was.retain(|_, w| w.looked.elapsed() < FORGET);
    let one = was.entry(id).or_insert(Was {
        at,
        looked: now,
        moved: None,
    });
    let far =
        |a: &Matrix, b: &Matrix| (0..4).any(|r| (0..3).any(|i| (a[r][i] - b[r][i]).abs() > 0.004));
    if far(&one.at, &at) {
        (one.at, one.moved) = (at, Some(now));
    }
    one.looked = now;
    one.moved.is_some_and(|m| m.elapsed() < RESTS)
}

/// What scripts did with doors, the newest last: the script, a number that
/// counts up, and the order.
static DOOR_ORDERS: Mutex<Vec<(u32, u32, Order)>> = Mutex::new(Vec::new());
static DOOR_NUMBER: AtomicU32 = AtomicU32::new(1);
/// Orders of all scripts that are kept, since one may say only later that it
/// is a mission.
const MOST_ORDERS: usize = 1_000;
static OWN_ORDERING: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];

/// In place of the script functions for doors, in the order of `fights`.
unsafe extern "system" fn ordering<const WHICH: usize>(asked: *mut Call) {
    type Own = unsafe extern "system" fn(*mut Call);
    // SAFETY: the game's scripts fill it in, as for the function itself.
    unsafe {
        if !BY_MOD.get() && (*asked).kind >= 0 {
            let args = (*asked).args;
            let mut with = [0; 4];
            for (i, w) in with.iter_mut().enumerate().take([3, 4, 1, 1][WHICH]) {
                *w = args.add(1 + i).read() as u32;
            }
            let order = Order {
                door: args.read(),
                what: WHICH as u8,
                with,
            };
            if order.is_good() {
                let thread = this_thread();
                let mut all = DOOR_ORDERS.lock().unwrap_or_else(PoisonError::into_inner);
                // The same again and again, as some do every frame, is no news.
                let same = |o: &Order| (o.door, o.what) == (order.door, order.what);
                let last = all.iter().rfind(|o| same(&o.2));
                if last.is_none_or(|o| (o.0, o.2) != (thread, order)) {
                    all.retain(|o| o.0 != thread || !order.replaces(&o.2));
                    if all.len() >= MOST_ORDERS {
                        all.remove(0);
                    }
                    let number = DOOR_NUMBER.fetch_add(1, Ordering::Relaxed);
                    all.push((thread, number, order));
                }
            }
        }
        let own = OWN_ORDERING[WHICH].load(Ordering::Acquire);
        std::mem::transmute::<usize, Own>(own)(asked);
    }
}

/// A conversation that is here, and the bodies in it by their roles.
pub struct Spoken {
    pub now: crate::talk::Running,
    pub cast: Vec<(u32, *const u8)>,
}

/// `then` with every conversation there is now.
///
/// # Safety
/// See `set_clock`.
unsafe fn each_talk<T>(mut then: impl FnMut(*mut u8) -> Option<T>) -> Vec<T> {
    const MOST_TALKS: usize = 36;
    unsafe {
        let _lock = ScriptLock::take();
        let all = ((BASE.load(Ordering::Acquire) + TALKS) as *const *const u8).read();
        if all.is_null() {
            return Vec::new();
        }
        let count = all.add(TALK_COUNT).cast::<i32>().read();
        let count = usize::try_from(count).unwrap_or(0).min(MOST_TALKS);
        let list = all.add(TALK_LIST).cast::<*mut u8>();
        let talks = (0..count).map(|i| list.add(i).read());
        talks
            .filter(|t| !t.is_null())
            .filter_map(&mut then)
            .collect()
    }
}

/// # Safety
/// See `set_clock`.
pub unsafe fn talks() -> Vec<Spoken> {
    let read = |talk: *mut u8| unsafe {
        let line = talk.add(TALK_LINE).cast::<u32>().read();
        let now = crate::talk::Running {
            id: talk.add(TALK_ID).cast::<u32>().read(),
            state: talk.add(TALK_STATE).cast::<i32>().read(),
            line: u16::try_from(line).unwrap_or(0),
        };
        let first = talk.add(TALK_CAST).cast::<*const u8>().read();
        let count = talk.add(TALK_CAST_COUNT).cast::<u16>().read();
        let count = usize::from(count).min(crate::talk::MOST_CAST);
        let cast = (0..if first.is_null() { 0 } else { count }).filter_map(|i| {
            let one = first.add(i * CAST_SIZE);
            let who = cast_person(one.add(CAST_WHO).cast::<u32>().read())?;
            Some((one.add(CAST_ROLE).cast::<u32>().read(), who))
        });
        Some(Spoken {
            now,
            cast: cast.collect(),
        })
    };
    unsafe { each_talk(read) }
}

/// The body with this number in a cast, `None` when there is none any more.
unsafe fn cast_person(number: u32) -> Option<*const u8> {
    const PLACE: u32 = 0x1_FFFF;
    const TIMES: u32 = 0x7FE_0000;
    unsafe {
        let list = ((BASE.load(Ordering::Acquire) + PERSONS) as *const *const u8).read();
        if number == PLACE || list.is_null() {
            return None;
        }
        let first = list.cast::<*const u8>().read();
        let [size, count] = list.add(8).cast::<[u32; 2]>().read();
        let marks = list.add(0x28).cast::<*const u32>().read();
        let mask = list.add(0x30).cast::<u32>().read();
        let at = number & PLACE;
        if first.is_null() || marks.is_null() || at >= count {
            return None;
        }
        let mark = marks.add(at as usize).read();
        let there = !mark & mask == 0 && mark & TIMES == number & !PLACE;
        there.then(|| first.add(at as usize * size as usize))
    }
}

/// Has the game make a conversation with these people in it.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn make_talk(id: u32, cast: &[(u32, Handle)]) -> bool {
    unsafe {
        if call(TALK_MAKE, &mut [id.into()]) & 0xFF == 0 {
            return false;
        }
        for (role, [a, b]) in cast {
            call(TALK_ROLE, &mut [id.into(), *a, *b, (*role).into()]);
        }
    }
    true
}

/// # Safety
/// See `set_clock`.
pub unsafe fn run_talk(id: u32) {
    unsafe { call(TALK_RUN, &mut [id.into()]) };
}

/// # Safety
/// See `set_clock`.
pub unsafe fn end_talk(id: u32) {
    unsafe { call(TALK_END, &mut [id.into(), 0, 0]) };
}

/// # Safety
/// See `set_clock`.
pub unsafe fn go_in_talk(id: u32, line: u16) {
    type Go = unsafe extern "system" fn(*mut u8, u32);
    unsafe {
        each_talk(|talk| {
            let this = talk.add(TALK_ID).cast::<u32>().read() == id;
            this.then(|| game::<Go>(TALK_GO)(talk, line.into()))
        });
    }
}

static OWN_MAPPING: [AtomicUsize; 9] = [const { AtomicUsize::new(0) }; 9];
/// What the scripts of this game changed about the map since it started, the
/// newest last; and what the host said, which goes before what they want here.
static MAP_CHANGES: Mutex<Vec<(u32, map::Change)>> = Mutex::new(Vec::new());
static MAP_NUMBER: AtomicU32 = AtomicU32::new(1);
static HOST_MAP: Mutex<Vec<map::Change>> = Mutex::new(Vec::new());

/// In place of the script functions of `MAP`.
unsafe extern "system" fn mapping<const WHICH: usize>(asked: *mut Call) {
    type Own = unsafe extern "system" fn(*mut Call);
    // SAFETY: the game's scripts fill it in, as for the function itself.
    unsafe {
        if !BY_MOD.get()
            && (*asked).kind >= 0
            && let Some(change) = map_change(WHICH as u8, (*asked).args)
        {
            let host = HOST_MAP.lock().unwrap_or_else(PoisonError::into_inner);
            let said = host.iter().find(|c| change.replaces(c));
            if said.is_some_and(|c| c.is_on() != change.is_on()) {
                return;
            }
            drop(host);
            let mut all = MAP_CHANGES.lock().unwrap_or_else(PoisonError::into_inner);
            // The same again and again is no news.
            if !all.iter().any(|c| c.1 == change) {
                all.retain(|c| !change.replaces(&c.1));
                if all.len() >= crate::map::MOST {
                    all.remove(0);
                }
                all.push((MAP_NUMBER.fetch_add(1, Ordering::Relaxed), change));
            }
        }
        let own = OWN_MAPPING[WHICH].load(Ordering::Acquire);
        std::mem::transmute::<usize, Own>(own)(asked);
    }
}

unsafe fn map_change(what: u8, args: *const u64) -> Option<map::Change> {
    let arg = |i: usize| unsafe { args.add(i).read() };
    let float = |v: u64| f32::from_bits(v as u32);
    let yes = |i: usize| arg(i) as u32 != 0;
    let mut change = map::Change {
        what,
        a: arg(0),
        b: 0,
        place: [0.0; 3],
        round: 0.0,
        flags: [false; 2],
    };
    match what {
        map::PIECE | map::NO_PIECE => {}
        map::SET | map::NO_SET => {
            (change.place, change.b) = unsafe { building(arg(0) as u32) }?;
            change.a = arg(1) & 0xFFFF_FFFF;
            change.flags = match what {
                map::SET => [yes(2), yes(3)],
                _ => [yes(2), false],
            };
        }
        _ => {
            change.place = [float(arg(0)), float(arg(0) >> 32), float(arg(1))];
            change.round = float(arg(2));
            change.a = arg(3);
            change.flags = match what {
                map::HIDE => [yes(4), yes(5)],
                map::SWAP | map::NO_SWAP => {
                    change.b = arg(4);
                    [yes(5), false]
                }
                _ => [yes(4), false],
            };
        }
    }
    change.is_good().then_some(change)
}

/// Where a building is and what it is called, `None` if it is not there.
unsafe fn building(number: u32) -> Option<([f32; 3], u64)> {
    type Read = unsafe extern "system" fn(u32, *mut Aligned, *mut u64);
    #[repr(align(16))]
    struct Aligned([f32; 4]);
    let (mut place, mut name) = (Aligned([0.0; 4]), 0);
    unsafe {
        let _lock = ScriptLock::take();
        game::<Read>(BUILDING)(number, &mut place, &mut name);
    }
    let [x, y, z, _] = place.0;
    (name != 0).then_some(([x, y, z], name))
}

/// What was changed about the map here, with numbers that count up.
pub fn map_changes() -> Vec<(u32, map::Change)> {
    let all = MAP_CHANGES.lock().unwrap_or_else(PoisonError::into_inner);
    all.clone()
}

/// Nobody else has a say in the map any more.
pub fn free_map() {
    let mut host = HOST_MAP.lock().unwrap_or_else(PoisonError::into_inner);
    host.clear();
}

/// Changes the map as the host's scripts did. False if the building is not
/// there yet.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn change_map(change: &map::Change) -> bool {
    let map::Change {
        what,
        a,
        b,
        place: [x, y, z],
        round,
        flags,
    } = *change;
    let xy = u64::from(x.to_bits()) | u64::from(y.to_bits()) << 32;
    let (z, round) = (u64::from(z.to_bits()), u64::from(round.to_bits()));
    let [f, g] = flags.map(u64::from);
    let args: &mut [u64] = match what {
        map::PIECE | map::NO_PIECE => &mut [a],
        map::SET | map::NO_SET => unsafe {
            let number = call(BUILDING_AT, &mut [xy, z, b]) as u32;
            let same = |(there, name)| name == b && apart(there, change.place) < 1.0;
            if number == 0 || !building(number).is_some_and(same) {
                return false;
            }
            &mut [number.into(), a, f, g]
        },
        map::HIDE => &mut [xy, z, round, a, f, g],
        map::SWAP | map::NO_SWAP => &mut [xy, z, round, a, b, f],
        _ => &mut [xy, z, round, a, f],
    };
    let mut host = HOST_MAP.lock().unwrap_or_else(PoisonError::into_inner);
    host.retain(|c| !change.replaces(c));
    if host.len() < crate::map::MOST {
        host.push(*change);
    }
    drop(host);
    unsafe { call(MAP[usize::from(what.min(8))], args) };
    true
}

static OWN_MUSIC: AtomicUsize = AtomicUsize::new(0);
static MUSICS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
/// The last one, and the script that asked for it.
static LAST_MUSIC: Mutex<Option<(u32, u32)>> = Mutex::new(None);
/// Nobody took them for so long that they are of no use.
const MOST_MUSICS: usize = 32;

unsafe extern "system" fn music(asked: *mut Call) {
    type Own = unsafe extern "system" fn(*mut Call);
    // SAFETY: the game's scripts fill it in, as for the function itself.
    unsafe {
        if !BY_MOD.get() && (*asked).kind >= 0 {
            let which = (*asked).args.read() as u32;
            let thread = this_thread();
            // Not the music of shops and the like: each game has its own.
            if missions().iter().any(|m| m.thread == thread) {
                *LAST_MUSIC.lock().unwrap_or_else(PoisonError::into_inner) = Some((thread, which));
                let mut all = MUSICS.lock().unwrap_or_else(PoisonError::into_inner);
                if all.len() < MOST_MUSICS && all.last() != Some(&which) {
                    all.push(which);
                }
            }
        }
        let own = OWN_MUSIC.load(Ordering::Acquire);
        std::mem::transmute::<usize, Own>(own)(asked);
    }
}

static OWN_STATUS: AtomicUsize = AtomicUsize::new(0);

unsafe extern "system" fn status(asked: *mut Call) {
    type Own = unsafe extern "system" fn(*mut Call);
    // SAFETY: the game's scripts fill it in, as for the function itself.
    unsafe {
        if (*asked).kind >= 0 {
            let [who, word] = [0, 1].map(|i| (*asked).args.add(i).read() as u32);
            crate::bars::status_is(who, word);
        }
        let own = OWN_STATUS.load(Ordering::Acquire);
        std::mem::transmute::<usize, Own>(own)(asked);
    }
}

/// What the missions wanted of the music since the last time.
pub fn take_music() -> Vec<u32> {
    std::mem::take(&mut *MUSICS.lock().unwrap_or_else(PoisonError::into_inner))
}

/// What a mission wanted last, as long as it runs.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn music_now() -> Option<u32> {
    let last = *LAST_MUSIC.lock().unwrap_or_else(PoisonError::into_inner);
    let (thread, which) = last?;
    unsafe { mission_runs() };
    missions()
        .iter()
        .any(|m| m.thread == thread)
        .then_some(which)
}

/// # Safety
/// See `set_clock`.
pub unsafe fn play_music(which: u32) {
    unsafe { call(MUSIC, &mut [which.into()]) };
}

/// What the missions and events that run want of doors.
pub fn door_orders() -> Vec<(u32, Order)> {
    let runs: Vec<u32> = missions().iter().map(|m| m.thread).collect();
    let all = DOOR_ORDERS.lock().unwrap_or_else(PoisonError::into_inner);
    let ours = all.iter().filter(|o| runs.contains(&o.0));
    let mut ours: Vec<_> = ours.map(|o| (o.1, o.2)).collect();
    let old = ours.len().saturating_sub(MOST_DOORS);
    ours.drain(..old);
    ours
}

/// Whether the game has this door now.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn door_there(door: u64) -> bool {
    unsafe {
        let _lock = ScriptLock::take();
        !game::<unsafe extern "system" fn(u64) -> *const u8>(DOOR_BY)(door).is_null()
    }
}

/// How far each of these doors is open, -1 to 1. Nothing for one that the game
/// does not have now.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn doors_open(doors: &[u64]) -> Vec<Option<f32>> {
    if doors.is_empty() {
        return Vec::new();
    }
    let _lock = unsafe { ScriptLock::take() };
    let open = |door: &u64| unsafe {
        let known = game::<unsafe extern "system" fn(u64) -> *const u8>(DOOR_BY)(*door);
        (!known.is_null())
            .then(|| half_float(known.add(0xE4).cast::<u16>().read()))
            .filter(|open| open.abs() <= 1.0)
    };
    doors.iter().map(open).collect()
}

/// The doors that are near, and where each hangs.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn doors_near(place: [f32; 3], reach: f32) -> Vec<(u64, [f32; 3])> {
    const THINGS: usize = 4;
    let things = unsafe { everyone(THINGS) };
    let _lock = unsafe { ScriptLock::take() };
    let door = |thing: *const u8| unsafe {
        let there = crate::car::place_of(&matrix(thing));
        let off = [0, 1, 2].map(|i| there[i] - place[i]);
        let far = off.iter().map(|v| v * v).sum::<f32>();
        if far.is_nan() || far > reach * reach {
            return None;
        }
        let number = thing.add(0x9C).cast::<u32>().read();
        let part = game::<unsafe extern "system" fn(u32) -> *const u8>(DOOR_PART)(number);
        if part.is_null() {
            return None;
        }
        let known = part.add(0x40).cast::<*const u8>().read();
        if known.is_null() {
            return None;
        }
        let key = known.add(0x10).cast::<u64>().read();
        // Only one that both games can find by its key.
        let found = game::<unsafe extern "system" fn(u64) -> *const u8>(DOOR_BY)(key);
        let open = half_float(known.add(0xE4).cast::<u16>().read());
        (key != 0 && found == known && open.abs() <= 1.0).then_some((key, there))
    };
    things.into_iter().filter_map(|t| door(t.1)).collect()
}

/// A thing of the world.
#[derive(Clone, Copy, Debug)]
pub struct Loose {
    pub id: u32,
    pub at: *const u8,
    pub matrix: Matrix,
    /// The parts that are off, one bit each.
    pub off: u64,
    /// The parts that still hang on it but are damaged.
    pub worn: u64,
    /// The physics have it. Nothing without a body stands or falls.
    pub solid: bool,
    /// It stands on its base and falls only when that gives way.
    pub rooted: bool,
    /// It moves by itself now.
    pub active: bool,
    /// It came off something.
    pub piece: bool,
}

/// # Safety
/// See `everyone`.
pub unsafe fn loose_things(place: [f32; 3], reach: f32) -> Vec<Loose> {
    const THINGS: usize = 4;
    let things = unsafe { everyone(THINGS) };
    let near = things.into_iter().filter_map(|(id, at)| unsafe {
        let matrix = matrix(at);
        (apart(crate::car::place_of(&matrix), place) < reach).then(|| Loose {
            id,
            at,
            matrix,
            off: parts_off(at).unwrap_or(0),
            worn: parts_worn(at),
            solid: body_of(at).is_some(),
            rooted: rooted(at),
            active: body_of(at).is_some_and(|b| b.add(BODY_STATE).read() == MOVES),
            piece: at.add(0xB0).cast::<u32>().read() & CAME_OFF != 0,
        })
    });
    near.collect()
}

/// Weapons that nobody has and no script uses, within `reach` of a place.
///
/// # Safety
/// See `everyone`.
pub unsafe fn loose_guns(place: [f32; 3], reach: f32) -> Vec<*const u8> {
    unsafe { loose_items(place, reach) }
        .into_iter()
        .filter(|(_, at)| unsafe { !has_handle(*at) })
        .map(|(_, at)| at)
        .collect()
}

/// Everything somebody can take as an item, weapons and drinks alike, that is
/// in nobody's hand. With their numbers.
///
/// # Safety
/// See `everyone`.
pub unsafe fn loose_items(place: [f32; 3], reach: f32) -> Vec<(u32, *const u8)> {
    const THINGS: usize = 4;
    type Find = unsafe extern "system" fn(u32) -> *const u8;
    let mut near = unsafe { everyone(THINGS) };
    near.retain(|(_, at)| unsafe {
        apart(crate::car::place_of(&matrix(*at)), place) < reach && visible(*at) && {
            let _lock = ScriptLock::take();
            let number = at.add(0x9C).cast::<u32>().read();
            [WEAPON, PICKUP_PART]
                .iter()
                .any(|part| !game::<Find>(*part)(number).is_null())
                && game::<Find>(FASTENED)(number).is_null()
        }
    });
    near
}

/// What the game says when somebody wants to take a thing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Take {
    /// It is nothing to pick up, only looks like it.
    Never,
    Yes,
    /// Not this person now, by the game's reason: their hands are full, they
    /// sit in a car. The thing itself is free.
    NotNow(u32),
    /// Nobody may, by the game's reason: a script blocks it, or it is held.
    Blocked(u32),
}

/// # Safety
/// Both are of this frame. See `set_clock`.
pub unsafe fn may_take(thing: *const u8, person: *const u8) -> Take {
    type Find = unsafe extern "system" fn(u32) -> *const u8;
    type Ask = unsafe extern "system" fn(*const u8, *const u8, u64, *mut u32, u64, u64) -> u8;
    /// Those that have to do with the thing, not with who asks.
    const THINGS: [u32; 10] = [6, 0xA, 0x15, 0x16, 0x21, 0x22, 0x26, 0x2D, 0x2E, 0x35];
    const KIND: usize = 0x18;
    unsafe {
        let _lock = ScriptLock::take();
        let part = game::<Find>(PICKUP_PART)(number_of(thing));
        if part.is_null() || part.add(KIND).cast::<*const u8>().read().is_null() {
            return Take::Never;
        }
        let mut whys = [u32::MAX; 2];
        for (how, why) in [7, 1].into_iter().zip(&mut whys) {
            if game::<Ask>(MAY_TAKE)(part, person, how, why, 0, 0) != 0 {
                return Take::Yes;
            }
        }
        let free = |why: &&u32| **why != u32::MAX && !THINGS.contains(*why);
        match whys.iter().find(free) {
            Some(why) => Take::NotNow(*why),
            None => Take::Blocked(whys[0]),
        }
    }
}

/// They have it now, as if they had bent down for it: what counts who took
/// what, like a mission, hears of it. False when the game does not let them.
///
/// # Safety
/// Both are of this frame. See `set_clock`.
pub unsafe fn take_it(thing: *const u8, person: *const u8) -> bool {
    type TakeIt = unsafe extern "system" fn(*const u8, *const u8, u8, u16, u8) -> u8;
    unsafe {
        let _lock = ScriptLock::take();
        game::<TakeIt>(TAKE_IT)(thing, person, 0, 0, 0) != 0
    }
}

/// They drive this car wherever the street goes, as people of the street do.
///
/// # Safety
/// A living person in a living car. See `set_clock`.
pub(crate) unsafe fn drive_on([a, b]: Handle, [c, d]: Handle, speed: f32) {
    /// As the scripts have it for somebody who just drives.
    const STYLE: u64 = 0x10_4083;
    let speed = speed.to_bits().into();
    unsafe { call(DRIVE_WANDER, &mut [a, b, c, d, speed, STYLE, 0]) };
}

/// Which bone has this name, -1 for none.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn bone_index([a, b]: Handle, name: u32) -> i32 {
    unsafe { call(BONE_BY_NAME, &mut [a, b, name.into()]) as i32 }
}

/// The reason in `may_take` when `keep_from_us` is on.
pub const NOT_US: u32 = 0x26;

/// What this person eats, drinks or looks at just now, `[0; 2]` for nothing.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn uses([a, b]: Handle) -> Handle {
    let used = unsafe { call_wide(ITEM_IN_USE, &mut [a, b, 0]) };
    [used[0], used[1]]
}

/// What is left in it, for the kinds the game counts that of.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn left_in(of: Handle) -> Option<u16> {
    /// The second bit says that it has loads at all.
    const COUNTS: usize = 0x11CB;
    unsafe {
        let gun = as_gun(of)?;
        let thing = object(of);
        let _lock = ScriptLock::take();
        let weapon = game::<unsafe extern "system" fn(u32) -> *const u8>(WEAPON)(number_of(thing));
        let counts = !weapon.is_null() && weapon.add(COUNTS).read() & 2 != 0;
        counts.then_some(gun.loaded)
    }
}

/// Our player cannot pick it up while the friend has it.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn keep_from_us([a, b]: Handle, on: bool) {
    unsafe { call(KEEP_FROM, &mut [a, b, on.into()]) };
}

/// A thing with a mark on the map is what somebody has to get for a mission.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn has_mark([a, b]: Handle) -> bool {
    unsafe { call(MARK_OF, &mut [a, b, 0]) as u32 != 0 }
}

/// In the first of `Gun::parts`: it is no weapon but another thing to pick up,
/// and `kind` is which.
const PICKUP: u32 = 0x5049_434B;

/// Whether this is such a thing, and no weapon.
pub fn is_pickup(item: &Gun) -> bool {
    item.parts[0] == PICKUP
}

/// What it takes to make the same item again, weapon or not. `None` for what
/// is no item.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn as_item(of: Handle) -> Option<Gun> {
    type Find = unsafe extern "system" fn(u32) -> *const u8;
    if let Some(gun) = unsafe { as_gun(of) } {
        return Some(gun);
    }
    unsafe {
        let thing = object(of);
        if thing.is_null() {
            return None;
        }
        let _lock = ScriptLock::take();
        let part = game::<Find>(PICKUP_PART)(number_of(thing));
        if part.is_null() {
            return None;
        }
        let kind = part.add(0x18).cast::<*const u8>().read();
        if kind.is_null() {
            return None;
        }
        let mut item = Gun {
            kind: kind.add(8).cast::<u32>().read(),
            ..Gun::default()
        };
        let many = part.add(0x34).cast::<i32>().read();
        (item.parts[0], item.loaded) = (PICKUP, many.clamp(0, i32::from(u16::MAX)) as u16);
        item.parts[1] = many as u32;
        (item.kind != 0).then_some(item)
    }
}

/// Has the game put the same item there. It comes with `made_guns`.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn order_item(id: u32, place: [f32; 3], item: &Gun) -> Option<bool> {
    /// As the scripts have it for one that is there once and does not come back.
    const ONCE: u64 = 0x0220_0080;
    if item.parts[0] != PICKUP {
        return Some(unsafe { order_gun(id, place, item, true) });
    }
    let [x, y, z] = place.map(|v| u64::from(v.to_bits()));
    // As it was there; what has none of its own gets what its kind has.
    let many = match item.parts[1] as i32 {
        many @ 1.. => many as u64,
        _ => u64::from(u32::MAX),
    };
    let mut args = [0; 12];
    args[..6].copy_from_slice(&[item.kind.into(), x | y << 32, z, ONCE, many, 1]);
    unsafe {
        // Without this the game makes half of one and then crashes.
        let made = {
            let _lock = ScriptLock::take();
            if !has_script_resources() {
                return None;
            }
            call_wide(CREATE_PICKUP, &mut args)
        };
        if made[0] == 0 {
            return Some(false);
        }
        let thing = call_wide(PICKUP_OBJECT, &mut [made[0], made[1]]);
        if thing[0] == 0 {
            return Some(false);
        }
        MADE_GUNS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((id, [thing[0], thing[1]]));
    }
    Some(true)
}

/// Such a thing goes where something else has it.
///
/// # Safety
/// `thing` is a living thing of this frame. See `set_clock`.
pub unsafe fn is_held_or_door(thing: *const u8) -> bool {
    unsafe {
        let _lock = ScriptLock::take();
        let number = thing.add(0x9C).cast::<u32>().read();
        [FASTENED, DOOR_PART]
            .iter()
            .any(|of| !game::<unsafe extern "system" fn(u32) -> *const u8>(*of)(number).is_null())
    }
}

/// The body of a car as the physics has it, and which groups of its parts are
/// gone. The first one is the car itself and never counts.
unsafe fn body_and_gone(car: *const u8) -> Option<(*const u8, crate::shed::Off)> {
    unsafe {
        let pointer = |at: *const u8, off: usize| {
            let to = at.add(off).cast::<*const u8>().read_unaligned();
            (!to.is_null()).then_some(to)
        };
        let body = game::<unsafe extern "system" fn(*const u8) -> *const u8>(CAR_BODY)(car);
        let kind = pointer(Some(body).filter(|b| !b.is_null())?, 0x1A8)?;
        let many = kind.add(0x34).cast::<i16>().read();
        let many = many.clamp(0, crate::shed::MOST_GROUPS.into()) as u8;
        let groups = pointer(kind, 0x20)?;
        let left = pointer(body, 0x170).and_then(|moving| pointer(moving, 0x180));
        // Nothing ever came off.
        let Some(left) = left.map(|l| l.cast::<i16>()) else {
            return Some((body, Default::default()));
        };
        let off = (0..many).filter(|g| {
            let g = usize::from(*g);
            let hangs = groups.add(g * 0x70 + 0x16).cast::<i16>().read() != -1;
            hangs && left.add(g).read() == -1
        });
        Some((body, off.collect()))
    }
}

/// Where the game keeps the parts of a car, and which groups of them are gone.
///
/// # Safety
/// `car` is a car of this frame. See `set_clock`.
pub unsafe fn parts_gone(car: *const u8) -> Option<(usize, crate::shed::Off)> {
    unsafe {
        let _lock = ScriptLock::take();
        body_and_gone(car).map(|(body, off)| (body as usize, off))
    }
}

/// # Safety
/// See `parts_gone`.
pub unsafe fn mend(car: *const u8) {
    unsafe {
        let [a, b] = handle(car);
        call(REPAIR, &mut [a, b]);
    }
}

/// `GROUP_FALLS`.
type GroupFalls = unsafe extern "system" fn(
    *const u8,
    u32,
    u64,
    u32,
    *const [u64; 4],
    u32,
    u32,
    *const [u64; 4],
    u32,
) -> *const u8;

/// Takes groups of parts off a car, so that they fall or are just gone. Wheels
/// come off with the next step of the physics.
///
/// # Safety
/// See `parts_gone`.
pub unsafe fn shed(car: *const u8, which: &crate::shed::Off, fall: bool) {
    type Of = unsafe extern "system" fn(u32) -> *const u8;
    /// No push and no speed; the game reads it only from such a place.
    #[repr(align(32))]
    struct Still([u64; 4]);
    let still = Still([0; 4]);
    unsafe {
        let [a, b] = handle(car);
        for door in doors_of(car, which) {
            call(DOOR_OFF, &mut [a, b, door.into(), (!fall).into()]);
        }
        let _lock = ScriptLock::take();
        let id = car.add(0x9C).cast::<u32>().read();
        let mut wheels = crate::shed::Off::new();
        let holder = game::<Of>(CAR_WHEELS)(id);
        let harm = game::<Of>(CAR_HARM)(id);
        if !holder.is_null() {
            let many = holder.add(0x94).cast::<i32>().read().clamp(0, 32) as u32;
            let all = holder.add(0x98).cast::<*const *const u8>().read();
            for i in 0..many {
                let wheel = all.add(i as usize).read();
                if wheel.is_null() {
                    continue;
                }
                let Ok(group) = u8::try_from(wheel.add(0x11AE).cast::<i16>().read()) else {
                    continue;
                };
                wheels.insert(group);
                if which.contains(&group) && !harm.is_null() {
                    type Wheel =
                        unsafe extern "system" fn(*const u8, u32, f32, u8, u32, *const [u64; 4]);
                    let chance = if fall { 1.0 } else { 0.0 };
                    game::<Wheel>(WHEEL_OFF)(harm, i, chance, 0, 1, &still.0);
                }
            }
        }
        // What hangs on a group goes with it, and has a higher number.
        for group in which.difference(&wheels) {
            let is_on = || body_and_gone(car).filter(|(_, off)| !off.contains(group));
            if fall {
                // The physics go through the parts of the car on other threads.
                let _parts = PhysicsLock::take(PARTS_LOCK);
                if let Some((body, _)) = is_on() {
                    let all = 0xFFFF_FFFF_0000_0000;
                    let group = (*group).into();
                    game::<GroupFalls>(GROUP_FALLS)(
                        body, group, all, 0, &still.0, 0, 0, &still.0, 0,
                    );
                }
            }
            // The game's own way when there is no room for one more piece. It
            // takes the lock itself.
            if let Some((body, _)) = is_on() {
                type Gone = unsafe extern "system" fn(*const u8, u32, u8);
                game::<Gone>(GROUP_GONE)(body, (*group).into(), 1);
            }
        }
    }
}

/// The bones of the four side doors of a car.
///
/// # Safety
/// `car` is a car of this frame. See `set_clock`.
pub unsafe fn door_bones(car: *const u8) -> Vec<usize> {
    type Of = unsafe extern "system" fn(u32) -> *const u8;
    unsafe {
        let _lock = ScriptLock::take();
        let doors = game::<Of>(CAR_DOORS)(car.add(0x9C).cast::<u32>().read());
        if doors.is_null() {
            return Vec::new();
        }
        let many = doors.add(0x24).cast::<i32>().read().clamp(0, 32) as usize;
        let first = doors.add(0x30).cast::<*const u8>().read();
        if first.is_null() {
            return Vec::new();
        }
        (0..many)
            .map(|i| first.add(i * 0xC0))
            .filter(|door| door.add(0x60).cast::<u32>().read() < 4)
            .filter_map(|door| {
                let about = door.add(8).cast::<*const u8>().read();
                (!about.is_null()).then(|| about.add(0x30).cast::<i32>().read())
            })
            .filter_map(|bone| usize::try_from(bone).ok())
            .collect()
    }
}

/// Swings the door of a seat open or shut, `at_once` without being seen to.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn swing_door([a, b]: Handle, seat: i8, open: bool, at_once: bool) {
    let Ok(door) = u64::try_from(i64::from(seat) + 1) else {
        return;
    };
    unsafe {
        match open {
            true => call(DOOR_SWING, &mut [a, b, door, 0, at_once.into()]),
            false => call(DOOR_CLOSE, &mut [a, b, door, at_once.into()]),
        };
    }
}

/// The doors of a car, by the number scripts have for them, that belong to one
/// of these groups.
unsafe fn doors_of(car: *const u8, which: &crate::shed::Off) -> Vec<u32> {
    type Of = unsafe extern "system" fn(u32) -> *const u8;
    unsafe {
        let _lock = ScriptLock::take();
        let doors = game::<Of>(CAR_DOORS)(car.add(0x9C).cast::<u32>().read());
        let Some((body, _)) = body_and_gone(car).filter(|_| !doors.is_null()) else {
            return Vec::new();
        };
        let many = doors.add(0x24).cast::<i32>().read().clamp(0, 32) as usize;
        let first = doors.add(0x30).cast::<*const u8>().read();
        let mut out = Vec::new();
        for door in (0..many).map(|i| first.add(i * 0xC0)) {
            let about = door.add(8).cast::<*const u8>().read();
            if about.is_null() {
                continue;
            }
            let bone = about.add(0x30).cast::<i32>().read();
            let group =
                game::<unsafe extern "system" fn(*const u8, i32) -> i16>(GROUP_OF)(body, bone);
            if u8::try_from(group).is_ok_and(|g| which.contains(&g)) {
                out.push(door.add(0x60).cast::<u32>().read());
            }
        }
        out
    }
}

/// What a thing is for the game's physics: whether it moves (1), could (2) or
/// can't (3), and for one that can break apart its kind and more.
const BODY_STATE: usize = 0x156;
const MOVES: u8 = 1;
const COULD_MOVE: u8 = 2;
const BODY_KIND: usize = 0x1A8;
/// Bits at +0xB0 of a thing: it can break apart, it came off something.
const IN_PARTS: u32 = 0x10;
const CAME_OFF: u32 = 2;

unsafe fn body_of(thing: *const u8) -> Option<*const u8> {
    let body = unsafe { thing.add(0x38).cast::<*const u8>().read() };
    (!body.is_null()).then_some(body)
}

/// Neither pushes nor hits move it: the physics leave out what is so.
unsafe fn fixed(body: *const u8) -> bool {
    unsafe { body.add(0x1A).read() & 0x20 != 0 && body.add(0x1C).read() & 8 == 0 }
}

/// The game's own question at `0x4ED86D0`: whether its base still holds it, and
/// how much that takes (below zero: never). Being off the base is not enough:
/// one that is still fixed stays up all the same.
unsafe fn rooted(thing: *const u8) -> bool {
    unsafe {
        if thing.add(0xB0).cast::<u32>().read() & IN_PARTS == 0 {
            return false;
        }
        body_of(thing).is_some_and(|body| {
            let kind = body.add(BODY_KIND).cast::<*const u8>().read();
            let holds = !kind.is_null() && kind.add(0xBC).cast::<f32>().read() > 0.0;
            holds && (body.add(0x1B8).read() & 1 == 0 || fixed(body))
        })
    }
}

/// Metres a second, none for something without a body. Not by the script
/// function: that one asks the thing what it is, and what is being taken apart
/// has no answer to that.
///
/// # Safety
/// `thing` is in one of the game's lists. See `set_clock`.
pub unsafe fn push_of(thing: *const u8) -> [f32; 3] {
    #[repr(C, align(16))]
    struct Push([f32; 4]);
    type Physics = unsafe extern "system" fn(u32) -> *const u8;
    type Fast = unsafe extern "system" fn(*const u8, *mut Push);
    let mut push = Push([0.0; 4]);
    unsafe {
        let _lock = ScriptLock::take();
        if is_intact(thing) && body_of(thing).is_some() {
            let physics = game::<Physics>(PHYSICS)(thing.add(0x9C).cast::<u32>().read());
            if !physics.is_null() {
                game::<Fast>(PUSH_OF)(physics, &mut push);
            }
        }
    }
    let [x, y, z, _] = push.0;
    [x, y, z]
}

/// For the log: why something may not come off its base.
///
/// # Safety
/// `thing` is a living object of this frame. See `set_clock`.
pub unsafe fn how_it_stands(thing: *const u8) -> String {
    unsafe {
        let Some(body) = body_of(thing) else {
            return "without a body".into();
        };
        let known = body.add(0x10).cast::<u32>().read() != 0;
        let kind = body.add(BODY_KIND).cast::<*const u8>().read();
        let holds = match kind.is_null() {
            true => 0.0,
            false => kind.add(0xBC).cast::<f32>().read(),
        };
        let state = body.add(BODY_STATE).read();
        let parts = thing.add(0xB0).cast::<u32>().read() & IN_PARTS != 0;
        let off = parts && body.add(0x1B8).read() & 1 != 0;
        format!(
            "state {state}, in the physics {known}, in parts {parts}, held by {holds}, off its \
             base {off}, fixed {}",
            fixed(body)
        )
    }
}

/// Something flies as it does in the other game, off its base if need be.
///
/// # Safety
/// `thing` is a living object of this frame. See `set_clock`.
pub unsafe fn knock(
    thing: *const u8,
    place: [f32; 3],
    turn: [f32; 4],
    push: [f32; 3],
    spin: [f32; 3],
) {
    #[repr(C, align(16))]
    struct How {
        hit: u64,
        /// Which part of which body: none.
        part: u64,
        why: u8,
        off_its_base: u8,
    }
    type Loosen = unsafe extern "system" fn(*const u8, *const How);
    type Off = unsafe extern "system" fn(*const u8, u64);
    /// By nobody.
    const NONE: u64 = 0xFFFF_FFFF_0000_0000;
    unsafe {
        // Without a number the physics do not have it yet.
        let body = body_of(thing).filter(|b| b.add(0x10).cast::<u32>().read() != 0);
        if let Some(body) = body {
            if rooted(thing) {
                let _lock = ScriptLock::take();
                // The physics go through the parts of things on other threads.
                let _parts = PhysicsLock::take(PARTS_LOCK);
                game::<Off>(OFF_BASE)(body, NONE);
            } else if fixed(body) {
                freeze(handle(thing), false);
            }
        }
        {
            let _lock = ScriptLock::take();
            let body = body.filter(|b| b.add(BODY_STATE).read() == COULD_MOVE);
            if let Some(body) = body {
                let how = How {
                    hit: 0,
                    part: NONE,
                    why: 0xB,
                    off_its_base: 1,
                };
                game::<Loosen>(SET_LOOSE)(body, &how);
            }
            set_matrix(thing, &car::moved(&matrix(thing), place, turn), false);
        }
        let [a, b] = handle(thing);
        for (what, v) in [(PUSH, push), (SPIN, spin)] {
            let [x, y, z] = v.map(|v| u64::from(v.to_bits()));
            call(what, &mut [a, b, x | y << 32, z]);
        }
    }
}

/// `None` for a thing in one piece. The same steps as `BREAK_PART`.
unsafe fn parts_off(thing: *const u8) -> Option<u64> {
    unsafe {
        let pointer = |at: *const u8, off: usize| {
            let to = at.add(off).cast::<*const u8>().read_unaligned();
            (!to.is_null()).then_some(to)
        };
        if thing.add(0xB0).cast::<u32>().read() & IN_PARTS == 0 {
            return None;
        }
        let whole = pointer(thing, 0x38)?;
        let kind = pointer(whole, 0x1A8)?;
        let many = usize::from(kind.add(0x36).cast::<u16>().read()).min(64);
        let parts = pointer(kind, 0x28).filter(|_| many > 1)?;
        let Some(left) = pointer(whole, 0x170) else {
            return Some(0);
        };
        let left = pointer(left, 0x180)?.cast::<i16>();
        let off = (0..many).filter(|i| {
            let group = parts.add(0x48 + i * 0x50).cast::<i16>().read();
            group >= 0 && left.add(group as usize).read() == -1
        });
        Some(off.fold(0, |all, i| all | 1 << i))
    }
}

/// Breaks parts off. What the script function does is only the harm: some kinds
/// then look damaged and stay on, so what still hangs there falls off.
///
/// # Safety
/// `thing` is a living object of this frame. See `set_clock`.
pub unsafe fn break_parts(thing: *const u8, parts: u64) {
    /// No push and no speed; the game reads it only from such a place.
    #[repr(align(32))]
    struct Still([u64; 4]);
    let still = Still([0; 4]);
    unsafe {
        let [a, b] = handle(thing);
        for part in (0..64).filter(|i| parts >> i & 1 != 0) {
            call(BREAK_PART, &mut [a, b, part]);
        }
        let _lock = ScriptLock::take();
        let _parts = PhysicsLock::take(PARTS_LOCK);
        let mut left = parts & !parts_off(thing).unwrap_or(u64::MAX);
        while left != 0 {
            let part = left.trailing_zeros() as usize;
            left &= left - 1;
            // The one before may have taken it along.
            if parts_off(thing).is_none_or(|off| off >> part & 1 != 0) {
                continue;
            }
            let Some((body, group)) = group_of(thing, part) else {
                continue;
            };
            // The first one is the thing itself.
            if group > 0 {
                let all = 0xFFFF_FFFF_0000_0000;
                let group = group as u32;
                game::<GroupFalls>(GROUP_FALLS)(body, group, all, 0, &still.0, 0, 0, &still.0, 0);
            }
        }
    }
}

/// The body of a thing in parts, and the group one of its parts belongs to.
unsafe fn group_of(thing: *const u8, part: usize) -> Option<(*const u8, i16)> {
    unsafe {
        let body = body_of(thing)?;
        let kind = body.add(BODY_KIND).cast::<*const u8>().read();
        let parts = (!kind.is_null()).then(|| kind.add(0x28).cast::<*const u8>().read())?;
        (!parts.is_null()).then(|| {
            let group = parts.add(0x48 + part * 0x50).cast::<i16>().read();
            (body, group)
        })
    }
}

/// Parts that break off together.
struct Group {
    number: i16,
    /// Which parts, one bit each.
    parts: u64,
    /// Below zero it looks damaged; `None` as long as nothing happened to it.
    health: Option<f32>,
    best: f32,
}

/// The groups of parts that still hang on a thing.
unsafe fn groups(thing: *const u8) -> Vec<Group> {
    unsafe {
        let pointer = |at: *const u8, off: usize| {
            let to = at.add(off).cast::<*const u8>().read_unaligned();
            (!to.is_null()).then_some(to)
        };
        let in_parts = thing.add(0xB0).cast::<u32>().read() & IN_PARTS != 0;
        let body = body_of(thing).filter(|_| in_parts);
        let kind = body.and_then(|body| pointer(body, BODY_KIND));
        let lists = kind.and_then(|kind| Some((kind, pointer(kind, 0x28)?, pointer(kind, 0x20)?)));
        let Some((kind, parts, kinds)) = lists else {
            return Vec::new();
        };
        let state = body.and_then(|body| pointer(body, 0x170));
        let state = state.and_then(|s| Some((pointer(s, 0x180)?, pointer(s, 0x158)?)));
        let mut out: Vec<Group> = Vec::new();
        for part in 0..usize::from(kind.add(0x36).cast::<u16>().read()).min(64) {
            let number = parts.add(0x48 + part * 0x50).cast::<i16>().read();
            if let Some(known) = out.iter_mut().find(|g| g.number == number) {
                known.parts |= 1 << part;
                continue;
            }
            let Ok(at) = usize::try_from(number) else {
                continue;
            };
            let health = match state {
                Some((left, health)) => {
                    // Off.
                    let Ok(at) = usize::try_from(left.cast::<i16>().add(at).read()) else {
                        continue;
                    };
                    Some(health.add(at * 0x18).cast::<f32>().read())
                }
                None => None,
            };
            let best = kinds.add(at * 0x70 + 0x32).cast::<u16>().read();
            out.push(Group {
                number,
                parts: 1 << part,
                health,
                best: half_float(best),
            });
        }
        out
    }
}

unsafe fn parts_worn(thing: *const u8) -> u64 {
    let groups = unsafe { groups(thing) };
    let worn = groups.iter().filter(|g| g.health.is_some_and(|h| h < 0.0));
    worn.fold(0, |all, g| all | g.parts)
}

/// The groups with these parts look damaged, but stay on.
///
/// # Safety
/// `thing` is a living object of this frame. See `set_clock`.
pub unsafe fn wear_parts(thing: *const u8, parts: u64) {
    type Wear = unsafe extern "system" fn(*const u8, i64, f32, u64, u32, u8);
    unsafe {
        let _lock = ScriptLock::take();
        let Some(body) = body_of(thing) else {
            return;
        };
        for group in groups(thing) {
            let whole = group.health.is_none_or(|h| h >= 0.0);
            if group.parts & parts != 0 && whole && group.best > 0.0 {
                let (to, nobody) = (group.best / -2.0, 0xFFFF_FFFF_0000_0000);
                game::<Wear>(WEAR_PART)(body, group.number.into(), to, nobody, 0, 0);
            }
        }
    }
}

/// The things that are fastened to one of these, within a few metres.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn fastened(to: &[Handle], place: [f32; 3]) -> Vec<Handle> {
    const THINGS: usize = 4;
    const REACH: f32 = 4.0;
    let whole = to.iter().map(|h| unsafe { object(*h) });
    let whole: Vec<_> = whole.filter(|o| !o.is_null()).collect();
    if whole.is_empty() {
        return Vec::new();
    }
    let things = unsafe { everyone(THINGS) };
    let part = |thing: *const u8| unsafe {
        let there = crate::car::place_of(&matrix(thing));
        if apart(there, place) > REACH {
            return false;
        }
        let _lock = ScriptLock::take();
        let number = thing.add(0x9C).cast::<u32>().read();
        whole
            .contains(&game::<unsafe extern "system" fn(u32) -> *const u8>(FASTENED)(number).cast())
    };
    let parts = things.into_iter().map(|t| t.1).filter(|t| part(*t));
    parts.map(|t| unsafe { handle(t) }).collect()
}

/// A number the game keeps in 16 bits.
fn half_float(bits: u16) -> f32 {
    let (power, rest) = (i32::from(bits >> 10 & 31), f32::from(bits & 0x3FF) / 1024.0);
    let size = match power {
        0 => rest * 2f32.powi(-14),
        31 => f32::NAN,
        _ => (1.0 + rest) * 2f32.powi(power - 15),
    };
    if bits >> 15 != 0 { -size } else { size }
}

/// Does with a door what a script did in the other game.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn order_door(order: &Order) {
    let at = [DOOR_OPEN, DOOR_FLAGS, DOOR_FREE, DOOR_USE][usize::from(order.what.min(3))];
    let [a, b, c, d] = order.with.map(u64::from);
    unsafe { call(at, &mut [order.door, a, b, c, d]) };
}

/// Whether some script has the screen black, or is about to.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn dark() -> bool {
    unsafe { call(DARK, &mut [0]) & 0xFF != 0 || call(DARKENS, &mut [0]) & 0xFF != 0 }
}

/// Whose darkness it is: any name that no script has.
const OUR_DARK: u64 = 0x0E0D_0A11;
const DARK_MS: u64 = 500;
/// Of the layers of the screen, the one all scripts take.
const DARK_LAYER: u64 = 21;

/// Makes the screen black, or takes that back.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn set_dark(on: bool) {
    unsafe {
        if on {
            call(GO_DARK, &mut [OUR_DARK, DARK_MS, 0, 0, 0, 0, 0, DARK_LAYER]);
        } else {
            call(GO_LIGHT, &mut [OUR_DARK, DARK_MS, DARK_LAYER]);
        }
    }
}

/// A grenade, a rocket or the like that is under way.
#[derive(Clone, Copy)]
pub struct Flier {
    pub thing: Handle,
    pub model: u64,
    /// Whoever fired or threw it, null when they are gone.
    pub owner: *const u8,
    /// The name of the weapon it came from.
    pub weapon: u32,
    pub place: [f32; 3],
}

/// All of them.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn flying() -> Vec<Flier> {
    const MOST_FLYING: usize = 16;
    let things: Vec<(*const u8, *const u8, u32)> = unsafe {
        let _lock = ScriptLock::take();
        let at = (BASE.load(Ordering::Acquire) + FLYING) as *const *const u8;
        let Some(list) = read_list(at.read()) else {
            return Vec::new();
        };
        (0..list.count)
            .filter(|at| list.used(*at).is_some())
            .map(|at| list.first.add(at as usize * list.size))
            .map(|one| {
                let number = |at: usize| one.add(at).cast::<u32>().read();
                (
                    // The lowest bits of it mean something else.
                    (one.add(FLYING_THING).cast::<usize>().read() & !15) as *const u8,
                    by_number(number(FLYING_OWNER)),
                    number(FLYING_WEAPON),
                )
            })
            .filter(|one| !one.0.is_null())
            .take(MOST_FLYING)
            .collect()
    };
    let all = things.into_iter().map(|(thing, owner, weapon)| unsafe {
        let handle = handle(thing);
        Flier {
            thing: handle,
            model: model(handle),
            owner,
            weapon,
            place: car::place_of(&matrix(thing)),
        }
    });
    all.filter(|f| f.thing[0] != 0).collect()
}

unsafe fn lamps_of(vehicle: *const u8) -> *mut u8 {
    unsafe {
        let number = vehicle.add(0x9C).cast::<u32>().read();
        game::<unsafe extern "system" fn(u32) -> *mut u8>(LAMPS_OF)(number)
    }
}

/// # Safety
/// `vehicle` is a living car of this frame. See `set_clock`.
pub unsafe fn lamps(vehicle: *const u8) -> Lamps {
    unsafe {
        let _lock = ScriptLock::take();
        let number = vehicle.add(0x9C).cast::<u32>().read();
        let engine = game::<unsafe extern "system" fn(u32) -> *const u8>(ENGINE_OF)(number);
        let engine =
            !engine.is_null() && engine.add(0x10).cast::<u32>().read_unaligned() & ENGINE_RUNS != 0;
        let radio = radio(vehicle);
        let dirt = dirt(number);
        let horn = game::<unsafe extern "system" fn(*const u8) -> u8>(HORN_SOUNDS)(vehicle) != 0;
        let locks = hook_locks::locks(vehicle);
        let alarm = hook_locks::wails(vehicle);
        let all = lamps_of(vehicle);
        if all.is_null() {
            return Lamps {
                locks,
                alarm,
                engine,
                radio,
                dirt,
                horn,
                ..Lamps::default()
            };
        }
        Lamps {
            locks,
            alarm,
            engine,
            radio,
            dirt,
            horn,
            on: all.add(LAMPS_ON).cast::<u64>().read(),
            siren: all.add(LAMPS_SIREN).read() >> 3 & 7,
        }
    }
}

/// The lamp inside of a car, as `SET_VEHICLE_INTERIORLIGHT` has it. The others
/// that `0x4C86100` switches are outside: brakes, full beam, one indicator.
const INSIDE: [u32; 1] = [0xBD3F_844B];

/// Which groups of lamps are inside of it, as `Lamps::on` counts them.
///
/// # Safety
/// See `lamps`.
pub unsafe fn lamps_inside(vehicle: *const u8) -> u64 {
    unsafe {
        let _lock = ScriptLock::take();
        let all = lamps_of(vehicle);
        if all.is_null() {
            return 0;
        }
        let count = all.add(LAMPS_COUNT).cast::<u32>().read().min(MOST_LAMPS);
        let list = all.add(LAMPS_LIST).cast::<*const u8>().read();
        let some = if list.is_null() { 0 } else { count as usize };
        let lamps = (0..some).map(|at| list.add(at * LAMP_SIZE));
        lamps
            .filter(|lamp| {
                let what = lamp.add(8).cast::<*const u8>().read();
                !what.is_null() && INSIDE.contains(&what.add(0x10).cast::<u32>().read())
            })
            .fold(0, |m, lamp| m | 1 << (lamp.add(0x24).read() & 63))
    }
}

/// For the game's scripts this person honks now.
///
/// # Safety
/// `person` is a living person of this frame. See `set_clock`.
pub unsafe fn honks(person: *const u8) {
    unsafe {
        let _lock = ScriptLock::take();
        let number = person.add(0x9C).cast::<u32>().read();
        let done = game::<unsafe extern "system" fn(u32) -> *mut u8>(DONE_BY)(number);
        if !done.is_null() {
            let now = (BASE.load(Ordering::Acquire) + GAME_TIME) as *const u32;
            done.add(HONKED).cast::<u32>().write(now.read());
        }
    }
}

/// More steps than this are not seen.
const DIRTIEST: f32 = 15.0;

unsafe fn dirt(number: u32) -> [u8; 2] {
    if number & 0x3E_0000 != 0x4_0000 {
        return [0; 2];
    }
    let skin = unsafe { game::<unsafe extern "system" fn(u32) -> *const u8>(SKIN_OF)(number) };
    // A car without this part gives a place right at the start of memory.
    if (skin as usize) < 0x1_0000 {
        return [0; 2];
    }
    DIRT_AT.map(|at| unsafe {
        let dirt = skin.add(at).cast::<f32>().read();
        (dirt * DIRTIEST).round().clamp(0.0, DIRTIEST) as u8
    })
}

/// The game's lock for what a station has lined up.
struct LineLock(usize);

impl LineLock {
    /// # Safety
    /// `station` is one of the game's.
    unsafe fn take(station: *const u8) -> LineLock {
        let at = station as usize + LINE_LOCK;
        unsafe { game::<unsafe extern "system" fn(usize)>(LOCK)(at) };
        LineLock(at)
    }
}

impl Drop for LineLock {
    fn drop(&mut self) {
        // SAFETY: taken in `take`.
        unsafe { game::<unsafe extern "system" fn(usize)>(UNLOCK)(self.0) };
    }
}

/// Every junction with traffic lights.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn lights() -> Vec<Light> {
    const GROUP: usize = 0x110;
    const MOST_GROUPS: u32 = 4096;
    unsafe {
        let base = BASE.load(Ordering::Acquire);
        let groups = ((base + JUNCTIONS) as *const u32).read();
        let table = ((base + JUNCTIONS + 8) as *const *const u8).read();
        if groups == 0 || groups > MOST_GROUPS || table.is_null() {
            return Vec::new();
        }
        let groups = (0..groups as usize).map(|at| table.add(at * GROUP));
        let used = groups.flat_map(|group| {
            let places = (0..16).filter(move |at| group.add(*at).read() & 0x80 == 0);
            places.map(move |at| group.add(0x10 + at * 16))
        });
        let all = used.map(|place| place.add(8).cast::<*const u8>().read());
        all.filter_map(|junction| light(junction)).collect()
    }
}

unsafe fn light(junction: *const u8) -> Option<Light> {
    unsafe {
        if junction.is_null() || junction.add(JUNCTION_USED).read() & 1 == 0 {
            return None;
        }
        let read = |at| junction.add(at).cast::<u32>().read();
        let (node, round) = (read(JUNCTION_NODE), read(JUNCTION_ROUND));
        if node as u16 == u16::MAX || !(1..=crate::lights::LONGEST).contains(&round) {
            return None;
        }
        let base = BASE.load(Ordering::Acquire);
        let clock = ((base + LIGHT_CLOCK) as *const u32).read();
        let time = ((base + GAME_TIME) as *const u32).read();
        let (holds, passed) = (
            read(JUNCTION_HOLDS),
            time.wrapping_sub(read(JUNCTION_SINCE)),
        );
        let how = read(JUNCTION_HELD).to_le_bytes();
        let holds_now = how[0] == 1 && (holds == 0 || passed < holds);
        Some(Light {
            node,
            round,
            at: clock.wrapping_add(read(JUNCTION_MOVED)) % round,
            held: holds_now.then(|| Held {
                how,
                ways: junction.add(JUNCTION_WAYS).cast::<u16>().read(),
                left: if holds == 0 { 0 } else { holds - passed },
            }),
        })
    }
}

/// Our junction goes on from where the host's is.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn set_light(to: &Light) {
    unsafe {
        let _lock = ScriptLock::take();
        let junction = game::<unsafe extern "system" fn(u32) -> *mut u8>(JUNCTION_BY)(to.node);
        if junction.is_null() {
            return;
        }
        let Some(own) = light(junction).filter(|own| own.round == to.round) else {
            return;
        };
        let base = BASE.load(Ordering::Acquire);
        let clock = ((base + LIGHT_CLOCK) as *const u32).read() % to.round;
        let write = |at, v: u32| junction.add(at).cast::<u32>().write(v);
        // The clock may wrap before the round does: what counts is where this
        // comes to with the game's own way to add them.
        let moved = (to.at + to.round - clock) % to.round;
        let now = ((base + LIGHT_CLOCK) as *const u32).read();
        if now.checked_add(to.round).is_some() {
            write(JUNCTION_MOVED, moved);
        }
        if own.held.is_none() && to.held.is_none() {
            return;
        }
        let held = to.held.unwrap_or(Held {
            how: [0; 4],
            ways: 0,
            left: 0,
        });
        write(JUNCTION_HOLDS, held.left);
        write(JUNCTION_SINCE, ((base + GAME_TIME) as *const u32).read());
        junction.add(JUNCTION_WAYS).cast::<u16>().write(held.ways);
        write(JUNCTION_HELD, u32::from_le_bytes(held.how));
    }
}

/// What a station plays now and what comes next.
///
/// # Safety
/// `station` is one of the game's.
unsafe fn tracks(station: *const u8) -> (Option<Track>, Option<Track>) {
    unsafe {
        let _lock = LineLock::take(station);
        let count = station.add(LINED_UP).cast::<u32>().read().min(64) as usize;
        let line = station.add(LINE).cast::<*const *const u8>().read();
        if line.is_null() {
            return (None, None);
        }
        let mut songs = (0..count).filter_map(|at| {
            let one = line.add(at).read();
            if one.is_null()
                || one.add(TRACK_STATE).cast::<u32>().read() == 6
                || one.add(TRACK_FOR).cast::<u32>().read() != SONGS_OF_LINE
            {
                return None;
            }
            let data = one.add(TRACK_KIND).cast::<[*const u8; 2]>().read();
            let name = |d: *const u8| (!d.is_null()).then(|| d.add(8).cast::<u32>().read());
            Some([name(data[0]).unwrap_or(0), name(data[1])?])
        });
        (songs.next(), songs.next())
    }
}
/// The others are what is said in between.
const SONGS_OF_LINE: u32 = 1;

unsafe fn station(name: u32) -> Option<*const u8> {
    type By = unsafe extern "system" fn(*const u8, u32) -> *const u8;
    unsafe {
        let all = (BASE.load(Ordering::Acquire) + STATIONS) as *const *const u8;
        let all = all.read();
        if all.is_null() {
            return None;
        }
        let station = game::<By>(STATION_BY)(all, name);
        (!station.is_null()).then_some(station)
    }
}

/// What a station plays, and where it is in that.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn song(name: u32) -> Option<Song> {
    type Plays = unsafe extern "system" fn(*const u8) -> *const u8;
    type Of = unsafe extern "system" fn(*const u8) -> f64;
    unsafe {
        let _lock = ScriptLock::take();
        let station = station(name)?;
        let song = game::<Plays>(PLAYS)(station);
        if song.is_null() {
            return None;
        }
        let [at, long] = [SONG_AT, SONG_LONG].map(|of| game::<Of>(of)(song) as f32);
        let (now, next) = tracks(station);
        (at.is_finite() && at >= 0.0 && long > 0.0 && long.is_finite()).then_some(Song {
            at,
            long,
            now: now?,
            next,
        })
    }
}

/// What the host's stations play, and when they said so.
static PLANS: Mutex<Vec<(usize, Song, Instant)>> = Mutex::new(Vec::new());
/// Not heard of for longer: the station goes on by itself.
const PLAN_LASTS: Duration = Duration::from_secs(12);

/// Our station goes on like the host's.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn plan_song(name: u32, song: Song) {
    let Some(station) = (unsafe { station(name) }) else {
        return;
    };
    let mut plans = PLANS.lock().unwrap_or_else(PoisonError::into_inner);
    plans.retain(|p| p.0 != station as usize && p.2.elapsed() < PLAN_LASTS);
    plans.push((station as usize, song, Instant::now()));
}

fn plan(station: *const u8) -> Option<Song> {
    let plans = PLANS.lock().unwrap_or_else(PoisonError::into_inner);
    let plan = plans.iter().find(|p| p.0 == station as usize)?;
    (plan.2.elapsed() < PLAN_LASTS).then_some(plan.1)
}

static OWN_PICK_SONG: AtomicUsize = AtomicUsize::new(0);
static OWN_NEED_SONG: AtomicUsize = AtomicUsize::new(0);

/// In place of `NEED_SONG`: the next one is chosen only once the host's is
/// known, unless ours is about to end.
unsafe extern "system" fn need_song(station: *const u8) -> u8 {
    const LATE: f64 = 8.0;
    type Own = unsafe extern "system" fn(*const u8) -> u8;
    type On = unsafe extern "system" fn(*const u8) -> *const u8;
    type Of = unsafe extern "system" fn(*const u8) -> f64;
    unsafe {
        let own = OWN_NEED_SONG.load(Ordering::Acquire);
        let needs = std::mem::transmute::<usize, Own>(own)(station);
        if needs == 0 {
            return 0;
        }
        let Some(plan) = plan(station).filter(|p| p.next.is_none()) else {
            return needs;
        };
        if tracks(station).0.map(|t| t[1]) != Some(plan.now[1]) {
            return needs;
        }
        let song = game::<On>(PLAYS)(station);
        let waits =
            !song.is_null() && game::<Of>(SONG_LONG)(song) - game::<Of>(SONG_AT)(song) > LATE;
        if waits { 0 } else { needs }
    }
}

/// In place of `PICK_SONG`.
unsafe extern "system" fn pick_song(station: *const u8, request: *mut u8) {
    /// What the game writes here: kind, track, words before it, and how.
    const CHOICE: usize = 0x10;
    const HOW: usize = 0x44 - CHOICE;
    type Choice = [u8; 0x3A];
    /// This kind comes with words that have to fit it.
    const WITH_WORDS: u32 = 0x68DC_F72C;
    type Own = unsafe extern "system" fn(*const u8, *mut u8);
    type From = unsafe extern "system" fn(i32) -> *const u8;
    type By = unsafe extern "system" fn(*const u8, u32, u32) -> *const u8;
    unsafe {
        let choice = request.add(CHOICE).cast::<Choice>();
        let mut before = choice.read_unaligned();
        let own = OWN_PICK_SONG.load(Ordering::Acquire);
        std::mem::transmute::<usize, Own>(own)(station, request);
        let Some(plan) = plan(station) else {
            return;
        };
        let now = tracks(station).0.map(|t| t[1]);
        let wanted = match now == Some(plan.now[1]) {
            true => plan.next,
            false => Some(plan.now),
        };
        let Some([kind, track]) = wanted else {
            return;
        };
        let data = |name, of| game::<By>(DATA_BY)(game::<From>(DATA_FROM)(2), name, of);
        let to = [data(kind, KIND_TYPE), data(track, TRACK_TYPE)];
        if to.iter().any(|d| d.is_null()) {
            return;
        }
        let into = choice.cast::<[*const u8; 2]>();
        let chosen = into.read_unaligned()[0];
        if chosen == to[0] {
            into.write_unaligned(to);
            return;
        }
        if kind == WITH_WORDS {
            return;
        }
        if to[0].add(0x18).read() & 1 != 0 {
            before[HOW..HOW + 2].copy_from_slice(&[1, 1]);
        }
        choice.write_unaligned(before);
        into.write_unaligned(to);
    }
}

/// # Safety
/// See `set_clock`.
pub unsafe fn skip_song(name: u32, seconds: f32) {
    unsafe {
        if let Some(station) = station(name) {
            game::<unsafe extern "system" fn(*const u8, f64)>(SKIP_SONG)(station, seconds.into());
        }
    }
}

/// # Safety
/// See `set_clock`.
pub unsafe fn move_song(station: u32, at: f32) {
    unsafe { call(MOVE_SONG, &mut [station.into(), at.to_bits().into()]) };
}

/// The name of the station that plays in a car, 0 for none.
///
/// # Safety
/// The car is alive in this frame. See `set_clock`.
pub unsafe fn radio(vehicle: *const u8) -> u32 {
    const ON: usize = 0x3D7;
    const STATION: usize = 0x1C0;
    const ABOUT: usize = 0x360;
    unsafe {
        let radio = game::<unsafe extern "system" fn(*const u8) -> *const u8>(RADIO)(vehicle);
        if radio.is_null() || radio.add(ON).read() == 0 {
            return 0;
        }
        let station = radio.add(STATION).cast::<*const u8>().read_unaligned();
        if station.is_null() {
            return 0;
        }
        let about = station.add(ABOUT).cast::<*const u8>().read();
        match about.is_null() {
            true => 0,
            false => about.add(8).cast::<u32>().read(),
        }
    }
}

/// What a car's radio does, for the log.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Tuned {
    pub on: bool,
    /// The station it is on, and the one it was told to go to.
    plays: u32,
    chosen: u32,
    /// How much the request behind that counts: 8 is ours, 4 the player's.
    weight: i32,
    /// How many requests there are, and what the radio is doing: 0 and 5 are
    /// silent.
    asks: u32,
    state: u32,
}

impl std::fmt::Display for Tuned {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let on = if self.on { "on" } else { "off" };
        write!(
            f,
            "{on}, station {:08x}, told to play {:08x} with weight {}, {} requests, state {}",
            self.plays, self.chosen, self.weight, self.asks, self.state
        )
    }
}

/// # Safety
/// The car is alive in this frame. See `set_clock`.
pub unsafe fn tuned(vehicle: *const u8) -> Option<Tuned> {
    unsafe {
        let radio = game::<unsafe extern "system" fn(*const u8) -> *const u8>(RADIO)(vehicle);
        if radio.is_null() {
            return None;
        }
        let name = |at: usize| {
            let station = radio.add(at).cast::<*const u8>().read_unaligned();
            if station.is_null() {
                return 0;
            }
            let about = station.add(0x360).cast::<*const u8>().read();
            match about.is_null() {
                true => 0,
                false => about.add(8).cast::<u32>().read(),
            }
        };
        Some(Tuned {
            on: radio.add(0x3D7).read() != 0,
            plays: name(0x1C0),
            chosen: name(0x1D0),
            weight: radio.add(0x1E0).cast::<i32>().read(),
            asks: radio.add(0x294).cast::<u32>().read(),
            state: radio.add(0x38C).cast::<u32>().read(),
        })
    }
}

/// How a car's radio is asked for a station.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tuning {
    /// As scripts do.
    Ask,
    /// The new station while the radio is off, it is switched on the next time.
    /// With the old one still playing the game says no when it has no room for
    /// one more (0x2433B00); without it, it doesn't look.
    Off,
    /// What else was asked of this radio is forgotten, as when the player turns
    /// the dial (0x36A7920).
    Alone,
}

/// # Safety
/// `vehicle` is the living car of this frame that the handle stands for. See
/// `set_clock`.
pub unsafe fn tune(handle: Handle, vehicle: *const u8, to: u32, how: Tuning) {
    match how {
        Tuning::Ask => unsafe { ask_tune(handle, to, to != 0) },
        Tuning::Off => unsafe { ask_tune(handle, to, false) },
        Tuning::Alone => unsafe { tune_alone(vehicle, to) },
    }
}

unsafe fn tune_alone(vehicle: *const u8, name: u32) {
    #[repr(C, align(16))]
    struct Request {
        station: *const u8,
        what: [usize; 3],
        how: [u32; 2],
        weight: u32,
        owner: u32,
        parts: [i32; 2],
        flags: u64,
    }
    /// In all stations: whose requests stay when the script is over.
    const OURS: usize = 0xF54;
    /// Forget the others, and stay.
    const FLAGS: u64 = 0x40 | 0x25;
    let to = match name {
        0 => None,
        name => match unsafe { station(name) } {
            Some(station) => Some(station),
            None => return,
        },
    };
    unsafe {
        let _lock = ScriptLock::take();
        let all = ((BASE.load(Ordering::Acquire) + STATIONS) as *const *const u8).read();
        if all.is_null() {
            return;
        }
        let request = Request {
            station: to.unwrap_or(std::ptr::null()),
            what: [0; 3],
            how: [if to.is_some() { 1 } else { 2 }, 0],
            weight: 8,
            owner: all.add(OURS).cast::<u32>().read(),
            parts: [-1; 2],
            flags: FLAGS,
        };
        type Tune = unsafe extern "system" fn(*const u8, *const Request) -> u8;
        game::<Tune>(TUNE_CAR)(vehicle, &request);
    }
}

/// # Safety
/// The car is alive in this frame. See `set_clock`.
unsafe fn ask_tune([a, b]: Handle, station: u32, on: bool) {
    const ON: u32 = 1;
    const OFF: u32 = 2;
    #[repr(C, align(16))]
    struct Wish {
        none: [u32; 2],
        weight: u32,
        station: u32,
        what: [u32; 3],
        how: u32,
        more: u32,
        parts: [i32; 2],
        /// The sixth: stays when the script that asked is over.
        flags: [u8; 8],
        rest: [u32; 3],
    }
    let wish = Wish {
        none: [0; 2],
        weight: 8,
        station,
        what: [0; 3],
        how: if on { ON } else { OFF },
        more: 0,
        parts: [-1; 2],
        flags: [1, 0, 1, 0, 0, 1, 0, 0],
        rest: [0; 3],
    };
    unsafe { call(TUNE, &mut [a, b, &raw const wish as u64]) };
}

/// The name of what they said last, 0 for nothing.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn last_words([a, b]: Handle) -> u32 {
    unsafe { call(LAST_WORDS, &mut [a, b]) as u32 }
}

/// Whether they say something outside of conversations now.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn speaks([a, b]: Handle) -> bool {
    unsafe { call(SAYS, &mut [a, b]) & 0xFF != 0 }
}

static OWN_GROAN: AtomicUsize = AtomicUsize::new(0);
/// Whose groans the game made since the last look.
static GROANS: Mutex<Vec<(u32, crate::voices::Pain)>> = Mutex::new(Vec::new());

thread_local! {
    /// It is us who have them groan.
    static WE_GROAN: Cell<bool> = const { Cell::new(false) };
}

unsafe extern "system" fn groans(person: usize, voice: usize, how: *const u8) {
    type Own = unsafe extern "system" fn(usize, usize, *const u8);
    const MOST: usize = 64;
    let one = (person & !0xF) as *const u8;
    if !one.is_null() && !how.is_null() && !WE_GROAN.get() {
        // SAFETY: the function in whose place we are reads the same.
        let (number, kind, hurt) = unsafe {
            (
                one.add(0x9C).cast::<u32>().read(),
                how.add(0x18).cast::<u32>().read_unaligned(),
                how.add(0x10).cast::<f32>().read_unaligned(),
            )
        };
        let hurt = if hurt.is_finite() { hurt } else { 0.0 };
        if kind < crate::voices::KINDS {
            let mut all = GROANS.lock().unwrap_or_else(PoisonError::into_inner);
            if all.len() < MOST {
                let kind = kind as u8;
                all.push((number, crate::voices::Pain { kind, hurt }));
            }
        }
    }
    unsafe {
        std::mem::transmute::<usize, Own>(OWN_GROAN.load(Ordering::Acquire))(person, voice, how)
    }
}

pub fn take_groans() -> Vec<(u32, crate::voices::Pain)> {
    std::mem::take(&mut *GROANS.lock().unwrap_or_else(PoisonError::into_inner))
}

/// # Safety
/// See `set_clock`.
pub unsafe fn groan([a, b]: Handle, pain: crate::voices::Pain) {
    WE_GROAN.set(true);
    let hurt = pain.hurt.to_bits().into();
    unsafe { call(PLAY_PAIN, &mut [a, b, pain.kind.into(), hurt, 0]) };
    WE_GROAN.set(false);
}

/// Has them say it in their own voice, as the game's scripts have it by default.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn say_words([a, b]: Handle, words: u32) {
    #[repr(C, align(16))]
    struct Wish([u32; 24]);
    let mut wish = Wish([0; 24]);
    let set = [
        (0x10, words),
        (0x18, u32::MAX),
        (0x1C, 0xA7D9_38A5),
        (0x24, 4),
        (0x28, 2),
        (0x3C, 2),
        (0x40, 2),
        // Four switches: on, on, on, off.
        (0x44, 0x0001_0101),
    ];
    set.iter().for_each(|(at, value)| wish.0[at / 4] = *value);
    unsafe { call(SAY, &mut [a, b, &raw const wish as u64]) };
}

/// What to call when a lamp has changed: here nothing.
#[repr(C, align(16))]
struct NoAnswer([u64; 14]);
const MOST_LAMPS: u32 = 64;
/// Of those who may switch lamps, the scripts.
const BY_SCRIPT: u8 = 4;

/// # Safety
/// `vehicle` is the living car of this frame that the handle stands for. See
/// `set_clock`.
pub unsafe fn set_lamps([a, b]: Handle, vehicle: *const u8, to: &Lamps) {
    type Set = unsafe extern "system" fn(*mut u8, *const u32, u8, u8, u32, u32, *const NoAnswer);
    unsafe {
        let now = lamps(vehicle);
        if now.locks != to.locks {
            hook_locks::set_locks([a, b], vehicle, to.locks);
        }
        if now.alarm != to.alarm {
            hook_locks::wail([a, b], vehicle, to.alarm);
        }
        if now.engine != to.engine {
            // At once, and not kept from starting again.
            call(SET_ENGINE, &mut [a, b, to.engine.into(), 1, 0]);
        }
        for (i, at) in SET_DIRT.into_iter().enumerate() {
            if now.dirt[i] != to.dirt[i] {
                let dirt = f32::from(to.dirt[i]) / DIRTIEST;
                call(at, &mut [a, b, dirt.to_bits().into()]);
            }
        }
        if now.horn != to.horn {
            // Not for ever: we may never hear that they let go of it.
            const LONGEST: i32 = 10_000;
            let _lock = ScriptLock::take();
            if to.horn {
                type Horn = unsafe extern "system" fn(*const u8, u32, i32);
                game::<Horn>(HORN)(vehicle, 0, LONGEST);
            } else {
                game::<unsafe extern "system" fn(*const u8, u32)>(NO_HORN)(vehicle, 0);
            }
        }
        if now.siren != to.siren {
            // It has lamps of its own, those come right the next time.
            call(SET_SIREN, &mut [a, b, to.siren.into(), 0, 0]);
            return;
        }
        let _lock = ScriptLock::take();
        let all = lamps_of(vehicle);
        if all.is_null() {
            return;
        }
        let count = all.add(LAMPS_COUNT).cast::<u32>().read().min(MOST_LAMPS);
        let list = all.add(LAMPS_LIST).cast::<*const u8>().read();
        let mut left = now.on ^ to.on;
        for at in 0..if list.is_null() { 0 } else { count as usize } {
            let lamp = list.add(at * LAMP_SIZE);
            let bit = 1u64 << (lamp.add(0x24).read() & 63);
            let what = lamp.add(8).cast::<*const u8>().read();
            if left & bit == 0 || what.is_null() {
                continue;
            }
            left &= !bit;
            let name = what.add(0x10).cast::<u32>().read();
            let on = u8::from(to.on & bit != 0);
            game::<Set>(SET_LAMP)(all, &name, BY_SCRIPT, on, 0, 0, &NoAnswer([0; 14]));
        }
    }
}

/// `(place, reach, ..)`: a store to rob, by a number. Then what of one:
/// `(store, out)`, `(store, kind)`, `(store, which, in and out)`.
const STORE_NEAR: usize = 0x446_91C0;
const STORE_STATE: usize = 0x446_90F0;
const STORE_HAS: usize = 0x446_8EC0;
const STORE_READ: usize = 0x446_8F90;

const CASH: u32 = 0x7C40_7083;
/// Money lies in one of these: this is the bank, as the payment app on the
/// phone and the cash machines have it, and what they carry.
pub const BANK: u32 = 0x3CC1_25DE;
pub const WALLET: u32 = 0x33D9_3B8C;
/// Groups of 16 in the list of what somebody owns, each behind 16 marks.
const OWNED_GROUP: usize = 400;
const OWNED_SIZE: usize = 0x18;
const NOTHING_HERE: u8 = 0x80;

unsafe fn owned_number(who: u32) -> i32 {
    unsafe { game::<unsafe extern "system" fn(u32) -> i32>(OWNS_NUMBER)(who) }
}

/// What one of the two has in the bank or the wallet, or `None` without one.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn money(who: u32, kept: u32) -> Option<Account> {
    const MOST_GROUPS: usize = 4096;
    type By = unsafe extern "system" fn(*const u8, i32) -> *const u8;
    type List = unsafe extern "system" fn(*const u8, u32) -> *const u8;
    unsafe {
        let _lock = ScriptLock::take();
        let number = owned_number(who);
        let all = (BASE.load(Ordering::Acquire) + ALL_OWNED) as *const *const u8;
        let all = all.read();
        if number == -1 || all.is_null() {
            return None;
        }
        let owned = game::<By>(OWNS_BY)(all, number);
        if owned.is_null() {
            return None;
        }
        let things = owned.add(0x10).cast::<*const u8>().read();
        if things.is_null() {
            return None;
        }
        let list = game::<List>(OWNS_LIST)(things, owned.add(0xC).cast::<u32>().read());
        if list.is_null() {
            return None;
        }
        let groups = list.cast::<u32>().read() as usize;
        let first = list.add(8).cast::<*const u8>().read();
        if first.is_null() || groups > MOST_GROUPS {
            return None;
        }
        let what = |one: *const u8| {
            let what = one.add(0x38).cast::<*const u8>().read();
            (!what.is_null()).then(|| what.add(8).cast::<u32>().read())
        };
        // Scripts have the halves the other way round.
        let id = |one: *const u8| {
            let [a, b] = one.add(0x20).cast::<[u64; 2]>().read();
            [(a >> 32) as u32, a as u32, (b >> 32) as u32, b as u32]
        };
        let (mut bank, mut slot, mut stacks) = (None, None, Vec::new());
        for at in 0..groups * 16 {
            let group = first.add(at / 16 * OWNED_GROUP);
            if group.add(at % 16).read() == NOTHING_HERE {
                continue;
            }
            let place = group.add(16 + at % 16 * OWNED_SIZE + 0x10);
            let one = place.cast::<*const u8>().read();
            if one.is_null() {
                continue;
            }
            match what(one) {
                Some(at) if at == kept => bank = Some(id(one)),
                Some(CASH) => {
                    let inside = one.add(0x30).cast::<*const u8>().read();
                    let banked = !inside.is_null() && what(inside) == Some(kept);
                    let its = one.add(0x40).cast::<u32>().read();
                    if banked {
                        slot = Some(its);
                        stacks.push(Stack {
                            id: id(one),
                            amount: one.add(0x18).cast::<i64>().read(),
                        });
                    } else {
                        // Cash has the same kind of slot everywhere.
                        slot.get_or_insert(its);
                    }
                }
                _ => {}
            }
        }
        Some(Account {
            id: bank?,
            slot: slot?,
            stacks,
        })
    }
}

/// The store near a place that can be robbed, as the game keeps it.
#[derive(Clone, Debug, PartialEq)]
pub struct Store {
    pub which: u32,
    /// 1 is nothing yet, 2 to 6 a robbery that goes on.
    pub state: i32,
    /// How many safes, tills and cabinets.
    pub has: [u32; 3],
    /// What the game says of each till: all, left, two states, stacks.
    pub tills: Vec<[u32; 5]>,
}

/// # Safety
/// See `set_clock`.
pub unsafe fn store_near([x, y, z]: [f32; 3], reach: f32) -> Option<Store> {
    const KINDS: [u32; 3] = [1, 2, 0xB];
    const TILL: u32 = 0x4DA0_B18B;
    const MOST_TILLS: u32 = 8;
    // An empty one, with room to spare: the game knows it by its kind's name.
    #[repr(C, align(16))]
    struct About([u64; 16]);
    let xy = u64::from(x.to_bits()) | u64::from(y.to_bits()) << 32;
    let to_bits = |v: f32| u64::from(v.to_bits());
    unsafe {
        let which = call(STORE_NEAR, &mut [xy, to_bits(z), to_bits(reach), 0, 0]) as u32;
        if which == 0 {
            return None;
        }
        let mut about = About([0; 16]);
        let to = |about: &mut About| about.0.as_mut_ptr() as u64;
        if call(STORE_STATE, &mut [which.into(), to(&mut about)]) as u32 == 0 {
            return None;
        }
        let state = (about.0[3] >> 32) as i32;
        let has = KINDS.map(|kind| call(STORE_HAS, &mut [which.into(), kind.into()]) as u32);
        let kind = [0, 0, 0, u64::from(TILL)];
        let tills = (0..has[1].min(MOST_TILLS)).filter_map(|till| {
            let mut about = About([0; 16]);
            about.0[0] = kind.as_ptr() as u64;
            let args = &mut [which.into(), till.into(), to(&mut about)];
            if call(STORE_READ, args) as u32 == 0 {
                return None;
            }
            let half = |at: usize| (about.0[at / 2] >> (at % 2 * 32)) as u32;
            Some([2, 3, 4, 5, 6].map(half))
        });
        Some(Store {
            which,
            state,
            has,
            tills: tills.collect(),
        })
    }
}

/// Asks the game for more money or less, as a script does. It may refuse.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn change_cash(who: u32, change: Change) {
    /// Why: "awards".
    const REASON: u32 = 0x43B7_248B;
    unsafe { ask_owned(owner_number(who), change, CASH, REASON) };
}

/// Whose list of things the main character's is.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn owner_number(who: u32) -> i32 {
    unsafe {
        let _lock = ScriptLock::take();
        owned_number(who)
    }
}

/// A thing somebody or something owns, with what is in it.
#[derive(Clone, Debug)]
pub struct Item {
    pub id: [u32; 4],
    pub what: u32,
    /// The kind of place it is in.
    pub slot: u32,
    pub amount: i64,
    pub inside: Vec<Item>,
}

impl Item {
    /// Guns lie in a boot in a place of their own.
    pub fn is_bag(&self) -> bool {
        self.slot != 0x1D27_57A5
    }
}

unsafe fn item_at(one: *const u8, deep: u8) -> Option<Item> {
    const MOST: u16 = 64;
    unsafe {
        let kind = one.add(0x38).cast::<*const u8>().read();
        if kind.is_null() {
            return None;
        }
        let [a, b] = one.add(0x20).cast::<[u64; 2]>().read();
        let list = one.add(8).cast::<*const *const u8>().read();
        let many = one.add(0x10).cast::<u16>().read();
        let inside = if deep == 0 || list.is_null() || many > MOST {
            Vec::new()
        } else {
            (0..usize::from(many))
                .map(|at| list.add(at).read())
                .filter(|i| !i.is_null())
                .filter_map(|i| item_at(i, deep - 1))
                .collect()
        };
        Some(Item {
            // Scripts have the halves the other way round.
            id: [(a >> 32) as u32, a as u32, (b >> 32) as u32, b as u32],
            what: kind.add(8).cast::<u32>().read(),
            slot: one.add(0x40).cast::<u32>().read(),
            amount: one.add(0x18).cast::<i64>().read(),
            inside,
        })
    }
}

/// The boot of a car with all that is in it, and the number of its owner.
/// `None` when the game has not given it one.
///
/// # Safety
/// `vehicle` is a living car of this frame. See `set_clock`.
pub unsafe fn boot_of(vehicle: *const u8) -> Option<(i32, Item)> {
    type Find = unsafe extern "system" fn(*const u8, *mut i32) -> *const u8;
    unsafe {
        let _lock = ScriptLock::take();
        let mut number = -1;
        let boot = game::<Find>(BOOT_OF)(vehicle, &mut number);
        if boot.is_null() || number == -1 {
            return None;
        }
        Some((number, item_at(boot, 2)?))
    }
}

/// Why, as scripts say it for things that change hands: "moved".
const MOVED: &str = "moved";

/// Asks for a new thing in another one, like a bag in a boot.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn give_item(owner: i32, what: u32, amount: u32, into: [u32; 4], slot: u32) -> bool {
    let give = Change::Give(amount as i32, into, slot);
    let why = crate::menu::number_of(MOVED);
    unsafe { ask_owned(owner, give, what, why) }
}

/// Asks for a thing to be used up.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn drop_item(owner: i32, what: u32, id: [u32; 4], amount: u32) -> bool {
    let why = crate::menu::number_of(MOVED);
    unsafe { ask_owned(owner, Change::Use(id, amount as i32), what, why) }
}

unsafe fn ask_owned(number: i32, change: Change, what: u32, why: u32) -> bool {
    // The kind of the request, where the game looks for it.
    let mut kind = [0u64; 4];
    let mut asks = [0u32; 32];
    asks[2] = why;
    let native = match change {
        Change::Give(amount, bank, slot) => {
            kind[2] = 0xD21B_3990_DF02_7728;
            asks[9] = what;
            asks[10] = amount as u32;
            asks[11..15].copy_from_slice(&bank);
            asks[15] = slot;
            // As scripts have it for one that goes into a certain place.
            asks[16] = u32::MAX;
            OWNS_ADD
        }
        Change::Use(id, amount) => {
            kind[2] = 0x5C1D_1191_FBC3_6CF7;
            asks[5] = what;
            asks[6..10].copy_from_slice(&id);
            asks[10] = amount as u32;
            OWNS_USE
        }
    };
    let way = kind.as_ptr() as u64;
    [asks[0], asks[1]] = [way as u32, (way >> 32) as u32];
    #[repr(align(16))]
    struct Request([u32; 32]);
    let request = Request(asks);
    let sent = unsafe {
        call(
            native,
            &mut [number as i64 as u64, request.0.as_ptr() as u64],
        )
    };
    std::hint::black_box((&kind, &request));
    sent as u32 != 0
}

// Read-only probes. Resolve both handles in this script step. Never store a
// perception entry, entity pointer or component across frames.
pub(crate) unsafe fn sense_observer(who: Handle) -> Option<String> {
    let [a, b] = who;
    unsafe {
        let p = person(who);
        if p.is_null() || dead(p) || !minded(who) {
            return None;
        }
        Some(format!(
            "mission={} blocked={} group={:x} armed={}",
            call(OF_MISSION, &mut [a, b]) as u8,
            call(EVENTS_BLOCKED, &mut [a, b]) as u8,
            group(who),
            call(ARMED, &mut [a, b, 4]) as u8
        ))
    }
}

pub(crate) unsafe fn sense_actor(who: Handle) -> String {
    let [a, b] = who;
    let Some(base) = (unsafe { sense_observer(who) }) else {
        return "unavailable".into();
    };
    let mut flags = Vec::new();
    for (at, label) in [
        (RUNNING_NOW, "running"),
        (SPRINTING_NOW, "sprinting"),
        (DUCKING_NOW, "ducking"),
        (SHOOTS, "shooting"),
        (IN_FIST_FIGHT, "melee"),
        (GRAPPLES, "grappling"),
        (GRAPPLED, "grabbed"),
        (CARRIES, "carrying"),
        (JACKING, "jacking"),
        (JACKED, "being-jacked"),
        (SPEAKS, "speaking"),
    ] {
        if unsafe { call(at, &mut [a, b, 0, 0]) } as u8 != 0 {
            flags.push(label);
        }
    }
    format!("{base} actions=[{}]", flags.join(","))
}

pub(crate) unsafe fn sense_pair(who: Handle, target: Handle) -> String {
    let [a, b] = who;
    let [x, y] = target;
    unsafe {
        let observer = person(who);
        let other = person(target);
        if observer.is_null() || other.is_null() || observer == other || dead(other) {
            return "unavailable".into();
        }
        // These are the two lookups used by both script queries. Hearing
        // returns zero even if there is no record, so check that separately.
        let Some(id) = number(observer) else {
            return "observer-gone".into();
        };
        let mut record = "no-manager";
        let ok = {
            let _lock = ScriptLock::take();
            hook_catch::guarded(SENSE_ENTRY, || {
                let manager = game::<unsafe extern "system" fn(u32) -> usize>(SENSES_OF)(id);
                if manager != 0 {
                    let entry = game::<unsafe extern "system" fn(usize, *const u8) -> usize>(
                        SENSE_ENTRY,
                    )(manager, other);
                    record = if entry == 0 { "absent" } else { "present" };
                }
            })
        };
        if !ok {
            return "record=probe-failed".into();
        }
        let query = |at, args: &mut [u64]| {
            let answer = call(at, args) as u8;
            if hook_catch::given_up(at) {
                255
            } else {
                answer
            }
        };
        let pair = |at| query(at, &mut [a, b, x, y, 0, 0]);
        let sight = match pair(SEE_CACHED) {
            0 => "no",
            1 => "yes",
            2 => "unknown",
            _ => "error",
        };
        let hear = match (record, pair(HEAR_TARGET)) {
            (_, 1) => "yes",
            ("present", 0) => "no",
            (_, 0) => "unknown",
            _ => "error",
        };
        let los = query(CLEAR_LINE, &mut [a, b, x, y, 17, 0]);
        let m = matrix(observer);
        let t = matrix(other);
        let origin = car::place_of(&m);
        let dest = car::place_of(&t);
        let delta = [dest[0] - origin[0], dest[1] - origin[1]];
        let dot = (delta[0] * m[1][0] + delta[1] * m[1][1]) / delta[0].hypot(delta[1]).max(0.01);
        let distance = apart(origin, dest);
        format!(
            "record={record} see={sight} hear={hear} los={los} touch={} fight={} threat_reply={} greeting={} dist={distance:.1} facing={dot:.1}",
            pair(TOUCH),
            pair(IN_COMBAT),
            pair(ANSWERS_THREAT),
            pair(ANSWERS_GREETING)
        )
    }
}
