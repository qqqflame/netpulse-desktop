//! Мини-окно у значка в трее: сеть, внешние адреса, страна по гео-базам, пинг и настройки.
//!
//! Большого окна у программы нет. Щелчок по значку открывает это окно под ним (в Windows — над ним),
//! щелчок мимо окна, Esc или второй щелчок по значку — закрывает. Высота окна — по содержимому.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, CornerRadius, CursorIcon, Layout, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    ViewportCommand,
};

use crate::config::Config;
use crate::flags::{self, Flags};
use crate::i18n::{is_ru, set_language, tr};
#[cfg(any(target_os = "windows", target_os = "macos"))]
use crate::icon::Status;
use crate::net::{self, IpCmd};
use crate::ping;
use crate::state::{Fetch, GeoRow, IpSide, Notify, PingTarget, Shared, SharedRef};
use crate::theme::{self, Accent, Ink, Mode, Palette, Type, ACCENT, ACCENT_HOVER, BAD, BG, BODY, CAPS, FAINT, GOOD, LINE, LINE_STRONG, MUTED, NOTE, NUM, RAISED, TEXT, WARN};
use crate::widgets::{self as w, Icon};

/// Ширина окна. Высота — по содержимому, в этих пределах.
pub const WIDTH: f32 = 340.0;
/// Высота до первого кадра: настоящую окно получает, как только содержимое разложено.
pub const START_H: f32 = 420.0;
const MIN_H: f32 = 120.0;
/// Выше окно не растёт: дальше содержимое прокручивается.
const MAX_H: f32 = 640.0;
/// Поля окна слева и справа.
const SIDE: f32 = 10.0;
const HEADER_H: f32 = 46.0;
const FOOTER_H: f32 = 36.0;
/// Скругление углов окна.
const RADIUS: u8 = 12;
/// Зазор между значком в трее и окном.
#[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
const GAP: f32 = 6.0;
/// До краёв экрана окно не доходит на столько.
#[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
const EDGE: f32 = 8.0;
/// Сколько держится надпись «скопировано».
const COPIED_FOR: Duration = Duration::from_millis(1600);
/// Окно закрылось по потере фокуса не раньше чем за столько до нажатия на значок — значит, закрыл его
/// этот самый щелчок, и открывать окно заново по нему не нужно.
#[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
const SAME_CLICK: Duration = Duration::from_millis(400);
/// Пока окно открывается, фокус может на миг уйти и вернуться; раньше этого срока потеря фокуса окно не закрывает.
const FOCUS_GRACE: Duration = Duration::from_millis(300);
/// Точек на графике пинга в строке.
const SPARK_SLOTS: usize = 60;
/// Высота флага рядом с кодом страны.
const FLAG_H: f32 = 15.0;
/// Высота флага в строке гео-базы.
const FLAG_SMALL_H: f32 = 12.0;
/// Промежуток между флагом и текстом после него.
const FLAG_GAP: f32 = 7.0;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Main,
    Settings,
}

/// Действия, собранные за кадр: выполняются после отрисовки, когда состояние уже разблокировано.
enum Act {
    Refresh,
    Copy(String),
    AddHost(String),
    RemoveHost(u64),
    ToggleBases,
    Language(String),
    Go(Page),
    Quit,
}

type UpdateResult = Result<Option<String>, String>;

enum UpdateCheck {
    Idle,
    Checking(Receiver<UpdateResult>),
    Done(UpdateResult),
}

impl UpdateCheck {
    fn poll(&mut self) {
        let Self::Checking(rx) = self else { return };
        *self = match rx.try_recv() {
            Ok(result) => Self::Done(result),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Self::Done(Err(tr("Проверка прервана", "Check interrupted").into())),
        };
    }
}

/// Сразу исключить отключённые базы из голосования, не дожидаясь следующего ответа сети.
fn sync_providers(shared: &SharedRef, disabled: &Mutex<Vec<String>>, names: &[String], tx: &Sender<IpCmd>) {
    *disabled.lock().unwrap() = names.to_vec();
    {
        let mut st = shared.lock().unwrap();
        for v6 in [false, true] {
            st.side_mut(v6).geo.retain(|row| row.source == net::CLOUDFLARE || !names.iter().any(|name| name == row.source));
        }
    }
    let _ = tx.send(IpCmd::Refresh);
}

pub struct App {
    shared: SharedRef,
    notify: Notify,
    cfg: Config,
    saved_cfg: Config,
    ip_tx: Sender<IpCmd>,
    disabled_providers: Arc<Mutex<Vec<String>>>,
    alerts: crate::desktop::Alerts,
    autostart: bool,
    autostart_error: Option<String>,
    update: UpdateCheck,
    edit_hosts: bool,
    edit_providers: bool,
    demo: bool,
    ping_interval: Arc<AtomicU64>,
    ip_interval: Arc<AtomicU64>,
    page: Page,
    new_host: String,
    /// Что и когда скопировано — чтобы на секунду показать «скопировано».
    copied: Option<(String, Instant)>,
    /// Флаги стран (текстура с атласом).
    flags: Flags,
    /// Какая тема передана системе для окна — чтобы не слать команду каждый кадр.
    window_mode: Option<Mode>,
    /// Образец для проверки вёрстки (`NETPULSE_DEMO=settings:desktop`): настройки показаны так,
    /// как на macOS, на какой бы системе ни шла отладочная сборка.
    demo_desktop: bool,

    /// Окно всплывает у значка в трее и прячется, когда теряет фокус. Без значка (он не создался,
    /// или это образец для снимков) окно просто открыто всё время.
    popover: bool,
    open: bool,
    /// Окно только что открыто и ещё подбирает высоту и место: в эти кадры оно ничего не рисует,
    /// чтобы не показываться сначала не того размера.
    settling: Option<u32>,
    /// Окно после открытия уже получало фокус: только после этого потеря фокуса его закрывает.
    had_focus: bool,
    /// Когда окно открыли.
    opened_at: Instant,
    /// Когда окно закрылось по потере фокуса.
    blurred_at: Option<Instant>,
    /// Что было, когда на значок нажали: (окно открыто, окно только что закрылось этим же щелчком).
    #[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
    press: Option<(bool, bool)>,
    /// Сколько раз окно разложено и нарисовано.
    frames: u64,
    /// Окно спрятано после запуска. Первый кадр библиотека показывает сама — он пустой и прозрачный.
    parked: bool,
    /// Высота, которую окно запросило у системы.
    height: f32,
    /// Место, которое окно запросило у системы.
    pos: Option<Pos2>,
    /// Где был значок, когда окно открыли (пиксели экрана). Пока окно открыто, оно стоит у этого места
    /// и не ездит за значком, если тот сдвинулся.
    #[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
    anchor: Option<[f64; 4]>,
    /// Куда записать размер окна (только образец для снимков).
    #[cfg_attr(not(debug_assertions), allow(dead_code))]
    size_file: Option<std::path::PathBuf>,
    /// Образец без значка в трее, но с окном, которое открывается и закрывается как у значка:
    /// появился этот файл — «по значку щёлкнули» (`NETPULSE_DEMO_TOGGLE_FILE`, только отладочная сборка).
    toggle_file: Option<std::path::PathBuf>,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    tray: Option<crate::tray::Tray>,
}

fn elapsed_text(s: u64) -> String {
    match s {
        0..=4 => tr("только что", "just now").into(),
        5..=59 => format!("{s} {}", tr("с назад", "s ago")),
        60..=3599 => format!("{} {}", s / 60, tr("мин назад", "min ago")),
        _ => format!("{} {}", s / 3600, tr("ч назад", "h ago")),
    }
}

/// Задержка числом, без единицы: до 10 мс — с десятыми.
fn ms_number(ms: f32) -> String {
    if ms < 10.0 { decimal(format!("{ms:.1}")) } else { format!("{ms:.0}") }
}

/// В русском тексте дробная часть отделяется запятой, в английском — точкой.
fn decimal(number: String) -> String {
    if is_ru() { number.replace('.', ",") } else { number }
}

#[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
pub fn fmt_ms(ms: f32) -> String {
    format!("{} {}", ms_number(ms), tr("мс", "ms"))
}

