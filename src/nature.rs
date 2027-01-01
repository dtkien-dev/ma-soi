//! Cây, đá, bụi, cỏ, lối đá và texture mặt đất. Tất cả chỉ là hình: va chạm nằm ở `village.rs`.

use std::{
    collections::HashMap,
    f32::consts::{FRAC_PI_2, PI, TAU},
};

use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::VisibilityRange,
    gltf::{Gltf, GltfMaterial, GltfMesh},
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    light::NotShadowCaster,
    math::Affine2,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

use crate::{
    settings::{Quality, Settings},
    village::{GROUND_SIZE, Ground, HOUSE_RING, HOUSES, TREES, from_house, to_house, tree_spot},
};

const FILE: &str = "nature.glb";
/// Cạnh một ô texture cỏ (m).
const GRASS_TILE: f32 = 7.0;
/// Mỗi cụm gồm 30 bụi cỏ thấp, dày ở giữa và thưa dần ra mép, trong bán kính khoảng 1,5 m.
const GRASS_CLUMPS: u32 = 520;
/// Xa hơn thế thì bụi cỏ chỉ còn vài điểm ảnh, không đáng vẽ (m).
const GRASS_RANGE: f32 = 45.0;
/// Rừng già ngoài hàng rào, chỉ để nhìn.
const OLD_TREES: u32 = 200;
const TREE_MODELS: [&str; 5] = ["Pine1", "Tree1", "Pine2", "Pine1", "Tree2"];

#[derive(Resource)]
struct Nature {
    file: Handle<Gltf>,
    planted: bool,
}

/// Cỏ bỏ bớt được ở mức Nhẹ. Cây, đá, bụi thì không, vì chúng che được một phần người.
#[derive(Component)]
struct ExtraGrass;
/// Thứ che kín màn hình khi camera chui vào: tán cây, mái giếng.
#[derive(Component)]
pub struct Canopy;

pub fn plugin(app: &mut App) {
    // Test chạy không có bộ nạp glTF.
    app.add_systems(Startup, load.run_if(resource_exists::<Assets<Gltf>>))
        .add_systems(
            Update,
            (plant, thin_grass, open_canopies)
                .chain()
                .run_if(resource_exists::<Nature>),
        );
}

fn load(server: Res<AssetServer>, mut commands: Commands) {
    commands.insert_resource(Nature {
        file: server.load(FILE),
        planted: false,
    });
}

/// Lối đi cong nhẹ để vòng qua cột đuốc đứng giữa giếng và nhà.
fn path_bend(from_well: f32) -> f32 {
    1.5 * (PI * (from_well - 2.0) / 16.0).sin()
}

/// Chỗ trống để trồng cỏ: không lọt vào nhà, không phủ lên lối đi và giếng.
fn grass_grows(at: Vec2) -> bool {
    at.length() > 4.0
        && (0..HOUSES).all(|house| {
            let local = to_house(house, at);
            let in_house = local.x.abs() < 4.8 && local.y.abs() < 4.4;
            let from_well = local.y + HOUSE_RING;
            let on_path = (0.0..HOUSE_RING).contains(&from_well)
                && (local.x - path_bend(from_well)).abs() < 2.4;
            !in_house && !on_path
        })
}

fn stand(at: Vec2, height: f32, yaw: f32) -> Transform {
    Transform::from_xyz(at.x, height, at.y).with_rotation(Quat::from_rotation_y(yaw))
}

/// Ba hàng cây to dần, bám theo hàng rào vuông.
fn old_tree(i: u32) -> Transform {
    let random = |seed: f32| (seed.sin() * 43_758.547).fract().abs();
    let row = (i % 3) as f32;
    let side = Vec2::from_angle(i as f32 * TAU / OLD_TREES as f32);
    let distance = 64.0 + row * 5.0 + 3.0 * random(i as f32 + 0.7);
    let at = side * distance / side.abs().max_element();
    let size = 1.35 + 0.55 * random(i as f32 * 1.3 + 2.1) + 0.1 * row;
    stand(at, 0.0, i as f32 * 1.7).with_scale(Vec3::splat(size))
}

