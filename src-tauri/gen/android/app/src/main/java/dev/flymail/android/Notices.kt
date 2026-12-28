package dev.flymail.android

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Shader
import android.graphics.Typeface
import android.util.Base64
import android.util.Log
import android.widget.RemoteViews
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.Person
import androidx.core.content.pm.ShortcutInfoCompat
import androidx.core.content.pm.ShortcutManagerCompat
import androidx.core.graphics.drawable.IconCompat
import org.json.JSONObject

/** Notifications, one channel for each topic (`src-tauri/src/notify.rs`). */
object Notices {
    /** Followed by the account: each one has its own group. */
    private const val GROUP = "mail:"
    private const val STYLE = "noticeStyle"
    /** The color of the account next to the name of who wrote… */
    private const val LINE = "line"
    /** …or around the picture. */
    private const val RING = "ring"
    private const val PICTURE = 192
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

    private fun choices(context: Context) =
        context.getSharedPreferences("phone", Context.MODE_PRIVATE)

    fun style(context: Context): String = choices(context).getString(STYLE, LINE) ?: LINE

    fun setStyle(context: Context, style: String) =
        choices(context).edit().putString(STYLE, if (style == RING) RING else LINE).apply()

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
        val account = notice.optJSONObject("account")
        val group = GROUP + (account?.optLong("id") ?: 0)
        when (topic) {
            "mail" -> {
                builder.setCategory(NotificationCompat.CATEGORY_EMAIL).setGroup(group)
                if (account != null) {
                    if (style(context) == RING) ringed(context, builder, notice, account)
                    else lined(context, builder, notice, account)
                }
            }
            "events" -> builder.setCategory(NotificationCompat.CATEGORY_EVENT)
            "reminders" -> builder.setCategory(NotificationCompat.CATEGORY_REMINDER)
        }
        if (topic == "mail" && target.getString("kind") == "thread") {
            val thread = target.getLong("id")
            builder
                .addAction(0, "Già letto", act(context, thread, "read", id))
                .addAction(0, "Elimina", act(context, thread, "trash", id))
                .addAction(0, "Archivia", act(context, thread, "archive", id))
        }
        try {
            manager.notify(id, builder.build())
            if (topic == "mail") manager.notify(group, 0, summary(context, group, account))
        } catch (_: SecurityException) {
            // The permission went away in the meantime.
        }
    }

    /**
     * A line of the color of the account next to who wrote. Android takes the colors away from
     * the title of any notification, so the line is in a layout of ours. In a group Android
     * puts the picture of who wrote on the left; alone, the app's sign, and the picture on the
     * right: only a conversation has it on the left, and that has no room for a layout.
     */
    private fun lined(
        context: Context,
        builder: NotificationCompat.Builder,
        notice: JSONObject,
        account: JSONObject,
    ) {
        val color = tint(context, account.getJSONObject("color"))
        val sender = notice.optJSONObject("sender")
        val title = sender?.text("name")?.ifEmpty { null } ?: notice.getString("title")
        val body = notice.getString("body")
        fun content(text: String, lines: Int) =
            RemoteViews(context.packageName, R.layout.notice_line).apply {
                setInt(R.id.notice_mark, "setColorFilter", color)
                setTextViewText(R.id.notice_title, title)
                setTextViewText(R.id.notice_text, text)
                setInt(R.id.notice_text, "setMaxLines", lines)
            }
        builder
            .setContentTitle(title)
            .setStyle(NotificationCompat.DecoratedCustomViewStyle())
            .setCustomContentView(content(body.lineSequence().first(), 1))
            .setCustomBigContentView(content(body, 8))
        if (sender == null) return
        account.text("label")?.let(builder::setSubText)
        builder
            .setLargeIcon(portrait(context, sender, null))
            .setWhen(sender.getLong("at"))
            .setShowWhen(true)
    }

    /**
     * The picture of who wrote, in a ring of the color of the account, takes the place of the
     * app's sign, which becomes a small one on its corner. Android draws it so only for a
     * conversation, which needs a shortcut.
     */
    private fun ringed(
        context: Context,
        builder: NotificationCompat.Builder,
        notice: JSONObject,
        account: JSONObject,
    ) {
        // Without it there are many messages at once: "6 nuovi messaggi · PoliTo".
        val sender = notice.optJSONObject("sender") ?: return
        val color = tint(context, account.getJSONObject("color"))
        account.text("label")?.let(builder::setSubText)
        val name = sender.getString("name").ifEmpty { "?" }
        val address = sender.getString("address")
        val picture = IconCompat.createWithBitmap(portrait(context, sender, color))
        val person = Person.Builder().setName(name).setKey(address).setIcon(picture).build()
        val whole = notice.getString("body")
        val style =
            NotificationCompat.MessagingStyle(Person.Builder().setName("Io").build())
                .setConversationTitle(name)
                .setGroupConversation(false)
                .addMessage(whole, sender.getLong("at"), person)
        builder
            .setContentTitle(name)
            .setStyle(style)
            .setWhen(sender.getLong("at"))
            .setShowWhen(true)
        try {
            val shortcut =
                // One for each account the person writes to: the color is part of the picture.
                ShortcutInfoCompat.Builder(context, "from:${account.getLong("id")}:$address")
                    .setLongLived(true)
                    .setShortLabel(name)
                    .setPerson(person)
                    .setIcon(picture)
                    .setIntent(
                        Intent(context, MainActivity::class.java)
                            .setAction(Intent.ACTION_VIEW)
                            .putExtra(MainActivity.TARGET, notice.getJSONObject("target").toString())
                    )
                    .build()
            ShortcutManagerCompat.pushDynamicShortcut(context, shortcut)
            builder.setShortcutInfo(shortcut)
        } catch (e: Exception) {
            // Without it the notification is a plain one, with all its text.
            Log.w("Flymail", "no shortcut for a notification", e)
        }
    }

    private fun tint(context: Context, pair: JSONObject): Int {
        val night = context.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK
        val dark = night == Configuration.UI_MODE_NIGHT_YES
        return Color.parseColor(pair.getString(if (dark) "dark" else "light"))
    }

    private fun JSONObject.text(name: String) = if (isNull(name)) null else getString(name)

    /** The picture of the message list: a photo, or the initials on their color. */
    private fun portrait(context: Context, sender: JSONObject, ring: Int?): Bitmap {
        val out = Bitmap.createBitmap(PICTURE, PICTURE, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(out)
        val center = PICTURE / 2f
        val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
        val radius = if (ring == null) center else center * 0.82f
        if (ring != null) {
            val width = center * 0.11f
            paint.style = Paint.Style.STROKE
            paint.strokeWidth = width
            paint.color = ring
            canvas.drawCircle(center, center, center - width / 2, paint)
            paint.style = Paint.Style.FILL
        }
        val photo =
            sender.text("picture")?.let {
                val bytes = Base64.decode(it, Base64.DEFAULT)
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
            }
        if (photo != null) {
            // Logos may be see-through.
            paint.color = Color.WHITE
            canvas.drawCircle(center, center, radius, paint)
            val scale = radius * 2 / minOf(photo.width, photo.height)
            val place =
                Matrix().apply {
                    setScale(scale, scale)
                    postTranslate(
                        center - photo.width * scale / 2,
                        center - photo.height * scale / 2,
                    )
                }
            paint.shader =
                BitmapShader(photo, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP).apply {
                    setLocalMatrix(place)
                }
            canvas.drawCircle(center, center, radius, paint)
            return out
        }
        paint.color = tint(context, sender.getJSONObject("paper"))
        canvas.drawCircle(center, center, radius, paint)
        paint.color = tint(context, sender.getJSONObject("ink"))
        paint.textAlign = Paint.Align.CENTER
        paint.typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        paint.textSize = radius * 0.76f
        val middle = center - (paint.descent() + paint.ascent()) / 2
        canvas.drawText(sender.getString("initials"), center, middle, paint)
        return out
    }

    /** Holds together the messages of an account; Android wants it. */
    private fun summary(context: Context, group: String, account: JSONObject?) =
        NotificationCompat.Builder(context, "mail$QUIET")
            .setSmallIcon(R.drawable.ic_notice)
            .setColor(context.getColor(R.color.brand))
            .setSubText(account?.text("label"))
            .setGroup(group)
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
            if (n.notification.channelId.startsWith("mail")) manager.cancel(n.tag, n.id)
        }
        // They were only for the notifications: the app's icon does not list who wrote.
        ShortcutManagerCompat.removeAllDynamicShortcuts(context)
    }

    fun dismiss(context: Context, id: Int) {
        val manager = context.getSystemService(NotificationManager::class.java)
        val all = manager.activeNotifications
        manager.cancel(id)
        val group = all.find { it.id == id && it.tag == null }?.notification?.group ?: return
        val others = all.filter { it.notification.group == group && it.tag == null && it.id != id }
        if (others.isEmpty()) manager.cancel(group, 0)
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
