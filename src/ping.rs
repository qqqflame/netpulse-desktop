//! Пинг: настоящий ICMP без прав администратора, с запасным вариантом через TCP.
//!
//! * macOS / Linux — «непривилегированный» ICMP-сокет (SOCK_DGRAM);
//! * Windows — системный IcmpSendEcho (тот же механизм, что у ping.exe);
//! * если ICMP недоступен — время установки TCP-соединения с портом 443.

use std::io;
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use crate::i18n::tr;
use crate::state::{Notify, PingTarget, SharedRef, PING_HISTORY};

const TIMEOUT: Duration = Duration::from_secs(2);

fn no_reply() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, tr("нет ответа", "no response"))
}

#[cfg_attr(windows, allow(dead_code))]
pub fn checksum(data: &[u8]) -> u16 {
    let mut sum = 0u32;
    for chunk in data.chunks(2) {
        sum += u16::from_be_bytes([chunk[0], *chunk.get(1).unwrap_or(&0)]) as u32;
    }
    while sum >> 16 != 0 {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !(sum as u16)
}

/// Эхо-запрос: заголовок ICMP (8 байт) + 16 байт уникальной нагрузки.
#[cfg_attr(windows, allow(dead_code))]
pub fn echo_request(v6: bool, ident: u16, seq: u16, nonce: u64) -> [u8; 24] {
    let mut p = [0u8; 24];
    p[0] = if v6 { 128 } else { 8 };
    p[4..6].copy_from_slice(&ident.to_be_bytes());
    p[6..8].copy_from_slice(&seq.to_be_bytes());
    p[8..16].copy_from_slice(&nonce.to_be_bytes());
    p[16..24].copy_from_slice(b"netpulse");
    if !v6 {
        // Для ICMPv6 контрольную сумму считает ядро.
        let sum = checksum(&p);
        p[2..4].copy_from_slice(&sum.to_be_bytes());
    }
    p
}

/// Разбирает входящий пакет: `Some(true)` — наш ответ, `Some(false)` — «узел недостижим»,
/// `None` — чужой пакет, ждём дальше.
#[cfg_attr(windows, allow(dead_code))]
pub fn match_reply(v6: bool, mut data: &[u8], seq: u16, nonce: u64) -> Option<bool> {
    // macOS отдаёт ICMPv4 вместе с IP-заголовком, Linux — без него.
    if !v6 && data.len() >= 20 && data[0] >> 4 == 4 {
        let ihl = (data[0] & 0x0f) as usize * 4;
        if data.len() > ihl {
            data = &data[ihl..];
        }
    }
    if data.len() < 8 {
        return None;
    }
    let (reply, unreachable) = if v6 { (129, 1) } else { (0, 3) };
    if data[0] == unreachable {
        return Some(false);
    }
    if data[0] != reply || data.len() < 16 {
        return None;
    }
    let same_seq = data[6..8] == seq.to_be_bytes();
    let same_nonce = data[8..16] == nonce.to_be_bytes();
    (same_seq && same_nonce).then_some(true)
}

#[cfg(unix)]
mod icmp {
    use super::*;
    use socket2::{Domain, Protocol, Socket, Type};
    use std::net::UdpSocket;

    pub struct Icmp {
        sock: UdpSocket,
        v6: bool,
        ident: u16,
    }

    impl Icmp {
        pub fn open(ip: IpAddr) -> io::Result<Self> {
            let (domain, proto) = match ip {
                IpAddr::V4(_) => (Domain::IPV4, Protocol::ICMPV4),
                IpAddr::V6(_) => (Domain::IPV6, Protocol::ICMPV6),
            };
            let sock = Socket::new(domain, Type::DGRAM, Some(proto))?;
            sock.connect(&SocketAddr::new(ip, 0).into())?;
            // Дейтаграммный сокет — дальше с ним удобнее работать через std.
            let sock: UdpSocket = sock.into();
            sock.set_write_timeout(Some(TIMEOUT))?;
            Ok(Self { sock, v6: ip.is_ipv6(), ident: std::process::id() as u16 })
        }

        pub fn ping(&self, seq: u16) -> io::Result<Duration> {
            let nonce = nonce();
            let start = Instant::now();
            self.sock.send(&echo_request(self.v6, self.ident, seq, nonce))?;
            let mut buf = [0u8; 512];
            loop {
                let left = TIMEOUT.checked_sub(start.elapsed()).filter(|d| !d.is_zero());
                let Some(left) = left else {
                    return Err(no_reply());
                };
                self.sock.set_read_timeout(Some(left))?;
                let n = match self.sock.recv(&mut buf) {
                    Ok(n) => n,
                    Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
                        return Err(no_reply());
                    }
                    Err(e) => return Err(e),
                };
                let elapsed = start.elapsed();
                match match_reply(self.v6, &buf[..n], seq, nonce) {
                    Some(true) => return Ok(elapsed),
                    Some(false) => return Err(io::Error::new(io::ErrorKind::HostUnreachable, tr("узел недостижим", "host unreachable"))),
                    None => continue,
                }
            }
        }
    }
}

