package fr.type1.keyboard

import android.content.Context
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.StateListDrawable
import android.text.TextUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.PopupWindow
import android.widget.ScrollView
import android.widget.TextView
import kotlin.math.min

/**
 * Target-language chooser for adding the current token to the system personal
 * dictionary. Shows All languages, then the active profile's languages, with a
 * More languages row that expands the remaining supported languages in place.
 */
internal class DictionaryTargetPopup(
	private val context: Context,
	private val palette: ThemePalette,
	private val onPick: (String?) -> Unit,
	private val onDismissed: (DictionaryTargetPopup) -> Unit,
) {

	data class Choice(val label: String, val languageId: String?)

	private var popup: PopupWindow? = null
	private var contentRoot: LinearLayout? = null
	private var rows: LinearLayout? = null
	private var widthPx = 0
	private var maxHeightPx = 0
	private var active: List<Choice> = emptyList()
	private var more: List<Choice> = emptyList()

	fun show(
		anchor: View,
		token: String,
		active: List<Choice>,
		more: List<Choice>,
	): Boolean {
		if (popup?.isShowing == true || anchor.width <= 0) return false
		this.active = active
		this.more = more
		val margin = dp(4f)
		widthPx = (anchor.width - margin * 2).coerceAtLeast(dp(200f)).toInt()
		val initialRows = 1 + active.size + if (more.isNotEmpty()) 1 else 0
		val desiredHeight = heightFor(initialRows)

		// The space above the keyboard is measured on screen, but PopupWindow
		// positions a panel relative to its parent window.
		val onScreen = IntArray(2)
		anchor.getLocationOnScreen(onScreen)
		maxHeightPx = (onScreen[1] - dp(6f)).toInt().coerceAtLeast(dp(96f).toInt())
		val heightPx = min(desiredHeight, maxHeightPx).coerceAtLeast(dp(96f).toInt())

		val view = buildView(token, heightPx)
		val window = PopupWindow(view, widthPx, heightPx, false).apply {
			isTouchable = true
			isFocusable = false
			isOutsideTouchable = true
			// A non-focusable popup only receives outside touches when it has a
			// background, so keep a transparent one.
			setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
			elevation = dp(16f)
			setOnDismissListener {
				popup = null
				contentRoot = null
				rows = null
				onDismissed(this@DictionaryTargetPopup)
			}
		}
		val location = IntArray(2)
		anchor.getLocationInWindow(location)
		val x = (location[0] + margin).toInt()
		val y = (location[1] - heightPx - margin).toInt()
		return try {
			window.showAtLocation(anchor, Gravity.NO_GRAVITY, x, y)
			popup = window
			true
		} catch (_: Exception) {
			false
		}
	}

	fun dismiss() {
		popup?.dismiss()
		popup = null
		rows = null
	}

	private fun buildView(token: String, heightPx: Int): View {
		val root = LinearLayout(context).apply {
			orientation = LinearLayout.VERTICAL
			background = GradientDrawable().apply {
				setColor(palette.surface)
				cornerRadius = dp(14f)
			}
			setPadding(0, dp(2f).toInt(), 0, dp(2f).toInt())
			layoutParams = ViewGroup.LayoutParams(widthPx, heightPx)
		}
		contentRoot = root
		root.addView(
			TextView(context).apply {
				text = context.getString(R.string.add_word_popup_title, token)
				setTextColor(palette.muted)
				setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
				gravity = Gravity.CENTER_VERTICAL
				maxLines = 1
				ellipsize = TextUtils.TruncateAt.END
				setPadding(dp(16f).toInt(), 0, dp(16f).toInt(), 0)
			},
			LinearLayout.LayoutParams(
				ViewGroup.LayoutParams.MATCH_PARENT,
				dp(HEADER_HEIGHT_DP).toInt(),
			),
		)
		val container = LinearLayout(context).apply {
			orientation = LinearLayout.VERTICAL
		}
		rows = container
		populateRows(container, expanded = false)
		root.addView(
			ScrollView(context).apply {
				isVerticalScrollBarEnabled = false
				overScrollMode = View.OVER_SCROLL_NEVER
				addView(
					container,
					ViewGroup.LayoutParams(
						ViewGroup.LayoutParams.MATCH_PARENT,
						ViewGroup.LayoutParams.WRAP_CONTENT,
					),
				)
			},
			LinearLayout.LayoutParams(
				ViewGroup.LayoutParams.MATCH_PARENT,
				0,
				1f,
			),
		)
		return root
	}

	private fun populateRows(container: LinearLayout, expanded: Boolean) {
		container.removeAllViews()
		container.addView(choiceRow(getString(R.string.add_word_all_languages), null))
		for (choice in active) {
			container.addView(choiceRow(choice.label, choice.languageId))
		}
		if (!expanded && more.isNotEmpty()) {
			container.addView(
				rowView(
					text = getString(R.string.add_word_more_languages),
					color = palette.primary,
				).apply {
					setOnClickListener {
						performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
						expandMore()
					}
				},
			)
		} else if (expanded) {
			for (choice in more) {
				container.addView(choiceRow(choice.label, choice.languageId))
			}
		}
	}

	private fun expandMore() {
		val container = rows ?: return
		populateRows(container, expanded = true)
		val rowCount = 1 + active.size + more.size
		val desiredHeight = heightFor(rowCount)
		val heightPx = min(desiredHeight, maxHeightPx).coerceAtLeast(dp(96f).toInt())
		contentRoot?.let { root ->
			val params = root.layoutParams
			if (params != null) {
				params.width = widthPx
				params.height = heightPx
				root.layoutParams = params
			}
		}
		popup?.update(widthPx, heightPx)
	}

	private fun choiceRow(label: String, languageId: String?): View {
		return rowView(label, palette.text).apply {
			contentDescription = label
			setOnClickListener {
				performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
				dismiss()
				onPick(languageId)
			}
		}
	}

	private fun rowView(text: String, color: Int): TextView {
		return TextView(context).apply {
			this.text = text
			setTextColor(color)
			setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
			gravity = Gravity.CENTER_VERTICAL
			maxLines = 1
			ellipsize = TextUtils.TruncateAt.END
			setPadding(dp(16f).toInt(), 0, dp(16f).toInt(), 0)
			background = rowBackgroundState()
			isClickable = true
			isFocusable = true
			layoutParams = LinearLayout.LayoutParams(
				ViewGroup.LayoutParams.MATCH_PARENT,
				dp(ROW_HEIGHT_DP).toInt(),
			)
		}
	}

	private fun rowBackgroundState(): StateListDrawable {
		val radius = dp(8f)
		val pressed = GradientDrawable().apply {
			setColor(palette.keyPressed)
			cornerRadius = radius
		}
		val normal = GradientDrawable().apply {
			setColor(Color.TRANSPARENT)
			cornerRadius = radius
		}
		return StateListDrawable().apply {
			addState(intArrayOf(android.R.attr.state_pressed), pressed)
			addState(intArrayOf(), normal)
		}
	}

	private fun heightFor(rowCount: Int): Int {
		return (
			dp(HEADER_HEIGHT_DP)
			+ rowCount * dp(ROW_HEIGHT_DP)
			+ dp(8f)
		).toInt()
	}

	private fun getString(id: Int, vararg args: Any): String = context.getString(id, *args)

	private fun dp(value: Float): Float = value * context.resources.displayMetrics.density

	private companion object {
		const val HEADER_HEIGHT_DP = 38f
		const val ROW_HEIGHT_DP = 44f
	}
}
