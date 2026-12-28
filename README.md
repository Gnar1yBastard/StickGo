<!-- Written by scripts/readme/make_readme.py: change the script, not this file. -->
<p align="center">
  <img src="docs/banner.png" alt="StickGo — стикеры для Telegram из любой папки">
</p>

<p align="center">
  <a href="https://github.com/Gnar1yBastard/StickGo/releases/latest"><img src="https://img.shields.io/github/v/release/Gnar1yBastard/StickGo?style=flat-square&label=%D0%B2%D0%B5%D1%80%D1%81%D0%B8%D1%8F&labelColor=21262d&color=3d444d" alt="версия"></a> <a href="https://github.com/Gnar1yBastard/StickGo/releases"><img src="https://img.shields.io/github/downloads/Gnar1yBastard/StickGo/total?style=flat-square&label=%D1%81%D0%BA%D0%B0%D1%87%D0%B8%D0%B2%D0%B0%D0%BD%D0%B8%D0%B9&labelColor=21262d&color=3d444d" alt="скачиваний"></a> <img src="https://img.shields.io/badge/%D1%81%D0%B8%D1%81%D1%82%D0%B5%D0%BC%D0%B0-macOS_12%2B_%C2%B7_Windows_10%2F11-3d444d?style=flat-square&labelColor=21262d" alt="macOS 12+ и Windows 10/11">
  <br>
  <img src="https://img.shields.io/badge/Rust-egui-3d444d?style=flat-square&labelColor=21262d&logo=rust&logoColor=white" alt="Rust и egui"> <img src="https://img.shields.io/badge/FFmpeg-%D0%B2%D0%BD%D1%83%D1%82%D1%80%D0%B8-3d444d?style=flat-square&labelColor=21262d&logo=ffmpeg&logoColor=white" alt="FFmpeg внутри">
</p>

<p align="center">
  <b>StickGo</b> делает из папки с картинками и видео<br>
  готовые стикеры и эмодзи для Telegram за считаные секунды.
</p>

<p align="center">
  <a href="https://github.com/Gnar1yBastard/StickGo/releases/latest"><img src="https://img.shields.io/badge/Скачать_для_Mac-41c06d?style=for-the-badge&logo=apple&logoColor=white" alt="Скачать для Mac"></a>
  &nbsp;
  <a href="https://github.com/Gnar1yBastard/StickGo/releases/latest"><img src="https://img.shields.io/badge/Скачать_для_Windows-2a8f55?style=for-the-badge&logo=data%3Aimage%2Fsvg%2Bxml%3Bbase64%2CPHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCIgZmlsbD0iI2ZmZiI%2BPHBhdGggZD0iTTIgNC41IDEwIDMuNHY3LjlIMnpNMTEgMy4zIDIyIDEuOHY5LjVIMTF6TTIgMTIuNGg4djcuOWwtOC0xLjF6TTExIDEyLjRoMTF2OS42bC0xMS0xLjV6Ii8%2BPC9zdmc%2B" alt="Скачать для Windows"></a>
</p>

<br>

<p align="center">
  <img src="docs/screenshots/done.png" alt="Окно StickGo: шесть видеостикеров готовы" width="760"><br>
  <sub>Готово: каждый файл уложился в лимиты Telegram</sub>
</p>

<br>

<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/headers/features-dark.png">
  <img src="docs/headers/features-light.png" alt="Что умеет" height="38">
</picture>
</p>

