Paneltrail

Run ./paneltrail in this folder. Drop a comic (.cbz, .cbr, .cb7) on the window
or press L for the library. "About" lists all keys.

It needs a 64-bit Linux about as new as Ubuntu 24.04, with OpenGL and X11 or
Wayland. A very small system, such as Ubuntu in WSL, may lack a few packages:

    sudo apt install libgomp1 libxkbcommon-x11-0 zenity

Without libgomp1 (libgomp on Fedora, gcc-libs on Arch) it does not start.
libxkbcommon-x11-0 is needed under X11, and zenity for the windows that choose
files and folders if your desktop does not bring its own.

Settings go to the "config" folder beside the program, downloaded models to
"models". If you put the program where you may not write, both go to
~/.local/share/paneltrail.

Guide, source code and problems: https://github.com/szegi/Paneltrail
Licences: LICENSE, NOTICE, THIRD-PARTY-LICENSES.md
