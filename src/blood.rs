//! Hình của vết máu: vũng dưới xác, giọt sói để lại, vết rửa bên giếng. Máu là manh mối nên lưới, cỡ
//! và độ đục giống nhau ở mọi mức chất lượng và cả khi chọn "Máu: giảm".

use std::f32::consts::FRAC_PI_2;

use bevy::{light::NotShadowCaster, mesh::VertexAttributeValues, prelude::*};

use crate::{nature::add_mips, settings::Settings};

/// Giây để máu khô hẳn, và để vũng loang hết cỡ.
const DRY: f32 = 60.0;
const SPREAD: f32 = 6.0;
const BROWN: LinearRgba = LinearRgba::rgb(0.055, 0.043, 0.034);
/// Chút ánh riêng để máu trên sàn gỗ trong nhà tối vẫn thấy được; ngoài trời thì không đáng kể.
const GLINT: LinearRgba = LinearRgba::rgb(0.02, 0.001, 0.002);
const BROWN_GLINT: LinearRgba = LinearRgba::rgb(0.016, 0.0145, 0.013);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Pool,
    /// Đuôi nhọn hướng về -Z, tức phía trước mặt con sói.
    Trail,
    /// Máu loãng lẫn nước bên giếng.
    Washed,
}

#[derive(Component, Clone, Copy)]
#[require(Transform, Visibility)]
pub struct Stain {
    pub kind: Kind,
    /// Giây kể từ lúc máu chảy ra.
    pub age: f32,
}

impl Stain {
    pub fn dry(kind: Kind) -> Self {
        Self { kind, age: DRY }
    }

    pub fn fresh(kind: Kind) -> Self {
        Self { kind, age: 0.0 }
    }

    /// Cỡ tấm hình (m). Phần đục không được nhỏ hơn đĩa trơn dùng khi thiếu hình.
    fn size(self) -> Vec2 {
        match self.kind {
            Kind::Pool => Vec2::splat(2.95),
            Kind::Trail => Vec2::new(1.55, 0.85),
            Kind::Washed => Vec2::new(2.1, 1.5),
        }
    }

    fn disc(self) -> f32 {
        if self.kind == Kind::Pool { 1.0 } else { 0.35 }
    }

    /// Màu, độ nhám và độ phản chiếu. Bản giảm chỉ đổi sắc: độ sáng và độ đục giữ nguyên để vẫn dễ thấy như nhau.
    fn look(self, less: bool) -> (LinearRgba, f32, f32) {
        let dry = self.age / DRY;
        let (color, roughness, reflectance) = match self.kind {
            Kind::Washed => (LinearRgba::new(0.22, 0.02, 0.02, 0.85), 0.35, 0.2),
            kind => {
                let wet = LinearRgba::rgb(0.2, 0.006, 0.008);
                let color = wet.mix(&LinearRgba::rgb(0.13, 0.018, 0.014), dry);
                // Vệt nhỏ mà bóng thì nhìn từ xa lóa thành xám, mất dấu.
                let shine = if kind == Kind::Pool { 0.25 } else { 0.8 };
                // Máu khô mà còn phản chiếu thì vũng phẳng hóa thành một mảng xám dưới nắng.
                (color, shine.lerp(0.85, dry), 0.2 * (1.0 - dry))
            }
        };
        if less {
            let brown = BROWN * (color.luminance() / BROWN.luminance());
            return (brown.with_alpha(color.alpha), 0.85, 0.0);
        }
        (color, roughness, reflectance)
    }

    fn scale(self, less: bool) -> f32 {
        if self.kind == Kind::Pool && !less {
            0.35.lerp(
                1.0,
                EaseFunction::QuadraticOut.sample_clamped(self.age / SPREAD),
            )
        } else {
            1.0
        }
    }
}

fn glint(less: bool) -> LinearRgba {
    if less { BROWN_GLINT } else { GLINT }
}

#[derive(Resource)]
struct Art {
    color: Handle<Image>,
    normal: Handle<Image>,
}

pub fn plugin(app: &mut App) {
    // Test chạy không có bộ nạp hình.
    app.add_systems(Startup, load.run_if(resource_exists::<Assets<Image>>))
        .add_systems(
            Update,
            (
                sharpen.run_if(resource_exists::<Art>),
                paint,
                dry.run_if(any_with_component::<Stain>),
            )
                .chain(),
        );
}

fn load(server: Res<AssetServer>, mut commands: Commands) {
    commands.insert_resource(Art {
        color: server.load("blood.png"),
        normal: server.load("blood_normal.png"),
    });
}

/// Thiếu mipmap thì vệt ở xa nhấp nháy khi camera di chuyển.
fn sharpen(
    art: Res<Art>,
    mut loaded: MessageReader<AssetEvent<Image>>,
    mut images: ResMut<Assets<Image>>,
) {
    for event in loaded.read() {
        for picture in [&art.color, &art.normal] {
            if event.is_added(picture)
                && let Some(mut image) = images.get_mut(picture)
            {
                add_mips(&mut image);
            }
        }
    }
}

