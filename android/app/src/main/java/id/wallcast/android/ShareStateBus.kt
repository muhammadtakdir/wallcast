package id.wallcast.android

import android.os.Handler
import android.os.Looper
import java.util.concurrent.CopyOnWriteArraySet

enum class ShareStatus {
    IDLE,
    CONNECTING,
    STANDBY,
    LIVE,
}

data class ShareUiSnapshot(
    val status: ShareStatus = ShareStatus.IDLE,
    val viewerCount: Int = 0,
    val serverDisplayUrl: String = "",
    val tlsFingerprint: String = "",
    val bannerMessage: String? = null,
    val bannerIsError: Boolean = false,
)

object ShareStateBus {
    private val mainHandler = Handler(Looper.getMainLooper())
    private val listeners = CopyOnWriteArraySet<(ShareUiSnapshot) -> Unit>()

    @Volatile
    var current: ShareUiSnapshot = ShareUiSnapshot()
        private set

    fun update(transform: (ShareUiSnapshot) -> ShareUiSnapshot) {
        val next = transform(current)
        current = next
        mainHandler.post {
            for (listener in listeners) {
                listener(next)
            }
        }
    }

    fun subscribe(listener: (ShareUiSnapshot) -> Unit) {
        listeners.add(listener)
        mainHandler.post { listener(current) }
    }

    fun unsubscribe(listener: (ShareUiSnapshot) -> Unit) {
        listeners.remove(listener)
    }
}
