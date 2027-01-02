//! Giấu sói khỏi máy khách. Khi có sói hiện hình, mỗi máy chỉ nhận chỗ đứng và hình dạng của những
//! người mà người chơi ở đó nhìn thấy được.
//!
//! Sói hay người ở xa thì đi qua một cái bóng không tên (`Shade`); nhân vật có tên (`Avatar`) vẫn ở trên
//! máy khách nhưng trống chỗ đứng, sói và dân như nhau. Người chết được thấy hết như trước giờ. Người chưa
//! có chỗ trong ván thì chỉ thấy bóng, vì đó có thể là máy thứ hai của một người đang chơi.

use std::f32::consts::FRAC_PI_4;

use avian3d::prelude::*;
use bevy::{platform::collections::HashMap, prelude::*};
use bevy_replicon::{
    prelude::*,
    server::visibility::{
        client_visibility::ClientVisibility, filters_mask::FilterBit, registry::FilterRegistry,
    },
    shared::replication::registry::ReplicationRegistry,
};

use crate::{
    avatar::{Aura, Avatar, Blood, Corpse, Form, Layer, Pose, Shade},
    clock::Clock,
    houses::Hinge,
    net::Server,
    round::{Human, Role, Round, Stage, shuffle},
    village::Door,
};

/// Ban đêm xa hơn mức này (m) thì không nhận ra màu áo, nên cũng không được biết tên.
const NAMED: f32 = 25.0;
/// Đã nhận ra rồi thì lùi xa thêm chừng này mới mất dấu, để hình không đổi qua đổi lại.
const SLACK: f32 = 2.0;
/// Khuất rồi vẫn còn được thấy chừng này giây, bù cho mạng trễ và lúc hai người lướt qua góc nhà.
const LINGER: f32 = 0.5;
/// Giây của màn đen mà mọi người đã tới chỗ mới. Trước đó mà hiện bóng thì bóng nằm ngay chỗ cũ của chủ nó.
const SETTLED: f32 = 1.5;
const HEAD: Vec3 = Vec3::new(0.0, 0.7, 0.0);
/// Camera lùi tối đa chừng này, xem `player.rs`.
const CAMERA: f32 = 5.0;

/// Phần của nhân vật hoặc bóng nói lên họ ở đâu và là gì.
#[derive(Resource)]
struct Body(FilterBit);
/// Cả vết máu.
#[derive(Resource)]
struct Mark(FilterBit);

/// Sổ của server: bóng của từng nhân vật, và máy nào còn thấy nhân vật nào tới giây thứ mấy.
#[derive(Resource, Default)]
struct Shades {
    of: HashMap<Entity, Entity>,
    until: HashMap<(Entity, Entity), f32>,
    /// Tới lượt máy nào được tính lại; mỗi khung hình một máy cho nhẹ.
    turn: usize,
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Shades>()
        .add_systems(Update, hide.in_set(Server::Judge));
    let world = app.world_mut();
    world.resource_scope(|world, mut filters: Mut<FilterRegistry>| {
        world.resource_scope(|world, mut registry: Mut<ReplicationRegistry>| {
            let while_visible = ScopeLifetime::WhileVisible;
            let body =
                filters.register_scope::<(Pose, Form, Aura)>(world, &mut registry, while_visible);
            let mark = filters.register_scope::<Entity>(world, &mut registry, while_visible);
            world.insert_resource(Body(body));
            world.insert_resource(Mark(mark));
        });
    });
}

/// Từ chỗ camera có thể đứng, có thấy được điểm nào quanh `target` không. Rộng rãi hơn mắt thật một chút, vì
/// thiếu một người đang đứng trước mặt thì tệ hơn thừa một người vừa khuất góc nhà.
fn sees(physics: &SpatialQuery, walls: &SpatialQueryFilter, me: Vec3, target: Vec3) -> bool {
    let head = me + HEAD;
    let away = (head - target).with_y(0.0).normalize_or(Vec3::Z);
    let side = away.cross(Vec3::Y) * 0.9;
    let clear = |from: Vec3, to: Vec3| {
        Dir3::new(to - from).ok().is_none_or(|ray| {
            physics
                .cast_ray(from, ray, from.distance(to), true, walls)
                .is_none()
        })
    };
    let seen = |eye: Vec3| {
        [target + HEAD, target + side, target - side]
            .into_iter()
            .any(|point| clear(eye, point))
    };
    seen(head)
        || [-FRAC_PI_4, 0.0, FRAC_PI_4].into_iter().any(|turn| {
            [0.2_f32, 0.9].into_iter().any(|lift| {
                let back = Quat::from_rotation_y(turn) * (away * lift.cos() + Vec3::Y * lift.sin());
                let back = Dir3::new(back).unwrap_or(Dir3::Y);
                let room = physics
                    .cast_ray(head, back, CAMERA, true, walls)
                    .map_or(CAMERA, |wall| (wall.distance - 0.2).max(0.0));
                seen(head + back * room)
            })
        })
}

