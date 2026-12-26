//! Оформление: палитра, шрифты, стиль стандартных виджетов egui.
//!
//! Цвета в коде называются по роли (`TEXT`, `ACCENT`, `LINE`), а не по значению: какой именно цвет
//! стоит за ролью, решает текущая палитра — тёмная или светлая тема плюс выбранный цвет акцента.
//! Акцент — один: переключатели, ползунки, выделение. Состояния сети
//! (зелёный «в порядке», жёлтый «медленно», красный «плохо») от акцента не зависят.

use std::cell::Cell;
use std::sync::Arc;

use eframe::egui::epaint::text::{FontTweak, VariationCoords};
use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, FontId, RichText, Shadow, Stroke,
    Vec2,
};

use crate::i18n::tr;

/// Роль цвета. В `Color32` превращается в момент отрисовки — по текущей палитре.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ink {
    Bg,
    Panel,
    Raised,
    RaisedHover,
    RaisedActive,
    Line,
    LineStrong,
    Text,
    Muted,
    Faint,
    Accent,
    AccentHover,
    OnAccent,
    Good,
    Warn,
    Bad,
    /// Готовый цвет, не из палитры (например, смесь двух ролей во время анимации).
    Raw(Color32),
}

pub const BG: Ink = Ink::Bg;
pub const PANEL: Ink = Ink::Panel;
pub const RAISED: Ink = Ink::Raised;
pub const RAISED_HOVER: Ink = Ink::RaisedHover;
pub const RAISED_ACTIVE: Ink = Ink::RaisedActive;
pub const LINE: Ink = Ink::Line;
pub const LINE_STRONG: Ink = Ink::LineStrong;
pub const TEXT: Ink = Ink::Text;
pub const MUTED: Ink = Ink::Muted;
pub const FAINT: Ink = Ink::Faint;
pub const ACCENT: Ink = Ink::Accent;
pub const ACCENT_HOVER: Ink = Ink::AccentHover;
/// Текст и значки поверх заливки акцентом.
pub const ON_ACCENT: Ink = Ink::OnAccent;
/// «Всё в порядке»: сеть есть, пинг хороший. Не меняется с цветом акцента.
pub const GOOD: Ink = Ink::Good;
pub const WARN: Ink = Ink::Warn;
pub const BAD: Ink = Ink::Bad;

impl Ink {
    pub fn get(self) -> Color32 {
        let p = palette();
        match self {
            Ink::Bg => p.bg,
            Ink::Panel => p.panel,
            Ink::Raised => p.raised,
            Ink::RaisedHover => p.raised_hover,
            Ink::RaisedActive => p.raised_active,
            Ink::Line => p.line,
            Ink::LineStrong => p.line_strong,
            Ink::Text => p.text,
            Ink::Muted => p.muted,
            Ink::Faint => p.faint,
            Ink::Accent => p.accent,
            Ink::AccentHover => p.accent_hover,
            Ink::OnAccent => p.on_accent,
            Ink::Good => p.good,
            Ink::Warn => p.warn,
            Ink::Bad => p.bad,
            Ink::Raw(color) => color,
        }
    }

    /// Тот же цвет, но прозрачнее: `0.1` — едва заметная заливка.
    pub fn gamma_multiply(self, factor: f32) -> Color32 {
        self.get().gamma_multiply(factor)
    }
}

impl From<Ink> for Color32 {
    fn from(ink: Ink) -> Self {
        ink.get()
    }
}

/// Тема: тёмная, светлая или та, что выбрана в системе.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    #[default]
    Dark,
    Light,
    System,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Dark, Mode::Light, Mode::System];

    /// Имя в файле настроек.
    pub fn id(self) -> &'static str {
        match self {
            Mode::Dark => "dark",
            Mode::Light => "light",
            Mode::System => "system",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.id() == id)
    }

    pub fn title(self) -> &'static str {
        match self {
            Mode::Dark => tr("Тёмная", "Dark"),
            Mode::Light => tr("Светлая", "Light"),
            Mode::System => tr("Системная", "System"),
        }
    }

    /// Тёмная ли тема сейчас. `system_dark` — что сообщила система; не сообщила — считаем тёмной.
    pub fn is_dark(self, system_dark: Option<bool>) -> bool {
        match self {
            Mode::Dark => true,
            Mode::Light => false,
            Mode::System => system_dark.unwrap_or(true),
        }
    }
}

