package dev.flymail.android

import android.Manifest
import android.content.Intent
import android.content.res.Configuration
import android.net.Uri
import android.os.Bundle
import android.view.View
import android.webkit.WebView
import android.widget.Toast
import androidx.activity.OnBackPressedCallback
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.IntentCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import com.google.zxing.client.android.Intents
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import java.lang.ref.WeakReference
import kotlin.math.roundToInt
import org.json.JSONArray
import org.json.JSONObject

class MainActivity : TauriActivity() {
    private var page: WebView? = null
    @Volatile private var insets = listOf(0, 0, 0, 0)

    private val notifications =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
            // Refused twice, Android no longer asks: only its settings can change it.
            val again = shouldShowRequestPermissionRationale(Manifest.permission.POST_NOTIFICATIONS)
            if (!granted && !again && askedBefore) Phone.settings(this)
            askedBefore = true
            tell("phone")
        }

    private val scanner =
        registerForActivityResult(ScanContract()) {
            val refused =
                it.originalIntent?.getBooleanExtra(Intents.Scan.MISSING_CAMERA_PERMISSION, false)
            if (refused == true)
                Toast.makeText(this, "Senza fotocamera scrivi il codice a mano", Toast.LENGTH_LONG)
                    .show()
            Native.call("scanned", it.contents ?: "")
        }

    /** The page decides: it closes what is open, or leaves the app. */
    private val back =
        object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                val view = page ?: return leave()
                view.evaluateJavascript("window.flymailBack ? window.flymailBack() : false") {
                    if (it != "true") leave()
                }
            }
        }

    private fun leave() {
        moveTaskToBack(true)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        current = WeakReference(this)
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        Files.tidy(this)
        // After a rotation the same intent comes again.
        if (savedInstanceState == null) read(intent)
    }

    override fun onWebViewCreate(webView: WebView) {
        super.onWebViewCreate(webView)
        page = webView
        webView.overScrollMode = View.OVER_SCROLL_NEVER
        webView.isVerticalScrollBarEnabled = false
        // The size of the text is in the app's settings.
        webView.settings.textZoom = 100
        webView.settings.setSupportZoom(false)
        webView.settings.setGeolocationEnabled(false)
        webView.settings.allowFileAccess = false
        webView.settings.allowContentAccess = false
        val content = findViewById<View>(android.R.id.content)
        ViewCompat.setOnApplyWindowInsetsListener(content) { view, all ->
            val bars =
                all.getInsets(
                    WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()
                )
            val keyboard = all.getInsets(WindowInsetsCompat.Type.ime()).bottom
            // The page ends where the keyboard begins.
            view.setPadding(0, 0, 0, keyboard)
            val density = resources.displayMetrics.density
            val bottom = if (keyboard > 0) 0 else bars.bottom
            insets =
                listOf(bars.top, bars.right, bottom, bars.left).map { (it / density).roundToInt() }
            tell("insets", insets.toString())
            WindowInsetsCompat.CONSUMED
        }
        ViewCompat.requestApplyInsets(content)
    }

    /** Something changed in the system: the page looks again (`src/lib/phone.ts`). */
    private fun tell(what: String, value: String = "null") {
        page?.post {
            page?.evaluateJavascript(
                "window.flymailSystem && window.flymailSystem('$what', $value)",
                null,
            )
        }
    }

    /** The colors of the clock and the battery, over the page's own theme. */
    fun bars(dark: Boolean) = runOnUiThread {
        val clear = android.graphics.Color.TRANSPARENT
        val style =
            if (dark) SystemBarStyle.dark(clear) else SystemBarStyle.light(clear, clear)
        enableEdgeToEdge(style, style)
        window.isNavigationBarContrastEnforced = false
    }

    fun insets() = insets

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        tell("theme")
    }

    override fun onStart() {
        super.onStart()
        inFront = true
        Native.call("front", "true")
        Notices.clear(this)
        AlwaysOn.startIfWanted(this)
    }

    override fun onResume() {
        super.onResume()
        // The last one added goes first.
        back.remove()
        onBackPressedDispatcher.addCallback(this, back)
        tell("phone")
    }

    override fun onStop() {
        inFront = false
        Native.call("front", "false")
        Work.leave(this)
        super.onStop()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        read(intent)
    }

    private fun read(intent: Intent) {
        val data = intent.data
        val target = intent.getStringExtra(TARGET)
        val opened =
            when {
                target != null ->
                    JSONObject().put("kind", "notification").put("target", JSONObject(target))
                data?.scheme == "mailto" ->
                    JSONObject().put("kind", "mailto").put("url", data.toString())
                intent.action == Intent.ACTION_SEND ->
                    shared(
                        intent,
                        listOfNotNull(
                            IntentCompat.getParcelableExtra(
                                intent,
                                Intent.EXTRA_STREAM,
                                Uri::class.java,
                            )
                        ),
                    )
                intent.action == Intent.ACTION_SEND_MULTIPLE ->
                    shared(
                        intent,
                        IntentCompat.getParcelableArrayListExtra(
                                intent,
                                Intent.EXTRA_STREAM,
                                Uri::class.java,
                            )
                            .orEmpty(),
                    )
                else -> return
            }
        Native.call("open", opened.toString())
    }

    private fun shared(intent: Intent, files: List<Uri>): JSONObject {
        val list = JSONArray()
        for (uri in files.take(20)) {
            try {
                list.put(
                    JSONObject()
                        .put("path", Files.read(this, uri.toString()))
                        .put("name", Files.nameOf(this, uri))
                        .put("mime", contentResolver.getType(uri) ?: "application/octet-stream")
                )
            } catch (_: Exception) {
                // One that cannot be read does not stop the others.
            }
        }
        return JSONObject()
            .put("kind", "share")
            .put("subject", intent.getStringExtra(Intent.EXTRA_SUBJECT) ?: "")
            .put("text", intent.getStringExtra(Intent.EXTRA_TEXT) ?: "")
            .put("files", list)
    }

    fun askNotifications() = runOnUiThread {
        notifications.launch(Manifest.permission.POST_NOTIFICATIONS)
    }

    /** The camera reads a QR code, inside the app and without the Google services. */
    fun scan() = runOnUiThread {
        scanner.launch(
            ScanOptions()
                .setDesiredBarcodeFormats(ScanOptions.QR_CODE)
                .setPrompt("Inquadra il codice mostrato da Flymail sul computer")
                .setBeepEnabled(false)
                .setOrientationLocked(false)
        )
    }

    companion object {
        const val TARGET = "target"

        private var current = WeakReference<MainActivity>(null)
        private var askedBefore = false

        @Volatile
        var inFront = false
            private set

        fun need(): MainActivity = current.get() ?: error("the app is not open")
    }
}
