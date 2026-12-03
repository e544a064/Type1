package fr.type1.keyboard

import android.annotation.SuppressLint
import android.app.Activity
import android.content.Context
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsetsController
import android.widget.Button
import android.widget.EditText
import android.widget.ImageView
import android.widget.RadioButton
import android.widget.SeekBar
import android.widget.Switch
import android.widget.TextView
import java.util.concurrent.ConcurrentHashMap

/** All colours used by the keyboard and the settings screens. */
data class ThemePalette(
	val isDark: Boolean,
	val background: Int,
	val keyboardBackground: Int,
	val surface: Int,
	val surfaceVariant: Int,
	val primary: Int,
	val onPrimary: Int,
	val secondary: Int,
	val onSecondary: Int,
	val key: Int,
	val keyPressed: Int,
	val utility: Int,
	val utilityPressed: Int,
	val onUtility: Int,
	val onUtilityPressed: Int,
	val suggestionStrip: Int,
	val text: Int,
	val muted: Int,
	val keyboardText: Int,
	val keyboardMuted: Int,
	val outline: Int,
	val divider: Int,
	val settingsIconBackground: Int,
	val settingsIconStroke: Int,
	val chevron: Int,
) {
	val statusBar: Int get() = background
}

/**
 * Builds a length-independent palette from two seeds and the system light/dark
 * direction. Material You supplies the seeds from the system wallpaper on
 * API 31+; host-app mode supplies them from the foreground app when possible.
 */
object ThemeManager {
	private data class Seeds(val primary: Int, val secondary: Int, val neutral: Int)
	private data class HostSeeds(val primary: Int, val secondary: Int?)

	private val hostHits = ConcurrentHashMap<String, HostSeeds>()
	private val hostMisses = ConcurrentHashMap.newKeySet<String>()

	fun isDark(context: Context): Boolean {
		return when (Prefs.appearanceMode(context)) {
			AppearanceMode.LIGHT -> false
			AppearanceMode.DARK -> true
			AppearanceMode.SYSTEM -> {
				val mode = (
					context.resources.configuration.uiMode
					and Configuration.UI_MODE_NIGHT_MASK
				)
				mode == Configuration.UI_MODE_NIGHT_YES
			}
		}
	}

	/** Platform theme for settings activities, including forced light/dark. */
	fun activityTheme(context: Context): Int {
		return when (Prefs.appearanceMode(context)) {
			AppearanceMode.LIGHT -> R.style.Theme_Type1_Light
			AppearanceMode.DARK -> R.style.Theme_Type1_Dark
			AppearanceMode.SYSTEM -> R.style.Theme_Type1
		}
	}

	fun palette(context: Context, hostPackage: String? = null): ThemePalette {
		val dark = isDark(context)
		val mode = Prefs.themeMode(context)
		val followHost = Prefs.followHostApp(context)
		val host = if (followHost && !hostPackage.isNullOrEmpty()) {
			hostSeeds(context, hostPackage)
		} else {
			null
		}
		val seeds = when {
			host != null -> Seeds(
				host.primary,
				host.secondary ?: deriveAccent(host.primary),
				host.primary,
			)
			mode == ThemeMode.MATERIAL_YOU && Build.VERSION.SDK_INT >= 31 -> {
				systemSeeds(context)
			}
			else -> Seeds(
				Prefs.themePrimary(context),
				Prefs.themeAccent(context),
				Prefs.themePrimary(context),
			)
		}
		return build(seeds, dark)
	}

	private fun systemSeeds(context: Context): Seeds {
		val primary = systemColor(context, android.R.color.system_accent1_500)
			?: Prefs.DEFAULT_THEME_PRIMARY
		val secondary = systemColor(context, android.R.color.system_accent3_500)
			?: Prefs.DEFAULT_THEME_ACCENT
		val neutral = systemColor(context, android.R.color.system_neutral1_500)
			?: primary
		return Seeds(primary, secondary, neutral)
	}

