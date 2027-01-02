//! Ván chơi: chia vai, họp làng, truy nã, thắng thua và chỗ ngồi của người chơi.

use std::hash::{BuildHasher, Hasher, RandomState};

use avian3d::prelude::{CoefficientCombine, Friction};
use bevy::{platform::collections::HashMap, prelude::*};
use bevy_replicon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    avatar::{Avatar, Blood, ControlsConfig, Corpse, Pose, body, name},
    bots::{Bot, stroll_point},
    clock::{Clock, Phase},
    combat::{Attack, Intent, LastShot, MAX_HEALTH, Status},
    net::{Mode, News, Order, Server, You},
    sound::{Noise, Sound},
    village::{CLEARING, DOOR_HEALTH, Door, HOUSES, open_ground},
};

pub const SLOTS: u8 = 8;
const WOLVES: usize = 2;
/// Cả bầy chỉ ăn được từng này người mỗi đêm.
const KILLS_PER_NIGHT: u32 = 1;
/// Đêm còn lại bao lâu sau khi bầy đã ăn. Lâu hơn hẳn thời gian nhỏ máu, để chỗ vệt máu dừng không
/// phải là chỗ sói hóa lại thành người.
pub const AFTER_FEAST: f32 = 20.0;
/// Hoàng hôn 90 giây: họp làng, truy nã, rồi còn lại để về nhà.
pub const VOTE_TIME: f32 = 30.0;
/// Hòa phiếu thì Trưởng làng được chọn tới lúc này.
pub const CHOICE_END: f32 = 40.0;
/// Trưởng làng chọn trễ bao nhiêu thì truy nã cũng hết trễ bấy nhiêu.
pub const HUNT_END: f32 = 65.0;
/// Giây thứ mấy của buổi họp thì bot Trưởng làng chọn, để người xem kịp thấy ai đang hòa.
const BOT_CHOICE: f32 = VOTE_TIME + 4.0;
/// Hết giờ bỏ phiếu hoặc giờ chọn thì chừng này giây sau phím số vẫn chưa phải là tố cáo.
const LATE_VOTE: f32 = 2.0;
/// Đủ từng này phiếu là truy nã được, dù chưa quá nửa làng.
const VOTES_NEEDED: usize = 3;
/// Hòa thì Trưởng làng còn phải chọn nữa, nên mỗi người chỉ cần từng này phiếu.
const TIE_VOTES: usize = 2;
/// Người bị truy nã được thêm máu để còn cơ hội chạy.
const WANTED_HEALTH: u8 = 9;
const OVER_TIME: f32 = 15.0;
/// Tố cáo hoặc gõ cửa hồn ma xong thì phải chờ chừng này giây.
const SPEAK_GAP: f32 = 5.0;
/// Bot nghe theo lá phiếu của người thật với xác suất này.
const FOLLOW_HUMAN: f32 = 0.25;
/// Nhiều nhất từng này bot có vai đặc biệt.
const BOT_SPECIALS: usize = 2;
/// Đầu đêm hai người bất kỳ được thả cách nhau ít nhất chừng này (m).
pub const ELBOW_ROOM: f32 = 7.0;

#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Wolf,
    Villager,
    Knight,
    Seer,
    Guard,
    Witch,
    Hunter,
}

impl Role {
    const SPECIAL: [Role; 5] = [
        Role::Knight,
        Role::Seer,
        Role::Guard,
        Role::Witch,
        Role::Hunter,
    ];
    /// Những vai mà `bots.rs` biết dùng.
    const FOR_BOTS: [Role; 3] = [Role::Knight, Role::Seer, Role::Guard];

