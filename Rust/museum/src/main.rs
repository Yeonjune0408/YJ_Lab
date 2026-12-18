use avian3d::prelude::*;
use bevy::mesh::VertexAttributeValues;
use bevy::{
    camera::{RenderTarget, primitives::Aabb, visibility::RenderLayers},
    render::render_resource::TextureFormat,
};
use bevy::{
    input::mouse::AccumulatedMouseMotion,
    prelude::*,
    window::{CursorGrabMode, CursorOptions, PrimaryWindow},
};

fn corridor_floor_collider(mesh: &Mesh) -> Option<Collider> {
    let VertexAttributeValues::Float32x3(positions) = mesh.attribute(Mesh::ATTRIBUTE_POSITION)?
    else {
        return None;
    };

    let mut vertices = positions.iter().copied().map(Vec3::from_array);
    let first = vertices.next()?;
    let (min, max) = vertices.fold((first, first), |(min, max), vertex| {
        (min.min(vertex), max.max(vertex))
    });

    let size = max - min;
    if size.x <= 0.0 || size.z <= 0.0 || size.y > 0.001 {
        return None;
    }

    let thickness = 0.10;
    let mut center = (min + max) * 0.5;
    center.y = max.y - thickness * 0.5;

    Some(Collider::compound(vec![(
        center,
        Quat::IDENTITY,
        Collider::cuboid(size.x, thickness, size.z),
    )]))
}
fn main() {
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Chungdamn War Museum - Walk Test".into(),
                    ..default()
                }),
                ..default()
            }),
            PhysicsPlugins::default(),
        ))
        .insert_resource(GlobalAmbientLight {
            color: Color::WHITE,
            brightness: 450.0,
            ..default()
        })
        .init_resource::<InspectionState>()
        .init_resource::<MuseumEntry>()
        .add_systems(
            Startup,
            (
                setup,
                setup_inspection_ui,
                setup_inspect_prompt,
                setup_loading_overlay,
            ),
        )
        .add_systems(
            Update,
            (
                setup_colliders_from_glb,
                setup_exhibits,
                (
                    detect_exhibit,
                    grab_cursor,
                    player_look,
                    player_move,
                    warm_up_museum,
                    player_crouch,
                    update_exhibit_viewer,
                    dismiss_loading_overlay,
                )
                    .chain(),
            ),
        )
        .run();
}
struct ExhibitViewer {
    source: Entity,
    pivot: Entity,
    camera: Entity,
    light: Entity,
    overlay: Entity,
    image: Handle<Image>,
    rotation: Quat,
}
#[derive(Component)]
struct MuseumLoadingOverlay;

#[derive(Resource, Default)]
struct MuseumEntry {
    warmup_done: bool,
    entered: bool,
}

#[derive(Component)]
struct MuseumLoadingText;
fn setup_loading_overlay(mut commands: Commands) {
    commands
        .spawn((
            MuseumLoadingOverlay,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgb(0.05, 0.06, 0.08)),
            GlobalZIndex(100),
        ))
        .with_children(|parent| {
            parent.spawn((MuseumLoadingText, Text::new("Loading museum...")));
        });
}

