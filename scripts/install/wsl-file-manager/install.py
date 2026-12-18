#!/usr/bin/python3
"""Install the Explorer bridge for the current WSL user."""
import argparse
import os
from pathlib import Path
import shlex
import shutil
import tempfile

DEFAULTS = ("inode/directory", "x-scheme-handler/http", "x-scheme-handler/https",
            "text/html", "application/xhtml+xml")


def desktop_entry(viewer):
    # Older xdg-utils split Exec at whitespace without parsing quotes.
    command = str(viewer)
    if shlex.quote(command) != command or "%" in command:
        command = "wslview"
    return f"""[Desktop Entry]
Name=WSLView
Type=Application
Exec={command} %u
Terminal=false
NoDisplay=true
Categories=Network;WebBrowser;
MimeType={";".join(DEFAULTS)};x-scheme-handler/about;x-scheme-handler/unknown;text/xml;
""".encode()


def mime_defaults(path):
    from gi.repository import GLib

    settings = GLib.KeyFile.new()
    if path.exists():
        settings.load_from_file(str(path), GLib.KeyFileFlags.KEEP_COMMENTS |
                                GLib.KeyFileFlags.KEEP_TRANSLATIONS)
    for mime in DEFAULTS:
        settings.set_string("Default Applications", mime, "wslview.desktop")
    return settings.to_data()[0].encode()


def install(path, data, mode):
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as tmp:
        try:
            tmp.write(data)
            tmp.close()
            os.chmod(tmp.name, mode)
            os.replace(tmp.name, path)
        finally:
            Path(tmp.name).unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--force", action="store_true", help="back up and replace differing files")
    args = parser.parse_args()
    if os.getuid() == 0:
        parser.error("Run as the intended WSL user without sudo.")
    if not shutil.which("wslpath") or not os.access("/mnt/c/Windows/explorer.exe", os.X_OK):
        parser.error("WSL with wslpath and /mnt/c/Windows/explorer.exe is required.")
    try:
        import dbus.service
        from dbus.mainloop.glib import DBusGMainLoop
        from gi.repository import GLib
    except ImportError:
        parser.error("Use /usr/bin/python3 with python3-dbus and python3-gi installed.")

    home = Path.home()
    data = Path(os.environ.get("XDG_DATA_HOME") or home / ".local/share")
    config = Path(os.environ.get("XDG_CONFIG_HOME") or home / ".config")
    if not all(p.is_absolute() for p in (home, data, config)):
        parser.error("HOME, XDG_DATA_HOME and XDG_CONFIG_HOME must be absolute paths.")
    src = Path(__file__).resolve().parent
    bin_dir = home / ".local/bin"
    service = data / "dbus-1/services/org.freedesktop.FileManager1.service"
    command = shlex.quote(str(bin_dir / "wsl-file-manager"))
    entry = f"[D-BUS Service]\nName=org.freedesktop.FileManager1\nExec={command}\n"
    files = [(bin_dir / name, (src / name).read_bytes(), 0o755)
             for name in ("wslview", "wsl-file-manager")]
    files.append((service, entry.encode(), 0o644))
    viewer = bin_dir / "wslview"
    files.append((data / "applications/wslview.desktop", desktop_entry(viewer), 0o644))
    mime = config / "mimeapps.list"
    if mime.is_symlink() or (mime.exists() and not mime.is_file()):
        parser.error(f"Refusing to replace non-regular file {mime}")
    try:
        files.append((mime, mime_defaults(mime), mime.stat().st_mode & 0o777 if mime.exists() else 0o644))
    except GLib.Error as error:
        parser.error(f"Cannot read {mime}: {error}")

    backups = []
    for path, content, mode in files:
        if path.is_symlink() or (path.exists() and not path.is_file()):
            parser.error(f"Refusing to replace non-regular file {path}")
        if path.exists() and path.read_bytes() != content:
            if path != mime and not args.force:
                parser.error(f"{path} differs. Review it before using --force.")
            backup = path.with_name(path.name + ".bak")
            if backup.exists() or backup.is_symlink():
                parser.error(f"Backup already exists at {backup}")
            backups.append((path, backup))

    for path, backup in backups:
        shutil.copy2(path, backup)
        print("Backed up", backup)
    for path, content, mode in files:
        if path.exists() and path.read_bytes() == content and path.stat().st_mode & 0o777 == mode:
            print("Unchanged", path)
        else:
            install(path, content, mode)
            print("Installed", path)


if __name__ == "__main__":
    main()