    pub fn name(self) -> &'static str {
        match self {
            Role::Wolf => "Ma sói",
            Role::Villager => "Dân làng",
            Role::Knight => "Kỵ sĩ",
            Role::Seer => "Tiên tri",
            Role::Guard => "Bảo vệ",
            Role::Witch => "Phù thủy",
            Role::Hunter => "Thợ săn",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub enum Stage {
    /// Chờ chủ phòng bắt đầu.
    #[default]
    Lobby,
    Playing,
    Over {
        village_won: bool,
    },
}

/// Trạng thái ván mà ai cũng được biết. Chỉ có một, server tạo ra.
#[derive(Component, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Round {
    pub clock: f32,
    pub stage: Stage,
    /// Người thật còn sống, và bao nhiêu người trong số đó muốn bỏ qua ngày.
    pub humans: u8,
    pub ready: u8,
    pub doors: [u8; HOUSES],
    /// Tổng số phiếu của từng ghế. Phiếu kín nên ai bầu ai chỉ nằm trong `Table`.
    pub votes: [u8; SLOTS as usize],
    pub wanted: Option<u8>,
    /// Chức công khai, bốc thăm không kể vai nên có thể là sói.
    pub mayor: Option<u8>,
    /// Những người hòa phiếu đang chờ Trưởng làng chọn; trống là không phải chờ ai.
    pub tied: Vec<u8>,
    /// Vai đã lộ: người chết, hoặc tất cả khi hết ván.
    pub roles: [Option<Role>; SLOTS as usize],
}

/// Nhân vật do người thật điều khiển.
///
/// Không có ma sát, nếu không người đi chéo vào tường bị rít lại còn nửa tốc độ. Bot vẫn giữ ma
/// sát: bỏ đi thì bot dân chạy thoát dễ hơn hẳn và lệch cân bằng (dân thắng 35/48 ván, trước là 47/96).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[require(Friction = Friction::ZERO.with_combine_rule(CoefficientCombine::Min))]
pub struct Human(pub ClientId);

/// Sổ tay của server, không gửi cho ai.
#[derive(Resource, Default)]
pub struct Table {
    pub seats: Vec<ClientId>,
    /// Số người bầy sói đã cắn chết đêm nay.
    pub kills: u32,
    ready: Vec<ClientId>,
    over_left: f32,
    /// Giây thứ mấy của hoàng hôn thì hết truy nã.
    hunt_end: f32,
    /// Giây thứ mấy của hoàng hôn thì phím số hết là lá phiếu hoặc lựa chọn của Trưởng làng.
    closed: f32,
    phase: Option<Phase>,
    /// Ghế nào bỏ phiếu cho ghế nào.
    pub votes: [Option<u8>; SLOTS as usize],
    /// Người mà bot nghi ngờ hôm nay.
    pub suspect: Option<u8>,
    told: HashMap<ClientId, You>,
    /// Lần cuối mỗi người lên tiếng cho cả làng nghe.
    spoke: HashMap<ClientId, f32>,
    /// Kết quả soi của Tiên tri. Mỗi ván chỉ có một Tiên tri nên không cần ghi của ai; giữ ở đây thay
    /// vì trên nhân vật để chết rồi được cứu vẫn còn nhớ.
    pub seen: [Option<bool>; SLOTS as usize],
    /// Ghế của những người đã rời phòng trong ván này, người rời sau cùng ở cuối.
    vacated: Vec<u8>,
}

impl Table {
    pub fn sated(&self) -> bool {
        self.kills >= KILLS_PER_NIGHT
    }

