#!/usr/bin/env python3
"""Writes and signs update.json, which tells installed copies of StickGo about a release.

  python3 scripts/make-update.py --init-key
      Once. Makes the signing key in ~/.stickgo-release/ and prints the line to put into
      crates/app/src/update/manifest.rs. Keep a copy of the key somewhere safe and never put it into
      the repository: without it no installed copy can be updated again.

  python3 scripts/make-update.py --mac dist/StickGo-1.0.1.dmg --win StickGo-1.0.1-setup.exe \\
                                 --notes "Что нового, по-русски"
      After both installers are built. Writes update.json and update.json.sig into dist/update/.
      Put all four files into the GitHub release tagged v1.0.1, and publish it only when all are there.

Needs Python 3.9+ and OpenSSL 3 or newer (`brew install openssl`; macOS's own LibreSSL cannot do
Ed25519 this way). No Python packages. $OPENSSL picks a particular binary.
"""
import argparse
import hashlib
import json
import os
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CODE = ROOT / "crates" / "app" / "src" / "update" / "manifest.rs"
REPO = "Gnar1yBastard/StickGo"
# Only for trying the script out with a throwaway key.
KEY_DIR = Path(os.environ.get("STICKGO_RELEASE_DIR") or Path.home() / ".stickgo-release")
KEY_FILE = KEY_DIR / "signing-key.pem"
# The app refuses anything larger.
INSTALLER_LIMIT = 500 * 1024 * 1024
NOTES_LIMIT = 300


def openssl_path():
    candidates = [os.environ.get("OPENSSL"), shutil.which("openssl"), "/opt/homebrew/opt/openssl@3/bin/openssl",
                  "/opt/homebrew/bin/openssl", "/usr/local/opt/openssl@3/bin/openssl"]
    for path in filter(None, candidates):
        try:
            version = subprocess.run([path, "version"], capture_output=True, text=True, check=True).stdout
        except (OSError, subprocess.CalledProcessError):
            continue
        found = re.match(r"OpenSSL (\d+)\.", version)
        if found and int(found.group(1)) >= 3:
            return path
    sys.exit("нужен OpenSSL 3 или новее: brew install openssl (или укажи путь в $OPENSSL)")


def openssl(*args):
    result = subprocess.run([openssl_path(), *map(str, args)], capture_output=True)
    if result.returncode != 0:
        sys.exit("openssl: " + result.stderr.decode("utf-8", "replace").strip())
    return result.stdout


def public_hex():
    # The last 32 bytes of the DER form are the key itself.
    return openssl("pkey", "-in", KEY_FILE, "-pubout", "-outform", "DER")[-32:].hex()


def code_key():
    found = re.search(r'^pub const PUBLIC_KEY: &str = "([0-9a-fA-F]*)";', CODE.read_text(encoding="utf-8"), re.M)
    if not found:
        sys.exit(f"в {CODE} нет строки PUBLIC_KEY")
    return found.group(1).lower()


def init_key():
    if KEY_FILE.exists():
        print("ключ уже есть, новый не делаю:", KEY_FILE)
    else:
        openssl_path()
        os.umask(0o077)
        KEY_DIR.mkdir(mode=0o700, parents=True, exist_ok=True)
        KEY_DIR.chmod(0o700)
        openssl("genpkey", "-algorithm", "ed25519", "-out", KEY_FILE)
        KEY_FILE.chmod(0o600)
        print("ключ создан:", KEY_FILE)
    print("\nвпиши в crates/app/src/update/manifest.rs:\n")
    print(f'pub const PUBLIC_KEY: &str = "{public_hex()}";')


def workspace_version():
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    found = re.search(r'^\[workspace\.package\][^\[]*?^version = "(\d+\.\d+\.\d+)"', text, re.M)
    if not found:
        sys.exit("не нашёл версию в Cargo.toml")
    return found.group(1)


