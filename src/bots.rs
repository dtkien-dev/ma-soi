//! Bot đóng những ghế trống, cả dân lẫn sói. Bot chỉ ghi vào `Intent` như người chơi.
//!
//! Bot dân chỉ dựa vào thứ ai cũng thấy (hình sói, người bị truy nã), không đọc trộm vai.

use bevy::prelude::*;

use crate::{
    avatar::{Avatar, Form},
    clock::{Clock, Phase},
    combat::{Attack, Intent, Status, yaw_of},
    net::Server,
    round::{Role, Round, SLOTS, Stage, Table, VOTE_TIME, pick, random},
    village::{Door, HOUSES, from_house, house_of, indoors, to_house},
};

const HOUSE_CAPACITY: usize = 3;
const WANDER_TIME: f32 = 6.0;
/// Khi bỏ chạy ngoài trời, dân chạy vòng trong bán kính này.
const PLAZA: f32 = 14.0;
/// Còn từng này giây trong đêm thì sói bot bỏ săn, chuồn về quảng trường.
const RETREAT: f32 = 10.0;
/// Sói tới gần chừng này thì bot ngoài trời ném đuốc hoặc hiệu triệu.
const TOO_CLOSE: f32 = 6.0;
/// Đủ gần để tiếng hiệu triệu tới tai.
const EARSHOT: f32 = 12.0;
// Hệ số nhân với tốc độ đi bộ.
const STROLL: f32 = 0.5;
const GO_HOME: f32 = 0.9;
const FLEE: f32 = 1.25;
const PROWL: f32 = 1.2;

/// Góc để vòng quanh một ngôi nhà.
const CORNER: Vec2 = Vec2::new(4.0, 3.5);

#[derive(Component)]
pub struct Bot {
    home: usize,
    /// Đếm số lần đổi điểm dạo.
    stroll: u32,
    stroll_left: f32,
    /// Lưỡng lự trước mỗi đòn, để bot không đánh như máy.
    hesitate: f32,
    /// Giây thứ mấy của buổi họp thì bỏ phiếu.
    pub vote_at: f32,
}

impl Bot {
    pub fn new(slot: u8) -> Self {
        Self {
            home: home_for(slot, 1),
            stroll: 0,
            stroll_left: WANDER_TIME * random(),
            hesitate: 0.5,
            vote_at: 5.0 + 20.0 * random(),
        }
    }
}

pub fn plugin(app: &mut App) {
    app.add_systems(Update, think.in_set(Server::Think));
}

/// Mỗi nhà hai người; mỗi ngày dời ba nhà nên không ai ngủ cùng nhà hai đêm liền.
fn home_for(slot: u8, day: u32) -> usize {
    (slot as usize / 2 * 2 + day as usize * 3) % HOUSES
}

pub fn stroll_point(slot: u8, stroll: u32) -> Vec2 {
    let angle = (slot as u32 * 7 + stroll) as f32 * 2.399_963;
    let radius = 4.0 + 9.0 * (slot as f32 * 0.37 + stroll as f32 * 0.618).fract();
    Vec2::from_angle(angle) * radius
}

#[derive(Clone, Copy)]
enum Goal {
    Open(Vec2),
    /// Nhà và chỗ đứng bên trong.
    House(usize, Vec2),
}

/// Đích để tới chỗ `point`, dù trong nhà hay ngoài trời.
fn reach(point: Vec2) -> Goal {
    match house_of(point) {
        Some(house) => Goal::House(house, to_house(house, point)),
        None => Goal::Open(point),
    }
}

/// Đoạn thẳng `from`-`to` có cắt hình chữ nhật tâm gốc, nửa cạnh `half` không.
fn crosses_box(from: Vec2, to: Vec2, half: Vec2) -> bool {
    enters_box(from, to, half).is_some()
}

/// Đi được bao nhiêu phần đoạn đường thì chạm hộp.
fn enters_box(from: Vec2, to: Vec2, half: Vec2) -> Option<f32> {
    let path = to - from;
    let (mut enter, mut exit) = (0.0_f32, 1.0_f32);
    for axis in 0..2 {
        if path[axis].abs() < 1e-5 {
            if from[axis].abs() > half[axis] {
                return None;
            }
        } else {
            let a = (-half[axis] - from[axis]) / path[axis];
            let b = (half[axis] - from[axis]) / path[axis];
            enter = enter.max(a.min(b));
            exit = exit.min(a.max(b));
        }
    }
    (enter < exit).then_some(enter)
}

