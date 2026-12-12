package id.wallcast.android

import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.content.res.Configuration
import android.os.Build
import android.os.IBinder
import android.view.WindowManager
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat

class ScreenShareService : Service() {

    private var signalingClient: SignalingClient? = null
    private var webRtcController: WebRtcScreenController? = null
    private var activeMaxLongSide: Int = 1920
    private var isLiveOnStage = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_STOP -> {
                stopSharing(notifyServer = true, bannerMsg = null, isError = false)
                return START_NOT_STICKY
            }

            ACTION_START -> {
                val rawUrl = intent.getStringExtra(EXTRA_SERVER_URL).orEmpty()
                val pin = intent.getStringExtra(EXTRA_PIN).orEmpty()
                val name = intent.getStringExtra(EXTRA_NAME).orEmpty().ifBlank { Build.MODEL }
                val highQuality = intent.getBooleanExtra(EXTRA_HIGH_QUALITY, true)
                val projectionData: Intent? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    intent.getParcelableExtra(EXTRA_PROJECTION_DATA, Intent::class.java)
                } else {
                    @Suppress("DEPRECATION")
                    intent.getParcelableExtra(EXTRA_PROJECTION_DATA)
                }

                val endpointRes = WallCastUrl.parseServerUrl(rawUrl)
                val endpoint = endpointRes.getOrNull()
                if (endpoint == null || pin.isBlank() || projectionData == null) {
                    ShareStateBus.update {
                        it.copy(
                            status = ShareStatus.IDLE,
                            bannerMessage = endpointRes.exceptionOrNull()?.message
                                ?: "Parameter mulai share layar tidak lengkap.",
                            bannerIsError = true,
                        )
                    }
                    stopSelf()
                    return START_NOT_STICKY
                }

                // Mandatory BEFORE ScreenCapturerAndroid/MediaProjection initialization on Android 10–15
                startForegroundCompat(endpoint.displayUrl)

