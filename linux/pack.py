#!/usr/bin/env python3
"""pack.py <built program> <out folder>: makes a .deb and a .tar.gz of it. Needs nothing but Python and dpkg-deb.
Beside the program lies renew-as-root, which puts new versions of the .deb in place: see renew/src/linux/root.rs.
The program goes to /usr/lib/taskbar-apps, as other programs are called snap and tidy in /usr/bin."""
import os, re, shutil, struct, subprocess, sys, tempfile

NAME, TITLE = "tidy", "Tidy"
NEEDS = "libc6 (>= 2.35), libgl1, libegl1, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0, libxrandr2, fontconfig"
NICE = "xdg-desktop-portal, pkexec | policykit-1"
KINDS = "System;Utility;"

program, out = sys.argv[1:3]
here = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
renew = os.path.join(os.path.dirname(os.path.abspath(program)), "renew-as-root")
# Built for a trial they would take a key that somebody hands them.
for one in (program, renew):
    if b"RENEW_KEY" in open(one, "rb").read():
        sys.exit(f"{one} was built for a trial")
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
    put(f"{deb}/usr/lib/taskbar-apps/renew-{NAME}", copy=renew, mode=0o755)
    # Whoever sits at the computer may have a new version put in place without a password, as it's checked once more by the program that
    # does it. Anyone else is asked for an administrator's.
    put(f"{deb}/usr/share/polkit-1/actions/cc.taskbar.{NAME}.policy", f"""<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE policyconfig PUBLIC "-//freedesktop//DTD PolicyKit Policy Configuration 1.0//EN" "http://www.freedesktop.org/standards/PolicyKit/1/policyconfig.dtd">
<policyconfig>
  <vendor>{TITLE}</vendor>
  <vendor_url>https://taskbar.cc</vendor_url>
  <icon_name>cc.taskbar.{NAME}</icon_name>
  <action id="cc.taskbar.{NAME}.renew">
    <description>Put a new version of {TITLE} in place</description>
    <message>{TITLE} has a new version to put in place</message>
    <defaults>
      <allow_any>auth_admin</allow_any>
      <allow_inactive>auth_admin</allow_inactive>
      <allow_active>yes</allow_active>
    </defaults>
    <annotate key="org.freedesktop.policykit.exec.path">/usr/lib/taskbar-apps/renew-{NAME}</annotate>
  </action>
</policyconfig>
""")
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
