package id.wallcast.android

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageFormat
import android.graphics.Rect
import android.graphics.YuvImage
import android.os.SystemClock
import android.util.Base64
import org.webrtc.VideoFrame
import org.webrtc.VideoSink
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

class ThumbnailSampler(
    private val onThumbnailReady: (String) -> Unit,
) : VideoSink {

    private val executor = Executors.newSingleThreadExecutor()
    private val processing = AtomicBoolean(false)
    @Volatile
    private var lastSentMs: Long = 0L
    @Volatile
    private var released = false

    override fun onFrame(frame: VideoFrame) {
        if (released) return
        val now = SystemClock.elapsedRealtime()
        if (now - lastSentMs < INTERVAL_MS) return
        if (!processing.compareAndSet(false, true)) return

        val i420 = try {
            frame.buffer.toI420()
        } catch (_: Exception) {
            processing.set(false)
            return
        }
        if (i420 == null) {
            processing.set(false)
            return
        }
        lastSentMs = now

        executor.execute {
            try {
                if (released) return@execute
                val dataUrl = encodeThumbnailDataUrl(i420)
                if (dataUrl != null && dataUrl.length <= MAX_DATA_URL_LEN) {
                    onThumbnailReady(dataUrl)
                }
            } catch (_: Exception) {
            } finally {
                i420.release()
                processing.set(false)
            }
        }
    }

    fun release() {
        released = true
        executor.shutdownNow()
    }

    private fun encodeThumbnailDataUrl(i420: VideoFrame.I420Buffer): String? {
        val srcW = i420.width
        val srcH = i420.height
        if (srcW <= 0 || srcH <= 0) return null

        val nv21 = i420ToNv21(i420)
        val fullJpegStream = ByteArrayOutputStream()
        val yuv = YuvImage(nv21, ImageFormat.NV21, srcW, srcH, null)
        if (!yuv.compressToJpeg(Rect(0, 0, srcW, srcH), 75, fullJpegStream)) {
            return null
        }

        val fullBytes = fullJpegStream.toByteArray()
        val fullBitmap = BitmapFactory.decodeByteArray(fullBytes, 0, fullBytes.size) ?: return null

        val scale = min(MAX_THUMB_W.toDouble() / srcW, MAX_THUMB_H.toDouble() / srcH).coerceAtMost(1.0)
        val targetW = max(16, (srcW * scale).roundToInt())
        val targetH = max(16, (srcH * scale).roundToInt())

        val scaledBitmap = Bitmap.createScaledBitmap(fullBitmap, targetW, targetH, true)
        if (scaledBitmap !== fullBitmap) {
            fullBitmap.recycle()
        }

        val out = ByteArrayOutputStream()
        scaledBitmap.compress(Bitmap.CompressFormat.JPEG, 55, out)
        scaledBitmap.recycle()

        val jpegBytes = out.toByteArray()
        val b64 = Base64.encodeToString(jpegBytes, Base64.NO_WRAP)
        return "data:image/jpeg;base64,$b64"
    }

    private fun i420ToNv21(i420: VideoFrame.I420Buffer): ByteArray {
        val w = i420.width
        val h = i420.height
        val chromaW = (w + 1) / 2
        val chromaH = (h + 1) / 2
        val nv21 = ByteArray(w * h + 2 * chromaW * chromaH)

        copyPlane(i420.dataY, i420.strideY, w, h, nv21, 0, 1)
        copyPlane(i420.dataV, i420.strideV, chromaW, chromaH, nv21, w * h, 2)
        copyPlane(i420.dataU, i420.strideU, chromaW, chromaH, nv21, w * h + 1, 2)
        return nv21
    }

    private fun copyPlane(
        src: ByteBuffer,
        srcStride: Int,
        width: Int,
        height: Int,
        dst: ByteArray,
        dstOffset: Int,
        dstStep: Int,
    ) {
        val dup = src.duplicate()
        var outIdx = dstOffset
        for (row in 0 until height) {
            dup.position(row * srcStride)
            if (dstStep == 1) {
                dup.get(dst, outIdx, width)
                outIdx += width
            } else {
                for (col in 0 until width) {
                    dst[outIdx] = dup.get()
                    outIdx += dstStep
                }
            }
        }
    }

    companion object {
        private const val INTERVAL_MS = 3000L
        private const val MAX_THUMB_W = 240
        private const val MAX_THUMB_H = 135
        private const val MAX_DATA_URL_LEN = 32_000
    }
}
