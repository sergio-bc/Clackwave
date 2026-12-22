#!/usr/bin/env python3
"""Builds the Linux distribution artifacts from a staged bundle directory:

  * Clackwave-<ver>-linux-x64.tar.gz  - portable bundle (binary, install.sh, uninstall.sh,
                                        desktop template, icon, docs, licences, portable.flag)
  * Clackwave-<ver>-linux-x64.deb     - Debian package (ar: debian-binary, control.tar.gz,
                                        data.tar.gz) assembled in pure Python

Both archives are deterministic: entries are sorted and carry fixed metadata and timestamps
(2026-12-19 00:00:00 UTC), gzip headers use mtime 0, and text files are normalised to LF.
"""
import argparse
import calendar
import gzip
import hashlib
import io
import os
import stat
import sys
import tarfile

FIXED_TIME = calendar.timegm((2026, 12, 19, 0, 0, 0, 0, 0, 0))
TEXT_EXTS = {".sh", ".txt", ".md", ".template", ".flag", ".desktop", ".ini"}
TEXT_NAMES = {"clackwave.desktop", "portable.flag", "LICENSE", "copyright", "install.sh", "uninstall.sh"}


def read_normalized(path: str) -> bytes:
    data = open(path, "rb").read()
    name = os.path.basename(path)
    ext = os.path.splitext(name)[1].lower()
    if ext in TEXT_EXTS or name in TEXT_NAMES:
        data = data.replace(b"\r\n", b"\n").replace(b"\r", b"\n")
    return data


def tar_bytes(entries, fmt=tarfile.GNU_FORMAT) -> bytes:
    """entries: list of (arcname, mode, bytes_payload_or_None_for_dir)."""
    buf = io.BytesIO()
    gz = gzip.GzipFile(filename="", mode="wb", fileobj=buf, mtime=0, compresslevel=9)
    with tarfile.open(fileobj=gz, mode="w", format=fmt) as tf:
        for arcname, mode, payload in sorted(entries, key=lambda e: e[0]):
            ti = tarfile.TarInfo(arcname)
            ti.mtime = FIXED_TIME
            ti.uid = 0
            ti.gid = 0
            ti.uname = "root"
            ti.gname = "root"
            if payload is None:
                ti.type = tarfile.DIRTYPE
                ti.mode = 0o755
                tf.addfile(ti)
            else:
                ti.type = tarfile.REGTYPE
                ti.mode = mode
                ti.size = len(payload)
                tf.addfile(ti, io.BytesIO(payload))
    gz.close()
    return buf.getvalue()


def build_bundle_targz(stage_dir: str, out_path: str, root_name: str) -> None:
    entries = []
    root_dir = stage_dir.rstrip("/\\")
    for dirpath, dirnames, filenames in os.walk(root_dir):
        dirnames.sort()
        filenames.sort()
        rel_dir = os.path.relpath(dirpath, root_dir).replace("\\", "/")
        if rel_dir != ".":
            entries.append((f"./{rel_dir}/", None, None))
        for fn in filenames:
            full = os.path.join(dirpath, fn)
            rel = os.path.relpath(full, root_dir).replace("\\", "/")
            data = read_normalized(full)
            if fn in ("install.sh", "uninstall.sh", "clackwave"):
                mode = 0o755
            else:
                mode = 0o644
            entries.append((f"./{rel}", mode, data))
    # Put everything under the top-level bundle folder.
    prefixed = [(f"{root_name}/{name[2:] if name.startswith('./') else name}", mode, payload) for name, mode, payload in entries]
    prefixed.append((f"{root_name}/", None, None))
    raw = tar_bytes(prefixed)
    with open(out_path, "wb") as f:
        f.write(raw)


def ar_member(name: str, data: bytes) -> bytes:
    if len(name) > 16:
        raise ValueError("ar member name too long")
    header = (
        name.ljust(16).encode("ascii")
        + str(FIXED_TIME).ljust(12).encode("ascii")
        + b"0".ljust(6)
        + b"0".ljust(6)
        + b"100644".ljust(8)
        + str(len(data)).ljust(10).encode("ascii")
        + b"`\n"
    )
    assert len(header) == 60
    pad = b"\n" if len(data) % 2 == 1 else b""
    return header + data + pad