	private fun systemColor(context: Context, id: Int): Int? {
		return try {
			context.getColor(id)
		} catch (_: Exception) {
			null
		}
	}

	/**
	 * Best-effort lookup of the foreground app's platform theme colours.
	 * No icon extraction: if the theme does not expose a usable colour, the
	 * caller falls back to Material You or the static pair.
	 */
	@SuppressLint("ResourceType")
	private fun hostSeeds(context: Context, packageName: String): HostSeeds? {
		hostHits[packageName]?.let { return it }
		if (hostMisses.contains(packageName)) return null
		val resolved = try {
			val manager = context.packageManager
			val info = manager.getApplicationInfo(packageName, 0)
			if (info.theme == 0) {
				null
			} else {
				val resources = manager.getResourcesForApplication(info)
				val theme = resources.newTheme()
				theme.applyStyle(info.theme, true)
				val attrs = theme.obtainStyledAttributes(
					intArrayOf(
						android.R.attr.colorPrimary,
						android.R.attr.colorAccent,
					),
				)
				val primary = attrs.getColor(0, 0)
				val accent = attrs.getColor(1, 0)
				attrs.recycle()
				if (usable(primary)) {
					HostSeeds(primary, if (usable(accent) && accent != primary) accent else null)
				} else {
					null
				}
			}
		} catch (_: PackageManager.NameNotFoundException) {
			null
		} catch (_: Exception) {
			null
		}
		if (resolved == null) {
			hostMisses.add(packageName)
		} else {
			hostHits[packageName] = resolved
		}
		return resolved
	}

	private fun usable(color: Int): Boolean {
		return Color.alpha(color) > 0 && color != Color.TRANSPARENT
	}

	private fun deriveAccent(primary: Int): Int {
		val hsv = FloatArray(3)
		Color.colorToHSV(primary, hsv)
		hsv[0] = (hsv[0] + 55f) % 360f
		hsv[1] = hsv[1].coerceAtLeast(0.55f)
		hsv[2] = hsv[2].coerceAtLeast(0.75f)
		return Color.HSVToColor(hsv)
	}

