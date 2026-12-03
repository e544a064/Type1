package fr.type1.keyboard

import android.app.AlertDialog
import android.content.Context
import android.graphics.Color
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.SeekBar
import android.widget.TextView

/** A small dependency-free HSV colour picker with a hex field. */
object ColorPickerDialog {
	fun show(
		context: Context,
		title: String,
		initial: Int,
		onPick: (Int) -> Unit,
	) {
		val density = context.resources.displayMetrics.density
		val palette = ThemeManager.palette(context)
		val hsv = FloatArray(3).also { Color.colorToHSV(initial, it) }
		val preview = View(context).apply {
			setBackgroundColor(initial)
		}
		val hue = seekBar(context, 360, hsv[0].toInt(), palette)
		val saturation = seekBar(context, 100, (hsv[1] * 100).toInt(), palette)
		val value = seekBar(context, 100, (hsv[2] * 100).toInt(), palette)
		val hex = EditText(context).apply {
			setSingleLine(true)
			inputType = InputType.TYPE_CLASS_TEXT
			setText(hex(initial))
			setTextColor(palette.text)
			setHintTextColor(palette.muted)
		}
		var updating = false

		fun updateFromBars() {
			if (updating) return
			updating = true
			val color = Color.HSVToColor(
				floatArrayOf(
					hue.progress.toFloat(),
					saturation.progress / 100f,
					value.progress / 100f,
				),
			)
			preview.setBackgroundColor(color)
			hex.setText(hex(color))
			updating = false
		}

		hue.setOnSeekBarChangeListener(simple { updateFromBars() })
		saturation.setOnSeekBarChangeListener(simple { updateFromBars() })
		value.setOnSeekBarChangeListener(simple { updateFromBars() })
		hex.addTextChangedListener(object : TextWatcher {
			override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
			override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) = Unit
			override fun afterTextChanged(s: Editable?) {
				if (updating) return
				val color = parse(s?.toString()) ?: return
				updating = true
				Color.colorToHSV(color, hsv)
				hue.progress = hsv[0].toInt()
				saturation.progress = (hsv[1] * 100).toInt()
				value.progress = (hsv[2] * 100).toInt()
				preview.setBackgroundColor(color)
				updating = false
			}
		})

		val root = LinearLayout(context).apply {
			orientation = LinearLayout.VERTICAL
			setPadding(
				(20 * density).toInt(),
				(8 * density).toInt(),
				(20 * density).toInt(),
				0,
			)
			addView(
				preview,
				LinearLayout.LayoutParams(
					ViewGroup.LayoutParams.MATCH_PARENT,
					(64 * density).toInt(),
				),
			)
			addView(label(context, R.string.theme_hue, palette))
			addView(hue)
			addView(label(context, R.string.theme_saturation, palette))
			addView(saturation)
			addView(label(context, R.string.theme_brightness, palette))
			addView(value)
			addView(label(context, R.string.theme_hex, palette))
			addView(hex)
		}

		AlertDialog.Builder(context)
		.setTitle(title)
		.setView(root)
		.setPositiveButton(android.R.string.ok) { _, _ ->
			onPick(
				Color.HSVToColor(
					floatArrayOf(
						hue.progress.toFloat(),
						saturation.progress / 100f,
						value.progress / 100f,
					),
				),
			)
		}
		.setNegativeButton(android.R.string.cancel, null)
		.show()
	}

	private fun seekBar(
		context: Context,
		max: Int,
		progress: Int,
		palette: ThemePalette,
	): SeekBar {
		return SeekBar(context).apply {
			this.max = max
			this.progress = progress
			progressTintList = android.content.res.ColorStateList.valueOf(palette.primary)
			thumbTintList = android.content.res.ColorStateList.valueOf(palette.primary)
		}
	}

	private fun label(context: Context, text: Int, palette: ThemePalette): TextView {
		return TextView(context).apply {
			setText(text)
			setTextColor(palette.muted)
			textSize = 13f
			setPadding(0, (10 * resources.displayMetrics.density).toInt(), 0, 0)
		}
	}

	private fun simple(onChange: () -> Unit): SeekBar.OnSeekBarChangeListener {
		return object : SeekBar.OnSeekBarChangeListener {
			override fun onProgressChanged(seekBar: SeekBar?, progress: Int, fromUser: Boolean) {
				onChange()
			}

			override fun onStartTrackingTouch(seekBar: SeekBar?) = Unit
			override fun onStopTrackingTouch(seekBar: SeekBar?) = Unit
		}
	}

	private fun hex(color: Int): String {
		return String.format("#%06X", 0xFFFFFF and color)
	}

	private fun parse(value: String?): Int? {
		val text = value?.trim().orEmpty().removePrefix("#")
		if (text.length != 6) return null
		return try {
			Color.parseColor("#$text")
		} catch (_: Exception) {
			null
		}
	}
}
