package dev.flymail.android

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import org.json.JSONObject

/** Notifications, one channel for each topic (`src-tauri/src/notify.rs`). */
object Notices {
    private const val GROUP = "mail"
    private const val SUMMARY = 1
    /** Sounds belong to the channel: what must stay quiet has its own. */
    private const val QUIET = "-quiet"

    fun prepare(context: Context) {
        val manager = context.getSystemService(NotificationManager::class.java)
        val high = NotificationManager.IMPORTANCE_HIGH
        val low = NotificationManager.IMPORTANCE_LOW
        val channels =
            listOf(
                Triple("mail", "Posta", NotificationManager.IMPORTANCE_DEFAULT),
                Triple("reminders", "Ricorda dopo", high),
                Triple("events", "Eventi del calendario", high),
                Triple("accounts", "Account da ricollegare", high),
                Triple("mail$QUIET", "Posta, senza suono", low),
                Triple("reminders$QUIET", "Ricorda dopo, senza suono", low),
                Triple("events$QUIET", "Eventi, senza suono", low),
                Triple("accounts$QUIET", "Account, senza suono", low),
                Triple(WORKING, "Lavoro in corso", NotificationManager.IMPORTANCE_MIN),
            )
        for ((id, name, importance) in channels) {
            manager.createNotificationChannel(
                NotificationChannel(id, name, importance).apply { setShowBadge(id != WORKING) }
            )
        }
    }

    fun show(context: Context, notice: JSONObject) {
        val manager = NotificationManagerCompat.from(context)
        if (!manager.areNotificationsEnabled()) return
        val topic = notice.getString("topic")
        val target = notice.getJSONObject("target")
        val body = notice.getString("body")
        val sound = notice.getBoolean("sound")
        val id = target.toString().hashCode()
        val builder =
            NotificationCompat.Builder(context, if (sound) topic else topic + QUIET)
                .setSmallIcon(R.drawable.ic_notice)
                .setColor(context.getColor(R.color.brand))
                .setContentTitle(notice.getString("title"))
                .setContentText(body.lineSequence().first())
                .setStyle(NotificationCompat.BigTextStyle().bigText(body))
                .setAutoCancel(true)
                .setContentIntent(open(context, target))
        when (topic) {
            "mail" -> builder.setCategory(NotificationCompat.CATEGORY_EMAIL).setGroup(GROUP)
            "events" -> builder.setCategory(NotificationCompat.CATEGORY_EVENT)
            "reminders" -> builder.setCategory(NotificationCompat.CATEGORY_REMINDER)
        }
        if (topic == "mail" && target.getString("kind") == "thread") {
            val thread = target.getLong("id")
            builder
                .addAction(0, "Già letto", act(context, thread, "read", id))
                .addAction(0, "Archivia", act(context, thread, "archive", id))
                .addAction(0, "Elimina", act(context, thread, "trash", id))
        }
        try {
            manager.notify(id, builder.build())
            if (topic == "mail") manager.notify(SUMMARY, summary(context))
        } catch (_: SecurityException) {
            // The permission went away in the meantime.
        }
    }

    /** Holds together the messages; Android wants it. */
    private fun summary(context: Context) =
        NotificationCompat.Builder(context, "mail$QUIET")
            .setSmallIcon(R.drawable.ic_notice)
            .setColor(context.getColor(R.color.brand))
            .setGroup(GROUP)
            .setGroupSummary(true)
            .setGroupAlertBehavior(NotificationCompat.GROUP_ALERT_CHILDREN)
            .setAutoCancel(true)
            .setContentIntent(open(context, null))
            .build()

    fun open(context: Context, target: JSONObject?): PendingIntent {
        val intent =
            Intent(context, MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        target?.let { intent.putExtra(MainActivity.TARGET, it.toString()) }
        return PendingIntent.getActivity(
            context,
            target?.toString().hashCode(),
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }

    private fun act(context: Context, thread: Long, action: String, notice: Int): PendingIntent {
        val intent =
            Intent(context, ActReceiver::class.java)
                .putExtra("thread", thread)
                .putExtra("action", action)
                .putExtra("notice", notice)
        return PendingIntent.getBroadcast(
            context,
            "$thread/$action".hashCode(),
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }

    /** The user is in the app: nothing more to tell. */
    fun clear(context: Context) {
        val manager = context.getSystemService(NotificationManager::class.java)
        for (n in manager.activeNotifications) {
            if (n.notification.channelId.startsWith("mail")) manager.cancel(n.id)
        }
    }

    fun dismiss(context: Context, id: Int) {
        val manager = context.getSystemService(NotificationManager::class.java)
        manager.cancel(id)
        val mail = manager.activeNotifications.filter { it.notification.group == GROUP }
        if (mail.none { it.id != SUMMARY && it.id != id }) manager.cancel(SUMMARY)
    }

    const val WORKING = "working"
}

/** The buttons of a notification. */
class ActReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val ask =
            JSONObject()
                .put("thread", intent.getLongExtra("thread", 0))
                .put("action", intent.getStringExtra("action"))
        Notices.dismiss(context, intent.getIntExtra("notice", 0))
        inBackground { Native.call("act", ask.toString()) }
    }
}