<table>
  <tr>
    <td width="33%" valign="top"><br>
      <b>📂&nbsp; Папка целиком</b><br>
      Перетащи папку или файлы в окно. Вложенные папки тоже просматриваются.<br><br>
    </td>
    <td width="33%" valign="top"><br>
      <b>🎬&nbsp; Видеостикеры</b><br>
      Видео и GIF превращаются в WEBM, который принимает Telegram.<br><br>
    </td>
    <td width="33%" valign="top"><br>
      <b>🖼️&nbsp; Статичные стикеры</b><br>
      PNG 512 px из картинок. Из видео берётся первый кадр. Прозрачность сохраняется.<br><br>
    </td>
  </tr>
  <tr>
    <td width="33%" valign="top"><br>
      <b>🙂&nbsp; Эмодзи</b><br>
      Квадрат 100×100. Неквадратную картинку можно вписать целиком или обрезать по центру.<br><br>
    </td>
    <td width="33%" valign="top"><br>
      <b>⚡&nbsp; Всё за тебя</b><br>
      Размер, длину, частоту кадров и вес программа подгоняет сама и проверяет каждый готовый файл.<br><br>
    </td>
    <td width="33%" valign="top"><br>
      <b>🔒&nbsp; Всё на твоём компьютере</b><br>
      Файлы никуда не отправляются. Исходники не меняются, готовое ничего не перезаписывает.<br><br>
    </td>
  </tr>
</table>

<br>

<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/headers/screens-dark.png">
  <img src="docs/headers/screens-light.png" alt="Как выглядит" height="38">
</picture>
</p>

<p align="center">
  <img src="docs/screenshots/empty.png" alt="Пустое окно StickGo с местом для перетаскивания" width="760"><br>
  <sub>Начало: перетащи папку в окно</sub>
</p>

<p align="center">
  <img src="docs/screenshots/ready.png" alt="Список файлов перед конвертацией с пометками об ускорении" width="760"><br>
  <sub>До конвертации видно, какие ролики ускорятся и насколько</sub>
</p>

<p align="center">
  <img src="docs/screenshots/emoji.png" alt="Режим эмодзи" width="760"><br>
  <sub>Эмодзи: вписать целиком или обрезать по центру</sub>
</p>

<br>

<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/headers/install-dark.png">
  <img src="docs/headers/install-light.png" alt="Установка" height="38">
</picture>
</p>

<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/headers/mac-dark.png">
  <img src="docs/headers/mac-light.png" alt="macOS" height="30">
</picture>
</p>

Mac на Apple Silicon (M1 и новее) с macOS 12 или новее.