    /// Ghi nhận luôn nếu được, để không ai bấm liên tục làm trôi hết tin của cả làng.
    fn may_speak(&mut self, client: ClientId, now: f32) -> bool {
        let last = self.spoke.get(&client);
        let ready = last.is_none_or(|last| (now - last).abs() > SPEAK_GAP);
        if ready {
            self.spoke.insert(client, now);
        }
        ready
    }
}

/// Vai người chơi chọn khi chơi một mình.
#[derive(Resource, Default)]
pub struct Wish(pub Option<Role>);

#[derive(Event)]
pub struct Revive {
    pub corpse: Entity,
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Table>()
        .init_resource::<Wish>()
        .add_systems(
            Update,
            open_table
                .in_set(Server::Think)
                .run_if(not(any_with_component::<Round>)),
        )
        .add_systems(
            Update,
            (
                hear_orders,
                run_stage,
                elect,
                change_phase,
                bots_vote,
                bot_mayor,
                judge,
                publish,
                inform,
            )
                .chain()
                .in_set(Server::Judge),
        )
        .add_observer(revive)
        .add_observer(sit_down)
        .add_observer(stand_up);
}

pub fn tell(client: ClientId, text: String) -> ToClients<News> {
    ToClients {
        targets: SendTargets::Single(client),
        message: News(text),
    }
}

pub fn tell_all(text: String) -> ToClients<News> {
    ToClients {
        targets: SendTargets::All,
        message: News(text),
    }
}

/// Số ngẫu nhiên trong [0, 1), lấy từ hạt giống ngẫu nhiên của thư viện chuẩn.
pub fn random() -> f32 {
    (RandomState::new().build_hasher().finish() >> 40) as f32 / (1 << 24) as f32
}

pub fn shuffle<T>(items: &mut [T]) {
    for i in (1..items.len()).rev() {
        items.swap(i, (random() * (i + 1) as f32) as usize);
    }
}

/// Một phần tử ngẫu nhiên.
pub fn pick<T>(items: impl Iterator<Item = T>) -> Option<T> {
    let mut items: Vec<T> = items.collect();
    shuffle(&mut items);
    items.into_iter().next()
}

/// Các chỗ trống ngẫu nhiên, cách xa nhau. Bãi trống rộng gần 1.400 m², bảy người chỉ chiếm chưa tới
/// 1.100 m² nên luôn tìm được chỗ cho người thứ tám.
pub fn scatter(count: usize) -> Vec<Vec2> {
    let mut spots: Vec<Vec2> = vec![];
    while spots.len() < count {
        let at = (Vec2::new(random(), random()) * 2.0 - 1.0) * CLEARING;
        if open_ground(at) && spots.iter().all(|spot| spot.distance(at) > ELBOW_ROOM) {
            spots.push(at);
        }
    }
    // Chỗ chọn sau phải né chỗ chọn trước, nên thứ tự cũng không được nói lên điều gì.
    shuffle(&mut spots);
    spots
}

fn open_table(mut commands: Commands, mut table: ResMut<Table>) {
    table.seats.insert(0, ClientId::Server);
    commands.spawn((Replicated, Round::default()));
}

/// Vai của từng ghế. `humans[i]` là ghế của người thật thứ i.
fn deal(humans: &[u8], wish: Option<Role>) -> [Role; SLOTS as usize] {
    let mut roles = [Role::Villager; SLOTS as usize];
    let mut slots: Vec<u8> = (0..SLOTS).collect();
    shuffle(&mut slots);
    if let (Some(wish), Some(&me)) = (wish, humans.first()) {
        // Người chơi đứng đầu hàng nếu muốn làm sói, cuối hàng nếu không.
        slots.retain(|slot| *slot != me);
        slots.insert(if wish == Role::Wolf { 0 } else { slots.len() }, me);
    }
    for slot in &slots[..WOLVES] {
        roles[*slot as usize] = Role::Wolf;
    }
    let mut specials = Role::SPECIAL.to_vec();
    shuffle(&mut specials);
    for &human in humans {
        if roles[human as usize] == Role::Villager {
            roles[human as usize] = wish.or_else(|| specials.pop()).unwrap_or(Role::Villager);
        }
    }
    specials.retain(|role| Role::FOR_BOTS.contains(role) && !roles.contains(role));
    specials.truncate(BOT_SPECIALS);
    for slot in slots {
        if roles[slot as usize] == Role::Villager && !humans.contains(&slot) {
            roles[slot as usize] = specials.pop().unwrap_or(Role::Villager);
        }
    }
    roles
}

fn spawn_avatar(
    commands: &mut Commands,
    configs: &mut Assets<ControlsConfig>,
    slot: u8,
    role: Role,
    status: Status,
    human: Option<Human>,
    at: Vec2,
    yaw: f32,
) {
    let mut avatar = commands.spawn((
        Replicated,
        Avatar(slot),
        role,
        status,
        Intent::default(),
        Attack::default(),
        Transform::from_xyz(at.x, 1.0, at.y).with_rotation(Quat::from_rotation_y(yaw)),
        body(configs, role == Role::Wolf),
    ));
    match human {
        Some(human) => avatar.insert(human),
        None => avatar.insert(Bot::new(slot)),
    };
}

fn hear_orders(
    mut orders: MessageReader<FromClient<Order>>,
    clock: Res<Clock>,
    mut round: Single<&mut Round>,
    mut table: ResMut<Table>,
    avatars: Query<(&Avatar, &Transform, Option<&Human>, &Role)>,
    mut news: MessageWriter<ToClients<News>>,
    mut noises: MessageWriter<ToClients<Sound>>,
) {
    let table = &mut *table;
    for FromClient { client_id, message } in orders.read() {
        let body = avatars
            .iter()
            .find(|(_, _, human, _)| human.is_some_and(|human| human.0 == *client_id));
        let me = body.map(|(avatar, ..)| avatar.0);
        let night = clock.phase() == Phase::Night;
        match (*message, me) {
            (Order::Vote(target), _) if target < SLOTS && round.stage == Stage::Playing => {
                let voting = clock.phase() == Phase::Dusk && clock.elapsed() < VOTE_TIME;
                let late = clock.elapsed() - table.closed;
                let late = clock.phase() == Phase::Dusk && (0.0..LATE_VOTE).contains(&late);
                let refusal = match me {
                    None => "Bạn không còn trong ván nên không bỏ phiếu được.".into(),
                    // Tiên tri đang soi, `use_skills` lo và tự trả lời.
                    Some(_) if night && body.is_some_and(|body| *body.3 == Role::Seer) => continue,
                    Some(me) if !round.tied.is_empty() => {
                        if round.mayor != Some(me) {
                            "Đang hòa phiếu, chỉ Trưởng làng được chọn.".into()
                        } else if !round.tied.contains(&target) {
                            format!("{} không nằm trong những người hòa phiếu.", name(target))
                        } else {
                            // Còn đúng một người thì `judge` truy nã ngay.
                            round.tied = vec![target];
                            continue;
                        }
                    }
                    Some(_) if late => "Đã hết giờ bỏ phiếu.".into(),
                    Some(_) if !avatars.iter().any(|(avatar, ..)| avatar.0 == target) => {
                        format!("{} đã chết, hãy chọn người khác.", name(target))
                    }
                    Some(me) if voting => {
                        table.votes[me as usize] = Some(target);
                        continue;
                    }
                    Some(_) if night || clock.blackout() => "Ban đêm không tố cáo được.".into(),
                    Some(me) if me == target => "Không thể tự tố cáo mình.".into(),
                    Some(_) if !table.may_speak(*client_id, clock.0) => {
                        "Bạn vừa lên tiếng, chờ vài giây đã.".into()
                    }
                    Some(me) => {
                        news.write(tell_all(format!(
                            "{}: \"Tôi nghi {} là sói!\"",
                            name(me),
                            name(target)
                        )));
                        continue;
                    }
                };
                news.write(tell(*client_id, refusal));
            }
            // Người chết đã thấy ai hóa sói, nên ban ngày mà gõ được thì chỉ điểm được sói.
            (Order::Haunt(_), None) if !night && round.stage == Stage::Playing => {
                news.write(tell(
                    *client_id,
                    "Hồn ma chỉ gõ cửa được vào ban đêm.".into(),
                ));
            }
            (Order::Haunt(target), None) if night && !clock.blackout() => {
                if let Some((_, body, ..)) = avatars.iter().find(|(avatar, ..)| avatar.0 == target)
                    && table.may_speak(*client_id, clock.0)
                {
                    noises.write(Noise::Ghost.at(body.translation));
                }
            }
            (Order::Ready, _) if round.stage == Stage::Playing && clock.phase() != Phase::Day => {
                news.write(tell(*client_id, "Chỉ bỏ qua được ban ngày.".into()));
            }
            (Order::Ready, _) if !table.ready.contains(client_id) => table.ready.push(*client_id),
            _ => {}
        }
    }
}

fn run_stage(
    time: Res<Time>,
    mode: Res<Mode>,
    wish: Res<Wish>,
    mut clock: ResMut<Clock>,
    mut round: Single<&mut Round>,
    mut table: ResMut<Table>,
    mut configs: ResMut<Assets<ControlsConfig>>,
    avatars: Query<(&Avatar, &Role, Option<&Human>)>,
    leftovers: Query<Entity, Or<(With<Avatar>, With<Corpse>, With<Blood>)>>,
    mut doors: Query<&mut Door>,
    mut news: MessageWriter<ToClients<News>>,
    mut noises: MessageWriter<ToClients<Sound>>,
    mut commands: Commands,
) {
    let mut set_up = |table: &mut Table, roles: Option<[Role; SLOTS as usize]>, slots: &[u8]| {
        for entity in &leftovers {
            commands.entity(entity).despawn();
        }
        for mut door in &mut doors {
            door.health = DOOR_HEALTH;
        }
        table.ready.clear();
        table.kills = 0;
        table.phase = None;
        table.suspect = None;
        table.seen = default();
        table.votes = default();
        table.vacated.clear();
        for slot in 0..SLOTS {
            let human = slots
                .iter()
                .position(|&taken| taken == slot)
                .map(|seat| Human(table.seats[seat]));
            let role = roles.map_or(Role::Villager, |roles| roles[slot as usize]);
            let at = stroll_point(slot, 0);
            let status = Status::new(role);
            spawn_avatar(
                &mut commands,
                &mut configs,
                slot,
                role,
                status,
                human,
                at,
                0.0,
            );
        }
    };
    let mut slots: Vec<u8> = (0..SLOTS).collect();
    shuffle(&mut slots);
    slots.truncate(table.seats.len());

    match round.stage {
        Stage::Lobby => {
            let start = *mode == Mode::Solo || table.ready.contains(&ClientId::Server);
            if start {
                let wish = wish.0.filter(|_| *mode == Mode::Solo);
                set_up(&mut table, Some(deal(&slots, wish)), &slots);
                clock.0 = 0.0;
                **round = Round {
                    stage: Stage::Playing,
                    ..default()
                };
                news.write(tell_all("Ván mới bắt đầu. Trong làng có 2 ma sói!".into()));
            } else if avatars.is_empty() {
                clock.0 = 0.0;
                **round = Round::default();
                set_up(&mut table, None, &slots);
            }
        }
        Stage::Playing => {
            let wolves = avatars
                .iter()
                .filter(|(_, role, _)| **role == Role::Wolf)
                .count();
            let others = avatars.iter().count() - wolves;
            if wolves == 0 || wolves >= others {
                for (avatar, role, _) in &avatars {
                    round.roles[avatar.0 as usize] = Some(*role);
                }
                round.wanted = None;
                round.tied.clear();
                round.stage = Stage::Over {
                    village_won: wolves == 0,
                };
                table.over_left = OVER_TIME;
                table.ready.clear();
                noises.write(if wolves == 0 { Noise::Win } else { Noise::Howl }.everywhere());
                return;
            }
            // Mọi người thật còn sống đều bấm sẵn sàng thì bỏ qua phần còn lại của ngày.
            let waiting = avatars
                .iter()
                .filter_map(|(.., human)| human)
                .filter(|human| !table.ready.contains(&human.0))
                .count();
            if clock.phase() == Phase::Day && waiting == 0 && !table.ready.is_empty() {
                clock.hurry(0.0);
            }
        }
        Stage::Over { .. } => {
            table.over_left -= time.delta_secs();
            if table.over_left <= 0.0 || table.ready.contains(&ClientId::Server) {
                table.ready.clear();
                for entity in &leftovers {
                    commands.entity(entity).despawn();
                }
                clock.0 = 0.0;
                **round = Round::default();
            }
        }
    }
}

/// Bốc Trưởng làng đầu ván và mỗi khi người cũ chết (`on_die` bỏ trống chức).
fn elect(
    mut round: Single<&mut Round>,
    avatars: Query<&Avatar>,
    mut news: MessageWriter<ToClients<News>>,
) {
    if round.stage != Stage::Playing || round.mayor.is_some() {
        return;
    }
    if let Some(mayor) = pick(avatars.iter().map(|avatar| avatar.0)) {
        round.mayor = Some(mayor);
        news.write(tell_all(format!(
            "Làng bốc thăm: {} làm Trưởng làng.",
            name(mayor)
        )));
    }
}

fn change_phase(
    mut clock: ResMut<Clock>,
    round: Single<&Round>,
    mut table: ResMut<Table>,
    // Cả xác, để người được cứu sau đó vẫn có lượt của ngày mới.
    mut bodies: Query<(&Role, &mut Status, Option<&Avatar>)>,
    blood: Query<Entity, With<Blood>>,
    mut doors: Query<&mut Door>,
    mut news: MessageWriter<ToClients<News>>,
    mut noises: MessageWriter<ToClients<Sound>>,
    mut commands: Commands,
) {
    if round.stage != Stage::Playing {
        return;
    }
    let phase = clock.phase();
    // Sói no thì đêm kết thúc sớm, chừa vài giây để chuồn khỏi hiện trường.
    if phase == Phase::Night && table.sated() {
        clock.hurry(AFTER_FEAST);
    }
    if table.phase.replace(phase) == Some(phase) {
        return;
    }
    // Xóa ở mọi pha: để sót tới sáng hôm sau thì `run_stage` tua mất cả ngày trước khi chiêu được nạp lại.
    table.ready.clear();
    match phase {
        Phase::Day => {
            for (role, mut status, _) in &mut bodies {
                // Mỗi loại bình của Phù thủy chỉ dùng được một lần cả ván.
                status.skill_ready |= *role != Role::Witch;
                status.tool_ready = true;
            }
        }
        Phase::Dusk => {
            for mark in &blood {
                commands.entity(mark).despawn();
            }
            for (_, mut status, _) in &mut bodies {
                status.stained = false;
            }
            table.votes = default();
            table.closed = VOTE_TIME;
            table.kills = 0;
            noises.write(Noise::Bell.everywhere());
            news.write(tell_all("Họp làng! Bấm số 1-8 để bỏ phiếu.".into()));
            // Bot có lúc đoán đúng, có lúc đổ oan; ngày sau tinh hơn ngày trước.
            let right = random() < 0.35 + 0.1 * clock.day().min(4) as f32;
            table.suspect = pick(
                bodies
                    .iter()
                    .filter(|(role, ..)| (**role == Role::Wolf) == right)
                    .filter_map(|(.., avatar)| avatar.map(|avatar| avatar.0)),
            );
        }
        Phase::Night => {
            noises.write(Noise::Howl.everywhere());
            for (role, mut status, _) in &mut bodies {
                status.shield |= *role == Role::Knight;
                status.tool_ready = true;
            }
        }
        Phase::Dawn => {
            noises.write(Noise::Rooster.everywhere());
            for (_, mut status, _) in &mut bodies {
                status.shield = false;
                // Về hình người mà còn nhỏ máu hay chạy chậm vì đuốc thì ai nhìn cũng biết là sói.
                status.bloody = 0.0;
                status.slow = 0.0;
            }
            for mut door in &mut doors {
                door.health = DOOR_HEALTH;
            }
            if table.kills == 0 {
                news.write(tell_all("Đêm qua sói không cắn được ai.".into()));
            }
        }
    }
}

fn bots_vote(
    clock: Res<Clock>,
    round: Single<&Round>,
    mut table: ResMut<Table>,
    avatars: Query<(&Avatar, &Role, Option<&Bot>)>,
) {
    if round.stage != Stage::Playing || clock.phase() != Phase::Dusk || clock.elapsed() >= VOTE_TIME
    {
        return;
    }
    // Phiếu của người thật thuyết phục được bot.
    let human_choice = avatars
        .iter()
        .filter(|(.., bot)| bot.is_none())
        .filter_map(|(avatar, ..)| table.votes[avatar.0 as usize])
        .next();
    for (avatar, role, bot) in &avatars {
        let Some(bot) = bot else { continue };
        let me = avatar.0;
        if table.votes[me as usize].is_some() || clock.elapsed() < bot.vote_at {
            continue;
        }
        // Chỉ Tiên tri được dựa vào kết quả soi.
        let seen = |slot: u8| table.seen[slot as usize].filter(|_| *role == Role::Seer);
        // Người bị nghi có thể đã chết, và sói không bầu đồng bọn.
        let allowed = |slot: &u8| {
            *slot != me
                && seen(*slot) != Some(false)
                && avatars.iter().any(|(avatar, other, _)| {
                    avatar.0 == *slot && !(*role == Role::Wolf && *other == Role::Wolf)
                })
        };
        let choice = (0..SLOTS)
            .find(|slot| seen(*slot) == Some(true) && allowed(slot))
            .or(human_choice.filter(|_| random() < FOLLOW_HUMAN))
            .or(table.suspect.filter(|_| random() < 0.7))
            .filter(allowed)
            .or_else(|| pick(avatars.iter().map(|(avatar, ..)| avatar.0).filter(allowed)));
        table.votes[me as usize] = choice;
    }
}

fn bot_mayor(
    clock: Res<Clock>,
    mut round: Single<&mut Round>,
    table: Res<Table>,
    bots: Query<(&Avatar, &Role), With<Bot>>,
    avatars: Query<(&Avatar, &Role)>,
) {
    if round.tied.is_empty() || clock.elapsed() < BOT_CHOICE {
        return;
    }
    let Some((me, role)) = bots
        .iter()
        .find(|(avatar, _)| Some(avatar.0) == round.mayor)
    else {
        return;
    };
    let mate = |slot: u8| {
        *role == Role::Wolf
            && avatars
                .iter()
                .any(|(avatar, other)| avatar.0 == slot && *other == Role::Wolf)
    };
    let others = |slot: &u8| *slot != me.0 && !mate(*slot);
    let choice = table.votes[me.0 as usize]
        .filter(|slot| round.tied.contains(slot) && others(slot))
        .or_else(|| pick(round.tied.iter().copied().filter(others)))
        .or_else(|| pick(round.tied.iter().copied()));
    round.tied = choice.into_iter().collect();
}

fn tally(votes: &[Option<u8>]) -> [u8; SLOTS as usize] {
    let mut counts = [0; SLOTS as usize];
    for vote in votes.iter().flatten() {
        counts[*vote as usize] += 1;
    }
    counts
}

/// Những người cùng nhiều phiếu nhất, trống nếu không đủ phiếu. Làng còn ít người thì chỉ cần quá nửa,
/// nếu không hai người dân cuối cùng chẳng bao giờ truy nã được con sói còn lại.
fn leaders(votes: &[Option<u8>], alive: usize) -> Vec<u8> {
    let counts = tally(votes);
    let most = counts.into_iter().max().unwrap_or(0);
    let leaders: Vec<u8> = (0..SLOTS)
        .filter(|slot| counts[*slot as usize] == most)
        .collect();
    let needed = if leaders.len() > 1 {
        TIE_VOTES
    } else {
        VOTES_NEEDED.min(alive / 2 + 1)
    };
    if usize::from(most) < needed {
        return vec![];
    }
    leaders
}

fn judge(
    clock: Res<Clock>,
    mut table: ResMut<Table>,
    mut round: Single<&mut Round>,
    mut decided: Local<Option<u32>>,
    mut avatars: Query<(&Avatar, &mut Status)>,
    mut news: MessageWriter<ToClients<News>>,
    mut noises: MessageWriter<ToClients<Sound>>,
) {
    if round.stage != Stage::Playing {
        *decided = None;
        return;
    }
    let dusk = clock.phase() == Phase::Dusk;
    let now = clock.elapsed();
    if let Some(wanted) = round.wanted {
        let hunting = dusk && now < table.hunt_end;
        let target = avatars.iter_mut().find(|(avatar, _)| avatar.0 == wanted);
        if let (Some((_, mut status)), false) = (target, hunting) {
            status.health = status.health.min(MAX_HEALTH);
            news.write(tell_all(format!(
                "{} thoát được, làng tha cho.",
                name(wanted)
            )));
            round.wanted = None;
        } else if !avatars.iter().any(|(avatar, _)| avatar.0 == wanted) {
            round.wanted = None;
        }
    }
    if dusk && now >= VOTE_TIME && *decided != Some(clock.day()) {
        *decided = Some(clock.day());
        round.tied = leaders(&table.votes, avatars.iter().count());
        match (&round.tied[..], round.mayor) {
            ([], _) => {
                news.write(tell_all("Làng không thống nhất được, về nhà thôi.".into()));
            }
            ([_, _, ..], Some(mayor)) => {
                let names: Vec<_> = round.tied.iter().map(|slot| name(*slot)).collect();
                news.write(tell_all(format!(
                    "Hòa phiếu: {}. Trưởng làng {} có {} giây để chọn.",
                    names.join(", "),
                    name(mayor),
                    CHOICE_END - VOTE_TIME
                )));
            }
            _ => {}
        }
    }
    if !round.tied.is_empty() {
        table.closed = now;
    }
    match round.tied[..] {
        [] => {}
        [wanted] if dusk => {
            round.tied.clear();
            round.wanted = Some(wanted);
            table.hunt_end = now + HUNT_END - VOTE_TIME;
            for (avatar, mut status) in &mut avatars {
                if avatar.0 == wanted {
                    status.health = WANTED_HEALTH;
                }
            }
            noises.write(Noise::Horn.everywhere());
            news.write(tell_all(format!(
                "TRUY NÃ {}! Cả làng được đánh.",
                name(wanted)
            )));
        }
        _ if !dusk || now >= CHOICE_END => {
            round.tied.clear();
            news.write(tell_all("Trưởng làng không chọn ai, về nhà thôi.".into()));
        }
        _ => {}
    }
}

fn publish(
    clock: Res<Clock>,
    table: Res<Table>,
    doors: Query<&Door>,
    humans: Query<&Human, With<Avatar>>,
    mut round: Single<&mut Round>,
) {
    let mut now = Round::clone(&round);
    now.clock = clock.0;
    let ready = |human: &&Human| table.ready.contains(&human.0);
    now.humans = humans.iter().count() as u8;
    now.ready = humans.iter().filter(ready).count() as u8;
    // Hết giờ bỏ phiếu thì để yên tới buổi họp sau: ai chết hay rời ghế lúc đó mà tổng giảm đi thì lộ người ấy
    // đã bầu ai.
    if clock.phase() == Phase::Dusk && clock.elapsed() < VOTE_TIME {
        now.votes = tally(&table.votes);
    }
    for door in &doors {
        now.doors[door.house] = door.health;
    }
    round.set_if_neq(now);
}

/// Gửi riêng cho từng người vai và tình trạng của chính họ, chỉ khi có thay đổi.
fn inform(
    round: Single<&Round>,
    mut table: ResMut<Table>,
    avatars: Query<(
        &Avatar,
        &Role,
        &Status,
        &Attack,
        Option<&Human>,
        Option<&LastShot>,
    )>,
    // Cả xác: Tiên tri đã chết vẫn nhớ mình soi được gì.
    owners: Query<(&Human, &Role)>,
    mut messages: MessageWriter<ToClients<You>>,
) {
    let pack: Vec<u8> = avatars
        .iter()
        .filter(|(_, role, ..)| **role == Role::Wolf)
        .map(|(avatar, ..)| avatar.0)
        .collect();
    let table = &mut *table;
    for client in &table.seats {
        let mine = avatars
            .iter()
            .find(|(.., human, _)| human.is_some_and(|human| human.0 == *client));
        let mut you = mine.map_or(
            You::default(),
            |(avatar, role, status, attack, _, last_shot)| {
                let playing = round.stage != Stage::Lobby;
                You {
                    slot: Some(avatar.0),
                    role: playing.then_some(*role),
                    pack: if playing && *role == Role::Wolf {
                        pack.clone()
                    } else {
                        default()
                    },
                    health: status.health,
                    shield: status.shield && *role == Role::Knight,
                    stunned: matches!(attack, Attack::Recovering(_)),
                    skill_ready: status.skill_ready,
                    tool_ready: status.tool_ready,
                    poison_ready: status.poison_ready,
                    last_shot: last_shot.is_some_and(|shot| !shot.fired),
                    bloody: status.stained,
                    seen: default(),
                    vote: table.votes[avatar.0 as usize],
                }
            },
        );
        if owners
            .iter()
            .any(|(human, role)| human.0 == *client && *role == Role::Seer)
        {
            you.seen = table.seen;
        }
        if table.told.get(client) != Some(&you) {
            table.told.insert(*client, you.clone());
            messages.write(ToClients {
                targets: SendTargets::Single(*client),
                message: you,
            });
        }
    }
}

fn revive(
    revive: On<Revive>,
    corpses: Query<(&Corpse, &Role, &Status, &Pose, Option<&Human>)>,
    table: Res<Table>,
    mut round: Single<&mut Round>,
    mut configs: ResMut<Assets<ControlsConfig>>,
    mut news: MessageWriter<ToClients<News>>,
    mut noises: MessageWriter<ToClients<Sound>>,
    mut commands: Commands,
) {
    let Ok((corpse, role, status, pose, human)) = corpses.get(revive.corpse) else {
        return;
    };
    let human = human
        .copied()
        .filter(|human| table.seats.contains(&human.0));
    commands.entity(revive.corpse).try_despawn();
    round.roles[corpse.0 as usize] = None;
    spawn_avatar(
        &mut commands,
        &mut configs,
        corpse.0,
        *role,
        *status,
        human,
        pose.at.xz(),
        pose.yaw,
    );
    noises.write(Noise::Bell.at(pose.at));
    news.write(tell_all(format!(
        "Phù thủy đã cứu sống {}!",
        name(corpse.0)
    )));
}

/// Người mới vào nhận lại ghế vừa bị bỏ, dù ghế đó đã chết: nếu không thì cứ ra rồi vào lại là biết thêm vai
/// của một bot, còn người chết thì sống lại. Không có ghế nào như vậy thì thay một bot còn sống, hết bot
/// thì xem tới ván sau.
fn sit_down(
    joined: On<Add<AuthorizedClient>>,
    mode: Res<Mode>,
    mut table: ResMut<Table>,
    bots: Query<(Entity, &Avatar), With<Bot>>,
    corpses: Query<(Entity, &Corpse), Without<Human>>,
    mut news: MessageWriter<ToClients<News>>,
    mut commands: Commands,
) {
    if *mode != Mode::Host {
        return;
    }
    let client = ClientId::Client(joined.entity);
    table.seats.push(client);
    news.write(tell_all("Một người chơi vừa vào phòng.".into()));
    let vacated = table.vacated.pop();
    if let Some((corpse, _)) = corpses.iter().find(|(_, body)| Some(body.0) == vacated) {
        commands.entity(corpse).insert(Human(client));
        return;
    }
    let old = bots.iter().find(|(_, avatar)| Some(avatar.0) == vacated);
    if let Some((bot, avatar)) = old.or_else(|| bots.iter().next()) {
        // Để người mới tự bầu, thay vì mang lá phiếu của bot.
        table.votes[avatar.0 as usize] = None;
        commands
            .entity(bot)
            .remove::<Bot>()
            .insert((Human(client), Intent::default()));
    }
}

/// Người rời đi được bot thay, nên ván vẫn tiếp tục.
fn stand_up(
    left: On<Remove<ConnectedClient>>,
    mut table: ResMut<Table>,
    humans: Query<(Entity, &Human, AnyOf<(&Avatar, &Corpse)>)>,
    mut news: MessageWriter<ToClients<News>>,
    mut commands: Commands,
) {
    let client = ClientId::Client(left.entity);
    if !table.seats.contains(&client) {
        return;
    }
    table.seats.retain(|seat| *seat != client);
    table.ready.retain(|seat| *seat != client);
    table.told.remove(&client);
    table.spoke.remove(&client);
    news.write(tell_all("Một người chơi đã rời phòng.".into()));
    for (entity, human, (avatar, corpse)) in &humans {
        if human.0 == client {
            let slot = avatar.map(|body| body.0).or(corpse.map(|body| body.0));
            table.vacated.extend(slot);
            let mut entity = commands.entity(entity);
            entity.remove_with_requires::<Human>();
            if let Some(avatar) = avatar {
                entity.insert((Bot::new(avatar.0), Intent::default()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::village::{TREES, house_of, tree_spot};

    #[test]
    fn every_deal_has_two_wolves_and_honours_the_wish() {
        for _ in 0..200 {
            let roles = deal(&[2, 5, 7], None);
            let wolves = roles.iter().filter(|role| **role == Role::Wolf).count();
            assert_eq!(wolves, WOLVES);
            for role in Role::SPECIAL {
                assert!(roles.iter().filter(|dealt| **dealt == role).count() <= 1);
            }
            for wish in [Role::Wolf, Role::Witch, Role::Seer, Role::Villager] {
                let roles = deal(&[3], Some(wish));
                assert_eq!(roles[3], wish);
                let bots = (0..SLOTS as usize).filter(|slot| *slot != 3);
                let special: Vec<_> = bots
                    .map(|slot| roles[slot])
                    .filter(|role| ![Role::Wolf, Role::Villager].contains(role))
                    .collect();
                assert_eq!(special.len(), BOT_SPECIALS);
                assert!(special[0] != special[1] && !special.contains(&wish));
                assert!(special.iter().all(|role| Role::FOR_BOTS.contains(role)));
            }
        }
    }

    #[test]
    fn scattered_spots_are_clear_and_apart() {
        for _ in 0..300 {
            let spots = scatter(SLOTS as usize);
            assert_eq!(spots.len(), SLOTS as usize);
            for (i, at) in spots.iter().enumerate() {
                assert!(at.length() > 2.0, "trong giếng: {at}");
                assert_eq!(house_of(*at), None);
                assert!((0..TREES).all(|tree| tree_spot(tree).distance(*at) > 1.0));
                assert!(spots[..i].iter().all(|b| b.distance(*at) > ELBOW_ROOM));
            }
        }
    }

    #[test]
    fn leaders_need_enough_votes() {
        let votes = |list: &[u8]| list.iter().map(|v| Some(*v)).collect::<Vec<_>>();
        assert_eq!(leaders(&votes(&[1, 1, 1, 2]), 8), [1]);
        assert!(leaders(&votes(&[1, 1, 2]), 8).is_empty());
        assert_eq!(leaders(&votes(&[1, 1, 1, 2, 2, 2]), 8), [1, 2]);
        assert_eq!(leaders(&votes(&[4, 4, 1, 1, 2, 2, 5]), 8), [1, 2, 4]);
        assert_eq!(leaders(&votes(&[1, 1, 2, 2]), 8), [1, 2]);
        assert_eq!(leaders(&votes(&[7, 3, 5, 0, 0, 5, 3, 7]), 8), [0, 3, 5, 7]);
        assert!(
            leaders(&votes(&[1, 2, 3]), 8).is_empty(),
            "mỗi người 1 phiếu"
        );
        assert!(leaders(&[None, None], 8).is_empty());
        // Còn hai dân một sói: hai phiếu là quá nửa.
        assert_eq!(leaders(&votes(&[1, 1, 2]), 3), [1]);
        assert!(leaders(&votes(&[1, 1, 2]), 4).is_empty());
    }
}
