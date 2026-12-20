#!/usr/bin/env python3
"""Validates the Clackwave Linux artifacts (portable .tar.gz bundle and .deb package).

Checks archive structure, deterministic metadata, file modes, ELF headers, desktop entries and
licence files. With --extract DIR it also unpacks both archives for further host-side checks
(ELF interpreter inspection with llvm-readobj, `bash -n` syntax checks). Prints one PASS/FAIL
line per check and exits with 1 when any check fails.
"""
import argparse
import gzip
import io
import json
import os
import sys
import tarfile

FIXED_TIME_2026 = None  # filled lazily; checks only that timestamps are consistent
results = []


def check(name, ok, detail=""):
    results.append({"check": name, "ok": bool(ok), "detail": str(detail)})
    print(("PASS " if ok else "FAIL ") + name + (f" - {detail}" if detail else ""))
    return bool(ok)


def read_ar(data: bytes):
    if data[:8] != b"!<arch>\n":
        raise ValueError("bad ar magic")
    pos = 8
    members = []
    while pos + 60 <= len(data):
        hdr = data[pos:pos + 60]
        name = hdr[0:16].decode("ascii", "replace").strip()
        size = int(hdr[48:58].decode("ascii").strip())
        pos += 60
        payload = data[pos:pos + size]
        pos += size + (size % 2)
        members.append((name.rstrip("/"), payload))
    return members


def tar_members(raw: bytes):
    tf = tarfile.open(fileobj=io.BytesIO(raw), mode="r:gz")
    out = {}
    for m in tf.getmembers():
        info = {"mode": m.mode, "mtime": m.mtime, "uid": m.uid, "gid": m.gid, "isdir": m.isdir(), "size": m.size}
        if m.isfile():
            info["data"] = tf.extractfile(m).read()
        out[m.name] = info
    return out


def check_sums(tar_path, deb_path, version):
    sums_file = os.path.join(os.path.dirname(os.path.abspath(tar_path)), "SHA256SUMS.txt")
    if not os.path.isfile(sums_file):
        return check("sha256sums_present", False, sums_file)
    ok_all = True
    lines = [l.strip() for l in open(sums_file, encoding="utf-8").read().splitlines() if l.strip()]
    for path in (tar_path, deb_path):
        name = os.path.basename(path)
        h = hashlib_sha256(path)
        entry = [l for l in lines if l.endswith("  " + name)]
        if len(entry) != 1 or entry[0].split("  ")[0] != h:
            ok_all = False
    return check("sha256sums_match", ok_all, f"{os.path.basename(tar_path)}, {os.path.basename(deb_path)}")