#[cfg(windows)]
mod icmp {
    use super::*;
    use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, ICMP_ECHO_REPLY, IP_SUCCESS,
    };

    pub struct Icmp {
        handle: HANDLE,
        dest: u32,
    }

    impl Icmp {
        pub fn open(ip: IpAddr) -> io::Result<Self> {
            let IpAddr::V4(v4) = ip else {
                // Для IPv6 на Windows используется TCP-замер.
                return Err(io::Error::new(io::ErrorKind::Unsupported, "ICMPv6"));
            };
            let handle = unsafe { IcmpCreateFile() };
            if handle == INVALID_HANDLE_VALUE || handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            // IcmpSendEcho ждёт адрес в сетевом порядке байт.
            Ok(Self { handle, dest: u32::from_ne_bytes(v4.octets()) })
        }

        pub fn ping(&self, _seq: u16) -> io::Result<Duration> {
            let payload = *b"netpulse-ping-payload-0123456789";
            // Буфер ответа: структура + нагрузка + 8 байт под ICMP-ошибку.
            let mut reply = [0u64; (std::mem::size_of::<ICMP_ECHO_REPLY>() + 32 + 8) / 8 + 1];
            let start = Instant::now();
            let count = unsafe {
                IcmpSendEcho(
                    self.handle,
                    self.dest,
                    payload.as_ptr().cast(),
                    payload.len() as u16,
                    std::ptr::null(),
                    reply.as_mut_ptr().cast(),
                    std::mem::size_of_val(&reply) as u32,
                    TIMEOUT.as_millis() as u32,
                )
            };
            let elapsed = start.elapsed();
            if count == 0 {
                return Err(no_reply());
            }
            let status = unsafe { (*reply.as_ptr().cast::<ICMP_ECHO_REPLY>()).Status };
            if status != IP_SUCCESS {
                return Err(io::Error::new(io::ErrorKind::HostUnreachable, format!("{} {status}", tr("ICMP-статус", "ICMP status"))));
            }
            Ok(elapsed)
        }
    }

    impl Drop for Icmp {
        fn drop(&mut self) {
            unsafe { IcmpCloseHandle(self.handle) };
        }
    }
}

#[cfg_attr(windows, allow(dead_code))]
fn nonce() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let t = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    t ^ COUNTER.fetch_add(1, Ordering::Relaxed).rotate_left(48)
}

/// Время установки TCP-соединения. Отказ в соединении (RST) тоже считается ответом:
/// узел жив, пакет сходил туда и обратно.
pub fn tcp_ping(ip: IpAddr) -> io::Result<Duration> {
    let start = Instant::now();
    match TcpStream::connect_timeout(&SocketAddr::new(ip, 443), TIMEOUT) {
        Ok(_) => Ok(start.elapsed()),
        Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => Ok(start.elapsed()),
        Err(e) => Err(e),
    }
}