fn dismiss_loading_overlay(
    mut commands: Commands,
    player: Query<&GravityScale, With<Player>>,
    entry: Res<MuseumEntry>,
    mut overlays: Query<(Entity, &mut BackgroundColor), With<MuseumLoadingOverlay>>,
    mut labels: Query<&mut Text, With<MuseumLoadingText>>,
) {
    if !player.single().is_ok_and(|gravity| gravity.0 > 0.0) {
        return;
    }
    if cfg!(target_arch = "wasm32") && !entry.warmup_done {
        if let Ok(mut label) = labels.single_mut() {
            if label.0 != "Preparing rooms..." {
                label.0 = "Preparing rooms...".into();
            }
        }
        return;
    }
    for (entity, mut background) in &mut overlays {
        if cfg!(target_arch = "wasm32") && !entry.entered {
            background.0 = Color::srgba(0.05, 0.06, 0.08, 0.65);

            if let Ok(mut label) = labels.single_mut() {
                if label.0 != "Click to enter" {
                    label.0 = "Click to enter".into();
                }
            }
        } else {
            commands.entity(entity).despawn();
        }
    }
}
fn update_exhibit_viewer(
    mut commands: Commands,
    mut inspection: ResMut<InspectionState>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    children: Query<&Children>,
    meshes: Query<(
        &Mesh3d,
        &MeshMaterial3d<StandardMaterial>,
        &GlobalTransform,
        &Aabb,
    )>,
    mut images: ResMut<Assets<Image>>,
    mut viewer: Local<Option<ExhibitViewer>>,
) {
    if keys.just_pressed(KeyCode::KeyQ) {
        inspection.active = None;
    }

    if let Some(open) = viewer.as_ref()
        && inspection.active != Some(open.source)
    {
        let open = viewer.take().unwrap();
        for entity in [open.pivot, open.camera, open.light, open.overlay] {
            commands.entity(entity).despawn();
        }
        images.remove(open.image.id());
    }

    let Some(source) = inspection.active else {
        return;
    };

    if let Some(open) = viewer.as_mut() {
        if keys.just_pressed(KeyCode::KeyR) {
            open.rotation = Quat::IDENTITY;
        } else if mouse.pressed(MouseButton::Left) && motion.delta != Vec2::ZERO {
            let delta = motion.delta * 0.005;
            open.rotation =
                Quat::from_rotation_y(delta.x) * Quat::from_rotation_x(delta.y) * open.rotation;
        } else {
            return;
        }

        commands
            .entity(open.pivot)
            .insert(Transform::from_rotation(open.rotation));
        return;
    }

    let mut parts = Vec::new();
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);

    for entity in std::iter::once(source).chain(children.iter_descendants(source)) {
        let Ok((mesh, material, world, bounds)) = meshes.get(entity) else {
            continue;
        };

        let center = Vec3::from(bounds.center);
        let half = Vec3::from(bounds.half_extents);
        for x in [-1.0, 1.0] {
            for y in [-1.0, 1.0] {
                for z in [-1.0, 1.0] {
                    let corner = center + half * Vec3::new(x, y, z);
                    let point = world.transform_point(corner);
                    min = min.min(point);
                    max = max.max(point);
                }
            }
        }

        parts.push((mesh.clone(), material.clone(), world.compute_transform()));
    }

    if parts.is_empty() {
        warn!("No renderable meshes found for exhibit {source:?}");
        inspection.active = None;
        return;
    }

    let center = (min + max) * 0.5;
    let radius = ((max - min).length() * 0.5).max(0.001);
    let layer = RenderLayers::layer(1);

    let pivot = commands
        .spawn((Transform::default(), Visibility::default()))
        .with_children(|parent| {
            for (mesh, material, mut transform) in parts {
                transform.translation = (transform.translation - center) / radius;
                transform.scale /= radius;
                parent.spawn((mesh, material, transform, layer.clone(), InspectPreviewMesh));
            }
        })
        .id();

    let image = images.add(Image::new_target_texture(
        768,
        768,
        TextureFormat::Bgra8UnormSrgb,
        None,
    ));

    let camera = commands
        .spawn((
            Camera3d::default(),
            Camera {
                order: -1,
                clear_color: ClearColorConfig::Custom(Color::srgb(0.09, 0.10, 0.12)),
                ..default()
            },
            RenderTarget::Image(image.clone().into()),
            Transform::from_xyz(0.0, 0.0, 3.5).looking_at(Vec3::ZERO, Vec3::Y),
            layer.clone(),
        ))
        .id();

    let light = commands
        .spawn((
            DirectionalLight {
                illuminance: 9_000.0,
                ..default()
            },
            Transform::from_xyz(2.0, 3.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
            layer,
        ))
        .id();

    let overlay = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.72)),
        ))
        .with_children(|parent| {
            parent
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        padding: UiRect::all(Val::Px(12.0)),
                        row_gap: Val::Px(12.0),
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.06, 0.07, 0.08)),
                ))
                .with_children(|panel| {
                    panel.spawn((
                        ImageNode::new(image.clone()),
                        Node {
                            width: Val::VMin(64.0),
                            height: Val::VMin(64.0),
                            ..default()
                        },
                    ));
                    panel.spawn((
                        Text::new("Drag to rotate    [R] Reset    [Q] Close"),
                        TextColor(Color::WHITE),
                    ));
                });
        })
        .id();

    *viewer = Some(ExhibitViewer {
        source,
        pivot,
        camera,
        light,
        overlay,
        image,
        rotation: Quat::IDENTITY,
    });
}
#[derive(Component)]
struct InspectionPopup;
#[derive(Component)]
struct Player;
#[derive(Component)]
struct Exhibit;
#[derive(Resource, Default)]
struct InspectionState {
    active: Option<Entity>,
}
#[derive(Component)]
struct InspectPreviewMesh;
#[derive(Component)]
struct PlayerCamera;
fn setup_exhibits(mut commands: Commands, exhibits: Query<(Entity, &Name), Added<Name>>) {
    for (entity, name) in &exhibits {
        if name.as_str().starts_with("Exhibit_") {
            commands.entity(entity).insert(Exhibit);
            info!("Registered exhibit: {name}");
        }
    }
}

