package fr.type1.keyboard

import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.view.View
import android.widget.RadioGroup
import android.widget.TextView

/** Appearance settings: colours and the suggestion, letter and space heights. */
class AppearanceActivity : SettingsPageActivity() {

	override val contentLayout: Int = R.layout.activity_appearance
	override val headerTitle: Int = R.string.settings_appearance

	private lateinit var staticColors: View
	private lateinit var primarySwatch: View
	private lateinit var accentSwatch: View
	private lateinit var primaryValue: TextView
	private lateinit var accentValue: TextView

	override fun onCreate(savedInstanceState: Bundle?) {
		super.onCreate(savedInstanceState)

		staticColors = findViewById(R.id.staticColors)
		primarySwatch = findViewById(R.id.primaryColorSwatch)
		accentSwatch = findViewById(R.id.accentColorSwatch)
		primaryValue = findViewById(R.id.primaryColorValue)
		accentValue = findViewById(R.id.accentColorValue)

		val group = findViewById<RadioGroup>(R.id.themeModeGroup)
		group.check(
			if (Prefs.themeMode(this) == ThemeMode.STATIC) {
				R.id.themeStatic
			} else {
				R.id.themeMaterialYou
			},
		)
		group.setOnCheckedChangeListener { _, checkedId ->
			Prefs.setThemeMode(
				this,
				if (checkedId == R.id.themeStatic) ThemeMode.STATIC else ThemeMode.MATERIAL_YOU,
			)
			recreate()
		}

		val appearance = findViewById<RadioGroup>(R.id.appearanceModeGroup)
		appearance.check(
			when (Prefs.appearanceMode(this)) {
				AppearanceMode.LIGHT -> R.id.appearanceLight
				AppearanceMode.DARK -> R.id.appearanceDark
				AppearanceMode.SYSTEM -> R.id.appearanceSystem
			},
		)
		appearance.setOnCheckedChangeListener { _, checkedId ->
			Prefs.setAppearanceMode(
				this,
				when (checkedId) {
					R.id.appearanceLight -> AppearanceMode.LIGHT
					R.id.appearanceDark -> AppearanceMode.DARK
					else -> AppearanceMode.SYSTEM
				},
			)
			recreate()
		}

		findViewById<View>(R.id.primaryColorRow).setOnClickListener {
			ColorPickerDialog.show(
				this,
				getString(R.string.theme_pick_primary),
				Prefs.themePrimary(this),
			) {
				Prefs.setThemePrimary(this, it)
				recreate()
			}
		}
		findViewById<View>(R.id.accentColorRow).setOnClickListener {
			ColorPickerDialog.show(
				this,
				getString(R.string.theme_pick_accent),
				Prefs.themeAccent(this),
			) {
				Prefs.setThemeAccent(this, it)
				recreate()
			}
		}

		val follow = findViewById<Type1Switch>(R.id.followHostSwitch)
		follow.isChecked = Prefs.followHostApp(this)
		val applyTheme = Runnable {
			if (!isFinishing && !isDestroyed) recreate()
		}
		follow.setOnCheckedChangeListener { _, checked ->
			Prefs.setFollowHostApp(this, checked)
			// Let the switch finish its 200 ms thumb/colour animation before
			// rebuilding the activity with the new palette.
			follow.removeCallbacks(applyTheme)
			follow.postDelayed(applyTheme, 220L)
		}

		updateThemeControls()

		bindSeekBar(
			R.id.suggestionHeightSeek,
			R.id.suggestionHeightValue,
			R.string.setup_height_value,
			Prefs.SUGGESTION_HEIGHT_RANGE,
			Prefs.suggestionRowHeight(this),
		) { Prefs.setSuggestionRowHeight(this, it) }

		bindSeekBar(
			R.id.letterHeightSeek,
			R.id.letterHeightValue,
			R.string.setup_height_value,
			Prefs.LETTER_HEIGHT_RANGE,
			Prefs.letterRowHeight(this),
		) { Prefs.setLetterRowHeight(this, it) }

		bindSeekBar(
			R.id.expandedLetterHeightSeek,
			R.id.expandedLetterHeightValue,
			R.string.setup_height_value,
			Prefs.EXPANDED_LETTER_HEIGHT_RANGE,
			Prefs.expandedLetterRowHeight(this),
		) { Prefs.setExpandedLetterRowHeight(this, it) }

		bindSeekBar(
			R.id.utilityHeightSeek,
			R.id.utilityHeightValue,
			R.string.setup_height_value,
			Prefs.UTILITY_HEIGHT_RANGE,
			Prefs.utilityRowHeight(this),
		) { Prefs.setUtilityRowHeight(this, it) }
	}

	private fun updateThemeControls() {
		val custom = Prefs.themeMode(this) == ThemeMode.STATIC
		staticColors.visibility = if (custom) View.VISIBLE else View.GONE
		val primary = Prefs.themePrimary(this)
		val accent = Prefs.themeAccent(this)
		primarySwatch.background = swatch(primary)
		accentSwatch.background = swatch(accent)
		primaryValue.text = hex(primary)
		accentValue.text = hex(accent)
	}

	private fun swatch(color: Int): GradientDrawable {
		return GradientDrawable().apply {
			shape = GradientDrawable.OVAL
			setColor(color)
			setStroke((2 * resources.displayMetrics.density).toInt(), 0x33FFFFFF)
		}
	}

	private fun hex(color: Int): String {
		return String.format("#%06X", 0xFFFFFF and color)
	}
}