	private fun build(seeds: Seeds, isDark: Boolean): ThemePalette {
		val primary = Ramp(seeds.primary)
		val secondary = Ramp(seeds.secondary)
		val neutral = Ramp(seeds.neutral).neutral()
		val surfaceChroma = when {
			primary.saturation <= 0.03f -> 0f
			isDark -> (primary.saturation * 1.02f).coerceIn(0.55f, 0.82f)
			else -> (primary.saturation * 0.35f).coerceIn(0.10f, 0.25f)
		}
		val utilityChroma = when {
			secondary.saturation <= 0.03f -> 0f
			isDark -> (secondary.saturation * 0.90f).coerceIn(0.40f, 0.75f)
			else -> (secondary.saturation * 0.30f).coerceIn(0.08f, 0.20f)
		}

		// The keyboard is boldly tinted and softened; the settings app keeps a
		// near-black (or near-white) window behind it.
		val background = neutral.tone(if (isDark) 8 else 98)
		val keyboardBackground = pastel(
			primary.tone(if (isDark) 57.6f else 97f, surfaceChroma),
			isDark,
			0f,
		)
		val surface = pastel(
			primary.tone(if (isDark) 61f else 99f, surfaceChroma * 0.92f),
			isDark,
			if (isDark) 0.03f else 0.02f,
		)
		val surfaceVariant = neutral.tone(if (isDark) 14 else 93)
		val key = pastel(
			primary.tone(if (isDark) 66f else 90f, surfaceChroma * 0.96f),
			isDark,
			if (isDark) 0.06f else -0.04f,
		)
		val utility = pastel(
			primary.tone(if (isDark) 74f else 86f, surfaceChroma * 0.80f),
			isDark,
			if (isDark) 0.10f else -0.06f,
		)
		val suggestionStrip = pastel(
			primary.tone(if (isDark) 60f else 94f, surfaceChroma * 0.94f),
			isDark,
			if (isDark) 0.02f else -0.02f,
		)
		val onBackground = contrast(background)
		val text = if (onBackground == Color.WHITE) {
			neutral.tone(97)
		} else {
			neutral.tone(10)
		}
		val muted = if (onBackground == Color.WHITE) {
			neutral.tone(80)
		} else {
			neutral.tone(36)
		}
		val outline = neutral.tone(if (isDark) 70 else 62)
		val keyboardText = contrast(key)
		val keyboardMuted = if (keyboardText == Color.WHITE) {
			neutral.tone(80)
		} else {
			neutral.tone(36)
		}
		val primaryTone = primary.tone(if (isDark) 82 else 40)
		val secondaryTone = secondary.tone(if (isDark) 82 else 40)
		val keyPressed = primary.tone(if (isDark) 82 else 40)
		val utilityPressed = ensureContrast(
			secondary.tone(if (isDark) 78 else 40, utilityChroma),
			keyboardBackground,
			MIN_ENTER_CONTRAST,
		)
		val onPrimary = contrast(primaryTone)
		val onSecondary = contrast(secondaryTone)
		val onUtility = contrast(utility)
		val onUtilityPressed = contrast(utilityPressed)
		return ThemePalette(
			isDark = isDark,
			background = background,
			keyboardBackground = keyboardBackground,
			surface = surface,
			surfaceVariant = surfaceVariant,
			primary = primaryTone,
			onPrimary = onPrimary,
			secondary = secondaryTone,
			onSecondary = onSecondary,
			key = key,
			keyPressed = keyPressed,
			utility = utility,
			utilityPressed = utilityPressed,
			onUtility = onUtility,
			onUtilityPressed = onUtilityPressed,
			suggestionStrip = suggestionStrip,
			text = text,
			muted = muted,
			keyboardText = keyboardText,
			keyboardMuted = keyboardMuted,
			outline = outline,
			divider = withAlpha(text, 0.12f),
			settingsIconBackground = withAlpha(primaryTone, if (isDark) 0.22f else 0.10f),
			settingsIconStroke = secondary.tone(if (isDark) 70 else 50),
			chevron = muted,
		)
	}

	private fun withAlpha(color: Int, alpha: Float): Int {
		return Color.argb(
			(alpha.coerceIn(0f, 1f) * 255f).toInt(),
			Color.red(color),
			Color.green(color),
			Color.blue(color),
		)
	}

	/**
	 * A hue-preserving pastel transform. Cool hues keep a lower lightness in
	 * dark mode; warm hues get a controlled lift so they still read as orange
	 * or gold rather than brown.
	 */
	private fun pastel(color: Int, isDark: Boolean, lift: Float): Int {
		val hsv = FloatArray(3).also { Color.colorToHSV(color, it) }
		val hue = hsv[0]
		val red = Color.red(color) / 255f
		val green = Color.green(color) / 255f
		val blue = Color.blue(color) / 255f
		val maximum = maxOf(red, green, blue)
		val minimum = minOf(red, green, blue)
		val lightness = (maximum + minimum) / 2f
		val saturation = if (maximum == minimum) {
			0f
		} else {
			(maximum - minimum) / (1f - kotlin.math.abs(2f * lightness - 1f))
		}
		val warm = (1f - kotlin.math.abs(hue - 40f) / 40f).coerceAtLeast(0f)
		val redBoost = (1f - kotlin.math.abs(hue - 5f) / 25f).coerceAtLeast(0f)
		val blueBoost = (1f - kotlin.math.abs(hue - 220f) / 55f).coerceAtLeast(0f)
		val targetLightness = if (isDark) {
			(0.36f + 0.40f * warm + 0.08f * redBoost + 0.05f * blueBoost + lift)
		} else {
			(0.90f + lift + 0.02f * redBoost)
		}
		val targetSaturation = if (isDark) {
			(saturation * 0.9f + 0.12f * warm + 0.04f * redBoost + 0.05f * blueBoost)
			. coerceIn(0.30f, 0.65f)
		} else {
			(saturation * 0.65f + 0.08f * blueBoost).coerceIn(0.20f, 0.48f)
		}
		return hsl(
			hue,
			targetSaturation,
			targetLightness.coerceIn(0.18f, 0.96f),
		)
	}

