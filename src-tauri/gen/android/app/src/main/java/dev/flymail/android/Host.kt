package dev.flymail.android

import android.net.ConnectivityManager
import android.os.Build
import android.provider.Settings
import org.json.JSONArray
import org.json.JSONObject
import org.json.JSONTokener

/** Rust asks Kotlin (`flymail_android::call`): a name, JSON in, `{"ok": …}` or `{"error": …}` out. */
object Host {
    private val app get() = FlymailApp.context

    @JvmStatic
    fun call(name: String, input: String): String =
        try {
            JSONObject().put("ok", answer(name, input) ?: JSONObject.NULL).toString()
        } catch (e: Exception) {
            JSONObject().put("error", "${e.javaClass.simpleName}: ${e.message}").toString()
        }

    private fun answer(name: String, input: String): Any? {
        val ask = JSONTokener(input).nextValue() as? JSONObject ?: JSONObject()
        return when (name) {
            "secret.get" -> Secrets.get(app, ask.getString("name"))
            "secret.set" -> done { Secrets.set(app, ask.getString("name"), ask.getString("value")) }
            "secret.delete" -> done { Secrets.delete(app, ask.getString("name")) }
            "dns" -> dns()
            "device.name" -> deviceName()
            "notify" -> done { Notices.show(app, ask) }
            "alarm" -> done { Work.alarm(app, if (ask.isNull("at")) null else ask.getLong("at")) }
            "work" -> done { Work.passNow(app) }
            "install" -> done { Files.install(app, ask.getString("path")) }
            "handOver" ->
                done {
                    Files.handOver(
                        app,
                        ask.getString("path"),
                        ask.getString("mime"),
                        ask.getBoolean("share"),
                    )
                }
            "shareText" -> done { Files.shareText(app, ask.getString("text")) }
            "save" ->
                Files.save(app, ask.getString("path"), ask.getString("name"), ask.getString("mime"))
            "view" -> done { Files.view(app, ask.getString("uri")) }
            "read" -> Files.read(app, ask.getString("uri"))
            "scan" -> done { MainActivity.need().scan() }
            "phone.status" -> Phone.status(app)
            "phone.ask" -> done { Phone.ask(MainActivity.need(), ask.getString("what")) }
            "phone.alwaysOn" -> done { AlwaysOn.set(app, ask.getBoolean("on")) }
            "phone.noticeStyle" -> done { Notices.setStyle(app, ask.getString("style")) }
            "phone.every" -> done { Work.setEvery(app, ask.getInt("minutes")) }
            "ai.status" -> Ai.status(ask.getString("model"))
            "ai.models" -> Ai.models()
            "ai.prepare" -> done { Ai.prepare(ask.getString("model")) }
            "ai.ask" ->
                Ai.ask(
                    ask.getString("model"),
                    ask.getString("rules"),
                    ask.getString("text"),
                    ask.getInt("most"),
                )
            else -> throw IllegalArgumentException("unknown request $name")
        }
    }

    /** Rust expects `null` from what has nothing to say. */
    private fun done(work: () -> Unit): Any? {
        work()
        return null
    }

    private fun dns(): JSONArray {
        val network = app.getSystemService(ConnectivityManager::class.java)
        val servers = network.getLinkProperties(network.activeNetwork)?.dnsServers.orEmpty()
        // A link-local address needs the name of its interface: the others are enough.
        return JSONArray(servers.filter { !it.isLinkLocalAddress }.map { it.hostAddress })
    }

    private fun deviceName(): String =
        Settings.Global.getString(app.contentResolver, Settings.Global.DEVICE_NAME)
            ?.takeIf { it.isNotBlank() } ?: Build.MODEL
}