/// Цвет акцента. Красного и жёлтого здесь нет намеренно: они заняты под «плохо» и «медленно».
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Accent {
    #[default]
    Green,
    Teal,
    Blue,
    Violet,
    Pink,
}

impl Accent {
    pub const ALL: [Accent; 5] = [Accent::Green, Accent::Teal, Accent::Blue, Accent::Violet, Accent::Pink];

    /// Имя в файле настроек.
    pub fn id(self) -> &'static str {
        match self {
            Accent::Green => "green",
            Accent::Teal => "teal",
            Accent::Blue => "blue",
            Accent::Violet => "violet",
            Accent::Pink => "pink",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.id() == id)
    }

    pub fn title(self) -> &'static str {
        match self {
            Accent::Green => tr("Зелёный", "Green"),
            Accent::Teal => tr("Бирюзовый", "Teal"),
            Accent::Blue => tr("Синий", "Blue"),
            Accent::Violet => tr("Фиолетовый", "Violet"),
            Accent::Pink => tr("Розовый", "Pink"),
        }
    }

    /// Сам цвет: на тёмном фоне — светлый и яркий, на светлом — плотный, чтобы белый текст
    /// на кнопке и цветной текст на белом читались.
    pub fn color(self, dark: bool) -> Color32 {
        let (on_dark, on_light) = match self {
            Accent::Green => ((61, 220, 132), (21, 128, 61)),
            Accent::Teal => ((45, 212, 191), (13, 124, 112)),
            Accent::Blue => ((96, 165, 250), (37, 99, 235)),
            Accent::Violet => ((167, 139, 250), (124, 58, 237)),
            Accent::Pink => ((244, 114, 182), (207, 36, 112)),
        };
        let (r, g, b) = if dark { on_dark } else { on_light };
        Color32::from_rgb(r, g, b)
    }
}

/// Все цвета интерфейса для одной темы и одного акцента.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub panel: Color32,
    pub raised: Color32,
    pub raised_hover: Color32,
    pub raised_active: Color32,
    pub line: Color32,
    pub line_strong: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub on_accent: Color32,
    pub good: Color32,
    pub warn: Color32,
    pub bad: Color32,
}

impl Palette {
    pub fn new(dark: bool, accent: Accent) -> Self {
        let rgb = Color32::from_rgb;
        let accent = accent.color(dark);
        if dark {
            // Нейтральный тёмный фон, без синевы.
            Self {
                dark,
                bg: rgb(14, 14, 16),
                panel: rgb(23, 23, 26),
                raised: rgb(32, 32, 36),
                raised_hover: rgb(40, 40, 45),
                raised_active: rgb(48, 48, 54),
                line: rgb(40, 40, 45),
                line_strong: rgb(62, 62, 69),
                text: rgb(237, 237, 240),
                muted: rgb(150, 150, 160),
                faint: rgb(104, 104, 114),
                accent,
                accent_hover: mix(accent, Color32::WHITE, 0.20),
                on_accent: mix(accent, rgb(6, 8, 10), 0.90),
                good: rgb(61, 220, 132),
                warn: rgb(242, 179, 76),
                bad: rgb(255, 92, 92),
            }
        } else {
            // Светлая: белые панели на светло-сером фоне; цвета состояний плотнее, чтобы читались текстом.
            Self {
                dark,
                bg: rgb(242, 242, 245),
                panel: rgb(255, 255, 255),
                raised: rgb(240, 240, 244),
                raised_hover: rgb(231, 231, 236),
                raised_active: rgb(220, 220, 227),
                line: rgb(230, 230, 235),
                line_strong: rgb(203, 203, 211),
                text: rgb(23, 23, 28),
                muted: rgb(96, 96, 108),
                faint: rgb(126, 126, 139),
                accent,
                accent_hover: mix(accent, Color32::BLACK, 0.10),
                on_accent: Color32::WHITE,
                good: rgb(21, 128, 61),
                warn: rgb(180, 83, 9),
                bad: rgb(220, 38, 38),
            }
        }
    }
}

