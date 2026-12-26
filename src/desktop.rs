//! Автозапуск текущего пользователя и уведомления об изменениях сети.

use std::net::IpAddr;

use crate::i18n::tr;

/// Только чтение. Не восстанавливаем автозапуск из настроек приложения.
pub fn autostart_enabled() -> bool {
    platform::enabled().unwrap_or(false)
}

/// Вызывать только по явному переключению пользователем.
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    platform::set(enabled).map_err(|e| e.to_string())
}

#[derive(Default)]
pub struct Alerts {
    online: Option<bool>,
    v4: Option<IpAddr>,
    v6: Option<IpAddr>,
}

/// Адреса остаются в самом приложении, даже если уведомления видны на экране блокировки.
#[derive(Debug, Default, PartialEq)]
struct Changes {
    network: Option<bool>,
    ip: bool,
}

impl Changes {
    fn message(&self) -> Option<&'static str> {
        Some(match (self.network, self.ip) {
            (None, false) => return None,
            (None, true) => tr("Внешний IP-адрес изменился", "Public IP address changed"),
            (Some(false), false) => tr("Нет подключения к интернету", "Internet connection lost"),
            (Some(true), false) => tr(
                "Подключение к интернету восстановлено",
                "Internet connection restored",
            ),
            (Some(false), true) => tr(
                "Нет интернета. Внешний IP-адрес изменился",
                "Internet connection lost. Public IP address changed",
            ),
            (Some(true), true) => tr(
                "Интернет снова доступен. Внешний IP-адрес изменился",
                "Internet connection restored. Public IP address changed",
            ),
        })
    }
}

impl Alerts {
    pub fn observe(
        &mut self,
        online: Option<bool>,
        v4: Option<IpAddr>,
        v6: Option<IpAddr>,
        notify_network: bool,
        notify_ip: bool,
    ) {
        let changes = self.changes(online, v4, v6, notify_network, notify_ip);
        if let Some(message) = changes.message() {
            let _ = std::thread::Builder::new()
                .name("netpulse-alert".into())
                .spawn(move || platform::notify(message));
        }
    }

    fn changes(
        &mut self,
        online: Option<bool>,
        v4: Option<IpAddr>,
        v6: Option<IpAddr>,
        notify_network: bool,
        notify_ip: bool,
    ) -> Changes {
        // Если замер не удался, сравниваем следующий результат с последним успешным.
        fn changed<T: PartialEq>(last: &mut Option<T>, now: Option<T>) -> bool {
            let Some(value) = now else { return false };
            let different = last.as_ref().is_some_and(|old| *old != value);
            *last = Some(value);
            different
        }
        // Запоминаем оба адреса и состояние сети даже при выключенных уведомлениях.
        let network = changed(&mut self.online, online);
        let v4 = changed(&mut self.v4, v4);
        let v6 = changed(&mut self.v6, v6);
        Changes {
            network: online.filter(|_| network && notify_network),
            ip: (v4 || v6) && notify_ip,
        }
    }
}

#[cfg(any(target_os = "macos", windows))]
fn conflict() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        tr(
            "Запись автозапуска принадлежит другой программе или копии NetPulse",
            "Autostart entry belongs to another application or copy of NetPulse",
        ),
    )
}

#[cfg(any(target_os = "macos", windows))]
fn executable() -> std::io::Result<String> {
    std::env::current_exe()?
        .into_os_string()
        .into_string()
        .map_err(|_| {
            std::io::Error::other(tr("Неверный путь приложения", "Invalid application path"))
        })
}

#[cfg(any(target_os = "macos", test))]
fn launch_agent(path: &str) -> std::io::Result<String> {
    if path
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}'))
    {
        return Err(std::io::Error::other(tr(
            "Неверный путь приложения",
            "Invalid application path",
        )));
    }
    let path = path
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
    <key>Label</key><string>app.netpulse.desktop</string>
    <key>ProgramArguments</key><array><string>{path}</string></array>
    <key>RunAtLoad</key><true/>