	private fun hsl(hue: Float, saturation: Float, lightness: Float): Int {
		val chroma = (1f - kotlin.math.abs(2f * lightness - 1f)) * saturation
		val x = chroma * (1f - kotlin.math.abs((hue / 60f) % 2f - 1f))
		val (r, g, b) = when {
			hue < 60f -> Triple(chroma, x, 0f)
			hue < 120f -> Triple(x, chroma, 0f)
			hue < 180f -> Triple(0f, chroma, x)
			hue < 240f -> Triple(0f, x, chroma)
			hue < 300f -> Triple(x, 0f, chroma)
			else -> Triple(chroma, 0f, x)
		}
		val m = lightness - chroma / 2f
		return Color.rgb(
			((r + m) * 255f).toInt().coerceIn(0, 255),
			((g + m) * 255f).toInt().coerceIn(0, 255),
			((b + m) * 255f).toInt().coerceIn(0, 255),
		)
	}

	private const val MIN_ENTER_CONTRAST = 3.0f

	private fun contrast(color: Int): Int {
		return if (luminance(color) > 0.179f) Color.BLACK else Color.WHITE
	}

	private fun luminance(color: Int): Float {
		return (
			0.2126f * linear(Color.red(color) / 255f)
			+ 0.7152f * linear(Color.green(color) / 255f)
			+ 0.0722f * linear(Color.blue(color) / 255f)
		)
	}

	private fun contrastRatio(a: Int, b: Int): Float {
		val first = luminance(a)
		val second = luminance(b)
		val lighter = maxOf(first, second)
		val darker = minOf(first, second)
		return (lighter + 0.05f) / (darker + 0.05f)
	}

	/** Keep the Enter key's hue, but move its value until it is visible. */
	private fun ensureContrast(color: Int, background: Int, minimum: Float): Int {
		if (contrastRatio(color, background) >= minimum) return color
		val hsv = FloatArray(3).also { Color.colorToHSV(color, it) }
		var best = color
		var bestDelta = Float.MAX_VALUE
		for (step in 0..100) {
			val value = step / 100f
			val candidate = Color.HSVToColor(floatArrayOf(hsv[0], hsv[1], value))
			if (contrastRatio(candidate, background) < minimum) continue
			val delta = kotlin.math.abs(value - hsv[2])
			if (delta < bestDelta) {
				best = candidate
				bestDelta = delta
			}
		}
		if (bestDelta < Float.MAX_VALUE) return best
		return if (
			contrastRatio(Color.BLACK, background)
			>= contrastRatio(Color.WHITE, background)
		) {
			Color.BLACK
		} else {
			Color.WHITE
		}
	}

	private fun linear(channel: Float): Float {
		return if (channel <= 0.04045f) {
			channel / 12.92f
		} else {
			Math.pow(((channel + 0.055f) / 1.055f).toDouble(), 2.4).toFloat()
		}
	}

	private class Ramp(seed: Int) {
		private val hsv = FloatArray(3).also { Color.colorToHSV(seed, it) }

		val saturation: Float get() = hsv[1]

		fun tone(lightness: Int, saturation: Float = hsv[1]): Int {
			return tone(lightness.toFloat(), saturation)
		}

		fun tone(lightness: Float, saturation: Float = hsv[1]): Int {
			return Color.HSVToColor(
				floatArrayOf(
					hsv[0],
					saturation.coerceIn(0f, 1f),
					(lightness.coerceIn(0f, 100f)) / 100f,
				),
			)
		}

		fun neutral(): Ramp {
			return Ramp(Color.HSVToColor(floatArrayOf(hsv[0], hsv[1].coerceAtMost(0.06f), 0.5f)))
		}
	}

