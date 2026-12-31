package dev.flymail.android

import android.util.Log
import com.google.mlkit.genai.common.DownloadStatus
import com.google.mlkit.genai.common.FeatureStatus
import com.google.mlkit.genai.common.GenAiException
import com.google.mlkit.genai.prompt.GenerateContentRequest
import com.google.mlkit.genai.prompt.Generation
import com.google.mlkit.genai.prompt.TextPart
import com.google.mlkit.genai.prompt.generateContentRequest
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.json.JSONObject

/**
 * Gemini Nano, the model that Android keeps in the phone (`src-tauri/src/ai/nano.rs`). The text
 * never leaves it. It answers only while the app is in front.
 */
object Ai {
    private const val TIMEOUT = 90_000L
    private val model by lazy { Generation.getClient() }
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    @Volatile private var downloading = false
    @Volatile private var bytes = 0L

    fun status(): JSONObject {
        val state =
            try {
                when (runBlocking { withTimeout(10_000) { model.checkStatus() } }) {
                    FeatureStatus.AVAILABLE -> "ready"
                    FeatureStatus.DOWNLOADING -> "downloading"
                    FeatureStatus.DOWNLOADABLE -> if (downloading) "downloading" else "downloadable"
                    else -> "missing"
                }
            } catch (e: Exception) {
                // Phones without the service of the system end here.
                Log.i("Flymail", "no model on this phone", e)
                "missing"
            }
        return JSONObject()
            .put("engine", "nano")
            .put("state", state)
            .put("megabytes", if (downloading) bytes / 1_000_000 else JSONObject.NULL)
    }

    fun prepare() {
        if (downloading) return
        downloading = true
        bytes = 0
        scope.launch {
            try {
                model.download().collect {
                    when (it) {
                        is DownloadStatus.DownloadProgress -> bytes = it.totalBytesDownloaded
                        is DownloadStatus.DownloadFailed ->
                            Log.w("Flymail", "the model was not downloaded: ${it.e.message}")
                        else -> {}
                    }
                }
            } catch (e: Exception) {
                Log.w("Flymail", "the model was not downloaded: ${e.message}")
            } finally {
                downloading = false
            }
        }
    }

    fun ask(rules: String, text: String, most: Int): String =
        try {
            runBlocking {
                withTimeout(TIMEOUT) {
                    val answer = model.generateContent(fitting(rules, text, most))
                    answer.candidates.firstOrNull()?.text ?: ""
                }
            }
        } catch (e: GenAiException) {
            val busy =
                e.errorCode == GenAiException.ErrorCode.BUSY ||
                    e.errorCode == GenAiException.ErrorCode.PER_APP_BATTERY_USE_QUOTA_EXCEEDED
            throw IllegalStateException("${if (busy) "ai:busy" else "ai:failed"} ${e.errorCode}")
        }

    /** The question, with less and less of the text until it is as short as the model needs. */
    private suspend fun fitting(rules: String, text: String, most: Int): GenerateContentRequest {
        val room = model.getTokenLimit() - most
        var kept = text
        while (true) {
            val request =
                generateContentRequest(TextPart("$rules\n\n$kept")) {
                    temperature = 0.3f
                    maxOutputTokens = most
                }
            if (kept.length < 400 || model.countTokens(request).totalTokens <= room) return request
            // The end holds the request of the user: what goes is in the middle.
            val half = kept.length * 3 / 8
            kept = kept.take(half) + "\n[…]\n" + kept.takeLast(half)
        }
    }
}
