"""Background of the StickGo .dmg window (660x420 points; Finder may cover the bottom ~60 with its path and status bars, so nothing lives there), at 1x and 2x.

The two PNGs are committed, so scripts/build-dmg.sh does not need this. Run it
only after changing the picture, with a Python that has PyQt6:

    QT_QPA_PLATFORM=offscreen python3 scripts/dmg/make_background.py
"""
from pathlib import Path
from PyQt6.QtCore import QPointF, QRectF, Qt
from PyQt6.QtGui import QBrush, QColor, QFont, QGuiApplication, QImage, QLinearGradient, QPainter, QPainterPath, QPen, QRadialGradient

app = QGuiApplication([])
HERE = Path(__file__).resolve().parent
W, H = 660, 420
APP_X, APPS_X, ICON_Y = 180, 480, 178  # icon centers, also used in dmg-settings.py
GREEN = QColor("#41c06d")  # the logo's green
DEEP, LIGHT = QColor("#1f9d6b"), QColor("#8ee6a8")


def font(px, weight):
    f = QFont("SF Pro Display")
    f.setPixelSize(int(px))
    f.setWeight(weight)
    return f


def pen(color):
    return QPen(color, 5, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap, Qt.PenJoinStyle.RoundJoin)


for scale, name in ((1, "background.png"), (2, "background@2x.png")):
    img = QImage(W * scale, H * scale, QImage.Format.Format_ARGB32_Premultiplied)
    p = QPainter(img)
    p.setRenderHint(QPainter.RenderHint.Antialiasing)
    p.scale(scale, scale)
    p.fillRect(0, 0, W, H, QColor("#111214"))
    for cx, cy, r, c, a in ((120, 230, 330, GREEN, 46), (560, 320, 360, DEEP, 42)):
        g = QRadialGradient(QPointF(cx, cy), r)
        col = QColor(c); col.setAlpha(a); g.setColorAt(0, col); col.setAlpha(0); g.setColorAt(1, col)
        p.fillRect(QRectF(0, 0, W, H), g)
    p.setPen(QColor("#f2f2f2"))
    p.setFont(font(30, QFont.Weight.Bold))
    p.drawText(QRectF(0, 38, W, 40), Qt.AlignmentFlag.AlignCenter, "StickGo")
    # arrow from the app to the folder, from the logo's green to a lighter one
    y = ICON_Y
    x0, x1 = APP_X + 86, APPS_X - 86
    lg = QLinearGradient(x0, y, x1, y); lg.setColorAt(0, GREEN); lg.setColorAt(1, LIGHT)
    line = pen(GREEN); line.setBrush(QBrush(lg))
    p.setPen(line)
    p.drawLine(QPointF(x0, y), QPointF(x1 - 4, y))
    head = QPainterPath(); head.moveTo(x1 - 16, y - 12); head.lineTo(x1, y); head.lineTo(x1 - 16, y + 12)
    p.setPen(pen(LIGHT))
    p.drawPath(head)
    p.setPen(QColor("#6f7479"))
    p.setFont(font(11, QFont.Weight.Normal))
    p.drawText(QRectF(0, 300, W, 18), Qt.AlignmentFlag.AlignCenter,
               "Первый запуск: «Системные настройки → Конфиденциальность и безопасность → Всё равно открыть»")
    p.end()
    img.save(str(HERE / name))
    print(name, img.width(), img.height())