thread_local! {
    /// Палитра, по которой сейчас рисуется окно. Интерфейс живёт в одном потоке.
    static CURRENT: Cell<Option<Palette>> = const { Cell::new(None) };
}

pub fn palette() -> Palette {
    CURRENT.with(|c| c.get()).unwrap_or_else(|| Palette::new(true, Accent::default()))
}

pub const RADIUS_PANEL: u8 = 12;
pub const RADIUS_CONTROL: u8 = 8;

/// Начертание текста: размер, насыщенность (ось `wght` вариативного шрифта), цвет.
#[derive(Clone, Copy)]
pub struct Type {
    pub size: f32,
    pub weight: f32,
    pub color: Ink,
    pub mono: bool,
    pub spacing: f32,
}

impl Type {
    pub const fn new(size: f32, weight: f32, color: Ink) -> Self {
        Self { size, weight, color, mono: false, spacing: 0.0 }
    }

    /// Моноширинный: цифры одной ширины, значение не «прыгает» при обновлении.
    pub const fn mono(mut self) -> Self {
        self.mono = true;
        self
    }

    pub const fn color(mut self, color: Ink) -> Self {
        self.color = color;
        self
    }

    pub const fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    pub const fn weight(mut self, weight: f32) -> Self {
        self.weight = weight;
        self
    }

    pub fn font(&self) -> FontId {
        if self.mono { FontId::monospace(self.size) } else { FontId::proportional(self.size) }
    }

    pub fn coords(&self) -> VariationCoords {
        let mut coords = VariationCoords::new([("wght", self.weight)]);
        if !self.mono && self.size >= 18.0 {
            // У Inter есть «оптический размер»: крупный текст рисуется плотнее и изящнее.
            coords.push("opsz", self.size.clamp(14.0, 32.0));
        }
        coords
    }

    pub fn rich(&self, text: impl Into<String>) -> RichText {
        let mut rich = RichText::new(text).font(self.font()).color(self.color).variation("wght", self.weight);
        if !self.mono && self.size >= 18.0 {
            rich = rich.variation("opsz", self.size.clamp(14.0, 32.0));
        }
        if self.spacing != 0.0 {
            rich = rich.extra_letter_spacing(self.spacing);
        }
        rich
    }
}

/// Основной текст.
pub const BODY: Type = Type::new(14.0, 430.0, TEXT);
/// Пояснения и второстепенные подписи.
pub const NOTE: Type = Type::new(12.5, 430.0, MUTED);
/// Заголовок раздела: мелкие прописные с разрядкой.
pub const CAPS: Type = Type { size: 11.0, weight: 600.0, color: FAINT, mono: false, spacing: 0.7 };
/// Значение в таблице или строке статистики.
pub const NUM: Type = Type::new(13.0, 480.0, TEXT).mono();

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let variable = |bytes: &'static [u8], weight: f32| {
        Arc::new(FontData::from_static(bytes).tweak(FontTweak {
            coords: VariationCoords::new([("wght", weight)]),
            ..Default::default()
        }))
    };
    fonts.font_data.insert("Inter".into(), variable(include_bytes!("../assets/fonts/InterVariable.ttf"), BODY.weight));
    fonts.font_data.insert("JetBrainsMono".into(), variable(include_bytes!("../assets/fonts/JetBrainsMono-wght.ttf"), NUM.weight));
    // Встроенные шрифты egui остаются запасными: в них знаки, которых нет в Inter.
    fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "Inter".into());
    fonts.families.entry(FontFamily::Monospace).or_default().insert(0, "JetBrainsMono".into());
    ctx.set_fonts(fonts);

    ctx.all_styles_mut(|style| {
        use egui::TextStyle::*;
        style.text_styles.insert(Body, FontId::proportional(BODY.size));
        style.text_styles.insert(Button, FontId::proportional(13.5));
        style.text_styles.insert(Heading, FontId::proportional(18.0));
        style.text_styles.insert(Monospace, FontId::monospace(NUM.size));
        style.text_styles.insert(Small, FontId::proportional(12.0));
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(12.0, 6.0);
        style.spacing.interact_size = Vec2::new(40.0, 32.0);
        style.spacing.slider_width = 112.0;
        // Подсказка не шире окна: за его край она выйти не может.
        style.spacing.tooltip_width = 280.0;
        style.spacing.slider_rail_height = 4.0;
        style.spacing.combo_height = 320.0;
        style.spacing.scroll = egui::style::ScrollStyle::floating();
        style.interaction.selectable_labels = false;
        style.interaction.tooltip_delay = 0.35;
    });
}

