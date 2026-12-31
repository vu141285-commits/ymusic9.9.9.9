package io.ymusic.ui

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.net.wifi.WifiManager
import android.provider.Settings
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.HttpURLConnection
import java.net.InetAddress
import java.net.URL

@Composable
internal actual fun rememberTvCastController(): TvCastController {
    val context = LocalContext.current.applicationContext
    return remember(context) { AndroidTvCastController(context) }
}

private class AndroidTvCastController(
    private val context: Context,
) : TvCastController {

    override suspend fun discover(): List<CastDevice> = withContext(Dispatchers.IO) {
        val wifi = context.getSystemService(Context.WIFI_SERVICE) as? WifiManager
        val lock = wifi?.createMulticastLock("ymusic_dial_scan")?.apply {
            setReferenceCounted(false)
            runCatching { acquire() }
        }
        val locations = linkedSetOf<String>()
        try {
            val targets = listOf(
                "urn:dial-multiscreen-org:service:dial:1",
                "urn:schemas-upnp-org:device:MediaRenderer:1",
            )
            DatagramSocket().use { socket ->
                socket.soTimeout = 900
                val group = InetAddress.getByName("239.255.255.250")
                for (st in targets) {
                    val req = buildString {
                        append("M-SEARCH * HTTP/1.1\r\n")
                        append("HOST: 239.255.255.250:1900\r\n")
                        append("MAN: " + '"' + "ssdp:discover" + '"' + "\r\n")
                        append("MX: 2\r\n")
                        append("ST: ")
                        append(st)
                        append("\r\n\r\n")
                    }.toByteArray(Charsets.UTF_8)
                    runCatching { socket.send(DatagramPacket(req, req.size, group, 1900)) }
                }
                val buf = ByteArray(4096)
                val deadline = System.currentTimeMillis() + 2600L
                while (System.currentTimeMillis() < deadline) {
                    val packet = DatagramPacket(buf, buf.size)
                    try {
                        socket.receive(packet)
                        val resp = String(packet.data, 0, packet.length, Charsets.UTF_8)
                        val loc = resp.lineSequence()
                            .firstOrNull { it.startsWith("LOCATION:", ignoreCase = true) }
                            ?.substringAfter(':')
                            ?.trim()
                        if (!loc.isNullOrBlank()) locations.add(loc)
                    } catch (_: Exception) {
                        break
                    }
                }
            }
        } finally {
            runCatching { if (lock?.isHeld == true) lock.release() }
        }

        val found = linkedMapOf<String, CastDevice>()
        for (loc in locations) {
            runCatching {
                val conn = (URL(loc).openConnection() as HttpURLConnection).apply {
                    connectTimeout = 1500
                    readTimeout = 1500
                    requestMethod = "GET"
                }
                val appUrl = conn.getHeaderField("Application-URL")?.trim()
                val body = conn.inputStream.bufferedReader().use { it.readText() }
                conn.disconnect()
                val name = Regex("<friendlyName>([^<]+)</friendlyName>", RegexOption.IGNORE_CASE)
                    .find(body)?.groupValues?.getOrNull(1)?.trim()
                if (!name.isNullOrBlank()) {
                    val key = name.lowercase()
                    val existing = found[key]
                    if (existing == null || (existing.dialAppUrl == null && !appUrl.isNullOrBlank())) {
                        found[key] = CastDevice(
                            id = loc,
                            name = name,
                            dialAppUrl = appUrl?.takeIf { it.isNotBlank() },
                            location = loc,
                        )
                    }
                }
            }
        }
        found.values.sortedByDescending { it.dialAppUrl != null }
    }

    override suspend fun cast(device: CastDevice, videoId: String, startSec: Long): Boolean = withContext(Dispatchers.IO) {
        val base = device.dialAppUrl ?: return@withContext false
        val endpoint = if (base.endsWith("/")) base + "YouTube" else base + "/YouTube"
        val payload = "v=" + videoId + "&t=" + startSec
        runCatching {
            val conn = (URL(endpoint).openConnection() as HttpURLConnection).apply {
                requestMethod = "POST"
                connectTimeout = 3000
                readTimeout = 3000
                doOutput = true
                setRequestProperty("Content-Type", "text/plain; charset=utf-8")
            }
            conn.outputStream.use { it.write(payload.toByteArray(Charsets.UTF_8)) }
            val code = conn.responseCode
            conn.disconnect()
            code in 200..299
        }.getOrDefault(false)
    }

    override fun openCastSettings() {
        val candidates = listOf(
            Intent(Settings.ACTION_CAST_SETTINGS),
            Intent("android.settings.WIFI_DISPLAY_SETTINGS"),
            Intent(Settings.ACTION_SETTINGS),
        )
        for (intent in candidates) {
            val ok = runCatching {
                intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                context.startActivity(intent)
                true
            }.getOrDefault(false)
            if (ok) return
        }
    }

    override fun openPairPage() {
        runCatching {
            val intent = Intent(Intent.ACTION_VIEW, Uri.parse("https://www.youtube.com/pair"))
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            context.startActivity(intent)
        }
    }
}