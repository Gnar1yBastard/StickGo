"""Draws the pictures of the GitHub page: banner, link preview, section titles and framed screenshots.

Run from the project folder with any Python that has PyQt6:
    QT_QPA_PLATFORM=offscreen python3 scripts/readme/make_art.py
The raw screenshots it frames come from make_shots.sh and live in scripts/readme/raw.
"""
from pathlib import Path

from PyQt6.QtCore import QPointF, QRectF, Qt
from PyQt6.QtGui import (QBrush, QColor, QFont, QFontMetricsF, QGuiApplication, QImage, QPainter,
                         QPainterPath, QPen, QRadialGradient)
from PyQt6.QtSvg import QSvgRenderer

app = QGuiApplication([])
ROOT = Path(__file__).resolve().parents[2]
DOCS = ROOT / "docs"
RAW = Path(__file__).resolve().parent / "raw"
ICON = ROOT / "assets" / "icon.svg"

BG = QColor("#0c0e0d")
GREEN = QColor("#41c06d")


def font(px, weight=QFont.Weight.Normal, family="SF Pro Display"):
    f = QFont(family)
    f.setPixelSize(int(px))
    f.setWeight(weight)
    f.setHintingPreference(QFont.HintingPreference.PreferNoHinting)
    return f


def canvas(w, h):
    img = QImage(w, h, QImage.Format.Format_ARGB32_Premultiplied)
    img.fill(Qt.GlobalColor.transparent)
    return img


def painter_for(img):
    p = QPainter(img)
    p.setRenderHint(QPainter.RenderHint.Antialiasing)
    p.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform)
    p.setRenderHint(QPainter.RenderHint.TextAntialiasing)
    return p


def alpha(color, a):
    c = QColor(color)
    c.setAlpha(a)
    return c


def sticker_path():
    """The logo's sticker: a disc with one corner peeled, in a 540x540 box around (0, 0)."""
    body, fold = QPainterPath(), QPainterPath()
    box = QRectF(-270, -270, 540, 540)
    # from the right end of the fold, round the top and left, to its lower end
    body.moveTo(266, 47)
    body.arcTo(box, -10, 290)
    body.closeSubpath()
    fold.moveTo(266, 47)
    fold.cubicTo(138, 36, 36, 138, 47, 266)
    return body, fold


def draw_sticker(p, cx, cy, size, angle, color, width, face=False):
    """The sticker outline, `size` wide, tilted by `angle` degrees."""
    body, fold = sticker_path()
    k = size / 540
    p.save()
    p.translate(cx, cy)
    p.rotate(angle)
    p.scale(k, k)
    p.setBrush(Qt.BrushStyle.NoBrush)
    p.setPen(QPen(color, width / k, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap, Qt.PenJoinStyle.RoundJoin))
    p.drawPath(body)
    p.drawPath(fold)
    if face:
        smile = QPainterPath(QPointF(-112, 28))
        smile.quadTo(-22, 128, 70, 28)
        p.drawPath(smile)
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(color)
        for x in (-98, 68):
            p.drawEllipse(QPointF(x, -88), 36, 36)
    p.restore()


def backdrop(p, w, h):
    """Near-black with a green glow on the left and a fainter one on the right."""
    p.fillRect(0, 0, w, h, BG)
    for cx, cy, r, a in ((w * 0.16, h * 0.42, max(w, h) * 0.55, 52), (w * 0.9, h * 0.8, max(w, h) * 0.55, 30)):
        g = QRadialGradient(QPointF(cx, cy), r)
        g.setColorAt(0, alpha(GREEN, a))
        g.setColorAt(1, alpha(GREEN, 0))
        p.fillRect(0, 0, w, h, g)


def round_corners(img, radius):
    out = canvas(img.width(), img.height())
    p = painter_for(out)
    path = QPainterPath()
    path.addRoundedRect(QRectF(0, 0, img.width(), img.height()), radius, radius)
    p.fillPath(path, QBrush(img))
    p.end()
    return out


TAGLINE = "Стикеры для Telegram из любой папки"
CHIPS = ["Видеостикеры", "Статичные стикеры", "Эмодзи"]


