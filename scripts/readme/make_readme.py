"""Writes README.md. Run from the project folder: python3 scripts/readme/make_readme.py"""
import base64
from pathlib import Path
from urllib.parse import quote

ROOT = Path(__file__).resolve().parents[2]
REPO = "Gnar1yBastard/StickGo"
R = f"https://github.com/{REPO}"
LATEST = f"{R}/releases/latest"
LABEL, VALUE = "21262d", "3d444d"
WINDOWS_LOGO = "data:image/svg+xml;base64," + base64.b64encode(
    b'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#fff">'
    b'<path d="M2 4.5 10 3.4v7.9H2zM11 3.3 22 1.8v9.5H11zM2 12.4h8v7.9l-8-1.1zM11 12.4h11v9.6l-11-1.5z"/></svg>').decode()


def shield(path, **params):
    query = "&".join(f"{k}={quote(str(v), safe='')}" for k, v in params.items())
    return f"https://img.shields.io/{path}?{query}"


def badge(label, value, logo=None):
    text = lambda t: quote(t.replace("-", "--").replace("_", "__").replace(" ", "_"), safe="")
    extra = {"logo": logo, "logoColor": "white"} if logo else {}
    return shield(f"badge/{text(label)}-{text(value)}-{VALUE}", style="flat-square", labelColor=LABEL, **extra)


def live(path, label):
    return shield(path, style="flat-square", label=label, labelColor=LABEL, color=VALUE)


def img(src, alt, **attrs):
    extra = "".join(f' {k}="{v}"' for k, v in attrs.items())
    return f'<img src="{src}" alt="{alt}"{extra}>'


def title(name, alt, small=False):
    h = 30 if small else 38
    return (f'<p>\n<picture>\n  <source media="(prefers-color-scheme: dark)" srcset="docs/headers/{name}-dark.png">\n'
            f'  {img(f"docs/headers/{name}-light.png", alt, height=h)}\n</picture>\n</p>')


def card(emoji, name, text):
    # GitHub zeroes paragraph margins in tables, so blank lines make the padding above and below
    return (f'    <td width="33%" valign="top"><br>\n      <b>{emoji}&nbsp; {name}</b><br>\n'
            f'      {text}<br><br>\n    </td>')


def shot(name, alt, caption):
    return f'<p align="center">\n  {img(f"docs/screenshots/{name}.png", alt, width=760)}<br>\n  <sub>{caption}</sub>\n</p>'


info = " ".join([
    f'<a href="{LATEST}">{img(live(f"github/v/release/{REPO}", "версия"), "версия")}</a>',
    f'<a href="{R}/releases">{img(live(f"github/downloads/{REPO}/total", "скачиваний"), "скачиваний")}</a>',
    img(badge("система", "macOS 12+ · Windows 10/11"), "macOS 12+ и Windows 10/11"),
])
made_with = " ".join([
    img(badge("Rust", "egui", "rust"), "Rust и egui"),
    img(badge("FFmpeg", "внутри", "ffmpeg"), "FFmpeg внутри"),
])
mac_btn = shield("badge/Скачать_для_Mac-41c06d", style="for-the-badge", logo="apple", logoColor="white")
win_btn = shield("badge/Скачать_для_Windows-2a8f55", style="for-the-badge", logo=WINDOWS_LOGO)

cards = [
    ("📂", "Папка целиком", "Перетащи папку или файлы в окно. Вложенные папки тоже просматриваются."),
    ("🎬", "Видеостикеры", "Видео и GIF превращаются в WEBM, который принимает Telegram."),
    ("🖼️", "Статичные стикеры", "PNG 512 px из картинок. Из видео берётся первый кадр. Прозрачность сохраняется."),
    ("🙂", "Эмодзи", "Квадрат 100×100. Неквадратную картинку можно вписать целиком или обрезать по центру."),
    ("⚡", "Всё за тебя", "Размер, длину, частоту кадров и вес программа подгоняет сама и проверяет каждый готовый файл."),
    ("🔒", "Всё на твоём компьютере", "Файлы никуда не отправляются. Исходники не меняются, готовое ничего не перезаписывает."),
]
rows = "\n".join("  <tr>\n" + "\n".join(card(*c) for c in cards[i:i + 3]) + "\n  </tr>" for i in (0, 3))