/// Đất mòn quanh giếng, dọc lối đi và trước cửa: một lưới mờ dần ra mép, phủ lên cỏ.
fn worn_ground() -> Mesh {
    const DIRT: [f32; 3] = [0.2, 0.14, 0.075];
    /// Vị trí theo bề ngang và độ đục.
    const ACROSS: [(f32, f32); 5] = [
        (-1.0, 0.0),
        (-0.55, 0.6),
        (0.0, 0.7),
        (0.55, 0.6),
        (1.0, 0.0),
    ];
    const STEPS: u32 = 16;
    let (mut points, mut colors, mut indices) = (vec![], vec![], vec![]);
    let mut add = |at: Vec2, alpha: f32| {
        points.push([at.x, 0.0, at.y]);
        colors.push([DIRT[0], DIRT[1], DIRT[2], alpha]);
    };
    for (band, house) in (0..).zip(0..HOUSES) {
        for step in 0..=STEPS {
            let from_well = 2.5 + 15.2 * step as f32 / STEPS as f32;
            let wobble = (from_well * 1.9 + house as f32 * 2.3).sin();
            let door = ((from_well - 15.0) / 2.0).clamp(0.0, 1.0);
            let half = 1.35 + 0.25 * wobble + 0.7 * door;
            let start = ((from_well - 2.5) / 2.0).min(1.0);
            for (across, alpha) in ACROSS {
                let x = path_bend(from_well) + across * half;
                add(
                    from_house(house, Vec2::new(x, from_well - HOUSE_RING)),
                    alpha * start,
                );
            }
            if step > 0 {
                let row = band * (STEPS + 1) * 5 + step * 5;
                for corner in row..row + 4 {
                    let back = corner - 5;
                    indices.extend([back, back + 1, corner, corner, back + 1, corner + 1]);
                }
            }
        }
    }
    let first = HOUSES as u32 * (STEPS + 1) * 5;
    const SIDES: u32 = 32;
    for (ring, (radius, alpha)) in (0..).zip([(0.3, 0.7), (3.0, 0.65), (4.4, 0.0)]) {
        for side in 0..SIDES {
            let angle = side as f32 * TAU / SIDES as f32;
            let wobble = 1.0 + 0.1 * (angle * 5.0).sin();
            add(Vec2::from_angle(angle) * radius * wobble, alpha);
            if ring > 0 {
                let (here, next) = (ring * SIDES + side, ring * SIDES + (side + 1) % SIDES);
                let quad = [here, here - SIDES, next, next, here - SIDES, next - SIDES];
                indices.extend(quad.map(|corner| first + corner));
            }
        }
    }
    let up = vec![[0.0, 1.0, 0.0]; points.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, points)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, up)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}

