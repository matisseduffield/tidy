Tidy for Linux can keep itself up to date now. It asks once how you'd like that, and nothing goes online before you answer.

**It's new.** It was tried on virtual desktops with KDE, Gnome and Xfce, but not on a real Linux PC yet. If something's off, please [say so](https://github.com/matisseduffield/tidy/issues).

- **Ubuntu 22.04, Mint 21, Debian 12 or newer:** get the `.deb` and open it. Anywhere else, unpack the `.tar.gz` and start `tidy`. It's for ordinary 64-bit PCs, not for ARM.
- On Ubuntu one click on the icon shows its menu, and two open the popup. Plain Gnome only shows icons like this with the AppIndicator extension.
- This version you get here by hand, also if you have an older one. The ones after it can come by themselves. They're checked first, and the old one comes back if a new one doesn't start.
- Shortcuts for the whole desktop work on X11. On Wayland, put the app on a key in your desktop's own settings: started again, it opens its popup.
- Apps are removed by whatever brought them: apt, Flatpak or Snap.