text = f'''<!-- Written by scripts/readme/make_readme.py: change the script, not this file. -->
<p align="center">
  {img("docs/banner.png", "StickGo — стикеры для Telegram из любой папки")}
</p>

<p align="center">
  {info}
  <br>
  {made_with}
</p>

<p align="center">
  <b>StickGo</b> делает из папки с картинками и видео<br>
  готовые стикеры и эмодзи для Telegram за считаные секунды.
</p>

<p align="center">
  <a href="{LATEST}">{img(mac_btn, "Скачать для Mac")}</a>
  &nbsp;
  <a href="{LATEST}">{img(win_btn, "Скачать для Windows")}</a>
</p>

<br>

{shot("done", "Окно StickGo: шесть видеостикеров готовы", "Готово: каждый файл уложился в лимиты Telegram")}

<br>

{title("features", "Что умеет")}

<table>
{rows}
</table>

<br>

{title("screens", "Как выглядит")}

{shot("empty", "Пустое окно StickGo с местом для перетаскивания", "Начало: перетащи папку в окно")}

{shot("ready", "Список файлов перед конвертацией с пометками об ускорении", "До конвертации видно, какие ролики ускорятся и насколько")}

{shot("emoji", "Режим эмодзи", "Эмодзи: вписать целиком или обрезать по центру")}

<br>

{title("install", "Установка")}

{title("mac", "macOS", small=True)}

Mac на Apple Silicon (M1 и новее) с macOS 12 или новее.

1. Открой [последний релиз]({LATEST}) и скачай файл `.dmg`.
2. Открой его и перетащи StickGo в папку «Программы», прямо в том же окне.
3. При первом запуске macOS остановит программу: она не подписана в Apple. Закрой предупреждение, открой «Системные настройки → Конфиденциальность и безопасность» и внизу нажми «Всё равно открыть». Это нужно один раз. На macOS 12 этот раздел называется «Защита и безопасность».

{title("windows", "Windows", small=True)}

64-битная Windows 10 или 11.

1. Открой [последний релиз]({LATEST}) и скачай файл `setup.exe`.
2. Запусти его. Если появится синее окно «Windows защитила компьютер», нажми «Подробнее» → «Выполнить в любом случае».

> **Больше ничего ставить не нужно.** ffmpeg уже внутри программы.

**Обновления**

С версии 1.0.1 StickGo обновляется сам: когда выходит новая версия, сверху окна появляется полоса с кнопкой «Обновить». Без нажатия ничего не скачивается и не ставится, а каждое обновление подписано ключом разработчика. Проверить вручную можно ссылкой «Проверить обновления» внизу окна.

**Версию 1.0.0 нужно один раз обновить вручную**: скачай новую из [релизов]({R}/releases) и поставь поверх старой.

Чтобы узнать о новой версии, программа не чаще раза в день обращается к GitHub. Твои файлы и личные данные она никуда не отправляет; GitHub, как при любой загрузке, видит IP-адрес и номер версии программы.

<br>

{title("upload", "Как загрузить в Telegram")}

StickGo готовит файлы, а в Telegram их загружаешь ты, через официального бота [@Stickers](https://t.me/Stickers).

1. В StickGo выбери режим, добавь папку и нажми «Сделать стикеры». Потом «Открыть папку».
2. Напиши боту [@Stickers](https://t.me/Stickers) команду:

   | Что делаешь | Команда |
   |---|---|
   | Новый набор видеостикеров | `/newvideo` |
   | Новый набор статичных стикеров | `/newpack` |
   | Новый набор эмодзи | `/newemojipack` |
   | Добавить в готовый набор | `/addsticker` |

3. Придумай название, если бот попросит.
4. Отправляй стикеры по одному **как файл**, не как фото и не как видео: перетащи в чат и отключи сжатие. После каждого бот попросит эмодзи, которое ему подходит.
5. Когда всё загружено, отправь `/publish` и придумай короткий адрес набора. Бот пришлёт ссылку.

Свои эмодзи в сообщениях могут использовать владельцы Telegram Premium.

<br>

{title("limits", "Лимиты Telegram")}

| Что получается | Формат | Размер | Длина и кадры | Вес файла |
|---|---|---|---|---|
| Видеостикер | WEBM (VP9), без звука | большая сторона 512 px | до 3 с, до 30 кадров/с | до 256 КБ |
| Статичный стикер | PNG | большая сторона 512 px | | до 512 КБ\\* |
| Видеоэмодзи | WEBM (VP9), без звука | 100×100 px | до 3 с, до 30 кадров/с | до 256 КБ |
| Эмодзи-картинка | PNG | 100×100 px | | до 512 КБ\\* |

\\* Для картинок Telegram лимит веса не называет, 512 КБ взяты с запасом. Остальное — по [правилам Telegram](https://core.telegram.org/stickers).

Как программа в них укладывается:

- **Ролик длиннее 3 секунд ускоряется целиком**, он не обрезается. Насколько, видно в списке ещё до конвертации.
- **Слишком тяжёлое видео** кодируется плотнее, а если этого мало, с меньшим числом кадров. Размер картинки не уменьшается.
- **Слишком тяжёлый PNG** получает меньше цветов.
- Если уложиться всё равно не вышло, в списке будет ошибка с причиной.

Читает PNG, JPG, GIF, APNG, WEBP, HEIC, BMP, TIFF, MP4, MOV, WEBM, MKV, AVI и другие форматы. Видео в кодеке AV1 на Mac читается только с чипом M3 и новее.

<br>

{title("source", "Сборка из исходников")}

На Mac с Apple Silicon нужны [Rust](https://rustup.rs) 1.96 или новее и инструменты командной строки Xcode (`xcode-select --install`).

```bash
scripts/build-ffmpeg.sh   # FFmpeg и libvpx из официальных исходников, один раз
scripts/build-app.sh      # dist/StickGo.app
scripts/build-dmg.sh      # dist/StickGo-<версия>.dmg, нужен dmgbuild
```

<br>

{title("license", "Лицензия")}

[GNU AGPL v3](LICENSE). Сторонние компоненты и их лицензии перечислены в [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

StickGo — независимая программа, она не связана с Telegram и не одобрена им.

<br>

<details>
<summary><b>English</b></summary>

<br>

**StickGo** turns a folder of images and videos into Telegram video stickers, static stickers or emoji. It fits size, length, frame rate and file weight by itself (512 px stickers, 100×100 emoji, VP9 WEBM up to 256 KB, PNG up to 512 KB) and checks every result. Clips longer than 3 seconds are sped up as a whole, never cut. Upload the files through [@Stickers](https://t.me/Stickers): StickGo does not do that for you. The interface is in Russian.

**macOS** (Apple Silicon, macOS 12+): from the [latest release]({LATEST}) download the file ending in `.dmg`, open it and drag StickGo to Applications. On first launch allow it in System Settings → Privacy & Security → Open Anyway (the app is not notarized).

**Windows** (10/11, 64-bit): from the [latest release]({LATEST}) download the file ending in `setup.exe` and run it (SmartScreen: More info → Run anyway).

**Updates.** From 1.0.1 on StickGo updates itself: a strip appears at the top of the window, and nothing is downloaded or installed until you press the button. Every update is signed with the developer's key. Version 1.0.0 has to be updated by hand once. To learn about new versions the app contacts GitHub at most once a day; it sends no files or personal data (GitHub sees your IP address and the app's version, as with any download).

Licensed under the GNU AGPL v3. Not affiliated with Telegram.

</details>
'''
(ROOT / "README.md").write_text(text, encoding="utf-8")
print("README.md", len(text.splitlines()), "lines")
