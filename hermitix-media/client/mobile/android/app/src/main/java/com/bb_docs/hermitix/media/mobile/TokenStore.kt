package com.bb_docs.hermitix.media.mobile

import android.content.Context
import androidx.security.crypto.EncryptedSharedPreferences
import androidx.security.crypto.MasterKey

/**
 * Token 与服务器地址的安全存储（EncryptedSharedPreferences，AES256-GCM）。
 *
 * <p>对标后续方案 §二：绑定换来的 7 天 access_token 不得明文落盘；
 * 杀进程重开后凭 token 自动进入媒体库。
 */
class TokenStore(context: Context) {

    private val prefs = EncryptedSharedPreferences.create(
        context,
        "hermitix_mobile",
        MasterKey.Builder(context).setKeyScheme(MasterKey.KeyScheme.AES256_GCM).build(),
        EncryptedSharedPreferences.PrefKeyEncryptionScheme.AES256_SIV,
        EncryptedSharedPreferences.PrefValueEncryptionScheme.AES256_GCM,
    )

    fun token(): String = prefs.getString(KEY_TOKEN, "").orEmpty()

    fun baseUrl(): String = prefs.getString(KEY_BASE_URL, "").orEmpty()

    fun save(url: String, token: String) {
        prefs.edit().putString(KEY_BASE_URL, url).putString(KEY_TOKEN, token).apply()
    }

    fun clear() {
        prefs.edit().clear().apply()
    }

    private companion object {
        const val KEY_TOKEN = "token"
        const val KEY_BASE_URL = "baseUrl"
    }
}
