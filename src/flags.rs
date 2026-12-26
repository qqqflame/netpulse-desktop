//! Флаги стран по двухбуквенному коду.
//!
//! egui не умеет цветные эмодзи, поэтому флаги — картинки: один атлас PNG, встроенный в программу
//! (`assets/flags/atlas.png`, набор flag-icons, вариант 4:3). Какой флаг в какой ячейке — в
//! `assets/flags/codes.txt`; оба файла делает `scripts/make_flags.py`.

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Stroke, StrokeKind, TextureFilter, TextureHandle, TextureOptions, TextureWrapMode, Ui, Vec2};
use eframe::epaint::RectShape;

use crate::theme::TEXT;

/// Отношение ширины флага к высоте.
pub const ASPECT: f32 = 4.0 / 3.0;

/// Раскладка атласа: размер ячейки, поле вокруг неё, число столбцов и коды по порядку ячеек.
#[derive(Debug, PartialEq)]
pub struct Sheet {
    cell: [f32; 2],
    pad: f32,
    cols: usize,
    codes: Vec<String>,
}

impl Sheet {
    /// В codes.txt — исходная сетка 64×48 с полями 8. В PNG та же сетка в масштабе 5/8:
    /// самый крупный флаг 20×15 точек на Retina занимает ровно 40×30 пикселей.
    fn embedded() -> Option<Self> {
        let mut sheet = Self::parse(include_str!("../assets/flags/codes.txt"))?;
        sheet.cell = sheet.cell.map(|n| n * 5.0 / 8.0);
        sheet.pad *= 5.0 / 8.0;
        Some(sheet)
    }

    /// Первая строка — «ширина высота поле столбцы», вторая — коды через пробел.
    pub fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let head: Vec<f32> = lines.next()?.split_whitespace().filter_map(|v| v.parse().ok()).collect();
        let [w, h, pad, cols] = head[..] else { return None };
        let codes: Vec<String> = lines.next()?.split_whitespace().map(str::to_string).collect();
        (w > 0.0 && h > 0.0 && cols >= 1.0 && !codes.is_empty()).then_some(Self { cell: [w, h], pad, cols: cols as usize, codes })
    }

    /// Размер атласа в пикселях, каким он должен быть при такой раскладке.
    pub fn size(&self) -> [f32; 2] {
        let rows = self.codes.len().div_ceil(self.cols);
        [self.cols as f32 * (self.cell[0] + self.pad * 2.0), rows as f32 * (self.cell[1] + self.pad * 2.0)]
    }

    /// Где в атласе флаг страны, в пикселях. Код — как его отдают гео-базы: «JP»; регистр не важен.
    pub fn cell(&self, code: &str) -> Option<Rect> {
        if code.len() != 2 {
            return None;
        }
        let code = code.to_ascii_uppercase();
        let i = self.codes.binary_search(&code).ok()?;
        let step = Vec2::new(self.cell[0] + self.pad * 2.0, self.cell[1] + self.pad * 2.0);
        let min = Pos2::new((i % self.cols) as f32 * step.x + self.pad, (i / self.cols) as f32 * step.y + self.pad);
        Some(Rect::from_min_size(min, Vec2::new(self.cell[0], self.cell[1])))
    }
}

pub struct Flags {
    sheet: Option<Sheet>,
    texture: Option<TextureHandle>,
}

impl Flags {
    pub fn load(ctx: &egui::Context) -> Self {
        let sheet = Sheet::embedded();
        // PNG разбирает та же библиотека, которой eframe читает иконку окна.
        let image = eframe::icon_data::from_png_bytes(include_bytes!("../assets/flags/atlas.png")).ok();
        // Картинка и раскладка делаются одним скриптом; если они разошлись, флаги не рисуются вовсе —
        // это лучше, чем показать флаг другой страны.
        let fits = |image: &egui::IconData| sheet.as_ref().is_some_and(|s| s.size() == [image.width as f32, image.height as f32]);
        let texture = image.filter(fits).map(|image| {
            let pixels = egui::ColorImage::from_rgba_unmultiplied([image.width as usize, image.height as usize], &image.rgba);
            // Флаг на экране в несколько раз меньше, чем в атласе: без уменьшенных копий (mipmap) он рябит.
            let options = TextureOptions {
                magnification: TextureFilter::Linear,
                minification: TextureFilter::Linear,
                wrap_mode: TextureWrapMode::ClampToEdge,
                mipmap_mode: Some(TextureFilter::Linear),
            };
            ctx.load_texture("flags", pixels, options)
        });
        Self { sheet, texture }
    }

    /// Нарисовать флаг в `rect`. Нет такого кода — ничего не рисует и возвращает `false`.
    pub fn paint(&self, ui: &Ui, code: &str, rect: Rect) -> bool {
        let (Some(sheet), Some(texture)) = (&self.sheet, &self.texture) else { return false };
        let Some(cell) = sheet.cell(code) else { return false };
        let size = texture.size_vec2();
        let uv = Rect::from_min_max(Pos2::new(cell.min.x / size.x, cell.min.y / size.y), Pos2::new(cell.max.x / size.x, cell.max.y / size.y));
        let radius = CornerRadius::same(2);
        ui.painter().add(RectShape::filled(rect, radius, Color32::WHITE).with_texture(texture.id(), uv));
        // Волосная рамка: белый флаг не сливается со светлой панелью, тёмный — с тёмной.
        ui.painter().rect_stroke(rect, radius, Stroke::new(1.0, TEXT.gamma_multiply(0.18)), StrokeKind::Inside);
        true
    }
}

