package dev.flymail.android

import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import kotlin.concurrent.thread

/**
 * For who wants new messages at once: keeps the app awake, with a notification that Android
 * requires. With the app alive its connections do the work; without it, a round every few minutes.
 */
class AlwaysOn : Service() {
    @Volatile private var running = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val notice =
            NotificationCompat.Builder(this, Notices.WORKING)
                .setSmallIcon(R.drawable.ic_notice)
                .setContentTitle("Flymail è connesso")
                .setContentText("I nuovi messaggi arrivano subito")
                .setOngoing(true)
                .setContentIntent(Notices.open(this, null))
                .build()
        val type =
            if (Build.VERSION.SDK_INT >= 34) ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE else 0
        ServiceCompat.startForeground(this, NOTICE, notice, type)
        if (!running) {
            running = true
            thread {
                while (running) {
                    if (!MainActivity.inFront) Native.call("pass", "news")
                    Thread.sleep(EVERY)
                }
            }
        }
        return START_STICKY
    }

    override fun onDestroy() {
        running = false
        super.onDestroy()
    }

    companion object {
        private const val NOTICE = 3
        private const val EVERY = 2 * 60 * 1000L
        private const val WANTED = "alwaysOn"

        private fun choices(context: Context) =
            context.getSharedPreferences("phone", Context.MODE_PRIVATE)

        fun wanted(context: Context) = choices(context).getBoolean(WANTED, false)

        fun set(context: Context, on: Boolean) {
            choices(context).edit().putBoolean(WANTED, on).apply()
            if (on) startIfWanted(context) else context.stopService(service(context))
            Work.nextLook(context)
        }

        fun startIfWanted(context: Context) {
            if (!wanted(context)) return
            try {
                context.startForegroundService(service(context))
            } catch (_: IllegalStateException) {
                // Not from here: it starts when the app opens.
            }
        }

        private fun service(context: Context) = Intent(context, AlwaysOn::class.java)
    }
}