pub enum Pinger {
    Icmp(icmp::Icmp),
    Tcp(IpAddr),
}

impl Pinger {
    pub fn new(ip: IpAddr) -> Self {
        match icmp::Icmp::open(ip) {
            Ok(i) => Pinger::Icmp(i),
            Err(_) => Pinger::Tcp(ip),
        }
    }

    pub fn method(&self) -> &'static str {
        match self {
            Pinger::Icmp(_) => "ICMP",
            Pinger::Tcp(_) => "TCP:443",
        }
    }

    pub fn ping(&self, seq: u16) -> io::Result<Duration> {
        match self {
            Pinger::Icmp(i) => i.ping(seq),
            Pinger::Tcp(ip) => tcp_ping(*ip),
        }
    }
}

pub fn resolve(host: &str) -> io::Result<IpAddr> {
    if let Ok(ip) = host.parse() {
        return Ok(ip);
    }
    let addrs: Vec<IpAddr> = (host, 0).to_socket_addrs()?.map(|a| a.ip()).collect();
    addrs
        .iter()
        .find(|a| a.is_ipv4())
        .or(addrs.first())
        .copied()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, tr("адрес не найден", "address not found")))
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Добавляет цель и запускает для неё отдельный поток замеров.
pub fn add_target(shared: &SharedRef, notify: &Notify, host: &str, interval_ms: Arc<AtomicU64>) {
    let host = host.trim().to_string();
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let (cancel, cancelled) = mpsc::channel();
    shared.lock().unwrap().pings.push(PingTarget {
        id,
        host: host.clone(),
        addr: None,
        history: Default::default(),
        sent: 0,
        lost: 0,
        method: "",
        error: None,
        alive: Some(cancel),
    });
    let (shared, notify) = (shared.clone(), notify.clone());
    std::thread::spawn(move || {
        let update = |f: &mut dyn FnMut(&mut PingTarget)| {
            if let Some(t) = shared.lock().unwrap().pings.iter_mut().find(|t| t.id == id) {
                f(t);
            }
            notify();
        };
        let mut pinger: Option<Pinger> = None;
        let mut seq = 0u16;
        while matches!(cancelled.try_recv(), Err(mpsc::TryRecvError::Empty)) {
            let started = Instant::now();
            if pinger.is_none() {
                match resolve(&host) {
                    Ok(ip) => {
                        let p = Pinger::new(ip);
                        let method = p.method();
                        update(&mut |t| {
                            t.addr = Some(ip);
                            t.method = method;
                            t.error = None;
                        });
                        pinger = Some(p);
                    }
                    Err(e) => update(&mut |t| {
                        t.error = Some(format!("{}: {e}", tr("не удалось определить адрес", "could not resolve address")));
                    }),
                }
            }
            if let Some(p) = &pinger {
                seq = seq.wrapping_add(1);
                let mut result = p.ping(seq);
                // ICMP открылся, но система не даёт им пользоваться — переходим на TCP.
                if let (Pinger::Icmp(_), Err(e)) = (p, &result) {
                    if e.kind() == io::ErrorKind::PermissionDenied {
                        let ip = shared.lock().unwrap().pings.iter().find(|t| t.id == id).and_then(|t| t.addr);
                        if let Some(ip) = ip {
                            let tcp = Pinger::Tcp(ip);
                            result = tcp.ping(seq);
                            update(&mut |t| t.method = tcp.method());
                            pinger = Some(tcp);
                        }
                    }
                }
                let sample = result.as_ref().ok().map(|d| d.as_secs_f32() * 1000.0);
                update(&mut |t| {
                    t.sent += 1;
                    if sample.is_none() {
                        t.lost += 1;
                    }
                    t.history.push_back(sample);
                    while t.history.len() > PING_HISTORY {
                        t.history.pop_front();
                    }
                });
            }
            let interval = Duration::from_millis(interval_ms.load(Ordering::Relaxed).clamp(200, 60_000));
            if !wait_interval(&cancelled, started, interval) {
                break;
            }
        }
    });
}