/// Эмодзи-флаг по двухбуквенному коду (нужен только для строки меню macOS).
#[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
pub fn flag(code: &str) -> String {
    if code.len() != 2 || !code.bytes().all(|b| b.is_ascii_uppercase()) {
        return String::new();
    }
    code.bytes().filter_map(|b| char::from_u32(0x1F1E6 + (b - b'A') as u32)).collect()
}

/// Подпись рядом со значком в строке меню macOS: только флаг страны. Чисел в ней нет: от каждой смены
/// цифр значок менял бы ширину и ездил по строке меню вместе с соседями.
#[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
fn menubar_title(code: &str, enabled: bool) -> String {
    if enabled { flag(code) } else { String::new() }
}

/// Подсказка при наведении на значок: пинг, страна и адреса. `ping` — адрес и последний замер, если адреса заданы.
#[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
fn tray_tooltip(ping: Option<(&str, &str)>, country: &str, v4: &str, v6: &str) -> String {
    let mut lines = Vec::new();
    if let Some((host, value)) = ping {
        lines.push(format!("{} {host}: {value}", tr("Пинг", "Ping")));
    }
    lines.push(format!("{}: {}", tr("Страна", "Country"), if country.is_empty() { "…" } else { country }));
    lines.push(format!("IPv4: {v4}"));
    lines.push(format!("IPv6: {v6}"));
    lines.join("\n")
}

/// Цвет линии графика пинга: зелёный — хорошо, жёлтый — медленно, красный — плохо.
fn ping_color(ms: f32) -> Ink {
    match ms {
        m if m < 80.0 => GOOD,
        m if m < 200.0 => WARN,
        _ => BAD,
    }
}

/// Цвет числа задержки: обычный текст, пока всё в порядке.
fn ping_text_color(ms: f32) -> Ink {
    match ms {
        m if m < 80.0 => TEXT,
        m if m < 200.0 => WARN,
        _ => BAD,
    }
}

fn agree_text(n: usize) -> String {
    if n == 1 {
        tr("одна база", "one source").into()
    } else if is_ru() {
        format!("все {n} {}", w::plural(n, ["база", "базы", "баз"]))
    } else {
        format!("all {n} sources")
    }
}

/// Где поставить окно размера `size`, чтобы оно было у значка `icon`. Всё в точках экрана.
/// `monitor` — размер экрана, если он известен; `menu_bar` — значки живут в полосе вверху экрана (macOS).
/// Окно встаёт под значком, если тот в верхней половине экрана, иначе над ним; по горизонтали —
/// по центру значка, но не вылезая за края экрана.
#[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
fn popover_pos(icon: Rect, size: Vec2, monitor: Option<Vec2>, menu_bar: bool) -> Pos2 {
    let mut x = icon.center().x - size.x / 2.0;
    // Размер известен только для экрана, на котором окно сейчас. Значок на другом экране — края не считаем.
    let on_screen = monitor.filter(|m| icon.center().x >= 0.0 && icon.center().x <= m.x && icon.center().y >= 0.0 && icon.center().y <= m.y);
    let below = match on_screen {
        Some(m) => {
            x = x.clamp(EDGE, (m.x - size.x - EDGE).max(EDGE));
            icon.center().y < m.y / 2.0
        }
        None => menu_bar,
    };
    let y = if below { icon.bottom() + GAP } else { icon.top() - size.y - GAP };
    Pos2::new(x.round(), y.round())
}

/// Что сделать с окном, когда кнопку на значке отпустили: `Some(true)` — открыть, `Some(false)` — закрыть.
/// `open_at_press` — окно было открыто, когда кнопку нажали; `blurred_by_press` — оно как раз перед этим
/// закрылось, потеряв фокус (система забрала фокус раньше, чем сообщила о нажатии); `open_now` — открыто сейчас.
#[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
fn on_tray_release(open_at_press: bool, blurred_by_press: bool, open_now: bool) -> Option<bool> {
    if open_at_press || open_now {
        Some(false)
    } else if blurred_by_press {
        None
    } else {
        Some(true)
    }
}

#[cfg(debug_assertions)]
fn demo_target(id: u64, host: &str, addr: Option<&str>, method: &'static str) -> PingTarget {
    PingTarget {
        id,
        host: host.into(),
        addr: addr.map(|a| a.parse().unwrap()),
        history: Default::default(),
        sent: 0,
        lost: 0,
        method,
        error: None,
        alive: Default::default(),
    }
}