def banner(w, h, out, icon_px, title_px, radius=0, stacked=False):
    img = canvas(w, h)
    p = painter_for(img)
    backdrop(p, w, h)
    # a few faint stickers around the edges: position in fractions of the picture
    for fx, fy, size, angle in ((0.02, 0.1, 0.34, -18), (0.085, 0.93, 0.22, 16), (0.93, 0.16, 0.42, 14),
                                (0.985, 0.86, 0.3, -24), (0.81, 0.97, 0.16, 8)):
        draw_sticker(p, w * fx, h * fy, h * size, angle, alpha(GREEN, 34), h / 90, face=angle > 0)

    title_f, tag_f, chip_f = font(title_px, QFont.Weight.Bold), font(title_px * 0.27, QFont.Weight.Medium), font(title_px * 0.19, QFont.Weight.DemiBold)
    tm, gm, cm = QFontMetricsF(title_f), QFontMetricsF(tag_f), QFontMetricsF(chip_f)
    chip_h, chip_pad, chip_gap = title_px * 0.34, title_px * 0.17, title_px * 0.11
    chips_w = sum(cm.horizontalAdvance(t) + chip_pad * 2 for t in CHIPS) + chip_gap * (len(CHIPS) - 1)
    gap_icon = icon_px * 0.3
    text_w = max(tm.horizontalAdvance("StickGo"), gm.horizontalAdvance(TAGLINE), chips_w)
    gap1, gap2 = tm.descent() + title_px * 0.1, title_px * 0.17
    block_h = tm.capHeight() + gap1 + gm.ascent() + gm.descent() + gap2 + chip_h
    x0 = (w - (icon_px + gap_icon + text_w)) / 2

    # icon.svg has a margin of 100/1024 around its tile
    full = icon_px * 1024 / 824
    tile = QRectF(x0, h / 2 - icon_px / 2, icon_px, icon_px)
    QSvgRenderer(str(ICON)).render(p, QRectF(tile.center().x() - full / 2, tile.center().y() - full / 2, full, full))
    p.setBrush(Qt.BrushStyle.NoBrush)
    p.setPen(QPen(QColor(255, 255, 255, 26), max(1.0, icon_px / 170)))
    p.drawRoundedRect(tile, icon_px * 185 / 824, icon_px * 185 / 824)

    tx = x0 + icon_px + gap_icon
    top = h / 2 - block_h / 2
    p.setFont(title_f)
    p.setPen(QColor("#f5f7f5"))
    p.drawText(QPointF(tx - title_px * 0.03, top + tm.capHeight()), "StickGo")
    y = top + tm.capHeight() + gap1 + gm.ascent()
    p.setFont(tag_f)
    p.setPen(QColor("#b3bbb6"))
    p.drawText(QPointF(tx, y), TAGLINE)
    y += gm.descent() + gap2
    p.setFont(chip_f)
    x = tx
    for label in CHIPS:
        cw = cm.horizontalAdvance(label) + chip_pad * 2
        p.setPen(QPen(alpha(GREEN, 115), max(1.5, title_px / 90)))
        p.setBrush(alpha(GREEN, 34))
        p.drawRoundedRect(QRectF(x, y, cw, chip_h), chip_h / 2, chip_h / 2)
        p.setPen(GREEN.lighter(132))
        p.drawText(QRectF(x, y, cw, chip_h), Qt.AlignmentFlag.AlignCenter, label)
        x += cw + chip_gap
    p.end()
    if radius:
        img = round_corners(img, radius)
    img.save(str(out))
    print(out.relative_to(ROOT), w, h)


