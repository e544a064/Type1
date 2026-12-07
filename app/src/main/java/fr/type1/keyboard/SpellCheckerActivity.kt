package fr.type1.keyboard

import android.content.ComponentName
import android.content.Intent
import android.os.Bundle
import android.provider.Settings
import android.widget.Button

/**
 * Spell checker page: where to enable it, a shortcut to the system's spell
 * checker settings, and its one behaviour option.
 */
class SpellCheckerActivity : SettingsPageActivity() {

	override val contentLayout: Int = R.layout.activity_spellchecker
	override val headerTitle: Int = R.string.settings_spell_checker

	override fun onCreate(savedInstanceState: Bundle?) {
		super.onCreate(savedInstanceState)

		findViewById<Button>(R.id.spellCheckerSettingsButton).setOnClickListener {
			openSpellCheckerSettings()
		}

		val alternatives = findViewById<Type1Switch>(R.id.spellKnownAlternativesSwitch)
		alternatives.isChecked = Prefs.spellKnownAlternatives(this)
		alternatives.setOnCheckedChangeListener { _, enabled ->
			Prefs.setSpellKnownAlternatives(this, enabled)
		}
	}

	/**
	 * Open the system spell checker screen directly. AOSP exports that
	 * activity, so it is one intent away; on devices without it, fall back to
	 * the language and input screen (one back press from the spell checker).
	 */
	private fun openSpellCheckerSettings() {
		val direct = Intent().setComponent(
			ComponentName(
				"com.android.settings",
				"com.android.settings.Settings\$SpellCheckersSettingsActivity",
			),
		)
		val opened = runCatching { startActivity(direct) }.isSuccess
		if (!opened) {
			runCatching { startActivity(Intent(Settings.ACTION_INPUT_METHOD_SETTINGS)) }
		}
	}
}
