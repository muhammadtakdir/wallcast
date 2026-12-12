package id.wallcast.android

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Bundle
import android.view.View
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.RadioButton
import android.widget.TextView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions

class MainActivity : AppCompatActivity() {

    private lateinit var statusBadge: TextView
    private lateinit var alertText: TextView
    private lateinit var setupCard: LinearLayout
    private lateinit var serverUrlInput: EditText
    private lateinit var scanQrBtn: Button
    private lateinit var nameInput: EditText
    private lateinit var pinInput: EditText
    private lateinit var quality1080: RadioButton
    private lateinit var quality720: RadioButton
    private lateinit var activeCard: LinearLayout
    private lateinit var activeStateText: TextView
    private lateinit var viewerCountText: TextView
    private lateinit var tlsFingerprintText: TextView
    private lateinit var actionBtn: Button
    private lateinit var forgetCertsBtn: Button
    private lateinit var certPinStore: CertPinStore

    private var pendingStart: PendingStart? = null
    private var qrPinnedHostPort: String? = null
    private var qrPinnedSha256: String? = null
    private var mismatchDialog: AlertDialog? = null

    private data class PendingStart(
        val connectUrl: String,
        val endpoint: ServerEndpoint,
        val pin: String,
        val name: String,
        val highQuality: Boolean,
    )

    private val qrLauncher = registerForActivityResult(ScanContract()) { result ->
        val raw = result.contents?.trim() ?: return@registerForActivityResult
        WallCastUrl.parseServerUrl(raw).onSuccess { ep ->
            serverUrlInput.setText(ep.displayUrl)
            val fp = ep.expectedCertSha256
            if (fp != null) {
                qrPinnedHostPort = ep.hostPortKey
                qrPinnedSha256 = fp
                showAlert(
                    "Alamat & pin TLS terverifikasi dari QR: ${WallCastUrl.formatShortFingerprint(fp)}",
                    isError = false,
                )
            } else {
                qrPinnedHostPort = null
                qrPinnedSha256 = null
                showAlert("Alamat server terisi dari QR: ${ep.displayUrl}", isError = false)
            }
            pinInput.requestFocus()
        }.onFailure {
            serverUrlInput.setText(raw)
        }
    }

    private val notifPermLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { _ ->
        launchMediaProjectionPrompt()
    }

    private val projectionLauncher = registerForActivityResult(
        ActivityResultContracts.StartActivityForResult()
    ) { result ->
        val pending = pendingStart
        pendingStart = null
        if (result.resultCode != Activity.RESULT_OK || result.data == null || pending == null) {
            showAlert("Izin rekam layar dibatalkan.", isError = false)
            return@registerForActivityResult
        }

        val serviceIntent = ScreenShareService.createStartIntent(
            context = this,
            serverUrl = pending.connectUrl,
            pin = pending.pin,
            name = pending.name,
            highQuality = pending.highQuality,
            resultCode = result.resultCode,
            projectionData = result.data!!,
        )
        ContextCompat.startForegroundService(this, serviceIntent)
    }

    private val stateListener: (ShareUiSnapshot) -> Unit = { snap ->
        renderSnapshot(snap)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        statusBadge = findViewById(R.id.statusBadge)
        alertText = findViewById(R.id.alertText)
        setupCard = findViewById(R.id.setupCard)
        serverUrlInput = findViewById(R.id.serverUrlInput)
        scanQrBtn = findViewById(R.id.scanQrBtn)
        nameInput = findViewById(R.id.nameInput)
        pinInput = findViewById(R.id.pinInput)
        quality1080 = findViewById(R.id.quality1080)
        quality720 = findViewById(R.id.quality720)
        activeCard = findViewById(R.id.activeCard)
        activeStateText = findViewById(R.id.activeStateText)
        viewerCountText = findViewById(R.id.viewerCountText)
        tlsFingerprintText = findViewById(R.id.tlsFingerprintText)
        actionBtn = findViewById(R.id.actionBtn)
        forgetCertsBtn = findViewById(R.id.forgetCertsBtn)
        certPinStore = CertPinStore(this)

        loadPrefs()
        updateForgetCertsButton(isActive = false)

        scanQrBtn.setOnClickListener {
            val opts = ScanOptions().apply {
                setDesiredBarcodeFormats(ScanOptions.QR_CODE)
                setPrompt("Arahkan kamera ke QR Code WallCast di layar utama")
                setBeepEnabled(false)
                setOrientationLocked(false)
            }
            qrLauncher.launch(opts)
        }

        actionBtn.setOnClickListener {
            if (ShareStateBus.current.status != ShareStatus.IDLE) {
                startService(ScreenShareService.createStopIntent(this))
            } else {
                beginShareFlow()
            }
        }

        forgetCertsBtn.setOnClickListener {
            certPinStore.clearAllPins()
            qrPinnedHostPort = null
            qrPinnedSha256 = null
            updateForgetCertsButton(isActive = ShareStateBus.current.status != ShareStatus.IDLE)
            showAlert("Semua pin sertifikat TLS tersimpan telah dihapus.", isError = false)
        }
    }

