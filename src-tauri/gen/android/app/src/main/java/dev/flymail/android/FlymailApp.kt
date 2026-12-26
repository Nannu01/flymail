package dev.flymail.android

import android.app.Application
import android.system.Os
import java.io.File

/** Prepares what Rust finds in the environment, also when only the work in the background starts. */
class FlymailApp : Application() {
    override fun onCreate() {
        super.onCreate()
        context = this
        // Never in the cloud backups: the database is useless without its key, which stays here.
        val data = File(noBackupFilesDir, "data").apply { mkdirs() }
        Os.setenv("FLYMAIL_DATA_DIR", data.path, true)
        Os.setenv("TMPDIR", cacheDir.path, true)
        Os.setenv("HOME", filesDir.path, true)
        Notices.prepare(this)
        Work.schedule(this)
    }

    companion object {
        lateinit var context: Application
            private set
    }
}
