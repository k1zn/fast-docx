"""Compare a release executable with the original Python CLI end to end."""

import argparse
import json
import os
from pathlib import Path
from statistics import median
import subprocess
from tempfile import TemporaryDirectory
from time import perf_counter


def command_time(command, work, output):
    samples = []
    for sample in range(6):
        if output:
            output.unlink(missing_ok=True)
        start = perf_counter()
        subprocess.run(command, cwd=work, stdout=subprocess.DEVNULL, check=True)
        if sample:
            samples.append((perf_counter() - start) * 1000)
    return median(samples)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('native', type=Path)
    parser.add_argument('original', type=Path)
    args = parser.parse_args()
    native = [str(args.native.resolve())]
    original = ['uv', 'run', '--python', '3.13', '--script', str(args.original.resolve())]

    os.environ['PYTHONUTF8'] = '1'
    with TemporaryDirectory() as work:
        work = Path(work)
        template_source = work / 'template.md'
        template_source.write_text('Тема {{тема}}, вариант {{вариант}}.\n\n' * 80, encoding='utf-8')
        template = work / 'template.docx'
        subprocess.run([*native, 'create', str(template_source), str(template)], check=True)
        fields = work / 'fields.json'
        fields.write_text(json.dumps({'тема': 'Сигнал', 'вариант': '21'}, ensure_ascii=False), encoding='utf-8')
        filled = work / 'filled.docx'
        print('Template with 160 fields', flush=True)
        for label, command in [('Rust', native), ('Python', original)]:
            elapsed = command_time([*command, 'fill', str(template), str(filled), '--json', str(fields)], work, filled)
            print(f'  {label:<6} fill {elapsed:8.1f} ms', flush=True)

        for paragraphs, rows in [(30, 25), (100, 600)]:
            prose = '\n\n'.join(f'Абзац {index}. Обработка сигнала датчика.' for index in range(paragraphs))
            table = '\n'.join(f'| {index} | Сигнал | {index * 3} | мВ | Измерено |' for index in range(rows))
            source = work / 'report.md'
            source.write_text(f'# Отчёт\n\n{prose}\n\n| A | B | C | D | E |\n| --- | --- | --- | --- | --- |\n{table}\n', encoding='utf-8')
            output = work / 'report.docx'
            print(f'{paragraphs} paragraphs, table {rows}x5', flush=True)
            for label, command in [('Rust', native), ('Python', original)]:
                create = command_time([*command, 'create', str(source), str(output)], work, output)
                inspect = command_time([*command, 'inspect', str(output), '--limit', '0'], work, None)
                print(f'  {label:<6} create {create:8.1f} ms  inspect {inspect:8.1f} ms', flush=True)


if __name__ == '__main__':
    main()
