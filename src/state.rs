//! Общее состояние, которое фоновые потоки пишут, а интерфейс и трей читают.

use std::collections::VecDeque;
use std::net::IpAddr;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Колбэк «данные изменились, перерисуй».
pub type Notify = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Debug, PartialEq)]
pub enum Fetch<T> {
    Idle,
    Loading,
    Ok(T),
    Err(String),
}

impl<T> Fetch<T> {
    pub fn ok(&self) -> Option<&T> {
        match self {
            Fetch::Ok(v) => Some(v),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Geo {
    pub country_code: String,
    pub country: String,
    pub city: String,
    pub org: String,
}

pub struct GeoRow {
    pub source: &'static str,
    pub result: Fetch<Geo>,
}

/// Всё, что известно об одном семействе адресов (IPv4 или IPv6).
pub struct IpSide {
    pub addr: Fetch<IpAddr>,
    pub geo: Vec<GeoRow>,
    pub checked: Option<Instant>,
}

impl IpSide {
    fn new() -> Self {
        Self { addr: Fetch::Idle, geo: Vec::new(), checked: None }
    }

    /// Голосование баз: список (код страны, число баз), по убыванию.
    pub fn country_votes(&self) -> Vec<(String, usize)> {
        let mut votes: Vec<(String, usize)> = Vec::new();
        for row in &self.geo {
            if let Fetch::Ok(g) = &row.result {
                if g.country_code.is_empty() {
                    continue;
                }
                match votes.iter_mut().find(|(c, _)| *c == g.country_code) {
                    Some(v) => v.1 += 1,
                    None => votes.push((g.country_code.clone(), 1)),
                }
            }
        }
        votes.sort_by(|a, b| b.1.cmp(&a.1));
        votes
    }
}

pub const PING_HISTORY: usize = 120;

pub struct PingTarget {
    pub id: u64,
    pub host: String,
    pub addr: Option<IpAddr>,
    /// Последние замеры в мс; `None` — потеря пакета.
    pub history: VecDeque<Option<f32>>,
    pub sent: u64,
    pub lost: u64,
    pub method: &'static str,
    pub error: Option<String>,
    /// Канал отмены ожидания между замерами; у демонстрационной строки потока нет.
    pub alive: Option<Sender<()>>,
}

pub struct PingStats {
    pub avg: f32,
    pub min: f32,
    pub max: f32,
    pub jitter: f32,
}

impl PingTarget {
    pub fn stats(&self) -> Option<PingStats> {
        let ok: Vec<f32> = self.history.iter().filter_map(|v| *v).collect();
        if ok.is_empty() {
            return None;
        }
        let avg = ok.iter().sum::<f32>() / ok.len() as f32;
        let min = ok.iter().copied().fold(f32::INFINITY, f32::min);
        let max = ok.iter().copied().fold(0.0, f32::max);
        let jitter = if ok.len() > 1 {
            ok.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>() / (ok.len() - 1) as f32
        } else {
            0.0
        };
        Some(PingStats { avg, min, max, jitter })
    }

    pub fn loss_percent(&self) -> f32 {
        if self.sent == 0 { 0.0 } else { self.lost as f32 * 100.0 / self.sent as f32 }
    }
}

pub struct Shared {
    pub v4: IpSide,
    pub v6: IpSide,
    pub online: Option<bool>,
    pub pings: Vec<PingTarget>,
}

pub type SharedRef = Arc<Mutex<Shared>>;

impl Shared {
    pub fn new() -> SharedRef {
        Arc::new(Mutex::new(Shared {
            v4: IpSide::new(),
            v6: IpSide::new(),
            online: None,
            pings: Vec::new(),
        }))
    }

    pub fn side_mut(&mut self, v6: bool) -> &mut IpSide {
        if v6 { &mut self.v6 } else { &mut self.v4 }
    }
}
