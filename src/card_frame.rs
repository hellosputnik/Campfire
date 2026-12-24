// The game's texture atlas trims transparent margins. Keep its original 1024-unit
// coordinates so the art, rarity trim and banner register at every display scale.
use crate::names::game_entry;
use rune::{Align, Color, El, Family, Pixels, Side, TextStyle, col, el, text};
use std::{collections::HashMap, path::Path};

struct Layer {
    pixels: Pixels,
    left: f32,
    top: f32,
}

#[derive(Default)]
pub struct Frames(HashMap<String, Layer>);

fn pair(line: &str, label: &str) -> Option<(u32, u32)> {
    let (x, y) = line.trim().strip_prefix(label)?.split_once(',')?;
    Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
}

impl Frames {
    pub fn load(jar: &Path) -> Self {
        let mut frames = Self::default();
        let Some(bytes) = game_entry(jar, "cardui/cardui.atlas") else {
            return frames;
        };
        let atlas = String::from_utf8_lossy(&bytes);
        for page in atlas.lines().collect::<Vec<_>>().split(|l| l.is_empty()) {
            let Some(&name) = page.first() else { continue };
            if !matches!(
                name,
                "cardui.png" | "cardui2.png" | "cardui3.png" | "cardui4.png"
            ) {
                continue;
            }
            let Some(bytes) = game_entry(jar, &format!("cardui/{name}")) else {
                continue;
            };
            let Ok(sheet) = rune_image::png_rgba8(&bytes) else {
                continue;
            };
            for entry in page.windows(6) {
                let Some(id) = entry[0].strip_prefix("1024/") else {
                    continue;
                };
                if !(id.starts_with("frame_")
                    || id.starts_with("bg_")
                    || id.starts_with("banner_")
                    || id.ends_with("_orb"))
                {
                    continue;
                }
                if let Some(layer) = Layer::crop(&sheet, entry) {
                    frames.0.insert(id.into(), layer);
                }
            }
        }
        frames
    }
}

impl Layer {
    fn crop(sheet: &rune_image::RgbaImage, entry: &[&str]) -> Option<Self> {
        if entry[1].trim() != "rotate: false" {
            return None;
        }
        let (x, y) = pair(entry[2], "xy:")?;
        let (w, h) = pair(entry[3], "size:")?;
        let (_, original) = pair(entry[4], "orig:")?;
        let (left, bottom) = pair(entry[5], "offset:")?;
        let top = original.checked_sub(bottom)?.checked_sub(h)?;
        if w == 0
            || h == 0
            || x.checked_add(w)? > sheet.width()
            || y.checked_add(h)? > sheet.height()
        {
            return None;
        }
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for row in y..y + h {
            let start = ((row * sheet.width() + x) * 4) as usize;
            rgba.extend_from_slice(&sheet.as_raw()[start..start + (w * 4) as usize]);
        }
        Some(Self {
            pixels: Pixels::from_rgba(w, h, rgba),
            left: left as f32,
            top: top as f32,
        })
    }
    fn draw(&self, scale: f32) -> El {
        let (w, h) = self.pixels.size();
        position(
            scale,
            el().pixels(&self.pixels),
            self.left,
            self.top,
            w as f32,
            h as f32,
        )
    }
}

const SCALE: f32 = 0.36;
fn position(scale: f32, node: El, x: f32, y: f32, w: f32, h: f32) -> El {
    node.size(w * scale, h * scale)
        .absolute((x - 170.) * scale, (y - 46.) * scale)
}

pub(crate) fn font(size: f32) -> TextStyle {
    TextStyle::new(size, 700.)
        .family(Family::Named("Kreon"))
        .lh(size * 1.13)
}
fn outlined(value: &str, size: f32, color: Color, stroke: f32) -> El {
    let edge = Color::srgb(0x29202a);
    let mut label = text(value.to_owned())
        .font(font(size))
        .color(color)
        .align(Align::Center);
    for (dx, dy) in [(0., stroke), (0., -stroke), (stroke, 0.), (-stroke, 0.)] {
        label = label.text_shadow(dx, dy, 1., edge);
    }
    label
}

fn rules(body: &str, factor: f32) -> El {
    let lines: Vec<_> = body.lines().collect();
    let size = [16., 15., 14., 13., 12., 11.]
        .into_iter()
        .find(|&size| {
            lines
                .iter()
                .map(|s| rune::text::measure(s, &[], font(size), Some(173.)).1)
                .sum::<f32>()
                <= 98.
        })
        .unwrap_or(10.);
    let mut content = col().center().w_full();
    for line in lines {
        let tag = matches!(
            line,
            "Exhaust." | "Retain." | "Ethereal." | "Innate." | "Unplayable."
        );
        let ink = if tag {
            Color::srgb(0xffdb78)
        } else {
            Color::srgb(0xfff5e6)
        };
        content = content.child(
            text(line.to_owned())
                .font(font(size * factor))
                .color(ink)
                .text_shadow(0., 1., 1., Color::srgb(0x181728))
                .align(Align::Center)
                .w_full()
                .wrap(),
        );
    }
    content
}