/// Điểm cần đi thẳng tới ngay lúc này để đến `goal`, có tính cửa, nhà chắn đường và cái giếng.
fn next_step(position: Vec2, goal: Goal) -> Vec2 {
    const DOORSTEP: Vec2 = Vec2::new(0.0, -4.5);
    const ENTRY: Vec2 = Vec2::new(0.0, -1.5);
    /// Hình bao ngôi nhà, cộng thêm bề ngang nhân vật.
    const HULL: Vec2 = Vec2::new(3.4, 2.9);

    if let Some(inside) = house_of(position) {
        if let Goal::House(house, spot) = goal
            && house == inside
        {
            return from_house(house, spot);
        }
        let aligned = to_house(inside, position).x.abs() < 0.4;
        return from_house(inside, if aligned { DOORSTEP } else { ENTRY });
    }
    let mut target = match goal {
        Goal::Open(point) => point,
        Goal::House(house, _) => {
            let local = to_house(house, position);
            if local.x.abs() < 0.5 && (-6.0..0.0).contains(&local.y) {
                return from_house(house, ENTRY);
            }
            from_house(house, DOORSTEP)
        }
    };
    // Nhà chắn đường: vòng qua góc của căn chắn gần nhất. Đường tới góc đó lại có thể bị căn
    // khác chắn, nên thử vài lần.
    for _ in 0..3 {
        let blocker = (0..HOUSES)
            .filter_map(|house| {
                let (from, to) = (to_house(house, position), to_house(house, target));
                enters_box(from, to, HULL).map(|enter| (house, from, to, enter))
            })
            .min_by(|a, b| a.3.total_cmp(&b.3));
        let Some((house, from, to, _)) = blocker else {
            break;
        };
        let corners = [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)]
            .map(|(x, y)| CORNER * Vec2::new(x, y));
        // Từ một góc có thể vẫn chưa thấy đích, khi đó phải tính cả góc kế tiếp.
        let rest = |corner: Vec2| {
            if !crosses_box(corner, to, HULL) {
                return corner.distance(to);
            }
            corners
                .into_iter()
                .filter(|next| !crosses_box(corner, *next, HULL) && !crosses_box(*next, to, HULL))
                .map(|next| corner.distance(next) + next.distance(to))
                .fold(f32::INFINITY, f32::min)
        };
        let corner = corners
            .into_iter()
            .filter(|corner| from.distance(*corner) > 0.5 && !crosses_box(from, *corner, HULL))
            .min_by(|a, b| {
                let length = |corner: Vec2| from.distance(corner) + rest(corner);
                length(*a).total_cmp(&length(*b))
            });
        let Some(corner) = corner else { break };
        target = from_house(house, corner);
    }
    // Đường thẳng cắt qua giếng thì đi vòng bên cạnh.
    let path = target - position;
    let along = (-position.dot(path) / path.length_squared().max(0.01)).clamp(0.0, 1.0);
    let closest = position + path * along;
    if closest.length() < 2.2 && along > 0.0 && along < 1.0 {
        let side = closest
            .try_normalize()
            .unwrap_or(path.perp().normalize_or(Vec2::X));
        return side * 3.0;
    }
    target
}

fn flee_point(position: Vec2, danger: Vec2) -> Vec2 {
    let mut away = (position - danger).normalize_or(Vec2::X);
    if position.length() > PLAZA - 2.0 && away.dot(position) > 0.0 {
        // Sát rìa thì chạy dọc theo vòng tròn, về phía xa nguy hiểm hơn.
        let tangent = position.perp().normalize();
        away = tangent * away.dot(tangent).signum();
    }
    (position + away * 4.0).clamp_length_max(PLAZA)
}

/// Người khác nhìn từ góc của bot.
struct Other {
    entity: Entity,
    slot: u8,
    at: Vec2,
    wolf_form: bool,
    packmate: bool,
}

