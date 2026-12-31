#!/bin/sh
set -eu

if [ "$#" -ne 0 ]; then
    echo "ReleaseFrame .tar.gz uninstaller"
    echo "Usage: sudo ./uninstall.sh"
    exit 0
fi

if [ "$(id -u)" -ne 0 ]; then
    echo "Please re-run using sudo: sudo $0"
    exit 1
fi

echo "Uninstalling ReleaseFrame..."
rm -rf /usr/share/releaseframe

if [ -L "/usr/bin/releaseframe" ]; then
    echo "Removing symlink /usr/bin/releaseframe..."
    rm -f /usr/bin/releaseframe
fi

if command -v xdg-icon-resource >/dev/null 2>&1; then
    echo "Uninstalling application icon..."
    xdg-icon-resource uninstall --size 256 releaseframe 2>/dev/null || true
fi

if command -v xdg-desktop-menu >/dev/null 2>&1; then
    echo "Removing from application menu..."
    xdg-desktop-menu uninstall --novendor usr/share/applications/releaseframe.desktop 2>/dev/null || true
fi

if [ -e "/usr/share/applications/releaseframe.desktop" ]; then
    echo "Removing .desktop file..."
    rm -f /usr/share/applications/releaseframe.desktop
fi

echo "ReleaseFrame uninstallation complete!"