/// Перекрасить интерфейс: палитра становится текущей, стандартные виджеты egui получают её цвета.
/// Вызывается при запуске и когда в настройках сменили тему или акцент.
pub fn apply(ctx: &egui::Context, p: Palette) {
    CURRENT.with(|c| c.set(Some(p)));
    ctx.set_theme(if p.dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.all_styles_mut(|style| {
        let v = &mut style.visuals;
        v.dark_mode = p.dark;
        v.panel_fill = p.bg;
        // Всплывающие списки и подсказки: на тёмной теме — светлее панели, на светлой — белые.
        v.window_fill = if p.dark { p.raised } else { p.panel };
        v.window_stroke = Stroke::new(1.0, p.line_strong);
        v.window_corner_radius = CornerRadius::same(RADIUS_CONTROL);
        v.menu_corner_radius = CornerRadius::same(RADIUS_CONTROL);
        v.window_shadow = Shadow::NONE;
        v.popup_shadow = Shadow::NONE;
        v.extreme_bg_color = p.panel;
        v.faint_bg_color = p.panel;
        v.override_text_color = Some(p.text);
        v.selection.bg_fill = p.accent.gamma_multiply(if p.dark { 0.32 } else { 0.22 });
        v.selection.stroke = Stroke::new(1.0, p.accent);
        v.hyperlink_color = p.accent;
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Circle;
        v.interact_cursor = Some(CursorIcon::PointingHand);
        let radius = CornerRadius::same(RADIUS_CONTROL);
        let w = &mut v.widgets;
        for state in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            state.corner_radius = radius;
            state.expansion = 0.0;
        }
        w.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
        w.noninteractive.fg_stroke = Stroke::new(1.0, p.muted);
        w.inactive.weak_bg_fill = p.raised;
        w.inactive.bg_fill = p.line_strong;
        w.inactive.bg_stroke = Stroke::new(1.0, p.line);
        w.inactive.fg_stroke = Stroke::new(1.0, p.text);
        w.hovered.weak_bg_fill = p.raised_hover;
        w.hovered.bg_fill = p.faint;
        w.hovered.bg_stroke = Stroke::new(1.0, p.line_strong);
        w.hovered.fg_stroke = Stroke::new(1.5, p.text);
        w.active.weak_bg_fill = p.raised_active;
        w.active.bg_fill = p.muted;
        w.active.bg_stroke = Stroke::new(1.0, p.line_strong);
        w.active.fg_stroke = Stroke::new(1.5, p.text);
        w.open.weak_bg_fill = p.raised_hover;
        w.open.bg_fill = p.raised;
        w.open.bg_stroke = Stroke::new(1.0, p.line_strong);
    });
}

/// Смешать два цвета: `t = 0` — первый, `t = 1` — второй.
pub fn mix(a: impl Into<Color32>, b: impl Into<Color32>, t: f32) -> Color32 {
    let (a, b) = (a.into(), b.into());
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}

