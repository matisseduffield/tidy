#!/usr/bin/env python3
"""pack.py <built program> <out folder>: makes a .deb and a .tar.gz of it. Needs nothing but Python and dpkg-deb.
The program goes to /usr/lib/taskbar-apps, as other programs are called snap and tidy in /usr/bin."""
import os, re, shutil, struct, subprocess, sys, tempfile

NAME, TITLE = "tidy", "Tidy"
NEEDS = "libc6 (>= 2.35), libgl1, libegl1, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0, libxrandr2, fontconfig"
NICE = "xdg-desktop-portal"
KINDS = "System;Utility;"

program, out = sys.argv[1:3]
here = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
cargo = open(f"{here}/Cargo.toml", encoding="utf-8").read()
version, about = (re.search(rf'^{what} = "([^"]+)"', cargo, re.M)[1] for what in ("version", "description"))
icon = f"{here}/assets/icon.png"
wide = struct.unpack(">I", open(icon, "rb").read(20)[16:])[0]


def put(path, text=None, copy=None, mode=0o644):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    shutil.copy(copy, path) if copy else open(path, "w", encoding="utf-8").write(text)
    os.chmod(path, mode)


os.makedirs(out, exist_ok=True)
with tempfile.TemporaryDirectory() as work:
    os.chmod(work, 0o755)
    deb = f"{work}/deb"
    put(f"{deb}/usr/lib/taskbar-apps/{NAME}", copy=program, mode=0o755)
    put(f"{deb}/usr/share/applications/cc.taskbar.{NAME}.desktop", f"""[Desktop Entry]
Type=Application
Name={TITLE}
Comment={about}
Exec=/usr/lib/taskbar-apps/{NAME}
Icon=cc.taskbar.{NAME}
Categories={KINDS}
StartupWMClass={NAME}
StartupNotify=false
""")
    put(f"{deb}/usr/share/icons/hicolor/{wide}x{wide}/apps/cc.taskbar.{NAME}.png", copy=icon)
    put(f"{deb}/usr/share/doc/taskbar-{NAME}/copyright", copy=f"{here}/LICENSE")
    put(f"{deb}/usr/share/doc/taskbar-{NAME}/THIRD-PARTY.txt", copy=f"{here}/linux/THIRD-PARTY.txt")
    size = sum(os.path.getsize(os.path.join(at, file)) for at, _, files in os.walk(deb) for file in files) // 1024
    put(f"{deb}/DEBIAN/control", f"""Package: taskbar-{NAME}
Version: {version}
Architecture: amd64
Maintainer: matisseduffield <235302420+matisseduffield@users.noreply.github.com>
Installed-Size: {size}
Depends: {NEEDS}
""" + (f"Recommends: {NICE}\n" if NICE else "") + f"""Section: utils
Priority: optional
Homepage: https://taskbar.cc
Description: {about}
""")
    subprocess.run(["dpkg-deb", "--root-owner-group", "-Zxz", "--build", deb, f"{out}/{TITLE}-{version}.deb"], check=True)
    put(f"{work}/{TITLE}/{NAME}", copy=program, mode=0o755)
    for file in ("LICENSE", "linux/THIRD-PARTY.txt"):
        put(f"{work}/{TITLE}/{os.path.basename(file)}", copy=f"{here}/{file}")
    subprocess.run(["tar", "--owner=0", "--group=0", "-czf", f"{out}/{TITLE}-{version}-linux.tar.gz", "-C", work, TITLE], check=True)