fn nearest<'a>(others: impl Iterator<Item = &'a Other>, from: Vec2) -> Option<&'a Other> {
    others.min_by(|a, b| {
        a.at.distance_squared(from)
            .total_cmp(&b.at.distance_squared(from))
    })
}

type BotParts<'a> = (
    Entity,
    &'a Avatar,
    &'a Role,
    &'a Transform,
    &'a Status,
    &'a Attack,
    &'a mut Bot,
    &'a mut Intent,
);

fn think(
    time: Res<Time>,
    clock: Res<Clock>,
    round: Option<Single<&Round>>,
    everyone: Query<(Entity, &Avatar, &Role, &Form, &Transform)>,
    doors: Query<&Door>,
    table: Res<Table>,
    mut bots: Query<BotParts>,
) {
    let Some(round) = round else { return };
    let others: Vec<Other> = everyone
        .iter()
        .map(|(entity, avatar, role, form, body)| Other {
            entity,
            slot: avatar.0,
            at: body.translation.xz(),
            wolf_form: *form == Form::Wolf,
            packmate: *role == Role::Wolf,
        })
        .collect();
    let mut intact = [false; HOUSES];
    for door in &doors {
        intact[door.house] = door.health > 0;
    }
    let safe = |house: usize| {
        intact[house]
            && !others
                .iter()
                .any(|other| other.wolf_form && indoors(house, other.at))
    };
    let mut residents = [0; HOUSES];
    for (.., bot, _) in &bots {
        residents[bot.home] += 1;
    }
    let phase = clock.phase();

    for (me, avatar, role, body, status, attack, mut bot, mut intent) in &mut bots {
        let slot = avatar.0;
        let position = body.translation.xz();
        let side = if slot.is_multiple_of(2) { 1.5 } else { -1.5 };
        let is_wolf = *role == Role::Wolf;
        if *attack == Attack::Ready {
            bot.hesitate -= time.delta_secs();
        }
        // Nhắm hơi lệch để người chơi có cơ hội né.
        let mut strike = |bot: &mut Bot, target: Vec2, spread: f32| {
            if bot.hesitate <= 0.0 {
                bot.hesitate = 0.35 + 0.5 * random();
                let yaw = yaw_of(target - position) + (random() - 0.5) * spread;
                intent.strike = Some(yaw);
            }
        };

        let meeting = phase == Phase::Dusk && round.stage == Stage::Playing;
        let (goal, speed) = if phase == Phase::Night && is_wolf {
            let prey = nearest(others.iter().filter(|other| !other.packmate), position);
            match prey {
                Some(prey) if clock.remaining() > RETREAT && !table.sated() => {
                    let shelter = house_of(prey.at);
                    let locked =
                        shelter.filter(|&house| intact[house] && !indoors(house, position));
                    if let Some(house) = locked {
                        let local = to_house(house, position);
                        if local.x.abs() < 0.6 && (-5.4..-2.0).contains(&local.y) {
                            strike(&mut bot, from_house(house, Vec2::ZERO), 0.0);
                        }
                    } else if prey.at.distance(position) < 4.0 && shelter == house_of(position) {
                        strike(&mut bot, prey.at, 0.5);
                    }
                    (reach(prey.at), PROWL)
                }
                _ => (Goal::Open(stroll_point(slot, bot.stroll)), PROWL),
            }
        } else if phase == Phase::Night {
            let wolf = nearest(others.iter().filter(|other| other.wolf_form), position);
            let danger = wolf.map_or(Vec2::splat(1000.0), |wolf| wolf.at);
            // Đã vào nhà kín thì không ra được, nên ở yên đó, kể cả khi được hiệu triệu.
            let shut_in = house_of(position).filter(|&house| safe(house));
            if let Some(house) = shut_in {
                residents[bot.home] -= 1;
                residents[house] += 1;
                bot.home = house;
            }
            if status.rally > 0.0 && shut_in.is_none() && danger.distance(position) < 18.0 {
                // Được Kỵ sĩ hiệu triệu thì quay lại đánh sói.
                if danger.distance(position) < 1.6 {
                    strike(&mut bot, danger, 0.2);
                }
                (reach(danger), FLEE)
            } else {
                // Bị thả xuống chỗ lạ trong màn đen: chọn lại nhà gần nhất.
                if clock.blackout() || !safe(bot.home) {
                    let refuge = (0..HOUSES)
                        .filter(|&house| {
                            let room = house == bot.home || residents[house] < HOUSE_CAPACITY;
                            safe(house) && room
                        })
                        .min_by(|&a, &b| {
                            let distance =
                                |house| from_house(house, Vec2::ZERO).distance_squared(position);
                            distance(a).total_cmp(&distance(b))
                        });
                    if let Some(refuge) = refuge {
                        residents[bot.home] -= 1;
                        residents[refuge] += 1;
                        bot.home = refuge;
                    }
                }
                // Sói đang chặn cửa: nép vào góc trong, chờ nó lao vào rồi mới chạy.
                let cornered = house_of(position).filter(|&house| {
                    let at_door = to_house(house, danger);
                    house != bot.home && at_door.x.abs() < 3.0 && (-7.0..-1.0).contains(&at_door.y)
                });
                let goal = if let Some(house) = cornered {
                    Goal::House(house, Vec2::new(side * 1.3, 1.8))
                } else if safe(bot.home) {
                    Goal::House(bot.home, Vec2::new(side, 0.8))
                } else {
                    Goal::Open(flee_point(position, danger))
                };
                (goal, FLEE)
            }
        } else if meeting && (clock.elapsed() < VOTE_TIME || !round.tied.is_empty()) {
            // Đứng quanh giếng họp làng.
            let seat = Vec2::from_angle(slot as f32 * std::f32::consts::TAU / SLOTS as f32) * 5.0;
            (Goal::Open(seat), GO_HOME)
        } else if meeting && let Some(wanted) = round.wanted {
            if wanted == slot {
                let hunter = nearest(others.iter().filter(|other| other.entity != me), position);
                let danger = hunter.map_or(Vec2::ZERO, |hunter| hunter.at);
                (Goal::Open(flee_point(position, danger)), FLEE)
            } else if let Some(target) = others.iter().find(|other| other.slot == wanted) {
                if target.at.distance(position) < 1.6 {
                    strike(&mut bot, target.at, 0.4);
                }
                // Mỗi người chạy nhanh chậm khác nhau để không dính thành một cục.
                (reach(target.at), 1.1 + 0.03 * slot as f32)
            } else {
                (Goal::Open(position), 0.0)
            }
        } else if meeting {
            bot.home = home_for(slot, clock.day());
            (Goal::House(bot.home, Vec2::new(side, 0.8)), GO_HOME)
        } else {
            bot.stroll_left -= time.delta_secs();
            if bot.stroll_left <= 0.0 {
                bot.stroll_left = WANDER_TIME;
                bot.stroll += 1;
            }
            (Goal::Open(stroll_point(slot, bot.stroll)), STROLL)
        };

        // Chưa dùng được thì `combat.rs` tự bỏ qua, không tốn lượt.
        if meeting && status.tool_ready && round.wanted.is_none() {
            // Sói cũng gia cố, nếu không ai đứng nhìn cửa cũng nhận ra nó.
            if let Goal::House(house, _) = goal
                && from_house(house, Vec2::new(0.0, -2.4)).distance(position) < 3.0
            {
                intent.tool = Some(0.0);
            }
        } else if phase == Phase::Night && !is_wolf && clock.head_start().is_none() {
            let shelter = house_of(position).filter(|&house| safe(house));
            let threat = nearest(others.iter().filter(|other| other.wolf_form), position)
                .filter(|wolf| shelter.is_none() && wolf.at.distance(position) < TOO_CLOSE);
            // Đêm mà còn hình người thì chắc chắn là dân.
            let friends = || {
                let human = |other: &&Other| other.entity != me && !other.wolf_form;
                others.iter().filter(human)
            };
            if let Some(wolf) = threat
                && status.tool_ready
                && bot.hesitate <= 0.0
            {
                bot.hesitate = 0.35 + 0.5 * random();
                intent.tool = Some(yaw_of(wolf.at - position) + (random() - 0.5) * 0.4);
            }
            match role {
                _ if !status.skill_ready => {}
                Role::Knight if threat.is_some() => {
                    let near = |friend: &&Other| friend.at.distance(position) < EARSHOT;
                    if friends().filter(near).count() >= 2 {
                        intent.skill = Some(0.0);
                    }
                }
                // Không có ai trước mặt thì tự che mình.
                Role::Guard => {
                    let ward = nearest(friends(), position);
                    intent.skill = Some(ward.map_or(0.0, |ward| yaw_of(ward.at - position)));
                }
                // Soi xong phải đứng yên nên chờ vào nhà đã.
                Role::Seer if shelter.is_some() => {
                    let unknown =
                        |slot: &u8| *slot != avatar.0 && table.seen[*slot as usize].is_none();
                    intent.look = pick(others.iter().map(|other| other.slot).filter(unknown));
                }
                _ => {}
            }
        }

        let path = next_step(position, goal) - position;
        intent.direction = if path.length() > 0.3 {
            path.normalize()
        } else {
            Vec2::ZERO
        };
        intent.speed = speed;
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Mọi chỗ bot đặt chân khi đi giữa các chỗ trốn và quảng trường, hoặc vòng quanh một ngôi nhà.
    pub fn footsteps() -> Vec<Vec2> {
        let mut spots: Vec<Vec2> = (0..8).map(|i| Vec2::from_angle(i as f32) * PLAZA).collect();
        for house in 0..HOUSES {
            // Chỗ ngủ và góc nép khi sói chặn cửa, xem `think`.
            for spot in [(1.5, 0.8), (-1.5, 0.8), (1.95, 1.8), (-1.95, 1.8)] {
                spots.push(from_house(house, spot.into()));
            }
        }
        let mut steps = vec![];
        for (start, goal) in spots
            .iter()
            .flat_map(|a| spots.iter().map(move |b| (*a, *b)))
        {
            // Mỗi bot luôn trốn ở một bên nhà nên không có ai băng ngang phòng.
            let home = house_of(start);
            let side = |spot| home.map(|house| to_house(house, spot).x > 0.0);
            if home.is_some() && home == house_of(goal) && side(start) != side(goal) {
                continue;
            }
            let mut at = start;
            for _ in 0..1000 {
                steps.push(at);
                if at.distance(goal) < 0.1 {
                    break;
                }
                at += (next_step(at, reach(goal)) - at).clamp_length_max(0.1);
            }
        }
        for house in 0..HOUSES {
            let corners = [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)]
                .map(|(x, y)| CORNER * Vec2::new(x, y));
            for i in 0..400 {
                let along = i as f32 / 100.0;
                let (from, to) = (corners[i / 100], corners[(i / 100 + 1) % 4]);
                steps.push(from_house(house, from.lerp(to, along.fract())));
            }
        }
        steps
    }

    #[test]
    fn nobody_sleeps_in_the_same_house_twice_and_houses_are_not_overcrowded() {
        for day in 1..20 {
            let homes: Vec<_> = (0..SLOTS).map(|slot| home_for(slot, day)).collect();
            for (slot, home) in homes.iter().enumerate() {
                assert_ne!(*home, home_for(slot as u8, day + 1));
                assert!(homes.iter().filter(|h| *h == home).count() <= HOUSE_CAPACITY);
            }
        }
    }

    #[test]
    fn paths_reach_their_goal_from_anywhere_without_crossing_walls() {
        for start in 0..60 {
            let mut at = Vec2::from_angle(start as f32) * (3.0 + start as f32 * 0.7);
            if house_of(at).is_some() {
                continue;
            }
            for goal in [Goal::House(3, Vec2::ZERO), Goal::Open(Vec2::new(30.0, 8.0))] {
                let target = match goal {
                    Goal::House(house, spot) => from_house(house, spot),
                    Goal::Open(point) => point,
                };
                let arrived = (0..4000).any(|_| {
                    at += (next_step(at, goal) - at).clamp_length_max(0.08);
                    if let Some(house) = house_of(at) {
                        let local = to_house(house, at);
                        let in_wall = (-2.5..-2.3).contains(&local.y) && local.x.abs() > 0.8;
                        assert!(!in_wall, "xuyên tường: {local}");
                    }
                    at.distance(target) < 0.4
                });
                assert!(arrived, "xuất phát {start} kẹt tại {at}");
            }
        }
    }
}
