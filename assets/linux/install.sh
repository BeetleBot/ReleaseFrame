#!/bin/sh
set -eu

if [ "$#" -ne 0 ]; then
    echo "ReleaseFrame .tar.gz installer"
    echo "Usage: sudo ./install.sh"
    exit 0
fi

if [ "$(id -u)" -ne 0 ]; then
    echo "Please re-run using sudo: sudo $0"
    exit 1
fi

echo "Installing ReleaseFrame to /usr/share/releaseframe..."
mkdir -p /usr/share/releaseframe
cp -R usr/share/releaseframe/* /usr/share/releaseframe/
chmod +x /usr/share/releaseframe/releaseframe

echo "Creating symlink /usr/bin/releaseframe..."
ln -sf /usr/share/releaseframe/releaseframe /usr/bin/releaseframe

if command -v xdg-icon-resource >/dev/null 2>&1; then
    echo "Installing application icon..."
    icon="usr/share/icons/hicolor/256x256/apps/releaseframe.png"
    if [ -f "$icon" ]; then
        xdg-icon-resource install --novendor --size 256 "$icon" releaseframe
    fi
fi

if command -v xdg-desktop-menu >/dev/null 2>&1; then
    echo "Adding to application menu..."
    xdg-desktop-menu install --novendor usr/share/applications/releaseframe.desktop
elif [ -d "/usr/share/applications" ]; then
    echo "Installing .desktop file..."
    cp usr/share/applications/releaseframe.desktop /usr/share/applications/
fi

echo "ReleaseFrame installation complete!"
