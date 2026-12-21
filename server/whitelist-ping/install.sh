#!/bin/sh
# Installs the launcher whitelist answer on the Computer SMP proxy. Run as root ON THE MACHINE (needs sudo):
#   sudo sh install.sh LauncherWhitelistPing-1.0.0.jar
# 1. keeps /opt/computer-smp/launcher-whitelist.json in sync with Paper's whitelist.json (systemd path unit)
# 2. copies the plugin into the Velocity proxy and restarts it (players on the SMP are disconnected for a few seconds)
set -eu
jar=${1:?jar path}
smp=/opt/computer-smp
uuid=$(cat "$smp/paper.uuid")
src=/var/lib/pelican/volumes/$uuid/whitelist.json
dst=$smp/launcher-whitelist.json
proxy_user=$(stat -c %U "$smp/proxy")

cat > /usr/local/bin/computer-smp-launcher-whitelist <<EOF
#!/bin/sh
# Read-only copy of the SMP whitelist for the launcher plugin.
install -m 644 -o $proxy_user "$src" "$dst.tmp" && mv "$dst.tmp" "$dst"
EOF
chmod 755 /usr/local/bin/computer-smp-launcher-whitelist

cat > /etc/systemd/system/computer-smp-launcher-whitelist.service <<EOF
[Unit]
Description=Copy Computer SMP whitelist for Computer Launcher
[Service]
Type=oneshot
ExecStart=/usr/local/bin/computer-smp-launcher-whitelist
EOF
cat > /etc/systemd/system/computer-smp-launcher-whitelist.path <<EOF
[Unit]
Description=Watch Computer SMP whitelist
[Path]
PathChanged=$src
[Install]
WantedBy=multi-user.target
EOF
systemctl daemon-reload
/usr/local/bin/computer-smp-launcher-whitelist
systemctl enable --now computer-smp-launcher-whitelist.path

install -m 644 -o "$proxy_user" "$jar" "$smp/proxy/plugins/LauncherWhitelistPing.jar"
echo "Plugin installed. Restart the proxy when no one is playing: systemctl restart computer-smp-proxy"