/// Образец данных для проверки вёрстки (только отладочная сборка, `NETPULSE_DEMO=страница[:состояние]`).
/// Страницы: `main`, `settings`. Состояния: пусто — всё заполнено, базы расходятся; `bases` — то же
/// с развёрнутым списком баз; `loading` — только что запустились; `offline` — сети нет;
/// `nov6` — нет IPv6, базы согласны; `empty` — адреса для пинга не заданы; `many` — много адресов.
/// В настройках `hosts` и `providers` раскрывают списки адресов и гео-баз соответственно.
#[cfg(debug_assertions)]
fn demo_fill(shared: &SharedRef, state: &str) {
    use crate::state::Geo;
    let g = |code: &str, country: &str, city: &str, org: &str| {
        Fetch::Ok(Geo { country_code: code.into(), country: country.into(), city: city.into(), org: org.into() })
    };
    let mut st = shared.lock().unwrap();
    match state {
        "loading" => {
            st.v4.addr = Fetch::Loading;
            st.v6.addr = Fetch::Loading;
            st.pings.push(demo_target(0, "1.1.1.1", Some("1.1.1.1"), ""));
            st.pings.push(demo_target(1, "ya.ru", None, ""));
            return;
        }
        "offline" => {
            st.online = Some(false);
            st.v4.addr = Fetch::Err(tr("ни один сервис проверки не ответил", "No lookup service responded").into());
            st.v6.addr = Fetch::Err(tr("ни один сервис проверки не ответил", "No lookup service responded").into());
            for (i, host) in ["1.1.1.1", "8.8.8.8"].into_iter().enumerate() {
                let mut t = demo_target(i as u64, host, Some(host), "ICMP");
                t.history = (0..30).map(|_| None).collect();
                (t.sent, t.lost) = (30, 30);
                st.pings.push(t);
            }
            let mut t = demo_target(2, "ya.ru", None, "");
            t.error = Some(tr("нет ответа от DNS", "No DNS response").into());
            st.pings.push(t);
            return;
        }
        _ => {}
    }
    let agree = state == "nov6";
    st.online = Some(true);
    st.v4.addr = Fetch::Ok("203.0.113.47".parse().unwrap());
    st.v4.checked = Some(Instant::now());
    st.v4.geo = vec![
        GeoRow { source: "ipwho.is", result: g("JP", "Japan", "Tokyo", "Example Hosting K.K.") },
        GeoRow { source: "ipinfo.io", result: g("JP", "", "Tokyo", "AS64500 Example Hosting K.K.") },
        GeoRow { source: "DB-IP", result: g(if agree { "JP" } else { "KR" }, if agree { "Japan" } else { "South Korea" }, if agree { "Tokyo" } else { "Seoul" }, "") },
        GeoRow { source: "GeoJS", result: g("JP", "Japan", "", "Example Hosting K.K. with a very long organisation name that does not fit") },
        GeoRow { source: "IP.SB", result: Fetch::Err("HTTP 403".into()) },
        GeoRow { source: "country.is", result: Fetch::Loading },
        GeoRow { source: net::CLOUDFLARE, result: g("JP", "", "", "NRT") },
    ];
    if agree {
        st.v6.addr = Fetch::Err(tr("ни один сервис проверки не ответил по IPv6", "No lookup service responded over IPv6").into());
    } else {
        st.v6.addr = Fetch::Ok("2001:db8:85a3:8d3:1319:8a2e:370:7348".parse().unwrap());
        st.v6.checked = Some(Instant::now());
        st.v6.geo = vec![
            GeoRow { source: "ipwho.is", result: g("JP", "Japan", "Tokyo", "Example Hosting K.K.") },
            GeoRow { source: "country.is", result: g("JP", "", "", "") },
        ];
    }
    if state == "empty" {
        return;
    }
    let mut hosts = vec![("1.1.1.1", 38.0f32), ("8.8.8.8", 121.0), ("ya.ru", 240.0)];
    if state == "many" {
        hosts.extend([("77.88.8.8", 12.0), ("github.com", 64.0), ("speedtest.tokyo2.vultr.com", 4.4), ("9.9.9.9", 31.0), ("208.67.222.222", 95.0), ("example.org", 150.0)]);
    }
    for (i, (host, base)) in hosts.into_iter().enumerate() {
        let named = host.parse::<std::net::IpAddr>().is_err();
        let mut t = demo_target(i as u64, host, Some(if named { "5.255.255.242" } else { host }), if i == 2 { "TCP:443" } else { "ICMP" });
        for k in 0..90 {
            let wobble = ((k * 7 + i * 13) % 11) as f32 * base / 40.0;
            t.history.push_back(if i == 2 && k % 23 == 5 { None } else { Some(base + wobble) });
        }
        (t.sent, t.lost) = (90, if i == 2 { 4 } else { 0 });
        st.pings.push(t);
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);
        #[cfg(debug_assertions)]
        let demo = std::env::var("NETPULSE_DEMO").ok();
        #[cfg(not(debug_assertions))]
        let demo: Option<String> = None;
        #[cfg_attr(not(debug_assertions), allow(unused_mut))]
        let mut cfg = if demo.is_some() { Config::default() } else { Config::load() };
        #[cfg(debug_assertions)]
        if demo.is_some() {
            if let Ok(lang) = std::env::var("NETPULSE_LANG") {
                if matches!(lang.as_str(), "ru" | "en") {
                    cfg.language = lang;
                }
            }
        }
        set_language(&cfg.language);
        // Только в отладочной сборке: оформление для снимков вёрстки, `NETPULSE_DEMO_THEME=light:blue`.
        #[cfg(debug_assertions)]
        if let Ok(look) = std::env::var("NETPULSE_DEMO_THEME") {
            let (mode, accent) = look.split_once(':').unwrap_or((look.as_str(), ""));
            cfg.theme = Mode::from_id(mode).unwrap_or(cfg.theme);
            cfg.accent = Accent::from_id(accent).unwrap_or(cfg.accent);
        }
        theme::apply(&cc.egui_ctx, Self::wanted_palette(&cc.egui_ctx, &cfg));
        let shared = Shared::new();
        let ctx = cc.egui_ctx.clone();
        let notify: Notify = Arc::new(move || ctx.request_repaint());

        let (ip_tx, ip_rx) = channel();
        #[cfg_attr(not(debug_assertions), allow(unused_mut))]
        let mut page = Page::Main;
        if let Some(_demo) = &demo {
            // Только в отладочной сборке: окно с образцом данных, без сети — для проверки вёрстки.
            #[cfg(debug_assertions)]
            {
                let (name, state) = _demo.split_once(':').unwrap_or((_demo.as_str(), ""));
                demo_fill(&shared, state);
                cfg.ping_hosts = shared.lock().unwrap().pings.iter().map(|t| t.host.clone()).collect();
                page = if name == "settings" { Page::Settings } else { Page::Main };
                cfg.show_bases = state == "bases";
            }
        }
        let ping_interval = Arc::new(AtomicU64::new(cfg.ping_interval_ms));
        let ip_interval = Arc::new(AtomicU64::new(cfg.ip_interval_s));
        let disabled_providers = Arc::new(Mutex::new(cfg.disabled_providers.clone()));
        if demo.is_none() {
            net::spawn_ip_worker(shared.clone(), notify.clone(), ip_rx, ip_interval.clone(), disabled_providers.clone());
            net::spawn_online_worker(shared.clone(), notify.clone(), ip_tx.clone());
            for host in &cfg.ping_hosts {
                ping::add_target(&shared, &notify, host, ping_interval.clone());
            }
        } else {
            drop(ip_rx);
        }

        // Образец для снимков значка не заводит: окно просто открыто.
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        let tray = if demo.is_none() { crate::tray::Tray::new(notify.clone()).ok() } else { None };
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        let popover = tray.is_some();
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let popover = false;
        // Только в отладочной сборке: образец ведёт себя как окно у значка, а «щелчок по значку» — появление файла.
        let toggle_file: Option<std::path::PathBuf> =
            if demo.is_some() { std::env::var_os("NETPULSE_DEMO_TOGGLE_FILE").map(Into::into) } else { None };
        let popover = popover || toggle_file.is_some();
        if toggle_file.is_some() {
            // Данные в образце не меняются, будить программу некому — а файл надо замечать и при скрытом окне.
            let notify = notify.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(150));
                notify();
            });
        }
        // В Windows окно создаётся за краем экрана (см. `main`). Значка нет — показать его там, где его видно.
        if !popover && demo.is_none() && cfg!(target_os = "windows") {
            cc.egui_ctx.send_viewport_cmd(ViewportCommand::OuterPosition(Pos2::new(80.0, 80.0)));
        }

        Self {
            shared,
            notify,
            saved_cfg: cfg.clone(),
            cfg,
            ip_tx,
            disabled_providers,
            alerts: crate::desktop::Alerts::default(),
            autostart: demo.is_none() && crate::desktop::autostart_enabled(),
            autostart_error: None,
            update: UpdateCheck::Idle,
            edit_hosts: demo.as_deref() == Some("settings:hosts"),
            edit_providers: demo.as_deref() == Some("settings:providers"),
            demo: demo.is_some(),
            ping_interval,
            ip_interval,
            page,
            new_host: String::new(),
            copied: None,
            flags: Flags::load(&cc.egui_ctx),
            window_mode: None,
            demo_desktop: demo.as_deref().is_some_and(|d| d.ends_with(":desktop")),
            popover,
            open: !popover,
            settling: (!popover).then_some(0),
            had_focus: false,
            opened_at: Instant::now(),
            blurred_at: None,
            press: None,
            frames: 0,
            parked: !popover,
            height: START_H,
            pos: None,
            anchor: None,
            size_file: if demo.is_some() { std::env::var_os("NETPULSE_DEMO_SIZE_FILE").map(Into::into) } else { None },
            toggle_file,
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            tray,
        }
    }

    /// Палитра по настройкам: тема (для «системной» — что сообщила система) и цвет акцента.
    fn wanted_palette(ctx: &egui::Context, cfg: &Config) -> Palette {
        let system_dark = ctx.system_theme().map(|t| t == egui::Theme::Dark);
        Palette::new(cfg.theme.is_dark(system_dark), cfg.accent)
    }

    /// Привести окно к выбранному оформлению: перекрасить, если сменили тему или акцент (или система
    /// перешла на другую тему), и сказать системе, какая тема у окна.
    fn sync_theme(&mut self, ctx: &egui::Context) {
        let wanted = Self::wanted_palette(ctx, &self.cfg);
        if wanted != theme::palette() {
            theme::apply(ctx, wanted);
            ctx.request_repaint();
        }
        if self.window_mode != Some(self.cfg.theme) {
            self.window_mode = Some(self.cfg.theme);
            ctx.send_viewport_cmd(ViewportCommand::SetTheme(match self.cfg.theme {
                Mode::Dark => egui::SystemTheme::Dark,
                Mode::Light => egui::SystemTheme::Light,
                Mode::System => egui::SystemTheme::SystemDefault,
            }));
        }
    }

    fn apply(&mut self, ctx: &egui::Context, act: Act) {
        match act {
            Act::Refresh => {
                let _ = self.ip_tx.send(IpCmd::Refresh);
            }
            Act::Copy(text) => {
                if !self.demo { ctx.copy_text(text.clone()); }
                self.copied = Some((text, Instant::now()));
                ctx.request_repaint_after(COPIED_FOR);
            }
            Act::AddHost(host) => {
                let host = host.trim().to_string();
                if !host.is_empty() && !self.cfg.ping_hosts.contains(&host) {
                    if self.demo {
                        #[cfg(debug_assertions)]
                        {
                            let mut st = self.shared.lock().unwrap();
                            let id = st.pings.last().map_or(0, |t| t.id + 1);
                            st.pings.push(demo_target(id, &host, None, ""));
                        }
                    } else {
                        ping::add_target(&self.shared, &self.notify, &host, self.ping_interval.clone());
                    }
                    self.cfg.ping_hosts.push(host);
                }
            }
            Act::RemoveHost(id) => {
                let host = self.shared.lock().unwrap().pings.iter().find(|t| t.id == id).map(|t| t.host.clone());
                ping::remove_target(&self.shared, id);
                if let Some(host) = host {
                    self.cfg.ping_hosts.retain(|h| *h != host);
                }
            }
            Act::ToggleBases => self.cfg.show_bases = !self.cfg.show_bases,
            Act::Language(id) => {
                self.cfg.language = id;
                set_language(&self.cfg.language);
                ctx.request_repaint();
            }
            Act::Go(page) => self.page = page,
            Act::Quit => self.quit(),
        }
    }

    // ------------------------------------------------------------ окно у значка

    /// Открыть окно у значка. Первые кадры оно ничего не рисует: подбирает высоту и место.
    fn show(&mut self, ctx: &egui::Context) {
        self.open = true;
        self.settling = Some(0);
        self.had_focus = false;
        self.opened_at = Instant::now();
        self.page = Page::Main;
        self.pos = None;
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            self.anchor = self.tray.as_ref().and_then(|t| t.rect());
        }
        self.place(ctx);
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
    }

    fn hide(&mut self, ctx: &egui::Context) {
        self.open = false;
        self.settling = None;
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    }

    /// Поставить окно к месту, где значок был при открытии. Возвращает `true`, если пришлось его передвинуть.
    fn place(&mut self, ctx: &egui::Context) -> bool {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if let Some(icon) = self.anchor.filter(|_| self.popover) {
            // Значок — в пикселях экрана, окно ставится в точках.
            let k = 1.0 / ctx.pixels_per_point().max(0.1);
            let icon = Rect::from_min_size(Pos2::new(icon[0] as f32 * k, icon[1] as f32 * k), Vec2::new(icon[2] as f32 * k, icon[3] as f32 * k));
            let monitor = ctx.input(|i| i.viewport().monitor_size);
            let pos = popover_pos(icon, Vec2::new(WIDTH, self.height), monitor, cfg!(target_os = "macos"));
            if self.pos.is_some_and(|p| (p - pos).length() < 0.5) {
                return false;
            }
            self.pos = Some(pos);
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
            return true;
        }
        let _ = ctx;
        false
    }

    fn quit(&mut self) -> ! {
        if !self.demo { self.cfg.save(); }
        // Иконку нужно убрать явно, иначе Windows оставит её «призраком» в трее.
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        drop(self.tray.take());
        std::process::exit(0);
    }

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    fn tray_view(&self) -> crate::tray::View {
        let st = self.shared.lock().unwrap();
        let addr = |side: &IpSide| match &side.addr {
            Fetch::Ok(ip) => ip.to_string(),
            Fetch::Loading | Fetch::Idle => tr("определяется…", "checking…").into(),
            Fetch::Err(_) => tr("нет", "none").into(),
        };
        let vote = [&st.v4, &st.v6].iter().find_map(|s| s.country_votes().into_iter().next());
        let code = vote.map(|(c, _)| c).unwrap_or_default();
        let first = st.pings.first();
        let ping = first.map(|t| match t.history.back() {
            Some(Some(ms)) => fmt_ms(*ms),
            Some(None) => tr("нет ответа", "no reply").into(),
            None => "…".into(),
        });
        crate::tray::View {
            status: match st.online {
                Some(true) => Status::Online,
                Some(false) => Status::Offline,
                None => Status::Unknown,
            },
            title: menubar_title(&code, self.cfg.menubar_text),
            tooltip: tray_tooltip(first.map(|t| t.host.as_str()).zip(ping.as_deref()), &code, &addr(&st.v4), &addr(&st.v6)),
        }
    }

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    fn handle_tray(&mut self, ctx: &egui::Context) {
        use crate::tray::Action;
        let Some(tray) = &self.tray else { return };
        for action in tray.poll() {
            match action {
                Action::Press(_) => {
                    let blurred = self.blurred_at.is_some_and(|t| t.elapsed() < SAME_CLICK);
                    self.press = Some((self.open, blurred));
                }
                // Отпускание без нажатия — хвост двойного щелчка в Windows: его пропускаем.
                Action::Release => {
                    if let Some((open_at_press, blurred)) = self.press.take() {
                        match on_tray_release(open_at_press, blurred, self.open) {
                            Some(true) => self.show(ctx),
                            Some(false) if self.open => self.hide(ctx),
                            _ => {}
                        }
                    }
                }
                Action::Refresh => self.apply(ctx, Act::Refresh),
                Action::Quit => self.quit(),
            }
        }
        let view = self.tray_view();
        if let Some(tray) = &mut self.tray {
            tray.update(&view);
        }
    }

    // ------------------------------------------------------------ шапка и подвал

    fn header(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), HEADER_H), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_height(HEADER_H);
            ui.spacing_mut().item_spacing.x = 0.0;
            match self.page {
                Page::Main => {
                    let online = self.shared.lock().unwrap().online;
                    let (color, text) = match online {
                        Some(true) => (GOOD, tr("В сети", "Online")),
                        Some(false) => (BAD, tr("Нет сети", "Offline")),
                        None => (FAINT, tr("Проверка сети…", "Checking connection…")),
                    };
                    ui.add_space(6.0);
                    w::status_glyph(ui, color, 15.0);
                    ui.add_space(9.0);
                    w::label(ui, text, Type::new(14.5, 620.0, if online.is_some() { color } else { MUTED }));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if w::icon_button(ui, Icon::Sliders, tr("Настройки", "Settings")).clicked() {
                            acts.push(Act::Go(Page::Settings));
                        }
                        ui.add_space(2.0);
                        if w::icon_button(ui, Icon::Refresh, tr("Перепроверить IP и заново опросить гео-базы", "Refresh IP and location data")).clicked() {
                            acts.push(Act::Refresh);
                        }
                    });
                }
                Page::Settings => {
                    if w::icon_button(ui, Icon::Back, tr("Назад", "Back")).clicked() {
                        acts.push(Act::Go(Page::Main));
                    }
                    ui.add_space(6.0);
                    w::label(ui, tr("Настройки", "Settings"), Type::new(14.5, 620.0, TEXT));
                }
            }
        });
    }

    fn footer(ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), FOOTER_H), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_height(FOOTER_H);
            ui.add_space(6.0);
            w::label(ui, concat!("NetPulse ", env!("CARGO_PKG_VERSION")), Type::new(11.5, 430.0, FAINT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(6.0);
                if w::link(ui, tr("Выйти", "Quit"), MUTED, BAD).on_hover_text(tr("Закрыть NetPulse и убрать значок", "Quit NetPulse and remove the tray icon")).clicked() {
                    acts.push(Act::Quit);
                }
            });
        });
    }

    // ------------------------------------------------------------ адреса и страна

    fn ip_card(ui: &mut Ui, title: &str, side: &IpSide, flags: &Flags, copied: Option<&str>, show_bases: bool, acts: &mut Vec<Act>) {
        w::panel(ui, 12, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            // Строка с подписью — высотой в свой текст, а не в кнопку.
            ui.spacing_mut().interact_size.y = 14.0;
            let small = Type::new(11.5, 430.0, FAINT);
            let head = |ui: &mut Ui, right: &mut dyn FnMut(&mut Ui)| {
                ui.horizontal(|ui| {
                    w::label(ui, title, CAPS);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| right(ui));
                });
            };
            match &side.addr {
                Fetch::Ok(ip) => {
                    let text = ip.to_string();
                    head(ui, &mut |ui| {
                        if copied == Some(text.as_str()) {
                            w::label(ui, tr("скопировано", "copied"), small.color(GOOD));
                        } else if let Some(t) = side.checked {
                            w::label(ui, &format!("{} {}", tr("проверено", "checked"), elapsed_text(t.elapsed().as_secs())), small);
                        }
                    });
                    let ty = Type::new(if ip.is_ipv6() { 12.0 } else { 21.0 }, 560.0, TEXT).mono();
                    let line = w::layout(ui, &[(&text, ty)], ui.available_width());
                    let (rect, address) = ui.allocate_exact_size(Vec2::new(ui.available_width(), line.size.y), Sense::click());
                    w::paint(ui, rect.left_center(), Align2::LEFT_CENTER, &line);
                    if address.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tr("Нажмите, чтобы скопировать", "Click to copy")).clicked() {
                        acts.push(Act::Copy(text));
                    }
                }
                Fetch::Loading | Fetch::Idle => {
                    head(ui, &mut |ui| {
                        w::label(ui, tr("определяется…", "checking…"), Type::new(12.5, 430.0, MUTED));
                        ui.add(egui::Spinner::new().size(12.0).color(MUTED));
                    });
                    return;
                }
                Fetch::Err(e) => {
                    head(ui, &mut |ui| {
                        w::label(ui, tr("нет адреса", "no address"), Type::new(12.5, 430.0, MUTED))
                            .on_hover_text(if is_ru() {
                                format!("Внешний адрес {title} не определён: либо его нет, либо сервисы проверки недоступны.\n{e}")
                            } else {
                                format!("No public {title} address found. The address or lookup services may be unavailable.\n{e}")
                            });
                    });
                    return;
                }
            }
            Self::geo(ui, side, flags, show_bases, acts);
        });
    }

    /// Страна адреса: итог по всем базам одной строкой; по щелчку — ответ каждой базы.
    fn geo(ui: &mut Ui, side: &IpSide, flags: &Flags, show_bases: bool, acts: &mut Vec<Act>) {
        let votes = side.country_votes();
        let answered: usize = votes.iter().map(|v| v.1).sum();
        let top = votes.first().map(|v| v.0.as_str());
        let pending = side.geo.iter().any(|r| matches!(r.result, Fetch::Loading | Fetch::Idle));

        let (rect, line) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::click());
        let line = line.on_hover_cursor(CursorIcon::PointingHand);
        if line.hovered() {
            ui.painter().rect_filled(rect.expand2(Vec2::new(6.0, 0.0)), CornerRadius::same(7), RAISED);
        }
        if line.clicked() {
            acts.push(Act::ToggleBases);
        }
        let note = Type::new(12.0, 430.0, MUTED);
        let (summary, summary_ty) = match votes.as_slice() {
            [] if pending => (tr("базы отвечают…", "checking sources…").to_string(), note),
            [] if side.geo.is_empty() => (tr("нет данных о стране", "no country data").to_string(), note),
            [] => (tr("базы не ответили", "no sources replied").to_string(), note),
            [(_, n)] => (agree_text(*n), note),
            [(_, n), ..] => (if is_ru() { format!("{n} из {answered} баз") } else { format!("{n} of {answered} sources") }, note.color(WARN)),
        };
        w::chevron(ui, Pos2::new(rect.right() - 5.0, rect.center().y), show_bases, MUTED);
        let right = w::paint(ui, Pos2::new(rect.right() - 16.0, rect.center().y), Align2::RIGHT_CENTER, &w::layout(ui, &[(&summary, summary_ty)], 150.0));
        if let Some(code) = top {
            let mut x = rect.left();
            let slot = flags::slot(Pos2::new(x, rect.center().y), FLAG_H);
            if flags.paint(ui, code, slot) {
                x += slot.width() + FLAG_GAP;
            }
            let name = side.geo.iter().filter_map(|r| r.result.ok()).find(|g| g.country_code == code && !g.country.is_empty());
            let mut parts = vec![(code, Type::new(13.0, 620.0, TEXT))];
            if let Some(g) = name {
                parts.push(("  ", NOTE));
                parts.push((g.country.as_str(), Type::new(13.0, 430.0, MUTED)));
            }
            w::paint(ui, Pos2::new(x, rect.center().y), Align2::LEFT_CENTER, &w::layout(ui, &parts, right.left() - x - 10.0));
        }
        if votes.len() > 1 {
            let rest: Vec<String> = votes[1..].iter().map(|(c, n)| format!("{c} — {n}")).collect();
            w::label(ui, &format!("{}: {}", tr("расходятся", "other results"), rest.join(", ")), note.color(WARN));
        }
        if show_bases {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(2.0);
            for row in &side.geo {
                Self::base_row(ui, row, flags, votes.len() > 1 && row.result.ok().is_some_and(|g| top != Some(g.country_code.as_str())));
            }
        }
    }

    /// Ответ одной гео-базы: имя базы, страна, город и провайдер.
    fn base_row(ui: &mut Ui, row: &GeoRow, flags: &Flags, odd: bool) {
        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 25.0), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, LINE));
        let cell = Type::new(12.0, 430.0, TEXT);
        let y = rect.center().y;
        let (source_w, country_x, rest_x) = (80.0, rect.left() + 84.0, rect.left() + 134.0);
        w::paint(ui, Pos2::new(rect.left(), y), Align2::LEFT_CENTER, &w::layout(ui, &[(row.source, cell.color(MUTED))], source_w));
        match &row.result {
            Fetch::Ok(g) => {
                let slot = flags::slot(Pos2::new(country_x, y), FLAG_SMALL_H);
                flags.paint(ui, &g.country_code, slot);
                let code = if g.country_code.is_empty() { ("—", cell.color(FAINT)) } else { (g.country_code.as_str(), Type::new(11.5, 620.0, if odd { WARN } else { TEXT }).mono()) };
                w::paint(ui, Pos2::new(slot.right() + 6.0, y), Align2::LEFT_CENTER, &w::layout(ui, &[code], 30.0));
                let place: Vec<&str> = [g.city.as_str(), g.org.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
                let text = place.join(" · ");
                if text.is_empty() {
                    return;
                }
                let line = w::layout(ui, &[(&text, cell.color(MUTED))], rect.right() - rest_x);
                w::paint(ui, Pos2::new(rest_x, y), Align2::LEFT_CENTER, &line);
                if line.elided {
                    response.on_hover_text(text);
                }
            }
            Fetch::Loading | Fetch::Idle => {
                egui::Spinner::new().color(FAINT).paint_at(ui, Rect::from_center_size(Pos2::new(country_x + 8.0, y), Vec2::splat(12.0)));
            }
            Fetch::Err(e) => {
                w::paint(ui, Pos2::new(country_x, y), Align2::LEFT_CENTER, &w::layout(ui, &[(tr("нет ответа", "no reply"), cell.color(FAINT)), ("   ", cell), (e.as_str(), cell.color(FAINT))], rect.right() - country_x));
            }
        }
    }

    // ------------------------------------------------------------ пинг

    fn ping_row(ui: &mut Ui, t: &PingTarget) {
        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        let y = rect.center().y;
        let (host_w, value_w) = (104.0, 72.0);
        let loss = t.loss_percent();
        let host = w::layout(ui, &[(&t.host, Type::new(13.5, 500.0, TEXT))], host_w);
        if loss > 1.0 {
            w::paint(ui, Pos2::new(rect.left(), y - 7.0), Align2::LEFT_CENTER, &host);
            let lost = format!("{} {loss:.0}{}", tr("потери", "loss"), tr(" %", "%"));
            w::paint(ui, Pos2::new(rect.left(), y + 9.0), Align2::LEFT_CENTER, &w::layout(ui, &[(&lost, Type::new(11.0, 500.0, BAD))], host_w));
        } else {
            w::paint(ui, rect.left_center(), Align2::LEFT_CENTER, &host);
        }

        let value: Vec<(String, Type)> = match t.history.back() {
            Some(Some(ms)) => vec![(ms_number(*ms), Type::new(14.0, 560.0, ping_text_color(*ms)).mono()), (tr(" мс", " ms").into(), Type::new(11.5, 430.0, MUTED))],
            Some(None) => vec![(tr("нет ответа", "no reply").into(), Type::new(12.0, 560.0, BAD))],
            None => vec![("…".into(), Type::new(14.0, 500.0, FAINT))],
        };
        let value: Vec<(&str, Type)> = value.iter().map(|(s, ty)| (s.as_str(), *ty)).collect();
        let plot = Rect::from_min_max(Pos2::new(rect.left() + host_w + 10.0, y - 10.0), Pos2::new(rect.right() - value_w - 10.0, y + 10.0));
        let stats = t.stats();
        if let Some(e) = &t.error {
            // Ошибка занимает и место графика, и место числа: замеров у такого адреса нет.
            w::paint(ui, plot.left_center(), Align2::LEFT_CENTER, &w::layout(ui, &[(e.as_str(), Type::new(11.5, 430.0, BAD))], rect.right() - plot.left()));
        } else {
            w::paint(ui, rect.right_center(), Align2::RIGHT_CENTER, &w::layout(ui, &value, value_w));
            let values: Vec<Option<f32>> = t.history.iter().rev().take(SPARK_SLOTS).rev().copied().collect();
            let color = stats.as_ref().map(|s| ping_color(s.avg)).unwrap_or(FAINT);
            w::sparkline(ui, plot, SPARK_SLOTS, &values, color);
        }

        // Подробности — в подсказке: в строке им нет места.
        let mut tip = t.host.clone();
        if let Some(ip) = t.addr.filter(|ip| ip.to_string() != t.host) {
            tip += &format!(" · {ip}");
        }
        if !t.method.is_empty() {
            tip += &format!(" · {}", t.method);
        }
        match (&stats, &t.error) {
            (_, Some(e)) => tip += &format!("\n{e}"),
            (Some(s), None) => {
                let (avg, jitter, min, max) = (fmt_ms(s.avg), ms_number(s.jitter), ms_number(s.min), ms_number(s.max));
                let loss = decimal(format!("{loss:.1}"));
                let (lost, sent) = (t.lost, t.sent);
                if is_ru() {
                    tip += &format!("\nсреднее {avg} · джиттер {jitter}\nмин. {min} · макс. {max}\nпотери {loss} % ({lost} из {sent})");
                } else {
                    tip += &format!("\naverage {avg} · jitter {jitter}\nmin {min} · max {max}\nloss {loss}% ({lost} of {sent})");
                }
            }
            (None, None) if t.sent > 0 => {
                tip += &format!("\n{} {} {} {}", tr("ни одного ответа: потеряно", "no replies: lost"), t.lost, tr("из", "of"), t.sent);
            }
            (None, None) => tip += tr("\nждём первый ответ…", "\nwaiting for first reply…"),
        }
        response.on_hover_text(tip);
    }

    fn main_page(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let shared = self.shared.clone();
        let st = shared.lock().unwrap();
        let copied = self.copied.as_ref().filter(|(_, at)| at.elapsed() < COPIED_FOR).map(|(text, _)| text.as_str());
        Self::ip_card(ui, "IPV4", &st.v4, &self.flags, copied, self.cfg.show_bases, acts);
        Self::ip_card(ui, "IPV6", &st.v6, &self.flags, copied, self.cfg.show_bases, acts);
        w::panel(ui, 12, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            w::label(ui, tr("ПИНГ", "PING"), CAPS);
            ui.add_space(2.0);
            for t in &st.pings {
                Self::ping_row(ui, t);
            }
            if st.pings.is_empty() {
                ui.add_space(6.0);
                w::note(ui, tr("Адреса не заданы. Добавьте их в настройках.", "No ping targets. Add one in Settings."), NOTE);
            }
        });
    }

    // ------------------------------------------------------------ настройки

    /// Строка настроек: слева название, справа — переключатель, ползунок или выбор.
    fn setting(ui: &mut Ui, title: &str, control: impl FnOnce(&mut Ui)) {
        ui.horizontal(|ui| {
            ui.set_min_height(34.0);
            w::label(ui, title, BODY.size(13.5).weight(500.0));
            // Раскладка справа налево: всё, что добавит `control`, прижато к правому краю панели.
            ui.with_layout(Layout::right_to_left(Align::Center), control);
        });
    }

    /// Ползунок с числом справа. Число — обычным текстом: строка настроек не выглядит формой.
    fn slider<N: egui::emath::Numeric>(
        ui: &mut Ui,
        value: &mut N,
        range: std::ops::RangeInclusive<N>,
        tune: impl FnOnce(egui::Slider<'_>) -> egui::Slider<'_>,
        text: impl FnOnce(N) -> String,
    ) {
        // Место под число занимается первым (оно правее), а рисуется после ползунка — уже с новым значением.
        let (slot, _) = ui.allocate_exact_size(Vec2::new(50.0, 20.0), Sense::hover());
        ui.add(tune(egui::Slider::new(value, range)).show_value(false));
        w::paint(ui, slot.right_center(), Align2::RIGHT_CENTER, &w::layout(ui, &[(&text(*value), NUM)], slot.width()));
    }

    fn settings_page(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        w::panel(ui, 12, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            Self::setting(ui, tr("Тема", "Theme"), |ui| {
                let options: Vec<_> = Mode::ALL.into_iter().map(|mode| (mode, mode.title())).collect();
                w::segmented(ui, &mut self.cfg.theme, &options);
            });
            w::hline(ui);
            Self::setting(ui, tr("Цвет акцента", "Accent color"), |ui| {
                let dark = theme::palette().dark;
                let options: Vec<_> = Accent::ALL.into_iter().map(|accent| (accent, accent.color(dark), accent.title())).collect();
                w::color_dots(ui, &mut self.cfg.accent, &options);
            });
            w::hline(ui);
            Self::setting(ui, tr("Язык", "Language"), |ui| {
                let options = [("auto", tr("Авто", "Auto")), ("ru", "Русский"), ("en", "English")];
                let mut id = self.cfg.language.as_str();
                if w::segmented(ui, &mut id, &options).changed() {
                    acts.push(Act::Language(id.into()));
                }
            });
        });
        w::panel(ui, 12, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if w::disclosure(ui, tr("Адреса для пинга", "Ping targets"), &mut self.edit_hosts) {
                self.host_settings(ui, acts);
            }
            w::hline(ui);
            Self::setting(ui, tr("Интервал пинга", "Ping interval"), |ui| {
                let mut secs = self.cfg.ping_interval_ms as f32 / 1000.0;
                Self::slider(ui, &mut secs, 0.5..=10.0, |s| s.step_by(0.5), |v| format!("{} {}", decimal(format!("{v:.1}")), tr("с", "s")));
                self.cfg.ping_interval_ms = (secs * 1000.0).round() as u64;
            });
            w::hline(ui);
            Self::setting(ui, tr("Проверка IP", "IP check interval"), |ui| {
                Self::slider(ui, &mut self.cfg.ip_interval_s, 15..=600, |s| s.logarithmic(true), |v| format!("{v} {}", tr("с", "s")));
            });
            w::hline(ui);
            if w::disclosure(ui, tr("Гео-базы", "Location sources"), &mut self.edit_providers) {
                self.provider_settings(ui);
            }
        });
        w::panel(ui, 12, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if cfg!(target_os = "macos") || self.demo_desktop {
                Self::setting(ui, tr("Флаг страны в строке меню", "Country flag in menu bar"), |ui| {
                    w::toggle(ui, &mut self.cfg.menubar_text);
                });
                w::hline(ui);
            }
            if cfg!(any(target_os = "macos", target_os = "windows")) || self.demo {
                Self::setting(ui, tr("Запускать при входе", "Launch at login"), |ui| {
                    if w::toggle(ui, &mut self.autostart).changed() && !self.demo {
                        self.autostart_error = crate::desktop::set_autostart(self.autostart).err();
                        if self.autostart_error.is_some() {
                            self.autostart = crate::desktop::autostart_enabled();
                        }
                    }
                });
                if let Some(error) = &self.autostart_error {
                    w::note(ui, error.as_str(), NOTE.color(BAD));
                }
                w::hline(ui);
                Self::setting(ui, tr("Уведомлять о смене IP", "Notify on IP changes"), |ui| {
                    w::toggle(ui, &mut self.cfg.notify_ip);
                });
                w::hline(ui);
                Self::setting(ui, tr("Уведомлять о состоянии сети", "Notify when offline or back online"), |ui| {
                    w::toggle(ui, &mut self.cfg.notify_network);
                });
                w::hline(ui);
            }
            self.update_settings(ui);
        });
    }

    fn host_settings(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let hosts: Vec<(u64, String)> = self.shared.lock().unwrap().pings.iter().map(|t| (t.id, t.host.clone())).collect();
        for (id, host) in &hosts {
            ui.horizontal(|ui| {
                ui.set_min_height(30.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if w::icon_button(ui, Icon::Close, tr("Перестать пинговать этот адрес", "Stop pinging this host")).clicked() {
                        acts.push(Act::RemoveHost(*id));
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| w::label(ui, host, BODY.size(13.5)));
                });
            });
        }
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let add = w::quiet(ui, tr("Добавить", "Add")).clicked();
                let edit = ui.add(w::text_field(&mut self.new_host, tr("адрес или домен", "IP address or domain")).desired_width(f32::INFINITY));
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (add || enter) && !self.new_host.trim().is_empty() {
                    acts.push(Act::AddHost(std::mem::take(&mut self.new_host)));
                }
            });
        });
        ui.add_space(2.0);
    }

    fn provider_settings(&mut self, ui: &mut Ui) {
        let disabled = &mut self.cfg.disabled_providers;
        for provider in net::PROVIDERS {
            let name = provider.name;
            Self::setting(ui, name, |ui| {
                let mut enabled = !disabled.iter().any(|s| s == name);
                if w::toggle(ui, &mut enabled).changed() {
                    if enabled {
                        disabled.retain(|s| s != name);
                    } else {
                        disabled.push(name.into());
                    }
                    sync_providers(&self.shared, &self.disabled_providers, disabled, &self.ip_tx);
                }
            });
        }
        w::note(ui, tr(
            "Базы получают IP при его смене и при ручном обновлении. Cloudflare сообщает страну при проверке IP.",
            "Sources receive your IP when it changes or you refresh. Cloudflare reports the country during the IP check.",
        ), NOTE);
    }

    fn update_settings(&mut self, ui: &mut Ui) {
        let title = match self.update {
            UpdateCheck::Done(Ok(None)) => tr("Обновлений нет", "Up to date"),
            UpdateCheck::Done(Err(_)) => tr("Ошибка проверки", "Check failed"),
            _ => tr("Обновления", "Updates"),
        };
        Self::setting(ui, title, |ui| {
            if matches!(self.update, UpdateCheck::Checking(_)) {
                w::label(ui, tr("Проверка…", "Checking…"), NOTE);
                ui.add(egui::Spinner::new().size(12.0).color(MUTED));
            } else if w::link(ui, tr("Проверить", "Check for updates"), ACCENT, ACCENT_HOVER).clicked() && !self.demo {
                self.update = UpdateCheck::Checking(crate::updates::check());
                ui.ctx().request_repaint();
            }
        });
        if let UpdateCheck::Done(result) = &self.update {
            match result {
                Ok(Some(version)) => {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if w::link(ui, tr("К релизам", "Open releases"), ACCENT, ACCENT_HOVER).clicked() && !self.demo {
                                if !crate::updates::open_releases() {
                                    ui.ctx().copy_text(crate::updates::RELEASES.to_owned());
                                }
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                w::label(ui, &format!("{} {version}", tr("Доступна версия", "New version:")), NOTE.color(GOOD));
                            });
                        });
                    });
                }
                Ok(None) => {}
                Err(error) => { w::note(ui, error.as_str(), NOTE.color(BAD)); }
            }
        }
    }

    /// Разложить окно. Возвращает высоту, которая нужна содержимому.
    fn layout(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) -> f32 {
        let full = ui.max_rect();
        // Содержимое раскладывается в колонке наибольшей высоты, какой бы высоты окно ни было сейчас:
        // нужная высота не зависит от текущей.
        let column = Rect::from_min_size(Pos2::new(full.left() + SIDE, full.top()), Vec2::new(full.width() - SIDE * 2.0, MAX_H));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(column).layout(Layout::top_down(Align::Min)));
        let ui = &mut ui;
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 0.0);
        self.header(ui, acts);
        let body = egui::ScrollArea::vertical().id_salt(self.page == Page::Settings).auto_shrink([false, true]).max_height(MAX_H - HEADER_H - FOOTER_H).show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
            match self.page {
                Page::Main => self.main_page(ui, acts),
                Page::Settings => self.settings_page(ui, acts),
            }
        });
        Self::footer(ui, acts);
        HEADER_H + body.content_size.y.min(MAX_H - HEADER_H - FOOTER_H) + FOOTER_H
    }
}

