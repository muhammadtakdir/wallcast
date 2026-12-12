package id.wallcast.android

import java.net.URI
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

data class ServerEndpoint(
    val host: String,
    val port: Int,
    val wsUrl: String,
    val originUrl: String,
    val displayUrl: String,
    val isPrivateLan: Boolean,
    val expectedCertSha256: String? = null,
) {
    val hostPortKey: String
        get() = "$host:$port"
}

object WallCastUrl {
    const val DEFAULT_HTTPS_PORT = 8443
    private val HEX64_REGEX = Regex("^[0-9a-f]{64}$")

    fun parseServerUrl(raw: String): Result<ServerEndpoint> {
        val trimmed = raw.trim()
        if (trimmed.isEmpty()) {
            return Result.failure(IllegalArgumentException("Alamat server tidak boleh kosong."))
        }

        val withScheme = when {
            trimmed.startsWith("https://", ignoreCase = true) -> trimmed
            trimmed.startsWith("http://", ignoreCase = true) -> "https://" + trimmed.substring(7)
            trimmed.startsWith("wss://", ignoreCase = true) -> "https://" + trimmed.substring(6)
            trimmed.startsWith("ws://", ignoreCase = true) -> "https://" + trimmed.substring(5)
            else -> "https://$trimmed"
        }

        val uri = try {
            URI(withScheme)
        } catch (e: Exception) {
            return Result.failure(IllegalArgumentException("Format alamat server tidak valid."))
        }

        val host = uri.host?.trim()?.lowercase()
        if (host.isNullOrEmpty() || host.contains(" ")) {
            return Result.failure(IllegalArgumentException("Host / IP server tidak ditemukan dalam alamat."))
        }

        val port = if (uri.port == -1) DEFAULT_HTTPS_PORT else uri.port
        if (port !in 1..65535) {
            return Result.failure(IllegalArgumentException("Port server harus berada di antara 1 sampai 65535."))
        }

        val authority = "$host:$port"
        val pinnedSha256 = extractFingerprintFromFragment(uri.rawFragment)
        return Result.success(
            ServerEndpoint(
                host = host,
                port = port,
                wsUrl = "wss://$authority/ws",
                originUrl = "https://$authority",
                displayUrl = "https://$authority",
                isPrivateLan = isPrivateLanHost(host),
                expectedCertSha256 = pinnedSha256,
            )
        )
    }

    fun extractFingerprintFromFragment(fragment: String?): String? {
        if (fragment.isNullOrBlank()) return null
        for (part in fragment.split('&')) {
            val idx = part.indexOf('=')
            if (idx <= 0) continue
            val key = part.substring(0, idx).trim().lowercase()
            if (key == "fp") {
                val value = part.substring(idx + 1).trim().lowercase()
                if (HEX64_REGEX.matches(value)) {
                    return value
                }
            }
        }
        return null
    }

    fun formatShortFingerprint(sha256Hex: String): String {
        val hex = sha256Hex.trim().lowercase().filter { it in '0'..'9' || it in 'a'..'f' }
        val first16 = hex.take(16)
        if (first16.isEmpty()) return ""
        return first16.chunked(2).joinToString(":") { it.uppercase() }
    }

    /**
     * Only private RFC1918 LAN IPv4s and loopback are eligible for self-signed certificate pinning.
     */
    fun isPrivateLanHost(host: String): Boolean {
        val clean = host.trim().lowercase()
        if (clean == "localhost" || clean == "127.0.0.1") {
            return true
        }
        val parts = clean.split('.')
        if (parts.size != 4) return false
        val octets = parts.map { it.toIntOrNull() ?: return false }
        if (octets.any { it !in 0..255 }) return false

        val a = octets[0]
        val b = octets[1]
        return a == 10 ||
            (a == 172 && b in 16..31) ||
            (a == 192 && b == 168)
    }

    fun computeScaledDimensions(rawW: Int, rawH: Int, maxLongSide: Int): Pair<Int, Int> {
        val safeW = max(256, rawW)
        val safeH = max(256, rawH)
        val longSide = max(safeW, safeH)
        val scale = if (longSide > maxLongSide) maxLongSide.toDouble() / longSide.toDouble() else 1.0

        fun align16(value: Int): Int {
            val clamped = max(256, min(maxLongSide, value))
            return max(256, (clamped / 16) * 16)
        }

        val w = align16((safeW * scale).roundToInt())
        val h = align16((safeH * scale).roundToInt())
        return w to h
    }
}
