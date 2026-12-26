//! Свои элементы интерфейса: текст с точным начертанием, панели, кнопки, значки, график пинга.

use std::sync::Arc;

use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Frame, Galley, Margin, Mesh, Pos2, Rect, Response, Sense, Shape,
    Stroke, StrokeKind, Ui, Vec2,
};

use crate::theme::{
    self, Ink, Type, ACCENT, ACCENT_HOVER, BAD, FAINT, LINE, LINE_STRONG, MUTED, ON_ACCENT, PANEL, RADIUS_PANEL, RAISED,
    RAISED_ACTIVE, RAISED_HOVER, TEXT,
};

// ------------------------------------------------------------------ текст

/// Одна строка текста, готовая к отрисовке. Куски разного размера стоят на общей базовой линии:
/// «187 Мбит/с» — крупное число и мелкая единица не «проваливаются» друг относительно друга.
pub struct Line {
    /// Кусок и смещение его левого верхнего угла от угла строки.
    pieces: Vec<(Arc<Galley>, Vec2)>,
    pub size: Vec2,
    /// Текст не поместился и обрезан многоточием.
    pub elided: bool,
}

/// Собрать строку из кусков с разным начертанием. Не помещается в `max_width` — обрезается многоточием.
pub fn layout(ui: &Ui, spans: &[(&str, Type)], max_width: f32) -> Line {
    // Подряд идущие куски одного размера и шрифта — один блок; блоки выравниваются по базовой линии.
    let mut blocks: Vec<(Arc<Galley>, f32, f32)> = Vec::new();
    let (mut x, mut elided, mut i) = (0.0f32, false, 0);
    while i < spans.len() && !elided {
        let key = (spans[i].1.size, spans[i].1.mono);
        let room = max_width - x;
        if room < 4.0 {
            elided = true;
            break;
        }
        let mut job = LayoutJob::default();
        while i < spans.len() && (spans[i].1.size, spans[i].1.mono) == key {
            let (text, ty) = spans[i];
            job.append(
                text,
                0.0,
                TextFormat {
                    font_id: ty.font(),
                    color: ty.color.get(),
                    coords: ty.coords(),
                    extra_letter_spacing: ty.spacing,
                    ..Default::default()
                },
            );
            i += 1;
        }
        job.wrap = TextWrapping { max_width: room, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
        let galley = ui.painter().layout_job(job);
        let baseline = galley.rows.first().and_then(|r| r.row.glyphs.first()).map(|g| g.pos.y).unwrap_or(galley.size().y * 0.8);
        elided |= galley.elided;
        let width = galley.size().x;
        blocks.push((galley, x, baseline));
        x += width;
    }
    let ascent = blocks.iter().map(|b| b.2).fold(0.0, f32::max);
    let descent = blocks.iter().map(|b| b.0.size().y - b.2).fold(0.0, f32::max);
    Line {
        pieces: blocks.into_iter().map(|(galley, x, baseline)| (galley, Vec2::new(x, ascent - baseline))).collect(),
        size: Vec2::new(x, ascent + descent),
        elided,
    }
}

/// Нарисовать готовую строку, привязав её к точке `pos` углом или серединой `anchor`.
pub fn paint(ui: &Ui, pos: Pos2, anchor: Align2, line: &Line) -> Rect {
    let rect = anchor.anchor_size(pos, line.size);
    for (galley, offset) in &line.pieces {
        ui.painter().galley(rect.min + *offset, galley.clone(), TEXT.get());
    }
    rect
}

/// Строка текста как элемент раскладки. Длинная обрезается по доступной ширине; полный текст — в подсказке.
pub fn spans(ui: &mut Ui, parts: &[(&str, Type)]) -> Response {
    let line = layout(ui, parts, ui.available_width());
    let (rect, response) = ui.allocate_exact_size(line.size, Sense::hover());
    if ui.is_rect_visible(rect) {
        paint(ui, rect.min, Align2::LEFT_TOP, &line);
    }
    if line.elided {
        response.on_hover_text(parts.iter().map(|p| p.0).collect::<String>())
    } else {
        response
    }
}

pub fn label(ui: &mut Ui, text: &str, ty: Type) -> Response {
    spans(ui, &[(text, ty)])
}

/// Абзац с переносами — для пояснений.
pub fn note(ui: &mut Ui, text: impl Into<String>, ty: Type) -> Response {
    ui.add(egui::Label::new(ty.rich(text)).wrap())
}

/// Склонение после числа: `plural(5, ["база", "базы", "баз"])`.
pub fn plural(n: usize, forms: [&'static str; 3]) -> &'static str {
    match (n % 10, n % 100) {
        (1, t) if t != 11 => forms[0],
        (2..=4, t) if !(12..=14).contains(&t) => forms[1],
        _ => forms[2],
    }
}

// ------------------------------------------------------------------ панели и линии

/// Плоская панель: чуть светлее фона, без рамки и тени.
pub fn panel<R>(ui: &mut Ui, margin: i8, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(PANEL.get())
        .corner_radius(CornerRadius::same(RADIUS_PANEL))
        .inner_margin(Margin::same(margin))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Волосная линия на всю доступную ширину.
pub fn hline(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, LINE));
}

// ------------------------------------------------------------------ кнопки

fn framed(ui: &mut Ui, text: &str, color: Ink, fills: [Color32; 3], stroke: Option<[Ink; 2]>) -> Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for (state, fill) in [&mut w.inactive, &mut w.hovered, &mut w.active].into_iter().zip(fills) {
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::NONE;
        }
        if let Some([idle, hover]) = stroke {
            w.inactive.bg_stroke = Stroke::new(1.0, idle);
            w.hovered.bg_stroke = Stroke::new(1.0, hover);
            w.active.bg_stroke = Stroke::new(1.0, hover);
        }
        ui.add(egui::Button::new(Type::new(13.5, 560.0, color).rich(text)).min_size(Vec2::new(0.0, 32.0)))
    })
    .inner
}