/// Насколько два цвета различимы: отношение яркостей по WCAG, от 1 (одинаковые) до 21 (чёрный на белом).
#[cfg(test)]
fn contrast(a: Color32, b: Color32) -> f32 {
    let lum = |c: Color32| {
        let ch = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mix_blends_between_two_colours() {
        let (line, accent) = (LINE.get(), ACCENT.get());
        assert_eq!(mix(LINE, ACCENT, 0.0), line);
        assert_eq!(mix(LINE, ACCENT, 1.0), accent);
        assert_eq!(mix(Color32::from_rgb(0, 0, 0), Color32::from_rgb(200, 100, 50), 0.5), Color32::from_rgb(100, 50, 25));
        assert_eq!(mix(LINE, ACCENT, 7.0), accent);
    }

    #[test]
    fn large_proportional_text_gets_an_optical_size() {
        let axes = |ty: Type| ty.coords().as_ref().iter().map(|(tag, v)| (tag.to_string(), *v)).collect::<Vec<_>>();
        assert_eq!(axes(BODY), [("wght".to_string(), 430.0)]);
        assert_eq!(axes(Type::new(40.0, 600.0, TEXT)), [("wght".to_string(), 600.0), ("opsz".to_string(), 32.0)]);
        assert_eq!(axes(Type::new(40.0, 600.0, TEXT).mono()), [("wght".to_string(), 600.0)]);
    }

    #[test]
    fn roles_follow_the_current_palette() {
        // Без выбранной палитры — тёмная с зелёным акцентом: так программа выглядела до появления выбора.
        assert_eq!(palette(), Palette::new(true, Accent::Green));
        assert_eq!((ACCENT.get(), GOOD.get()), (Color32::from_rgb(61, 220, 132), Color32::from_rgb(61, 220, 132)));
        let light_blue = Palette::new(false, Accent::Blue);
        CURRENT.with(|c| c.set(Some(light_blue)));
        assert_eq!((ACCENT.get(), TEXT.get(), PANEL.get()), (light_blue.accent, light_blue.text, Color32::WHITE));
        // Цвет «в порядке» не зависит от акцента.
        assert_eq!(GOOD.get(), Palette::new(false, Accent::Green).good);
        assert_eq!(Ink::Raw(Color32::RED).get(), Color32::RED);
        CURRENT.with(|c| c.set(None));
    }

    #[test]
    fn ids_round_trip() {
        for mode in Mode::ALL {
            assert_eq!(Mode::from_id(mode.id()), Some(mode));
        }
        for accent in Accent::ALL {
            assert_eq!(Accent::from_id(accent.id()), Some(accent));
        }
        assert_eq!((Mode::from_id("sepia"), Accent::from_id("")), (None, None));
    }

    #[test]
    fn system_mode_follows_the_system_and_defaults_to_dark() {
        assert!(Mode::Dark.is_dark(Some(false)) && !Mode::Light.is_dark(Some(true)));
        assert!(!Mode::System.is_dark(Some(false)) && Mode::System.is_dark(Some(true)) && Mode::System.is_dark(None));
    }

    /// Каждая тема с каждым акцентом должна читаться: текст на панели и на фоне, текст на кнопке
    /// с заливкой акцентом, цветные надписи состояний на панели.
    #[test]
    fn every_palette_is_readable() {
        for dark in [true, false] {
            for accent in Accent::ALL {
                let p = Palette::new(dark, accent);
                let name = format!("{} / {}", if dark { "тёмная" } else { "светлая" }, accent.id());
                for (what, fg, bg, at_least) in [
                    ("текст на панели", p.text, p.panel, 12.0),
                    ("пояснения на панели", p.muted, p.panel, 4.5),
                    ("пояснения на фоне", p.muted, p.bg, 4.5),
                    ("мелкие подписи на панели", p.faint, p.panel, 3.0),
                    ("текст на кнопке с акцентом", p.on_accent, p.accent, 4.5),
                    ("текст на кнопке под курсором", p.on_accent, p.accent_hover, 4.5),
                    ("акцент на панели", p.accent, p.panel, 4.5),
                    ("«в порядке» на панели", p.good, p.panel, 4.5),
                    ("«медленно» на панели", p.warn, p.panel, 4.5),
                    ("«плохо» на панели", p.bad, p.panel, 4.5),
                ] {
                    let got = contrast(fg, bg);
                    assert!(got >= at_least, "{name}: {what} — контраст {got:.2}, нужно не меньше {at_least}");
                }
                // Панель должна отделяться от фона, а линии — быть видны на панели.
                assert_ne!(p.panel, p.bg, "{name}");
                assert!(contrast(p.line_strong, p.panel) >= 1.3, "{name}: линия на панели");
            }
        }
    }
}