// Hover changes reuse the anchored panel. Only the description fades in.
pub(crate) fn description(node: El, key: &str) -> El {
    node.key(format!("description-{key}"))
        .animated_changes()
        .frame_motion(rune::Anim::INSTANT)
        .transition(rune::Transition::opacity())
        .transition_motion(
            rune::Curve::tween(0.12, rune::Easing::EASE_OUT),
            rune::Anim::INSTANT,
        )
}

impl Frames {
    pub fn render(
        &self,
        card: &crate::preview::Preview,
        kind: &str,
        art: Option<&Pixels>,
        key: &str,
    ) -> Option<El> {
        Some(self.face(card, kind, art, Some(key), SCALE)?.anchored(
            key,
            Side::Left,
            Align::Center,
            10.,
        ))
    }
    pub fn inline(
        &self,
        card: &crate::preview::Preview,
        art: Option<&Pixels>,
        width: f32,
    ) -> Option<El> {
        self.face(card, card.kind.as_deref()?, art, None, width / 684.)
    }
    fn face(
        &self,
        card: &crate::preview::Preview,
        kind: &str,
        art: Option<&Pixels>,
        hover: Option<&str>,
        scale: f32,
    ) -> Option<El> {
        let factor = scale / SCALE;
        let place = |node, x, y, w, h| position(scale, node, x, y, w, h);
        let mark = |node: El, key: &str| {
            if hover.is_some() {
                node.key(key.to_owned())
            } else {
                node
            }
        };
        let color = card.path.split('/').nth(2)?;
        let (shape, background) = match color {
            "curse" => ("skill".to_owned(), "black"),
            "status" => ("skill".to_owned(), "colorless"),
            _ => (kind.to_lowercase(), color),
        };
        let tier = card.trim;
        let bg = self.0.get(&format!("bg_{shape}_{background}"))?;
        let border = self.0.get(&format!("frame_{shape}_{tier}"))?;
        let banner = self.0.get(&format!("banner_{tier}"))?;
        let mut panel = mark(el(), "item-preview")
            .size(684. * scale, 906. * scale)
            .child(place(
                el().fill(Color::srgb(0x08070e).alpha(0.42)).radius(5.),
                228.,
                118.,
                600.,
                834.,
            ))
            .child(bg.draw(scale));
        // Keep layer identities stable when an uncached painting arrives.
        let (y, height) = match shape.as_str() {
            "power" => (120., 433.),
            "skill" => (165., 380.),
            _ => (171., 380.),
        };
        let mut painting = mark(el(), "card-art");
        if let Some(image) = art {
            painting = painting.pixels(image);
        } else {
            painting = painting
                .center()
                .child(rune::icon(&crate::CARDS, 80. * factor));
        }
        panel = panel.child(place(painting, 262., y, 500., height));
        let name_color = if card.upgraded {
            Color::srgb(0xa8ff83)
        } else {
            Color::srgb(0xfff7e8)
        };
        let width = rune::text::measure(&card.name, &[], font(17.), None).0;
        let title_size = 17. * (155. / width.max(155.));
        panel = panel
            .child(mark(border.draw(scale), "card-frame"))
            .child(banner.draw(scale))
            .child(place(
                el().center().child(outlined(
                    &card.name,
                    title_size * factor,
                    name_color,
                    factor,
                )),
                286.,
                138.,
                452.,
                74.,
            ))
            .child(place(
                mark(el().center(), "card-type").label(kind).child(
                    text(kind.to_owned())
                        .font(font(11.5 * factor))
                        .color(Color::srgb(0x332b30)),
                ),
                448.,
                524.,
                128.,
                49.,
            ))
            .child(place(
                el().center().child(if let Some(key) = hover {
                    description(rules(&card.body, factor), key)
                } else {
                    rules(&card.body, factor)
                }),
                270.,
                586.,
                484.,
                292.,
            ));
        if card.cost != "-" {
            let orb = self
                .0
                .get(&format!("card_{color}_orb"))
                .or_else(|| self.0.get("card_colorless_orb"))?;
            panel = panel
                .child(place(el().pixels(&orb.pixels), 176., 54., 132., 144.))
                .child(place(
                    mark(el(), "card-energy")
                        .label(format!("{} Energy", card.cost))
                        .center()
                        .child(outlined(
                            &card.cost,
                            29. * factor,
                            Color::srgb(0xfff9e8),
                            1.6 * factor,
                        )),
                    176.,
                    60.,
                    132.,
                    140.,
                ));
        }
        Some(panel)
    }
}
