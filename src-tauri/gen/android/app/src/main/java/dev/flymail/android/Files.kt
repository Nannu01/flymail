package dev.flymail.android

import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.MediaStore
import android.provider.OpenableColumns
import androidx.core.content.FileProvider
import java.io.File
import java.util.UUID

/** Files that go to other apps and come from them. */
object Files {
    /** The only folder other apps may read from, one file at a time (`file_paths.xml`). */
    fun shared(context: Context) = File(context.cacheDir, "shared").apply { mkdirs() }

    private fun address(context: Context, path: String): Uri {
        val file = File(path).canonicalFile
        require(file.parentFile == shared(context).canonicalFile) { "not a shared file" }
        return FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", file)
    }

    private fun show(context: Context, intent: Intent) {
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        context.startActivity(
            Intent.createChooser(intent, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        )
    }

    fun handOver(context: Context, path: String, mime: String, share: Boolean) {
        val uri = address(context, path)
        if (share) {
            val intent = Intent(Intent.ACTION_SEND).setType(mime).putExtra(Intent.EXTRA_STREAM, uri)
            intent.clipData = android.content.ClipData.newRawUri(null, uri)
            show(context, intent)
        } else {
            show(context, Intent(Intent.ACTION_VIEW).setDataAndType(uri, mime))
        }
    }

    fun shareText(context: Context, text: String) =
        show(context, Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text))

    /** The system asks the user, and wants the same signature as the app installed. */
    fun install(context: Context, path: String) {
        context.startActivity(
            Intent(Intent.ACTION_VIEW)
                .setDataAndType(address(context, path), "application/vnd.android.package-archive")
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        )
    }

    fun save(context: Context, path: String, name: String, mime: String): String {
        val downloads = MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
        val values =
            ContentValues().apply {
                put(MediaStore.Downloads.DISPLAY_NAME, name)
                put(MediaStore.Downloads.MIME_TYPE, mime)
                put(MediaStore.Downloads.IS_PENDING, 1)
            }
        val resolver = context.contentResolver
        val uri = resolver.insert(downloads, values) ?: error("no place for the file")
        try {
            resolver.openOutputStream(uri)!!.use { out -> File(path).inputStream().use { it.copyTo(out) } }
            values.clear()
            values.put(MediaStore.Downloads.IS_PENDING, 0)
            resolver.update(uri, values, null, null)
        } catch (e: Exception) {
            resolver.delete(uri, null, null)
            throw e
        }
        return uri.toString()
    }

    fun view(context: Context, address: String) {
        val uri = Uri.parse(address)
        require(uri.scheme == "content") { "not a saved file" }
        show(
            context,
            Intent(Intent.ACTION_VIEW).setDataAndType(uri, context.contentResolver.getType(uri)),
        )
    }

    /** Copies what an address holds; returns where. */
    fun read(context: Context, address: String): String {
        val file = File(shared(context), UUID.randomUUID().toString())
        val uri = Uri.parse(address)
        // An app could give the address of one of our own private files.
        require(uri.scheme == "content" && uri.authority != "${context.packageName}.fileprovider") {
            "not a file of another app"
        }
        context.contentResolver.openInputStream(uri)!!.use { input ->
            file.outputStream().use { input.copyTo(it) }
        }
        return file.path
    }

    fun nameOf(context: Context, uri: Uri): String {
        val name =
            context.contentResolver
                .query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
                ?.use { if (it.moveToFirst()) it.getString(0) else null }
        return name ?: uri.lastPathSegment ?: "file"
    }

    /** What was shared long ago and nobody took. */
    fun tidy(context: Context) {
        val old = System.currentTimeMillis() - 24 * 60 * 60 * 1000
        shared(context).listFiles()?.filter { it.lastModified() < old }?.forEach { it.delete() }
    }
}
