# fast-docx

Локальная Rust-утилита и навык для Codex и Claude Code. Титульные листы, поля, шрифты и нумерацию задаёт утверждённый шаблон DOCX. Содержание можно вставлять из Markdown или заполнять из JSON.

## Установка

Выберите в [Releases](https://github.com/k1zn/fast-docx/releases) архив под систему и архитектуру терминала агента. Распакуйте папку `fast-docx` целиком в каталог навыков нужного клиента. Для обоих клиентов подходит один архив.

| Клиент | Для проекта | Для пользователя | Вызов |
| --- | --- | --- | --- |
| Codex | `.agents/skills/` | `~/.agents/skills/` | `$fast-docx` |
| Claude Code | `.claude/skills/` | `~/.claude/skills/` | `/fast-docx` |

В Windows `~` означает домашнюю папку пользователя. После распаковки откройте новую сессию в нужном проекте. Навык запускает бинарник из `fast-docx/bin`. [Навыки Codex](https://learn.chatgpt.com/docs/build-skills#where-codex-loads-local-skills) · [Навыки Claude Code](https://code.claude.com/docs/en/skills#where-skills-live)

| Система | Архитектуры | Архив |
| --- | --- | --- |
| Windows | x64, ARM64 | `.zip` |
| macOS | Intel, Apple Silicon | `.tar.gz` |
| Linux | x64, ARM64 (сборка на Ubuntu 22.04) | `.tar.gz` |

## Сценарии работы

Новый раздел с полями титульника. Если шаблон уже содержит весь нужный текст, достаточно `fill`.

```text
fast-docx create текст.md черновик.docx --template шаблон.docx --insert-body
fast-docx fill черновик.docx отчёт.docx --json поля.json
```

Правка существующего отчёта. `inspect` выдаёт абзацы в JSON Lines, а `patch` принимает массив правок с ID абзаца и ожидаемым старым текстом.

```text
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

`cargo run --manifest-path benchmarks/Cargo.toml --release --locked` сравнивает Rust-библиотеки на синтетических отчётах с таблицами. Он проверяет текст и размеры таблиц в каждом DOCX перед замером. Те же замеры можно запустить через **Benchmark DOCX libraries** в GitHub Actions. `benchmarks/cli.py` дополнительно сравнивает нативный бинарник с прежней Python-версией и включает запуск процесса.

[Результаты замеров](benchmarks/RESULTS.md).
