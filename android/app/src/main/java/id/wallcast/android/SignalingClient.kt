package id.wallcast.android

import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.json.JSONArray
import org.json.JSONObject
import java.util.concurrent.Executors
import java.util.concurrent.ScheduledExecutorService
import java.util.concurrent.TimeUnit

sealed class ServerEvent {
    data class WelcomePresenter(
        val peerId: String,
        val active: Boolean,
        val receivers: List<String>,
    ) : ServerEvent()

    data class StreamActivate(val receivers: List<String>) : ServerEvent()
    data object StreamDeactivate : ServerEvent()
    data class ReceiverJoined(val receiverId: String) : ServerEvent()
    data class ReceiverLeft(val receiverId: String) : ServerEvent()
    data class Answer(val fromId: String, val sdp: String) : ServerEvent()
    data class IceCandidate(
        val fromId: String,
        val sdpMid: String,
        val sdpMLineIndex: Int,
        val candidate: String,
    ) : ServerEvent()
    data class Kicked(val reason: String) : ServerEvent()
    data class AuthError(val message: String) : ServerEvent()
    data object Pong : ServerEvent()
    data object Ignored : ServerEvent()
}

class SignalingClient(
    private val httpClient: OkHttpClient,
    private val endpoint: ServerEndpoint,
    private val listener: Listener,
) {
    interface Listener {
        fun onSocketConnected()
        fun onEvent(event: ServerEvent)
        fun onDisconnected(reason: String?, cause: Throwable? = null)
    }

    private var webSocket: WebSocket? = null
    private var pingScheduler: ScheduledExecutorService? = null
    @Volatile
    private var closedByClient = false

    fun connect(pin: String, name: String) {
        closedByClient = false
        val request = Request.Builder()
            .url(endpoint.wsUrl)
            .header("Origin", endpoint.originUrl)
            .build()

        webSocket = httpClient.newWebSocket(request, object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                listener.onSocketConnected()
                webSocket.send(buildJoinPresenter(pin, name, hasAudio = false))
                startPingLoop(webSocket)
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                listener.onEvent(parseServerMessage(text))
            }

            override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                webSocket.close(code, reason)
            }

            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                stopPingLoop()
                if (!closedByClient) {
                    listener.onDisconnected(reason.ifBlank { "Koneksi WebSocket ditutup ($code)." })
                }
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                stopPingLoop()
                if (!closedByClient) {
                    listener.onDisconnected(t.message ?: "Gagal terhubung ke server WallCast.", t)
                }
            }
        })
    }

    fun sendOffer(targetId: String, sdp: String) {
        webSocket?.send(buildOffer(targetId, sdp))
    }

    fun sendIceCandidate(targetId: String, sdpMid: String, sdpMLineIndex: Int, candidate: String) {
        webSocket?.send(buildIceCandidate(targetId, sdpMid, sdpMLineIndex, candidate))
    }

    fun sendThumbnail(dataUrl: String) {
        webSocket?.send(buildThumbnailUpdate(dataUrl))
    }

    fun close(notifyStop: Boolean) {
        closedByClient = true
        stopPingLoop()
        val ws = webSocket
        webSocket = null
        if (ws != null) {
            if (notifyStop) {
                ws.send(buildStopShare())
            }
            ws.close(1000, "Client stopped")
        }
    }

    private fun startPingLoop(ws: WebSocket) {
        stopPingLoop()
        val exec = Executors.newSingleThreadScheduledExecutor()
        pingScheduler = exec
        exec.scheduleWithFixedDelay(
            {
                try {
                    ws.send(buildPing())
                } catch (_: Exception) {
                }
            },
            20,
            20,
            TimeUnit.SECONDS
        )
    }

    private fun stopPingLoop() {
        pingScheduler?.shutdownNow()
        pingScheduler = null
    }

    companion object {
        fun buildJoinPresenter(pin: String, name: String, hasAudio: Boolean): String =
            JSONObject()
                .put("type", "join_presenter")
                .put("pin", pin)
                .put("name", name)
                .put("has_audio", hasAudio)
                .toString()

        fun buildOffer(targetId: String, sdp: String): String =
            JSONObject()
                .put("type", "offer")
                .put("target_id", targetId)
                .put("sdp", sdp)
                .toString()

        fun buildIceCandidate(
            targetId: String,
            sdpMid: String,
            sdpMLineIndex: Int,
            candidate: String,
        ): String =
            JSONObject()
                .put("type", "ice_candidate")
                .put("target_id", targetId)
                .put(
                    "candidate",
                    JSONObject()
                        .put("sdpMid", sdpMid)
                        .put("sdpMLineIndex", sdpMLineIndex)
                        .put("candidate", candidate)
                )
                .toString()

        fun buildThumbnailUpdate(dataUrl: String): String =
            JSONObject()
                .put("type", "thumbnail_update")
                .put("data_url", dataUrl)
                .toString()

        fun buildStopShare(): String =
            JSONObject().put("type", "stop_share").toString()

        fun buildPing(): String =
            JSONObject().put("type", "ping").toString()

        fun parseServerMessage(jsonText: String): ServerEvent {
            val obj = try {
                JSONObject(jsonText)
            } catch (_: Exception) {
                return ServerEvent.Ignored
            }

            return when (obj.optString("type")) {
                "welcome_presenter" -> ServerEvent.WelcomePresenter(
                    peerId = obj.optString("peer_id"),
                    active = obj.optBoolean("active", false),
                    receivers = obj.optJSONArray("receivers").toStringList(),
                )

                "stream_activate" -> ServerEvent.StreamActivate(
                    receivers = obj.optJSONArray("receivers").toStringList(),
                )

                "stream_deactivate" -> ServerEvent.StreamDeactivate

                "receiver_joined" -> ServerEvent.ReceiverJoined(
                    receiverId = obj.optString("receiver_id"),
                )

                "receiver_left" -> ServerEvent.ReceiverLeft(
                    receiverId = obj.optString("receiver_id"),
                )

                "answer" -> ServerEvent.Answer(
                    fromId = obj.optString("from_id"),
                    sdp = obj.optString("sdp"),
                )

                "ice_candidate" -> {
                    val cand = obj.optJSONObject("candidate") ?: return ServerEvent.Ignored
                    val candidateStr = cand.optString("candidate")
                    if (candidateStr.isEmpty()) return ServerEvent.Ignored
                    ServerEvent.IceCandidate(
                        fromId = obj.optString("from_id"),
                        sdpMid = cand.optString("sdpMid", ""),
                        sdpMLineIndex = cand.optInt("sdpMLineIndex", 0),
                        candidate = candidateStr,
                    )
                }

                "kicked" -> ServerEvent.Kicked(
                    reason = obj.optString("reason", "Presentasi dihentikan oleh operator."),
                )

                "auth_error" -> ServerEvent.AuthError(
                    message = obj.optString("message", "Akses ditolak."),
                )

                "pong" -> ServerEvent.Pong

                else -> ServerEvent.Ignored
            }
        }

        private fun JSONArray?.toStringList(): List<String> {
            if (this == null) return emptyList()
            val out = ArrayList<String>(length())
            for (i in 0 until length()) {
                val item = optString(i)
                if (item.isNotEmpty()) out.add(item)
            }
            return out
        }
    }
}