fn plant(
    mut nature: ResMut<Nature>,
    ground: Single<Entity, With<Ground>>,
    gltfs: Res<Assets<Gltf>>,
    models: Res<Assets<GltfMesh>>,
    paints: Res<Assets<GltfMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    if nature.planted {
        return;
    }
    let Some(gltf) = gltfs.get(&nature.file) else {
        return;
    };
    nature.planted = true;

    let looks = looks(gltf, &paints, &mut images, &mut materials);
    if let Some(look) = gltf
        .named_materials
        .get("Ground")
        .and_then(|ground| looks.get(&ground.id()))
    {
        if let Some(mut look) = materials.get_mut(look) {
            // Cỏ hơi úa. Tối hơn nữa thì vết máu chìm vào nền.
            look.base_color = Color::srgb(0.95, 0.93, 0.86);
            look.uv_transform = Affine2::from_scale(Vec2::splat(GROUND_SIZE / GRASS_TILE));
        }
        commands
            .entity(*ground)
            .insert(MeshMaterial3d(look.clone()));
    }

    commands.spawn((
        Mesh3d(meshes.add(worn_ground())),
        MeshMaterial3d(materials.add(StandardMaterial {
            perceptual_roughness: 0.95,
            reflectance: 0.2,
            alpha_mode: AlphaMode::Blend,
            cull_mode: None,
            ..default()
        })),
        NotShadowCaster,
        // Dưới mặt đá lát, và cách vết máu gần 3 cm.
        Transform::from_xyz(0.0, 0.002, 0.0),
    ));

    // Lá úa cho hợp không khí; rừng ngoài rào tối hơn, nhưng không tối nền trong làng.
    let mut old_looks = HashMap::new();
    for name in ["Pine", "Leaves", "Bark"] {
        let Some(paint) = gltf.named_materials.get(name) else {
            continue;
        };
        let Some(mut look) = looks
            .get(&paint.id())
            .and_then(|look| materials.get_mut(look))
        else {
            continue;
        };
        look.base_color = Color::srgb(0.76, 0.78, 0.7);
        let mut old = look.clone();
        old.base_color = Color::srgb(0.46, 0.52, 0.46);
        drop(look);
        old_looks.insert(paint.id(), materials.add(old));
    }

    let mut put = |name: &str, place: Transform, extra: bool| {
        let model = gltf.named_meshes.get(name).and_then(|m| models.get(m));
        for part in model.iter().flat_map(|model| &model.primitives) {
            // Chỉ rừng ngoài rào mới phóng to.
            let far = place.scale.x > 1.0;
            let looks = if far { &old_looks } else { &looks };
            let look = part.material.as_ref().and_then(|m| looks.get(&m.id()));
            let mut thing = commands.spawn((
                Mesh3d(part.mesh.clone()),
                MeshMaterial3d(look.cloned().unwrap_or_default()),
                place,
            ));
            // Bóng của những thứ này không ai thấy mà vẫn tốn một lượt vẽ mỗi tầng bóng.
            if far || name.starts_with("Grass") || name.starts_with("Path") {
                thing.insert(NotShadowCaster);
            }
            if name.starts_with("Grass") {
                thing.insert(VisibilityRange::abrupt(0.0, GRASS_RANGE));
            }
            if !far && TREE_MODELS.contains(&name) {
                thing.insert(Canopy);
            }
            if extra {
                thing.insert(ExtraGrass);
            }
        }
    };

    for i in 0..TREES {
        let at = tree_spot(i);
        let yaw = i as f32 * 1.7;
        put(TREE_MODELS[i as usize % 5], stand(at, 0.0, yaw), false);
        // Bụi và đá cao chưa tới nửa mét, nép vào gốc cây nên không thành chỗ nấp mới.
        let beside = at + Vec2::from_angle(yaw) * 1.1;
        match i % 7 {
            0 | 3 => put("Bush", stand(beside, 0.0, yaw), false),
            1 => put("Rock1", stand(beside, 0.0, yaw), false),
            5 => put("Rock2", stand(beside, 0.0, yaw), false),
            _ => {}
        }
    }
    for i in 0..OLD_TREES {
        let model = if i % 4 == 3 {
            "Tree2"
        } else {
            ["Pine1", "Pine2"][i as usize % 2]
        };
        put(model, old_tree(i), false);
    }
    for house in 0..HOUSES {
        let side = if house % 2 == 0 { 3.6 } else { -3.6 };
        let at = from_house(house, Vec2::new(side, 1.7));
        put("Bush", stand(at, 0.0, house as f32), false);

        let along = from_house(house, Vec2::NEG_Y).to_angle();
        for step in 0..8 {
            let from_well = 2.8 + 1.93 * step as f32;
            let local = Vec2::new(path_bend(from_well), from_well - HOUSE_RING);
            let model = if step % 3 == 1 { "Path2" } else { "Path1" };
            let turn = FRAC_PI_2 - along + PI * (step % 2) as f32;
            // Hai lối kề nhau chồng mép ở quanh giếng, lệch 1 mm để không nhấp nháy.
            let height = 0.001 * (house % 2) as f32;
            put(model, stand(from_house(house, local), height, turn), false);
        }
    }
    for i in 0..GRASS_CLUMPS {
        let radius = 57.0 * (i as f32 / GRASS_CLUMPS as f32).sqrt();
        let at = Vec2::from_angle(i as f32 * 2.399_963 + 0.5) * radius;
        if grass_grows(at) {
            let model = if i % 3 == 0 { "Grass2" } else { "Grass1" };
            put(model, stand(at, 0.0, i as f32), i % 4 != 0);
        }
    }
}

/// Vật liệu thật cho các vật liệu trong file, tra theo mã của vật liệu trong file.
pub fn looks(
    gltf: &Gltf,
    paints: &Assets<GltfMaterial>,
    images: &mut Assets<Image>,
    materials: &mut Assets<StandardMaterial>,
) -> HashMap<AssetId<GltfMaterial>, Handle<StandardMaterial>> {
    let mut looks = HashMap::new();
    for handle in gltf.named_materials.values() {
        let Some(paint) = paints.get(handle) else {
            continue;
        };
        let texture = paint.base_color_texture.clone();
        let bumps = paint.normal_map_texture.clone();
        for picture in [&texture, &bumps].into_iter().flatten() {
            if let Some(mut image) = images.get_mut(picture) {
                add_mips(&mut image);
            }
        }
        let look = materials.add(StandardMaterial {
            base_color_texture: texture,
            normal_map_texture: bumps,
            perceptual_roughness: 0.95,
            reflectance: 0.2,
            alpha_mode: paint.alpha_mode,
            unlit: paint.unlit,
            // Thấy cả hai mặt nhưng không lật normal, nếu không nửa số lá quay lưng lại sẽ đen.
            cull_mode: paint.cull_mode,
            double_sided: false,
            ..default()
        });
        looks.insert(handle.id(), look);
    }
    looks
}

