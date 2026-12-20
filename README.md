# Matter

[Скачать Matter-Launcher.exe для Windows](https://github.com/lavr3n/Matter/releases/latest/download/Matter-Launcher.exe) · [Сайт](https://matter-rust.pages.dev)

Неофициальный клиент на Rust с симуляцией воды, лавы и слизи на GPU. В главном окне есть выбор мира и консоль. Профили «Макс FPS», «Баланс» и «Красота» находятся в настройках скорости.

![Вода](screens/water.webp)

| Лава | Слизь |
| --- | --- |
| ![Лава](screens/lava.webp) | ![Слизь](screens/slime.webp) |

## Запуск

1. Запусти свою Minecraft Java Edition 26.4.1 хотя бы один раз из официального лаунчера.
2. Сохрани EXE в папку с правом записи и открой его. При первом запуске Matter распакует клиент и импортирует ресурсы из локальной копии игры. Для нестандартного пути укажи HORIZON_MINECRAFT_DIR.
3. Выбери мир и нажми «Играть». Для отдельной папки данных задай абсолютный путь в MATTER_HOME.

Предварительный выпуск. Первый запуск на чистой системе не проверен. Сторонние шейдерпаки устанавливаются отдельно. Клиент, утилита импорта и вычисленные таблицы входят в файл. Файлы Mojang и сохранения игроков в него не входят.

## Сборка в PowerShell

Нужны Rust MSVC, инструменты сборки Visual Studio, Git и Python 3.11+. Подготовь ресурсы из своей игры по инструкции Horizon или используй архив таблиц facts.zip из этого выпуска в папке bundle.

~~~powershell
git clone https://github.com/horizon-rust/horizon.git horizon
git -C horizon checkout c2fa48c53ba54f2202b08cdba0fbcaf7ced29711
git -C horizon apply ../matter.patch
Copy-Item additions/crates horizon/ -Recurse -Force
$env:CARGO_TARGET_DIR = "$pwd/target"
Push-Location horizon
cargo build --profile fast -p horizon-game -p horizon-prepare
Pop-Location
python pack.py
if (!(Test-Path bundle/facts.zip)) {
  target/fast/horizon-prepare.exe pack-facts --resources horizon/.local/horizon-client/26.4.1 --out bundle/facts.zip
}
cargo build --release --manifest-path matter-launcher/Cargo.toml
Copy-Item target/release/matter-launcher.exe Matter-Launcher.exe
~~~

## Исходники и лицензии

Основа — [Horizon](https://github.com/horizon-rust/horizon/tree/c2fa48c53ba54f2202b08cdba0fbcaf7ced29711). Изменения рендера, мира и настроек находятся в matter.patch и additions. Расчёт жидкостей находится в matter-gpu, интерфейс и упаковка в matter-launcher и pack.py. Лицензия LGPL-3.0-or-later. См. LICENSE, LICENSES, THIRD_PARTY_NOTICES.md и matter-launcher/NOTICE.md.

Проект не связан с Mojang, Microsoft или разработчиками Horizon.
