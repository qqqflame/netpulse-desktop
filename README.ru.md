<div align="center">
  <img src="docs/images/banner.png" alt="NetPulse · IP / Geo / Ping" width="900">
  <p><a href="README.md">English</a> · <a href="README.ru.md">Русский</a></p>
  <a href="https://github.com/qqqflame/netpulse-desktop/releases/download/v0.3.0-beta.1/NetPulse-macos.zip"><img alt="Download macOS Universal ZIP" src="https://img.shields.io/badge/macOS-Universal-115946?style=for-the-badge&amp;logo=apple&amp;logoColor=white"></a>
  <a href="https://github.com/qqqflame/netpulse-desktop/releases/download/v0.3.0-beta.1/NetPulse-windows-x64.zip"><img alt="Download Windows x64 ZIP" src="https://img.shields.io/badge/Windows-x64-175592?style=for-the-badge"></a>
</div>

# NetPulse

Щёлкните по значку в строке меню macOS или трее Windows, чтобы узнать **внешние IPv4 и IPv6**, сверить страну по нескольким базам и посмотреть пинг. Можно быстро проверить, куда вышел VPN и до какого узла выросла задержка.

<p align="center">
  <img width="320" alt="NetPulse · IPv4, IPv6, ping" src="docs/images/main-ru.png">
  <img width="320" alt="NetPulse · Настройки" src="docs/images/settings-ru.png">
</p>

*Интерфейс программы с демонстрационными адресами в тёмной и светлой темах.*

## Установка беты

1. В [Releases](https://github.com/qqqflame/netpulse-desktop/releases) выберите ZIP для своей системы, а не архив исходников. Сверьте хеш с `SHA256SUMS`: на Mac — `shasum -a 256 NetPulse-macos.zip`, в PowerShell — `Get-FileHash .\NetPulse-windows-x64.zip`.
2. **macOS (Apple Silicon и Intel):** распакуйте архив, перенесите NetPulse.app в «Программы» и запустите. Подпись локальная, нотарификации Apple нет. **Windows x64:** распакуйте архив в постоянную папку и откройте `netpulse.exe`. Подписи издателя нет. Обе системы могут показать предупреждение или заблокировать запуск. Если сомневаетесь, соберите приложение из исходников.
3. Ищите значок, а не главное окно. Левый щелчок открывает панель, Esc закрывает. Правый щелчок — обновление и выход. Закрытие панели не останавливает фоновые проверки.

**Проверки сети начинаются при запуске.** Для определения IP и страны используются внешние сервисы. Каждую из шести дополнительных геобаз можно выключить в настройках. [Куда уходят запросы и где хранятся настройки](PRIVACY.md#по-русски).

## Как читать показатели

- **Страна.** Раскройте строку результата, чтобы увидеть, какие базы расходятся. Это оценка по IP, а не GPS и не гарантия того, что конкретный сайт определит ту же страну.
- **Пинг.** Добавьте IP или имя узла, наведите курсор для статистики. Если ICMP недоступен, используется подключение TCP к порту 443. Доступность сети проверяется отдельно по TCP. На оба показателя могут влиять сетевые фильтры.
- **Настройки.** Язык выбирается автоматически или вручную. Можно поменять тему и цвет акцента. Автозапуск и оповещения о смене IP, потере и восстановлении связи включаются по желанию. Обновления проверяются по кнопке, бета видит и предварительные выпуски. Перед переносом или удалением приложения отключите автозапуск.

## Сборка

Нужны актуальный стабильный Rust с Cargo и системные инструменты: Xcode Command Line Tools на Mac либо Visual Studio C++ Build Tools с Windows SDK на Windows.

```sh
cargo test --locked
cargo build --release --locked
```

Под Windows результат — `target/release/netpulse.exe`. На Mac запустите `./scripts/bundle-macos.sh` для своего процессора. Для универсальной сборки добавьте обе цели командой `rustup target add aarch64-apple-darwin x86_64-apple-darwin`, затем запустите `./scripts/bundle-macos.sh --universal`.

[История версий](CHANGELOG.md) · [Сообщить об ошибке](https://github.com/qqqflame/netpulse-desktop/issues/new/choose) · [MIT](LICENSE) · [Сторонние лицензии](THIRD_PARTY.txt)
