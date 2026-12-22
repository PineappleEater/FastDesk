package com.fastdesk.mobile

import android.content.Context
import android.content.res.Configuration
import android.content.res.Resources
import java.util.Locale

/** The language of the interface. Follows the system unless the user picked one in Settings. */
internal enum class AppLanguage(val tag: String, val label: Int) {
    SYSTEM("", R.string.home_theme_system),
    CHINESE("zh-CN", R.string.home_language_zh),
    ENGLISH("en", R.string.home_language_en);

    companion object {
        private const val KEY = "app_language"
        private fun prefs(context: Context) = context.getSharedPreferences("fastdesk_mobile", Context.MODE_PRIVATE)

        fun current(context: Context): AppLanguage =
            prefs(context).getString(KEY, "").let { saved -> entries.firstOrNull { it.tag == saved } ?: SYSTEM }

        fun save(context: Context, language: AppLanguage) {
            // The activity restarts right after this, so the choice has to be written already.
            prefs(context).edit().putString(KEY, language.tag).commit()
        }

        /** Resources and [words] in the chosen language for everything the activity shows. */
        fun wrap(base: Context): Context {
            val language = current(base)
            val locale = if (language == SYSTEM) Resources.getSystem().configuration.locales[0]
                else Locale.forLanguageTag(language.tag)
            Locale.setDefault(locale)
            if (language == SYSTEM) return base
            return base.createConfigurationContext(Configuration(base.resources.configuration).apply { setLocale(locale) })
        }
    }
}

internal fun words(zh: String, en: String) = if (Locale.getDefault().language == "zh") zh else en