fn thin_grass(settings: Res<Settings>, mut grass: Query<&mut Visibility, With<ExtraGrass>>) {
    let wanted = if settings.quality == Quality::Light {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    for mut visibility in &mut grass {
        visibility.set_if_neq(wanted);
    }
}

/// Camera chui vào tán thì ẩn tán đó, nếu không lá và cành che kín cả màn hình.
fn open_canopies(
    camera: Single<&Transform, With<Camera3d>>,
    mut trees: Query<(&Transform, &mut Visibility), With<Canopy>>,
) {
    let eye = camera.translation;
    for (tree, mut visibility) in &mut trees {
        let inside = eye.y > 1.8 && eye.xz().distance(tree.translation.xz()) < 2.2;
        visibility.set_if_neq(if inside {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
}

/// PNG không có mipmap và Bevy không tự tạo, thiếu thì cỏ và lá ở xa nhấp nháy khi di chuyển.
pub fn add_mips(image: &mut Image) {
    let (mut width, mut height) = (image.width() as usize, image.height() as usize);
    let Some(data) = &mut image.data else { return };
    if data.len() != width * height * 4 {
        return;
    }
    let (mut start, mut levels) = (0, 1);
    while width > 1 && height > 1 {
        let next = data.len();
        for y in 0..height / 2 {
            for x in 0..width / 2 {
                let corner = start + (y * width + x) * 8;
                for channel in corner..corner + 4 {
                    let sum: u32 = [0, 4, width * 4, width * 4 + 4]
                        .iter()
                        .map(|offset| u32::from(data[channel + offset]))
                        .sum();
                    // Lá thu nhỏ bị mờ dần rồi biến mất, nên bù độ đục ở mỗi nấc.
                    let is_alpha = channel == corner + 3;
                    let value = if is_alpha { sum * 3 / 10 } else { sum / 4 };
                    data.push(value.min(255) as u8);
                }
            }
        }
        start = next;
        (width, height) = (width / 2, height / 2);
        levels += 1;
    }
    image.texture_descriptor.mip_level_count = levels;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        anisotropy_clamp: 4,
        ..ImageSamplerDescriptor::linear()
    });
}

#[cfg(test)]
mod tests {
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

    use super::*;

    #[test]
    fn grass_stays_out_of_houses_paths_and_the_well() {
        assert!(!grass_grows(Vec2::ZERO));
        for house in 0..HOUSES {
            assert!(!grass_grows(from_house(house, Vec2::ZERO)));
            assert!(!grass_grows(from_house(
                house,
                Vec2::new(path_bend(9.0), -11.0)
            )));
        }
        assert!(grass_grows(Vec2::new(0.0, 40.0)));
    }

    #[test]
    fn the_file_has_every_model_and_material_we_name() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            ImagePlugin::default(),
            bevy::mesh::MeshPlugin,
            bevy::world_serialization::WorldSerializationPlugin,
            bevy::animation::AnimationPlugin,
            bevy::gltf::GltfPlugin::default(),
        ))
        .init_asset::<StandardMaterial>()
        .init_resource::<Settings>()
        .add_plugins(plugin);
        app.world_mut()
            .spawn((Transform::default(), Camera3d::default()));
        let ground = app.world_mut().spawn(Ground).id();
        app.finish();
        app.cleanup();
        let started = std::time::Instant::now();
        app.update();
        while !app.world().resource::<Nature>().planted {
            assert!(started.elapsed().as_secs() < 60, "không nạp được cây cỏ");
            app.update();
        }
        let world = app.world_mut();
        let gltf = world.resource::<Assets<Gltf>>().iter().next().unwrap().1;
        let props = [
            "Bush", "Rock1", "Rock2", "Path1", "Path2", "Grass1", "Grass2",
        ];
        for name in TREE_MODELS.into_iter().chain(props) {
            assert!(gltf.named_meshes.contains_key(name), "thiếu {name}");
        }
        let look = world.get::<MeshMaterial3d<StandardMaterial>>(ground);
        assert!(look.is_some(), "đất không có texture");
        let default = Handle::<StandardMaterial>::default();
        let mut things = world.query::<&MeshMaterial3d<StandardMaterial>>();
        assert!(things.iter(world).all(|look| look.0 != default));
        let mut trees = world.query::<&Canopy>();
        assert_eq!(trees.iter(world).count() as u32, TREES * 2);
    }

    #[test]
    fn mips_shrink_to_one_pixel_and_keep_the_color() {
        let mut image = Image::new_fill(
            Extent3d {
                width: 8,
                height: 8,
                ..default()
            },
            TextureDimension::D2,
            &[90, 120, 30, 255],
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        );
        add_mips(&mut image);
        assert_eq!(image.texture_descriptor.mip_level_count, 4);
        let data = image.data.unwrap();
        assert_eq!(data.len(), (64 + 16 + 4 + 1) * 4);
        assert!(data.chunks(4).all(|pixel| pixel == [90, 120, 30, 255]));
    }
}
