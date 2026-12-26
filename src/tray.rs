//! Значок в строке меню macOS / трее Windows. Щелчок по значку открывает и закрывает мини-окно;
//! правая кнопка — короткое меню («Обновить», «Выйти»). Рядом со значком на macOS — только флаг страны;
//! пинг и адреса — в подсказке при наведении.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, Rect, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::i18n::{is_ru, tr};
use crate::icon::{self, Status};
use crate::state::Notify;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    /// Левая кнопка нажата на значке. Вместе с ней приходит место значка на экране.
    Press([f64; 4]),
    /// Левая кнопка отпущена: по этому событию окно открывается или закрывается.
    Release,
    Refresh,
    Quit,
}

/// То, что должно быть показано у значка.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub status: Status,
    /// macOS: текст рядом с иконкой (пустая строка — не показывать).
    pub title: String,
    /// Подсказка при наведении курсора.
    pub tooltip: String,
}

/// Если система не сообщила, что курсор ушёл со значка, считаем, что он ушёл, через столько
/// после последнего движения над значком.
const HOVER_HOLD: Duration = Duration::from_secs(10);

/// Курсор сейчас над значком? `since_seen` — сколько прошло с последнего движения курсора над ним
/// (`None` — курсор ушёл или ещё не приходил).
fn hovering(since_seen: Option<Duration>) -> bool {
    since_seen.is_some_and(|t| t < HOVER_HOLD)
}

fn menu_labels() -> (&'static str, &'static str) {
    (tr("Обновить IP и страну", "Refresh IP and country"), tr("Выйти из NetPulse", "Quit NetPulse"))
}

pub struct Tray {
    icon: TrayIcon,
    refresh: MenuItem,
    quit: MenuItem,
    ru: bool,
    // Что уже передано системе: сравнивается с новым, чтобы не дёргать системные вызовы без изменений.
    status: Option<Status>,
    title: Option<String>,
    tooltip: Option<String>,
    rx: Receiver<Action>,
    /// Где значок был при последнем щелчке — на случай, если система не скажет этого сама.
    seen: Cell<Option<[f64; 4]>>,
    /// Когда курсор последний раз двигался над значком; `None` — он со значка ушёл.
    hover: Arc<Mutex<Option<Instant>>>,
}

fn make_icon(status: Status) -> Option<Icon> {
    const SIZE: u32 = 64;
    Icon::from_rgba(icon::rgba(SIZE, status), SIZE, SIZE).ok()
}

/// Прямоугольник значка: слева, сверху, ширина, высота — в пикселях экрана.
fn frame(rect: Rect) -> [f64; 4] {
    [rect.position.x, rect.position.y, rect.size.width as f64, rect.size.height as f64]
}

impl Tray {
    /// Создавать нужно в главном потоке, когда цикл событий уже запущен.
    pub fn new(notify: Notify) -> Result<Self, String> {
        let err = |e: &dyn std::fmt::Display| e.to_string();

        let (refresh_label, quit_label) = menu_labels();
        let refresh = MenuItem::new(refresh_label, true, None);
        let quit = MenuItem::new(quit_label, true, None);
        let menu = Menu::new();
        menu.append_items(&[&refresh, &PredefinedMenuItem::separator(), &quit]).map_err(|e| err(&e))?;
        let actions: HashMap<MenuId, Action> =
            HashMap::from([(refresh.id().clone(), Action::Refresh), (quit.id().clone(), Action::Quit)]);

        // События приходят из системного цикла сообщений; пересылаем их в приложение
        // и будим его, даже если окно скрыто.
        let (tx, rx) = channel();
        {
            let (tx, notify) = (tx.clone(), notify.clone());
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
                if let Some(action) = actions.get(e.id()) {
                    let _ = tx.send(*action);
                    notify();
                }
            })));
        }
        let hover = Arc::new(Mutex::new(None));
        let hover_seen = hover.clone();
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            let action = match e {
                TrayIconEvent::Enter { .. } | TrayIconEvent::Move { .. } => {
                    *hover_seen.lock().unwrap() = Some(Instant::now());
                    return;
                }
                TrayIconEvent::Leave { .. } => {
                    *hover_seen.lock().unwrap() = None;
                    return;
                }
                TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Down, rect, .. } => {
                    Action::Press(frame(rect))
                }
                TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } => Action::Release,
                _ => return,
            };
            let _ = tx.send(action);
            notify();
        }));

        let mut builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("NetPulse")
            // Левая кнопка — мини-окно, меню остаётся на правой.
            .with_menu_on_left_click(false);
        if let Some(icon) = make_icon(Status::Unknown) {
            builder = builder.with_icon(icon);
        }
        let icon = builder.build().map_err(|e| err(&e))?;

        Ok(Self { icon, refresh, quit, ru: is_ru(), status: None, title: None, tooltip: None, rx, seen: Cell::new(None), hover })
    }

    pub fn poll(&self) -> Vec<Action> {
        let actions: Vec<Action> = self.rx.try_iter().collect();
        if let Some(Action::Press(rect)) = actions.iter().rev().find(|a| matches!(a, Action::Press(_))) {
            self.seen.set(Some(*rect));
        }
        actions
    }

    /// Где сейчас значок: слева, сверху, ширина, высота — в пикселях экрана.
    pub fn rect(&self) -> Option<[f64; 4]> {
        self.icon.rect().map(frame).filter(|r| r[2] > 0.0 && r[3] > 0.0).or(self.seen.get())
    }

    pub fn update(&mut self, view: &View) {
        let language_changed = self.ru != is_ru();
        if language_changed {
            let (refresh, quit) = menu_labels();
            self.refresh.set_text(refresh);
            self.quit.set_text(quit);
            self.ru = is_ru();
        }
        if self.status != Some(view.status) {
            let _ = self.icon.set_icon(make_icon(view.status));
            self.status = Some(view.status);
        }
        if cfg!(target_os = "macos") && self.title.as_deref() != Some(view.title.as_str()) {
            self.icon.set_title((!view.title.is_empty()).then_some(view.title.as_str()));
            self.title = Some(view.title.clone());
        }
        // Пока курсор на значке, подсказку не меняем: система показывает её с задержкой, а замена текста
        // (пинг меняется каждую секунду) эту задержку отсчитывала бы заново. Новый текст уйдёт, когда курсор уберут.
        let over = hovering(self.hover.lock().unwrap().map(|t| t.elapsed()));
        if (!over || language_changed) && self.tooltip.as_deref() != Some(view.tooltip.as_str()) {
            let _ = self.icon.set_tooltip(Some(view.tooltip.as_str()));
            self.tooltip = Some(view.tooltip.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_labels_follow_language() {
        crate::i18n::set_language("en");
        assert_eq!(menu_labels(), ("Refresh IP and country", "Quit NetPulse"));
        crate::i18n::set_language("ru");
        assert_eq!(menu_labels(), ("Обновить IP и страну", "Выйти из NetPulse"));
    }

    #[test]
    fn hover_ends_on_leave_or_after_a_pause() {
        assert!(hovering(Some(Duration::from_secs(1))));
        assert!(!hovering(None));
        assert!(!hovering(Some(HOVER_HOLD + Duration::from_secs(1))));
    }
}
