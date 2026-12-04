package fr.type1.keyboard

import android.animation.ValueAnimator
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.util.AttributeSet
import android.util.TypedValue
import android.view.Gravity
import android.view.animation.AccelerateDecelerateInterpolator
import android.widget.CompoundButton
import kotlin.math.max
import kotlin.math.roundToInt

/**
 * A flat switch in the style of the reference toggles: a pill track and a
 * large thumb. Toggling fades the track/thumb colours and slides the thumb
 * with an ease-in/ease-out curve.
 */
class Type1Switch @JvmOverloads constructor(
	context: Context,
	attrs: AttributeSet? = null,
	defStyleAttr: Int = android.R.attr.switchStyle,
) : CompoundButton(context, attrs, defStyleAttr) {

	private val density = resources.displayMetrics.density
	private val trackWidth = dp(52f)
	private val trackHeight = dp(32f)
	private val thumbInset = dp(3f)
	private val endGap = dp(12f)
	private val strokeWidth = dp(1.5f)
	private val basePaddingRight = paddingRight

	private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
		style = Paint.Style.FILL
	}
	private val outlinePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
		style = Paint.Style.STROKE
		strokeWidth = this@Type1Switch.strokeWidth.toFloat()
	}
	private val thumbPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
		style = Paint.Style.FILL
	}
	private val trackRect = RectF()
	private val outlineRect = RectF()

	private var theme: ThemePalette? = null
	private var progress = if (isChecked) 1f else 0f
	private var animator: ValueAnimator? = null

	init {
		background = null
		buttonDrawable = null
		stateListAnimator = null
		elevation = 0f
		isAllCaps = false
		gravity = Gravity.CENTER_VERTICAL or Gravity.START
		setTextSize(TypedValue.COMPLEX_UNIT_SP, 16f)
		minimumHeight = dp(48f)
		// Reserve the right-hand side for the switch itself; the text keeps
		// the normal content width on the left.
		setPadding(
			paddingLeft,
			paddingTop,
			basePaddingRight + trackWidth + endGap,
			paddingBottom,
		)
		isClickable = true
		isFocusable = true
	}

	fun applyPalette(palette: ThemePalette) {
		theme = palette
		setTextColor(palette.text)
		invalidate()
	}

	override fun getAccessibilityClassName(): CharSequence = "android.widget.Switch"

	override fun setChecked(checked: Boolean) {
		val changed = isChecked != checked
		super.setChecked(checked)
		if (!changed) return

		val target = if (checked) 1f else 0f
		if (!isLaidOut) {
			animator?.cancel()
			animator = null
			progress = target
			invalidate()
		} else {
			animateTo(target)
		}
	}

	override fun onAttachedToWindow() {
		super.onAttachedToWindow()
		progress = if (isChecked) 1f else 0f
		invalidate()
	}

	override fun onDetachedFromWindow() {
		animator?.cancel()
		animator = null
		super.onDetachedFromWindow()
	}

	override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
		super.onMeasure(widthMeasureSpec, heightMeasureSpec)
		val desiredHeight = max(measuredHeight, trackHeight + paddingTop + paddingBottom)
		setMeasuredDimension(measuredWidth, desiredHeight)
	}

	override fun onDraw(canvas: Canvas) {
		super.onDraw(canvas)
		val palette = theme ?: return

		val right = width - basePaddingRight.toFloat()
		val left = right - trackWidth
		val top = (height - trackHeight) / 2f
		val bottom = top + trackHeight
		val radius = trackHeight / 2f
		val eased = progress.coerceIn(0f, 1f)
		trackRect.set(left, top, right, bottom)

		// The fill fades in as the switch turns on; the outline fades from the
		// neutral outline colour to the accent at the same rate.
		fillPaint.color = palette.primary
		fillPaint.alpha = (eased * 255f).roundToInt()
		canvas.drawRoundRect(trackRect, radius, radius, fillPaint)

		val inset = strokeWidth / 2f
		outlineRect.set(left + inset, top + inset, right - inset, bottom - inset)
		outlinePaint.color = ThemeColor.blend(palette.outline, palette.primary, eased)
		val ringRadius = (radius - inset).coerceAtLeast(0f)
		canvas.drawRoundRect(outlineRect, ringRadius, ringRadius, outlinePaint)

		val thumbRadius = (trackHeight - 2f * thumbInset) / 2f
		val startX = left + thumbInset + thumbRadius
		val endX = right - thumbInset - thumbRadius
		val centerX = startX + (endX - startX) * eased
		val centerY = top + trackHeight / 2f
		thumbPaint.color = ThemeColor.blend(palette.outline, palette.background, eased)
		canvas.drawCircle(centerX, centerY, thumbRadius, thumbPaint)
	}

	private fun animateTo(target: Float) {
		animator?.cancel()
		val animation = ValueAnimator.ofFloat(progress, target).apply {
			duration = 200L
			interpolator = AccelerateDecelerateInterpolator()
			addUpdateListener {
				progress = it.animatedValue as Float
				invalidate()
			}
		}
		animator = animation
		animation.start()
	}

	private fun dp(value: Float): Int = (value * density).roundToInt().coerceAtLeast(1)
}
