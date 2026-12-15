# fast-docx commands

Use the bundled executable in place of `fast-docx`. In PowerShell, invoke a path variable with `& $docx`. Use UTF-8 for Markdown and JSON. Keep document content, field names and filenames in the requested language.

## Fill a template

Use placeholders such as `{{topic}}` in the body, tables, headers or footers. Supply every field as a single-line string. Each occurrence inherits the formatting of its first run.

```json
{"topic":"Sensor signal processing","variant":"21"}
```

```text
fast-docx fill template.docx report.docx --json fields.json
```

## Insert Markdown

Place `{{body}}` in a paragraph by itself where the new section belongs. Use the template's named styles for headings, body text and tables. With `--template` alone, Markdown supplies the whole body and inherits the template's styles and page settings.

```text
fast-docx create text.md draft.docx --template template.docx --insert-body
fast-docx fill draft.docx report.docx --json fields.json
```

For `![Diagram](figure.png)`, pass `--images images.json` containing `{"figure.png":"images/figure.png"}`. Image paths are relative to the JSON file. Check captions, numbering, pagination and fields against the supplied formatting rules. Word fields may need refreshing after edits.

## Find and patch text

```text
fast-docx inspect report.docx --contains "Input data"
fast-docx patch report.docx revised.docx --json edits.json
```

```json
[{"id":"p17","old":"Input data","new":"Input parameters"}]
```

`inspect` returns up to 50 nonempty body paragraphs as JSON Lines. Search is case-insensitive. Use `--limit 0` for all matches. Copy the ID and exact old text from `inspect`. Each `old` must match once in its paragraph and may span plain text runs. Use another editing method for ranges crossing hyperlinks, fields or drawings.

`create`, `fill` and `patch` replace `—` (U+2014) with `–` (U+2013) throughout the output, including tables, text boxes, headers, footers, footnotes, endnotes and comments. Pass `--no-normalize-dashes` only if the user explicitly asks to keep em dashes or disable the conversion. Match the original text exactly in patch JSON.

Write commands require a new output path. `create` and `fill` set the current user and timestamps, revision `1`, edit time `0`, and `Microsoft® Word LTSC` version `16.0000` in the DOCX metadata. Editing commands preserve metadata.
