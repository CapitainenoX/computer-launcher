#!/bin/bash
# Installs the launcher whitelist answer on the Computer SMP proxy. Needs root ON THE MACHINE.
# Easiest: run installer.bat (next to this file) on the PC: it sends this script with the jar and asks for the sudo password.
# By hand on the machine: sudo bash install.sh LauncherWhitelistPing-1.0.0.jar
# 1. keeps /opt/computer-smp/launcher-whitelist.json in sync with Paper's whitelist.json (systemd path unit)
# 2. copies the plugin into the Velocity proxy
# 3. restarts the proxy only if nobody is connected (otherwise says how to do it later)
set -euo pipefail
[[ $(hostname) == CoreLabs-Server ]] || { echo "Mauvaise machine : $(hostname)"; exit 1; }
smp=/opt/computer-smp
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
payload='__COMPUTER_PAYLOAD__'
if [[ $payload == __COMPUTER_PAYLOAD__ ]]; then jar=${1:?jar path}; else jar=$tmp/plugin.jar; base64 -d <<<"$payload" > "$jar"; fi
python3 -c "import sys,zipfile;zipfile.ZipFile(sys.argv[1]).getinfo('velocity-plugin.json')" "$jar" || { echo "Jar invalide"; exit 1; }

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
python3 -c "import json,sys;print('Liste blanche copiée :', ', '.join(a['name'] for a in json.load(open(sys.argv[1]))))" "$dst"

install -m 644 -o "$proxy_user" "$jar" "$smp/proxy/plugins/LauncherWhitelistPing.jar"
echo "Plugin copié dans le proxy."

# Players connected to the proxy right now (status ping on localhost). Unknown counts as "someone".
online=$(python3 - <<'PY'
import json, socket, struct
def vi(n):
    out = b""
    while True:
        b = n & 0x7F; n >>= 7
        out += bytes([b | (0x80 if n else 0)])
        if not n: return out
def rvi(s):
    n = shift = 0
    while True:
        b = s.recv(1)[0]; n |= (b & 0x7F) << shift; shift += 7
        if not b & 0x80: return n
try:
    s = socket.create_connection(("127.0.0.1", 25565), 5)
    host = b"localhost"
    hs = vi(0) + vi(767) + vi(len(host)) + host + struct.pack(">H", 25565) + vi(1)
    s.sendall(vi(len(hs)) + hs + vi(1) + vi(0))
    rvi(s); rvi(s); n = rvi(s); data = b""
    while len(data) < n: data += s.recv(n - len(data))
    print(json.loads(data)["players"]["online"])
except Exception:
    print(-1)
PY
)
if [[ $online == 0 ]]; then
    systemctl restart computer-smp-proxy
    sleep 8
    systemctl is-active computer-smp-proxy
    echo "Proxy redémarré : c'est en place."
else
    echo "Joueurs connectés : $online. Proxy PAS redémarré."
    echo "Quand personne ne joue : relance installer.bat (ou : sudo systemctl restart computer-smp-proxy)."
fi
