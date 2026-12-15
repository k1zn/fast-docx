# fast-docx

Локальная Rust-утилита и навык Codex для отчётов в DOCX. Титульные листы, поля, шрифты и нумерацию задаёт утверждённый шаблон. Содержание можно вставлять из Markdown или заполнять из JSON.

## Установка

Выберите в [Releases](https://github.com/k1zn/fast-docx/releases) архив для вашей системы и архитектуры. Распакуйте папку `fast-docx` в `$CODEX_HOME/skills`, либо в `~/.codex/skills`, если переменная не задана. Команда доступна напрямую из `fast-docx/bin`. В Codex используйте `$fast-docx`.

| Система | Архитектуры | Архив |
| --- | --- | --- |
| Windows | x64, ARM64 | `.zip` |
| macOS | Intel, Apple Silicon | `.tar.gz` |
| Linux | x64, ARM64 (сборка на Ubuntu 22.04) | `.tar.gz` |

## Пример

```text
fast-docx create текст.md черновик.docx --template шаблон.docx --insert-body
fast-docx fill черновик.docx отчёт.docx --json поля.json
fast-docx inspect отчёт.docx --contains "Вывод"
fast-docx patch отчёт.docx отчёт-правка.docx --json правки.json
```

Примеры содержимого JSON и описание шаблонов приведены в [инструкции навыка](skill/fast-docx/references/usage.md). Для использования архива достаточно бинарника и файлов навыка. Свойства новых DOCX записываются напрямую в XML.

## Сборка

```text
cargo fmt --all -- --check
cargo clippy --locked --release --all-targets -- -D warnings
cargo test --locked --release
cargo build --locked --release
```

На теге `v*` GitHub Actions проверяет архивы навыка на шести нативных раннерах и публикует их вместе с `SHA256SUMS`.

## Замеры

`cargo run --manifest-path benchmarks/Cargo.toml --release --locked` сравнивает Rust-библиотеки на синтетических отчётах с таблицами. Он проверяет текст и размеры таблиц в каждом DOCX перед замером. `benchmarks/cli.py` дополнительно сравнивает нативный бинарник с прежней Python-версией и включает запуск процесса.