                startSession(endpoint, pin, name, highQuality, projectionData)
                return START_NOT_STICKY
            }

            else -> {
                stopSelf()
                return START_NOT_STICKY
            }
        }
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        val controller = webRtcController ?: return
        val (w, h) = measureScaledScreen(activeMaxLongSide)
        controller.changeCaptureFormat(w, h)
    }

    override fun onDestroy() {
        teardownSession(notifyServer = false)
        super.onDestroy()
    }

    private fun startForegroundCompat(serverDisplayUrl: String) {
        ensureNotificationChannel()
        val notification = buildNotification(serverDisplayUrl)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ServiceCompat.startForeground(
                this,
                NOTIF_ID,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION,
            )
        } else {
            startForeground(NOTIF_ID, notification)
        }
    }

    private fun ensureNotificationChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val nm = getSystemService(NotificationManager::class.java)
            val existing = nm.getNotificationChannel(CHANNEL_ID)
            if (existing == null) {
                val channel = NotificationChannel(
                    CHANNEL_ID,
                    getString(R.string.notif_channel_name),
                    NotificationManager.IMPORTANCE_LOW,
                )
                nm.createNotificationChannel(channel)
            }
        }
    }

    private fun buildNotification(serverDisplayUrl: String): Notification {
        val openIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val openPending = PendingIntent.getActivity(
            this,
            1,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        val stopIntent = Intent(this, ScreenShareService::class.java).apply {
            action = ACTION_STOP
        }
        val stopPending = PendingIntent.getService(
            this,
            2,
            stopIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_stat_cast)
            .setContentTitle(getString(R.string.notif_title))
            .setContentText(getString(R.string.notif_text, serverDisplayUrl))
            .setOngoing(true)
            .setContentIntent(openPending)
            .addAction(0, getString(R.string.notif_action_stop), stopPending)
            .build()
    }

    private fun measureScaledScreen(maxLongSide: Int): Pair<Int, Int> {
        val wm = getSystemService(Context.WINDOW_SERVICE) as WindowManager
        val rawW: Int
        val rawH: Int
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val bounds = wm.currentWindowMetrics.bounds
            rawW = bounds.width()
            rawH = bounds.height()
        } else {
            @Suppress("DEPRECATION")
            val dm = android.util.DisplayMetrics().also { wm.defaultDisplay.getRealMetrics(it) }
            rawW = dm.widthPixels
            rawH = dm.heightPixels
        }
        return WallCastUrl.computeScaledDimensions(rawW, rawH, maxLongSide)
    }

    private fun startSession(
        endpoint: ServerEndpoint,
        pin: String,
        name: String,
        highQuality: Boolean,
        projectionData: Intent,
    ) {
        teardownSession(notifyServer = false)
        isLiveOnStage = false
        activeMaxLongSide = if (highQuality) 1920 else 1280
        val targetFps = if (highQuality) 25 else 20
        val maxBitrate = if (highQuality) 4_500_000 else 2_500_000
        val (capW, capH) = measureScaledScreen(activeMaxLongSide)

        ShareStateBus.update {
            ShareUiSnapshot(
                status = ShareStatus.CONNECTING,
                viewerCount = 0,
                serverDisplayUrl = endpoint.displayUrl,
                tlsFingerprint = "",
                bannerMessage = null,
                bannerIsError = false,
            )
        }

        val controller = try {
            WebRtcScreenController(
                context = applicationContext,
                mediaProjectionData = projectionData,
                initialWidth = capW,
                initialHeight = capH,
                targetFps = targetFps,
                maxBitrateBps = maxBitrate,
                listener = object : WebRtcScreenController.Listener {
                    override fun onOfferCreated(receiverId: String, sdp: String) {
                        signalingClient?.sendOffer(receiverId, sdp)
                    }

                    override fun onIceCandidateGenerated(
                        receiverId: String,
                        sdpMid: String,
                        sdpMLineIndex: Int,
                        candidate: String,
                    ) {
                        signalingClient?.sendIceCandidate(receiverId, sdpMid, sdpMLineIndex, candidate)
                    }

                    override fun onViewerCountChanged(count: Int) {
                        ShareStateBus.update { it.copy(viewerCount = count) }
                    }

                    override fun onThumbnailReady(dataUrl: String) {
                        signalingClient?.sendThumbnail(dataUrl)
                    }

                    override fun onProjectionStopped() {
                        stopSharing(
                            notifyServer = true,
                            bannerMsg = "Perekaman layar dihentikan oleh sistem Android.",
                            isError = false,
                        )
                    }
                },
            )
        } catch (err: Exception) {
            stopSharing(
                notifyServer = false,
                bannerMsg = "Gagal memulai perekaman layar: ${err.message ?: err.javaClass.simpleName}",
                isError = true,
            )
            return
        }
        webRtcController = controller

        val pinStore = CertPinStore(applicationContext)
        val storedPin = pinStore.getPin(endpoint.hostPortKey)
        val httpClient = LanTlsClient.buildHttpClient(endpoint, storedPin) { fullSha, _ ->
            pinStore.savePin(endpoint.hostPortKey, fullSha)
            val shortFp = WallCastUrl.formatShortFingerprint(fullSha)
            ShareStateBus.update { it.copy(tlsFingerprint = shortFp) }
        }

        val client = SignalingClient(
            httpClient = httpClient,
            endpoint = endpoint,
            listener = object : SignalingClient.Listener {
                override fun onSocketConnected() {}

                override fun onEvent(event: ServerEvent) {
                    when (event) {
                        is ServerEvent.WelcomePresenter -> {
                            isLiveOnStage = event.active
                            ShareStateBus.update {
                                it.copy(
                                    status = if (event.active) ShareStatus.LIVE else ShareStatus.STANDBY,
                                    bannerMessage = null,
                                )
                            }
                            if (event.active) {
                                webRtcController?.activateForReceivers(event.receivers)
                            }
                        }

                        is ServerEvent.StreamActivate -> {
                            isLiveOnStage = true
                            ShareStateBus.update { it.copy(status = ShareStatus.LIVE) }
                            webRtcController?.activateForReceivers(event.receivers)
                        }

                        is ServerEvent.StreamDeactivate -> {
                            isLiveOnStage = false
                            webRtcController?.deactivateAll()
                            ShareStateBus.update { it.copy(status = ShareStatus.STANDBY) }
                        }

                        is ServerEvent.ReceiverJoined -> {
                            if (isLiveOnStage) {
                                webRtcController?.onReceiverJoined(event.receiverId)
                            }
                        }

                        is ServerEvent.ReceiverLeft -> {
                            webRtcController?.onReceiverLeft(event.receiverId)
                        }

                        is ServerEvent.Answer -> {
                            webRtcController?.onRemoteAnswer(event.fromId, event.sdp)
                        }

                        is ServerEvent.IceCandidate -> {
                            webRtcController?.onRemoteIceCandidate(
                                event.fromId,
                                event.sdpMid,
                                event.sdpMLineIndex,
                                event.candidate,
                            )
                        }

                        is ServerEvent.Kicked -> {
                            stopSharing(
                                notifyServer = false,
                                bannerMsg = event.reason,
                                isError = true,
                            )
                        }

                        is ServerEvent.AuthError -> {
                            stopSharing(
                                notifyServer = false,
                                bannerMsg = event.message,
                                isError = true,
                            )
                        }

                        ServerEvent.Pong, ServerEvent.Ignored -> {}
                    }
                }

                override fun onDisconnected(reason: String?, cause: Throwable?) {
                    val mismatch = findCertMismatch(cause)
                    if (mismatch != null) {
                        stopSharing(
                            notifyServer = false,
                            bannerMsg = "Peringatan keamanan: sidik jari sertifikat TLS server ${mismatch.hostPort} berbeda dari yang diharapkan.",
                            isError = true,
                            certMismatch = CertMismatchPrompt(
                                hostPort = mismatch.hostPort,
                                expectedSha256 = mismatch.expectedSha256,
                                actualSha256 = mismatch.actualSha256,
                                fromQrOrLink = mismatch.fromQrOrLink,
                            ),
                        )
                    } else {
                        stopSharing(
                            notifyServer = false,
                            bannerMsg = reason ?: "Koneksi ke server terputus.",
                            isError = true,
                        )
                    }
                }
            },
        )
        signalingClient = client
        client.connect(pin, name)
    }

    private fun teardownSession(notifyServer: Boolean) {
        isLiveOnStage = false
        signalingClient?.close(notifyServer)
        signalingClient = null
        webRtcController?.release()
        webRtcController = null
    }

    private fun findCertMismatch(cause: Throwable?): CertPinMismatchException? {
        var cur = cause
        var depth = 0
        while (cur != null && depth < 10) {
            if (cur is CertPinMismatchException) return cur
            cur = cur.cause
            depth++
        }
        return null
    }

    private fun stopSharing(
        notifyServer: Boolean,
        bannerMsg: String?,
        isError: Boolean,
        certMismatch: CertMismatchPrompt? = null,
    ) {
        teardownSession(notifyServer)
        ShareStateBus.update {
            ShareUiSnapshot(
                status = ShareStatus.IDLE,
                viewerCount = 0,
                serverDisplayUrl = "",
                tlsFingerprint = "",
                bannerMessage = bannerMsg,
                bannerIsError = isError,
                certMismatch = certMismatch,
            )
        }
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    companion object {
        private const val CHANNEL_ID = "wallcast_share"
        private const val NOTIF_ID = 4010
        private const val ACTION_START = "id.wallcast.android.ACTION_START"
        private const val ACTION_STOP = "id.wallcast.android.ACTION_STOP"
        private const val EXTRA_SERVER_URL = "server_url"
        private const val EXTRA_PIN = "pin"
        private const val EXTRA_NAME = "name"
        private const val EXTRA_HIGH_QUALITY = "high_quality"
        private const val EXTRA_PROJECTION_DATA = "projection_data"

        fun createStartIntent(
            context: Context,
            serverUrl: String,
            pin: String,
            name: String,
            highQuality: Boolean,
            resultCode: Int,
            projectionData: Intent,
        ): Intent {
            check(resultCode == Activity.RESULT_OK)
            return Intent(context, ScreenShareService::class.java).apply {
                action = ACTION_START
                putExtra(EXTRA_SERVER_URL, serverUrl)
                putExtra(EXTRA_PIN, pin)
                putExtra(EXTRA_NAME, name)
                putExtra(EXTRA_HIGH_QUALITY, highQuality)
                putExtra(EXTRA_PROJECTION_DATA, projectionData)
            }
        }

        fun createStopIntent(context: Context): Intent =
            Intent(context, ScreenShareService::class.java).apply {
                action = ACTION_STOP
            }
    }
}