fn detect_exhibit(
    keys: Res<ButtonInput<KeyCode>>,
    camera_q: Query<&GlobalTransform, With<PlayerCamera>>,
    exhibits: Query<(Entity, &GlobalTransform, &Name), With<Exhibit>>,
    mut inspection: ResMut<InspectionState>,
    mut prompt_q: Query<&mut Visibility, With<InspectPrompt>>,
) {
    let Ok(mut prompt) = prompt_q.single_mut() else {
        return;
    };
    *prompt = Visibility::Hidden;

    if inspection.active.is_some() {
        return;
    }

    let Ok(camera) = camera_q.single() else {
        return;
    };

    let origin = camera.translation();
    let forward = camera.forward();

    for (entity, tf, name) in &exhibits {
        let offset = tf.translation() - origin;
        let distance = offset.length();
        let alignment = forward.dot(offset.normalize_or_zero());

        if distance < 5.0 && alignment > 0.95 {
            if keys.just_pressed(KeyCode::KeyE) {
                inspection.active = Some(entity);
                info!("Inspecting: {}", name);
            } else {
                *prompt = Visibility::Visible;
            }
            break;
        }
    }
}
fn setup(mut commands: Commands, asset_server: Res<AssetServer>) {
    // 1. assets/museum.glb 로드
    commands.spawn(SceneRoot(
        asset_server.load(GltfAssetLabel::Scene(0).from_asset("museum.glb")),
    ));
    // 2. 임시 태양광 조명

    commands.spawn((
        DirectionalLight {
            illuminance: 12_000.0,
            shadows_enabled: true,
            ..default()
        },
        Transform::from_xyz(12.0, 28.0, 12.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    // 3. 플레이어 스폰 (중앙 로비 한가운데, 바닥 두께 0.5m 위)
    // 3. 플레이어 스폰 (중력 제거 + 높이 35m 상공에서 전체 조망)
    commands
        .spawn((
            Player,
            RigidBody::Dynamic,
            GravityScale(0.0),
            Collider::capsule(0.35, 1.0),
            LockedAxes::ROTATION_LOCKED,
            Friction::new(0.0),
            Transform::from_xyz(0.0, 3.0, 0.0),
            RayCaster::new(Vec3::ZERO, Dir3::NEG_Y)
                .with_max_distance(5.0)
                .with_max_hits(1)
                .with_ignore_self(true),
        ))
        .with_children(|parent| {
            parent.spawn((
                PlayerCamera,
                Camera3d::default(),
                Transform::from_xyz(0.0, 0.65, 0.0),
            ));
        });
}
fn setup_inspection_ui(mut commands: Commands) {
    commands
        .spawn((
            InspectionPopup,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(36.0),
                width: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            Visibility::Hidden,
        ))
        .with_children(|parent| {
            parent.spawn((
                Text::new(
                    "EXHIBIT INSPECTION\n\
                     [LMB + Drag] Rotate    [R] Reset    [Esc] Exit",
                ),
                TextColor(Color::WHITE),
                TextLayout::new_with_justify(Justify::Center),
                BackgroundColor(Color::srgba(0.02, 0.02, 0.025, 0.85)),
                Node {
                    padding: UiRect::axes(Val::Px(28.0), Val::Px(16.0)),
                    ..default()
                },
            ));
        });
}
#[derive(Component)]
struct InspectPrompt;

fn setup_inspect_prompt(mut commands: Commands) {
    commands.spawn((
        InspectPrompt,
        Text::new("[E] Inspect"),
        TextColor(Color::WHITE),
        BackgroundColor(Color::srgba(0.02, 0.02, 0.025, 0.85)),
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Percent(20.0),
            align_self: AlignSelf::Center,
            padding: UiRect::axes(Val::Px(16.0), Val::Px(8.0)),
            ..default()
        },
        Visibility::Hidden,
    ));
}
// "collider_"로 시작하는 메시에 자동으로 물리 충돌체(Trimesh) 부착
fn setup_colliders_from_glb(
    mut commands: Commands,
    added_meshes: Query<(Entity, &Mesh3d), (Added<Mesh3d>, Without<InspectPreviewMesh>)>,
    meshes: Res<Assets<Mesh>>,
    parents: Query<&ChildOf>,
    names: Query<&Name>,
) {
    for (entity, mesh_handle) in &added_meshes {
        let Some(mesh) = meshes.get(mesh_handle) else {
            continue;
        };

        let is_corridor_floor = std::iter::once(entity)
            .chain(parents.iter_ancestors(entity))
            .any(|node| {
                names
                    .get(node)
                    .is_ok_and(|name| name.as_str() == "Hall03.Floor")
            });
        if is_corridor_floor {
            info!("Matched Hall03.Floor mesh: {entity:?}");
        }
        let collider = if is_corridor_floor {
            match corridor_floor_collider(mesh) {
                Some(collider) => {
                    info!("Using cuboid collider for Hall03.Floor");
                    Some(collider)
                }
                None => {
                    warn!("Hall03.Floor is not a flat XZ mesh in local coordinates");
                    Collider::trimesh_from_mesh(mesh)
                }
            }
        } else {
            Collider::trimesh_from_mesh(mesh)
        };
        if let Some(collider) = collider {
            commands
                .entity(entity)
                .insert((RigidBody::Static, collider));
        }
    }
}

// 화면 클릭 시 마우스 커서 잠금 / ESC 키로 해제
fn grab_cursor(
    mut cursor_q: Query<&mut CursorOptions, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut entry: ResMut<MuseumEntry>,
    player_q: Query<&GravityScale, With<Player>>,
) {
    let Ok(mut cursor) = cursor_q.single_mut() else {
        return;
    };

    if mouse.just_pressed(MouseButton::Left) {
        if cfg!(target_arch = "wasm32") {
            let floor_ready = player_q.single().is_ok_and(|gravity| gravity.0 > 0.0);
            if !floor_ready || !entry.warmup_done {
                return;
            }
            entry.entered = true;
        }

        cursor.grab_mode = CursorGrabMode::Locked;
        cursor.visible = false;
    }
    if keys.just_pressed(KeyCode::Escape) {
        cursor.grab_mode = CursorGrabMode::None;
        cursor.visible = true;
    }
}

// 마우스 시점 회전
fn player_look(
    mouse_motion: Res<AccumulatedMouseMotion>,
    cursor_q: Query<&CursorOptions, With<PrimaryWindow>>,
    inspection: Res<InspectionState>,
    mut player_q: Query<&mut Transform, (With<Player>, Without<PlayerCamera>)>,
    mut cam_q: Query<&mut Transform, With<PlayerCamera>>,
) {
    if inspection.active.is_some() {
        return;
    }
    let Ok(cursor) = cursor_q.single() else {
        return;
    };
    if cursor.grab_mode != CursorGrabMode::Locked {
        return;
    }

    let delta = mouse_motion.delta;
    if delta == Vec2::ZERO {
        return;
    }

    let sensitivity = 0.002;
    if let Ok(mut player_tf) = player_q.single_mut() {
        player_tf.rotate_y(-delta.x * sensitivity);
    }
    if let Ok(mut cam_tf) = cam_q.single_mut() {
        let (yaw, pitch, roll) = cam_tf.rotation.to_euler(EulerRot::YXZ);
        let new_pitch = (pitch - delta.y * sensitivity).clamp(-1.5, 1.5);
        cam_tf.rotation = Quat::from_euler(EulerRot::YXZ, yaw, new_pitch, roll);
    }
}
fn warm_up_museum(
    mut room_index: Local<usize>,
    mut player_q: Query<(&mut Transform, &GravityScale), With<Player>>,
    mut starting_rotation: Local<Option<Quat>>,
    mut frames_at_view: Local<u8>,
    mut entry: ResMut<MuseumEntry>,
) {

    if !cfg!(target_arch = "wasm32") {
        return;
    }
    const ROOM_ANGLES: [f32; 3] = [90.0, 180.0, 270.0];
    let Ok((mut player_tf, gravity)) = player_q.single_mut() else {
        return;
    };

    if gravity.0 <= 0.0 || entry.warmup_done {
        return;
    }
    match *starting_rotation {
        None => {
            let start = player_tf.rotation;
            *starting_rotation = Some(start);
            player_tf.rotation = Quat::from_rotation_y(ROOM_ANGLES[*room_index].to_radians()) * start;
        }
        Some(start) => {
            *frames_at_view += 1;
            if *frames_at_view < 10 {
                return;
            }

            *frames_at_view = 0;
            *room_index += 1;

            if let Some(&angle) = ROOM_ANGLES.get(*room_index) {
                player_tf.rotation = Quat::from_rotation_y(angle.to_radians()) * start;
            } else {
                player_tf.rotation = start;
                entry.warmup_done = true;
            }
        }
    }
}
// WASD 이동 (Shift: 빠르게 달리기)
fn player_move(
    keys: Res<ButtonInput<KeyCode>>,
    mut jumping: Local<bool>,
    entry: Res<MuseumEntry>,
    mut player_q: Query<
        (&Transform, &mut LinearVelocity, &RayHits, &mut GravityScale),
        With<Player>,
    >,
    inspection: Res<InspectionState>,
) {
    let Ok((tf, mut vel, hits, mut gravity)) = player_q.single_mut() else {
        return;
    };
    if keys.just_pressed(KeyCode::KeyP) {
        info!("Player position: {:?}", tf.translation);
        info!("Ray hits: {:?}", hits);
        info!("Gravity: {}", gravity.0);
    }
    if gravity.0 == 0.0 {
        if hits.iter().any(|hit| hit.normal.y > 0.7) {
            gravity.0 = 1.0;
            info!("Floor detected! Gravity enabled.");
        }
    }
    if gravity.0 == 0.0 {
        vel.0 = Vec3::ZERO;
        return;
    }
    if inspection.active.is_some() {
        vel.x = 0.0;
        vel.z = 0.0;
        return;
    }
    let mut dir = Vec3::ZERO;
    if cfg!(target_arch = "wasm32") && !entry.entered {
        vel.x = 0.0;
        vel.z = 0.0;
        return;
    }
    if keys.pressed(KeyCode::KeyW) {
        dir += *tf.forward();
    }
    if keys.pressed(KeyCode::KeyS) {
        dir += *tf.back();
    }
    if keys.pressed(KeyCode::KeyA) {
        dir += *tf.left();
    }
    if keys.pressed(KeyCode::KeyD) {
        dir += *tf.right();
    }
    dir.y = 0.0;
    let crouching = keys.pressed(KeyCode::ControlLeft);
    let speed = if crouching {
        2.5
    } else if keys.pressed(KeyCode::ShiftLeft) {
        10.0
    } else {
        5.0
    };

    if dir.length_squared() > 0.0 {
        let horizontal = dir.normalize() * speed;
        vel.x = horizontal.x;
        vel.z = horizontal.z;
    } else {
        vel.x = 0.0;
        vel.z = 0.0;
    }
    let grounded = hits
        .iter()
        .any(|hit| hit.normal.y > 0.7 && hit.distance <= 0.95);

    if vel.y <= 0.0 {
        *jumping = false;
    }

    if keys.just_pressed(KeyCode::Space) && grounded && vel.y <= 0.1 {
        vel.y = 4.5;
        *jumping = true;
    } else if grounded && !*jumping && vel.y > 0.0 {
        vel.y = 0.0;
    }
}
fn player_crouch(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut cam_q: Query<&mut Transform, With<PlayerCamera>>,
) {
    let Ok(mut cam) = cam_q.single_mut() else {
        return;
    };

    let target_height = if keys.pressed(KeyCode::ControlLeft) {
        0.1
    } else {
        0.65
    };

    cam.translation.y = cam
        .translation
        .y
        .lerp(target_height, 1.0 - (-12.0 * time.delta_secs()).exp());
}
