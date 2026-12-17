package fr.type1.keyboard

import android.animation.Animator
import android.animation.AnimatorListenerAdapter
import android.animation.ValueAnimator
import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.PixelFormat
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.media.AudioManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.Settings
import android.util.AttributeSet
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.view.WindowInsets
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeProvider
import android.view.animation.AccelerateDecelerateInterpolator
import android.view.animation.DecelerateInterpolator
import android.widget.PopupWindow
import fr.type1.keyboard.core.KeyboardController
import fr.type1.keyboard.model.KeyAction
import fr.type1.keyboard.model.LetterKey
import fr.type1.keyboard.model.RowModel
import fr.type1.keyboard.model.SUGGESTION_PREFIX
import fr.type1.keyboard.model.UtilityKey
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin

/**
 * Three horizontal bands, driven entirely by [RowModel]:
 *
 * 1. suggestion strip (shift, suggestions, backspace)
 * 2. every letter on one line, no groups, row-based vertical offsets
 * 3. utility keys (page, space, comma, enter)
 */
@SuppressLint("ClickableViewAccessibility", "ViewConstructor")
class KeyboardView(
	context: Context,
	private val controller: KeyboardController,
	attrs: AttributeSet? = null,
) : View(context, attrs) {

	interface Listener {
		fun onActions(actions: List<KeyAction>)
		fun onCycleProfile()
		fun onEmoji(emoji: String)
		fun onOpenSettings()
		/** Grapheme-cluster room left and right of the caret for a spacebar drag. */
		fun onSpaceDragStart(): Pair<Int, Int>
		/** The compact/expanded layout mode changed. */
		fun onExpandedChanged(expanded: Boolean)
		/** The expanded-keyboard autocorrect switch was tapped. */
		fun onAutocorrectToggleChanged(enabled: Boolean)
		/** The user picked a personal-dictionary scope for [token]. */
		fun onAddPersonalWord(token: String, languageId: String?)
	}

	var listener: Listener? = null

	private enum class Band { None, Suggestions, Letters, Utilities }

	private class AltEntry(
		val keyId: String,
		val display: String,
		val icon: String = "",
	)

	private val handler = Handler(Looper.getMainLooper())
	private val audio = context.getSystemService(Context.AUDIO_SERVICE) as AudioManager
	private val windowManager = context.getSystemService(Context.WINDOW_SERVICE) as WindowManager

	private var model: RowModel? = null

	var palette: ThemePalette = ThemeManager.palette(context, null)
		private set

	private var suggestionHeight = dp(Prefs.DEFAULT_SUGGESTION_HEIGHT.toFloat())
	private var letterHeight = dp(Prefs.DEFAULT_LETTER_HEIGHT.toFloat())
	private var expandedLetterHeight = dp(Prefs.DEFAULT_EXPANDED_LETTER_HEIGHT.toFloat())
	private var utilityHeight = dp(Prefs.DEFAULT_UTILITY_HEIGHT.toFloat())
	private val bandGap = dp(3f)
	private val padding = dp(3f)
	private val corner = dp(8f)
	private val toggleTrackWidth = dp(34f)
	private val toggleTrackHeight = dp(20f)
	private val toggleThumbInset = dp(2f)
	private val toggleStrokeWidth = dp(1.1f)
	private val addWordButtonWidth = dp(40f)
	private val addWordButtonHeight = dp(26f)

	private var expanded = false
	private var letterAlpha = 1f
	private var letterAnimator: ValueAnimator? = null
	private var autocorrectToggle = true
	private var autocorrectToggleProgress = 1f
	private var autocorrectToggleAnimator: ValueAnimator? = null
	private var toggleTouchActive = false
	private var togglePressedInside = false
	private var personalDictionaryWritesAllowed = false
	private var addWordTouchActive = false
	private var addWordPressedInside = false
	private var dictionaryPopup: DictionaryTargetPopup? = null

	private var dragOverlay: DragOverlay? = null
	/** True while the real keyboard is drawn without its opaque background. */
	private var previewTransparent = false
	private var dragActive = false
	private var dragTransitioning = false
	private var dragStartExpanded = false
	private var dragStartBandHeight = 0f
	private var dragDownY = 0f
	private var dragBandHeight = 0f
	private var dragSettleAnimator: ValueAnimator? = null
	private var pendingRevealAfterLayout = false
	/** True while the resize is in flight and the strip must stay hidden. */
	private var hideChromeUntilResize = false

	private val suggestionTop get() = padding
	private val letterTop get() = padding + suggestionHeight + bandGap
	private val letterBandHeight: Float get() = if (expanded) (
		expandedBandHeight
	) else (
		letterHeight
	)
	private val expandedBandHeight: Float get() = (
		expandedLetterHeight * 3f + bandGap * 2f
	)
	private val compactContentHeight: Float get() = (
		padding
		+ suggestionHeight
		+ bandGap
		+ letterHeight
		+ bandGap
		+ utilityHeight
		+ padding
	)
	private val expandedContentHeight: Float get() = (
		padding
		+ suggestionHeight
		+ bandGap
		+ expandedBandHeight
		+ bandGap
		+ utilityHeight
		+ padding
	)
	private val utilityTop get() = letterTop + letterBandHeight + bandGap
	private val contentHeight: Float get() = utilityTop + utilityHeight + padding

	/** Height of the system navigation bar overlapping the IME window. */
	private var bottomInset = 0f
	private val totalHeight: Float get() = contentHeight + bottomInset

	private val stripLeft = RectF()
	private val stripRight = RectF()
	private val gripRect = RectF()
	private val suggestionRects = ArrayList<RectF>()
	private val autocorrectToggleRect = RectF()
	private val autocorrectTrackRect = RectF()
	private var autocorrectCaptionBaseline = 0f
	private val addWordRect = RectF()
	private val addWordButtonRect = RectF()
	private val letterRects = ArrayList<RectF>()
	private val compactRects = ArrayList<RectF>()
	private val expandedRects = ArrayList<RectF>()
	private val rowPrevious = HashMap<Int, Int>()
	private val rowNext = HashMap<Int, Int>()
	private var suggestionsLeft = 0f
	private var suggestionsRight = 0f
	private var compactLetterTextSize = dp(16f)
	private var expandedLetterTextSize = dp(16f)
	private val utilityRects = ArrayList<RectF>()
	private var altPopup: PopupWindow? = null
	private var altPopupView: AltView? = null
	private var altEntries: List<AltEntry> = emptyList()
	private var altSelected = -1
	private var altPopupLeft = 0f
	private var altCellWidth = 0f

	private var band = Band.None
	private var pressedLetter = -1
	private var pressedUtility = -1
	private var pressedSuggestion = -1
	private var pressedStrip = -1
	private var pressedGrip = false
	private var layoutDragging = false
	private var layoutDragStartY = 0f
	private var downUtility = -1
	private var downStrip = -1
	private var downBackspace = false
	private var longPressFired = false
	private var profileCount = 0
	private var emojiPicker: EmojiPickerPopup? = null
	private var suggestionPopup: SuggestionPopup? = null
	private var spaceCursorEnabled = true
	private var spaceDragging = false
	private var spaceAnchorX = 0f
	private var spaceMoved = false
	private var spaceRoomLeft = 0
	private var spaceRoomRight = 0
	private var spaceSteps = 0
	private var spaceBudgetLoaded = false
	private var backspaceHold = BackspaceHold.Select
	private var selecting = false
	private var selectAnchorX = 0f
	private var selectSteps = 0
	private var lastX = 0f
	private var downX = 0f
	private var activePointerId = -1
	private var swipeStepDp = 20

	private val backgroundPaint = Paint().apply {
		color = palette.keyboardBackground
	}
	private val keyPaint = Paint(Paint.ANTI_ALIAS_FLAG)
	private val labelPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
		typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
		textAlign = Paint.Align.CENTER
	}
	private val toggleFillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
		style = Paint.Style.FILL
	}
	private val toggleOutlinePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
		style = Paint.Style.STROKE
		strokeWidth = toggleStrokeWidth
	}
	private val toggleThumbPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
		style = Paint.Style.FILL
	}
	private val toggleCaptionPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
		typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
		textAlign = Paint.Align.CENTER
		textSize = dp(9f)
	}

	private var colors = colorsFor(palette)

	private val loadingPaint = Paint(Paint.ANTI_ALIAS_FLAG)
	private val morePaint = Paint(Paint.ANTI_ALIAS_FLAG)
	private val gripPaint = Paint(Paint.ANTI_ALIAS_FLAG)
	private var moreNodeProvider: AccessibilityNodeProvider? = null
	private var lastMoreCount = 0

	private val loadingRefresh = object : Runnable {
		override fun run() {
			if (model?.loading == true) {
				refresh()
			}
		}
	}

	private val iconDrawables: Map<String, Drawable> by lazy {
		val map = HashMap<String, Drawable>()
		fun add(name: String, res: Int) {
			context.getDrawable(res)?.let { map[name] = it }
		}
		add("shift", R.drawable.ic_shift)
		add("shift-locked", R.drawable.ic_shift_locked)
		add("backspace", R.drawable.ic_backspace)
		add("enter", R.drawable.ic_enter)
		add("arrow-right", R.drawable.ic_arrow_right)
		add("arrow-left", R.drawable.ic_arrow_left)
		add("check", R.drawable.ic_check)
		add("search", R.drawable.ic_search)
		add("send", R.drawable.ic_send)
		add("planet", R.drawable.ic_planet)
		add("book-plus", R.drawable.ic_book_plus)
		map
	}

	private data class Colors(
		val key: Int,
		val pressed: Int,
		val stripKey: Int,
		val secondary: Int,
		val utility: Int,
		val utilityPressed: Int,
		val onUtility: Int,
		val onUtilityPressed: Int,
		val text: Int,
		val muted: Int,
		val strip: Int,
	)

	private fun colorsFor(palette: ThemePalette): Colors {
		return Colors(
			key = palette.key,
			pressed = palette.keyPressed,
			stripKey = palette.stripKey,
			secondary = palette.secondary,
			utility = palette.utility,
			utilityPressed = palette.utilityPressed,
			onUtility = palette.onUtility,
			onUtilityPressed = palette.onUtilityPressed,
			text = palette.keyboardText,
			muted = palette.keyboardMuted,
			strip = palette.suggestionStrip,
		)
	}

	private val longPressRunnable = Runnable {
		when (band) {
			Band.Letters -> {
				if (showAltPopup(pressedLetter)) {
					longPressFired = true
					performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
				}
			}
			Band.Utilities -> {
				val key = model?.keys?.getOrNull(downUtility) ?: return@Runnable
				when {
					key.isBackspace() -> handleBackspaceHold()
					key.kind == "page" && showPageAltPopup(downUtility) -> {
						longPressFired = true
						performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
					}
					key.id == "comma" && showCommaPopup(downUtility) -> {
						longPressFired = true
						performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
					}
					key.alts.isNotEmpty() && showUtilityAltPopup(downUtility) -> {
						longPressFired = true
						performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
					}
				}
			}
			Band.Suggestions -> {
				if (pressedSuggestion >= 0 && openSuggestionPopup()) {
					longPressFired = true
					performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
				} else {
					val key = model?.strip?.getOrNull(downStrip) ?: return@Runnable
					if (key.isBackspace()) handleBackspaceHold()
				}
			}
			else -> Unit
		}
	}

	private val repeatRunnable = object : Runnable {
		override fun run() {
			emit(controller.press("backspace"))
			handler.postDelayed(this, REPEAT_MS)
		}
	}

	init {
		setBackgroundColor(palette.keyboardBackground)
	}

	/** Apply a new palette to the keyboard and its open popups. */
	fun applyPalette(next: ThemePalette) {
		if (next == palette) return
		if (dragActive || dragTransitioning) abortDragPreview()
		palette = next
		backgroundPaint.color = next.keyboardBackground
		colors = colorsFor(next)
		setBackgroundColor(next.keyboardBackground)
		dismissAltPopup()
		dismissSuggestionPopup()
		dismissEmojiPicker()
		dismissDictionaryPopup()
		invalidate()
	}

	/** Re-pull the three bands from the core. */
	fun refresh() {
		handler.removeCallbacks(loadingRefresh)
		val next = controller.render()
		model = next
		dismissAltPopup()
		dismissSuggestionPopup()
		dismissDictionaryPopup()
		layoutBands(next)
		invalidate()
		updateMoreAccessibility()
		if (next.loading) {
			handler.postDelayed(loadingRefresh, LOADING_REFRESH_MS)
		}
	}

	/** Reserve space for the system navigation bar so it never covers keys. */
	fun setBottomInset(pixels: Float) {
		if (pixels == bottomInset) return
		// The IME window reports no navigation bar, and in-between heights
		// while the system bars animate, on some of the relayouts a resize
		// triggers. They are always smaller than the settled height, so only
		// ever grow the reservation: a transient can never park the keyboard
		// under the bar. A new width clears it so rotation relearns.
		if (dragActive || dragTransitioning || dragOverlay != null) return
		val grown = maxOf(bottomInset, pixels)
		if (grown == bottomInset) return
		bottomInset = grown
		requestLayout()
		invalidate()
	}

	/**
	 * The inset used to keep the drag preview above the system IME controls.
	 * `bottomInset` is normally set by the IME; the fallbacks cover the first
	 * layout pass and Android 15's edge-to-edge floating controls.
	 */
	private fun effectiveBottomInset(): Float {
		if (bottomInset > 0f) return bottomInset
		val insets = rootWindowInsets
		val reported = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
			insets?.getInsets(WindowInsets.Type.navigationBars())?.bottom?.toFloat() ?: 0f
		} else {
			@Suppress("DEPRECATION")
			insets?.systemWindowInsetBottom?.toFloat() ?: 0f
		}
		if (reported > 0f) return reported
		val gesture = try {
			Settings.Secure.getInt(context.contentResolver, "navigation_mode", 2) == 2
		} catch (_: Exception) {
			true
		}
		return if (Build.VERSION.SDK_INT >= 35 && gesture) dp(48f) else 0f
	}

	/** Enable or disable moving the caret by dragging on the spacebar. */
	fun setSpaceCursorEnabled(enabled: Boolean) {
		spaceCursorEnabled = enabled
		if (!enabled) spaceDragging = false
	}

	/** Choose what a long press on the backspace key does. */
	fun setBackspaceHold(mode: BackspaceHold) {
		backspaceHold = mode
	}

	/** Number of configured profiles; the comma popup cycles when there are 2+. */
	fun setProfileCount(count: Int) {
		profileCount = count
	}

	private fun openEmojiPicker() {
		emojiPicker?.dismiss()
		val picker = EmojiPickerPopup(
			context,
			palette,
			recentEmojis = { Prefs.recentEmojis(context) },
			onPick = { emoji ->
				listener?.onEmoji(emoji)
				playClick()
				performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
			},
			onDismissed = { if (emojiPicker === it) emojiPicker = null },
		)
		if (picker.show(this)) emojiPicker = picker
	}

	/** Hide the emoji panel. */
	fun dismissEmojiPicker() {
		emojiPicker?.dismiss()
		emojiPicker = null
	}

	/** Show the suggestions that did not fit in the strip. */
	private fun openSuggestionPopup(): Boolean {
		val row = model ?: return false
		if (row.stripIsLiteral) return false
		val offset = row.suggestions.size
		val extras = row.allSuggestions.drop(offset)
		if (extras.isEmpty()) return false
		suggestionPopup?.dismiss()
		val popup = SuggestionPopup(
			context,
			palette,
			onPick = { index ->
				suggestionPopup?.dismiss()
				emit(controller.press("$SUGGESTION_PREFIX${offset + index}"))
			},
			onDismissed = { if (suggestionPopup === it) suggestionPopup = null },
		)
		if (!popup.show(this, extras)) return false
		suggestionPopup = popup
		return true
	}

	/** Hide the suggestions panel, for example when the IME window goes away. */
	fun dismissSuggestionPopup() {
		suggestionPopup?.dismiss()
		suggestionPopup = null
	}

	private fun UtilityKey?.isBackspace(): Boolean = this?.kind == "backspace"

	/** dp of horizontal travel per caret/selection step (8-40). */
	fun setSwipeSensitivity(dpPerStep: Int) {
		swipeStepDp = dpPerStep.coerceIn(8, 40)
	}

	/** Height in dp of the suggestion row (28-56). */
	fun setSuggestionRowHeight(heightDp: Int) {
		setRowHeight(suggestionHeight, heightDp, Prefs.SUGGESTION_HEIGHT_RANGE) {
			suggestionHeight = it
		}
	}

	/** Height in dp of the compact letter row (44-80). */
	fun setLetterRowHeight(heightDp: Int) {
		setRowHeight(letterHeight, heightDp, Prefs.LETTER_HEIGHT_RANGE) {
			letterHeight = it
		}
	}

	/** Height in dp of each letter row in the expanded layout (36-64). */
	fun setExpandedLetterRowHeight(heightDp: Int) {
		val height = dp(heightDp.coerceIn(Prefs.EXPANDED_LETTER_HEIGHT_RANGE).toFloat())
		if (height == expandedLetterHeight) return
		expandedLetterHeight = height
		if (width > 0) model?.let { layoutBands(it) }
		requestLayout()
		invalidate()
	}

	/**
	 * Set the committed compact/expanded mode. The drag preview uses the
	 * overlay animation; programmatic changes (startup, TalkBack) snap.
	 */
	fun setExpanded(expanded: Boolean) {
		cancelDragPreview()
		val changed = this.expanded != expanded
		this.expanded = expanded
		letterAlpha = 1f
		model?.let { layoutBands(it) }
		requestLayout()
		invalidate()
		if (changed) {
			listener?.onExpandedChanged(expanded)
			sendAccessibilityEvent(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED)
		}
	}

	/** Update the displayed autocorrect switch without notifying the IME. */
	fun setAutocorrectToggle(enabled: Boolean) {
		val changed = autocorrectToggle != enabled
		autocorrectToggle = enabled
		val target = if (enabled) 1f else 0f
		if (!isLaidOut) {
			autocorrectToggleAnimator?.cancel()
			autocorrectToggleAnimator = null
			autocorrectToggleProgress = target
			invalidate()
		} else if (changed) {
			animateAutocorrectToggle(target)
		}
	}

	private fun animateAutocorrectToggle(target: Float) {
		autocorrectToggleAnimator?.let {
			it.removeAllListeners()
			it.cancel()
		}
		val animation = ValueAnimator.ofFloat(autocorrectToggleProgress, target).apply {
			duration = TOGGLE_ANIMATION_MS
			interpolator = AccelerateDecelerateInterpolator()
			addUpdateListener {
				autocorrectToggleProgress = animatedValue as Float
				invalidate()
			}
		}
		autocorrectToggleAnimator = animation
		animation.start()
	}

	private fun toggleAutocorrect() {
		val next = !autocorrectToggle
		setAutocorrectToggle(next)
		listener?.onAutocorrectToggleChanged(next)
		playClick()
		sendAccessibilityEvent(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED)
	}

	/** Start the floating preview once the vertical drag threshold is crossed. */
	private fun startOverlayDrag(y: Float) {
		if (dragActive || dragTransitioning) return
		val startExpanded = expanded
		val startBand = if (startExpanded) expandedBandHeight else letterHeight
		val overlay = createDragOverlay() ?: return

		dragActive = true
		dragStartExpanded = startExpanded
		dragStartBandHeight = startBand
		// The drag starts where the threshold was crossed, not at the press,
		// so the preview appears exactly at the current height instead of
		// jumping by the threshold distance.
		dragDownY = y
		dragBandHeight = startBand
		dragOverlay = overlay
		overlay.view.ghostBandHeight = startBand
		dismissAltPopup()
		dismissSuggestionPopup()

		val location = IntArray(2)
		getLocationOnScreen(location)
		val inset = effectiveBottomInset()

		if (!showDragOverlay(overlay, location, inset)) {
			dismissDragOverlay()
			dragActive = false
			return
		}
		// Let the preview window reach the screen before the real keyboard
		// turns transparent underneath it.
		handler.postDelayed(
			{ if (dragOverlay === overlay) setPreviewTransparent(true) },
			PREVIEW_TRANSPARENT_DELAY_MS,
		)
		animateLetterAlpha(0f, DRAG_LETTER_FADE_MS)
	}

	private fun updateOverlayDrag(y: Float) {
		if (!dragActive) return
		val band = rubberBand(dragStartBandHeight + dragDownY - y)
		dragBandHeight = band
		dragOverlay?.let { it.view.ghostBandHeight = band }
	}

	/**
	 * Map the raw drag distance to the previewed band height.
	 *
	 * Inside the compact-to-expanded range the drag is 1:1. Beyond it the
	 * movement is limited by an exponential asymptote, so the preview keeps
	 * moving but is pulled back harder and harder the further it overshoots;
	 * releasing eases it back to the nearer mode.
	 */
	private fun rubberBand(raw: Float): Float {
		if (raw > expandedBandHeight) {
			val limit = dp(OVERSCROLL_UP_DP)
			val over = raw - expandedBandHeight
			return expandedBandHeight + limit * (1f - exp(-over / limit))
		}
		if (raw < letterHeight) {
			val limit = dp(OVERSCROLL_DOWN_DP)
			val under = letterHeight - raw
			return letterHeight - limit * (1f - exp(-under / limit))
		}
		return raw
	}

	/** Settle the preview, commit the mode once, then crossfade to the real keys. */
	private fun finishOverlayDrag(cancel: Boolean) {
		if (!dragActive && dragOverlay == null) {
			dragTransitioning = false
			return
		}
		dragActive = false
		dragTransitioning = true
		letterAnimator?.let {
			it.removeAllListeners()
			it.cancel()
		}
		letterAnimator = null

		val overlay = dragOverlay
		val midpoint = (letterHeight + expandedBandHeight) / 2f
		val targetExpanded = if (cancel) {
			dragStartExpanded
		} else {
			dragBandHeight >= midpoint
		}
		val targetBand = if (targetExpanded) expandedBandHeight else letterHeight
		val startBand = dragBandHeight
		dragSettleAnimator?.let {
			it.removeAllListeners()
			it.cancel()
		}
		dragSettleAnimator = null

		if (overlay == null || abs(startBand - targetBand) < 0.5f) {
			dragBandHeight = targetBand
			overlay?.view?.ghostBandHeight = targetBand
			commitDragMode(targetExpanded)
			return
		}

		val animation = ValueAnimator.ofFloat(startBand, targetBand).apply {
			duration = DRAG_SETTLE_MS
			interpolator = DecelerateInterpolator()
			addUpdateListener { value ->
				dragBandHeight = value.animatedValue as Float
				overlay.view.ghostBandHeight = dragBandHeight
			}
			addListener(object : AnimatorListenerAdapter() {
				override fun onAnimationEnd(animation: Animator) {
					if (dragSettleAnimator !== animation) return
					dragSettleAnimator = null
					dragBandHeight = targetBand
					overlay.view.ghostBandHeight = targetBand
					commitDragMode(targetExpanded)
				}
			})
		}
		dragSettleAnimator = animation
		animation.start()
	}

	private fun commitDragMode(targetExpanded: Boolean) {
		val changed = expanded != targetExpanded
		expanded = targetExpanded
		letterAnimator?.let {
			it.removeAllListeners()
			it.cancel()
		}
		letterAnimator = null
		model?.let { layoutBands(it) }
		if (changed && dragOverlay != null) {
			// The window is about to resize. A child window is re-laid one frame
			// out of step with its parent during that, which pops the preview by
			// the height delta - so drop the preview first, synchronously, and
			// keep the keyboard invisible until the new height has been laid
			// out, then reveal it.
			letterAlpha = 0f
			dismissDragOverlay(immediate = true)
			dragBandHeight = 0f
			dragStartBandHeight = 0f
			hideChromeUntilResize = true
			pendingRevealAfterLayout = true
			requestLayout()
			invalidate()
			if (changed) {
				listener?.onExpandedChanged(targetExpanded)
				sendAccessibilityEvent(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED)
			}
			return
		}
		// No resize: draw the complete keyboard under the preview, then cut.
		letterAlpha = 1f
		requestLayout()
		invalidate()
		if (changed) {
			listener?.onExpandedChanged(targetExpanded)
			sendAccessibilityEvent(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED)
		}
		hideDragOverlay()
	}

	/**
	 * Hand the preview back to the real keyboard without a resize.
	 *
	 * Restoring the opaque background and removing the preview in the same
	 * frame would show the last opaque frame from before the drag for one
	 * frame, because the real view only produces its new buffer on the next
	 * traversal. Restore the background now, keep the preview over it for a
	 * couple of frames, then remove it.
	 */
	private fun hideDragOverlay() {
		if (!dragTransitioning) return
		dragOverlay?.view?.alpha = 1f
		setPreviewTransparent(false)
		invalidate()
		postOnAnimation {
			postOnAnimation { finishHideDragOverlay() }
		}
	}

	private fun finishHideDragOverlay() {
		if (!dragTransitioning) return
		dismissDragOverlay()
		letterAlpha = 1f
		dragTransitioning = false
		dragBandHeight = 0f
		dragStartBandHeight = 0f
		invalidate()
	}

	/**
	 * Reveal the keyboard at its new height.
	 *
	 * Until now the background, the strip and the letters are all hidden, so a
	 * resize with no preview attached cannot show anything at the wrong size.
	 * The reveal is instant: the hand-over already costs a frame or two of the
	 * app showing through, so nothing should extend it.
	 */
	private fun revealAfterResize() {
		if (!dragTransitioning) return
		hideChromeUntilResize = false
		setPreviewTransparent(false)
		dragTransitioning = false
		dragBandHeight = 0f
		dragStartBandHeight = 0f
		letterAlpha = 1f
		invalidate()
	}

	/**
	 * Fade the real keyboard's background out under the preview.
	 *
	 * The IME window is translucent, so with no background paint the app shows
	 * through where the preview does not cover - a downward overshoot then
	 * looks like the keyboard shrinking instead of a frozen rectangle with the
	 * strip sunk into it.
	 */
	private fun setPreviewTransparent(transparent: Boolean) {
		if (previewTransparent == transparent) return
		previewTransparent = transparent
		setBackgroundColor(if (transparent) Color.TRANSPARENT else palette.keyboardBackground)
		invalidate()
	}

	private fun animateLetterAlpha(target: Float, duration: Long) {
		letterAnimator?.let {
			it.removeAllListeners()
			it.cancel()
		}
		letterAnimator = null
		if (letterAlpha == target) return
		val animation = ValueAnimator.ofFloat(letterAlpha, target).apply {
			this.duration = duration
			addUpdateListener { value ->
				letterAlpha = value.animatedValue as Float
				invalidate()
			}
			addListener(object : AnimatorListenerAdapter() {
				override fun onAnimationEnd(animation: Animator) {
					if (letterAnimator !== animation) return
					letterAnimator = null
					letterAlpha = target
					invalidate()
				}
			})
		}
		letterAnimator = animation
		animation.start()
	}

	private fun dismissDragOverlay(immediate: Boolean = false) {
		dragOverlay?.let { overlay ->
			if (overlay.showing) {
				try {
					if (immediate) {
						windowManager.removeViewImmediate(overlay.view)
					} else {
						windowManager.removeView(overlay.view)
					}
				} catch (_: Exception) {
					// The window may already be gone with the IME window.
				}
				overlay.showing = false
			}
		}
		dragOverlay = null
	}

	private fun showDragOverlay(
		overlay: DragOverlay,
		location: IntArray,
		inset: Float,
	): Boolean {
		val params = overlay.params
		params.token = windowToken
		params.x = location[0]
		params.y = inset.toInt()
		val types = intArrayOf(
			WindowManager.LayoutParams.TYPE_APPLICATION_ATTACHED_DIALOG,
			WindowManager.LayoutParams.TYPE_INPUT_METHOD_DIALOG,
		)
		for (type in types) {
			params.type = type
			try {
				windowManager.addView(overlay.view, params)
				overlay.showing = true
				return true
			} catch (_: Exception) {
				// Try the next compatible window type.
			}
		}
		return false
	}

	private fun cancelDragPreview() {
		dragSettleAnimator?.let {
			it.removeAllListeners()
			it.cancel()
		}
		dragSettleAnimator = null
		letterAnimator?.let {
			it.removeAllListeners()
			it.cancel()
		}
		letterAnimator = null
		setPreviewTransparent(false)
		dismissDragOverlay()
		dragActive = false
		dragTransitioning = false
		pendingRevealAfterLayout = false
		hideChromeUntilResize = false
		dragBandHeight = 0f
		dragStartBandHeight = 0f
	}

	/** Restore the committed real mode after an interrupted preview. */
	private fun abortDragPreview() {
		if (!dragActive && !dragTransitioning) return
		cancelDragPreview()
		ownerRestoreRealMode()
	}

	private fun ownerRestoreRealMode() {
		letterAlpha = 1f
		letterAnimator?.let {
			it.removeAllListeners()
			it.cancel()
		}
		letterAnimator = null
		model?.let { layoutBands(it) }
		requestLayout()
		invalidate()
	}

	private fun createDragOverlay(): DragOverlay? {
		if (width <= 0 || height <= 0) return null
		val suggestion = captureBandBitmap(suggestionTop, suggestionHeight)
		val bottom = captureBandBitmap(utilityTop, utilityHeight)
		val view = DragOverlayView(
			context = context,
			backgroundColor = palette.keyboardBackground,
			suggestion = suggestion,
			bottom = bottom,
			compactContentHeight = compactContentHeight,
			letterHeight = letterHeight,
			padding = padding,
			utilityHeight = utilityHeight,
		)
		val params = WindowManager.LayoutParams(
			width,
			(expandedContentHeight + dp(OVERSCROLL_UP_DP)).toInt(),
			WindowManager.LayoutParams.TYPE_INPUT_METHOD_DIALOG,
			WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
			or WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE
			or WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS
			or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
			PixelFormat.TRANSLUCENT,
		)
		params.gravity = Gravity.BOTTOM or Gravity.START
		params.windowAnimations = 0
		params.setTitle("Type1 drag preview")
		return DragOverlay(params, view)
	}

	/** Render one band of the real keyboard into a bitmap for the preview. */
	private fun captureBandBitmap(top: Float, bandHeight: Float): Bitmap? {
		if (width <= 0) return null
		val pixels = bandHeight.toInt().coerceAtLeast(1)
		val bitmap = Bitmap.createBitmap(width, pixels, Bitmap.Config.ARGB_8888)
		val canvas = Canvas(bitmap)
		canvas.clipRect(0f, 0f, width.toFloat(), pixels.toFloat())
		canvas.translate(0f, -top)
		draw(canvas)
		return bitmap
	}

	private class DragOverlay(
		val params: WindowManager.LayoutParams,
		val view: DragOverlayView,
	) {
		var showing = false
	}

	private class DragOverlayView(
		context: Context,
		backgroundColor: Int,
		private val suggestion: Bitmap?,
		private val bottom: Bitmap?,
		private val compactContentHeight: Float,
		private val letterHeight: Float,
		private val padding: Float,
		private val utilityHeight: Float,
	) : View(context) {

		var ghostBandHeight: Float = letterHeight
			set(value) {
				field = value
				invalidate()
			}

		private val backgroundPaint = Paint().apply { color = backgroundColor }

		override fun onDraw(canvas: Canvas) {
			val ghostTotal = compactContentHeight + (ghostBandHeight - letterHeight)
			val top = height - ghostTotal
			canvas.drawRect(0f, top, width.toFloat(), height.toFloat(), backgroundPaint)
			suggestion?.let { canvas.drawBitmap(it, 0f, top + padding, null) }
			bottom?.let {
				canvas.drawBitmap(it, 0f, height - padding - utilityHeight, null)
			}
		}
	}

	/** Hide and cancel a transient drag preview, e.g. when the IME is hidden. */
	fun dismissDragPreview() {
		if (!dragActive && !dragTransitioning && dragOverlay == null) return
		cancelDragPreview()
		ownerRestoreRealMode()
	}

	/** Height in dp of the bottom row holding the spacebar (36-72). */
	fun setUtilityRowHeight(heightDp: Int) {
		setRowHeight(utilityHeight, heightDp, Prefs.UTILITY_HEIGHT_RANGE) {
			utilityHeight = it
		}
	}

	private fun setRowHeight(current: Float, heightDp: Int, range: IntRange, assign: (Float) -> Unit) {
		val height = dp(heightDp.coerceIn(range).toFloat())
		if (height == current) return
		assign(height)
		requestLayout()
		invalidate()
	}

	override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
		setMeasuredDimension(MeasureSpec.getSize(widthMeasureSpec), totalHeight.toInt() + 1)
	}

	override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
		super.onSizeChanged(w, h, oldw, oldh)
		// Width changes mean rotation/split-screen; a height change is the
		// real compact snap and must not cancel the preview.
		if (w != oldw) {
			// A new width means the navigation bar may have moved; let the
			// inset be learned again.
			bottomInset = 0f
			if (dragActive || dragTransitioning) abortDragPreview()
		}
		model?.let { layoutBands(it) }
		if (pendingRevealAfterLayout) {
			pendingRevealAfterLayout = false
			// This pass draws at the new height; reveal on the next frame so
			// the first complete keyboard is already the final size.
			postOnAnimation { revealAfterResize() }
		}
	}

	private fun layoutBands(row: RowModel) {
		if (width == 0) return

		stripLeft.set(padding, suggestionTop, padding + suggestionHeight, suggestionTop + suggestionHeight)
		stripRight.set(
			width - padding - suggestionHeight,
			suggestionTop,
			width - padding,
			suggestionTop + suggestionHeight,
		)

		suggestionRects.clear()
		val literal = row.stripIsLiteral
		val gripWidth = dp(GRIP_WIDTH_DP)
		val gripLeft = if (literal) padding else stripLeft.right + dp(2f)
		gripRect.set(
			gripLeft,
			suggestionTop,
			gripLeft + gripWidth,
			suggestionTop + suggestionHeight,
		)
		suggestionsLeft = gripRect.right + dp(4f)
		suggestionsRight = stripRight.left - dp(4f)
		val items = row.stripItems
		if (items.isNotEmpty() && suggestionsRight > suggestionsLeft) {
			val each = (suggestionsRight - suggestionsLeft) / items.size
			var x = suggestionsLeft
			for (i in items.indices) {
				suggestionRects += RectF(x, suggestionTop, x + each, suggestionTop + suggestionHeight)
				x += each
			}
		}

		layoutLetters(row.letters)
		layoutUtilities(row.keys)
		layoutAutocorrectToggle(row)
		layoutAddWordButton(row)
	}

	private fun layoutLetters(letters: List<LetterKey>) {
		letterRects.clear()
		compactRects.clear()
		expandedRects.clear()
		rowPrevious.clear()
		rowNext.clear()
		if (letters.isEmpty()) return
		val available = width - padding * 2
		if (available <= 0f) return

		// Compact: all 26 letters on one line, as before.
		val compactEach = available / letters.size
		var x = padding
		for (i in letters.indices) {
			compactRects += RectF(x, letterTop, x + compactEach, letterTop + letterHeight)
			x += compactEach
		}
		compactLetterTextSize = fitLetterTextSize(letters, compactEach - dp(1f))

		// Expanded: physical rows. The core lists letters in column order, so
		// filtering by row preserves the left-to-right order inside each row.
		val rows = Array(3) { ArrayList<Int>() }
		for (i in letters.indices) {
			rows[letters[i].row.coerceIn(0, 2)].add(i)
		}
		for (row in rows) {
			for (position in row.indices) {
				val index = row[position]
				if (position > 0) rowPrevious[index] = row[position - 1]
				if (position < row.size - 1) rowNext[index] = row[position + 1]
			}
		}
		val maxCount = rows.maxOfOrNull { it.size }?.coerceAtLeast(1) ?: 1
		val keyWidth = available / maxCount
		expandedRects.addAll(List(letters.size) { RectF() })
		for (row in 0..2) {
			val indices = rows[row]
			if (indices.isEmpty()) continue
			val rowWidth = indices.size * keyWidth
			val startX = padding + (available - rowWidth) / 2f
			val top = letterTop + row * (expandedLetterHeight + bandGap)
			for (position in indices.indices) {
				val left = startX + position * keyWidth
				expandedRects[indices[position]] =
					RectF(left, top, left + keyWidth, top + expandedLetterHeight)
			}
		}
		expandedLetterTextSize = fitLetterTextSize(letters, keyWidth - dp(1f))

		letterRects.addAll(if (expanded) expandedRects else compactRects)
	}

	/** One text size for a row, measured on the uppercase labels. */
	private fun fitLetterTextSize(letters: List<LetterKey>, maxWidth: Float): Float {
		var size = dp(17f)
		val minimum = dp(9f)
		labelPaint.textSize = size
		while (size > minimum && letters.any { labelPaint.measureText(it.label) > maxWidth }) {
			size -= 0.5f
			labelPaint.textSize = size
		}
		return size
	}

	private fun layoutUtilities(keys: List<UtilityKey>) {
		utilityRects.clear()
		if (keys.isEmpty()) return
		val keyGap = dp(4f)
		val available = width - padding * 2 - keyGap * (keys.size - 1)
		val total = keys.sumOf { it.weight.toDouble() }.toFloat()
		if (available <= 0f || total <= 0f) return
		val unit = available / total
		var x = padding
		for (key in keys) {
			val keyWidth = unit * key.weight
			utilityRects += RectF(x, utilityTop, x + keyWidth, utilityTop + utilityHeight)
			x += keyWidth + keyGap
		}
	}

	/**
	 * The expanded-mode autocorrect switch sits in the empty bottom-left
	 * gutter of the letter band, above the page key. It is only shown on the
	 * Letters page; Symbols and compact mode hide it.
	 */
	private fun layoutAutocorrectToggle(row: RowModel) {
		autocorrectToggleRect.setEmpty()
		autocorrectTrackRect.setEmpty()
		autocorrectCaptionBaseline = 0f
		if (!expanded || row.page != "letters" || row.letters.isEmpty()) return
		var bottomLeft = Float.MAX_VALUE
		var bottomRect: RectF? = null
		for (index in row.letters.indices) {
			if (row.letters[index].row != 2) continue
			val rect = expandedRects.getOrNull(index) ?: continue
			if (rect.left < bottomLeft) {
				bottomLeft = rect.left
				bottomRect = rect
			}
		}
		if (bottomLeft == Float.MAX_VALUE || bottomRect == null) return
		val gutterLeft = padding
		val gutterRight = bottomLeft - dp(2f)
		val available = gutterRight - gutterLeft
		if (available < dp(18f)) return
		val trackWidth = min(toggleTrackWidth, available)
		val pageCenter = utilityRects.firstOrNull()?.centerX() ?: ((gutterLeft + gutterRight) / 2f)
		val minCenter = gutterLeft + trackWidth / 2f
		val maxCenter = gutterRight - trackWidth / 2f
		val centerX = if (minCenter <= maxCenter) {
			pageCenter.coerceIn(minCenter, maxCenter)
		} else {
			(gutterLeft + gutterRight) / 2f
		}
		labelPaint.textSize = expandedLetterTextSize
		val letterBaseline = baseline(bottomRect)
		val metrics = toggleCaptionPaint.fontMetrics
		val captionHeight = metrics.descent - metrics.ascent
		val captionGap = dp(1.5f)
		// Centre the pill optically on the letter height rather than its
		// outline bottom on the baseline; the glyphs' visual centre sits a
		// few dp above the baseline for this typeface.
		val trackBottom = letterBaseline + dp(4f)
		val trackTop = trackBottom - toggleTrackHeight
		val captionTop = trackTop - captionGap - captionHeight
		autocorrectCaptionBaseline = captionTop - metrics.ascent
		autocorrectTrackRect.set(
			centerX - trackWidth / 2f,
			trackTop,
			centerX + trackWidth / 2f,
			trackBottom,
		)
		// The touch target spans the label and switch, ending above the
		// utility band so it cannot hit *123, and never overlapping the row
		// above.
		val rowTop = letterTop + 2f * (expandedLetterHeight + bandGap)
		val captionWidth = toggleCaptionPaint.measureText("A\u2713")
		val controlWidth = maxOf(trackWidth, captionWidth)
		val hitHalf = maxOf(controlWidth / 2f + dp(6f), dp(22f)).coerceAtMost(available / 2f)
		val hitTop = maxOf(rowTop - bandGap + dp(0.5f), captionTop)
		autocorrectToggleRect.set(
			maxOf(gutterLeft, centerX - hitHalf),
			hitTop,
			minOf(gutterRight, centerX + hitHalf),
			rowTop + expandedLetterHeight,
		)
	}

	private fun isAutocorrectToggleShown(): Boolean {
		return expanded &&
			model?.page == "letters" &&
			!autocorrectTrackRect.isEmpty() &&
			letterAlpha > 0.01f
	}

	private fun isAutocorrectToggleTappable(): Boolean {
		return expanded &&
			model?.page == "letters" &&
			!autocorrectToggleRect.isEmpty() &&
			letterAlpha > 0.5f &&
			!hideChromeUntilResize &&
			dragOverlay == null
	}

	/** Right-gutter add-to-personal-dictionary button in expanded Letters. */
	private fun layoutAddWordButton(row: RowModel) {
		addWordRect.setEmpty()
		addWordButtonRect.setEmpty()
		if (!expanded || row.page != "letters" || row.letters.isEmpty()) return
		var bottomRight = Float.MIN_VALUE
		for (index in row.letters.indices) {
			if (row.letters[index].row != 2) continue
			val rect = expandedRects.getOrNull(index) ?: continue
			if (rect.right > bottomRight) bottomRight = rect.right
		}
		if (bottomRight == Float.MIN_VALUE) return
		val gutterLeft = bottomRight + dp(2f)
		val gutterRight = width - padding
		val available = gutterRight - gutterLeft
		if (available < dp(18f)) return
		val buttonWidth = min(addWordButtonWidth, available)
		val pageCenter = utilityRects.lastOrNull()?.centerX() ?: ((gutterLeft + gutterRight) / 2f)
		val minCenter = gutterLeft + buttonWidth / 2f
		val maxCenter = gutterRight - buttonWidth / 2f
		val centerX = if (minCenter <= maxCenter) {
			pageCenter.coerceIn(minCenter, maxCenter)
		} else {
			(gutterLeft + gutterRight) / 2f
		}
		val rowTop = letterTop + 2f * (expandedLetterHeight + bandGap)
		val centerY = if (!autocorrectTrackRect.isEmpty) {
			autocorrectTrackRect.centerY()
		} else {
			rowTop + expandedLetterHeight / 2f
		}
		val top = centerY - addWordButtonHeight / 2f
		addWordButtonRect.set(
			centerX - buttonWidth / 2f,
			top,
			centerX + buttonWidth / 2f,
			top + addWordButtonHeight,
		)
		val hitHalf = maxOf(buttonWidth / 2f + dp(6f), dp(22f)).coerceAtMost(available / 2f)
		addWordRect.set(
			maxOf(gutterLeft, centerX - hitHalf),
			rowTop,
			minOf(gutterRight, centerX + hitHalf),
			rowTop + expandedLetterHeight,
		)
	}

	private fun isAddWordShown(): Boolean {
		return expanded &&
			model?.page == "letters" &&
			!addWordButtonRect.isEmpty() &&
			letterAlpha > 0.01f
	}

	private fun isAddWordEnabled(): Boolean {
		return isAddWordShown() &&
			personalDictionaryWritesAllowed &&
			!(model?.currentToken.isNullOrEmpty())
	}

	private fun isAddWordTappable(): Boolean {
		return isAddWordEnabled() &&
			!addWordRect.isEmpty() &&
			letterAlpha > 0.5f &&
			!hideChromeUntilResize &&
			dragOverlay == null
	}

	fun setPersonalDictionaryWritesAllowed(allowed: Boolean) {
		if (personalDictionaryWritesAllowed == allowed) return
		personalDictionaryWritesAllowed = allowed
		if (!allowed) dismissDictionaryPopup()
		invalidate()
	}

	fun dismissDictionaryPopup() {
		dictionaryPopup?.dismiss()
		dictionaryPopup = null
	}

	private fun showDictionaryTargetPopup() {
		val token = model?.currentToken.orEmpty()
		if (token.isEmpty() || !isAddWordTappable()) return
		val activeIds = model?.languages.orEmpty()
		val catalog = KeyboardController.languages()
		val active = activeIds.map { id ->
			DictionaryTargetPopup.Choice(
				catalog.firstOrNull { it.id == id }?.label ?: id,
				id,
			)
		}
		val remaining = catalog
		.filter { language -> activeIds.none { it == language.id } }
		.map { DictionaryTargetPopup.Choice(it.label, it.id) }
		dictionaryPopup?.dismiss()
		val popup = DictionaryTargetPopup(
			context = context,
			palette = palette,
			onPick = { languageId ->
				listener?.onAddPersonalWord(token, languageId)
			},
			onDismissed = { if (dictionaryPopup === it) dictionaryPopup = null },
		)
		if (popup.show(this, token, active, remaining)) {
			dictionaryPopup = popup
		}
	}

	override fun onDraw(canvas: Canvas) {
		if (!previewTransparent) {
			canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), backgroundPaint)
		} else {
			// Keep the strip under the system navigation bar opaque so the bar
			// does not go see-through during a drag; the content above stays
			// transparent so an overscroll can reveal the app behind it.
			canvas.drawRect(0f, contentHeight, width.toFloat(), height.toFloat(), backgroundPaint)
		}
		val row = model ?: return
		// The preview draws its own strip, and while the window resizes the
		// strip stays hidden so nothing is shown at the old size. A squashed
		// preview, which no longer covers the real strip, must not show a
		// second bar either.
		if (dragOverlay == null && !hideChromeUntilResize) drawSuggestionBand(canvas, row)
		drawUtilities(canvas, row)
		drawLetters(canvas, row)
	}

	private fun drawSuggestionBand(canvas: Canvas, row: RowModel) {
		keyPaint.color = colors.strip
		canvas.drawRoundRect(
			padding,
			suggestionTop,
			width - padding,
			suggestionTop + suggestionHeight,
			corner,
			corner,
			keyPaint,
		)

		labelPaint.color = colors.muted
		labelPaint.textSize = suggestionHeight * 0.40f
		if (!row.stripIsLiteral) {
			drawStripKey(canvas, stripLeft, row.strip.getOrNull(0), 0, row.shift)
		}
		drawStripKey(canvas, stripRight, row.strip.getOrNull(1), 1, row.shift)
		drawGrip(canvas)

		if (row.loading && !row.stripIsLiteral) {
			drawLoadingDots(canvas)
			postInvalidateDelayed(LOADING_ANIMATION_MS)
			return
		}

		if (!row.stripIsLiteral) {
			drawMoreDots(canvas, row)
		}

		val items = row.stripItems
		for (i in items.indices) {
			val rect = suggestionRects.getOrNull(i) ?: continue
			val pressed = pressedSuggestion == i
			if (pressed) {
				keyPaint.color = colors.pressed
				canvas.drawRoundRect(rect, corner, corner, keyPaint)
			}
			labelPaint.color = colors.text
			labelPaint.textSize = fitText(
				items[i],
				rect.width() - dp(8f),
				dp(16f),
				dp(10f),
			)
			canvas.drawText(items[i], rect.centerX(), baseline(rect), labelPaint)
		}
	}

	/** Three pulsing dots in the suggestion strip while dictionaries load. */
	private fun drawLoadingDots(canvas: Canvas) {
		val left = suggestionsLeft
		val right = suggestionsRight
		if (right <= left) return
		val centerX = (left + right) / 2f
		val centerY = suggestionTop + suggestionHeight / 2f
		val gap = dp(7f)
		val radius = dp(2.1f)
		val period = 900f
		val now = (SystemClock.uptimeMillis() % period.toLong()).toFloat()
		for (i in 0..2) {
			val phase = (now / period - i / 3f) * 2f * PI.toFloat()
			val pulse = (sin(phase.toDouble()).toFloat() + 1f) / 2f
			val alpha = 0.25f + 0.75f * pulse
			loadingPaint.color = Color.argb(
				(alpha * 255f).toInt(),
				Color.red(colors.muted),
				Color.green(colors.muted),
				Color.blue(colors.muted),
			)
			canvas.drawCircle(centerX + (i - 1) * gap, centerY, radius, loadingPaint)
		}
	}

	/**
	 * The drag handle between shift and the suggestions. Dragging up expands
	 * the letter band; dragging down compacts it.
	 */
	private fun drawGrip(canvas: Canvas) {
		if (gripRect.isEmpty) return
		if (pressedGrip || layoutDragging) {
			keyPaint.color = colors.pressed
			keyPaint.alpha = if (layoutDragging) 190 else 120
			canvas.drawRoundRect(
				RectF(
					gripRect.left + dp(1f),
					gripRect.top + dp(1f),
					gripRect.right - dp(1f),
					gripRect.bottom - dp(1f),
				),
				dp(5f),
				dp(5f),
				keyPaint,
			)
			keyPaint.alpha = 255
		}
		gripPaint.color = colors.secondary
		val centerX = gripRect.centerX()
		val centerY = gripRect.centerY()
		val radius = dp(1.6f)
		val columnGap = dp(4.4f)
		val rowGap = dp(3.8f)
		for (row in -1..1) {
			for (column in -1..1 step 2) {
				canvas.drawCircle(
					centerX + column * columnGap / 2f,
					centerY + row * rowGap,
					radius,
					gripPaint,
				)
			}
		}
	}

	/** One dot per hidden suggestion, capped at six, centred at the strip top. */
	private fun drawMoreDots(canvas: Canvas, row: RowModel) {
		val count = moreCount(row).coerceAtMost(MAX_MORE_DOTS)
		if (count == 0) return
		val radius = dp(1.5f)
		val gap = dp(2f)
		val centerX = (suggestionsLeft + suggestionsRight) / 2f
		val y = suggestionTop + dp(2.5f) + radius
		val cluster = count * radius * 2f + (count - 1) * gap
		var x = centerX - cluster / 2f + radius
		morePaint.color = colors.secondary
		for (i in 0 until count) {
			canvas.drawCircle(x, y, radius, morePaint)
			x += radius * 2f + gap
		}
	}

	private fun moreCount(row: RowModel? = model): Int {
		row ?: return 0
		if (row.stripIsLiteral) return 0
		return (row.allSuggestions.size - row.suggestions.size).coerceAtLeast(0)
	}

	private fun moreDotsBounds(out: Rect): Boolean {
		val count = moreCount().coerceAtMost(MAX_MORE_DOTS)
		if (count == 0 || width == 0) return false
		val radius = dp(1.5f)
		val gap = dp(2f)
		val cluster = count * radius * 2f + (count - 1) * gap
		val boundsWidth = max(dp(48f), cluster)
		val centerX = (suggestionsLeft + suggestionsRight) / 2f
		out.set(
			(centerX - boundsWidth / 2f).toInt(),
			suggestionTop.toInt(),
			(centerX + boundsWidth / 2f).toInt(),
			(suggestionTop + dp(24f)).toInt(),
		)
		return true
	}

	private fun gripBounds(out: Rect) {
		if (gripRect.isEmpty) {
			out.setEmpty()
			return
		}
		out.set(
			gripRect.left.toInt(),
			gripRect.top.toInt(),
			gripRect.right.toInt(),
			gripRect.bottom.toInt(),
		)
	}

	/** TalkBack activation: dragging is not available, so toggle directly. */
	private fun toggleExpandedFromAccessibility(): Boolean {
		setExpanded(!expanded)
		return true
	}

	private fun autocorrectToggleBounds(out: Rect): Boolean {
		if (!isAutocorrectToggleShown() || autocorrectToggleRect.isEmpty) return false
		out.set(
			autocorrectToggleRect.left.toInt(),
			autocorrectToggleRect.top.toInt(),
			autocorrectToggleRect.right.toInt(),
			autocorrectToggleRect.bottom.toInt(),
		)
		return true
	}

	private fun toggleAutocorrectFromAccessibility(): Boolean {
		if (!isAutocorrectToggleTappable()) return false
		toggleAutocorrect()
		return true
	}

	private fun updateMoreAccessibility() {
		val count = moreCount()
		if (count == lastMoreCount) return
		lastMoreCount = count
		sendAccessibilityEvent(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED)
	}

	/**
	 * Canvas-only controls need virtual nodes for TalkBack: the dot rail for
	 * hidden suggestions, the drag grip for the expanded layout and the
	 * autocorrect switch on the expanded Letters page.
	 */
	override fun getAccessibilityNodeProvider(): AccessibilityNodeProvider? {
		return moreNodeProvider ?: object : AccessibilityNodeProvider() {
			override fun createAccessibilityNodeInfo(virtualViewId: Int): AccessibilityNodeInfo? {
				if (virtualViewId == AccessibilityNodeProvider.HOST_VIEW_ID) {
					val info = AccessibilityNodeInfo.obtain(this@KeyboardView)
					this@KeyboardView.onInitializeAccessibilityNodeInfo(info)
					if (!this@KeyboardView.gripRect.isEmpty) {
						info.addChild(this@KeyboardView, GRIP_NODE_ID)
					}
					if (this@KeyboardView.moreCount() > 0) {
						info.addChild(this@KeyboardView, MORE_NODE_ID)
					}
					if (this@KeyboardView.isAutocorrectToggleShown()) {
						info.addChild(this@KeyboardView, AUTOCORRECT_NODE_ID)
					}
					if (this@KeyboardView.isAddWordShown()) {
						info.addChild(this@KeyboardView, ADD_WORD_NODE_ID)
					}
					return info
				}
				if (virtualViewId == ADD_WORD_NODE_ID) {
					if (!this@KeyboardView.isAddWordShown()) return null
					val parent = Rect()
					this@KeyboardView.addWordRect.roundOut(parent)
					val info = AccessibilityNodeInfo.obtain(
						this@KeyboardView,
						ADD_WORD_NODE_ID,
					)
					info.packageName = this@KeyboardView.context.packageName
					info.className = "android.widget.Button"
					info.contentDescription = this@KeyboardView.context.getString(
						R.string.add_word_to_dictionary,
					)
					info.isEnabled = this@KeyboardView.isAddWordEnabled()
					info.isFocusable = true
					info.isClickable = info.isEnabled
					info.isVisibleToUser = true
					if (info.isEnabled) {
						info.addAction(AccessibilityNodeInfo.ACTION_CLICK)
					}
					info.setBoundsInParent(parent)
					val screen = Rect(parent)
					val location = IntArray(2)
					this@KeyboardView.getLocationOnScreen(location)
					screen.offset(location[0], location[1])
					info.setBoundsInScreen(screen)
					return info
				}
				if (virtualViewId == AUTOCORRECT_NODE_ID) {
					if (!this@KeyboardView.isAutocorrectToggleShown()) return null
					val parent = Rect()
					if (!this@KeyboardView.autocorrectToggleBounds(parent)) return null
					val info = AccessibilityNodeInfo.obtain(
						this@KeyboardView,
						AUTOCORRECT_NODE_ID,
					)
					info.packageName = this@KeyboardView.context.packageName
					info.className = "android.widget.Switch"
					info.contentDescription = this@KeyboardView.context.getString(
						R.string.autocorrect_toggle,
					)
					info.isCheckable = true
					info.isChecked = this@KeyboardView.autocorrectToggle
					info.isEnabled = true
					info.isFocusable = true
					info.isClickable = true
					info.isVisibleToUser = true
					info.addAction(AccessibilityNodeInfo.ACTION_CLICK)
					info.setBoundsInParent(parent)
					val screen = Rect(parent)
					val location = IntArray(2)
					this@KeyboardView.getLocationOnScreen(location)
					screen.offset(location[0], location[1])
					info.setBoundsInScreen(screen)
					return info
				}
				if (virtualViewId == GRIP_NODE_ID) {
					if (this@KeyboardView.gripRect.isEmpty) return null
					val info = AccessibilityNodeInfo.obtain(this@KeyboardView, GRIP_NODE_ID)
					info.packageName = this@KeyboardView.context.packageName
					info.className = "android.widget.Button"
					info.contentDescription = this@KeyboardView.context.getString(
						if (this@KeyboardView.expanded) {
							R.string.keyboard_compact
						} else {
							R.string.keyboard_expand
						},
					)
					info.isEnabled = true
					info.isFocusable = true
					info.isClickable = true
					info.isVisibleToUser = true
					info.addAction(AccessibilityNodeInfo.ACTION_CLICK)
					val parent = Rect()
					this@KeyboardView.gripBounds(parent)
					info.setBoundsInParent(parent)
					val screen = Rect(parent)
					val location = IntArray(2)
					this@KeyboardView.getLocationOnScreen(location)
					screen.offset(location[0], location[1])
					info.setBoundsInScreen(screen)
					return info
				}
				if (virtualViewId != MORE_NODE_ID) return null
				val count = this@KeyboardView.moreCount()
				if (count <= 0) return null
				val info = AccessibilityNodeInfo.obtain(this@KeyboardView, MORE_NODE_ID)
				info.packageName = this@KeyboardView.context.packageName
				info.className = "android.widget.Button"
				info.contentDescription = this@KeyboardView.context.resources.getQuantityString(
					R.plurals.more_suggestions,
					count,
					count,
				)
				info.isEnabled = true
				info.isFocusable = true
				info.isClickable = true
				info.isVisibleToUser = true
				info.addAction(AccessibilityNodeInfo.ACTION_CLICK)
				val parent = Rect()
				if (!this@KeyboardView.moreDotsBounds(parent)) return null
				info.setBoundsInParent(parent)
				val screen = Rect(parent)
				val location = IntArray(2)
				this@KeyboardView.getLocationOnScreen(location)
				screen.offset(location[0], location[1])
				info.setBoundsInScreen(screen)
				return info
			}

			override fun performAction(
				virtualViewId: Int,
				action: Int,
				arguments: Bundle?,
			): Boolean {
				if (virtualViewId == GRIP_NODE_ID && action == AccessibilityNodeInfo.ACTION_CLICK) {
					return this@KeyboardView.toggleExpandedFromAccessibility()
				}
				if (virtualViewId == MORE_NODE_ID && action == AccessibilityNodeInfo.ACTION_CLICK) {
					return this@KeyboardView.openSuggestionPopup()
				}
				if (virtualViewId == AUTOCORRECT_NODE_ID && action == AccessibilityNodeInfo.ACTION_CLICK) {
					return this@KeyboardView.toggleAutocorrectFromAccessibility()
				}
				if (virtualViewId == ADD_WORD_NODE_ID && action == AccessibilityNodeInfo.ACTION_CLICK) {
					if (!this@KeyboardView.isAddWordTappable()) return false
					this@KeyboardView.showDictionaryTargetPopup()
					return true
				}
				return false
			}

			override fun findAccessibilityNodeInfosByText(
				text: String?,
				virtualViewId: Int,
			): MutableList<AccessibilityNodeInfo>? = null

			override fun findFocus(focus: Int): AccessibilityNodeInfo? = null
		}.also { moreNodeProvider = it }
	}

	/** Shift on the left, backspace on the right: real keys inside the strip. */
	private fun drawStripKey(canvas: Canvas, rect: RectF, key: UtilityKey?, index: Int, shift: Int) {
		if (key == null) return
		val pressed = pressedStrip == index
		val highlighted = pressed || key.active
		keyPaint.color = when {
			pressed -> colors.pressed
			key.active -> colors.pressed
			else -> colors.stripKey
		}
		canvas.drawRoundRect(rect, corner, corner, keyPaint)
		// Shift once highlights the arrow; caps lock adds a bar under it.
		val icon = if (key.icon == "shift" && shift == SHIFT_LOCKED) "shift-locked" else key.icon
		val tint = if (highlighted) colors.text else colors.muted
		if (icon.isNotEmpty()) {
			drawIcon(canvas, rect, icon, tint, 20f)
			return
		}
		labelPaint.color = tint
		labelPaint.textSize = fitText(
			key.label,
			rect.width() - dp(8f),
			suggestionHeight * 0.44f,
			dp(10f),
		)
		canvas.drawText(key.label, rect.centerX(), baseline(rect), labelPaint)
	}

	private fun drawLetters(canvas: Canvas, row: RowModel) {
		if (letterAlpha <= 0f) return
		canvas.save()
		canvas.clipRect(0f, letterTop, width.toFloat(), letterTop + letterBandHeight)
		if (expanded) {
			drawLetterLayout(
				canvas,
				row,
				expandedRects,
				expandedLetterTextSize,
				letterAlpha,
				compact = false,
			)
			drawAutocorrectToggle(canvas)
			drawAddWordButton(canvas)
		} else {
			drawLetterLayout(
				canvas,
				row,
				compactRects,
				compactLetterTextSize,
				letterAlpha,
				compact = true,
			)
		}
		canvas.restore()
	}

	/** Small settings-style switch with an `A✓` caption in the letter band. */
	private fun drawAutocorrectToggle(canvas: Canvas) {
		if (!isAutocorrectToggleShown()) return
		val rect = autocorrectTrackRect
		if (rect.isEmpty) return
		val eased = autocorrectToggleProgress.coerceIn(0f, 1f)
		val pressedFade = if (toggleTouchActive && !togglePressedInside) 0.5f else 1f
		val alpha = (255f * letterAlpha * pressedFade).toInt().coerceIn(0, 255)
		val radius = rect.height() / 2f
		toggleFillPaint.color = palette.primary
		toggleFillPaint.alpha = (eased * alpha).toInt().coerceIn(0, 255)
		canvas.drawRoundRect(rect, radius, radius, toggleFillPaint)

		val inset = toggleOutlinePaint.strokeWidth / 2f
		val outlineRect = RectF(
			rect.left + inset,
			rect.top + inset,
			rect.right - inset,
			rect.bottom - inset,
		)
		val ringRadius = (radius - inset).coerceAtLeast(0f)
		toggleOutlinePaint.color = ThemeColor.blend(palette.outline, palette.primary, eased)
		toggleOutlinePaint.alpha = alpha
		canvas.drawRoundRect(outlineRect, ringRadius, ringRadius, toggleOutlinePaint)

		val thumbRadius = (rect.height() - 2f * toggleThumbInset) / 2f
		val startX = rect.left + toggleThumbInset + thumbRadius
		val endX = rect.right - toggleThumbInset - thumbRadius
		val centerX = startX + (endX - startX) * eased
		val centerY = rect.centerY()
		toggleThumbPaint.color = ThemeColor.blend(palette.outline, palette.background, eased)
		toggleThumbPaint.alpha = alpha
		canvas.drawCircle(centerX, centerY, thumbRadius, toggleThumbPaint)

		toggleCaptionPaint.color = ThemeColor.blend(colors.muted, palette.primary, eased)
		toggleCaptionPaint.alpha = alpha
		canvas.drawText(
			"A\u2713",
			rect.centerX(),
			autocorrectCaptionBaseline,
			toggleCaptionPaint,
		)
	}

	/** Right-gutter book-plus button that adds the current token to the dictionary. */
	private fun drawAddWordButton(canvas: Canvas) {
		if (!isAddWordShown()) return
		val rect = addWordButtonRect
		if (rect.isEmpty) return
		val enabled = isAddWordEnabled()
		val pressed = addWordTouchActive && addWordPressedInside && enabled
		val alpha = (255f * letterAlpha).toInt().coerceIn(0, 255)
		val previousAlpha = keyPaint.alpha
		keyPaint.color = when {
			pressed -> colors.utilityPressed
			enabled -> colors.utility
			else -> colors.utility
		}
		keyPaint.alpha = ((if (enabled) 255 else 150) * alpha / 255f).toInt().coerceIn(0, 255)
		val radius = rect.height() / 2f
		canvas.drawRoundRect(rect, radius, radius, keyPaint)
		keyPaint.alpha = previousAlpha
		val tint = if (enabled) colors.onUtility else colors.muted
		val iconAlpha = (alpha * (if (enabled) 1f else 0.85f)).toInt().coerceIn(0, 255)
		drawIcon(canvas, rect, "book-plus", tint, 20f, iconAlpha)
	}

	private fun drawLetterLayout(
		canvas: Canvas,
		row: RowModel,
		rects: List<RectF>,
		textSize: Float,
		alpha: Float,
		compact: Boolean,
	) {
		if (alpha <= 0f) return
		val previousKeyAlpha = keyPaint.alpha
		for (i in row.letters.indices) {
			val rect = rects.getOrNull(i) ?: continue
			val letter = row.letters[i]
			val dy = if (compact) rowOffset(letter) else 0f
			if (pressedLetter == i) {
				keyPaint.color = colors.pressed
				keyPaint.alpha = (255f * alpha).toInt().coerceIn(0, 255)
				if (compact) {
					val half = dp(19f)
					val center = rect.centerY() + dy
					canvas.drawRoundRect(
						RectF(rect.left + dp(1f), center - half, rect.right - dp(1f), center + half),
						dp(6f),
						dp(6f),
						keyPaint,
					)
				} else {
					canvas.drawRoundRect(
						RectF(
							rect.left + dp(1f),
							rect.top + dp(1f),
							rect.right - dp(1f),
							rect.bottom - dp(1f),
						),
						dp(6f),
						dp(6f),
						keyPaint,
					)
				}
			}
			labelPaint.color = colors.text
			labelPaint.textSize = textSize
			labelPaint.alpha = (255f * alpha).toInt().coerceIn(0, 255)
			val label = displayLabel(letter, row.caps)
			canvas.drawText(label, rect.centerX(), baseline(rect) + dy, labelPaint)
		}
		keyPaint.alpha = previousKeyAlpha
		labelPaint.alpha = 255
	}

	/** Uppercase while shift (or auto-capitals) is active, lowercase otherwise. */
	private fun displayLabel(letter: LetterKey, caps: Boolean): String {
		if (!letter.letter) return letter.label
		return if (caps) letter.label.uppercase() else letter.label.lowercase()
	}

	/** Top-row letters sit higher, bottom-row letters lower. */
	private fun rowOffset(letter: LetterKey): Float {
		return when (letter.row) {
			0 -> -dp(7f)
			2 -> dp(7f)
			else -> 0f
		}
	}

	private fun drawUtilities(canvas: Canvas, row: RowModel) {
		for (i in row.keys.indices) {
			val rect = utilityRects.getOrNull(i) ?: continue
			val key = row.keys[i]
			val pressed = pressedUtility == i
			val enter = key.kind == "enter"
			keyPaint.color = when {
				enter -> colors.utilityPressed
				pressed || key.active -> colors.pressed
				else -> colors.utility
			}
			canvas.drawRoundRect(rect, corner, corner, keyPaint)

			if (key.icon.isNotEmpty()) {
				val tint = if (enter) colors.onUtilityPressed else colors.onUtility
				drawIcon(canvas, rect, key.icon, tint, 22f)
				continue
			}

			// The page key has ten digit alternates and the period key has a
			// full symbol set; showing all of them as a hint would be noise.
			if (key.alts.isNotEmpty() && key.kind != "page") {
				val hint = if (key.alts.size <= 3) {
					key.alts.joinToString(" ")
				} else {
					"…"
				}
				labelPaint.color = if (enter) colors.onUtilityPressed else colors.onUtility
				labelPaint.textAlign = Paint.Align.RIGHT
				labelPaint.textSize = fitText(hint, rect.width() - dp(4f), dp(10f), dp(7f))
				canvas.drawText(hint, rect.right - dp(3f), rect.top + labelPaint.textSize, labelPaint)
				labelPaint.textAlign = Paint.Align.CENTER
			}

			labelPaint.color = if (enter) colors.onUtilityPressed else colors.onUtility
			labelPaint.textSize = fitText(key.label, rect.width() - dp(6f), dp(16f), dp(9f))
			canvas.drawText(key.label, rect.centerX(), baseline(rect), labelPaint)
		}
	}

	private fun drawIcon(
		canvas: Canvas,
		rect: RectF,
		name: String,
		color: Int,
		sizeDp: Float,
		alpha: Int = 255,
	) {
		val drawable = iconDrawables[name] ?: return
		val size = dp(sizeDp)
		val left = (rect.centerX() - size / 2f).toInt()
		val top = (rect.centerY() - size / 2f).toInt()
		drawable.setBounds(left, top, left + size.toInt(), top + size.toInt())
		drawable.setTint(color)
		drawable.alpha = alpha.coerceIn(0, 255)
		drawable.draw(canvas)
	}

	/** Floating bubble with the alternates of the pressed key and, for Latin
	 *  layouts, its neighbours. */
	private fun showAltPopup(index: Int): Boolean {
		val letters = model?.letters ?: return false
		val letter = letters.getOrNull(index) ?: return false
		val rect = letterRects.getOrNull(index) ?: return false
		val mergeNeighbours = model?.mergeLetterAlts != false

		val entries = ArrayList<AltEntry>()
		val seen = HashSet<String>()
		fun addAlt(entry: AltEntry) {
			if (seen.add(entry.display)) entries += entry
		}
		if (mergeNeighbours) {
			val previous = if (expanded) rowPrevious[index] else index - 1
			previous?.let { letters.getOrNull(it)?.alts?.forEach { alt -> addAlt(AltEntry("alt:$alt", alt)) } }
		}
		val baseLabel = if (model?.caps == true) letter.label else letter.label.lowercase()
		val baseIndex = entries.size
		// The commit text differs from the id for Hangul keys (`ko_t` -> `ㅅ`).
		entries += AltEntry("alt:${letter.commit}", baseLabel)
		seen += baseLabel
		letter.alts.forEach { addAlt(AltEntry("alt:$it", it)) }
		if (mergeNeighbours) {
			val next = if (expanded) rowNext[index] else index + 1
			next?.let { letters.getOrNull(it)?.alts?.forEach { alt -> addAlt(AltEntry("alt:$alt", alt)) } }
		}
		if (entries.size <= 1) return false
		return showAltEntries(entries, rect, baseIndex, if (expanded) rect.top else letterTop)
	}

	/** Long-press popup for a bottom-row key with symbols (the period). */
	private fun showUtilityAltPopup(index: Int): Boolean {
		val key = model?.keys?.getOrNull(index) ?: return false
		val rect = utilityRects.getOrNull(index) ?: return false
		if (key.alts.isEmpty()) return false

		val entries = ArrayList<AltEntry>()
		// Keep the key's own symbol between its alternates, so the finger
		// starts on the symbol that was pressed.
		entries += AltEntry("sym:${key.alts.first()}", key.alts.first())
		val baseIndex = entries.size
		entries += AltEntry("sym:${key.label}", key.label)
		for (alt in key.alts.drop(1)) {
			entries += AltEntry("sym:$alt", alt)
		}
		return showAltEntries(entries, rect, baseIndex, utilityTop)
	}

	/** Long-press popup on the page key: type one digit without switching page. */
	private fun showPageAltPopup(index: Int): Boolean {
		val key = model?.keys?.getOrNull(index) ?: return false
		val rect = utilityRects.getOrNull(index) ?: return false
		if (key.alts.isEmpty()) return false
		val entries = key.alts.map { AltEntry("sym:$it", it) }
		// Anchor the first cell over the page key and start unselected, so a
		// long press alone never types a digit.
		return showAltEntries(entries, rect, 0, utilityTop, initialSelected = -1)
	}

	/**
	 * Long-press on the comma: emoji picker, plus the profile switcher when
	 * there is another profile to cycle to.
	 */
	private fun showCommaPopup(index: Int): Boolean {
		val rect = utilityRects.getOrNull(index) ?: return false
		val entries = ArrayList<AltEntry>()
		if (profileCount >= 2) {
			entries += AltEntry(PROFILE_NEXT, "", "planet")
		}
		entries += AltEntry(EMOJI_PICKER, "🙂")
		entries += AltEntry(SETTINGS_OPEN, "\u2699")
		return showAltEntries(
			entries,
			rect,
			0,
			utilityTop,
			initialSelected = 0,
			cellDp = PLANET_CELL_DP,
		)
	}

	private fun showAltEntries(
		entries: List<AltEntry>,
		rect: RectF,
		baseIndex: Int,
		bandTop: Float,
		initialSelected: Int = baseIndex,
		cellDp: Float = ALT_CELL_DP,
	): Boolean {
		dismissAltPopup()

		val count = entries.size
		val desiredWidth = count * dp(cellDp) + dp(8f)
		val bubbleWidth = min(desiredWidth, width - dp(8f))
		val bubbleHeight = dp(ALT_HEIGHT_DP)
		val cellWidth = bubbleWidth / count

		val popupView = AltView(context, entries)
		val popup = PopupWindow(popupView, bubbleWidth.toInt(), bubbleHeight.toInt(), false)
		popup.isTouchable = false
		popup.isFocusable = false
		popup.isOutsideTouchable = false
		popup.setBackgroundDrawable(null)
		popup.elevation = dp(8f)

		val location = IntArray(2)
		getLocationInWindow(location)
		// Center the pressed key's cell over the key, not the whole bubble, so
		// the finger starts on its own character.
		val baseCenter = (baseIndex + 0.5f) * cellWidth
		val maxLeft = (width - bubbleWidth).toInt()
		val leftInView = (
			(rect.centerX() - baseCenter).toInt()
			. coerceIn(0, maxOf(0, maxLeft))
		)
		val x = location[0] + leftInView
		val y = (location[1] + bandTop - bubbleHeight - dp(6f)).toInt().coerceAtLeast(0)

		try {
			popup.showAtLocation(this, Gravity.NO_GRAVITY, x, y)
		} catch (_: Exception) {
			return false
		}

		altPopup = popup
		altPopupView = popupView
		altEntries = entries
		altSelected = initialSelected
		popupView.selected = initialSelected
		altCellWidth = cellWidth
		altPopupLeft = leftInView.toFloat()
		return true
	}

	private fun updateAltSelection(x: Float) {
		if (altPopup == null || altEntries.isEmpty()) return
		// The page-key popup starts unselected; ignore hand jitter until the
		// finger really slides.
		if (altSelected < 0 && abs(x - downX) < dp(ALT_SELECT_SLOP_DP)) return
		val index = (
			((x - altPopupLeft) / altCellWidth).toInt()
			. coerceIn(0, altEntries.size - 1)
		)
		if (index != altSelected) {
			altSelected = index
			altPopupView?.selected = index
			performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
		}
	}

	private fun dismissAltPopup() {
		altPopup?.dismiss()
		altPopup = null
		altPopupView = null
		altEntries = emptyList()
		altSelected = -1
	}

	private inner class AltView(context: Context, private val entries: List<AltEntry>) : View(context) {
		var selected = -1
			set(value) {
				field = value
				invalidate()
			}

		private val bubblePaint = Paint(Paint.ANTI_ALIAS_FLAG)
		private val popupTextPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
			typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
			textAlign = Paint.Align.CENTER
		}

		override fun onDraw(canvas: Canvas) {
			bubblePaint.color = colors.key
			canvas.drawRoundRect(0f, 0f, width.toFloat(), height.toFloat(), corner, corner, bubblePaint)

			val cell = width.toFloat() / entries.size
			for (i in entries.indices) {
				val left = i * cell
				if (i == selected) {
					bubblePaint.color = colors.pressed
					canvas.drawRoundRect(
						left + dp(2f),
						dp(2f),
						left + cell - dp(2f),
						height - dp(2f),
						corner,
						corner,
						bubblePaint,
					)
				}
				val entry = entries[i]
				popupTextPaint.color = colors.text
				if (entry.icon.isNotEmpty()) {
					val iconSize = min(cell, height.toFloat()) * 0.56f
					val iconLeft = left + (cell - iconSize) / 2f
					val iconTop = (height - iconSize) / 2f
					iconDrawables[entry.icon]?.let { drawable ->
						drawable.setBounds(
							iconLeft.toInt(),
							iconTop.toInt(),
							(iconLeft + iconSize).toInt(),
							(iconTop + iconSize).toInt(),
						)
						drawable.setTint(popupTextPaint.color)
						drawable.draw(canvas)
					}
				} else {
					popupTextPaint.textSize = fitPopupText(entry.display, cell - dp(4f))
					val baseline = height / 2f - (popupTextPaint.ascent() + popupTextPaint.descent()) / 2f
					canvas.drawText(entry.display, left + cell / 2f, baseline, popupTextPaint)
				}
			}
		}

		private fun fitPopupText(text: String, maxWidth: Float): Float {
			var size = height * 0.46f
			popupTextPaint.textSize = size
			while (size > dp(9f) && popupTextPaint.measureText(text) > maxWidth) {
				size -= 0.5f
				popupTextPaint.textSize = size
			}
			return size
		}
	}

	private fun baseline(rect: RectF): Float {
		return rect.centerY() - (labelPaint.ascent() + labelPaint.descent()) / 2f
	}

	private fun fitText(text: String, maxWidth: Float, startSize: Float, minSize: Float): Float {
		var size = startSize
		labelPaint.textSize = size
		while (size > minSize && labelPaint.measureText(text) > maxWidth) {
			size -= 0.5f
			labelPaint.textSize = size
		}
		return size
	}

	private fun startPress(x: Float, y: Float) {
		longPressFired = false
		lastX = x
		downX = x
		band = bandAt(y)
		when (band) {
			Band.Suggestions -> {
				if (gripRect.contains(x, y)) {
					pressedGrip = true
					layoutDragStartY = y
					invalidate()
				} else {
					val literal = model?.stripIsLiteral == true
					pressedStrip = when {
						!literal && stripLeft.contains(x, y) -> 0
						stripRight.contains(x, y) -> 1
						else -> -1
					}
					downStrip = pressedStrip
					downBackspace = model?.strip?.getOrNull(pressedStrip).isBackspace()
					if (pressedStrip >= 0) {
						if (pressedStrip == 0) layoutDragStartY = y
						performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
						scheduleLongPress()
					} else {
						pressedSuggestion = hit(suggestionRects, x)
						if (pressedSuggestion >= 0) {
							performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
							scheduleLongPress()
						}
					}
					invalidate()
				}
			}
			Band.Letters -> {
				if (isAutocorrectToggleTappable() && autocorrectToggleRect.contains(x, y)) {
					toggleTouchActive = true
					togglePressedInside = true
					pressedLetter = -1
					performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
				} else if (isAddWordShown() && addWordRect.contains(x, y)) {
					addWordTouchActive = true
					addWordPressedInside = true
					pressedLetter = -1
					if (isAddWordEnabled()) {
						performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
					}
				} else {
					pressedLetter = hitLetter(x, y)
					if (pressedLetter >= 0) {
						performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
						scheduleLongPress()
					}
				}
				invalidate()
			}
			Band.Utilities -> {
				downUtility = hit(utilityRects, x)
				pressedUtility = downUtility
				downBackspace = model?.keys?.getOrNull(downUtility).isBackspace()
				if (downUtility >= 0) {
					performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
					scheduleLongPress()
					spaceDragging = (
						spaceCursorEnabled
						&& model?.keys?.getOrNull(downUtility)?.kind == "space"
					)
					if (spaceDragging) {
						spaceAnchorX = x
						spaceMoved = false
						spaceSteps = 0
						spaceRoomLeft = 0
						spaceRoomRight = 0
						spaceBudgetLoaded = false
					}
				}
				invalidate()
			}
			Band.None -> Unit
		}
	}

	private fun finishPress() {
		cancelTimers()
		if (layoutDragging) {
			finishOverlayDrag(cancel = false)
			resetTouch()
			return
		}
		if (pressedGrip) {
			resetTouch()
			return
		}
		if (selecting) {
			selecting = false
			listener?.onActions(controller.press("delete_selection"))
			refresh()
			resetTouch()
			return
		}
		if (altPopup != null) {
			val entry = altEntries.getOrNull(altSelected)
			// A page-key popup starts unselected: releasing without sliding
			// keeps the normal page switch instead of typing a digit.
			val switchPage = (
				entry == null
				&& band == Band.Utilities
				&& model?.keys?.getOrNull(downUtility)?.kind == "page"
			)
			val cycleProfile = entry?.keyId == PROFILE_NEXT
			val openEmoji = entry?.keyId == EMOJI_PICKER
			val openSettings = entry?.keyId == SETTINGS_OPEN
			dismissAltPopup()
			when {
				cycleProfile -> listener?.onCycleProfile()
				openEmoji -> openEmojiPicker()
				openSettings -> listener?.onOpenSettings()
				entry != null -> emit(controller.press(entry.keyId))
				switchPage -> emit(controller.press("page"))
			}
			resetTouch()
			return
		}

		if (band == Band.Letters && (toggleTouchActive || addWordTouchActive)) {
			if (toggleTouchActive) {
				val fire = togglePressedInside && isAutocorrectToggleTappable()
				resetTouch()
				if (fire) toggleAutocorrect()
			} else {
				val fire = addWordPressedInside && isAddWordTappable()
				resetTouch()
				if (fire) {
					playClick()
					showDictionaryTargetPopup()
				}
			}
			return
		}

		when (band) {
			Band.Suggestions -> when {
				pressedStrip >= 0 && !longPressFired -> model?.strip?.getOrNull(pressedStrip)?.let { emit(controller.press(it.id)) }
				pressedSuggestion >= 0 && !longPressFired -> {
					val row = model
					if (row != null && row.stripIsLiteral) {
						row.stripChars.getOrNull(pressedSuggestion)?.let {
							emit(controller.press("sym:$it"))
						}
					} else {
						emit(controller.press("$SUGGESTION_PREFIX$pressedSuggestion"))
					}
				}
			}
			Band.Letters -> if (!longPressFired && pressedLetter >= 0) {
				model?.letters?.getOrNull(pressedLetter)?.let { emit(controller.press(it.id)) }
			}
			Band.Utilities -> {
				if (spaceDragging) {
					if (!spaceMoved) {
						model?.keys?.getOrNull(pressedUtility)?.let { emit(controller.press(it.id)) }
					}
				} else if (!longPressFired && pressedUtility >= 0 && pressedUtility == downUtility) {
					model?.keys?.getOrNull(pressedUtility)?.let { emit(controller.press(it.id)) }
				}
			}
			Band.None -> Unit
		}
		resetTouch()
	}

	override fun onTouchEvent(event: MotionEvent): Boolean {
		if (dragTransitioning) return true
		when (event.actionMasked) {
			MotionEvent.ACTION_DOWN -> {
				cancelTimers()
				resetTouch()
				activePointerId = event.getPointerId(0)
				startPress(event.x, event.y)
				return true
			}

			MotionEvent.ACTION_POINTER_DOWN -> {
				if (layoutDragging) {
					finishOverlayDrag(cancel = true)
					resetTouch()
					return true
				}
				val index = event.actionIndex
				// Commit the held key first: keys must reach the editor in the
				// order they went down, even when several fingers overlap.
				finishPress()
				activePointerId = event.getPointerId(index)
				startPress(event.getX(index), event.getY(index))
				return true
			}

			MotionEvent.ACTION_MOVE -> {
				val index = event.findPointerIndex(activePointerId)
				if (index < 0) {
					resetTouch()
					return true
				}
				val x = event.getX(index)
				val y = event.getY(index)
				lastX = x
				// Dragging up from the grip (or from shift) previews the
				// expanded band; dragging down previews the compact band.
				// The real keyboard does not resize until release.
				if (layoutDragging) {
					updateOverlayDrag(y)
					return true
				}
				if (pressedGrip || (band == Band.Suggestions && downStrip == 0)) {
					val dy = y - layoutDragStartY
					val dx = x - downX
					if (abs(dy) >= dp(LAYOUT_DRAG_THRESHOLD_DP) && abs(dy) > abs(dx) * 1.2f) {
						layoutDragging = true
						cancelTimers()
						performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
						// Only the meaningful direction opens a preview: up from
						// compact, down from expanded.
						val valid = if (expanded) dy > 0f else dy < 0f
						if (valid) startOverlayDrag(y)
						return true
					}
				}
				// A clear leftward swipe on backspace means the user wants
				// selection mode; start it now instead of waiting for the
				// long-press timeout.
				if (
					!selecting
					&& downBackspace
					&& backspaceHold == BackspaceHold.Select
					&& x <= downX - dp(swipeStepDp.toFloat())
				) {
					cancelTimers()
					handleBackspaceHold()
					dragSelection(x)
					return true
				}
				if (selecting) {
					dragSelection(x)
					return true
				}
				if (altPopup != null) {
					updateAltSelection(x)
					return true
				}
				when (band) {
					Band.Letters -> {
						if (toggleTouchActive) {
							val inside = (
								isAutocorrectToggleTappable()
								&& autocorrectToggleRect.contains(x, y)
							)
							if (inside != togglePressedInside) {
								togglePressedInside = inside
								invalidate()
							}
						} else if (addWordTouchActive) {
							val inside = (
								isAddWordShown()
								&& addWordRect.contains(x, y)
							)
							if (inside != addWordPressedInside) {
								addWordPressedInside = inside
								invalidate()
							}
						} else {
							val letter = hitLetter(x, y)
							if (letter != pressedLetter) {
								pressedLetter = letter
								invalidate()
							}
						}
					}
					Band.Utilities -> {
						if (spaceDragging) {
							dragSpaceCursor(x)
						} else {
							val utility = hit(utilityRects, x)
							if (utility != pressedUtility) {
								pressedUtility = utility
								invalidate()
							}
						}
					}
					Band.Suggestions -> {
						if (!pressedGrip) {
							if (pressedStrip >= 0) {
								val literal = model?.stripIsLiteral == true
								val next = when {
									!literal && stripLeft.contains(x, y) -> 0
									stripRight.contains(x, y) -> 1
									else -> -1
								}
								if (next != pressedStrip) {
									pressedStrip = next
									invalidate()
								}
							} else {
								val suggestion = hit(suggestionRects, x)
								if (suggestion != pressedSuggestion) {
									pressedSuggestion = suggestion
									invalidate()
								}
							}
						}
					}
					Band.None -> Unit
				}
				return true
			}

			MotionEvent.ACTION_POINTER_UP -> {
				if (layoutDragging) {
					finishOverlayDrag(cancel = false)
					resetTouch()
					return true
				}
				val index = event.actionIndex
				if (event.getPointerId(index) == activePointerId) {
					finishPress()
				}
				return true
			}

			MotionEvent.ACTION_UP -> {
				if (layoutDragging) {
					finishOverlayDrag(cancel = false)
					resetTouch()
				} else {
					finishPress()
				}
				return true
			}

			MotionEvent.ACTION_CANCEL -> {
				if (layoutDragging) {
					// A cancel here means the pointer left the window (easy on a
					// hard upward overshoot) or the system interrupted. Commit
					// the nearer mode instead of throwing the gesture away.
					finishOverlayDrag(cancel = false)
					resetTouch()
					return true
				}
				cancelTimers()
				resetTouch()
				return true
			}
		}
		return true
	}

	private fun bandAt(y: Float): Band {
		return when {
			y < letterTop - bandGap / 2f -> Band.Suggestions
			y < utilityTop - bandGap / 2f -> Band.Letters
			y <= height.toFloat() -> Band.Utilities
			else -> Band.None
		}
	}

	private fun hit(rects: List<RectF>, x: Float): Int {
		for (i in rects.indices) {
			if (x >= rects[i].left && x <= rects[i].right) return i
		}
		return -1
	}

	/** Nearest-letter lookup in two dimensions, so row gaps stay typable. */
	private fun hitLetter(x: Float, y: Float): Int {
		if (letterRects.isEmpty()) return -1
		var best = -1
		var bestDistance = Float.MAX_VALUE
		for (i in letterRects.indices) {
			val rect = letterRects[i]
			val dx = when {
				x < rect.left -> rect.left - x
				x > rect.right -> x - rect.right
				else -> 0f
			}
			val dy = when {
				y < rect.top -> rect.top - y
				y > rect.bottom -> y - rect.bottom
				else -> 0f
			}
			val distance = dx * dx + dy * dy
			if (distance < bestDistance) {
				bestDistance = distance
				best = i
			}
		}
		return best
	}

	private fun scheduleLongPress() {
		handler.removeCallbacks(longPressRunnable)
		handler.postDelayed(longPressRunnable, LONG_PRESS_MS)
	}

	private fun emit(actions: List<KeyAction>) {
		if (actions.isNotEmpty()) {
			playClick()
			listener?.onActions(actions)
		}
		refresh()
	}

	/** One caret step per configured number of dp of horizontal travel. */
	private fun dragSpaceCursor(x: Float) {
		val step = dp(swipeStepDp.toFloat())
		var delta = x - spaceAnchorX
		if (!spaceBudgetLoaded && abs(delta) >= step) {
			// Read the caret room on the first actual drag, not on every tap.
			val room = listener?.onSpaceDragStart()
			spaceRoomLeft = room?.first ?: 0
			spaceRoomRight = room?.second ?: 0
			spaceBudgetLoaded = true
		}
		while (abs(delta) >= step) {
			val direction = if (delta > 0f) 1 else -1
			val blocked = (
				(direction > 0 && spaceSteps >= spaceRoomRight)
				|| (direction < 0 && spaceSteps <= -spaceRoomLeft)
			)
			if (blocked) {
				// There is no room for another caret step. Follow the finger so
				// reversing direction responds immediately, and suppress the
				// space tap because this was a drag gesture.
				spaceMoved = true
				spaceAnchorX = x
				break
			}
			spaceAnchorX += direction * step
			spaceSteps += direction
			listener?.onActions(
				controller.press(if (direction > 0) "cursor_right" else "cursor_left")
			)
			if (!spaceMoved) {
				spaceMoved = true
				// The caret moved: suggestions for the old word are stale.
				refresh()
			}
			delta = x - spaceAnchorX
		}
	}

	private fun startRepeat() {
		handler.post(repeatRunnable)
	}

	private fun handleBackspaceHold() {
		when (backspaceHold) {
			BackspaceHold.None -> Unit
			BackspaceHold.Repeat -> {
				longPressFired = true
				startRepeat()
			}
			BackspaceHold.Select -> {
				longPressFired = true
				selecting = true
				// Count any movement already made during the hold: using only
				// the position at long-press time made the first character
				// need that extra travel before it appeared.
				selectAnchorX = maxOf(downX, lastX)
				selectSteps = 0
				listener?.onActions(controller.press("start_selection"))
				performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
			}
		}
	}

	/** One selection character per configured number of dp between finger and anchor. */
	private fun dragSelection(x: Float) {
		val step = dp(swipeStepDp.toFloat())
		val target = maxOf(0, ((selectAnchorX - x) / step).toInt())
		while (selectSteps < target) {
			selectSteps++
			listener?.onActions(controller.press("select_left"))
		}
		while (selectSteps > target) {
			selectSteps--
			listener?.onActions(controller.press("select_right"))
		}
	}

	private fun cancelTimers() {
		handler.removeCallbacks(longPressRunnable)
		handler.removeCallbacks(repeatRunnable)
	}

	private fun resetTouch() {
		band = Band.None
		activePointerId = -1
		toggleTouchActive = false
		togglePressedInside = false
		addWordTouchActive = false
		addWordPressedInside = false
		pressedLetter = -1
		pressedUtility = -1
		pressedSuggestion = -1
		pressedStrip = -1
		pressedGrip = false
		layoutDragging = false
		layoutDragStartY = 0f
		downUtility = -1
		downStrip = -1
		downBackspace = false
		dismissAltPopup()
		longPressFired = false
		spaceDragging = false
		spaceMoved = false
		spaceAnchorX = 0f
		spaceRoomLeft = 0
		spaceRoomRight = 0
		spaceSteps = 0
		spaceBudgetLoaded = false
		selecting = false
		selectSteps = 0
		selectAnchorX = 0f
		invalidate()
	}

	private fun playClick() {
		try {
			audio.playSoundEffect(AudioManager.FX_KEYPRESS_STANDARD, 0.6f)
		} catch (_: Exception) {
			// Sound is best effort.
		}
	}

	override fun onDetachedFromWindow() {
		handler.removeCallbacksAndMessages(null)
		dragSettleAnimator?.let {
			it.removeAllListeners()
			it.cancel()
		}
		dragSettleAnimator = null
		letterAnimator?.let {
			it.removeAllListeners()
			it.cancel()
		}
		letterAnimator = null
		autocorrectToggleAnimator?.let {
			it.removeAllListeners()
			it.cancel()
		}
		autocorrectToggleAnimator = null
		dismissDragOverlay()
		dragActive = false
		dragTransitioning = false
		dismissEmojiPicker()
		dismissSuggestionPopup()
		dismissAltPopup()
		super.onDetachedFromWindow()
	}

	private fun dp(value: Float): Float = value * resources.displayMetrics.density

	private companion object {
		// Long press tells a tap apart from a hold. A deliberate leftward
		// swipe on backspace starts selection before this timer fires.
		const val LONG_PRESS_MS = 320L
		const val REPEAT_MS = 55L
		const val LOADING_REFRESH_MS = 120L
		const val LOADING_ANIMATION_MS = 80L
		const val MAX_MORE_DOTS = 6
		const val MORE_NODE_ID = 1
		const val GRIP_NODE_ID = 2
		const val AUTOCORRECT_NODE_ID = 3
		const val ADD_WORD_NODE_ID = 4
		const val TOGGLE_ANIMATION_MS = 200L
		const val GRIP_WIDTH_DP = 14f
		const val LAYOUT_DRAG_THRESHOLD_DP = 20f
		const val DRAG_LETTER_FADE_MS = 80L
		const val DRAG_SETTLE_MS = 160L
		const val OVERSCROLL_UP_DP = 44f
		const val OVERSCROLL_DOWN_DP = 28f
		/** Grace for the preview window to reach the screen before fading out. */
		const val PREVIEW_TRANSPARENT_DELAY_MS = 32L
		const val ALT_CELL_DP = 40f
		const val ALT_HEIGHT_DP = 44f
		const val ALT_SELECT_SLOP_DP = 6f
		const val PLANET_CELL_DP = 64f
		const val PROFILE_NEXT = "profile:next"
		const val EMOJI_PICKER = "emoji:picker"
		const val SETTINGS_OPEN = "settings:open"
		// ShiftState::Locked in the core.
		const val SHIFT_LOCKED = 2
	}
}
