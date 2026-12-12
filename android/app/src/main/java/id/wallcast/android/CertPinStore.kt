package id.wallcast.android

import android.content.Context

sealed class PinCheckOutcome {
    data class Matched(val sha256Hex: String) : PinCheckOutcome()
    data class FirstUseTrusted(val sha256Hex: String) : PinCheckOutcome()
    data class Mismatch(
        val expectedSha256: String,
        val actualSha256: String,
        val fromQrOrLink: Boolean,
    ) : PinCheckOutcome()
}

object CertPinVerifier {
    fun evaluate(
        actualSha256: String,
        qrPinnedSha256: String?,
        storedPinSha256: String?,
    ): PinCheckOutcome {
        val actual = actualSha256.trim().lowercase()
        val qrPin = qrPinnedSha256?.trim()?.lowercase()?.takeIf { it.length == 64 }
        if (qrPin != null) {
            return if (actual == qrPin) {
                PinCheckOutcome.Matched(actual)
            } else {
                PinCheckOutcome.Mismatch(
                    expectedSha256 = qrPin,
                    actualSha256 = actual,
                    fromQrOrLink = true,
                )
            }
        }

        val storedPin = storedPinSha256?.trim()?.lowercase()?.takeIf { it.length == 64 }
        if (storedPin != null) {
            return if (actual == storedPin) {
                PinCheckOutcome.Matched(actual)
            } else {
                PinCheckOutcome.Mismatch(
                    expectedSha256 = storedPin,
                    actualSha256 = actual,
                    fromQrOrLink = false,
                )
            }
        }

        return PinCheckOutcome.FirstUseTrusted(actual)
    }
}

class CertPinStore(context: Context) {
    private val prefs = context.applicationContext.getSharedPreferences(
        PREFS_NAME,
        Context.MODE_PRIVATE,
    )

    fun getPin(hostPort: String): String? =
        prefs.getString(hostPort, null)?.trim()?.lowercase()?.takeIf { it.length == 64 }

    fun savePin(hostPort: String, sha256Hex: String) {
        val normalized = sha256Hex.trim().lowercase()
        if (normalized.length == 64) {
            prefs.edit().putString(hostPort, normalized).apply()
        }
    }

    fun clearAllPins() {
        prefs.edit().clear().apply()
    }

    fun count(): Int = prefs.all.size

    companion object {
        private const val PREFS_NAME = "wallcast_cert_pins"
    }
}