impl eframe::App for App {
    /// Прозрачный фон: углы окна скруглены, а пока окно закрыто или подбирает размер, оно пустое.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    /// Вызывается и при скрытом окне — здесь живёт всё, что должно работать из трея.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested()) {
            self.quit();
        }

        #[cfg(any(target_os = "windows", target_os = "macos"))]
        self.handle_tray(ctx);

        if let Some(file) = self.toggle_file.as_ref().filter(|f| f.exists()) {
            let _ = std::fs::remove_file(file);
            if self.open { self.hide(ctx) } else { self.show(ctx) }
        }

        if self.popover {
            // Первый нарисованный кадр библиотека показывает сама. Он пустой и прозрачный; прячем окно обратно.
            if !self.open && !self.parked && self.frames > 0 {
                self.parked = true;
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
            if self.open {
                match ctx.input(|i| i.viewport().focused) {
                    Some(true) => self.had_focus = true,
                    // Щёлкнули мимо окна или переключились на другую программу.
                    Some(false) if self.had_focus => match FOCUS_GRACE.checked_sub(self.opened_at.elapsed()) {
                        // Окно только что открылось: посмотреть ещё раз, когда срок выйдет.
                        Some(left) => ctx.request_repaint_after(left),
                        None => {
                            self.blurred_at = Some(Instant::now());
                            self.hide(ctx);
                        }
                    },
                    _ => {}
                }
            }
        }

        if !self.demo {
            let (online, v4, v6) = {
                let st = self.shared.lock().unwrap();
                (st.online, st.v4.addr.ok().copied(), st.v6.addr.ok().copied())
            };
            self.alerts.observe(online, v4, v6, self.cfg.notify_network, self.cfg.notify_ip);
        }
        self.update.poll();
        if matches!(self.update, UpdateCheck::Checking(_)) {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
        self.sync_theme(ctx);
        self.ping_interval.store(self.cfg.ping_interval_ms, Ordering::Relaxed);
        self.ip_interval.store(self.cfg.ip_interval_s, Ordering::Relaxed);
        if !self.demo && self.cfg != self.saved_cfg && !ctx.input(|i| i.pointer.any_down()) {
            self.cfg.save();
            self.saved_cfg = self.cfg.clone();
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.frames += 1;
        let ctx = ui.ctx().clone();
        if !self.open {
            if !self.parked {
                ctx.request_repaint();
            }
            return;
        }
        let full = ui.max_rect();
        if self.settling.is_some() {
            // Кадр только для раскладки: место занято, ничего не нарисовано, на щелчки не отвечает.
            ui.set_invisible();
        } else {
            let radius = CornerRadius::same(RADIUS);
            ui.painter().rect_filled(full, radius, BG);
            ui.painter().rect_stroke(full, radius, Stroke::new(1.0, LINE_STRONG), StrokeKind::Inside);
        }

        let mut acts = Vec::new();
        let want = self.layout(ui, &mut acts).clamp(MIN_H, MAX_H).ceil();
        if (want - self.height).abs() > 0.5 {
            self.height = want;
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(WIDTH, want)));
            // Какой угол окна остаётся на месте при смене размера, зависит от системы: место задаём заново.
            self.pos = None;
            ctx.request_repaint();
        }
        let moved = self.place(&ctx);
        if let Some(n) = self.settling {
            // Готово, когда окно получило нужную высоту и встало на место; дольше нескольких кадров не ждём.
            let fits = (full.height() - want).abs() < 1.0;
            self.settling = if (fits && !moved && n >= 1) || n >= 8 { None } else { Some(n + 1) };
            ctx.request_repaint();
        }
        #[cfg(debug_assertions)]
        if let Some(path) = &self.size_file {
            let _ = std::fs::write(path, format!("{}x{}", full.width().round(), full.height().round()));
        }

        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            match self.page {
                Page::Settings => self.page = Page::Main,
                Page::Main if self.popover => self.hide(&ctx),
                Page::Main => {}
            }
        }
        for act in acts {
            self.apply(&ctx, act);
        }
        // Подписи вида «5 с назад» должны идти вперёд и без новых данных.
        ctx.request_repaint_after(Duration::from_secs(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_language_changes_labels_units_and_tray_together() {
        set_language("en");
        assert_eq!(fmt_ms(4.94), "4.9 ms");
        assert_eq!(elapsed_text(5), "5 s ago");
        assert_eq!(elapsed_text(60), "1 min ago");
        assert_eq!(agree_text(1), "one source");
        assert_eq!(agree_text(3), "all 3 sources");
        assert_eq!(Mode::System.title(), "System");
        assert_eq!(Accent::Violet.title(), "Violet");
        assert_eq!(tray_tooltip(Some(("example.org", "4.9 ms")), "JP", "…", "…"), "Ping example.org: 4.9 ms\nCountry: JP\nIPv4: …\nIPv6: …");
        set_language("ru");
        assert_eq!(elapsed_text(3600), "1 ч назад");
        assert_eq!(Mode::System.title(), "Системная");
        assert_eq!(fmt_ms(4.94), "4,9 мс");
    }

    #[test]
    fn disabling_a_provider_prunes_both_sides_and_refreshes() {
        let shared = Shared::new();
        let disabled = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = channel();
        for v6 in [false, true] {
            let mut st = shared.lock().unwrap();
            st.side_mut(v6).geo = ["ipwho.is", net::CLOUDFLARE].into_iter().map(|source| GeoRow { source, result: Fetch::Loading }).collect();
        }
        let names = vec!["ipwho.is".to_string(), net::CLOUDFLARE.to_string()];
        sync_providers(&shared, &disabled, &names, &tx);
        assert_eq!(*disabled.lock().unwrap(), names);
        assert!(matches!(rx.try_recv(), Ok(IpCmd::Refresh)));
        for v6 in [false, true] {
            let mut st = shared.lock().unwrap();
            let rows = &st.side_mut(v6).geo;
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].source, net::CLOUDFLARE);
        }
        sync_providers(&shared, &disabled, &[], &tx);
        assert!(disabled.lock().unwrap().is_empty());
        assert!(matches!(rx.try_recv(), Ok(IpCmd::Refresh)));
    }

    #[test]
    fn manual_update_check_polls_until_a_result_or_disconnect() {
        let (tx, rx) = channel();
        let mut check = UpdateCheck::Checking(rx);
        check.poll();
        assert!(matches!(check, UpdateCheck::Checking(_)));
        tx.send(Ok(Some("1.2.3".into()))).unwrap();
        check.poll();
        assert!(matches!(check, UpdateCheck::Done(Ok(Some(v))) if v == "1.2.3"));
        let mut check = UpdateCheck::Checking(channel().1);
        check.poll();
        assert!(matches!(check, UpdateCheck::Done(Err(_))));
    }

    #[test]
    fn numbers_use_decimal_comma() {
        set_language("ru");
        assert_eq!(ms_number(4.94), "4,9");
        assert_eq!(ms_number(45.2), "45");
        assert_eq!(fmt_ms(4.94), "4,9 мс");
        assert_eq!(fmt_ms(240.0), "240 мс");
    }

    #[test]
    fn agreement_wording() {
        set_language("ru");
        assert_eq!(agree_text(1), "одна база");
        assert_eq!(agree_text(2), "все 2 базы");
        assert_eq!(agree_text(6), "все 6 баз");
    }

    #[test]
    fn ping_colours_follow_thresholds() {
        assert_eq!((ping_color(45.0), ping_text_color(45.0)), (GOOD, TEXT));
        assert_eq!((ping_color(148.0), ping_text_color(148.0)), (WARN, WARN));
        assert_eq!((ping_color(240.0), ping_text_color(240.0)), (BAD, BAD));
    }

    #[test]
    fn menu_bar_shows_only_the_flag() {
        assert_eq!(menubar_title("JP", true), "\u{1F1EF}\u{1F1F5}");
        // Страна ещё не известна или подпись выключена — рядом со значком пусто.
        assert_eq!(menubar_title("", true), "");
        assert_eq!(menubar_title("JP", false), "");
        // Ни цифр, ни пробелов: ширина подписи не зависит от пинга.
        assert!(!menubar_title("KR", true).chars().any(|c| c.is_ascii_digit() || c == ' '));
    }

    #[test]
    fn ping_is_in_the_hover_hint() {
        set_language("ru");
        let tip = tray_tooltip(Some(("1.1.1.1", "38 мс")), "JP", "203.0.113.47", "нет");
        assert_eq!(tip, "Пинг 1.1.1.1: 38 мс\nСтрана: JP\nIPv4: 203.0.113.47\nIPv6: нет");
        // Адреса для пинга не заданы — строки про пинг нет; страна не определена — многоточие.
        assert_eq!(tray_tooltip(None, "", "определяется…", "определяется…"), "Страна: …\nIPv4: определяется…\nIPv6: определяется…");
    }

    #[test]
    fn window_opens_under_a_menu_bar_icon() {
        // macOS: строка меню вверху, значок 24 точки высотой, экран 1440×900.
        let (size, monitor) = (Vec2::new(WIDTH, 400.0), Some(Vec2::new(1440.0, 900.0)));
        let icon = Rect::from_min_size(Pos2::new(1000.0, 0.0), Vec2::new(30.0, 24.0));
        assert_eq!(popover_pos(icon, size, monitor, true), Pos2::new(1015.0 - WIDTH / 2.0, 24.0 + GAP));
        // Значок у правого края: окно не выходит за край экрана.
        let icon = Rect::from_min_size(Pos2::new(1400.0, 0.0), Vec2::new(30.0, 24.0));
        assert_eq!(popover_pos(icon, size, monitor, true), Pos2::new(1440.0 - WIDTH - EDGE, 24.0 + GAP));
        // Размер экрана неизвестен или значок на другом экране: под значком, края не считаются.
        assert_eq!(popover_pos(icon, size, None, true), Pos2::new(1415.0 - WIDTH / 2.0, 24.0 + GAP));
        let far = Rect::from_min_size(Pos2::new(2600.0, 0.0), Vec2::new(30.0, 24.0));
        assert_eq!(popover_pos(far, size, monitor, true), Pos2::new(2615.0 - WIDTH / 2.0, 24.0 + GAP));
    }

    #[test]
    fn window_opens_above_a_taskbar_icon() {
        // Windows: панель задач внизу, экран 1920×1080.
        let (size, monitor) = (Vec2::new(WIDTH, 400.0), Some(Vec2::new(1920.0, 1080.0)));
        let icon = Rect::from_min_size(Pos2::new(1700.0, 1048.0), Vec2::new(24.0, 24.0));
        assert_eq!(popover_pos(icon, size, monitor, false), Pos2::new(1712.0 - WIDTH / 2.0, 1048.0 - 400.0 - GAP));
        // Размер экрана неизвестен: в Windows значки внизу, окно встаёт над значком.
        assert_eq!(popover_pos(icon, size, None, false).y, 1048.0 - 400.0 - GAP);
        // Панель задач вверху экрана — окно под значком и в Windows.
        let icon = Rect::from_min_size(Pos2::new(1700.0, 8.0), Vec2::new(24.0, 24.0));
        assert_eq!(popover_pos(icon, size, monitor, false).y, 32.0 + GAP);
    }

    #[test]
    fn tray_click_toggles_the_window() {
        // Окно закрыто — открыть.
        assert_eq!(on_tray_release(false, false, false), Some(true));
        // Окно открыто и осталось открытым, пока держали кнопку, — закрыть.
        assert_eq!(on_tray_release(true, false, true), Some(false));
        // Окно было открыто, но потеряло фокус и закрылось, пока держали кнопку, — не открывать заново.
        assert_eq!(on_tray_release(true, false, false), Some(false));
        // Система забрала фокус раньше, чем сообщила о нажатии: окно уже закрыто этим же щелчком.
        assert_eq!(on_tray_release(false, true, false), None);
    }
}