/// Nửa trái của hình là vũng, nửa phải là vệt có đuôi chỉ về +X.
fn sheet(stain: Stain) -> Mesh {
    let (left, turn) = if stain.kind == Kind::Trail {
        (0.5, FRAC_PI_2)
    } else {
        (0.0, 0.0)
    };
    let size = stain.size();
    let mut mesh = Plane3d::default().mesh().size(size.x, size.y).build();
    if let Some(VertexAttributeValues::Float32x2(corners)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_UV_0)
    {
        for corner in corners {
            corner[0] = left + corner[0] / 2.0;
        }
    }
    mesh.rotated_by(Quat::from_rotation_y(turn))
        .with_generated_tangents()
        .expect("tấm phẳng có đủ UV và pháp tuyến")
}

fn paint(
    mut commands: Commands,
    settings: Res<Settings>,
    art: Option<Res<Art>>,
    images: Option<Res<Assets<Image>>>,
    stains: Query<(Entity, &Stain), Added<Stain>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let art = art.filter(|art| images.is_some_and(|images| images.contains(&art.color)));
    for (entity, &stain) in &stains {
        let (color, roughness, reflectance) = stain.look(settings.less_blood);
        let mut look = StandardMaterial {
            base_color: color.into(),
            perceptual_roughness: roughness,
            reflectance,
            emissive: glint(settings.less_blood),
            ..default()
        };
        // Thiếu hình thì vẫn phải thấy máu, nên dùng đĩa trơn.
        let shape = if let Some(art) = &art {
            look.base_color_texture = Some(art.color.clone());
            look.normal_map_texture = Some(art.normal.clone());
            look.alpha_mode = AlphaMode::Blend;
            // Vẽ sau mảng đất mòn dưới chân.
            look.depth_bias = 50.0;
            sheet(stain)
        } else {
            Cylinder::new(stain.disc(), 0.02).into()
        };
        commands.entity(entity).insert((
            Mesh3d(meshes.add(shape)),
            MeshMaterial3d(materials.add(look)),
            NotShadowCaster,
        ));
    }
}

fn dry(
    time: Res<Time>,
    settings: Res<Settings>,
    mut stains: Query<(
        &mut Stain,
        &mut Transform,
        Option<&MeshMaterial3d<StandardMaterial>>,
    )>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (mut stain, mut place, look) in &mut stains {
        let before = stain.age;
        if before < DRY {
            stain.age = (before + time.delta_secs()).min(DRY);
        }
        let scale = Vec3::splat(stain.scale(settings.less_blood)).with_y(1.0);
        if place.scale != scale {
            place.scale = scale;
        }
        // Đổi màu mỗi giây một lần là đủ mượt.
        if (settings.is_changed() || before.floor() != stain.age.floor())
            && let Some(mut look) = look.and_then(|look| materials.get_mut(look))
        {
            let (color, roughness, reflectance) = stain.look(settings.less_blood);
            look.base_color = color.into();
            look.perceptual_roughness = roughness;
            look.reflectance = reflectance;
            look.emissive = glint(settings.less_blood);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use bevy::{
        asset::RenderAssetUsages,
        image::{CompressedImageFormats, ImageSampler, ImageType},
    };

    use super::*;

    #[test]
    fn pools_grow_then_stop_and_less_blood_is_just_as_dark() {
        let at = |age| Stain {
            kind: Kind::Pool,
            age,
        };
        assert!(at(0.0).scale(false) < at(3.0).scale(false));
        assert_eq!(at(SPREAD).scale(false), 1.0);
        assert_eq!(at(DRY).scale(false), 1.0);
        for kind in [Kind::Pool, Kind::Trail, Kind::Washed] {
            for stain in [Stain::fresh(kind), Stain::dry(kind)] {
                let (full, less) = (stain.look(false).0, stain.look(true).0);
                assert!((full.luminance() - less.luminance()).abs() < 0.001);
                assert_eq!(full.alpha, less.alpha);
            }
        }
        assert_eq!(at(0.0).scale(true), 1.0);
    }

    #[test]
    fn pictures_cover_at_least_the_old_disc() {
        let image = Image::from_buffer(
            include_bytes!("../assets/blood.png"),
            ImageType::Extension("png"),
            CompressedImageFormats::NONE,
            true,
            ImageSampler::Default,
            RenderAssetUsages::default(),
        )
        .unwrap();
        for kind in [Kind::Pool, Kind::Trail, Kind::Washed] {
            let stain = Stain::fresh(kind);
            let half = image.width() / 2;
            let left = if kind == Kind::Trail { half } else { 0 };
            let cells = (0..image.height()).flat_map(|y| (left..left + half).map(move |x| (x, y)));
            let solid = cells
                .filter(|&(x, y)| image.get_color_at(x, y).unwrap().alpha() > 0.5)
                .count();
            let area =
                solid as f32 / (half * image.height()) as f32 * stain.size().element_product();
            assert!(area >= PI * stain.disc().powi(2), "{kind:?} {area}");
        }
    }
}
