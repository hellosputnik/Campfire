use rune::{Color, Icon, Pixels};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hero {
    Ironclad,
    Silent,
    Defect,
    Watcher,
}

impl Hero {
    pub const ALL: [Self; 4] = [Self::Ironclad, Self::Silent, Self::Defect, Self::Watcher];

    pub fn parse(file: &str) -> Option<(Self, Option<&str>)> {
        let stem = file.strip_suffix(".autosave")?;
        let (name, profile) = match stem.split_once('_') {
            Some((n, name)) if !n.is_empty() && n.bytes().all(|v| v.is_ascii_digit()) => {
                (name, Some(n))
            }
            _ => (stem, None),
        };
        let hero = match name {
            "IRONCLAD" => Self::Ironclad,
            "THE_SILENT" => Self::Silent,
            "DEFECT" => Self::Defect,
            "WATCHER" => Self::Watcher,
            _ => return None,
        };
        Some((hero, profile))
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Ironclad => "Ironclad",
            Self::Silent => "Silent",
            Self::Defect => "Defect",
            Self::Watcher => "Watcher",
        }
    }

    pub fn emblem(self) -> &'static Icon {
        static BLADE: Icon = Icon::svg("blade", include_str!("../assets/blade.svg"));
        static LEAF: Icon = Icon::svg("leaf", include_str!("../assets/leaf.svg"));
        static CORE: Icon = Icon::svg("core", include_str!("../assets/core.svg"));
        static EYE: Icon = Icon::svg("eye", include_str!("../assets/eye.svg"));
        match self {
            Self::Ironclad => &BLADE,
            Self::Silent => &LEAF,
            Self::Defect => &CORE,
            Self::Watcher => &EYE,
        }
    }

    pub fn color(self, dark: bool) -> Color {
        let (on_dark, on_light) = match self {
            Self::Ironclad => (0xff8971, 0x9a261c),
            Self::Silent => (0xa9df78, 0x356820),
            Self::Defect => (0x8bdafa, 0x166080),
            Self::Watcher => (0xe3afff, 0x783e8f),
        };
        Color::srgb(if dark { on_dark } else { on_light })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_all_profiles() {
        for (file, hero) in [
            ("IRONCLAD", Hero::Ironclad),
            ("THE_SILENT", Hero::Silent),
            ("DEFECT", Hero::Defect),
            ("WATCHER", Hero::Watcher),
        ] {
            assert_eq!(Hero::parse(&format!("{file}.autosave")), Some((hero, None)));
            assert_eq!(
                Hero::parse(&format!("2_{file}.autosave")),
                Some((hero, Some("2")))
            );
        }
        assert_eq!(Hero::parse("OTHER.autosave"), None);
    }
}

// Keep only display-sized copies in memory. The game supplies the paintings.
pub struct Portrait {
    pub face: Pixels,
    pub scene: Pixels,
}

impl Portrait {
    pub fn load(game: &Path, hero: Hero) -> Option<Self> {
        let entry = format!(
            "images/ui/charSelect/{}Portrait.jpg",
            hero.name().to_lowercase()
        );
        let bytes = crate::names::game_entry(&game.join("desktop-1.0.jar"), &entry)?;
        let image = rune_jpeg::decode_rgba8(
            &bytes,
            rune_jpeg::DecodeLimits {
                max_width: 4096,
                max_height: 2560,
                ..Default::default()
            },
        )
        .ok()?;
        let (w, h) = (image.info.width as usize, image.info.height as usize);
        // Focus on each face in the 16:10 character selection paintings.
        let (left, top, side) = match hero {
            Hero::Ironclad => (179, 0, 136),
            Hero::Silent => (212, 0, 128),
            Hero::Defect => (196, 3, 131),
            Hero::Watcher => (115, 16, 111),
        };
        let scale = |n: usize| n * w / 340;
        let side = scale(side).min(h);
        let x = scale(left).min(w - side);
        let y = scale(top).min(h - side);
        if side < 4 {
            return None;
        }
        Some(Self {
            face: thumbnail(&image.pixels, w, x, y, side, side),
            scene: thumbnail(&image.pixels, w, 0, 0, w, h),
        })
    }
}

// Average 4x4 blocks once during loading to avoid aliasing and retaining full-size textures.
fn thumbnail(data: &[u8], stride: usize, x: usize, y: usize, w: usize, h: usize) -> Pixels {
    let mut out = Vec::with_capacity(w / 4 * (h / 4) * 4);
    for j in 0..h / 4 {
        for i in 0..w / 4 {
            let mut rgb = [0u16; 3];
            for dy in 0..4 {
                let start = ((y + j * 4 + dy) * stride + x + i * 4) * 4;
                for pixel in data[start..start + 16].as_chunks::<4>().0 {
                    for c in 0..3 {
                        rgb[c] += pixel[c] as u16;
                    }
                }
            }
            out.extend(rgb.map(|v| (v / 16) as u8));
            out.push(255);
        }
    }
    Pixels::from_rgba((w / 4) as u32, (h / 4) as u32, out)
}

#[cfg(test)]
mod portrait_tests {
    use super::*;

    #[test]
    fn missing_installation_has_no_portrait() {
        assert!(Portrait::load(Path::new("Cargo.toml"), Hero::Watcher).is_none());
    }

    #[test]
    fn face_crop_respects_row_stride() {
        let mut data = vec![0; 8 * 8 * 4];
        for row in &mut data.as_chunks_mut::<32>().0[4..] {
            row[16..].fill(180);
        }
        let crop = thumbnail(&data, 8, 4, 4, 4, 4);
        assert_eq!(crop.rgba(), [180, 180, 180, 255]);
    }
}
