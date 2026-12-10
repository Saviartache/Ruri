# Ruri

Нативная строка поиска и запуска команд для macOS, Windows и Linux. Интерфейс работает на Iced и Tiny Skia. Поисковые источники запускаются в отдельных процессах. В комплект входит поиск локальных файлов и папок по имени и метаданным.

## Установка и первый запуск

Распакуйте архив своей платформы в отдельную доверенную папку. В Windows сохраните структуру архива.

```text
ruri.exe
plugins/
└── ruri-files.dll
```

Для установки дополнительного DLL-плагина поместите его в `plugins/`, перезапустите Ruri и включите расширение в настройках. Каждая DLL работает в отдельном процессе.

В macOS откройте `Ruri.app`. Ссылки `ruri` и `ruri-files` рядом с приложением сохраняют запуск из терминала.

В Linux оставьте `ruri`, `ruri-files` и `manifest.json` вместе. Для значка в меню приложений добавьте каталог с программой в `PATH`, поместите `ruri.desktop` в `~/.local/share/applications/`, а `ruri.svg` в `~/.local/share/icons/hicolor/scalable/apps/`. Для Linux необходимы графический сеанс X11 или Wayland и системные библиотеки оконного окружения. Поддержка трея зависит от панели рабочего стола.

1. Выполните `./ruri --settings` или `.\ruri.exe --settings`.
2. В разделе **Plugins → Files** укажите существующие папки в **Folders to index**, по одному абсолютному пути на строку. Изначально список пуст. В **Exclude** можно указать, например, `node_modules` и `*.zip` на отдельных строках.
3. Нажмите **Save settings**. Сканирование идёт в фоне. Попробуйте `отчёт`, `file ext:pdf отчёт` или `file type:folder projects`. Команда **Rebuild File Index** запускает повторную сверку.

**Alt+Space** показывает или скрывает окно. В Wayland назначьте `ruri --toggle` в настройках композитора. Стрелки выбирают результат, Enter выполняет первое действие, Escape возвращает назад или скрывает окно. Перетаскивайте окно за синюю птицу.

| Действие | Windows и Linux | macOS |
| --- | --- | --- |
| Действия над результатом | Ctrl+K | Cmd+K |
| Настройки | Ctrl+, | Cmd+, |
| Сохранить настройки | Ctrl+S | Cmd+S |
| Выбрать переключатель настроек | Ctrl+↑ / ↓ | Cmd+↑ / ↓ |
| Изменить его значение | Ctrl+← / → | Cmd+← / → |
| Отправить форму | Ctrl+Enter | Cmd+Enter |
| Скопировать ячейку | Ctrl+C | Cmd+C |

Tab и Shift+Tab перемещают фокус между полями. В форме используйте стрелки влево и вправо для выбора значения. Page Down запрашивает следующую страницу таблицы или списка.

Команды `ruri`, `--show`, `--toggle`, `--hide`, `--settings`, `--background` и `--quit` управляют одним экземпляром в сеансе. Для автозапуска добавьте `ruri --background` в настройки входа ОС. Версию выводит `ruri --version`.

## Сборка из исходников

Установите rustup и системный инструментарий C/C++ для сборки встроенного SQLite. Rust Stable закреплён в `rust-toolchain.toml`. Пакеты Linux для CI указаны в [workflow](.github/workflows/ci.yml).

Для локального запуска выполните `./scripts/run.sh` или `./scripts/run.sh --settings`. Скрипт собирает Ruri и Files в режиме release для текущей ОС и передаёт все аргументы приложению. В Windows используйте Git Bash. При ручной сборке через Cargo скопируйте `target/release/ruri_files.dll` в `target/release/plugins/ruri-files.dll`. Пример Hello устанавливается отдельно. Загружайте только доверенные расширения — каждый процесс работает с правами вашего пользователя.

### Архив для macOS и Linux

Выполните `mkdir -p dist` и `bash scripts/package-unix.sh dist/Ruri.tar.gz` с установленным `jq`. На macOS сборка также создаёт `dist/Ruri-icons.zip` с иконками Ōruri для всех платформ и двумя вариантами значка трея. Исходники — [цветная птица](assets/icon.svg) и [силуэт для трея](assets/tray.svg).

### ZIP для Windows x64

Для кросс-сборки установите MinGW-w64 с `x86_64-w64-mingw32-gcc`, UPX, `zip` и `unzip`. Добавьте целевую платформу Rust и запустите сборку из корня проекта.

```sh
rustup target add x86_64-pc-windows-gnu
./scripts/build.sh
```

Скрипт собирает Windows GNU x64, сжимает копию `ruri.exe` через `upx --best --lzma`, проверяет её командой `upx -t` и сохраняет проверенный архив в `dist/Ruri-<версия>-Windows-x64.zip`. DLL содержит собственный манифест и сжимается только при создании ZIP.

## Документация

[Файловый поиск](docs/FILES.md) · [Платформы и Wayland](docs/PLATFORM_SUPPORT.md) · [Разработка плагинов](docs/PLUGIN_DEVELOPMENT.md) · [Протокол](docs/PROTOCOL.md) · [Архитектура](docs/ARCHITECTURE.md) · [Безопасность](docs/SECURITY.md) · [Измерения](docs/PERFORMANCE.md)
