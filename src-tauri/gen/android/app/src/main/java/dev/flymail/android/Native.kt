package dev.flymail.android

/**
 * Kotlin asks Rust (`src-tauri/src/phone.rs`). `pass`, `leave`, `alerts` and `act` take their time:
 * never from the main thread.
 */
object Native {
    init {
        System.loadLibrary("flymail_lib")
        start(Host::class.java)
    }

    private external fun start(host: Class<*>)

    external fun call(name: String, input: String): String
}
