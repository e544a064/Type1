package fr.type1.keyboard

import android.content.Context
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.util.TypedValue
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.View
import android.view.ViewGroup
import android.widget.AbsListView
import android.widget.BaseAdapter
import android.widget.FrameLayout
import android.widget.GridView
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.TextView
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * Real in-keyboard emoji content: a category strip sized for the suggestion
 * band and a scrollable emoji grid sized for the letter band. The strip and
 * grid are hosted as child views of [KeyboardView] while emoji mode is active.
 */
internal class EmojiKeyboardPanel(
	private val context: Context,
	initialPalette: ThemePalette,
	private val recentEmojis: () -> List<String>,
	private val onPick: (String) -> Unit,
) {

	private data class Tab(
		val icon: String,
		val description: String,
		val emojis: () -> List<String>,
	)

	private val tabs: List<Tab> = buildList {
		add(
			Tab(
				icon = RECENT_ICON,
				description = context.getString(R.string.emoji_recent),
				emojis = recentEmojis,
			),
		)
		for (category in EmojiData.categories) {
			add(
				Tab(
					icon = category.icon,
					description = context.getString(category.label),
					emojis = { category.emojis },
				),
			)
		}
	}

	private val density = context.resources.displayMetrics.density
	private val cellHeightPx = dpInt(CELL_HEIGHT_DP)
	private val rowSpacingPx = dpInt(ROW_SPACING_DP)
	private val gridPaddingPx = dpInt(GRID_VERTICAL_PADDING_DP)

	private var palette = initialPalette
	private val adapter = EmojiAdapter()
	private val tabViews = ArrayList<TextView>()
	private val row = LinearLayout(context).apply {
		orientation = LinearLayout.HORIZONTAL
		gravity = Gravity.CENTER_VERTICAL
		setPadding(dpInt(4f), 0, dpInt(4f), 0)
	}

	val stripView: HorizontalScrollView = HorizontalScrollView(context).apply {
		isHorizontalScrollBarEnabled = false
		overScrollMode = View.OVER_SCROLL_NEVER
		background = null
		clipToPadding = false
		addView(
			row,
			ViewGroup.LayoutParams(
				ViewGroup.LayoutParams.WRAP_CONTENT,
				ViewGroup.LayoutParams.MATCH_PARENT,
			),
		)
	}

	val gridView: FrameLayout

	private val grid: GridView
	private val emptyView: TextView
	private var selectedTab = 0
	private var columns = 9
	private var lastStripWidth = -1
	private var lastStripHeight = -1

	init {
		for (index in tabs.indices) {
			val tab = tabs[index]
			val item = TextView(context).apply {
				text = tab.icon
				contentDescription = tab.description
				gravity = Gravity.CENTER
				setTextColor(palette.keyboardText)
				setTypeface(Typeface.create("sans-serif", Typeface.NORMAL))
				isClickable = true
				isFocusable = true
				setOnClickListener {
					performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
					select(index, scrollToTop = true)
				}
			}
			tabViews += item
			row.addView(item)
		}

		grid = GridView(context).apply {
			numColumns = columns
			stretchMode = GridView.STRETCH_COLUMN_WIDTH
			horizontalSpacing = 0
			verticalSpacing = rowSpacingPx
			isVerticalScrollBarEnabled = false
			isVerticalFadingEdgeEnabled = false
			setFadingEdgeLength(0)
			setPadding(dpInt(4f), gridPaddingPx, dpInt(4f), gridPaddingPx)
			clipToPadding = true
			overScrollMode = View.OVER_SCROLL_NEVER
			adapter = this@EmojiKeyboardPanel.adapter
			isFocusable = false
			setOnItemClickListener { _, _, position, _ -> pick(position) }
		}
		emptyView = TextView(context).apply {
			text = context.getString(R.string.emoji_empty_recent)
			setTextColor(palette.keyboardMuted)
			setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
			gravity = Gravity.CENTER
			visibility = View.GONE
		}
		gridView = FrameLayout(context).apply {
			background = null
			addView(
				grid,
				FrameLayout.LayoutParams(
					ViewGroup.LayoutParams.MATCH_PARENT,
					ViewGroup.LayoutParams.MATCH_PARENT,
				),
			)
			addView(
				emptyView,
				FrameLayout.LayoutParams(
					ViewGroup.LayoutParams.MATCH_PARENT,
					ViewGroup.LayoutParams.MATCH_PARENT,
				),
			)
		}
		select(0, scrollToTop = true)
		setVisible(false)
	}

	/** Pixel height that fits exactly [rows] whole emoji rows. */
	fun gridHeight(rows: Int): Float {
		val safeRows = rows.coerceAtLeast(1)
		return (
			gridPaddingPx * 2
			+ safeRows * cellHeightPx
			+ (safeRows - 1) * rowSpacingPx
		).toFloat()
	}

	fun updateStripSize(widthPx: Int, heightPx: Int) {
		if (widthPx <= 0 || heightPx <= 0) return
		if (widthPx == lastStripWidth && heightPx == lastStripHeight) return
		lastStripWidth = widthPx
		lastStripHeight = heightPx
		val rowHeightDp = heightPx / density
		val scale = (rowHeightDp / Prefs.DEFAULT_SUGGESTION_HEIGHT.toFloat())
			.coerceIn(0.72f, 1.48f)
		val padding = dp(8f)
		val margins = dp(2f) * tabs.size
		val availablePerTab = (widthPx - padding - margins) / tabs.size
		val tabWidth = min(
			dp(TAB_WIDTH_DP) * scale,
			max(dp(TAB_MIN_WIDTH_DP) * scale, availablePerTab),
		).coerceAtLeast(1f)
		val marginPx = dpInt(2f)
		for (index in tabViews.indices) {
			val item = tabViews[index]
			item.layoutParams = LinearLayout.LayoutParams(
				tabWidth.roundToInt().coerceAtLeast(1),
				heightPx,
			).apply {
				marginEnd = marginPx
			}
			val textSp = if (tabs[index].icon.length > 2) MULTI_CHAR_TAB_SP else TAB_SP
			item.setTextSize(TypedValue.COMPLEX_UNIT_SP, textSp * scale)
		}
	}

	fun setColumns(count: Int) {
		val next = count.coerceIn(7, 9)
		if (next == columns) return
		columns = next
		grid.numColumns = next
	}

	fun applyPalette(next: ThemePalette) {
		palette = next
		emptyView.setTextColor(next.keyboardMuted)
		updateTabStyles()
		adapter.notifyDataSetChanged()
		gridView.invalidate()
	}

	fun setVisible(visible: Boolean) {
		val visibility = if (visible) View.VISIBLE else View.INVISIBLE
		if (stripView.visibility == visibility && gridView.visibility == visibility) return
		stripView.visibility = visibility
		gridView.visibility = visibility
	}

	/** Start a fresh emoji mode session on the recent tab. */
	fun resetToRecent() {
		select(0, scrollToTop = true)
	}

	fun refreshRecentIfSelected() {
		if (selectedTab == 0) select(0, scrollToTop = true)
	}

	private fun select(index: Int, scrollToTop: Boolean) {
		if (index !in tabs.indices) return
		selectedTab = index
		updateTabStyles()
		adapter.submit(tabs[index].emojis())
		if (scrollToTop) grid.setSelection(0)
		emptyView.visibility = if (adapter.count == 0) View.VISIBLE else View.GONE
	}

	private fun updateTabStyles() {
		for (i in tabViews.indices) {
			val selected = i == selectedTab
			tabViews[i].background = if (selected) {
				GradientDrawable().apply {
					setColor(palette.keyPressed)
					cornerRadius = dp(8f)
				}
			} else {
				null
			}
			tabViews[i].setTextColor(if (selected) palette.keyboardText else palette.keyboardMuted)
		}
	}

	private fun pick(position: Int) {
		val emoji = adapter.items.getOrNull(position) ?: return
		onPick(emoji)
		refreshRecentIfSelected()
	}

	private inner class EmojiAdapter : BaseAdapter() {

		var items: List<String> = emptyList()
			private set

		fun submit(next: List<String>) {
			items = next
			notifyDataSetChanged()
		}

		override fun getCount(): Int = items.size

		override fun getItem(position: Int): String = items[position]

		override fun getItemId(position: Int): Long = position.toLong()

		override fun getView(position: Int, convertView: View?, parent: ViewGroup): View {
			val label = convertView as? TextView ?: TextView(context).apply {
				gravity = Gravity.CENTER
				isSingleLine = true
				includeFontPadding = false
				layoutParams = AbsListView.LayoutParams(
					ViewGroup.LayoutParams.MATCH_PARENT,
					cellHeightPx,
				)
			}
			val text = items[position]
			label.text = text
			label.setTextColor(palette.keyboardText)
			val size = when {
				text.length <= 4 -> EMOJI_TEXT_SP
				text.length <= 7 -> 15f
				else -> 10f
			}
			label.setTextSize(TypedValue.COMPLEX_UNIT_SP, size)
			return label
		}
	}

	private fun dp(value: Float): Float = value * density

	private fun dpInt(value: Float): Int = dp(value).roundToInt()

	private companion object {
		const val RECENT_ICON = "\uD83D\uDD52"
		const val CELL_HEIGHT_DP = 44f
		const val ROW_SPACING_DP = 2f
		const val GRID_VERTICAL_PADDING_DP = 2f
		const val EMOJI_TEXT_SP = 23f
		const val TAB_WIDTH_DP = 36f
		const val TAB_MIN_WIDTH_DP = 22f
		const val TAB_SP = 17f
		const val MULTI_CHAR_TAB_SP = 13f
	}
}
