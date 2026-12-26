# What leaves your computer · Что уходит в сеть

NetPulse has no account, analytics SDK or developer-operated backend. **It starts network checks as soon as you launch it.** Each destination sees the source IP of the connection, which can vary with VPN, proxy and routing. A geolocation lookup also contains the IP being looked up. HTTPS protects requests in transit, not from their destination. The NetPulse user agent includes the app version. Providers have their own logging, retention, usage and rate-limit policies; the MIT licence covers this code, not access to their services.

| Check | Destination and data | When |
| --- | --- | --- |
| Public IPv4 and IPv6 | HTTPS to `www.cloudflare.com/cdn-cgi/trace`, then `api64.ipify.org`, `icanhazip.com`, `ident.me` as fallbacks. Cloudflare may include a country and edge location in its response. | Startup, periodic check (default 60 s), manual refresh and reconnection. |
| Additional geolocation | HTTPS with the detected address in the URL to enabled sources: [ipwho.is](https://ipwhois.io/terms), [ipinfo.io](https://ipinfo.io/terms-of-service), [DB-IP](https://db-ip.com/api/free), [GeoJS](https://www.geojs.io/), [IP.SB](https://ip.sb/), [country.is](https://country.is/). Hosts: `ipwho.is`, `ipinfo.io`, `api.db-ip.com`, `get.geojs.io`, `api.ip.sb`, `api.country.is`. | Enabled by default. Initial lookup, new address, explicit refresh, reconnect or source changes. Turning off a source stops future lookups, not requests already sent. Cloudflare is part of the IP check, not an additional source. |
| Connectivity | TCP connect to port 443 of `1.1.1.1`, `8.8.8.8`, `77.88.8.8`, `9.9.9.9`, stopping on success. No HTTP payload. | Five seconds between rounds. Independent of the ping list. |
| Ping | ICMP echo or TCP connection to port 443. Default targets: `1.1.1.1`, `8.8.8.8`, `77.88.8.8`. Hostnames use system name resolution. | Default interval 1 s. Remove a target to stop monitoring it. |
| Update check | HTTPS to `api.github.com/repos/qqqflame/netpulse-desktop/releases`. Version comparison happens locally. Opening Releases uses your browser. | Only on request. No automatic download or installation. |

**Local storage.** Preferences including target names are plain JSON in `~/Library/Application Support/NetPulse/config.json` (macOS) or `%APPDATA%\NetPulse\config.json` (Windows). The app keeps ping samples and detected IPs in memory, not a history file. Copying an address places it on the system clipboard. OS notifications are optional and omit the IP itself. The OS may retain notification history.

Start at login is off on a fresh installation. Enabling it stores the executable path in `~/Library/LaunchAgents/app.netpulse.desktop.plist` on macOS or the `NetPulse` value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` on Windows. Disable it before moving or removing the app. Quit from the tray menu to stop checks; closing the panel does not quit.

## По-русски

**Сразу после запуска** NetPulse проверяет сеть. Собственного сервера, регистрации и аналитики нет. Список адресатов приведён в таблице выше. Сторонние сервисы видят IP соединения, а геобазы — ещё и проверяемый IP в адресе HTTPS-запроса. При VPN и раздельной маршрутизации эти адреса могут отличаться. В User-Agent указана версия приложения. У каждого сервиса свои условия, ограничения и правила хранения данных.

- Внешние IPv4 и IPv6 проверяются при запуске, по умолчанию раз в минуту, вручную и при восстановлении сети. Первым отвечает Cloudflare или используется резервный сервис.
- Дополнительные геобазы изначально включены. Источники опрашиваются при первом определении и смене адреса, переподключении, изменении выбора баз и принудительном обновлении. Их можно отключить по отдельности. Уже отправленные запросы отозвать нельзя. Cloudflare остаётся частью определения IP.
- Между проверками связи по TCP проходит пять секунд. Пинг заданных адресов выполняется отдельно по ICMP или TCP:443, по умолчанию раз в секунду. Имена узлов разрешаются через систему. Удаление всех целей пинга не отключает проверку связи.
- GitHub получает запрос только по кнопке проверки обновлений. Сравнение версий локальное, установка вручную.
- Настройки и список целей пинга хранятся в открытом JSON по путям выше. История замеров и определённые IP остаются в памяти. Скопированный IP попадает в системный буфер обмена. В уведомлениях IP не указывается, но сама ОС может сохранять уведомления.
- Автозапуск по умолчанию выключен. При включении путь приложения записывается в LaunchAgent или реестр текущего пользователя. Перед переносом или удалением программы отключите автозапуск. Для остановки проверок выберите «Выйти» в меню значка.
