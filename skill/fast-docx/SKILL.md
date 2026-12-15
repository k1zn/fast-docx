---
name: fast-docx
description: Quickly create or update Word DOCX reports, especially recurring academic and laboratory reports with an approved Word template, GOST or department formatting, and targeted text edits.
---

# Fast DOCX

Resolve the executable relative to this `SKILL.md`. Use `bin/fast-docx.exe` on Windows and `bin/fast-docx` on macOS and Linux. Use paths to the actual input and output files when calling it from another working directory. See [commands and examples](references/usage.md).

- Use `fill` to populate named fields in the body, tables, headers and footers of an approved DOCX template. For a new section with Markdown headings, tables, lists or figures, use `create --template … --insert-body` with a standalone `{{body}}` paragraph in the template.
- Use `inspect --contains` to locate existing content. Put related changes in one patch JSON array, using the IDs and exact old text from `inspect` on that input. Verify the resulting copy.
- Write commands replace em dashes (`—`) with en dashes (`–`) before saving. Pass `--no-normalize-dashes` only if the user explicitly asks to keep em dashes or disable the conversion.
- With `create --template` alone, the Markdown becomes the body of the new file and inherits the template's styles and page settings.
- Follow the supplied GOST designation and department guidelines. When a designation is missing, describe the result as based on the provided template. For submission layouts, check sections, captions, fields and pagination after content changes.

`create` and `fill` set author, dates and application properties in the DOCX package. `patch` preserves the input metadata.