/// Обычная кнопка: контур без заливки.
pub fn quiet(ui: &mut Ui, text: &str) -> Response {
    framed(ui, text, TEXT, [Color32::TRANSPARENT, RAISED.get(), RAISED_HOVER.get()], Some([LINE_STRONG, FAINT]))
}

/// Действие-ссылка: только текст, при наведении меняет цвет на `hover`.
pub fn link(ui: &mut Ui, text: &str, idle: Ink, hover: Ink) -> Response {
    let ty = Type::new(12.5, 500.0, idle);
    let line = layout(ui, &[(text, ty)], f32::INFINITY);
    let (rect, response) = ui.allocate_exact_size(line.size + Vec2::new(0.0, 6.0), Sense::click());
    let line = if response.hovered() { layout(ui, &[(text, ty.color(hover))], f32::INFINITY) } else { line };
    paint(ui, rect.left_center(), Align2::LEFT_CENTER, &line);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Раскрывающаяся строка настроек: стрелка у правого края, кликабельна вся строка.
pub fn disclosure(ui: &mut Ui, title: &str, open: &mut bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if response.clicked() {
        *open = !*open;
        ui.ctx().request_repaint();
    }
    if response.hovered() {
        ui.painter().rect_filled(rect.expand2(Vec2::new(6.0, 0.0)), CornerRadius::same(7), RAISED);
    }
    let title = layout(ui, &[(title, Type::new(13.5, 500.0, TEXT))], rect.width() - 24.0);
    paint(ui, rect.left_center(), Align2::LEFT_CENTER, &title);
    chevron(ui, rect.right_center() - Vec2::new(8.0, 0.0), *open, MUTED);
    *open
}

/// Переключатель «вкл/выкл».
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(Vec2::new(38.0, 22.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(response.id, *on, 0.12);
    let track = theme::mix(if response.hovered() { FAINT } else { LINE_STRONG }, if response.hovered() { ACCENT_HOVER } else { ACCENT }, t);
    ui.painter().rect_filled(rect, CornerRadius::same(11), track);
    let x = rect.left() + 11.0 + (rect.width() - 22.0) * t;
    // Ручка выключенного переключателя — светлая на любой теме.
    let knob = if theme::palette().dark { TEXT } else { PANEL };
    ui.painter().circle_filled(Pos2::new(x, rect.center().y), 8.0, theme::mix(knob, ON_ACCENT, t));
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Выбор одного из нескольких вариантов: варианты в ряд, выбранный приподнят.
pub fn segmented<T: Copy + PartialEq>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> Response {
    let (pad, inset, height) = (10.0, 2.0, 30.0);
    // Ширина считается по жирному начертанию: варианты не сдвигаются при выборе.
    let widths: Vec<f32> =
        options.iter().map(|(_, text)| layout(ui, &[(text, Type::new(13.0, 560.0, TEXT))], f32::INFINITY).size.x + pad * 2.0).collect();
    let total = widths.iter().sum::<f32>() + inset * 2.0;
    let (rect, mut response) = ui.allocate_exact_size(Vec2::new(total, height), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(8), RAISED);
    let mut x = rect.left() + inset;
    for (i, ((option, text), width)) in options.iter().zip(widths).enumerate() {
        let part = Rect::from_min_size(Pos2::new(x, rect.top() + inset), Vec2::new(width, height - inset * 2.0));
        x += width;
        let selected = *value == *option;
        let part_response = ui.interact(part, response.id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if part_response.clicked() && !selected {
            *value = *option;
            response.mark_changed();
        }
        if selected {
            let fill = if theme::palette().dark { RAISED_ACTIVE } else { PANEL };
            ui.painter().rect_filled(part, CornerRadius::same(6), fill);
            ui.painter().rect_stroke(part, CornerRadius::same(6), Stroke::new(1.0, LINE_STRONG), StrokeKind::Inside);
        }
        let ty = match (selected, part_response.hovered()) {
            (true, _) => Type::new(13.0, 560.0, TEXT),
            (false, true) => Type::new(13.0, 480.0, TEXT),
            (false, false) => Type::new(13.0, 480.0, MUTED),
        };
        paint(ui, part.center(), Align2::CENTER_CENTER, &layout(ui, &[(text, ty)], f32::INFINITY));
    }
    response
}

/// Выбор цвета: кружки в ряд, выбранный обведён кольцом. Название цвета — в подсказке.
pub fn color_dots<T: Copy + PartialEq>(ui: &mut Ui, value: &mut T, options: &[(T, Color32, &str)]) -> Response {
    let (pitch, height) = (32.0, 30.0);
    let (rect, mut response) = ui.allocate_exact_size(Vec2::new(pitch * options.len() as f32, height), Sense::hover());
    for (i, (option, color, name)) in options.iter().enumerate() {
        let spot = Rect::from_min_size(Pos2::new(rect.left() + pitch * i as f32, rect.top()), Vec2::new(pitch, height));
        let selected = *value == *option;
        let dot = ui.interact(spot, response.id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(*name);
        if dot.clicked() && !selected {
            *value = *option;
            response.mark_changed();
        }
        ui.painter().circle_filled(spot.center(), if dot.hovered() && !selected { 9.0 } else { 8.0 }, *color);
        if selected {
            ui.painter().circle_stroke(spot.center(), 12.0, Stroke::new(2.0, *color));
        }
    }
    response
}

// ------------------------------------------------------------------ знаки состояния

/// Кольцо с точкой — тот же знак, что на иконке в трее; цвет показывает состояние сети.
pub fn status_glyph(ui: &mut Ui, color: Ink, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let r = size / 2.0;
    ui.painter().circle_stroke(rect.center(), r * 0.80, Stroke::new(r * 0.20, color));
    ui.painter().circle_filled(rect.center(), r * 0.36, color);
    response
}

// ------------------------------------------------------------------ значки

/// Значок на кнопке. Рисуется линиями: в шрифтах программы таких знаков нет.
#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    /// Круговая стрелка — «обновить».
    Refresh,
    /// Два ползунка — «настройки».
    Sliders,
    /// Уголок влево — «назад».
    Back,
    /// Крестик — «убрать».
    Close,
}

/// Квадратная кнопка со значком; что она делает — в подсказке.
pub fn icon_button(ui: &mut Ui, icon: Icon, hint: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    if ui.is_rect_visible(rect) {
        if response.hovered() {
            let fill = if response.is_pointer_button_down_on() { RAISED_HOVER } else { RAISED };
            ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
        }
        let color = if response.hovered() { TEXT } else { MUTED }.get();
        let stroke = Stroke::new(1.5, color);
        let c = rect.center();
        let painter = ui.painter();
        match icon {
            Icon::Refresh => {
                // Дуга по часовой стрелке с разрывом сверху, на конце — наконечник.
                let (radius, from, sweep) = (5.5f32, -50f32.to_radians(), 290f32.to_radians());
                let at = |a: f32| c + radius * Vec2::new(a.cos(), a.sin());
                painter.line((0..=28).map(|i| at(from + sweep * i as f32 / 28.0)).collect(), stroke);
                let end = from + sweep;
                let (along, across) = (Vec2::new(-end.sin(), end.cos()), Vec2::new(end.cos(), end.sin()));
                let tip = [at(end) + along * 3.6, at(end) + across * 2.9, at(end) - across * 2.9];
                painter.add(Shape::convex_polygon(tip.to_vec(), color, Stroke::NONE));
            }
            Icon::Sliders => {
                for (dy, knob) in [(-3.5, 2.5), (3.5, -2.5)] {
                    painter.hline(c.x - 6.5..=c.x + 6.5, c.y + dy, stroke);
                    painter.circle_filled(Pos2::new(c.x + knob, c.y + dy), 2.6, color);
                }
            }
            Icon::Back => {
                painter.line(vec![c + Vec2::new(2.5, -5.0), c + Vec2::new(-2.5, 0.0), c + Vec2::new(2.5, 5.0)], stroke);
            }
            Icon::Close => {
                painter.line_segment([c + Vec2::new(-3.5, -3.5), c + Vec2::new(3.5, 3.5)], stroke);
                painter.line_segment([c + Vec2::new(-3.5, 3.5), c + Vec2::new(3.5, -3.5)], stroke);
            }
        }
    }
    response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(hint)
}

/// Уголок «развернуть / свернуть» с остриём в точке `tip`: вниз, когда свёрнуто, вверх — когда развёрнуто.
pub fn chevron(ui: &Ui, center: Pos2, open: bool, color: Ink) {
    let dy = if open { -1.0 } else { 1.0 } * 2.0;
    let points = vec![center + Vec2::new(-3.5, -dy), center + Vec2::new(0.0, dy), center + Vec2::new(3.5, -dy)];
    ui.painter().line(points, Stroke::new(1.4, color));
}

// ------------------------------------------------------------------ график

/// Маленький график без осей в прямоугольнике `rect`: последние замеры пинга.
/// `None` — потерянный пакет: линия рвётся, внизу красная засечка. `slots` — сколько точек помещается по ширине.
pub fn sparkline(ui: &Ui, rect: Rect, slots: usize, values: &[Option<f32>], color: Ink) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter_at(rect.expand(3.0));
    let peak = values.iter().flatten().copied().fold(0.0f32, f32::max);
    // Запас сверху: линия не прижимается к краю.
    let top = if peak <= 0.0 { 1.0 } else { peak * 1.2 };
    // Справа — место под точку последнего замера.
    let plot = Rect::from_min_max(rect.min, Pos2::new(rect.right() - 3.0, rect.bottom()));
    painter.hline(rect.x_range(), plot.bottom() + 0.5, Stroke::new(1.0, LINE));
    let slots = slots.max(values.len()).max(2);
    // Замеры прижаты к правому краю: новые приходят справа, как на ленте.
    let first = slots - values.len();
    let x = |i: usize| plot.left() + plot.width() * (first + i) as f32 / (slots - 1) as f32;
    let y = |v: f32| plot.bottom() - plot.height() * (v / top).clamp(0.0, 1.0);
    let mut run: Vec<Pos2> = Vec::new();
    let mut last: Option<Pos2> = None;
    let flush = |run: &mut Vec<Pos2>| {
        match run.len() {
            0 => {}
            1 => {
                painter.circle_filled(run[0], 1.4, color);
            }
            _ => {
                painter.add(Shape::mesh(area(run, plot.bottom(), color.gamma_multiply(0.10))));
                painter.line(std::mem::take(run), Stroke::new(1.4, color));
            }
        }
        run.clear();
    };
    for (i, v) in values.iter().enumerate() {
        match v {
            Some(v) => {
                let p = Pos2::new(x(i), y(*v));
                run.push(p);
                last = Some(p);
            }
            None => {
                flush(&mut run);
                last = None;
                let tick = Rect::from_min_max(Pos2::new(x(i) - 1.0, plot.bottom() - 6.0), Pos2::new(x(i) + 1.0, plot.bottom()));
                painter.rect_filled(tick, CornerRadius::same(1), BAD);
            }
        }
    }
    flush(&mut run);
    if let Some(p) = last {
        // Последний замер отмечен точкой: видно, где «сейчас».
        painter.circle_filled(p, 3.4, PANEL);
        painter.circle_filled(p, 2.2, color);
    }
}

/// Заливка между ломаной и нижней границей графика.
fn area(line: &[Pos2], bottom: f32, color: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(line.len() * 2);
    mesh.reserve_triangles((line.len() - 1) * 2);
    for p in line {
        mesh.colored_vertex(*p, color);
        mesh.colored_vertex(Pos2::new(p.x, bottom), color);
    }
    for i in 0..line.len() as u32 - 1 {
        let a = i * 2;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    mesh
}

/// Поле ввода в общем стиле.
pub fn text_field<'a>(text: &'a mut String, hint: &str) -> egui::TextEdit<'a> {
    egui::TextEdit::singleline(text)
        .hint_text(Type::new(13.5, 430.0, FAINT).rich(hint))
        .margin(Margin::symmetric(10, 7))
        .background_color(PANEL.get())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plural_forms() {
        let forms = ["база", "базы", "баз"];
        let got: Vec<&str> = [1, 2, 4, 5, 8, 11, 12, 14, 21, 22, 25, 111].into_iter().map(|n| plural(n, forms)).collect();
        assert_eq!(got, ["база", "базы", "базы", "баз", "баз", "баз", "баз", "баз", "база", "базы", "баз", "баз"]);
    }

    #[test]
    fn area_under_a_line_is_two_triangles_per_segment() {
        let line = [Pos2::new(0.0, 5.0), Pos2::new(10.0, 2.0), Pos2::new(20.0, 4.0)];
        let mesh = area(&line, 10.0, Color32::WHITE);
        assert_eq!((mesh.vertices.len(), mesh.indices.len()), (6, 12));
        assert!(mesh.indices.iter().all(|i| (*i as usize) < mesh.vertices.len()));
    }
}
