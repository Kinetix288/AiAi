use tauri::image::Image;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerStateKind {
    Sleeping,
    Loading,
    Ready,
    Generating,
    Error,
}

impl ServerStateKind {
    pub fn label(self) -> &'static str {
        match self {
            ServerStateKind::Sleeping => "Sleeping",
            ServerStateKind::Loading => "Loading",
            ServerStateKind::Ready => "Ready",
            ServerStateKind::Generating => "Generating",
            ServerStateKind::Error => "Error",
        }
    }

    pub fn color_rgb(self) -> (u8, u8, u8) {
        match self {
            ServerStateKind::Sleeping => (0x71, 0x71, 0x7A),   // #71717A Grey
            ServerStateKind::Loading => (0xF5, 0x9E, 0x0B),    // #F59E0B Yellow
            ServerStateKind::Ready => (0x22, 0xC5, 0x5E),      // #22C55E Green
            ServerStateKind::Generating => (0x3B, 0x82, 0xF6), // #3B82F6 Blue
            ServerStateKind::Error => (0xEF, 0x44, 0x44),      // #EF4444 Red
        }
    }
}

/// Generates an anti-aliased 32x32 RGBA tray icon with a dark metallic housing
/// and a glowing state-colored core.
pub fn tray_icon_for_state(state: ServerStateKind) -> Image<'static> {
    const SIZE: u32 = 32;
    let (cr, cg, cb) = state.color_rgb();
    let mut rgba = vec![0u8; (SIZE * SIZE * 4) as usize];

    let center = (SIZE as f32 - 1.0) / 2.0;
    let outer_r = 14.5_f32;
    let ring_inner_r = 11.2_f32;
    let core_r = 8.4_f32;

    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let idx = ((y * SIZE + x) * 4) as usize;

            if dist > outer_r + 1.0 {
                continue;
            }

            // Outer badge alpha with smooth 1px anti-aliasing
            let outer_alpha = (outer_r + 0.5 - dist).clamp(0.0, 1.0);

            // Base dark metallic housing (#18181B) with subtle top-left highlight
            let highlight = ((-dx - dy) / 28.0).clamp(-0.15, 0.25);
            let mut r = (24.0 + highlight * 36.0).clamp(0.0, 255.0);
            let mut g = (24.0 + highlight * 36.0).clamp(0.0, 255.0);
            let mut b = (28.0 + highlight * 42.0).clamp(0.0, 255.0);

            // Subtle colored rim halo
            if dist >= ring_inner_r && dist <= outer_r {
                let rim_t = 0.28_f32;
                r = r * (1.0 - rim_t) + cr as f32 * rim_t;
                g = g * (1.0 - rim_t) + cg as f32 * rim_t;
                b = b * (1.0 - rim_t) + cb as f32 * rim_t;
            }

            // Glowing state core
            if dist < core_r + 1.0 {
                let core_alpha = (core_r + 0.5 - dist).clamp(0.0, 1.0);
                let specular = (1.0 - ((dx + 2.5).hypot(dy + 2.5) / 10.0)).clamp(0.0, 1.0) * 0.35;
                let sr = (cr as f32 + (255.0 - cr as f32) * specular).clamp(0.0, 255.0);
                let sg = (cg as f32 + (255.0 - cg as f32) * specular).clamp(0.0, 255.0);
                let sb = (cb as f32 + (255.0 - cb as f32) * specular).clamp(0.0, 255.0);

                r = r * (1.0 - core_alpha) + sr * core_alpha;
                g = g * (1.0 - core_alpha) + sg * core_alpha;
                b = b * (1.0 - core_alpha) + sb * core_alpha;
            }

            rgba[idx] = r.round() as u8;
            rgba[idx + 1] = g.round() as u8;
            rgba[idx + 2] = b.round() as u8;
            rgba[idx + 3] = (outer_alpha * 255.0).round() as u8;
        }
    }

    Image::new_owned(rgba, SIZE, SIZE)
}