	/** Apply the settings palette to an activity's window and view tree. */
	fun applyToActivity(activity: Activity) {
		val palette = palette(activity, null)
		activity.window.setBackgroundDrawable(ColorDrawable(palette.background))
		activity.window.statusBarColor = palette.statusBar
		activity.window.navigationBarColor = palette.background
		if (Build.VERSION.SDK_INT >= 30) {
			val controller = activity.window.insetsController
			if (controller != null) {
				val mask = (
					WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
					or WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
				)
				controller.setSystemBarsAppearance(if (palette.isDark) 0 else mask, mask)
			}
		} else {
			@Suppress("DEPRECATION")
			var flags = activity.window.decorView.systemUiVisibility
			if (Build.VERSION.SDK_INT >= 23) {
				@Suppress("DEPRECATION")
				flags = if (palette.isDark) {
					flags and View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR.inv()
				} else {
					flags or View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR
				}
			}
			if (Build.VERSION.SDK_INT >= 26) {
				@Suppress("DEPRECATION")
				flags = if (palette.isDark) {
					flags and View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR.inv()
				} else {
					flags or View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
				}
			}
			@Suppress("DEPRECATION")
			activity.window.decorView.systemUiVisibility = flags
		}
		tint(activity.window.decorView, palette)
	}

	private fun tint(view: View, palette: ThemePalette) {
		when (view) {
			is EditText -> {
				view.setTextColor(palette.text)
				view.setHintTextColor(palette.muted)
				view.background = rounded(
					palette.surfaceVariant,
					8f * view.resources.displayMetrics.density,
				)
			}
			is RadioButton -> {
				view.setTextColor(palette.text)
				view.buttonTintList = ColorStateList.valueOf(palette.primary)
			}
			is Switch -> {
				view.setTextColor(palette.text)
				view.thumbTintList = ColorStateList.valueOf(palette.primary)
				view.trackTintList = ColorStateList.valueOf(palette.surfaceVariant)
			}
			is Button -> {
				view.backgroundTintList = ColorStateList.valueOf(palette.primary)
				view.setTextColor(palette.onPrimary)
			}
			is TextView -> {
				view.setTextColor(
					when {
						view.id in accentIds || view.tag == "accent" -> palette.primary
						view.id == R.id.settingsSubtitle -> palette.muted
						view.id == R.id.rowSummary -> palette.muted
						view.id == R.id.profileSubtitle -> palette.muted
						view.id == R.id.profileEmpty -> palette.muted
						view.textSize / view.resources.displayMetrics.scaledDensity <= 14.5f -> palette.muted
						else -> palette.text
					},
				)
			}
			is SeekBar -> {
				view.progressTintList = ColorStateList.valueOf(palette.primary)
				view.thumbTintList = ColorStateList.valueOf(palette.primary)
			}
			is ImageView -> {
				when (view.id) {
					R.id.rowIcon -> {
						view.imageTintList = ColorStateList.valueOf(palette.primary)
						(view.parent as? View)?.backgroundTintList =
							ColorStateList.valueOf(palette.settingsIconBackground)
					}
					R.id.rowChevron -> view.imageTintList = ColorStateList.valueOf(palette.chevron)
					else -> Unit
				}
			}
			else -> Unit
		}
		if (view.id == R.id.settingsHeaderDivider) {
			view.setBackgroundColor(palette.divider)
		}
		if (view is ViewGroup) {
			for (index in 0 until view.childCount) {
				tint(view.getChildAt(index), palette)
			}
		}
	}

	private val accentIds = setOf(
		R.id.licenseLexique,
		R.id.licenseWordfreq,
		R.id.licenseKoreanConjugations,
		R.id.licenseType1,
	)

	private fun rounded(color: Int, radiusDp: Float): GradientDrawable {
		return GradientDrawable().apply {
			setColor(color)
			cornerRadius = radiusDp
		}
	}
}