</dict>
</plist>
"#
    ))
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{conflict, executable, launch_agent, tr};
    use std::fs;
    use std::io::{self, Write};
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    fn entry() -> io::Result<(PathBuf, String)> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or_else(|| {
                io::Error::other(tr("Нет домашней папки", "Home directory unavailable"))
            })?;
        Ok((
            home.join("Library/LaunchAgents/app.netpulse.desktop.plist"),
            launch_agent(&executable()?)?,
        ))
    }

    fn registered(path: &Path, plist: &str) -> io::Result<bool> {
        let meta = match fs::symlink_metadata(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            result => result?,
        };
        if !meta.is_file()
            || meta.len() != plist.len() as u64
            || fs::read(path)? != plist.as_bytes()
        {
            return Err(conflict());
        }
        Ok(true)
    }

    pub(super) fn enabled() -> io::Result<bool> {
        let (path, plist) = entry()?;
        registered(&path, &plist)
    }

    pub(super) fn set(enabled: bool) -> io::Result<()> {
        let (path, plist) = entry()?;
        if registered(&path, &plist)? == enabled {
            return Ok(());
        }
        if !enabled {
            return fs::remove_file(path);
        }
        // RunAtLoad сработает при следующем входе; сейчас приложение уже запущено.
        fs::create_dir_all(path.parent().unwrap())?;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?;
        if let Err(e) = file.write_all(plist.as_bytes()) {
            let _ = fs::remove_file(path);
            return Err(e);
        }
        Ok(())
    }

    pub(super) fn notify(message: &str) {
        const SCRIPT: &str = r#"on run argv
            display notification (item 1 of argv) with title "NetPulse"
        end run"#;
        let _ = Command::new("/usr/bin/osascript")
            .args(["-e", SCRIPT, message])
            .output();
    }
}

#[cfg(any(windows, test))]
fn run_command(path: &str) -> std::io::Result<Vec<u16>> {
    // Run принимает командную строку до 260 символов, а не отдельный аргумент.
    let command: Vec<_> = format!("\"{path}\"\0").encode_utf16().collect();
    if path.contains(['"', '\0']) || command.len() > 261 {
        return Err(std::io::Error::other(tr(
            "Путь не подходит для автозапуска",
            "Invalid path for autostart",
        )));
    }
    Ok(command)
}

