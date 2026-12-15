use avian3d::prelude::*;
use bevy::{
    input::mouse::AccumulatedMouseMotion,
    prelude::*,
    window::{CursorGrabMode, CursorOptions, PrimaryWindow},
};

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
        .add_systems(Startup, (setup, setup_inspection_ui, setup_inspect_prompt))
        .add_systems(
        Update,
        (
            setup_colliders_from_glb,
            setup_exhibits,
            (
                detect_exhibit,
                inspect_exhibit,
                inspection_feedback,
                grab_cursor,
                player_look,
                player_move,
                player_crouch,
            ).chain(),
        ),
    )
        .run();
}
#[derive(Component)]
struct InspectionPopup;
#[derive(Component)]
struct Player;
#[derive(Component)]
struct Exhibit {
    original_rotation: Quat,
}
#[derive(Resource, Default)]
struct InspectionState {
    active: Option<Entity>,
}
#[derive(Component)]
struct PlayerCamera;
fn setup_exhibits(
    mut commands: Commands,
    exhibits: Query<(Entity, &Name, &Transform), Added<Name>>,
) {
    for (entity, name, tf) in &exhibits {
        if name.as_str().starts_with("Exhibit_") {
            commands.entity(entity).insert(Exhibit {
                original_rotation: tf.rotation,
            });

            info!("Registered exhibit: {}", name);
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

        if distance < 3.0 && alignment > 0.95 {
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
                     [LMB + Drag] Rotate    [R] Reset    [Esc] Exit"
                ),
                TextColor(Color::WHITE),
                TextLayout::new_with_justify(Justify::Center),
                BackgroundColor(Color::srgba(0.02, 0.02, 0.025, 0.85)),
                Node {
                    padding: UiRect::axes(
                        Val::Px(28.0),
                        Val::Px(16.0),
                    ),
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
    added_meshes: Query<(Entity, &Mesh3d), Added<Mesh3d>>,
    meshes: Res<Assets<Mesh>>,
) {
    for (entity, mesh_handle) in &added_meshes {
        if let Some(mesh) = meshes.get(mesh_handle)
            && let Some(collider) = Collider::trimesh_from_mesh(mesh)
        {
            commands
                .entity(entity)
                .insert((RigidBody::Static, collider));

            info!("Created collider for {:?}", entity);
        }
    }
}

// 화면 클릭 시 마우스 커서 잠금 / ESC 키로 해제
fn grab_cursor(
    mut cursor_q: Query<&mut CursorOptions, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
) {
    let Ok(mut cursor) = cursor_q.single_mut() else {
        return;
    };

    if mouse.just_pressed(MouseButton::Left) {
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

// WASD 이동 (Shift: 빠르게 달리기)
fn player_move(
    keys: Res<ButtonInput<KeyCode>>,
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
        } else {
            vel.0 = Vec3::ZERO;
            return;
        }
    }
    if inspection.active.is_some() {
        vel.x = 0.0;
        vel.z = 0.0;
        return;
    }
    let mut dir = Vec3::ZERO;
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

    if keys.just_pressed(KeyCode::Space) && grounded && vel.y <= 0.1 {
        vel.y = 4.5;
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
fn inspect_exhibit(
    mut inspection: ResMut<InspectionState>,
    mouse_motion: Res<AccumulatedMouseMotion>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut exhibits: Query<(&mut Transform, &Exhibit)>,
) {
    let Some(entity) = inspection.active else {
        return;
    };

    let Ok((mut tf, exhibit)) = exhibits.get_mut(entity) else {
        inspection.active = None;
        return;
    };

    // Exit inspection
    if keys.just_pressed(KeyCode::Escape) {
        tf.rotation = exhibit.original_rotation;
        inspection.active = None;
        info!("Exited inspection");
        return;
    }

    // Reset rotation
    if keys.just_pressed(KeyCode::KeyR) {
        tf.rotation = exhibit.original_rotation;
        return;
    }

    // Rotate while dragging
    if mouse.pressed(MouseButton::Left) {
        let delta = mouse_motion.delta;
        let sensitivity = 0.005;

        tf.rotate_y(delta.x * sensitivity);
        tf.rotate_local_x(delta.y * sensitivity);
    }
}
fn inspection_feedback(
    inspection: Res<InspectionState>,
    time: Res<Time>,
    mut camera_q: Query<&mut Projection, With<PlayerCamera>>,
    mut popup_q: Query<&mut Visibility, With<InspectionPopup>>,
    mut original_fov: Local<Option<f32>>,
) {
    let inspecting = inspection.active.is_some();

    if let Ok(mut visibility) = popup_q.single_mut() {
        *visibility = if inspecting {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }

    let Ok(mut projection) = camera_q.single_mut() else {
        return;
    };

    let Projection::Perspective(perspective) = &mut *projection else {
        return;
    };

    let default_fov = *original_fov.get_or_insert(perspective.fov);

    let target_fov = if inspecting {
        default_fov * 0.55
    } else {
        default_fov
    };

    let smoothing = 1.0 - (-12.0 * time.delta_secs()).exp();

    perspective.fov = perspective.fov.lerp(target_fov, smoothing);
}