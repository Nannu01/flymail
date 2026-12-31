package dev.flymail.android

import android.util.Log
import com.google.mlkit.genai.common.DownloadStatus
import com.google.mlkit.genai.common.FeatureStatus
import com.google.mlkit.genai.common.GenAiException
import com.google.mlkit.genai.prompt.GenerateContentRequest
import com.google.mlkit.genai.prompt.Generation
import com.google.mlkit.genai.prompt.GenerativeModel
import com.google.mlkit.genai.prompt.ModelPreference
import com.google.mlkit.genai.prompt.ModelReleaseStage
import com.google.mlkit.genai.prompt.TextPart
import com.google.mlkit.genai.prompt.generateContentRequest
import com.google.mlkit.genai.prompt.generationConfig
import com.google.mlkit.genai.prompt.modelConfig
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.json.JSONArray
import org.json.JSONObject

/**
 * Gemini Nano, the model that Android keeps in the phone (`src-tauri/src/ai/nano.rs`). The text
 * never leaves it. It answers only while the app is in front.
 */
object Ai {
    private const val TIMEOUT = 90_000L
    /** The one of the system, and the others a newer phone may have. */
    private val clients = ConcurrentHashMap<String, GenerativeModel>()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    @Volatile private var downloading = false
    @Volatile private var bytes = 0L

    private fun client(id: String): GenerativeModel =
        clients.getOrPut(id) {
            when (id) {
                "fast" -> Generation.getClient(chosen(ModelReleaseStage.STABLE, ModelPreference.FAST))
                "full" -> Generation.getClient(chosen(ModelReleaseStage.STABLE, ModelPreference.FULL))
                "preview" ->
                    Generation.getClient(chosen(ModelReleaseStage.PREVIEW, ModelPreference.FULL))
                else -> Generation.getClient()
            }
        }

    private fun chosen(stage: Int, wish: Int) = generationConfig {
        modelConfig = modelConfig {
            releaseStage = stage
            preference = wish
        }
    }

    private fun stateOf(id: String): String =
        try {
            when (runBlocking { withTimeout(10_000) { client(id).checkStatus() } }) {
                FeatureStatus.AVAILABLE -> "ready"
                FeatureStatus.DOWNLOADING -> "downloading"
                FeatureStatus.DOWNLOADABLE -> if (downloading) "downloading" else "downloadable"
                else -> "missing"
            }
        } catch (e: Exception) {
            // Phones without the service of the system end here.
            Log.i("Flymail", "no model $id on this phone", e)
            "missing"
        }

    /** The one the user chose, or the usual one if this phone does not have it. */
    private fun usable(id: String) =
        if (id != "auto" && stateOf(id) == "missing") "auto" else id

    fun status(id: String): JSONObject =
        JSONObject()
            .put("engine", "nano")
            .put("state", stateOf(usable(id)))
            .put("megabytes", if (downloading) bytes / 1_000_000 else JSONObject.NULL)

    /** All of them, with the name the system gives to each. */
    fun models(): JSONArray {
        val all = JSONArray()
        for (id in listOf("auto", "fast", "full", "preview")) {
            val state = stateOf(id)
            val name =
                if (state != "ready") null
                else
                    try {
                        runBlocking { withTimeout(5_000) { client(id).getBaseModelName() } }
                    } catch (e: Exception) {
                        null
                    }
            all.put(
                JSONObject().put("id", id).put("state", state).put("name", name ?: JSONObject.NULL)
            )
        }
        return all
    }

    fun prepare(id: String) {
        val model = client(usable(id))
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

    fun ask(id: String, rules: String, text: String, most: Int): String =
        try {
            val model = client(usable(id))
            runBlocking {
                withTimeout(TIMEOUT) {
                    val answer = model.generateContent(fitting(model, rules, text, most))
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
    private suspend fun fitting(
        model: GenerativeModel,
        rules: String,
        text: String,
        most: Int,
    ): GenerateContentRequest {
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
