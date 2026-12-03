package fr.type1.keyboard

import android.content.Context
import android.content.res.ColorStateList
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
 * The suggestions that did not fit in the strip, opened by a long press on a
 * suggestion cell. The caller passes only those rows and maps a pick back to
 * the core's full-list index. Rows wrap into two to four columns depending on
 * the available width.
 */
internal class SuggestionPopup(
	private val context: Context,
	val palette: ThemePalette,
	private val onPick: (Int) -> Unit,
	private val onDismissed: (SuggestionPopup) -> Unit,
) {

	private val panelBackground = palette.surface
	private val cellBackground = palette.key
	private val accent = palette.primary
	private val onAccent = palette.onPrimary
	private val textColor = palette.keyboardText
	private val mutedColor = palette.keyboardMuted

	private var popup: PopupWindow? = null

	fun show(anchor: View, suggestions: List<String>): Boolean {
		if (popup?.isShowing == true || anchor.width <= 0 || suggestions.isEmpty()) return false

		val margin = dp(4f)
		val widthPx = (anchor.width - margin * 2).coerceAtLeast(dp(200f)).toInt()
		val columns = columnCount(widthPx, suggestions.size)
		val rows = (suggestions.size + columns - 1) / columns
		val desiredHeight = (
			dp(HEADER_HEIGHT_DP)
			+ rows * dp(ROW_HEIGHT_DP)
			+ (rows - 1).coerceAtLeast(0) * dp(ROW_GAP_DP)
			+ dp(12f)
		)

		// The space above the keyboard is measured on screen, but PopupWindow
		// positions a panel relative to its parent window.
		val onScreen = IntArray(2)
		anchor.getLocationOnScreen(onScreen)
		val above = onScreen[1] - dp(6f)
		val heightPx = min(desiredHeight, above).coerceAtLeast(dp(96f)).toInt()

		val view = buildView(widthPx, heightPx, suggestions, columns)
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
				onDismissed(this@SuggestionPopup)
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
	}

	private fun buildView(
		widthPx: Int,
		heightPx: Int,
		suggestions: List<String>,
		columns: Int,
	): View {
		val root = LinearLayout(context).apply {
			orientation = LinearLayout.VERTICAL
			background = GradientDrawable().apply {
				setColor(panelBackground)
				cornerRadius = dp(14f)
			}
			setPadding(0, dp(2f).toInt(), 0, dp(2f).toInt())
			layoutParams = ViewGroup.LayoutParams(widthPx, heightPx)
		}

		root.addView(
			TextView(context).apply {
				text = context.resources.getQuantityString(
					R.plurals.more_suggestions,
					suggestions.size,
					suggestions.size,
				)
				setTextColor(mutedColor)
				setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
				gravity = Gravity.CENTER_VERTICAL
				setPadding(dp(16f).toInt(), 0, dp(16f).toInt(), 0)
			},
			LinearLayout.LayoutParams(
				ViewGroup.LayoutParams.MATCH_PARENT,
				dp(HEADER_HEIGHT_DP).toInt(),
			),
		)

		val grid = LinearLayout(context).apply {
			orientation = LinearLayout.VERTICAL
		}
		val horizontalPadding = dp(8f)
		val gap = dp(4f)
		val cellWidth = (
			(widthPx - horizontalPadding * 2 - gap * (columns - 1)) / columns
		).toInt()
		for (rowStart in suggestions.indices step columns) {
			val row = LinearLayout(context).apply {
				orientation = LinearLayout.HORIZONTAL
				gravity = Gravity.CENTER_VERTICAL
				setPadding(horizontalPadding.toInt(), 0, horizontalPadding.toInt(), 0)
			}
			val rowEnd = min(rowStart + columns, suggestions.size)
			for (index in rowStart until rowEnd) {
				val cell = TextView(context).apply {
					text = suggestions[index]
					setTextColor(
						ColorStateList(
							arrayOf(
								intArrayOf(android.R.attr.state_pressed),
								intArrayOf(),
							),
							intArrayOf(onAccent, textColor),
						),
					)
					setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
					gravity = Gravity.CENTER
					setPadding(dp(6f).toInt(), 0, dp(6f).toInt(), 0)
					maxLines = 1
					ellipsize = TextUtils.TruncateAt.END
					background = cellBackgroundState()
					isClickable = true
					isFocusable = true
					setOnClickListener {
						performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
						onPick(index)
					}
				}
				val params = LinearLayout.LayoutParams(
					cellWidth,
					dp(ROW_HEIGHT_DP).toInt(),
				)
				if (index < rowEnd - 1) {
					params.marginEnd = gap.toInt()
				}
				row.addView(cell, params)
			}
			val params = LinearLayout.LayoutParams(
				ViewGroup.LayoutParams.MATCH_PARENT,
				dp(ROW_HEIGHT_DP).toInt(),
			)
			if (rowStart + columns < suggestions.size) {
				params.bottomMargin = dp(ROW_GAP_DP).toInt()
			}
			grid.addView(row, params)
		}

		root.addView(
			ScrollView(context).apply {
				isVerticalScrollBarEnabled = false
				overScrollMode = View.OVER_SCROLL_NEVER
				addView(
					grid,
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

	private fun cellBackgroundState(): StateListDrawable {
		val radius = dp(8f)
		val normal = GradientDrawable().apply {
			setColor(cellBackground)
			cornerRadius = radius
		}
		val pressed = GradientDrawable().apply {
			setColor(accent)
			cornerRadius = radius
		}
		return StateListDrawable().apply {
			addState(intArrayOf(android.R.attr.state_pressed), pressed)
			addState(intArrayOf(), normal)
		}
	}

	private fun columnCount(widthPx: Int, count: Int): Int {
		if (count <= 1) return 1
		val available = widthPx - dp(16f)
		val fit = (available / dp(MIN_CELL_WIDTH_DP)).toInt().coerceIn(2, MAX_COLUMNS)
		return fit.coerceAtMost(count)
	}

	private fun dp(value: Float): Float = value * context.resources.displayMetrics.density

	private companion object {
		const val HEADER_HEIGHT_DP = 34f
		const val ROW_HEIGHT_DP = 40f
		const val ROW_GAP_DP = 2f
		const val MIN_CELL_WIDTH_DP = 104f
		const val MAX_COLUMNS = 4
	}
}
