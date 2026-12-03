package fr.type1.keyboard

import android.app.Activity
import android.os.Bundle
import android.view.WindowManager
import android.widget.SeekBar
import android.widget.TextView

/**
 * Shared scaffold for the settings pages: a sticky title + test field header,
 * followed by a page-specific scrollable body.
 */
abstract class SettingsPageActivity : Activity() {

	protected abstract val contentLayout: Int
	protected abstract val headerTitle: Int
	protected open val headerSubtitle: Int? = null

	override fun onCreate(savedInstanceState: Bundle?) {
		setTheme(ThemeManager.activityTheme(this))
		super.onCreate(savedInstanceState)
		setContentView(contentLayout)
		ThemeManager.applyToActivity(this)
		window.setSoftInputMode(
			WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_HIDDEN
			or WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE
		)
		findViewById<TextView>(R.id.settingsTitle).setText(headerTitle)
		val subtitle = findViewById<TextView>(R.id.settingsSubtitle)
		val subtitleId = headerSubtitle
		if (subtitleId != null) {
			subtitle.setText(subtitleId)
			subtitle.visibility = TextView.VISIBLE
		} else {
			subtitle.visibility = TextView.GONE
		}
	}

	override fun onResume() {
		super.onResume()
		ThemeManager.applyToActivity(this)
	}

	protected fun bindSeekBar(
		seekId: Int,
		valueId: Int,
		labelId: Int,
		range: IntRange,
		initial: Int,
		onValue: (Int) -> Unit,
	) {
		val seek = findViewById<SeekBar>(seekId)
		val value = findViewById<TextView>(valueId)
		val offset = range.first
		seek.max = range.last - offset
		seek.progress = initial - offset
		value.text = getString(labelId, initial)
		seek.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
			override fun onProgressChanged(bar: SeekBar?, progress: Int, fromUser: Boolean) {
				val current = progress + offset
				value.text = getString(labelId, current)
				if (fromUser) onValue(current)
			}

			override fun onStartTrackingTouch(bar: SeekBar?) = Unit

			override fun onStopTrackingTouch(bar: SeekBar?) = Unit
		})
	}
}