def section_title(text, name, small=False):
    """Section heading as a picture: GitHub puts a link icon on every real heading."""
    scale = 2
    px = (21 if small else 27) * scale
    f = font(px, QFont.Weight.Bold)
    fm = QFontMetricsF(f)
    mark = 0 if small else fm.capHeight() * 1.3
    gap = px * 0.42 if mark else 0
    h = int(fm.height() + 6 * scale)
    w = int(mark + gap + fm.horizontalAdvance(text) + 4 * scale)
    for theme, color in (("dark", "#f0f6fc"), ("light", "#1f2328")):
        img = canvas(w, h)
        p = painter_for(img)
        base = h / 2 + fm.capHeight() / 2
        if mark:
            # a little darker on white so the thin line keeps its contrast
            green = GREEN if theme == "dark" else QColor("#2a9d55")
            stroke = 2.6 * scale
            draw_sticker(p, mark / 2, base - fm.capHeight() / 2, mark - stroke, 0, green, stroke)
        p.setFont(f)
        p.setPen(QColor(color))
        p.drawText(QPointF(mark + gap, base), text)
        p.end()
        img.save(str(DOCS / "headers" / f"{name}-{theme}.png"))
    print("headers/", name, w, h)


def framed(name, title="StickGo"):
    """Screenshot in a macOS window with a soft shadow, on the banner's backdrop."""
    shot = QImage(str(RAW / f"{name}.png"))
    s = shot.width() / 760  # screenshots are 2x of a 760-point window
    bar = 30 * s
    pad_x, pad_y = 60 * s, 48 * s
    win_w, win_h = shot.width(), shot.height() + bar
    w, h = int(win_w + pad_x * 2), int(win_h + pad_y * 2)
    img = canvas(w, h)
    p = painter_for(img)
    backdrop(p, w, h)
    radius = 11 * s
    # shadow: a dark rounded rect drawn small and scaled up smooth reads as a blur
    k = 28
    shadow = canvas(w // k + 1, h // k + 1)
    sp = painter_for(shadow)
    sp.setPen(Qt.PenStyle.NoPen)
    sp.setBrush(QColor(0, 0, 0, 150))
    sp.drawRoundedRect(QRectF((pad_x + 6 * s) / k, (pad_y + 14 * s) / k, (win_w - 12 * s) / k, win_h / k), 1, 1)
    sp.end()
    p.drawImage(QRectF(0, 0, (w // k + 1) * k, (h // k + 1) * k), shadow)
    win = QPainterPath()
    win.addRoundedRect(QRectF(pad_x, pad_y, win_w, win_h), radius, radius)
    p.save()
    p.setClipPath(win)
    p.fillRect(QRectF(pad_x, pad_y, win_w, bar), QColor("#2a2a2e"))
    p.drawImage(QRectF(pad_x, pad_y + bar, shot.width(), shot.height()), shot)
    p.fillRect(QRectF(pad_x, pad_y + bar - s / 2, win_w, s / 2), QColor(0, 0, 0, 120))
    p.restore()
    p.setPen(QPen(QColor(255, 255, 255, 38), s / 2))
    p.setBrush(Qt.BrushStyle.NoBrush)
    p.drawPath(win)
    p.setPen(Qt.PenStyle.NoPen)
    for i, c in enumerate(("#ff5f57", "#febc2e", "#28c840")):
        p.setBrush(QColor(c))
        p.drawEllipse(QPointF(pad_x + (14 + i * 20) * s, pad_y + bar / 2), 6 * s, 6 * s)
    p.setFont(font(13 * s, QFont.Weight.DemiBold, "SF Pro Text"))
    p.setPen(QColor("#c9c9c9"))
    p.drawText(QRectF(pad_x, pad_y, win_w, bar), Qt.AlignmentFlag.AlignCenter, title)
    p.end()
    out = DOCS / "screenshots" / f"{name}.png"
    round_corners(img, 20 * s).save(str(out))
    print(out.relative_to(ROOT), w, h)


for folder in ("headers", "screenshots"):
    (DOCS / folder).mkdir(parents=True, exist_ok=True)
banner(1600, 560, DOCS / "banner.png", 270, 150, radius=36)
banner(1280, 640, DOCS / "social-preview.png", 220, 112)
for text, name in (("Что умеет", "features"), ("Как выглядит", "screens"), ("Установка", "install"),
                   ("Как загрузить в Telegram", "upload"), ("Лимиты Telegram", "limits"),
                   ("Сборка из исходников", "source"), ("Лицензия", "license")):
    section_title(text, name)
for text, name in (("macOS", "mac"), ("Windows", "windows")):
    section_title(text, name, small=True)
for name in ("empty", "ready", "done", "emoji"):
    framed(name)