    override fun onStart() {
        super.onStart()
        ShareStateBus.subscribe(stateListener)
    }

    override fun onStop() {
        ShareStateBus.unsubscribe(stateListener)
        mismatchDialog?.dismiss()
        mismatchDialog = null
        super.onStop()
    }

    private fun loadPrefs() {
        val prefs = getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        serverUrlInput.setText(prefs.getString(KEY_SERVER_URL, ""))
        val savedName = prefs.getString(KEY_NAME, "")?.takeIf { it.isNotBlank() } ?: Build.MODEL
        nameInput.setText(savedName)
        val highQ = prefs.getBoolean(KEY_HIGH_QUALITY, true)
        quality1080.isChecked = highQ
        quality720.isChecked = !highQ
    }

    private fun savePrefs(endpoint: ServerEndpoint, name: String, highQuality: Boolean) {
        getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE).edit()
            .putString(KEY_SERVER_URL, endpoint.displayUrl)
            .putString(KEY_NAME, name)
            .putBoolean(KEY_HIGH_QUALITY, highQuality)
            .apply()
    }

    private fun beginShareFlow() {
        val parsed = WallCastUrl.parseServerUrl(serverUrlInput.text.toString())
        val endpoint = parsed.getOrElse { err ->
            showAlert(err.message ?: "Alamat server tidak valid.", isError = true)
            serverUrlInput.requestFocus()
            return
        }

        val pin = pinInput.text.toString().trim()
        if (pin.isEmpty()) {
            showAlert("Masukkan PIN 6 digit yang tampil di layar penerima.", isError = true)
            pinInput.requestFocus()
            return
        }

        val name = nameInput.text.toString().trim().ifEmpty { Build.MODEL }
        val highQuality = quality1080.isChecked
        savePrefs(endpoint, name, highQuality)
        alertText.visibility = View.GONE

        val effectiveFp = endpoint.expectedCertSha256 ?: if (endpoint.hostPortKey == qrPinnedHostPort) {
            qrPinnedSha256
        } else {
            null
        }
        val connectUrl = if (effectiveFp != null) {
            "${endpoint.displayUrl}/#fp=$effectiveFp"
        } else {
            endpoint.displayUrl
        }

        pendingStart = PendingStart(connectUrl, endpoint, pin, name, highQuality)

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS)
            != PackageManager.PERMISSION_GRANTED
        ) {
            notifPermLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
        } else {
            launchMediaProjectionPrompt()
        }
    }

    private fun launchMediaProjectionPrompt() {
        val mpm = getSystemService(Context.MEDIA_PROJECTION_SERVICE) as MediaProjectionManager
        val captureIntent: Intent = mpm.createScreenCaptureIntent()
        projectionLauncher.launch(captureIntent)
    }

    private fun showAlert(message: String, isError: Boolean) {
        alertText.text = message
        val colorRes = if (isError) R.color.wc_danger else R.color.wc_accent
        alertText.setTextColor(ContextCompat.getColor(this, colorRes))
        alertText.visibility = View.VISIBLE
    }

    private fun renderSnapshot(snap: ShareUiSnapshot) {
        val isActive = snap.status != ShareStatus.IDLE
        setupCard.visibility = if (isActive) View.GONE else View.VISIBLE
        activeCard.visibility = if (isActive) View.VISIBLE else View.GONE

        when (snap.status) {
            ShareStatus.IDLE -> {
                statusBadge.setText(R.string.status_idle)
                statusBadge.setTextColor(ContextCompat.getColor(this, R.color.wc_warning))
                actionBtn.setText(R.string.btn_start_share)
                actionBtn.backgroundTintList =
                    ContextCompat.getColorStateList(this, R.color.wc_accent_strong)
            }

            ShareStatus.CONNECTING -> {
                statusBadge.setText(R.string.status_connecting)
                statusBadge.setTextColor(ContextCompat.getColor(this, R.color.wc_warning))
                activeStateText.setText(R.string.status_connecting)
                actionBtn.setText(R.string.btn_stop_share)
                actionBtn.backgroundTintList =
                    ContextCompat.getColorStateList(this, R.color.wc_danger)
            }

            ShareStatus.STANDBY -> {
                statusBadge.setText(R.string.status_standby)
                statusBadge.setTextColor(ContextCompat.getColor(this, R.color.wc_warning))
                activeStateText.text = "STANDBY — Menunggu Dipilih Operator"
                actionBtn.setText(R.string.btn_stop_share)
                actionBtn.backgroundTintList =
                    ContextCompat.getColorStateList(this, R.color.wc_danger)
            }

            ShareStatus.LIVE -> {
                statusBadge.setText(R.string.status_live)
                statusBadge.setTextColor(ContextCompat.getColor(this, R.color.wc_success))
                activeStateText.text = "LIVE — Layar HP Tampil di Command Center"
                actionBtn.setText(R.string.btn_stop_share)
                actionBtn.backgroundTintList =
                    ContextCompat.getColorStateList(this, R.color.wc_danger)
            }
        }

        viewerCountText.text = "Penerima aktif: ${snap.viewerCount} layar · Server: ${snap.serverDisplayUrl}"
        if (snap.tlsFingerprint.isNotEmpty()) {
            tlsFingerprintText.text = "TLS SHA-256: ${snap.tlsFingerprint}"
            tlsFingerprintText.visibility = View.VISIBLE
        } else {
            tlsFingerprintText.visibility = View.GONE
        }

        if (!snap.bannerMessage.isNullOrBlank()) {
            showAlert(snap.bannerMessage, snap.bannerIsError)
        }

        updateForgetCertsButton(isActive)

        val mismatch = snap.certMismatch
        if (mismatch != null) {
            ShareStateBus.clearCertMismatch()
            showCertMismatchDialog(mismatch)
        }
    }

    private fun updateForgetCertsButton(isActive: Boolean) {
        val pinCount = certPinStore.count()
        if (!isActive && pinCount > 0) {
            forgetCertsBtn.text = "${getString(R.string.btn_forget_certs)} ($pinCount)"
            forgetCertsBtn.visibility = View.VISIBLE
        } else {
            forgetCertsBtn.visibility = View.GONE
        }
    }

    private fun showCertMismatchDialog(mismatch: CertMismatchPrompt) {
        mismatchDialog?.dismiss()
        val expectedShort = WallCastUrl.formatShortFingerprint(mismatch.expectedSha256)
        val actualShort = WallCastUrl.formatShortFingerprint(mismatch.actualSha256)
        val sourceLabel = if (mismatch.fromQrOrLink) {
            "QR Code / tautan"
        } else {
            "sertifikat tersimpan (TOFU)"
        }
        val body = buildString {
            append("Sertifikat TLS server ${mismatch.hostPort} tidak cocok dengan $sourceLabel.\n\n")
            append("Diharapkan:\n$expectedShort\n${mismatch.expectedSha256}\n\n")
            append("Diterima dari jaringan:\n$actualShort\n${mismatch.actualSha256}\n\n")
            append("Bila Anda tidak memindahkan server atau memperbarui sertifikat di PC Command Center, jangan lanjutkan karena berisiko penyadapan (MITM).")
        }

        mismatchDialog = AlertDialog.Builder(this)
            .setTitle("Sertifikat TLS Server Berubah")
            .setMessage(body)
            .setNegativeButton("Tolak", null)
            .setPositiveButton("Percaya Sertifikat Baru") { _, _ ->
                certPinStore.savePin(mismatch.hostPort, mismatch.actualSha256)
                if (qrPinnedHostPort == mismatch.hostPort) {
                    qrPinnedHostPort = null
                    qrPinnedSha256 = null
                }
                updateForgetCertsButton(isActive = false)
                showAlert(
                    "Sertifikat baru dipercaya ($actualShort). Ketuk Mulai Share Layar Penuh untuk menyambung ulang.",
                    isError = false,
                )
            }
            .show()
    }

    companion object {
        private const val PREFS_NAME = "wallcast_prefs"
        private const val KEY_SERVER_URL = "server_url"
        private const val KEY_NAME = "presenter_name"
        private const val KEY_HIGH_QUALITY = "high_quality"
    }
}
