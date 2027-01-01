package com.veridex.app.platform

import android.content.Context
import android.content.SharedPreferences
import androidx.security.crypto.EncryptedSharedPreferences
import androidx.security.crypto.MasterKey
import java.security.MessageDigest

/**
 * Android Keystore-backed encrypted secret storage (AES-256-GCM / AES-256-SIV).
 * Stores Gemini API key, per-file lightweight SQLite DB passwords, and OAuth tokens securely.
 */
class SecureVault(context: Context) {
    private val prefs: SharedPreferences by lazy {
        val masterKey = MasterKey.Builder(context.applicationContext)
            .setKeyScheme(MasterKey.KeyScheme.AES256_GCM)
            .build()
        EncryptedSharedPreferences.create(
            context.applicationContext,
            "veridex_secure_vault",
            masterKey,
            EncryptedSharedPreferences.PrefKeyEncryptionScheme.AES256_SIV,
            EncryptedSharedPreferences.PrefValueEncryptionScheme.AES256_GCM,
        )
    }

    fun saveAiApiKey(key: String) {
        val trimmed = key.trim()
        if (trimmed.isEmpty()) {
            prefs.edit().remove(KEY_AI_API).apply()
        } else {
            prefs.edit().putString(KEY_AI_API, trimmed).apply()
        }
    }

    fun loadAiApiKey(): String? = prefs.getString(KEY_AI_API, null)?.takeIf { it.isNotBlank() }

    fun hasAiApiKey(): Boolean = loadAiApiKey() != null

    fun deleteAiApiKey() {
        prefs.edit().remove(KEY_AI_API).apply()
    }

    fun fileDbAccountKey(identifier: String): String {
        val digest = MessageDigest.getInstance("SHA-256")
            .digest(identifier.trim().lowercase().toByteArray(Charsets.UTF_8))
            .joinToString("") { "%02x".format(it) }
        return "sqlite_file_db_pw_${digest.take(16)}"
    }

    fun saveFileDbPassword(identifier: String, password: String) {
        val acct = fileDbAccountKey(identifier)
        val trimmed = password.trim()
        if (trimmed.isEmpty()) {
            prefs.edit().remove(acct).apply()
        } else {
            prefs.edit().putString(acct, trimmed).apply()
        }
    }

    fun loadFileDbPassword(identifier: String): String? =
        prefs.getString(fileDbAccountKey(identifier), null)?.takeIf { it.isNotBlank() }

    fun hasFileDbPassword(identifier: String): Boolean = loadFileDbPassword(identifier) != null

    fun deleteFileDbPassword(identifier: String) {
        prefs.edit().remove(fileDbAccountKey(identifier)).apply()
    }

    fun saveGdriveAccessToken(token: String) {
        val trimmed = token.trim()
        if (trimmed.isEmpty()) {
            prefs.edit().remove(KEY_GDRIVE_TOKEN).apply()
        } else {
            prefs.edit().putString(KEY_GDRIVE_TOKEN, trimmed).apply()
        }
    }

    fun loadGdriveAccessToken(): String? =
        prefs.getString(KEY_GDRIVE_TOKEN, null)?.takeIf { it.isNotBlank() }

    fun deleteGdriveAccessToken() {
        prefs.edit().remove(KEY_GDRIVE_TOKEN).apply()
    }

    companion object {
        private const val KEY_AI_API = "ai_vision_api_key"
        private const val KEY_GDRIVE_TOKEN = "gdrive_access_token"
    }
}