def build_deb(stage_dir: str, out_path: str, version: str, script_dir: str) -> None:
    def stage_file(name: str) -> bytes:
        p = os.path.join(stage_dir, name)
        if not os.path.exists(p):
            raise FileNotFoundError(p)
        return read_normalized(p)

    binary = stage_file("clackwave")
    icon = open(os.path.join(stage_dir, "clackwave.png"), "rb").read()
    template = stage_file("clackwave.desktop.template").decode("utf-8")
    desktop = template.replace("@EXEC@", "clackwave").encode("utf-8")

    data_entries = [
        ("./usr/", None, None),
        ("./usr/bin/", None, None),
        ("./usr/bin/clackwave", 0o755, binary),
        ("./usr/share/", None, None),
        ("./usr/share/applications/", None, None),
        ("./usr/share/applications/clackwave.desktop", 0o644, desktop),
        ("./usr/share/icons/", None, None),
        ("./usr/share/icons/hicolor/", None, None),
        ("./usr/share/icons/hicolor/256x256/", None, None),
        ("./usr/share/icons/hicolor/256x256/apps/", None, None),
        ("./usr/share/icons/hicolor/256x256/apps/clackwave.png", 0o644, icon),
        ("./usr/share/doc/", None, None),
        ("./usr/share/doc/clackwave/", None, None),
        ("./usr/share/doc/clackwave/README-linux.txt", 0o644, stage_file("README-linux.txt")),
        ("./usr/share/doc/clackwave/CREDITS.md", 0o644, stage_file("CREDITS.md")),
        ("./usr/share/doc/clackwave/LICENSE", 0o644, stage_file("LICENSE")),
        ("./usr/share/doc/clackwave/copyright", 0o644, read_normalized(os.path.join(script_dir, "copyright"))),
        ("./usr/share/doc/clackwave/licenses/", None, None),
    ]
    lic_dir = os.path.join(stage_dir, "licenses")
    if os.path.isdir(lic_dir):
        for fn in sorted(os.listdir(lic_dir)):
            full = os.path.join(lic_dir, fn)
            if os.path.isfile(full):
                data_entries.append((f"./usr/share/doc/clackwave/licenses/{fn}", 0o644, read_normalized(full)))

    data_tar = tar_bytes(data_entries)

    installed_size = 0
    for _, _, payload in data_entries:
        if payload is not None:
            installed_size += len(payload) if isinstance(payload, bytes) else len(payload.encode("utf-8"))
    installed_kib = (installed_size + 1023) // 1024 + 32

    control = (
        f"Package: clackwave\n"
        f"Version: {version}\n"
        f"Section: sound\n"
        f"Priority: optional\n"
        f"Architecture: amd64\n"
        f"Maintainer: Clackwave <clackwave@localhost>\n"
        f"Installed-Size: {installed_kib}\n"
        f"Depends: libc6 (>= 2.28)\n"
        f"Recommends: libpulse0 | libasound2\n"
        f"Description: mechanical keyboard click sounds while you type\n"
        f" Clackwave plays mechanical-keyboard click sounds while you type in any application.\n"
        f" It includes 33 keyboard sound packs (built-in Mechvibes recordings plus community\n"
        f" packs, Red Switch by default) with a distinct sound for every key, English and Spanish\n"
        f" on-screen keyboard layouts, a live on-screen keyboard and low-latency audio output\n"
        f" through PulseAudio/PipeWire (libpulse-simple) or ALSA (libasound).\n"
    ).encode("utf-8")

    control_entries = [
        ("./", None, None),
        ("./control", 0o644, control),
    ]
    control_tar = tar_bytes(control_entries)

    ar = b"!<arch>\n" + ar_member("debian-binary", b"2.0\n") + ar_member("control.tar.gz", control_tar) + ar_member("data.tar.gz", data_tar)
    with open(out_path, "wb") as f:
        f.write(ar)


def sha256(path: str) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 16), b""):
            h.update(chunk)
    return h.hexdigest()


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--stage", required=True, help="staged bundle directory (Clackwave-<ver>-linux-x64)")
    ap.add_argument("--version", required=True)
    ap.add_argument("--tar-out", required=True)
    ap.add_argument("--deb-out", required=True)
    args = ap.parse_args()
    script_dir = os.path.dirname(os.path.abspath(__file__))
    root_name = os.path.basename(os.path.normpath(args.stage))
    os.makedirs(os.path.dirname(os.path.abspath(args.deb_out)), exist_ok=True)
    build_bundle_targz(args.stage, args.tar_out, root_name)
    build_deb(args.stage, args.deb_out, args.version, script_dir)
    for p in (args.tar_out, args.deb_out):
        print(f"wrote {p} ({os.path.getsize(p):,} bytes) sha256={sha256(p)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
