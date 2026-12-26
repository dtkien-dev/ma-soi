//! Di chuyển, đòn đánh, cú vồ và tuyệt chiêu. Chỉ chạy trên server.
//!
//! Người chơi và bot đều chỉ ghi ý định vào `Intent`; từ đó trở đi luật như nhau.

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use bevy_tnua::{
    builtins::{TnuaBuiltinDash, TnuaBuiltinWalk},
    prelude::*,
};

use crate::{
    avatar::{Aura, Avatar, Blood, Controls, Corpse, Form, Layer, Pose, name},
    clock::{Clock, Phase},
    net::{Input, News, Order, Server},
    round::{Human, Role, Round, Stage, Table, tell, tell_all},
    sound::{Noise, Sound},
    village::{DOOR_HEALTH, Door, from_house},
};

pub const MAX_HEALTH: u8 = 5;
const RUN_FACTOR: f32 = 1.7;
const WOLF_FACTOR: f32 = 1.25;
/// Người bị truy nã bị đeo gông nên chạy chậm lại.
const WANTED_FACTOR: f32 = 0.75;
/// Lâu hơn thời gian bay của cú vồ một chút để kịp chạm mục tiêu ở cuối đường.
const LEAP_TIME: f32 = 0.4;
const MISS_STUN: f32 = 2.0;
const HIT_RECOVERY: f32 = 0.5;
const POUNCE_REACH: f32 = 0.6;
const STRIKE_REACH: f32 = 1.0;
const RALLY_TIME: f32 = 12.0;
const RALLY_RANGE: f32 = 14.0;
const TORCH_RANGE: f32 = 10.0;
const TORCH_SLOW: f32 = 5.0;
const VISION_TIME: f32 = 3.0;
const LAST_SHOT_TIME: f32 = 6.0;
const REINFORCED_DOOR: u8 = 5;
const BLEED_TIME: f32 = 8.0;