#[cfg(windows)]
mod platform {
    use super::{conflict, executable, run_command};
    use std::io;
    use std::mem::{size_of, size_of_val};
    use std::ptr::{null, null_mut};
    use windows_sys::core::PCWSTR;
    use windows_sys::w;
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER as HKCU, REG_SZ,
        RRF_RT_REG_SZ,
    };
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_STATE, NIIF_INFO, NIIF_RESPECT_QUIET_TIME,
        NIM_ADD, NIM_DELETE, NIM_MODIFY, NIS_HIDDEN, NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, LoadIconW, HWND_MESSAGE, IDI_INFORMATION,
    };

    const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
    const NAME: PCWSTR = w!("NetPulse");

    fn registered(command: &[u16]) -> io::Result<bool> {
        let mut data = [0u16; 261];
        let mut bytes = size_of_val(&data) as u32;
        // SAFETY: строки завершены нулём, bytes задаёт размер доступного буфера в байтах.
        let status = unsafe {
            RegGetValueW(
                HKCU,
                RUN,
                NAME,
                RRF_RT_REG_SZ,
                null_mut(),
                data.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        match status {
            ERROR_FILE_NOT_FOUND => Ok(false),
            ERROR_SUCCESS
                if bytes as usize == size_of_val(command) && data.starts_with(command) =>
            {
                Ok(true)
            }
            ERROR_SUCCESS => Err(conflict()),
            code => Err(io::Error::from_raw_os_error(code as i32)),
        }
    }

    pub(super) fn enabled() -> io::Result<bool> {
        registered(&run_command(&executable()?)?)
    }

    pub(super) fn set(enabled: bool) -> io::Result<()> {
        let command = run_command(&executable()?)?;
        if registered(&command)? == enabled {
            return Ok(());
        }
        // SAFETY: единственное значение HKCU, буфер UTF-16 жив до конца вызова и включает NUL.
        let code = unsafe {
            if enabled {
                RegSetKeyValueW(
                    HKCU,
                    RUN,
                    NAME,
                    REG_SZ,
                    command.as_ptr().cast(),
                    size_of_val(command.as_slice()) as u32,
                )
            } else {
                RegDeleteKeyValueW(HKCU, RUN, NAME)
            }
        };
        if code == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(code as i32))
        }
    }

    pub(super) fn notify(message: &str) {
        fn text<const N: usize>(s: &str) -> [u16; N] {
            let mut buf = [0; N];
            for (slot, unit) in buf[..N - 1].iter_mut().zip(s.encode_utf16()) {
                *slot = unit;
            }
            buf
        }
        // Уведомление Shell без консоли, PowerShell или регистрации COM-сервера.
        // Отдельное message-only окно живёт в фоновом потоке; его значок скрыт.
        // SAFETY: системный класс STATIC, разделяемая системная иконка, все структуры
        // живут до завершения вызовов. Окно удаляется в создавшем его потоке.
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                w!("STATIC"),
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                null(),
            );
            if hwnd.is_null() {
                return;
            }
            let mut icon = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_ICON | NIF_STATE,
                hIcon: LoadIconW(null_mut(), IDI_INFORMATION),
                dwState: NIS_HIDDEN,
                dwStateMask: NIS_HIDDEN,
                szInfoTitle: text("NetPulse"),
                szInfo: text(message),
                dwInfoFlags: NIIF_INFO | NIIF_RESPECT_QUIET_TIME,
                ..Default::default()
            };
            if Shell_NotifyIconW(NIM_ADD, &icon) != 0 {
                icon.uFlags = NIF_INFO;
                if Shell_NotifyIconW(NIM_MODIFY, &icon) != 0 {
                    std::thread::sleep(std::time::Duration::from_secs(10));
                }
                Shell_NotifyIconW(NIM_DELETE, &icon);
            }
            DestroyWindow(hwnd);
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use std::io;

    pub(super) fn enabled() -> io::Result<bool> {
        Ok(false)
    }
    pub(super) fn set(_: bool) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            super::tr("Автозапуск недоступен", "Autostart unavailable"),
        ))
    }
    pub(super) fn notify(_: &str) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_known_samples_are_silent_even_when_they_arrive_separately() {
        let mut a = Alerts::default();
        let ip = Some(IpAddr::from([192, 0, 2, 7]));
        let silent = Changes::default();
        assert_eq!(a.changes(None, None, None, true, true), silent);
        assert_eq!(a.changes(Some(false), None, None, true, true), silent);
        assert_eq!(a.changes(None, ip, None, true, true), silent);
        assert_eq!(a.changes(Some(false), ip, None, true, true), silent);
        assert_eq!(
            a.changes(Some(true), ip, None, true, true).network,
            Some(true)
        );
        assert_eq!(
            a.changes(Some(false), ip, None, true, true).network,
            Some(false)
        );
    }

    #[test]
    fn missing_addresses_do_not_erase_the_baseline_or_report_a_change() {
        let mut a = Alerts::default();
        let v4 = Some(IpAddr::from([192, 0, 2, 7]));
        let v6 = Some("2001:db8::1".parse().unwrap());
        let other = Some("2001:db8::2".parse().unwrap());
        assert!(!a.changes(None, v4, None, true, true).ip);
        assert!(!a.changes(None, None, v6, true, true).ip);
        assert!(!a.changes(None, v4, v6, true, true).ip);
        assert!(!a.changes(None, None, None, true, true).ip);
        assert!(a.changes(None, None, other, true, true).ip);
        assert!(!a.changes(None, v4, other, true, true).ip);
    }

    #[test]
    fn toggles_are_independent_and_do_not_replay_muted_events() {
        let mut a = Alerts::default();
        let one = Some(IpAddr::from([192, 0, 2, 1]));
        let two = Some(IpAddr::from([192, 0, 2, 2]));
        a.changes(Some(true), one, None, false, false);
        assert_eq!(
            a.changes(Some(false), two, None, true, false),
            Changes {
                network: Some(false),
                ip: false
            }
        );
        assert_eq!(
            a.changes(Some(true), one, None, false, true),
            Changes {
                network: None,
                ip: true
            }
        );
        assert_eq!(
            a.changes(Some(true), one, None, true, true),
            Changes::default()
        );
        let both = a.changes(Some(false), two, None, true, true);
        assert_eq!(
            both,
            Changes {
                network: Some(false),
                ip: true
            }
        );
        let text = both.message().unwrap();
        assert!(!text.contains("192.0.2"));
        assert!(Changes::default().message().is_none());
    }

    #[test]
    fn launch_agent_has_one_literal_argument() {
        let plist =
            launch_agent("/A & B/</string><string>/NetPulse.app/Contents/MacOS/netpulse").unwrap();
        assert!(plist.contains(
            "/A &amp; B/&lt;/string&gt;&lt;string&gt;/NetPulse.app/Contents/MacOS/netpulse"
        ));
        assert_eq!(plist.matches("<string>").count(), 2); // Label и один аргумент
        assert!(plist.contains("<key>RunAtLoad</key><true/>"));
        assert!(launch_agent("/bad\0path").is_err());
    }

    #[test]
    fn run_command_quotes_the_whole_executable_and_nothing_else() {
        let path = r"C:\Путь & Files\NetPulse.exe";
        let cmd = run_command(path).unwrap();
        assert_eq!(String::from_utf16(&cmd).unwrap(), format!("\"{path}\"\0"));
        assert!(run_command("bad\"path").is_err());
        assert!(run_command(&"a".repeat(260)).is_err());
    }
}