1. Открой [последний релиз](https://github.com/Gnar1yBastard/StickGo/releases/latest) и скачай файл `.dmg`.
2. Открой его и перетащи StickGo в папку «Программы», прямо в том же окне.
3. При первом запуске macOS остановит программу: она не подписана в Apple. Закрой предупреждение, открой «Системные настройки → Конфиденциальность и безопасность» и внизу нажми «Всё равно открыть». Это нужно один раз. На macOS 12 этот раздел называется «Защита и безопасность».

<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/headers/windows-dark.png">
  <img src="docs/headers/windows-light.png" alt="Windows" height="30">
</picture>
</p>

64-битная Windows 10 или 11.

1. Открой [последний релиз](https://github.com/Gnar1yBastard/StickGo/releases/latest) и скачай файл `setup.exe`.
2. Запусти его. Если появится синее окно «Windows защитила компьютер», нажми «Подробнее» → «Выполнить в любом случае».

> **Больше ничего ставить не нужно.** ffmpeg уже внутри программы.

**Обновления**

С версии 1.0.1 StickGo обновляется сам: когда выходит новая версия, сверху окна появляется полоса с кнопкой «Обновить». Без нажатия ничего не скачивается и не ставится, а каждое обновление подписано ключом разработчика. Проверить вручную можно ссылкой «Проверить обновления» внизу окна.

**Версию 1.0.0 нужно один раз обновить вручную**: скачай новую из [релизов](https://github.com/Gnar1yBastard/StickGo/releases) и поставь поверх старой.

Чтобы узнать о новой версии, программа не чаще раза в день обращается к GitHub. Твои файлы и личные данные она никуда не отправляет; GitHub, как при любой загрузке, видит IP-адрес и номер версии программы.

<br>

<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/headers/upload-dark.png">
  <img src="docs/headers/upload-light.png" alt="Как загрузить в Telegram" height="38">
</picture>
</p>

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

<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/headers/limits-dark.png">
  <img src="docs/headers/limits-light.png" alt="Лимиты Telegram" height="38">
</picture>
</p>

| Что получается | Формат | Размер | Длина и кадры | Вес файла |
|---|---|---|---|---|
| Видеостикер | WEBM (VP9), без звука | большая сторона 512 px | до 3 с, до 30 кадров/с | до 256 КБ |
| Статичный стикер | PNG | большая сторона 512 px | | до 512 КБ\* |
| Видеоэмодзи | WEBM (VP9), без звука | 100×100 px | до 3 с, до 30 кадров/с | до 256 КБ |
| Эмодзи-картинка | PNG | 100×100 px | | до 512 КБ\* |

\* Для картинок Telegram лимит веса не называет, 512 КБ взяты с запасом. Остальное — по [правилам Telegram](https://core.telegram.org/stickers).

Как программа в них укладывается:

- **Ролик длиннее 3 секунд ускоряется целиком**, он не обрезается. Насколько, видно в списке ещё до конвертации.
- **Слишком тяжёлое видео** кодируется плотнее, а если этого мало, с меньшим числом кадров. Размер картинки не уменьшается.
- **Слишком тяжёлый PNG** получает меньше цветов.
- Если уложиться всё равно не вышло, в списке будет ошибка с причиной.

Читает PNG, JPG, GIF, APNG, WEBP, HEIC, BMP, TIFF, MP4, MOV, WEBM, MKV, AVI и другие форматы. Видео в кодеке AV1 на Mac читается только с чипом M3 и новее.

<br>

<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/headers/source-dark.png">
  <img src="docs/headers/source-light.png" alt="Сборка из исходников" height="38">
</picture>
</p>

На Mac с Apple Silicon нужны [Rust](https://rustup.rs) 1.96 или новее и инструменты командной строки Xcode (`xcode-select --install`).

```bash
scripts/build-ffmpeg.sh   # FFmpeg и libvpx из официальных исходников, один раз
scripts/build-app.sh      # dist/StickGo.app
scripts/build-dmg.sh      # dist/StickGo-<версия>.dmg, нужен dmgbuild
```

<br>

<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/headers/license-dark.png">
  <img src="docs/headers/license-light.png" alt="Лицензия" height="38">
</picture>
</p>

[GNU AGPL v3](LICENSE). Сторонние компоненты и их лицензии перечислены в [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

StickGo — независимая программа, она не связана с Telegram и не одобрена им.

<br>

<details>
<summary><b>English</b></summary>

<br>

**StickGo** turns a folder of images and videos into Telegram video stickers, static stickers or emoji. It fits size, length, frame rate and file weight by itself (512 px stickers, 100×100 emoji, VP9 WEBM up to 256 KB, PNG up to 512 KB) and checks every result. Clips longer than 3 seconds are sped up as a whole, never cut. Upload the files through [@Stickers](https://t.me/Stickers): StickGo does not do that for you. The interface is in Russian.

**macOS** (Apple Silicon, macOS 12+): from the [latest release](https://github.com/Gnar1yBastard/StickGo/releases/latest) download the file ending in `.dmg`, open it and drag StickGo to Applications. On first launch allow it in System Settings → Privacy & Security → Open Anyway (the app is not notarized).

**Windows** (10/11, 64-bit): from the [latest release](https://github.com/Gnar1yBastard/StickGo/releases/latest) download the file ending in `setup.exe` and run it (SmartScreen: More info → Run anyway).

**Updates.** From 1.0.1 on StickGo updates itself: a strip appears at the top of the window, and nothing is downloaded or installed until you press the button. Every update is signed with the developer's key. Version 1.0.0 has to be updated by hand once. To learn about new versions the app contacts GitHub at most once a day; it sends no files or personal data (GitHub sees your IP address and the app's version, as with any download).

Licensed under the GNU AGPL v3. Not affiliated with Telegram.

</details>
