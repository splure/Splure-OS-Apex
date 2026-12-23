use eframe::egui::{
    Color32, ColorImage, Context, FontData, FontDefinitions, FontFamily, TextureHandle,
    TextureOptions, Visuals,
};

pub const BG: Color32 = Color32::from_rgb(0x05, 0x05, 0x05);
pub const TEXT: Color32 = Color32::from_rgb(0xEC, 0xEB, 0xF0);
pub const MUTED: Color32 = Color32::from_rgb(0xA9, 0xA5, 0xB5);
pub const FAINT: Color32 = Color32::from_rgb(0x8A, 0x86, 0x97);
pub const BLUE: Color32 = Color32::from_rgb(0x47, 0x9E, 0xD6);
pub const BLUE_TEXT: Color32 = Color32::from_rgb(0x78, 0xB9, 0xE2);
pub const RED: Color32 = Color32::from_rgb(0xDF, 0x45, 0x45);
pub const XMAS_TEXT: Color32 = Color32::from_rgb(0x59, 0xB0, 0x87);
pub const GREEN: Color32 = Color32::from_rgb(0x58, 0xA9, 0x7E);
pub const WARN: Color32 = Color32::from_rgb(0xF5, 0xDE, 0x1F);
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x0A, 0x0A, 0x0A);

/// Silver heading gradient from splure.cc: #fff 0%, #e8f0fa 38%, #8fa2bb 100%.
#[allow(dead_code)]
pub const SILVER: [(f32, Color32); 3] = [
    (0.0, Color32::from_rgb(0xFF, 0xFF, 0xFF)),
    (0.38, Color32::from_rgb(0xE9, 0xF0, 0xF8)),
    (1.0, Color32::from_rgb(0x91, 0xA2, 0xB7)),
];

#[allow(dead_code)]
pub fn silver(t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    for w in SILVER.windows(2) {
        if t <= w[1].0 {
            return mix(w[0].1, w[1].1, (t - w[0].0) / (w[1].0 - w[0].0));
        }
    }
    SILVER[SILVER.len() - 1].1
}

pub const IC_HOME: &str = "\u{E80F}";
pub const IC_OPTIONS: &str = "\u{E9E9}";
pub const IC_DELETE: &str = "\u{E74D}";
pub const IC_BRUSH: &str = "\u{E771}";
pub const IC_APPS: &str = "\u{E71D}";
pub const IC_WRENCH: &str = "\u{E90F}";
pub const IC_CODE: &str = "\u{E943}";
pub const IC_HEART: &str = "\u{EB51}";
pub const IC_CHAT: &str = "\u{E8BD}";

pub struct Theme {
    pub accent: Color32,
    pub accent_text: Color32,
    pub accent_soft: Color32,
    pub card: Color32,
    pub radius: f32,
}

impl Theme {
    pub fn new(xm: f32) -> Self {
        let accent = mix(BLUE, RED, xm);
        Self {
            accent,
            accent_text: mix(BLUE_TEXT, XMAS_TEXT, xm),
            accent_soft: with_alpha(accent, 0x24),
            card: Color32::from_rgba_unmultiplied(8, 8, 8, 46),
            radius: 6.0,
        }
    }
}

/// Pulls a color 15% toward its grey.
pub fn desat(c: [f32; 3]) -> [f32; 3] {
    let y = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
    [y + (c[0] - y) * 0.85, y + (c[1] - y) * 0.85, y + (c[2] - y) * 0.85]
}

pub fn border() -> Color32 {
    Color32::from_rgba_unmultiplied(255, 255, 255, 11)
}

pub fn with_alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}

pub fn load_texture(ctx: &Context, name: &str, bytes: &[u8]) -> Option<TextureHandle> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let ci = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture(name, ci, TextureOptions::LINEAR))
}

pub fn install(ctx: &Context) -> bool {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "helv".into(),
        FontData::from_static(include_bytes!("../assets/Geist-Regular.ttf")).into(),
    );
    fonts.font_data.insert(
        "helv-bold".into(),
        FontData::from_static(include_bytes!("../assets/Geist-Bold.ttf")).into(),
    );
    fonts
        .families
        .get_mut(&FontFamily::Proportional)
        .unwrap()
        .insert(0, "helv".into());
    fonts.families.insert(
        FontFamily::Name("bold".into()),
        vec!["helv-bold".into(), "helv".into()],
    );

    let mut icons = vec![];
    for path in [
        r"C:\Windows\Fonts\SegoeIcons.ttf",
        r"C:\Windows\Fonts\segmdl2.ttf",
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("icons".into(), FontData::from_owned(bytes).into());
            icons.push("icons".to_string());
            break;
        }
    }
    let found = !icons.is_empty();
    icons.push("helv".into());
    fonts
        .families
        .insert(FontFamily::Name("icons".into()), icons);
    ctx.set_fonts(fonts);
    ctx.data_mut(|d| d.insert_temp(eframe::egui::Id::new("icons-ok"), found));

    let mut v = Visuals::dark();
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = BG;
    v.override_text_color = Some(TEXT);
    ctx.set_visuals(v);
    found
}
