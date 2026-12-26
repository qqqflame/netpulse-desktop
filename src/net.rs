//! Внешний IP (отдельно по IPv4 и IPv6), страна по нескольким гео-базам, проверка сети.

use std::net::{IpAddr, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;
use ureq::config::IpFamily;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::Agent;

use crate::i18n::tr;
use crate::state::{Fetch, Geo, GeoRow, IpSide, Notify, SharedRef};

/// Часть гео-сервисов отдаёт 403 на «небраузерные» User-Agent.
const UA: &str = concat!("Mozilla/5.0 (compatible; NetPulse/", env!("CARGO_PKG_VERSION"), ")");

pub fn agent(family: IpFamily, total: Option<Duration>) -> Agent {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        // Не пересылаем IP другому сервису, в том числе выключенному в настройках.
        .max_redirects(0)
        .ip_family(family)
        .user_agent(UA)
        .timeout_resolve(Some(Duration::from_secs(5)))
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_global(total)
        .build()
        .into()
}

fn network_error(err: ureq::Error) -> String {
    use ureq::Error;
    match err {
        Error::StatusCode(429) => tr("лимит запросов, попробуйте позже", "rate limit exceeded, try again later").into(),
        Error::StatusCode(status) => format!("HTTP {status}"),
        Error::Timeout(_) => tr("время ожидания истекло", "request timed out").into(),
        Error::HostNotFound => tr("узел не найден", "host not found").into(),
        Error::RequireHttpsOnly(_) => tr("разрешён только HTTPS", "HTTPS required").into(),
        Error::Tls(_) | Error::NativeTls(_) => tr("ошибка защищённого соединения", "TLS connection failed").into(),
        e => format!("{}: {e}", tr("ошибка сети", "network error")),
    }
}

fn get_text(agent: &Agent, url: &str) -> Result<String, String> {
    let mut resp = agent.get(url).call().map_err(network_error)?;
    if resp.status().is_redirection() {
        return Err(tr("перенаправление заблокировано", "redirect blocked").into());
    }
    resp.body_mut().read_to_string().map_err(network_error)
}

// ---------------------------------------------------------------- внешний IP

pub struct IpProbe {
    pub ip: IpAddr,
    /// Страна и узел по версии Cloudflare (если ответил именно он).
    pub cf: Option<Geo>,
}

/// Сервисы «какой у меня IP». Все доступны и по IPv4, и по IPv6;
/// нужное семейство выбирается принудительно на уровне соединения.
const IP_ENDPOINTS: &[&str] = &[
    "https://www.cloudflare.com/cdn-cgi/trace",
    "https://api64.ipify.org",
    "https://icanhazip.com",
    "https://ident.me",
];

pub fn parse_trace(body: &str) -> Option<(IpAddr, Geo)> {
    let field = |key: &str| {
        body.lines().find_map(|l| l.strip_prefix(key).and_then(|r| r.strip_prefix('=')))
    };
    let ip = field("ip")?.trim().parse().ok()?;
    let geo = Geo {
        country_code: field("loc").unwrap_or("").trim().to_uppercase(),
        country: String::new(),
        city: String::new(),
        org: field("colo").map(|c| format!("{} {}", tr("узел", "node"), c.trim())).unwrap_or_default(),
    };
    Some((ip, geo))
}

pub fn fetch_ip(v6: bool) -> Result<IpProbe, String> {
    let family = if v6 { IpFamily::Ipv6Only } else { IpFamily::Ipv4Only };
    let agent = agent(family, Some(Duration::from_secs(8)));
    let mut last_err = String::from(tr("нет ответа", "no response"));
    for url in IP_ENDPOINTS {
        match get_text(&agent, url) {
            Ok(body) => {
                let probe = if url.ends_with("/trace") {
                    parse_trace(&body).map(|(ip, geo)| IpProbe { ip, cf: Some(geo) })
                } else {
                    body.trim().parse().ok().map(|ip| IpProbe { ip, cf: None })
                };
                match probe {
                    Some(p) if p.ip.is_ipv6() == v6 => return Ok(p),
                    _ => last_err = format!("{} {url}", tr("непонятный ответ от", "unexpected response from")),
                }
            }
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

// ---------------------------------------------------------------- гео-базы

pub struct Provider {
    pub name: &'static str,
    url: fn(&IpAddr) -> String,
    parse: fn(&Value) -> Result<Geo, String>,
}

fn s(v: &Value, key: &str) -> String {
    match v.get(key) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn first(parts: &[String]) -> String {
    parts.iter().find(|p| !p.is_empty()).cloned().unwrap_or_default()
}

fn geo(code: String, country: String, city: String, org: String) -> Result<Geo, String> {
    if code.is_empty() && country.is_empty() {
        return Err(tr("страна не определена", "country unknown").into());
    }
    Ok(Geo { country_code: code.to_uppercase(), country, city, org })
}

fn service_error(detail: String) -> String {
    let msg = tr("ошибка сервиса", "service error");
    if detail.is_empty() { msg.into() } else { format!("{msg}: {detail}") }
}

fn parse_ipwhois(v: &Value) -> Result<Geo, String> {
    if v.get("success").and_then(Value::as_bool) == Some(false) {
        return Err(service_error(s(v, "message")));
    }
    let conn = v.get("connection").cloned().unwrap_or(Value::Null);
    geo(s(v, "country_code"), s(v, "country"), s(v, "city"), first(&[s(&conn, "isp"), s(&conn, "org")]))
}

fn parse_ipinfo(v: &Value) -> Result<Geo, String> {
    if let Some(err) = v.get("error") {
        return Err(service_error(first(&[s(err, "message"), s(err, "title")])));
    }
    // У ipinfo поле country — это код, а org выглядит как «AS15169 Google LLC».
    geo(s(v, "country"), String::new(), s(v, "city"), s(v, "org"))
}

fn parse_dbip(v: &Value) -> Result<Geo, String> {
    if v.get("errorCode").is_some() {
        return Err(service_error(first(&[s(v, "error"), s(v, "errorCode")])));
    }
    geo(s(v, "countryCode"), s(v, "countryName"), s(v, "city"), String::new())
}

fn parse_geojs(v: &Value) -> Result<Geo, String> {
    geo(s(v, "country_code"), s(v, "country"), s(v, "city"), first(&[s(v, "organization_name"), s(v, "organization")]))
}

fn parse_ipsb(v: &Value) -> Result<Geo, String> {
    geo(s(v, "country_code"), s(v, "country"), s(v, "city"), first(&[s(v, "isp"), s(v, "asn_organization"), s(v, "organization")]))
}

fn parse_countryis(v: &Value) -> Result<Geo, String> {
    geo(s(v, "country"), String::new(), String::new(), String::new())
}

pub const CLOUDFLARE: &str = "Cloudflare";

pub const PROVIDERS: &[Provider] = &[
    Provider { name: "ipwho.is", url: |ip| format!("https://ipwho.is/{ip}"), parse: parse_ipwhois },
    Provider { name: "ipinfo.io", url: |ip| format!("https://ipinfo.io/{ip}/json"), parse: parse_ipinfo },
    Provider { name: "DB-IP", url: |ip| format!("https://api.db-ip.com/v2/free/{ip}"), parse: parse_dbip },
    Provider { name: "GeoJS", url: |ip| format!("https://get.geojs.io/v1/ip/geo/{ip}.json"), parse: parse_geojs },
    Provider { name: "IP.SB", url: |ip| format!("https://api.ip.sb/geoip/{ip}"), parse: parse_ipsb },
    Provider { name: "country.is", url: |ip| format!("https://api.country.is/{ip}"), parse: parse_countryis },
];

impl Provider {
    pub fn parse_body(&self, body: &str) -> Result<Geo, String> {
        let v: Value = serde_json::from_str(body).map_err(|_| tr("ответ не в формате JSON", "response is not JSON").to_string())?;
        (self.parse)(&v)
    }

    fn lookup(&self, agent: &Agent, ip: &IpAddr) -> Result<Geo, String> {
        let body = get_text(agent, &(self.url)(ip))?;
        self.parse_body(&body)
    }
}

// ---------------------------------------------------------------- фоновые потоки

pub enum IpCmd {
    /// Перепроверить адрес и заново опросить включённые гео-базы.
    Refresh,
}

/// При автопроверке того же IP переиспользуем только результаты всё ещё включённых баз.
/// Cloudflare отвечает в самом запросе IP, отдельного запроса и переключателя у него нет.
fn prepare_geo(side: &mut IpSide, probe: IpProbe, force: bool, disabled: &[String]) -> Vec<&'static Provider> {
    let reuse = !force && side.addr.ok() == Some(&probe.ip);
    side.addr = Fetch::Ok(probe.ip);
    let mut previous = std::mem::take(&mut side.geo);
    let mut jobs = Vec::new();
    for p in PROVIDERS {
        if disabled.iter().any(|name| name == p.name) {
            continue;
        }
        if reuse {
            if let Some(i) = previous.iter().position(|r| r.source == p.name && !matches!(r.result, Fetch::Loading | Fetch::Idle)) {
                side.geo.push(previous.swap_remove(i));
                continue;
            }
        }
        side.geo.push(GeoRow { source: p.name, result: Fetch::Loading });
        jobs.push(p);
    }
    if let Some(cf) = probe.cf {
        side.geo.push(GeoRow { source: CLOUDFLARE, result: Fetch::Ok(cf) });
    }
    jobs
}

fn pending_row<'a>(side: &'a mut IpSide, disabled: &[String], ip: IpAddr, name: &str) -> Option<&'a mut GeoRow> {
    if disabled.iter().any(|s| s == name) {
        side.geo.retain(|r| r.source != name);
        return None;
    }
    if side.addr.ok() != Some(&ip) {
        return None;
    }
    side.geo.iter_mut().find(|r| r.source == name && matches!(r.result, Fetch::Loading))
}

/// Между постановкой в очередь, началом запроса и ответом базу могут выключить.
/// Не держим блокировок во время сетевого ввода-вывода и не воссоздаём удалённые строки.
fn run_lookup(
    shared: &SharedRef,
    disabled: &Mutex<Vec<String>>,
    ip: IpAddr,
    provider: &Provider,
    lookup: impl FnOnce() -> Result<Geo, String>,
) {
    {
        let mut st = shared.lock().unwrap();
        let side = st.side_mut(ip.is_ipv6());
        if pending_row(side, &disabled.lock().unwrap(), ip, provider.name).is_none() {
            return;
        }
    }
    let result = lookup();
    let mut st = shared.lock().unwrap();
    let side = st.side_mut(ip.is_ipv6());
    let disabled = disabled.lock().unwrap();
    if let Some(row) = pending_row(side, &disabled, ip, provider.name) {
        row.result = match result {
            Ok(g) => Fetch::Ok(g),
            Err(e) => Fetch::Err(e),
        };
    }
}

fn refresh_side(shared: &SharedRef, notify: &Notify, v6: bool, force_geo: bool, disabled: &Mutex<Vec<String>>) {
    let probe = fetch_ip(v6);
    let work = {
        let mut st = shared.lock().unwrap();
        let side = st.side_mut(v6);
        side.checked = Some(Instant::now());
        match probe {
            Err(e) => {
                side.addr = Fetch::Err(e);
                side.geo.clear();
                None
            }
            Ok(p) => Some((p.ip, prepare_geo(side, p, force_geo, &disabled.lock().unwrap()))),
        }
    };
    notify();
    let Some((ip, jobs)) = work else { return };
    if jobs.is_empty() {
        return;
    }
    let client = agent(IpFamily::Any, Some(Duration::from_secs(8)));
    std::thread::scope(|scope| {
        let client = &client;
        for provider in jobs {
            scope.spawn(move || {
                run_lookup(shared, disabled, ip, provider, || provider.lookup(client, &ip));
                notify();
            });
        }
    });
}

/// Раз в `interval` секунд сверяет внешний IP. Для прежнего адреса автоматически
/// опрашиваются только вновь включённые базы; кнопка «Обновить» обновляет все включённые.
pub fn spawn_ip_worker(
    shared: SharedRef,
    notify: Notify,
    rx: Receiver<IpCmd>,
    interval: Arc<AtomicU64>,
    disabled: Arc<Mutex<Vec<String>>>,
) {
    std::thread::spawn(move || {
        let mut force = true;
        loop {
            {
                let mut st = shared.lock().unwrap();
                for v6 in [false, true] {
                    let side = st.side_mut(v6);
                    if !matches!(side.addr, Fetch::Ok(_)) {
                        side.addr = Fetch::Loading;
                    }
                }
            }
            notify();
            std::thread::scope(|scope| {
                for v6 in [false, true] {
                    let (shared, notify, disabled) = (&shared, &notify, &disabled);
                    scope.spawn(move || refresh_side(shared, notify, v6, force, disabled));
                }
            });
            let wait = Duration::from_secs(interval.load(Ordering::Relaxed).max(10));
            force = match rx.recv_timeout(wait) {
                Ok(IpCmd::Refresh) => {
                    // Пока шли запросы, пользователь мог переключить сразу несколько баз.
                    while rx.try_recv().is_ok() {}
                    true
                }
                Err(RecvTimeoutError::Timeout) => false,
                Err(RecvTimeoutError::Disconnected) => return,
            };
        }
    });
}

/// Есть ли вообще выход в интернет: TCP-соединение с любым из публичных DNS.
pub fn check_online() -> bool {
    const PROBES: &[&str] = &["1.1.1.1:443", "8.8.8.8:443", "77.88.8.8:443", "9.9.9.9:443"];
    PROBES.iter().any(|p| {
        let addr: SocketAddr = p.parse().unwrap();
        TcpStream::connect_timeout(&addr, Duration::from_secs(2)).is_ok()
    })
}

pub fn spawn_online_worker(shared: SharedRef, notify: Notify, ip_tx: std::sync::mpsc::Sender<IpCmd>) {
    std::thread::spawn(move || loop {
        let online = check_online();
        let before = {
            let mut st = shared.lock().unwrap();
            std::mem::replace(&mut st.online, Some(online))
        };
        if before != Some(online) {
            // Сеть появилась или сменилась — адрес почти наверняка другой.
            if online && before == Some(false) {
                let _ = ip_tx.send(IpCmd::Refresh);
            }
            notify();
        }
        std::thread::sleep(Duration::from_secs(5));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider(name: &str) -> &'static Provider {
        PROVIDERS.iter().find(|p| p.name == name).unwrap()
    }

    #[test]
    fn endpoints_are_https_only_and_cannot_redirect_to_another_provider() {
        for url in IP_ENDPOINTS {
            assert!(url.starts_with("https://"), "{url}");
        }
        assert_eq!(IP_ENDPOINTS[0], "https://www.cloudflare.com/cdn-cgi/trace");
        for p in PROVIDERS {
            for ip in ["203.0.113.7", "2001:db8::1"] {
                let url = (p.url)(&ip.parse().unwrap());
                assert!(url.starts_with("https://") && url.contains(ip), "{url}");
            }
        }
        let client = agent(IpFamily::Any, None);
        assert_eq!(client.config().max_redirects(), 0);
        assert!(matches!(client.get("http://127.0.0.1/").call(), Err(ureq::Error::RequireHttpsOnly(_))));
    }

    fn probe(ip: &str, country: &str) -> IpProbe {
        IpProbe {
            ip: ip.parse().unwrap(),
            cf: Some(Geo { country_code: country.into(), ..Geo::default() }),
        }
    }

    #[test]
    fn automatic_and_manual_refresh_use_current_selection() {
        let shared = crate::state::Shared::new();
        let mut st = shared.lock().unwrap();
        let side = &mut st.v4;
        let ip = "203.0.113.7";
        let all_off: Vec<_> = PROVIDERS.iter().map(|p| p.name.to_string()).chain([CLOUDFLARE.into()]).collect();
        for force in [false, true] {
            let jobs = prepare_geo(side, probe(ip, "JP"), force, &all_off);
            assert!(jobs.is_empty());
            assert_eq!(side.geo.len(), 1);
            assert_eq!(side.geo[0].source, CLOUDFLARE);
        }
        let mut off = all_off.clone();
        off.remove(0);
        let jobs = prepare_geo(side, probe(ip, "KR"), false, &off);
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].name, PROVIDERS[0].name);
        assert_eq!(side.geo[1].result.ok().unwrap().country_code, "KR");
        side.geo[0].result = Fetch::Ok(Geo::default());
        assert!(prepare_geo(side, probe(ip, "KR"), false, &off).is_empty());
        assert_eq!(prepare_geo(side, probe(ip, "KR"), true, &off).len(), 1);
        assert!(matches!(side.geo[0].result, Fetch::Loading));
        side.geo[0].result = Fetch::Ok(Geo::default());
        assert_eq!(prepare_geo(side, probe("203.0.113.8", "KR"), false, &off).len(), 1);
        assert!(matches!(side.geo[0].result, Fetch::Loading));
        assert!(prepare_geo(side, probe(ip, "JP"), false, &all_off).is_empty());
        assert_eq!(side.geo.len(), 1);
    }

    #[test]
    fn disabling_before_dispatch_or_during_lookup_drops_the_row() {
        let shared = crate::state::Shared::new();
        let disabled = Mutex::new(Vec::new());
        let p = &PROVIDERS[0];
        let ip = "2001:db8::1";
        for before in [true, false] {
            prepare_geo(&mut shared.lock().unwrap().v6, probe(ip, "JP"), true, &[]);
            disabled.lock().unwrap().clear();
            if before {
                disabled.lock().unwrap().push(p.name.into());
            }
            run_lookup(&shared, &disabled, ip.parse().unwrap(), p, || {
                assert!(!before, "sent an IP to a disabled provider");
                disabled.lock().unwrap().push(p.name.into());
                Ok(Geo::default())
            });
            assert!(!shared.lock().unwrap().v6.geo.iter().any(|r| r.source == p.name));
        }
    }

    #[test]
    fn lookup_cannot_restore_deleted_rows_or_report_for_a_new_ip() {
        let shared = crate::state::Shared::new();
        let disabled = Mutex::new(Vec::new());
        let p = &PROVIDERS[0];
        let ip = "203.0.113.7";
        prepare_geo(&mut shared.lock().unwrap().v4, probe(ip, "JP"), true, &[]);
        run_lookup(&shared, &disabled, ip.parse().unwrap(), p, || {
            shared.lock().unwrap().v4.geo.retain(|row| row.source != p.name);
            Ok(Geo::default())
        });
        assert!(!shared.lock().unwrap().v4.geo.iter().any(|r| r.source == p.name));
        prepare_geo(&mut shared.lock().unwrap().v4, probe(ip, "JP"), true, &[]);
        run_lookup(&shared, &disabled, ip.parse().unwrap(), p, || {
            prepare_geo(&mut shared.lock().unwrap().v4, probe("203.0.113.8", "KR"), true, &[]);
            Err("old result".into())
        });
        assert_eq!(shared.lock().unwrap().v4.geo[0].result, Fetch::Loading);
    }

    #[test]
    fn trace() {
        let body = "fl=1\nh=www.cloudflare.com\nip=203.0.113.7\nts=1.0\ncolo=NRT\nloc=JP\nwarp=off\n";
        let (ip, geo) = parse_trace(body).unwrap();
        assert_eq!(ip.to_string(), "203.0.113.7");
        assert_eq!(geo.country_code, "JP");
        assert_eq!(geo.org, format!("{} NRT", tr("узел", "node")));
        assert!(parse_trace("ip=2001:db8::1\nloc=KR\n").unwrap().0.is_ipv6());
        assert!(parse_trace("nothing here").is_none());
    }

    #[test]
    fn real_response_shapes() {
        // Набор полей сверен с живыми ответами сервисов для 8.8.8.8.
        let g = provider("IP.SB").parse_body(r#"{"region":"California","organization":"Google","isp":"Google","city":"Mountain View","asn_organization":"Google LLC","asn":15169,"latitude":37.751,"ip":"8.8.8.8","continent_code":"NA","offset":-21600,"country":"United States","timezone":"America\/Chicago","country_code":"US","longitude":-97.822}"#).unwrap();
        assert_eq!((g.country_code.as_str(), g.country.as_str(), g.city.as_str(), g.org.as_str()), ("US", "United States", "Mountain View", "Google"));

        let g = provider("country.is").parse_body(r#"{"ip":"8.8.8.8","country":"US"}"#).unwrap();
        assert_eq!(g.country_code, "US");

        let g = provider("DB-IP").parse_body(r#"{"ipAddress":"8.8.8.8","continentCode":"NA","continentName":"North America","countryCode":"US","countryName":"United States","stateProvCode":"CA","stateProv":"California","city":"Mountain View"}"#).unwrap();
        assert_eq!((g.country_code.as_str(), g.city.as_str()), ("US", "Mountain View"));

        let g = provider("GeoJS").parse_body(r#"{"accuracy":1000,"area_code":"0","asn":15169,"continent_code":"NA","country":"United States","country_code":"US","country_code3":"USA","ip":"8.8.8.8","latitude":"37.751","longitude":"-97.822","organization":"AS15169 Google LLC","organization_name":"Google LLC","timezone":"America/Chicago"}"#).unwrap();
        assert_eq!((g.country_code.as_str(), g.org.as_str(), g.city.as_str()), ("US", "Google LLC", ""));

        let g = provider("ipwho.is").parse_body(r#"{"ip":"8.8.8.8","success":true,"type":"IPv4","country":"United States","country_code":"US","city":"San Jose","connection":{"asn":15169,"org":"Google LLC","isp":"Google LLC","domain":"google.com"}}"#).unwrap();
        assert_eq!((g.country_code.as_str(), g.city.as_str(), g.org.as_str()), ("US", "San Jose", "Google LLC"));
    }

    /// Запуск: `cargo test -- --ignored --nocapture`. Показывает, какие сервисы отвечают из вашей сети.
    #[test]
    #[ignore = "нужен интернет"]
    fn live_services() {
        for v6 in [false, true] {
            match fetch_ip(v6) {
                Ok(p) => println!("IPv{}: {}", if v6 { 6 } else { 4 }, p.ip),
                Err(e) => println!("IPv{}: нет ({e})", if v6 { 6 } else { 4 }),
            }
        }
        let ip: IpAddr = "1.1.1.1".parse().unwrap();
        let client = agent(IpFamily::Any, Some(Duration::from_secs(8)));
        for p in PROVIDERS {
            println!("{:<11} {:?}", p.name, p.lookup(&client, &ip));
        }
    }

    #[test]
    #[ignore = "нужен интернет"]
    fn https_works() {
        let body = get_text(&agent(IpFamily::Any, Some(Duration::from_secs(15))), "https://index.crates.io/config.json").unwrap();
        assert!(body.contains("\"dl\""), "{body}");
    }

    #[test]
    fn error_shapes() {
        assert_eq!(network_error(ureq::Error::StatusCode(429)), tr("лимит запросов, попробуйте позже", "rate limit exceeded, try again later"));
        assert_eq!(network_error(ureq::Error::StatusCode(403)), "HTTP 403");
        assert!(provider("ipwho.is").parse_body(r#"{"success":false,"message":"Invalid IP address"}"#).unwrap_err().contains("Invalid"));
        assert!(provider("ipinfo.io").parse_body(r#"{"status":429,"error":{"title":"Rate limit exceeded","message":"Upgrade"}}"#).is_err());
        assert!(provider("GeoJS").parse_body("<html>403</html>").is_err());
        assert!(provider("country.is").parse_body("{}").is_err());
    }
}