def hashlib_sha256(path):
    import hashlib
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 16), b""):
            h.update(chunk)
    return h.hexdigest()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--tar", required=True)
    ap.add_argument("--deb", required=True)
    ap.add_argument("--version", required=True)
    ap.add_argument("--extract", default="")
    ap.add_argument("--json-out", default="")
    ap.add_argument("--skip-sums", action="store_true")
    args = ap.parse_args()
    ver = args.version
    root = f"Clackwave-{ver}-linux-x64"
    expected_core = ["clackwave", "install.sh", "uninstall.sh", "clackwave.desktop.template", "clackwave.png",
                     "portable.flag", "README-linux.txt", "CREDITS.md", "LICENSE"]
    expected_lic = ["CC-BY-4.0.txt", "MIT.txt", "Apache-2.0.txt", "THIRD-PARTY-NOTICES.txt", "DejaVu-Fonts-License.txt"]

    # ---------------- tar.gz bundle ----------------
    tar_bytes = open(args.tar, "rb").read()
    members = tar_members(tar_bytes)
    names = set(members.keys())
    top_ok = all(n == root or n.startswith(root + "/") for n in names)
    check("tar_single_top_folder", top_ok, root)
    for fn in expected_core:
        key = f"{root}/{fn}"
        check(f"tar_has_{fn}", key in members and members[key]["size"] > 0, key)
    for fn in expected_lic:
        key = f"{root}/licenses/{fn}"
        check(f"tar_has_license_{fn}", key in members and members[key]["size"] > 0, key)
    b = members.get(f"{root}/clackwave", {})
    check("tar_binary_elf_magic", b.get("data", b"")[:4] == b"\x7fELF", "ELF magic")
    check("tar_binary_exec_mode", b.get("mode", 0) == 0o755, oct(b.get("mode", 0)))
    for script in ("install.sh", "uninstall.sh"):
        s = members.get(f"{root}/{script}", {})
        data = s.get("data", b"")
        check(f"tar_{script}_exec_and_lf", s.get("mode", 0) == 0o755 and b"\r" not in data and data.startswith(b"#!/usr/bin/env bash"), f"mode={oct(s.get('mode', 0))}")
    tpl = members.get(f"{root}/clackwave.desktop.template", {}).get("data", b"").decode("utf-8", "replace")
    for needle in ("Type=Application", "Name=Clackwave", "Exec=@EXEC@", "Icon=clackwave", "Terminal=false"):
        check(f"tar_desktop_template_{needle.split('=')[0]}", needle in tpl, needle)
    check("tar_desktop_template_no_lf", "\r" not in tpl)
    png = members.get(f"{root}/clackwave.png", {}).get("data", b"")
    check("tar_icon_png", png[:8] == b"\x89PNG\r\n\x1a\n", f"{len(png)} bytes")
    uid_ok = all(m["uid"] == 0 and m["gid"] == 0 for m in members.values())
    mtime_ok = len({m["mtime"] for m in members.values() if m["isdir"] is False}) <= 1
    check("tar_fixed_owner_and_mtime", uid_ok and mtime_ok, "uid/gid 0, single mtime")
    # gzip header mtime must be 0 for deterministic output
    gz_mtime = int.from_bytes(tar_bytes[4:8], "little")
    check("tar_gzip_mtime_zero", gz_mtime == 0, str(gz_mtime))

    # ---------------- deb ----------------
    deb_bytes = open(args.deb, "rb").read()
    ar = read_ar(deb_bytes)
    ar_names = [n for n, _ in ar]
    check("deb_ar_members_order", ar_names == ["debian-binary", "control.tar.gz", "data.tar.gz"], ",".join(ar_names))
    amap = dict(ar)
    check("deb_debian_binary", amap.get("debian-binary") == b"2.0\n", repr(amap.get("debian-binary")))
    ctrl = tar_members(amap.get("control.tar.gz", b""))
    ctrl_text = ctrl.get("./control", ctrl.get("control", {})).get("data", b"").decode("utf-8", "replace")
    for field, expected in (("Package", "clackwave"), ("Version", ver), ("Architecture", "amd64")):
        line = [l for l in ctrl_text.splitlines() if l.startswith(field + ":")]
        check(f"deb_control_{field}", bool(line) and line[0].split(":", 1)[1].strip() == expected, line[0] if line else "missing")
    dep_line = [l for l in ctrl_text.splitlines() if l.startswith("Depends:")]
    check("deb_control_depends_glibc", bool(dep_line) and "libc6 (>= 2.28)" in dep_line[0], dep_line[0] if dep_line else "missing")
    check("deb_control_description", "Description: mechanical keyboard click sounds" in ctrl_text, "")

    data = tar_members(amap.get("data.tar.gz", b""))
    dnames = set(data.keys())
    db = data.get("./usr/bin/clackwave", data.get("usr/bin/clackwave", {}))
    check("deb_usr_bin_clackwave", db.get("data", b"")[:4] == b"\x7fELF" and db.get("mode") == 0o755, f"{len(db.get('data', b''))} bytes mode={oct(db.get('mode', 0))}")
    check("deb_binary_identical_to_bundle", db.get("data") == b.get("data"), "same binary as tar.gz")
    desk = data.get("./usr/share/applications/clackwave.desktop", data.get("usr/share/applications/clackwave.desktop", {})).get("data", b"").decode("utf-8", "replace")
    check("deb_desktop_entry", "Exec=clackwave\n" in desk.replace("\r\n", "\n") and "Icon=clackwave" in desk and "@EXEC@" not in desk, "Exec=clackwave")
    icon = data.get("./usr/share/icons/hicolor/256x256/apps/clackwave.png", data.get("usr/share/icons/hicolor/256x256/apps/clackwave.png", {})).get("data", b"")
    check("deb_icon", icon[:8] == b"\x89PNG\r\n\x1a\n" and icon == png, f"{len(icon)} bytes")
    for doc in ("README-linux.txt", "CREDITS.md", "LICENSE", "copyright"):
        k = f"./usr/share/doc/clackwave/{doc}"
        if k not in dnames:
            k = f"usr/share/doc/clackwave/{doc}"
        check(f"deb_doc_{doc}", k in data and data[k]["size"] > 0, k)
    for fn in expected_lic:
        k = f"./usr/share/doc/clackwave/licenses/{fn}"
        if k not in dnames:
            k = f"usr/share/doc/clackwave/licenses/{fn}"
        check(f"deb_license_{fn}", k in data and data[k]["size"] > 0, k)
    check("deb_no_portable_flag", not any("portable.flag" in n for n in dnames), "installed package has no portable.flag")
    ctrl_member = amap.get("control.tar.gz", b"")
    check("deb_control_gzip_mtime_zero", len(ctrl_member) >= 8 and int.from_bytes(ctrl_member[4:8], "little") == 0, "")
    check("deb_data_gzip_mtime_zero", len(amap.get("data.tar.gz", b"")) >= 8 and int.from_bytes(amap.get("data.tar.gz", b"")[4:8], "little") == 0, "")

    if not args.skip_sums:
        check_sums(args.tar, args.deb, ver)

    # ---------------- extraction for host-side checks ----------------
    if args.extract:
        out = os.path.abspath(args.extract)
        tar_dir = os.path.join(out, "bundle")
        deb_dir = os.path.join(out, "deb")
        for d in (tar_dir, deb_dir):
            os.makedirs(d, exist_ok=True)
        with tarfile.open(args.tar, "r:gz") as tf:
            tf.extractall(tar_dir)
        with tarfile.open(fileobj=io.BytesIO(amap.get("data.tar.gz", b"")), mode="r:gz") as tf:
            tf.extractall(deb_dir)
        print(f"extracted: {tar_dir} ; {deb_dir}")

    failed = [r for r in results if not r["ok"]]
    summary = {"artifact_tar": os.path.basename(args.tar), "artifact_deb": os.path.basename(args.deb), "version": ver,
               "checks_total": len(results), "checks_failed": len(failed), "overall_pass": len(failed) == 0, "results": results}
    if args.json_out:
        os.makedirs(os.path.dirname(os.path.abspath(args.json_out)), exist_ok=True)
        with open(args.json_out, "w", encoding="utf-8") as f:
            json.dump(summary, f, indent=2)
    print(f"SUMMARY total={len(results)} failed={len(failed)} pass={len(failed) == 0}")
    return 0 if not failed else 1


if __name__ == "__main__":
    sys.exit(main())
