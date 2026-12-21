package dev.bigambition.launcher;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonParser;
import com.velocitypowered.api.event.Subscribe;
import com.velocitypowered.api.event.proxy.ProxyPingEvent;
import com.velocitypowered.api.proxy.server.ServerPing;
import net.kyori.adventure.text.Component;

import java.net.InetSocketAddress;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Locale;
import java.util.Set;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.stream.Collectors;
import java.util.stream.StreamSupport;

/**
 * Lets Computer Launcher ask whether a player is on the Computer SMP whitelist, through the normal
 * server-list ping: the launcher sends the host "wl-&lt;uuid without dashes&gt;.check" in the handshake and
 * reads "wl:1" or "wl:0" in the description. Every other ping is left untouched.
 *
 * Reads a copy of Paper's whitelist.json (path: system property launcher.whitelist,
 * default /opt/computer-smp/launcher-whitelist.json), reloaded when the file changes.
 */
public final class WhitelistPing {
    private static final Pattern ASK = Pattern.compile("^wl-([0-9a-f]{32})\\.check$");
    private static final Path FILE = Path.of(System.getProperty("launcher.whitelist", "/opt/computer-smp/launcher-whitelist.json"));

    private volatile Set<String> uuids = Set.of();
    private volatile long stamp = -1;

    @Subscribe(priority = Short.MIN_VALUE) // after the MOTD plugin, so this answer wins
    public void ping(ProxyPingEvent e) {
        String host = e.getConnection().getVirtualHost().map(InetSocketAddress::getHostString).orElse("").toLowerCase(Locale.ROOT);
        Matcher m = ASK.matcher(host);
        if (!m.matches()) return;
        boolean ok = load().contains(m.group(1));
        e.setPing(ServerPing.builder()
                .version(new ServerPing.Version(e.getPing().getVersion().getProtocol(), "wl"))
                .description(Component.text(ok ? "wl:1" : "wl:0"))
                .onlinePlayers(0).maximumPlayers(0)
                .build());
    }

    private Set<String> load() {
        try {
            long t = Files.getLastModifiedTime(FILE).toMillis();
            if (t != stamp) {
                JsonArray a = JsonParser.parseString(Files.readString(FILE)).getAsJsonArray();
                uuids = StreamSupport.stream(a.spliterator(), false)
                        .map(JsonElement::getAsJsonObject)
                        .filter(o -> o.has("uuid"))
                        .map(o -> o.get("uuid").getAsString().replace("-", "").toLowerCase(Locale.ROOT))
                        .collect(Collectors.toUnmodifiableSet());
                stamp = t;
            }
        } catch (Exception ignored) {
            // Missing or unreadable file: keep the last good list.
        }
        return uuids;
    }
}