def entry(path, name, version):
    path = Path(path)
    if not path.is_file():
        sys.exit(f"нет файла {path}")
    if path.name != name:
        sys.exit(f"ждал файл с именем {name}, а дали {path.name}")
    size = path.stat().st_size
    if not 0 < size <= INSTALLER_LIMIT:
        sys.exit(f"{name}: размер {size} байт, программа такой не примет")
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    url = f"https://github.com/{REPO}/releases/download/v{version}/{name}"
    return {"url": url, "sha256": digest.hexdigest(), "size": size}


def check_dmg(path, version, key):
    """The app inside must be this version and must know the key, or nobody could update from it."""
    if sys.platform != "darwin":
        print("внимание: не на Mac, содержимое .dmg не проверено")
        return
    with tempfile.TemporaryDirectory() as folder:
        mount = Path(folder) / "mount"
        mount.mkdir()
        subprocess.run(["/usr/bin/hdiutil", "attach", "-quiet", "-readonly", "-nobrowse", "-noautoopen",
                        "-mountpoint", str(mount), str(path)], check=True)
        try:
            app = mount / "StickGo.app"
            info = plistlib.loads((app / "Contents" / "Info.plist").read_bytes())
            inside = info.get("CFBundleShortVersionString")
            if inside != version:
                sys.exit(f"в {path.name} версия {inside}, а в Cargo.toml {version}: собери заново")
            if key.encode() not in (app / "Contents" / "MacOS" / "stickgo").read_bytes():
                sys.exit(f"программа в {path.name} собрана без открытого ключа: собери заново")
            subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict", str(app)], check=True)
        finally:
            subprocess.run(["/usr/bin/hdiutil", "detach", "-quiet", str(mount)], check=False)


def release(mac, win, notes, out):
    version = workspace_version()
    if not KEY_FILE.exists():
        sys.exit("нет ключа подписи: сначала --init-key")
    key = public_hex()
    if code_key() != key:
        sys.exit("PUBLIC_KEY в коде не от этого ключа: такую подпись программы не примут")
    notes = notes.strip()
    if not notes or len(notes) > NOTES_LIMIT:
        sys.exit(f"--notes: от 1 до {NOTES_LIMIT} знаков")
    platforms = {
        "macos-arm64": entry(mac, f"StickGo-{version}.dmg", version),
        "windows-x64": entry(win, f"StickGo-{version}-setup.exe", version),
    }
    check_dmg(Path(mac), version, key)
    manifest = {"app": "StickGo", "version": version, "notes": notes, "platforms": platforms}
    body = (json.dumps(manifest, ensure_ascii=False, indent=1) + "\n").encode("utf-8")

    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    (out / "update.json").write_bytes(body)
    with tempfile.TemporaryDirectory() as folder:
        signature = Path(folder) / "signature"
        openssl("pkeyutl", "-sign", "-rawin", "-inkey", KEY_FILE, "-in", out / "update.json", "-out", signature)
        openssl("pkeyutl", "-verify", "-rawin", "-inkey", KEY_FILE, "-in", out / "update.json",
                "-sigfile", signature)
        (out / "update.json.sig").write_text(signature.read_bytes().hex() + "\n", encoding="ascii")
    print(f"готово: {out / 'update.json'} и update.json.sig для версии {version}")
    print(f"в релиз v{version} на GitHub положи: {Path(mac).name}, {Path(win).name}, update.json, update.json.sig")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--init-key", action="store_true", help="make the signing key (once)")
    parser.add_argument("--mac", metavar="DMG", help="the finished StickGo-<version>.dmg")
    parser.add_argument("--win", metavar="EXE", help="the finished StickGo-<version>-setup.exe")
    parser.add_argument("--notes", default="", help="what is new, in Russian, one or two sentences")
    parser.add_argument("--out", default=str(ROOT / "dist" / "update"), help="default: dist/update")
    args = parser.parse_args()
    if args.init_key:
        init_key()
    elif args.mac and args.win:
        release(args.mac, args.win, args.notes, args.out)
    else:
        parser.error("нужны --init-key или --mac, --win и --notes")


if __name__ == "__main__":
    main()
