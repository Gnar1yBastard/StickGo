# dmgbuild settings for StickGo. Used by scripts/build-dmg.sh:
#   dmgbuild -s scripts/dmg/dmg-settings.py -D app=<StickGo.app> \
#       -D background=<background.png> "StickGo" <out.dmg>
import os.path

application = defines.get("app", "dist/StickGo.app")  # noqa: F821 (dmgbuild provides `defines`)
appname = os.path.basename(application)

format = "UDZO"
filesystem = "HFS+"
files = [application]
symlinks = {"Applications": "/Applications"}
icon_locations = {appname: (180, 178), "Applications": (480, 178)}  # same centers as make_background.py
# dmgbuild adds background@2x.png for Retina
background = defines.get("background", "scripts/dmg/background.png")  # noqa: F821
window_rect = ((200, 140), (660, 452))  # 420 of background under the title bar
default_view = "icon-view"
show_status_bar = False
show_tab_view = False
show_toolbar = False
show_pathbar = False
show_sidebar = False
icon_size = 112
text_size = 13
arrange_by = None
hide_extension = [appname]
