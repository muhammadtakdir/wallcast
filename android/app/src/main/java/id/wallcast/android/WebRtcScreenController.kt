package id.wallcast.android

import android.content.Context
import android.content.Intent
import android.media.projection.MediaProjection
import org.webrtc.DataChannel
import org.webrtc.DefaultVideoDecoderFactory
import org.webrtc.DefaultVideoEncoderFactory
import org.webrtc.EglBase
import org.webrtc.IceCandidate
import org.webrtc.MediaConstraints
import org.webrtc.MediaStream
import org.webrtc.PeerConnection
import org.webrtc.PeerConnectionFactory
import org.webrtc.RtpParameters
import org.webrtc.RtpReceiver
import org.webrtc.RtpTransceiver
import org.webrtc.ScreenCapturerAndroid
import org.webrtc.SdpObserver
import org.webrtc.SessionDescription
import org.webrtc.SurfaceTextureHelper
import org.webrtc.VideoSource
import org.webrtc.VideoTrack
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicBoolean

class WebRtcScreenController(
    context: Context,
    mediaProjectionData: Intent,
    initialWidth: Int,
    initialHeight: Int,
    private val targetFps: Int,
    private val maxBitrateBps: Int,
    private val listener: Listener,
) {
    interface Listener {
        fun onOfferCreated(receiverId: String, sdp: String)
        fun onIceCandidateGenerated(
            receiverId: String,
            sdpMid: String,
            sdpMLineIndex: Int,
            candidate: String,
        )
        fun onViewerCountChanged(count: Int)
        fun onThumbnailReady(dataUrl: String)
        fun onProjectionStopped()
    }

    private val eglBase: EglBase = EglBase.create()
    private val factory: PeerConnectionFactory
    private val surfaceHelper: SurfaceTextureHelper
    private val videoSource: VideoSource
    private val videoTrack: VideoTrack
    private val capturer: ScreenCapturerAndroid
    private val thumbnailSampler: ThumbnailSampler
    private val peers = ConcurrentHashMap<String, PeerConnection>()

    @Volatile
    private var released = false

    init {
        ensureFactoryInitialized(context.applicationContext)

        val encoderFactory = DefaultVideoEncoderFactory(eglBase.eglBaseContext, true, true)
        val decoderFactory = DefaultVideoDecoderFactory(eglBase.eglBaseContext)

        factory = PeerConnectionFactory.builder()
            .setVideoEncoderFactory(encoderFactory)
            .setVideoDecoderFactory(decoderFactory)
            .createPeerConnectionFactory()

        surfaceHelper = SurfaceTextureHelper.create("WallCastCapture", eglBase.eglBaseContext)
        videoSource = factory.createVideoSource(true)

        capturer = ScreenCapturerAndroid(
            mediaProjectionData,
            object : MediaProjection.Callback() {
                override fun onStop() {
                    if (!released) {
                        listener.onProjectionStopped()
                    }
                }
            }
        )
        capturer.initialize(surfaceHelper, context.applicationContext, videoSource.capturerObserver)
        capturer.startCapture(initialWidth, initialHeight, targetFps)

        videoTrack = factory.createVideoTrack("wallcast-screen-video", videoSource)
        videoTrack.setEnabled(true)

        thumbnailSampler = ThumbnailSampler { dataUrl ->
            if (!released) {
                listener.onThumbnailReady(dataUrl)
            }
        }
        videoTrack.addSink(thumbnailSampler)
    }

    fun activateForReceivers(receiverIds: List<String>) {
        if (released) return
        deactivateAll()
        for (rxId in receiverIds) {
            createOfferForReceiver(rxId)
        }
    }

    fun deactivateAll() {
        val entries = peers.entries.toList()
        peers.clear()
        for ((_, pc) in entries) {
            try {
                pc.dispose()
            } catch (_: Exception) {
            }
        }
        listener.onViewerCountChanged(0)
    }

    fun onReceiverJoined(receiverId: String) {
        if (released) return
        createOfferForReceiver(receiverId)
    }

    fun onReceiverLeft(receiverId: String) {
        val removed = peers.remove(receiverId)
        if (removed != null) {
            try {
                removed.dispose()
            } catch (_: Exception) {
            }
            listener.onViewerCountChanged(peers.size)
        }
    }

    fun onRemoteAnswer(fromId: String, sdp: String) {
        if (released) return
        val pc = peers[fromId] ?: return
        pc.setRemoteDescription(
            NoOpSdpObserver(),
            SessionDescription(SessionDescription.Type.ANSWER, sdp)
        )
    }

    fun onRemoteIceCandidate(
        fromId: String,
        sdpMid: String,
        sdpMLineIndex: Int,
        candidate: String,
    ) {
        if (released) return
        val pc = peers[fromId] ?: return
        pc.addIceCandidate(IceCandidate(sdpMid, sdpMLineIndex, candidate))
    }

    fun changeCaptureFormat(width: Int, height: Int) {
        if (released) return
        try {
            capturer.changeCaptureFormat(width, height, targetFps)
        } catch (_: Exception) {
        }
    }

    fun release() {
        if (released) return
        released = true
        deactivateAll()

        try {
            videoTrack.removeSink(thumbnailSampler)
        } catch (_: Exception) {
        }
        thumbnailSampler.release()

        try {
            capturer.stopCapture()
        } catch (_: Exception) {
        }
        try {
            capturer.dispose()
        } catch (_: Exception) {
        }
        try {
            videoTrack.dispose()
        } catch (_: Exception) {
        }
        try {
            videoSource.dispose()
        } catch (_: Exception) {
        }
        try {
            surfaceHelper.dispose()
        } catch (_: Exception) {
        }
        try {
            factory.dispose()
        } catch (_: Exception) {
        }
        try {
            eglBase.release()
        } catch (_: Exception) {
        }
    }

    private fun createOfferForReceiver(receiverId: String) {
        if (released) return
        peers.remove(receiverId)?.let { oldPc ->
            try {
                oldPc.dispose()
            } catch (_: Exception) {
            }
        }

        val rtcConfig = PeerConnection.RTCConfiguration(emptyList()).apply {
            sdpSemantics = PeerConnection.SdpSemantics.UNIFIED_PLAN
        }

        val pc = factory.createPeerConnection(rtcConfig, object : PeerConnection.Observer {
            override fun onSignalingChange(state: PeerConnection.SignalingState?) {}

            override fun onIceConnectionChange(state: PeerConnection.IceConnectionState?) {
                if (state == PeerConnection.IceConnectionState.FAILED ||
                    state == PeerConnection.IceConnectionState.CLOSED
                ) {
                    val stale = peers.remove(receiverId)
                    if (stale != null) {
                        listener.onViewerCountChanged(peers.size)
                    }
                }
            }

            override fun onIceConnectionReceivingChange(receiving: Boolean) {}
            override fun onIceGatheringChange(state: PeerConnection.IceGatheringState?) {}

            override fun onIceCandidate(candidate: IceCandidate?) {
                if (candidate == null || released) return
                listener.onIceCandidateGenerated(
                    receiverId = receiverId,
                    sdpMid = candidate.sdpMid ?: "",
                    sdpMLineIndex = candidate.sdpMLineIndex,
                    candidate = candidate.sdp,
                )
            }

            override fun onIceCandidatesRemoved(candidates: Array<out IceCandidate>?) {}
            override fun onAddStream(stream: MediaStream?) {}
            override fun onRemoveStream(stream: MediaStream?) {}
            override fun onDataChannel(channel: DataChannel?) {}
            override fun onRenegotiationNeeded() {}
            override fun onAddTrack(receiver: RtpReceiver?, streams: Array<out MediaStream>?) {}
            override fun onTrack(transceiver: RtpTransceiver?) {}
        }) ?: return

        peers[receiverId] = pc
        listener.onViewerCountChanged(peers.size)

        val sender = pc.addTrack(videoTrack, listOf("wallcast-screen"))
        if (sender != null) {
            try {
                val params = sender.parameters
                if (params.encodings.isNotEmpty()) {
                    params.encodings[0].maxBitrateBps = maxBitrateBps
                }
                params.degradationPreference = RtpParameters.DegradationPreference.MAINTAIN_RESOLUTION
                sender.parameters = params
            } catch (_: Exception) {
            }
        }

        val constraints = MediaConstraints()
        pc.createOffer(object : SdpObserver {
            override fun onCreateSuccess(desc: SessionDescription?) {
                if (desc == null || released) return
                pc.setLocalDescription(object : SdpObserver {
                    override fun onSetSuccess() {
                        if (!released) {
                            listener.onOfferCreated(receiverId, desc.description)
                        }
                    }

                    override fun onSetFailure(error: String?) {}
                    override fun onCreateSuccess(p0: SessionDescription?) {}
                    override fun onCreateFailure(p0: String?) {}
                }, desc)
            }

            override fun onCreateFailure(error: String?) {}
            override fun onSetSuccess() {}
            override fun onSetFailure(error: String?) {}
        }, constraints)
    }

    private open class NoOpSdpObserver : SdpObserver {
        override fun onCreateSuccess(p0: SessionDescription?) {}
        override fun onSetSuccess() {}
        override fun onCreateFailure(p0: String?) {}
        override fun onSetFailure(p0: String?) {}
    }

    companion object {
        private val initialized = AtomicBoolean(false)

        private fun ensureFactoryInitialized(appContext: Context) {
            if (initialized.compareAndSet(false, true)) {
                PeerConnectionFactory.initialize(
                    PeerConnectionFactory.InitializationOptions.builder(appContext)
                        .createInitializationOptions()
                )
            }
        }
    }
}