/// Điều nhân vật muốn làm trong khung hình này. Số thực là góc nhìn quanh trục Y.
#[derive(Component, Default)]
pub struct Intent {
    pub direction: Vec2,
    /// Hệ số nhân với tốc độ đi bộ.
    pub speed: f32,
    pub jump: bool,
    pub strike: Option<f32>,
    pub skill: Option<f32>,
    pub tool: Option<f32>,
    pub poison: Option<f32>,
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub enum Attack {
    #[default]
    Ready,
    Leaping {
        left: f32,
        direction: Dir3,
    },
    /// Trúng thì khựng lại, trượt thì choáng.
    Recovering(f32),
}

#[derive(Component)]
pub struct Status {
    pub health: u8,
    /// Đỡ được một cú vồ.
    pub shield: bool,
    pub rally: f32,
    pub slow: f32,
    /// Còn chảy máu của nạn nhân, để lại dấu trên đường đi.
    pub bloody: f32,
    pub skill_ready: bool,
    pub tool_ready: bool,
    pub poison_ready: bool,
    pub guarded: Option<Entity>,
}

impl Status {
    pub fn new(role: Role) -> Self {
        Self {
            health: MAX_HEALTH,
            shield: role == Role::Knight,
            rally: 0.0,
            slow: 0.0,
            bloody: 0.0,
            skill_ready: true,
            tool_ready: true,
            poison_ready: true,
            guarded: None,
        }
    }
}

/// Thợ săn đã gục nhưng còn từng này giây để bắn phát cuối.
#[derive(Component)]
pub struct LastShot(pub f32);

#[derive(EntityEvent)]
pub struct Bite {
    #[event_target]
    pub victim: Entity,
    pub wolf: Entity,
}

#[derive(EntityEvent)]
pub struct Hurt {
    #[event_target]
    pub victim: Entity,
    pub damage: u8,
}

/// Chết hẳn: để lại xác và lộ vai.
#[derive(EntityEvent)]
pub struct Die {
    #[event_target]
    pub victim: Entity,
}

pub fn plugin(app: &mut App) {
    app.add_systems(Update, listen.in_set(Server::Think))
        .add_systems(
            Update,
            (
                walk.in_set(TnuaUserControlsSystems),
                attack.in_set(TnuaUserControlsSystems),
                use_skills,
                use_tools,
                pass_time,
                change_form,
            )
                .chain()
                .in_set(Server::Act),
        )
        .add_observer(on_bite)
        .add_observer(on_hurt)
        .add_observer(on_die);
}

pub fn yaw_of(direction: Vec2) -> f32 {
    (-direction.x).atan2(-direction.y)
}

fn forward(yaw: f32) -> Dir3 {
    Quat::from_rotation_y(yaw) * Dir3::NEG_Z
}

/// Chép phím bấm của người chơi vào `Intent`. Dữ liệu từ mạng nên phải lọc.
fn listen(
    mut inputs: MessageReader<FromClient<Input>>,
    mut orders: MessageReader<FromClient<Order>>,
    mut humans: Query<(&Human, &mut Intent)>,
) {
    for FromClient { client_id, message } in inputs.read() {
        for (human, mut intent) in &mut humans {
            if human.0 == *client_id && message.direction.is_finite() {
                intent.direction = message.direction.clamp_length_max(1.0);
                intent.speed = if message.run { RUN_FACTOR } else { 1.0 };
                intent.jump = message.jump;
            }
        }
    }
    for FromClient { client_id, message } in orders.read() {
        for (human, mut intent) in &mut humans {
            if human.0 != *client_id {
                continue;
            }
            match *message {
                Order::Strike(yaw) if yaw.is_finite() => intent.strike = Some(yaw),
                Order::Skill(yaw) if yaw.is_finite() => intent.skill = Some(yaw),
                Order::Tool(yaw) if yaw.is_finite() => intent.tool = Some(yaw),
                Order::Poison(yaw) if yaw.is_finite() => intent.poison = Some(yaw),
                _ => {}
            }
        }
    }
}

fn walk(
    round: Single<&Round>,
    mut avatars: Query<(
        &Avatar,
        &Intent,
        &Attack,
        &Status,
        &Form,
        Has<LastShot>,
        &mut TnuaController<Controls>,
    )>,
) {
    for (avatar, intent, attack, status, form, dying, mut controller) in &mut avatars {
        controller.initiate_action_feeding();
        // Đang vồ, đang choáng hoặc đang hấp hối thì không điều khiển được.
        if *attack != Attack::Ready || dying {
            controller.basis.desired_motion = Vec3::ZERO;
            continue;
        }
        let mut speed = intent.speed;
        if *form == Form::Wolf {
            speed *= WOLF_FACTOR;
        }
        if round.wanted == Some(avatar.0) {
            speed *= WANTED_FACTOR;
        }
        if status.slow > 0.0 {
            speed *= 0.45;
        }
        let direction = Vec3::new(intent.direction.x, 0.0, intent.direction.y);
        controller.basis = TnuaBuiltinWalk {
            desired_motion: direction * speed,
            desired_forward: Dir3::new(direction).ok(),
        };
        if intent.jump {
            controller.action(Controls::Jump(default()));
        }
    }
}

/// Thứ đầu tiên chạm phải khi nhìn từ `from` về phía `yaw`.
fn aim(physics: &SpatialQuery, me: Entity, from: Vec3, yaw: f32, reach: f32) -> Option<Entity> {
    physics
        .cast_shape(
            &Collider::sphere(0.35),
            from,
            Quat::IDENTITY,
            forward(yaw),
            &ShapeCastConfig::from_max_distance(reach),
            &SpatialQueryFilter::from_mask([Layer::World, Layer::Wolf, Layer::Villager])
                .with_excluded_entities([me]),
        )
        .map(|hit| hit.entity)
}

fn attack(
    time: Res<Time>,
    round: Single<&Round>,
    table: Res<Table>,
    physics: SpatialQuery,
    mut avatars: Query<(
        Entity,
        &Transform,
        &Status,
        &mut Intent,
        &mut Attack,
        &mut TnuaController<Controls>,
        Option<&mut LastShot>,
    )>,
    targets: Query<(&Avatar, &Form)>,
    mut doors: Query<(&mut Door, &GlobalTransform)>,
    mut noises: MessageWriter<ToClients<Sound>>,
    mut commands: Commands,
) {
    let delta = time.delta_secs();
    for (me, body, status, mut intent, mut state, mut controller, last_shot) in &mut avatars {
        let strike = intent.strike.take();
        let at = body.translation;
        if let Some(mut last_shot) = last_shot {
            last_shot.0 -= delta;
            if let Some(yaw) = strike {
                noises.write(Noise::Gun.at(at));
                if let Some(hit) = aim(&physics, me, at, yaw, 40.0)
                    && targets.contains(hit)
                {
                    commands.trigger(Die { victim: hit });
                }
                last_shot.0 = 0.0;
            }
            if last_shot.0 <= 0.0 {
                commands.trigger(Die { victim: me });
            }
            continue;
        }
        *state = match *state {
            Attack::Ready => {
                let Some(yaw) = strike.filter(|_| round.stage == Stage::Playing) else {
                    continue;
                };
                let direction = forward(yaw);
                // Quay mặt về phía ra đòn, nếu không người đang đứng yên sẽ đấm ra sau lưng.
                controller.basis.desired_forward = Some(direction);
                if targets.get(me).is_ok_and(|(_, form)| *form == Form::Wolf) {
                    controller.action_trigger(Controls::Pounce(TnuaBuiltinDash {
                        displacement: *direction,
                        desired_forward: Some(direction),
                        allow_in_air: true,
                    }));
                    noises.write(Noise::Growl.at(at));
                    Attack::Leaping {
                        left: LEAP_TIME,
                        direction,
                    }
                } else {
                    noises.write(Noise::Punch.at(at));
                    if let Some(victim) = aim(&physics, me, at, yaw, STRIKE_REACH)
                        && let Ok((avatar, form)) = targets.get(victim)
                    {
                        // Chỉ được đánh sói hiện hình hoặc người bị truy nã; đánh bừa thì tự
                        // chịu đòn, và không được biết người kia có phải sói hay không.
                        let allowed = *form == Form::Wolf || round.wanted == Some(avatar.0);
                        if allowed {
                            let damage = if status.rally > 0.0 { 2 } else { 1 };
                            commands.trigger(Hurt { victim, damage });
                        } else if round.wanted.is_none() && status.rally == 0.0 {
                            // Đang vây bắt hoặc xúm vào đánh sói thì đấm nhầm không bị phạt.
                            commands.trigger(Hurt {
                                victim: me,
                                damage: 1,
                            });
                        }
                    }
                    Attack::Recovering(HIT_RECOVERY)
                }
            }
            Attack::Leaping { left, direction } => {
                let hit = physics.cast_shape(
                    &Collider::sphere(0.25),
                    at,
                    Quat::IDENTITY,
                    direction,
                    &ShapeCastConfig::from_max_distance(POUNCE_REACH),
                    &SpatialQueryFilter::from_mask([Layer::World, Layer::Villager, Layer::Door]),
                );
                let left = left - delta;
                match hit {
                    Some(hit) if targets.contains(hit.entity) => {
                        if table.sated() {
                            Attack::Recovering(MISS_STUN)
                        } else {
                            commands.trigger(Bite {
                                victim: hit.entity,
                                wolf: me,
                            });
                            Attack::Recovering(HIT_RECOVERY)
                        }
                    }
                    Some(hit) => {
                        if let Ok((mut door, door_at)) = doors.get_mut(hit.entity) {
                            door.health = door.health.saturating_sub(1);
                            let noise = if door.health == 0 {
                                Noise::Break
                            } else {
                                Noise::Knock
                            };
                            noises.write(noise.at(door_at.translation()));
                            Attack::Recovering(HIT_RECOVERY)
                        } else {
                            Attack::Recovering(MISS_STUN)
                        }
                    }
                    None if left > 0.0 => Attack::Leaping { left, direction },
                    None => Attack::Recovering(MISS_STUN),
                }
            }
            Attack::Recovering(left) if left > delta => Attack::Recovering(left - delta),
            Attack::Recovering(_) => Attack::Ready,
        };
    }
}

fn use_skills(
    clock: Res<Clock>,
    round: Single<&Round>,
    physics: SpatialQuery,
    mut casters: Query<
        (
            Entity,
            &Avatar,
            &Role,
            &Transform,
            &mut Intent,
            Option<&Human>,
        ),
        Without<LastShot>,
    >,
    targets: Query<(&Avatar, &Role, &Transform)>,
    everyone: Query<(Entity, &Transform), With<Avatar>>,
    mut statuses: Query<(&mut Status, &mut Attack, &mut Aura)>,
    corpses: Query<(Entity, &Pose), With<Corpse>>,
    mut noises: MessageWriter<ToClients<Sound>>,
    mut news: MessageWriter<ToClients<News>>,
    mut commands: Commands,
) {
    let night = clock.phase() == Phase::Night;
    let dark = night || clock.phase() == Phase::Dusk;
    for (me, avatar, role, body, mut intent, human) in &mut casters {
        let (skill, poison) = (intent.skill.take(), intent.poison.take());
        if round.stage != Stage::Playing {
            continue;
        }
        let at = body.translation;
        let mut announcement = None;
        let mut say = |text: String| {
            if let Some(human) = human {
                news.write(tell(human.0, text));
            }
        };
        let aimed = |yaw, reach| {
            aim(&physics, me, at, yaw, reach)
                .and_then(|hit| targets.get(hit).ok().map(|target| (hit, target)))
        };
        let ready = statuses
            .get(me)
            .is_ok_and(|(status, attack, _)| status.skill_ready && *attack == Attack::Ready);
        if let Some(yaw) = skill
            && ready
        {
            let used = match role {
                Role::Wolf | Role::Villager | Role::Hunter => false,
                Role::Knight => {
                    noises.write(Noise::Horn.at(at));
                    announcement =
                        Some(format!("{} là Kỵ sĩ, hiệu triệu dân làng!", name(avatar.0)));
                    for (ally, ally_at) in &everyone {
                        if ally_at.translation.distance(at) < RALLY_RANGE
                            && let Ok((mut status, _, mut aura)) = statuses.get_mut(ally)
                        {
                            status.rally = RALLY_TIME;
                            *aura = Aura::Rally;
                        }
                    }
                    true
                }
                Role::Seer if !night => {
                    say("Chỉ soi được vào ban đêm.".into());
                    false
                }
                Role::Seer => match aimed(yaw, 10.0) {
                    Some((_, (target, target_role, _))) => {
                        let verdict = if *target_role == Role::Wolf {
                            "LÀ SÓI"
                        } else {
                            "không phải sói"
                        };
                        say(format!("Bạn thấy: {} {verdict}.", name(target.0)));
                        if let Ok((_, mut attack, mut aura)) = statuses.get_mut(me) {
                            *attack = Attack::Recovering(VISION_TIME);
                            *aura = Aura::Vision;
                        }
                        true
                    }
                    None => {
                        say("Hãy nhìn thẳng vào một người trong vòng 10 m.".into());
                        false
                    }
                },
                Role::Guard if !dark => {
                    say("Chỉ đặt khiên được từ hoàng hôn.".into());
                    false
                }
                Role::Guard => {
                    let (ward, ward_name) = match aimed(yaw, 8.0) {
                        Some((hit, (target, ..))) => (hit, name(target.0)),
                        None => (me, "chính mình"),
                    };
                    let last = statuses
                        .get(me)
                        .ok()
                        .and_then(|(status, ..)| status.guarded);
                    if last == Some(ward) {
                        say(format!(
                            "Đêm trước đã bảo vệ {ward_name}, hãy chọn người khác."
                        ));
                        false
                    } else {
                        if let Ok((mut status, ..)) = statuses.get_mut(ward) {
                            status.shield = true;
                        }
                        if let Ok((mut status, ..)) = statuses.get_mut(me) {
                            status.guarded = Some(ward);
                        }
                        say(format!("Đã đặt khiên lên {ward_name}."));
                        true
                    }
                }
                Role::Witch => {
                    let corpse = corpses
                        .iter()
                        .map(|(corpse, pose)| (corpse, pose.at.distance(at)))
                        .filter(|(_, distance)| *distance < 3.5)
                        .min_by(|a, b| a.1.total_cmp(&b.1));
                    match corpse {
                        Some((corpse, _)) => {
                            commands.trigger(crate::round::Revive { corpse });
                            true
                        }
                        None => {
                            say("Hãy đứng cạnh một cái xác để dùng bình cứu.".into());
                            false
                        }
                    }
                }
            };
            if used && let Ok((mut status, ..)) = statuses.get_mut(me) {
                status.skill_ready = false;
            }
        }
        if let Some(yaw) = poison
            && *role == Role::Witch
            && statuses
                .get(me)
                .is_ok_and(|(status, ..)| status.poison_ready)
        {
            match aimed(yaw, 6.0) {
                Some((victim, _)) => {
                    commands.trigger(Die { victim });
                    if let Ok((mut status, ..)) = statuses.get_mut(me) {
                        status.poison_ready = false;
                    }
                }
                None => say("Hãy nhìn thẳng vào một người trong vòng 6 m.".into()),
            }
        }
        if let Some(text) = announcement {
            news.write(tell_all(text));
        }
    }
}

/// Phím E: ban ngày gia cố cửa gần nhất, trời tối thì ném đuốc.
fn use_tools(
    clock: Res<Clock>,
    round: Single<&Round>,
    physics: SpatialQuery,
    mut avatars: Query<(Entity, &Transform, &mut Intent, Option<&Human>)>,
    forms: Query<&Form>,
    mut statuses: Query<&mut Status>,
    mut doors: Query<&mut Door>,
    mut noises: MessageWriter<ToClients<Sound>>,
    mut news: MessageWriter<ToClients<News>>,
) {
    for (me, body, mut intent, human) in &mut avatars {
        let Some(yaw) = intent.tool.take() else {
            continue;
        };
        let is_wolf_now = forms.get(me).is_ok_and(|form| *form == Form::Wolf);
        if round.stage != Stage::Playing
            || is_wolf_now
            || !statuses.get(me).is_ok_and(|status| status.tool_ready)
        {
            continue;
        }
        let at = body.translation;
        let result = if matches!(clock.phase(), Phase::Day | Phase::Dusk) {
            let door = doors
                .iter_mut()
                .find(|door| from_house(door.house, Vec2::new(0.0, -2.4)).distance(at.xz()) < 3.5);
            match door {
                Some(mut door) if door.health <= DOOR_HEALTH => {
                    door.health = REINFORCED_DOOR;
                    noises.write(Noise::Knock.at(at));
                    Ok("Đã gia cố cửa: chịu được 5 cú vồ.")
                }
                Some(_) => Err("Cửa này đã được gia cố rồi."),
                None => Err("Hãy đứng cạnh một cánh cửa để gia cố."),
            }
        } else {
            noises.write(Noise::Fire.at(at));
            match aim(&physics, me, at, yaw, TORCH_RANGE) {
                Some(hit) if forms.get(hit).is_ok_and(|form| *form == Form::Wolf) => {
                    if let Ok(mut status) = statuses.get_mut(hit) {
                        status.slow = TORCH_SLOW;
                    }
                    Ok("Ném đuốc trúng sói, nó chậm lại!")
                }
                _ => Ok("Ném đuốc trượt."),
            }
        };
        if result.is_ok()
            && let Ok(mut status) = statuses.get_mut(me)
        {
            status.tool_ready = false;
        }
        if let Some(human) = human {
            let (Ok(text) | Err(text)) = result;
            news.write(tell(human.0, text.into()));
        }
    }
}

fn pass_time(
    time: Res<Time>,
    mut avatars: Query<(&mut Status, &Attack, &mut Aura, &Transform)>,
    mut commands: Commands,
) {
    let delta = time.delta_secs();
    for (mut status, attack, mut aura, body) in &mut avatars {
        status.rally = (status.rally - delta).max(0.0);
        status.slow = (status.slow - delta).max(0.0);
        let glowing = status.rally > 0.0 || (*aura == Aura::Vision && *attack != Attack::Ready);
        if !glowing {
            aura.set_if_neq(Aura::None);
        }
        if status.bloody > 0.0 {
            // Nhỏ một giọt mỗi 0.8 giây.
            let before = (status.bloody / 0.8).ceil();
            status.bloody -= delta;
            if (status.bloody / 0.8).ceil() < before {
                commands.spawn((
                    Replicated,
                    Blood,
                    Pose {
                        at: body.translation.with_y(0.02),
                        yaw: 0.0,
                    },
                ));
            }
        }
    }
}

fn change_form(clock: Res<Clock>, round: Single<&Round>, mut avatars: Query<(&Role, &mut Form)>) {
    let night = clock.phase() == Phase::Night && round.stage == Stage::Playing;
    for (role, mut form) in &mut avatars {
        form.set_if_neq(if night && *role == Role::Wolf {
            Form::Wolf
        } else {
            Form::Human
        });
    }
}

fn on_bite(
    bite: On<Bite>,
    mut avatars: Query<(&mut Status, &mut Attack, &Transform)>,
    mut table: ResMut<Table>,
    mut noises: MessageWriter<ToClients<Sound>>,
    mut commands: Commands,
) {
    // Hai sói có thể vồ trúng trong cùng một khung hình, chỉ cú đầu được tính.
    if table.sated() {
        return;
    }
    let Ok((mut victim, _, body)) = avatars.get_mut(bite.victim) else {
        return;
    };
    let at = body.translation;
    if victim.shield {
        victim.shield = false;
        noises.write(Noise::Clang.at(at));
        if let Ok((_, mut attack, _)) = avatars.get_mut(bite.wolf) {
            *attack = Attack::Recovering(MISS_STUN);
        }
        return;
    }
    noises.write(Noise::Bite.at(at));
    if let Ok((mut wolf, ..)) = avatars.get_mut(bite.wolf) {
        wolf.bloody = BLEED_TIME;
    }
    table.kills += 1;
    commands.trigger(Hurt {
        victim: bite.victim,
        damage: u8::MAX,
    });
}

fn on_hurt(
    hurt: On<Hurt>,
    mut avatars: Query<(
        &mut Status,
        &Role,
        &Transform,
        Has<LastShot>,
        Option<&Human>,
    )>,
    mut noises: MessageWriter<ToClients<Sound>>,
    mut news: MessageWriter<ToClients<News>>,
    mut commands: Commands,
) {
    let Ok((mut status, role, body, dying, human)) = avatars.get_mut(hurt.victim) else {
        return;
    };
    if dying {
        return;
    }
    noises.write(Noise::Hurt.at(body.translation));
    status.health = status.health.saturating_sub(hurt.damage);
    if status.health > 0 {
        return;
    }
    match human {
        Some(human) if *role == Role::Hunter => {
            news.write(tell(
                human.0,
                "Bạn sắp chết! Bấm chuột trái để bắn phát cuối.".into(),
            ));
            commands
                .entity(hurt.victim)
                .insert(LastShot(LAST_SHOT_TIME));
        }
        _ => commands.trigger(Die {
            victim: hurt.victim,
        }),
    }
}

fn on_die(
    die: On<Die>,
    avatars: Query<(&Avatar, &Role, &Transform, Option<&Human>)>,
    mut round: Single<&mut Round>,
    mut news: MessageWriter<ToClients<News>>,
    mut commands: Commands,
) {
    let Ok((avatar, role, body, human)) = avatars.get(die.victim) else {
        return;
    };
    news.write(tell_all(format!(
        "{} đã chết. Vai: {}.",
        name(avatar.0),
        role.name()
    )));
    round.roles[avatar.0 as usize] = Some(*role);
    let mut corpse = commands.spawn((
        Replicated,
        Corpse(avatar.0),
        *role,
        Pose {
            at: body.translation.with_y(0.15),
            yaw: body.rotation.to_euler(EulerRot::YXZ).0,
        },
    ));
    if let Some(human) = human {
        corpse.insert(*human);
    }
    commands.entity(die.victim).try_despawn();
}
