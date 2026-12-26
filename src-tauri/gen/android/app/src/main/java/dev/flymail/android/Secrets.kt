package dev.flymail.android

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import android.util.Base64
import java.io.File
import java.security.KeyStore
import java.security.MessageDigest
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Secrets encrypted (AES-256-GCM) by a key of the Android Keystore, that cannot leave the phone's
 * security hardware. One file each in the app's private storage; values go in and out in base64.
 */
object Secrets {
    private const val ALIAS = "flymail"
    private const val CIPHER = "AES/GCM/NoPadding"
    private const val IV = 12

    @Synchronized
    fun get(context: Context, name: String): String? {
        val file = file(context, name)
        if (!file.baseFile.exists()) return null
        val sealed = file.readFully()
        val cipher = Cipher.getInstance(CIPHER)
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, sealed, 0, IV))
        // The name is authenticated: a file cannot take the place of another.
        cipher.updateAAD(name.toByteArray())
        val clear = cipher.doFinal(sealed, IV, sealed.size - IV)
        return Base64.encodeToString(clear, Base64.NO_WRAP).also { clear.fill(0) }
    }

    @Synchronized
    fun set(context: Context, name: String, value: String) {
        val clear = Base64.decode(value, Base64.NO_WRAP)
        val cipher = Cipher.getInstance(CIPHER)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        cipher.updateAAD(name.toByteArray())
        val sealed = cipher.iv + cipher.doFinal(clear)
        clear.fill(0)
        val file = file(context, name)
        val out = file.startWrite()
        try {
            out.write(sealed)
            file.finishWrite(out)
        } catch (e: Exception) {
            file.failWrite(out)
            throw e
        }
    }

    @Synchronized
    fun delete(context: Context, name: String) = file(context, name).delete()

    private fun file(context: Context, name: String): AtomicFile {
        val dir = File(context.noBackupFilesDir, "secrets").apply { mkdirs() }
        val hash = MessageDigest.getInstance("SHA-256").digest(name.toByteArray())
        return AtomicFile(File(dir, hash.joinToString("") { "%02x".format(it) }))
    }

    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        generator.init(
            KeyGenParameterSpec.Builder(
                    ALIAS,
                    KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
                )
                .setKeySize(256)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .build()
        )
        return generator.generateKey()
    }
}
