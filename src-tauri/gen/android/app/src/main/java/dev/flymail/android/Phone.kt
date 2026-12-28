package dev.flymail.android

import android.annotation.SuppressLint
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import androidx.core.app.NotificationManagerCompat
import org.json.JSONArray
import org.json.JSONObject

/** What the system allows, and asking for more. */
object Phone {
    fun status(context: Context): JSONObject =
        JSONObject()
            .put(
                "notifications",
                NotificationManagerCompat.from(context).areNotificationsEnabled(),
            )
            .put(
                "unrestricted",
                context
                    .getSystemService(PowerManager::class.java)
                    .isIgnoringBatteryOptimizations(context.packageName),
            )
            .put("alwaysOn", AlwaysOn.wanted(context))
            .put("every", Work.every(context))
            .put("noticeStyle", Notices.style(context))
            .put("insets", JSONArray(MainActivity.need().insets()))

    // Not on the Play Store: mail that arrives in time is what the user asks for here.
    @SuppressLint("BatteryLife")
    fun ask(activity: MainActivity, what: String) {
        when (what) {
            "notifications" ->
                if (Build.VERSION.SDK_INT >= 33) activity.askNotifications()
                else settings(activity)
            "notificationSettings" -> settings(activity)
            "lightPage" -> activity.bars(false)
            "darkPage" -> activity.bars(true)
            "unrestricted" ->
                activity.startActivity(
                    Intent(
                        Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
                        Uri.fromParts("package", activity.packageName, null),
                    )
                )
        }
    }

    fun settings(activity: Activity) =
        activity.startActivity(
            Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                .putExtra(Settings.EXTRA_APP_PACKAGE, activity.packageName)
        )
}