/// Прямоугольник флага высотой `height`, прижатый левым краем к `left_center`.
pub fn slot(left_center: Pos2, height: f32) -> Rect {
    Rect::from_min_size(Pos2::new(left_center.x, left_center.y - height / 2.0), Vec2::new((height * ASPECT).round(), height))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet() -> Sheet {
        Sheet::embedded().expect("codes.txt разбирается")
    }

    #[test]
    fn atlas_matches_its_layout() {
        let sheet = sheet();
        let image = eframe::icon_data::from_png_bytes(include_bytes!("../assets/flags/atlas.png")).expect("atlas.png — правильный PNG");
        assert_eq!([image.width as f32, image.height as f32], sheet.size());
        // Коды отсортированы (по ним идёт двоичный поиск), без повторов, все из двух прописных букв.
        assert!(sheet.codes.windows(2).all(|w| w[0] < w[1]));
        assert!(sheet.codes.iter().all(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_uppercase())));
        assert!(sheet.codes.len() >= 249, "стран и территорий ISO 3166-1 — 249, в атласе {}", sheet.codes.len());
    }

    #[test]
    fn atlas_is_retina_sized_with_extruded_edges() {
        let sheet = sheet();
        assert_eq!(sheet.cell, [40.0, 30.0]);
        assert_eq!(sheet.pad, 5.0);
        let image = eframe::icon_data::from_png_bytes(include_bytes!("../assets/flags/atlas.png")).unwrap();
        assert!(image.rgba.len() < 2_200_000);
        let pixel = |x: i32, y: i32| {
            let i = (y as usize * image.width as usize + x as usize) * 4;
            &image.rgba[i..i + 4]
        };
        for code in &sheet.codes {
            let rect = sheet.cell(code).unwrap();
            let (x, y) = (rect.min.x as i32, rect.min.y as i32);
            for dy in -5..35 {
                for dx in -5..45 {
                    assert_eq!(pixel(x + dx, y + dy), pixel(x + dx.clamp(0, 39), y + dy.clamp(0, 29)), "{code}");
                }
            }
        }
    }

    #[test]
    fn every_flag_is_painted_and_opaque() {
        let sheet = sheet();
        let image = eframe::icon_data::from_png_bytes(include_bytes!("../assets/flags/atlas.png")).unwrap();
        let alpha = |x: f32, y: f32| image.rgba[(y as usize * image.width as usize + x as usize) * 4 + 3];
        for code in &sheet.codes {
            let cell = sheet.cell(code).unwrap();
            for (x, y) in [(cell.min.x, cell.min.y), (cell.max.x - 1.0, cell.max.y - 1.0), (cell.center().x, cell.center().y)] {
                assert_eq!(alpha(x, y), 255, "{code}: прозрачный пиксель в ячейке флага");
            }
            // Поле вокруг ячейки тоже закрашено: при уменьшении на экране к краю флага ничего не подмешивается.
            assert_eq!(alpha(cell.min.x - sheet.pad, cell.min.y - sheet.pad), 255, "{code}: поле вокруг флага пустое");
        }
    }

    #[test]
    fn lookup_by_code() {
        let sheet = sheet();
        for code in ["RU", "JP", "KR", "US", "DE", "NL", "FI", "TR", "KZ", "GB", "EU"] {
            assert!(sheet.cell(code).is_some(), "нет флага {code}");
        }
        assert_eq!(sheet.cell("jp"), sheet.cell("JP"));
        assert_ne!(sheet.cell("JP"), sheet.cell("KR"));
        for bad in ["", "J", "JPN", "ZZ", "яп", "1A"] {
            assert_eq!(sheet.cell(bad), None, "{bad:?}");
        }
        // Первая ячейка начинается после поля, ячейки не выходят за атлас.
        let first = sheet.cell(&sheet.codes[0]).unwrap();
        assert_eq!(first.min, Pos2::new(sheet.pad, sheet.pad));
        let last = sheet.cell(sheet.codes.last().unwrap()).unwrap();
        assert!(last.max.x <= sheet.size()[0] && last.max.y <= sheet.size()[1]);
    }

    #[test]
    fn layout_file_format() {
        let sheet = Sheet::parse("64 48 8 2\nAA BB CC\n").unwrap();
        assert_eq!(sheet.size(), [160.0, 128.0]);
        assert_eq!(sheet.cell("CC").unwrap().min, Pos2::new(8.0, 72.0));
        for broken in ["", "64 48 8\nAA", "64 48 8 2", "0 48 8 2\nAA", "x y z w\nAA"] {
            assert_eq!(Sheet::parse(broken), None, "{broken:?}");
        }
    }

    #[test]
    fn slot_keeps_the_aspect() {
        let rect = slot(Pos2::new(10.0, 100.0), 15.0);
        assert_eq!((rect.min, rect.size()), (Pos2::new(10.0, 92.5), Vec2::new(20.0, 15.0)));
    }
}
