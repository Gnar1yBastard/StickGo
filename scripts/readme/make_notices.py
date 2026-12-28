"""Writes THIRD-PARTY-NOTICES.md from the crates that are really linked into the app.

Run from the project folder: python3 scripts/readme/make_notices.py
Needs cargo and vendor/ffmpeg/licenses (scripts/build-ffmpeg.sh). Cargo may
fetch the sources of crates for the other platform.
"""
import json
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
VENDOR = ROOT / "vendor" / "ffmpeg" / "licenses"
TARGETS = {"aarch64-apple-darwin": "macOS", "x86_64-pc-windows-msvc": "Windows"}
ROOT_CRATE = "sticker-app"

# Licences that can be combined with a program under the GNU AGPL v3.
COMPATIBLE = {"MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "0BSD", "BSL-1.0",
              "Unlicense", "Unicode-3.0", "Unicode-DFS-2016", "CC0-1.0", "MPL-2.0"}
# Font licences: the fonts are data next to the code, not part of the program.
FONT_LICENCES = {"OFL-1.1", "Ubuntu-font-1.0"}

MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""


def linked_crates():
    """(name, version) -> (package, platforms), following normal dependencies only."""
    found = {}
    for target, platform in TARGETS.items():
        meta = json.loads(subprocess.check_output(
            ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target], cwd=ROOT))
        packages = {p["id"]: p for p in meta["packages"]}
        nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
        todo = [i for i, p in packages.items() if p["name"] == ROOT_CRATE]
        seen = set()
        while todo:
            ident = todo.pop()
            # A procedural macro runs inside the compiler and is not part of the program.
            if ident in seen or any("proc-macro" in t["kind"] for t in packages[ident]["targets"]):
                continue
            seen.add(ident)
            todo += [d["pkg"] for d in nodes[ident]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
        for ident in seen:
            package = packages[ident]
            if package["source"]:
                found.setdefault((package["name"], package["version"]), (package, []))[1].append(platform)
    return dict(sorted(found.items()))


def spdx(package):
    return (package["license"] or "").replace("/", " OR ")


def conflicts(expression):
    """True if no choice offered by the expression can go with the AGPL."""
    words = re.findall(r"\(|\)|[^\s()]+", expression)

    def either():
        ok = both()
        while words and words[0] == "OR":
            words.pop(0)
            other = both()
            ok = ok or other
        return ok

    def both():
        ok = one()
        while words and words[0] == "AND":
            words.pop(0)
            other = one()
            ok = ok and other
        return ok

    def one():
        word = words.pop(0)
        if word == "(":
            ok = either()
            words.pop(0)
            return ok
        if words and words[0] == "WITH":
            del words[:2]
        return word in COMPATIBLE or word in FONT_LICENCES

    return not words or not either()


def licence_files(package):
    folder = Path(package["manifest_path"]).parent
    names = re.compile(r"(?i)^(licen[cs]e|copying|copyright|notice|unlicense)")
    return sorted(p for p in folder.iterdir() if p.is_file() and names.match(p.name))


def authors(package):
    names = [re.sub(r"\s*<[^>]*>", "", a) for a in package["authors"]]
    return ", ".join(names) or f'the {package["name"]} developers'


def collect_texts(crates):
    """Licence texts, each once, with the crates it belongs to."""
    texts, apache, missing = {}, [None, []], []

    def add(text, crate):
        key = " ".join(text.split())
        # One copy of the Apache licence is enough: its copies differ only in the appendix.
        if "Apache License" in key[:200] and "TERMS AND CONDITIONS FOR USE" in key:
            if apache[0] is None or len(text) > len(apache[0]):
                apache[0] = text
            if crate not in apache[1]:
                apache[1].append(crate)
            return
        entry = texts.setdefault(key, [text, []])
        if crate not in entry[1]:
            entry[1].append(crate)

    for (name, version), (package, _) in crates.items():
        files = licence_files(package)
        for file in files:
            text = file.read_text(encoding="utf-8", errors="replace").strip()
            # Offered as an alternative to a permissive licence (self_cell): the permissive one is used.
            if "GNU GENERAL PUBLIC LICENSE" in text[:200] and "Apache-2.0 OR" in spdx(package):
                apache[1].append(f"{name} {version}")
                continue
            add(text, f"{name} {version}")
        if not files:
            missing.append((f"{name} {version}", package))
    boost = next((t for t, _ in texts.values() if t.startswith("Boost Software License")), None)
    for crate, package in missing:
        choices = spdx(package)
        if "MIT" in choices:
            add(f"MIT License\n\nCopyright (c) {authors(package)}\n\n{MIT}", crate)
        elif "Apache-2.0" in choices and apache[0]:
            apache[1].append(crate)
        elif choices == "BSL-1.0" and boost:
            add(boost, crate)
        else:
            raise SystemExit(f"no licence text for {crate} ({choices}): add it to make_notices.py")
    out = [(apache[0], sorted(apache[1]))] if apache[0] else []
    return [(t, sorted(set(c))) for t, c in out] + sorted(((t, c) for t, c in texts.values()), key=lambda e: e[1][0])


def fenced(text):
    fence = "````" if "```" in text else "```"
    return f"{fence}text\n{text}\n{fence}"


def details(summary, text):
    return f"<details>\n<summary>{summary}</summary>\n\n{fenced(text)}\n\n</details>\n"


def main():
    crates = linked_crates()
    bad = [f"{n} {v}: {spdx(p) or 'no licence field'}" for (n, v), (p, _) in crates.items() if conflicts(spdx(p))]
    fonts_dir = next(Path(p["manifest_path"]).parent / "fonts"
                     for (n, _), (p, _) in crates.items() if n == "epaint_default_fonts")

    def source(package):
        return f'https://crates.io/crates/{package["name"]}/{package["version"]}'

    rows = "\n".join(
        f'| {n} | {v} | {spdx(p)} | {", ".join(sorted(on, reverse=True))} | [crates.io]({source(p)})'
        + (f' · [репозиторий]({p["repository"]})' if p["repository"] else "") + " |"
        for (n, v), (p, on) in crates.items())

    def vendor(*parts):
        return (VENDOR.joinpath(*parts)).read_text(encoding="utf-8").strip()

    def font(name):
        return (fonts_dir / name).read_text(encoding="utf-8").strip()

    sources = vendor("SOURCES.txt")
    ffmpeg_version = re.search(r"^FFmpeg ([\d.]+):", sources, re.M).group(1)
    vpx_version = re.search(r"^libvpx ([\d.]+):", sources, re.M).group(1)
    configure = sources.split("configuration:", 1)[1].split("Exiting", 1)[0]
    configure = "\n".join(line.strip() for line in configure.strip().splitlines())

    out = [f"""# Сторонние компоненты StickGo / Third-party components

<!-- Written by scripts/readme/make_notices.py: change the script, not this file. -->

StickGo распространяется под лицензией GNU AGPL v3 (файл `LICENSE`). Вместе с программой идут перечисленные ниже компоненты, каждый под своей лицензией.

StickGo is licensed under the GNU AGPL v3 (see `LICENSE`). It ships with the components below, each under its own license.

## FFmpeg

StickGo запускает `ffmpeg` и `ffprobe` как отдельные программы. Их можно заменить своей сборкой.
StickGo runs `ffmpeg` and `ffprobe` as separate programs, which can be replaced with another build.

| Компонент | Версия | Лицензия | Исходный код |
|---|---|---|---|
| FFmpeg для macOS (своя сборка) | {ffmpeg_version} | LGPL-2.1-or-later | https://ffmpeg.org/releases/ffmpeg-{ffmpeg_version}.tar.xz |
| libvpx (внутри FFmpeg для macOS) | {vpx_version} | BSD-3-Clause и патентная лицензия | https://github.com/webmproject/libvpx/archive/refs/tags/v{vpx_version}.tar.gz |
| FFmpeg для Windows (сборка BtbN, вариант LGPL) | 9.1 | LGPL-3.0-or-later | https://github.com/BtbN/FFmpeg-Builds · https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz |

Сборка для macOS сделана из неизменённых исходников скриптом `scripts/build-ffmpeg.sh`, без `--enable-gpl` и `--enable-nonfree`:
The macOS build is made from unmodified sources by `scripts/build-ffmpeg.sh`, LGPL only:

{fenced(configure)}

Сборка для Windows берётся у [BtbN/FFmpeg-Builds](https://github.com/BtbN/FFmpeg-Builds) без изменений; список библиотек внутри неё и скрипты сборки лежат там же.
The Windows build is BtbN's, unchanged; the libraries inside it and its build scripts are listed there.

""",
           details("FFmpeg: LICENSE.md", vendor("ffmpeg", "LICENSE.md")),
           details("FFmpeg: GNU LGPL 2.1", vendor("ffmpeg", "COPYING.LGPLv2.1")),
           details("libvpx: LICENSE", vendor("libvpx", "LICENSE")),
           details("libvpx: PATENTS", vendor("libvpx", "PATENTS")),
           details("libvpx: AUTHORS", vendor("libvpx", "AUTHORS")),
           """
## Шрифты / Fonts

Встроены в программу вместе с библиотекой интерфейса egui (crate `epaint_default_fonts`). Embedded with the egui user interface library.

| Шрифт | Лицензия | Источник |
|---|---|---|
| Ubuntu Light | Ubuntu Font Licence 1.0 | https://design.ubuntu.com/font |
| Hack | MIT и Bitstream Vera License | https://github.com/source-foundry/Hack |
| Noto Emoji | SIL Open Font License 1.1 | https://github.com/googlefonts/noto-emoji |
| emoji-icon-font (и его часть egui-icons) | MIT | https://github.com/jslegers/emoji-icon-font |
""",
           details("Ubuntu Font Licence 1.0", font("UFL.txt")),
           details("Hack", font("Hack-Regular.txt")),
           details("Noto Emoji: SIL Open Font License 1.1", font("OFL.txt")),
           details("emoji-icon-font: MIT", font("emoji-icon-font-mit-license.txt")),
           f"""
## Библиотеки Rust / Rust crates

Всего {len(crates)}. Это то, что попадает в программу на macOS (arm64) и Windows (x64); инструменты сборки и тестов сюда не входят. Где лицензий несколько на выбор (`OR`), используется любая совместимая с AGPL v3.
Everything linked into the macOS arm64 and Windows x64 programs, without build and test tools. The program also contains the Rust standard library (MIT OR Apache-2.0, https://github.com/rust-lang/rust).

| Crate | Версия | Лицензия | Где | Исходный код |
|---|---|---|---|---|
{rows}

## Тексты лицензий библиотек / Crate license texts
"""]
    for text, names in collect_texts(crates):
        first = next((line.strip(" #=") for line in text.splitlines() if line.strip(" #=")), "License")
        label = "Apache License 2.0" if "Apache License" in text[:300] else first[:70]
        label = label.replace("<", "&lt;")
        out.append(details(f"{label}: {', '.join(names)}", text))

    (ROOT / "THIRD-PARTY-NOTICES.md").write_text("\n".join(out), encoding="utf-8")
    size = (ROOT / "THIRD-PARTY-NOTICES.md").stat().st_size
    print(f"THIRD-PARTY-NOTICES.md: {len(crates)} crates, {size // 1024} KB")
    print("conflicts with AGPL v3:", "\n  ".join(bad) if bad else "none found")


if __name__ == "__main__":
    main()
