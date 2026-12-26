package dev.flymail.android

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.work.Constraints
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.ForegroundInfo
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.OutOfQuotaPolicy
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.Worker
import androidx.work.WorkerParameters
import androidx.work.workDataOf
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/** When Rust works without the app in front (`src-tauri/src/background.rs`). */
object Work {
    private const val WHAT = "what"
    private const val NOTICE = 2

    private val online = Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build()

    fun schedule(context: Context) {
        val manager = WorkManager.getInstance(context)
        manager.enqueueUniquePeriodicWork(
            "news",
            ExistingPeriodicWorkPolicy.UPDATE,
            PeriodicWorkRequestBuilder<Round>(15, TimeUnit.MINUTES)
                .setConstraints(online)
                .setInputData(workDataOf(WHAT to "news"))
                .build(),
        )
        // The old messages go on arriving at night, without using up battery and data.
        manager.enqueueUniquePeriodicWork(
            "history",
            ExistingPeriodicWorkPolicy.UPDATE,
            PeriodicWorkRequestBuilder<Round>(1, TimeUnit.HOURS)
                .setConstraints(
                    Constraints.Builder()
                        .setRequiredNetworkType(NetworkType.UNMETERED)
                        .setRequiresCharging(true)
                        .build()
                )
                .setInputData(workDataOf(WHAT to "history"))
                .build(),
        )
    }

    fun passNow(context: Context) = once(context, "now", "news")

    /** The user left the app: a message just sent still has to go. */
    fun leave(context: Context) = once(context, "leave", "leave")

    private fun once(context: Context, name: String, what: String) {
        WorkManager.getInstance(context)
            .enqueueUniqueWork(
                name,
                ExistingWorkPolicy.REPLACE,
                OneTimeWorkRequestBuilder<Round>()
                    .setConstraints(online)
                    .setInputData(workDataOf(WHAT to what))
                    .setExpedited(OutOfQuotaPolicy.RUN_AS_NON_EXPEDITED_WORK_REQUEST)
                    .build(),
            )
    }

    fun alarm(context: Context, at: Long?) {
        val alarms = context.getSystemService(AlarmManager::class.java)
        val intent =
            PendingIntent.getBroadcast(
                context,
                0,
                Intent(context, AlarmReceiver::class.java),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
        alarms.cancel(intent)
        if (at == null) return
        if (Build.VERSION.SDK_INT < 31 || alarms.canScheduleExactAlarms()) {
            alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, intent)
        } else {
            alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, intent)
        }
    }

    class Round(context: Context, params: WorkerParameters) : Worker(context, params) {
        override fun doWork(): Result {
            when (val what = inputData.getString(WHAT) ?: "news") {
                "leave" -> Native.call("leave", "")
                else -> Native.call("pass", what)
            }
            return Result.success()
        }

        /** Before Android 12 urgent work shows itself. */
        override fun getForegroundInfo(): ForegroundInfo {
            val notice =
                NotificationCompat.Builder(applicationContext, Notices.WORKING)
                    .setSmallIcon(R.drawable.ic_notice)
                    .setContentTitle("Aggiornamento della posta")
                    .build()
            return ForegroundInfo(NOTICE, notice, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        }
    }
}

/** Keeps a receiver alive while it works, for the few seconds Android allows. */
fun BroadcastReceiver.inBackground(work: () -> Unit) {
    val pending = goAsync()
    thread {
        try {
            work()
        } finally {
            pending.finish()
        }
    }
}

/** An event, "Ricorda dopo" or a message to send: its time has come. */
class AlarmReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        inBackground { Native.call("alerts", "") }
    }
}

/** A restart, or an update of the app, forgets the alarms. */
class StartReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        AlwaysOn.startIfWanted(context)
        inBackground { Native.call("alerts", "") }
    }
}
