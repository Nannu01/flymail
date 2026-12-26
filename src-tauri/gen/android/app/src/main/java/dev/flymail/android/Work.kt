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
    private const val EVERY = "every"
    private const val USUAL = 5
    /** Android runs repeated work no more often than this: below it there are the alarms. */
    private const val SYSTEM = 15
    private const val MINUTE = 60 * 1000L

    private val online = Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build()

    private fun choices(context: Context) =
        context.getSharedPreferences("phone", Context.MODE_PRIVATE)

    /** Minutes between two looks for news with the app closed, as the user chose. */
    fun every(context: Context) = choices(context).getInt(EVERY, USUAL)

    fun setEvery(context: Context, minutes: Int) {
        choices(context).edit().putInt(EVERY, minutes.coerceAtLeast(1)).apply()
        schedule(context)
    }

    fun schedule(context: Context) {
        val manager = WorkManager.getInstance(context)
        // The complete round. More often than this there are the short ones of the alarms.
        manager.enqueueUniquePeriodicWork(
            "news",
            ExistingPeriodicWorkPolicy.UPDATE,
            PeriodicWorkRequestBuilder<Round>(
                    every(context).coerceAtLeast(SYSTEM).toLong(),
                    TimeUnit.MINUTES,
                )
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
        nextLook(context)
    }

    /**
     * Sets the alarm of the next short look, one at a time. Also with the phone asleep: Android
     * leaves the network to who is woken this way, for a few seconds.
     */
    fun nextLook(context: Context) {
        val intent = pending(context, LookReceiver::class.java)
        val minutes = every(context)
        if (minutes >= SYSTEM || AlwaysOn.wanted(context)) {
            context.getSystemService(AlarmManager::class.java).cancel(intent)
        } else {
            wake(context, System.currentTimeMillis() + minutes * MINUTE, intent)
        }
    }

    private fun pending(context: Context, receiver: Class<out BroadcastReceiver>) =
        PendingIntent.getBroadcast(
            context,
            0,
            Intent(context, receiver),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

    private fun wake(context: Context, at: Long, intent: PendingIntent) {
        val alarms = context.getSystemService(AlarmManager::class.java)
        if (Build.VERSION.SDK_INT < 31 || alarms.canScheduleExactAlarms()) {
            alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, intent)
        } else {
            alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, intent)
        }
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
        val intent = pending(context, AlarmReceiver::class.java)
        context.getSystemService(AlarmManager::class.java).cancel(intent)
        if (at != null) wake(context, at, intent)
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

/** Time for a short look at the mail: Rust ends it before Android would. */
class LookReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        Work.nextLook(context)
        // In front the connections are open already.
        if (MainActivity.inFront) return
        inBackground { Native.call("pass", "look") }
    }
}

/** A restart, or an update of the app, forgets the alarms. */
class StartReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        AlwaysOn.startIfWanted(context)
        inBackground { Native.call("alerts", "") }
    }
}