fn hide(
    time: Res<Time>,
    clock: Res<Clock>,
    round: Single<&Round>,
    physics: SpatialQuery,
    (body, mark): (Res<Body>, Res<Mark>),
    doors: Query<(Entity, &Door)>,
    hinges: Query<&Hinge>,
    avatars: Query<(Entity, &Pose, &Form, &Aura, &Role, Option<&Human>), With<Avatar>>,
    mut bodies: Query<(&mut Pose, &mut Form, &mut Aura), (With<Shade>, Without<Avatar>)>,
    drops: Query<(Entity, &Pose, Ref<Blood>), Without<Shade>>,
    fallen: Query<&Human, With<Corpse>>,
    mut clients: Query<(Entity, &mut ClientVisibility, Ref<AuthorizedClient>)>,
    mut shades: ResMut<Shades>,
    mut commands: Commands,
) {
    let Shades { of, until, turn } = &mut *shades;
    let playing = round.stage == Stage::Playing;
    // Chờ cả lúc mọi người đổi chỗ xong: hiện ngay thì ai hiện đúng chỗ con sói vừa biến mất là lộ.
    let moving = playing && clock.reshuffled() && clock.elapsed() < SETTLED;
    let wolves = playing && avatars.iter().any(|(_, _, form, ..)| *form == Form::Wolf);
    let masked = (wolves || moving) && !clients.is_empty();

    of.retain(|avatar, shade| {
        let keep = masked && avatars.contains(*avatar);
        if !keep {
            commands.entity(*shade).despawn();
        }
        keep
    });
    let mut fresh = false;
    if masked {
        // Thứ tự sinh ra bóng cũng tới máy khách, nên phải ngẫu nhiên.
        let mut nameless: Vec<_> = avatars.iter().filter(|a| !of.contains_key(&a.0)).collect();
        shuffle(&mut nameless);
        fresh = !nameless.is_empty();
        for (avatar, pose, form, aura, ..) in nameless {
            let shade = commands
                .spawn((Replicated, Shade, *pose, *form, *aura))
                .id();
            of.insert(avatar, shade);
        }
        for (avatar, pose, form, aura, ..) in &avatars {
            if let Some(mut shade) = of
                .get(&avatar)
                .and_then(|&shade| bodies.get_mut(shade).ok())
            {
                shade.0.set_if_neq(*pose);
                shade.1.set_if_neq(*form);
                shade.2.set_if_neq(*aura);
            }
        }
    } else {
        until.clear();
    }

    // Cánh cửa đang hé thì nhìn qua được.
    let ajar = doors
        .iter()
        .filter(|(_, door)| hinges.iter().any(|hinge| hinge.ajar(door.house)))
        .map(|(door, _)| door);
    let walls =
        SpatialQueryFilter::from_mask([Layer::World, Layer::Door]).with_excluded_entities(ajar);
    let now = time.elapsed_secs();
    let count = clients.iter().len().max(1);
    *turn = (*turn + 1) % count;
    for (i, (client, mut seen, joined)) in clients.iter_mut().enumerate() {
        let viewer = avatars
            .iter()
            .find(|(.., human)| human.is_some_and(|human| human.0 == ClientId::Client(client)));
        let dead = fallen
            .iter()
            .any(|human| human.0 == ClientId::Client(client));
        let my_turn = i == *turn || joined.is_added();
        for (drop, pose, blood) in &drops {
            // Đã thấy một lần thì giữ luôn: vết máu không chạy đi đâu.
            if blood.is_added() || joined.is_added() {
                seen.set(drop, mark.0, false);
            } else if !my_turn || !seen.get(drop).contains(mark.0) {
                continue;
            }
            let visible = viewer.map_or(dead, |(_, me, ..)| {
                me.at.distance(pose.at) < NAMED && sees(&physics, &walls, me.at, pose.at)
            });
            if visible {
                seen.set(drop, mark.0, true);
            }
        }
        if !masked {
            for (avatar, ..) in &avatars {
                seen.set(avatar, body.0, true);
            }
            continue;
        }
        if !my_turn && !fresh && !moving {
            continue;
        }
        for (avatar, pose, form, _, role, _) in &avatars {
            let known = viewer.map_or(dead, |(me, _, _, _, mine, _)| {
                me == avatar || (*mine == Role::Wolf && *role == Role::Wolf)
            });
            let was_named = !seen.get(avatar).contains(body.0);
            let (mut in_sight, mut near) = (viewer.is_none() && !moving, false);
            if let Some((_, me, ..)) = viewer.filter(|_| !known && !moving) {
                let last = until.entry((client, avatar)).or_default();
                if sees(&physics, &walls, me.at, pose.at) {
                    *last = now + LINGER;
                }
                in_sight = now < *last;
                let reach = if was_named { NAMED + SLACK } else { NAMED };
                near = me.at.distance(pose.at) < reach;
            }
            let named = known || (in_sight && near && *form == Form::Human);
            seen.set(avatar, body.0, named);
            if let Some(&shade) = of.get(&avatar) {
                seen.set(shade, body.0, in_sight && !named);
            }
        }
    }
}
