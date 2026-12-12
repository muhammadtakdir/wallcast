package id.wallcast.android

import okhttp3.OkHttpClient
import java.security.MessageDigest
import java.security.SecureRandom
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.concurrent.TimeUnit
import javax.net.ssl.HostnameVerifier
import javax.net.ssl.SSLContext
import javax.net.ssl.X509TrustManager

class CertPinMismatchException(
    val hostPort: String,
    val expectedSha256: String,
    val actualSha256: String,
    val fromQrOrLink: Boolean,
) : CertificateException(
    "Sidik jari sertifikat TLS $hostPort tidak cocok."
)

object LanTlsClient {
    fun buildHttpClient(
        endpoint: ServerEndpoint,
        storedPinSha256: String?,
        onCertVerified: (fullSha256: String, isFirstUse: Boolean) -> Unit,
    ): OkHttpClient {
        val builder = OkHttpClient.Builder()
            .connectTimeout(10, TimeUnit.SECONDS)
            .readTimeout(0, TimeUnit.MILLISECONDS)
            .writeTimeout(15, TimeUnit.SECONDS)

        if (!endpoint.isPrivateLan) {
            return builder.build()
        }

        val trustManager = object : X509TrustManager {
            override fun checkClientTrusted(chain: Array<out X509Certificate>?, authType: String?) {}

            override fun checkServerTrusted(chain: Array<out X509Certificate>?, authType: String?) {
                val leaf = chain?.firstOrNull()
                    ?: throw CertificateException("Server LAN tidak mengirimkan sertifikat TLS.")
                leaf.checkValidity()
                val actualSha = fullSha256(leaf)

                when (val outcome = CertPinVerifier.evaluate(actualSha, endpoint.expectedCertSha256, storedPinSha256)) {
                    is PinCheckOutcome.Matched -> onCertVerified(outcome.sha256Hex, false)
                    is PinCheckOutcome.FirstUseTrusted -> onCertVerified(outcome.sha256Hex, true)
                    is PinCheckOutcome.Mismatch -> throw CertPinMismatchException(
                        hostPort = endpoint.hostPortKey,
                        expectedSha256 = outcome.expectedSha256,
                        actualSha256 = outcome.actualSha256,
                        fromQrOrLink = outcome.fromQrOrLink,
                    )
                }
            }

            override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
        }

        val sslContext = SSLContext.getInstance("TLS")
        sslContext.init(null, arrayOf(trustManager), SecureRandom())

        val hostVerifier = HostnameVerifier { hostname, _ ->
            hostname.equals(endpoint.host, ignoreCase = true)
        }

        return builder
            .sslSocketFactory(sslContext.socketFactory, trustManager)
            .hostnameVerifier(hostVerifier)
            .build()
    }

    private fun fullSha256(cert: X509Certificate): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(cert.encoded)
        return digest.joinToString("") { "%02x".format(it) }
    }
}