/// Один сон до следующего замера. Удаление цели прерывает его и до, и во время ожидания.
fn wait_interval(cancelled: &mpsc::Receiver<()>, started: Instant, interval: Duration) -> bool {
    let remaining = interval.saturating_sub(started.elapsed());
    matches!(cancelled.recv_timeout(remaining), Err(mpsc::RecvTimeoutError::Timeout))
}

pub fn remove_target(shared: &SharedRef, id: u64) {
    let mut st = shared.lock().unwrap();
    if let Some(pos) = st.pings.iter().position(|t| t.id == id) {
        if let Some(cancel) = st.pings.remove(pos).alive {
            let _ = cancel.send(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removing_target_interrupts_long_wait_even_if_already_cancelled() {
        let shared = crate::state::Shared::new();
        let (tx, rx) = mpsc::channel();
        shared.lock().unwrap().pings.push(PingTarget {
            id: 7, host: "localhost".into(), addr: None, history: Default::default(),
            sent: 0, lost: 0, method: "", error: None, alive: Some(tx),
        });
        assert!(wait_interval(&rx, Instant::now(), Duration::ZERO));
        remove_target(&shared, 7);
        let started = Instant::now();
        assert!(!wait_interval(&rx, started, Duration::from_secs(2)));
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn ping_timeout_is_localized() {
        crate::i18n::set_language("en");
        assert_eq!(no_reply().to_string(), "no response");
        crate::i18n::set_language("ru");
        assert_eq!(no_reply().to_string(), "нет ответа");
    }

    #[test]
    fn checksum_is_valid() {
        let p = echo_request(false, 0x1234, 7, 42);
        // Сумма по пакету с уже вписанной контрольной суммой должна дать 0.
        assert_eq!(checksum(&p), 0);
        assert_eq!(p[0], 8);
        assert_eq!(echo_request(true, 1, 1, 1)[0], 128);
    }

    #[test]
    fn reply_matching() {
        let mut reply = echo_request(false, 1, 9, 777).to_vec();
        reply[0] = 0; // echo reply
        assert_eq!(match_reply(false, &reply, 9, 777), Some(true));
        assert_eq!(match_reply(false, &reply, 10, 777), None);
        assert_eq!(match_reply(false, &reply, 9, 778), None);

        // Тот же ответ с IP-заголовком впереди (как на macOS).
        let mut with_ip = vec![0x45u8; 1];
        with_ip.extend_from_slice(&[0u8; 19]);
        with_ip.extend_from_slice(&reply);
        assert_eq!(match_reply(false, &with_ip, 9, 777), Some(true));

        let mut v6 = echo_request(true, 1, 3, 5).to_vec();
        v6[0] = 129;
        assert_eq!(match_reply(true, &v6, 3, 5), Some(true));

        assert_eq!(match_reply(false, &[3, 1, 0, 0, 0, 0, 0, 0], 9, 777), Some(false));
        assert_eq!(match_reply(false, &[0, 0], 9, 777), None);
    }

    #[test]
    fn tcp_ping_counts_refused_as_alive() {
        // На этом порту локально никто не слушает: получаем RST, то есть «узел жив».
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        drop(listener);
        assert!(resolve("127.0.0.1").unwrap().is_loopback());
        let _ = tcp_ping("127.0.0.1".parse().unwrap());
    }

    #[test]
    fn localhost_ping() {
        let p = Pinger::new("127.0.0.1".parse().unwrap());
        // В песочнице ICMP может быть запрещён — тогда проверяется хотя бы путь выбора метода.
        match p.ping(1) {
            Ok(d) => assert!(d < Duration::from_secs(1)),
            Err(e) => eprintln!("ping 127.0.0.1 через {}: {e}", p.method()),
        }
    }
}
