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
            ServerStateKind::Sleeping => (0x71, 0x71, 0x7A), // #71717A Grey
            ServerStateKind::Loading => (0xF5, 0x9E, 0x0B),  // #F59E0B Yellow
            ServerStateKind::Ready => (0x22, 0xC5, 0x5E),    // #22C55E Green
            ServerStateKind::Generating => (0x3B, 0x82, 0xF6), // #3B82F6 Blue
            ServerStateKind::Error => (0xEF, 0x44, 0x44),    // #EF4444 Red
        }
    }
}

/// Keep the same Spark silhouette as the taskbar, with a contrasting status badge.
pub fn tray_icon_for_state(state: ServerStateKind) -> Image<'static> {
    let icon = tauri::include_image!("icons/32x32.png");
    let mut rgba = icon.rgba().to_vec();
    let (r, g, b) = state.color_rgb();
    for y in 18..32 {
        for x in 18..32 {
            let distance = (x as f32 - 24.5).hypot(y as f32 - 24.5);
            let edge = (7.0 - distance).clamp(0., 1.);
            let fill = (5.5 - distance).clamp(0., 1.);
            let i = (32 * y + x) * 4;
            for (j, value) in [r, g, b].into_iter().enumerate() {
                let badge = 18. + (value as f32 - 18.) * fill;
                rgba[i + j] = (badge * edge + rgba[i + j] as f32 * (1. - edge)).round() as u8;
            }
            rgba[i + 3] = rgba[i + 3].max((255. * edge).round() as u8);
        }
    }
    Image::new_owned(rgba, 32, 32)
}

#[test]
fn spark_keeps_each_status_visible() {
    for s in [
        ServerStateKind::Sleeping,
        ServerStateKind::Loading,
        ServerStateKind::Ready,
        ServerStateKind::Generating,
        ServerStateKind::Error,
    ] {
        let image = tray_icon_for_state(s);
        let (r, g, b) = s.color_rgb();
        let i = (32 * 25 + 25) * 4;
        assert_eq!(&image.rgba()[i..i + 4], &[r, g, b, 255]);
    }
}
