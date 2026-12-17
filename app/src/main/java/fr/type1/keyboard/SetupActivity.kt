package fr.type1.keyboard

import android.content.Intent
import android.os.Bundle
import android.provider.Settings
import android.view.inputmethod.InputMethodManager
import android.widget.Button
import android.widget.TextView
import fr.type1.keyboard.core.PersonalDictionary

/** Setup page: enable the IME and pick it. */
class SetupActivity : SettingsPageActivity() {

	override val contentLayout: Int = R.layout.activity_setup
	override val headerTitle: Int = R.string.setup_title

	private lateinit var personalDictionarySwitch: Type1Switch
	private lateinit var personalDictionaryStatus: TextView

	override fun onCreate(savedInstanceState: Bundle?) {
		super.onCreate(savedInstanceState)

		findViewById<Button>(R.id.enableButton).setOnClickListener {
			startActivity(Intent(Settings.ACTION_INPUT_METHOD_SETTINGS))
		}

		findViewById<Button>(R.id.selectButton).setOnClickListener {
			val imm = getSystemService(INPUT_METHOD_SERVICE) as InputMethodManager
			imm.showInputMethodPicker()
		}

		personalDictionarySwitch = findViewById(R.id.personalDictionarySwitch)
		personalDictionaryStatus = findViewById(R.id.personalDictionaryStatus)
		personalDictionarySwitch.isChecked = Prefs.allowPersonalDictionaryWrites(this)
		personalDictionarySwitch.setOnCheckedChangeListener { _, enabled ->
			Prefs.setAllowPersonalDictionaryWrites(this, enabled)
			updatePersonalDictionaryStatus()
		}
		findViewById<Button>(R.id.personalDictionaryButton).setOnClickListener {
			runCatching {
				startActivity(Intent(Settings.ACTION_USER_DICTIONARY_SETTINGS))
			}
		}
	}

	override fun onResume() {
		super.onResume()
		updatePersonalDictionaryStatus()
	}

	private fun updatePersonalDictionaryStatus() {
		val available = PersonalDictionary.isAvailable(this)
		val allowed = Prefs.allowPersonalDictionaryWrites(this)
		personalDictionaryStatus.text = when {
			!available -> getString(R.string.setup_personal_dictionary_unavailable)
			allowed -> getString(R.string.setup_personal_dictionary_status_on)
			else -> getString(R.string.setup_personal_dictionary_status_off)
		}
	}
}
