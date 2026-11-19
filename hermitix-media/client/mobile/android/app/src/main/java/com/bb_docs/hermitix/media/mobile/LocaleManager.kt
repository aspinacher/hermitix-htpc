package com.bb_docs.hermitix.media.mobile

import android.content.Context
import android.content.SharedPreferences
import android.content.res.Configuration
import java.util.Locale

/**
 * 应用内语言切换（中文 / English / 跟随系统）。
 *
 * <p>轻量实现（不引 appcompat）：SharedPreferences 存选择，
 * Activity attachBaseContext 时套 locale；切换后 recreate() 生效。与 TV 端同策略。
 */
object LocaleManager {

    private const val PREFS = "hermitix_locale"
    private const val KEY_LANG = "lang"
    const val SYSTEM = "system"
    const val ZH = "zh"
    const val EN = "en"

    private fun prefs(context: Context): SharedPreferences =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun current(context: Context): String =
        prefs(context).getString(KEY_LANG, SYSTEM) ?: SYSTEM

    /** 循环切换：system → zh → en → system */
    fun next(current: String): String = when (current) {
        SYSTEM -> ZH
        ZH -> EN
        else -> SYSTEM
    }

    fun set(context: Context, lang: String) {
        prefs(context).edit().putString(KEY_LANG, lang).apply()
    }

    /** 在 attachBaseContext 里套用语言配置 */
    fun apply(base: Context): Context {
        val lang = current(base)
        if (lang == SYSTEM) return base
        val locale = Locale(lang)
        Locale.setDefault(locale)
        val config = Configuration(base.resources.configuration)
        config.setLocale(locale)
        config.setLayoutDirection(locale)
        return base.createConfigurationContext(config)
    }
}
