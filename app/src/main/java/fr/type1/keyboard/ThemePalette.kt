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
	val stripKey: Int,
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
	private data class Seeds(val primary: Int, val secondary: Int)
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
			)
			mode == ThemeMode.MATERIAL_YOU && Build.VERSION.SDK_INT >= 31 -> {
				systemSeeds(context)
			}
			else -> Seeds(
				Prefs.themePrimary(context),
				Prefs.themeAccent(context),
			)
		}
		return build(seeds, dark)
	}

	private fun systemSeeds(context: Context): Seeds {
		val primary = systemColor(context, android.R.color.system_accent1_500)
			?: Prefs.DEFAULT_THEME_PRIMARY
		val secondary = systemColor(context, android.R.color.system_accent3_500)
			?: Prefs.DEFAULT_THEME_ACCENT
		return Seeds(primary, secondary)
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

				val primaryAttrs = theme.obtainStyledAttributes(
					intArrayOf(
						android.R.attr.colorPrimary,
						android.R.attr.colorAccent,
					),
				)
				val primary = primaryAttrs.getColor(0, 0)
				val accent = primaryAttrs.getColor(1, 0)
				primaryAttrs.recycle()

				var secondary = if (usable(accent)) accent else 0
				val extraAttrs = if (Build.VERSION.SDK_INT >= 26) {
					intArrayOf(
						android.R.attr.colorSecondary,
						android.R.attr.colorPrimaryDark,
					)
				} else {
					intArrayOf(android.R.attr.colorPrimaryDark)
				}
				val extra = theme.obtainStyledAttributes(extraAttrs)
				for (index in extraAttrs.indices) {
					if (usable(secondary)) break
					val candidate = extra.getColor(index, 0)
					if (usable(candidate)) secondary = candidate
				}
				extra.recycle()

				// Prefer colorPrimary, but fall back to the accent family when an
				// app leaves it unset. Grey is a valid intent and is kept as-is.
				val chosen = when {
					usable(primary) -> primary
					usable(accent) -> accent
					usable(secondary) -> secondary
					else -> 0
				}
				if (usable(chosen)) {
					HostSeeds(
						chosen,
						if (usable(secondary) && secondary != chosen) secondary else null,
					)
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
		val tone = ThemeColor.of(primary)
		if (tone.c < GREY_CHROMA) return primary
		val hue = (tone.h + 50f) % 360f
		val chroma = tone.c.coerceIn(0.08f, 0.14f)
		return ThemeColor.toColor(0.60f, chroma, hue)
	}

	private fun build(seeds: Seeds, isDark: Boolean): ThemePalette {
		val primary = seedTone(seeds.primary, isDark)
		val secondary = seedTone(seeds.secondary, isDark)
		val text = if (isDark) ThemeColor.WHITE else ThemeColor.BLACK

		// The settings window stays close to black/white; only the keyboard is
		// boldly tinted.
		val background = ThemeColor.toColor(
			if (isDark) DARK_SETTINGS_BG else LIGHT_SETTINGS_BG,
			minOf(0.004f, primary.c * 0.05f),
			primary.h,
		)

		// The letter key sits on the label-contrast edge: the brightest tone
		// white text still reads on in dark mode, the darkest tone black text
		// still reads on in light mode. `direction` steps the pressed and
		// secondary surfaces away from that edge toward the background. The
		// utility and strip tiers are handled separately below because light
		// mode deliberately takes them past the background.
		val direction = if (isDark) -1f else 1f
		val keyEdge = edgeLightness(primary.h, primary.c, isDark)

		val key = ThemeColor.toColor(keyEdge, primary.c, primary.h)
		val keyPressed = ThemeColor.toColor(
			(keyEdge + direction * 0.06f).coerceIn(0f, 1f),
			primary.c,
			primary.h,
		)

		val utilityChroma = (primary.c * 1.04f).coerceAtMost(
			if (isDark) DARK_MAX_CHROMA else LIGHT_MAX_CHROMA,
		)
		// Dark mode keeps the utility and strip tiers below the key surface,
		// toward the dark background. Light mode intentionally crosses above
		// the keyboard background instead, so the spacebar and suggestion bar
		// read as lighter panels rather than a mirrored darker one.
		val utilityOffset = if (isDark) DARK_UTILITY_OFFSET else LIGHT_UTILITY_OFFSET
		val utility = ThemeColor.toColor(
			tierLightness(keyEdge, utilityOffset, primary.h, utilityChroma, isDark),
			utilityChroma,
			primary.h,
		)

		val stripChroma = primary.c * 0.80f
		val stripOffset = if (isDark) DARK_STRIP_OFFSET else LIGHT_STRIP_OFFSET
		val suggestionStrip = ThemeColor.toColor(
			tierLightness(keyEdge, stripOffset, primary.h, stripChroma, isDark),
			stripChroma,
			primary.h,
		)

		val surfaceChroma = primary.c * 0.70f
		val surface = ThemeColor.toColor(
			tierLightness(keyEdge, direction * 0.10f, primary.h, surfaceChroma, isDark),
			surfaceChroma,
			primary.h,
		)

		val keyboardBackground = if (isDark) {
			ThemeColor.toColor(
				minOf(0.32f, keyEdge - 0.18f).coerceAtLeast(0.23f),
				primary.c * 0.35f,
				primary.h,
			)
		} else {
			ThemeColor.toColor(
				maxOf(0.68f, keyEdge + 0.18f).coerceAtMost(0.77f),
				primary.c * 0.35f,
				primary.h,
			)
		}
		val surfaceVariant = if (isDark) {
			ThemeColor.toColor(0.24f, primary.c * 0.20f, primary.h)
		} else {
			ThemeColor.toColor(0.91f, primary.c * 0.20f, primary.h)
		}

		// Bright accents for controls, dots and selection indicators. They are
		// not used as text-bearing key fills; pressed keys use keyPressed.
		val primaryAccent = ThemeColor.toColor(
			if (isDark) DARK_ACCENT_L else LIGHT_ACCENT_L,
			primary.c,
			primary.h,
		)
		val secondaryAccent = ThemeColor.toColor(
			if (isDark) DARK_ACCENT_L else LIGHT_ACCENT_L,
			secondary.c,
			secondary.h,
		)

		// Enter is the one key whose text follows the inverse of the mode.
		val enterChroma = secondary.c.coerceAtMost(
			if (isDark) DARK_ENTER_MAX_CHROMA else LIGHT_ENTER_MAX_CHROMA,
		)
		val enter = if (isDark) {
			fitText(
				ThemeColor.toColor(DARK_ENTER_L, enterChroma, secondary.h),
				ThemeColor.BLACK,
				TEXT_CONTRAST,
			)
		} else {
			fitText(
				ThemeColor.toColor(LIGHT_ENTER_L, enterChroma, secondary.h),
				ThemeColor.WHITE,
				TEXT_CONTRAST,
			)
		}

		val muted = mutedOn(background, text)
		val keyboardMuted = mutedOn(key, text)
		val outline = ThemeColor.toColor(
			if (isDark) 0.66f else 0.62f,
			primary.c * 0.15f,
			primary.h,
		)
		val settingsIconStroke = ThemeColor.toColor(
			if (isDark) 0.72f else 0.50f,
			secondary.c * 0.80f,
			secondary.h,
		)

		return ThemePalette(
			isDark = isDark,
			background = background,
			keyboardBackground = keyboardBackground,
			surface = surface,
			surfaceVariant = surfaceVariant,
			primary = primaryAccent,
			onPrimary = ThemeColor.bestTextOn(primaryAccent),
			secondary = secondaryAccent,
			onSecondary = ThemeColor.bestTextOn(secondaryAccent),
			key = key,
			keyPressed = keyPressed,
			stripKey = if (isDark) key else utility,
			utility = utility,
			utilityPressed = enter,
			onUtility = text,
			onUtilityPressed = if (isDark) ThemeColor.BLACK else ThemeColor.WHITE,
			suggestionStrip = suggestionStrip,
			text = text,
			muted = muted,
			keyboardText = text,
			keyboardMuted = keyboardMuted,
			outline = outline,
			divider = withAlpha(text, 0.12f),
			settingsIconBackground = withAlpha(primaryAccent, if (isDark) 0.22f else 0.10f),
			settingsIconStroke = settingsIconStroke,
			chevron = muted,
		)
	}

	private fun seedTone(color: Int, isDark: Boolean): SeedTone {
		val tone = ThemeColor.of(color)
		if (tone.c < GREY_CHROMA) {
			// The caller explicitly wants grey (or the host has no real colour):
			// keep it neutral instead of inventing a hue.
			return SeedTone(tone.h, 0f)
		}
		val minimum = if (isDark) DARK_MIN_CHROMA else LIGHT_MIN_CHROMA
		val maximum = if (isDark) DARK_MAX_CHROMA else LIGHT_MAX_CHROMA
		return SeedTone(tone.h, tone.c.coerceIn(minimum, maximum))
	}

	/**
	 * The label-contrast edge: the brightest tone white text still reads on,
	 * or the darkest tone black text still reads on.
	 */
	private fun edgeLightness(h: Float, c: Float, isDark: Boolean): Float {
		return if (isDark) {
			ThemeColor.maxLightnessForContrast(h, c, TEXT_CONTRAST)
		} else {
			ThemeColor.minLightnessForContrast(h, c, TEXT_CONTRAST)
		}
	}

	/**
	 * One step from the key edge toward the background. The step never crosses
	 * [chroma]'s own contrast edge, which can be tighter than the key's.
	 */
	private fun tierLightness(
		keyEdge: Float,
		offset: Float,
		h: Float,
		c: Float,
		isDark: Boolean,
	): Float {
		val own = edgeLightness(h, c, isDark)
		return if (isDark) minOf(keyEdge + offset, own) else maxOf(keyEdge + offset, own)
	}

	/** Blend the fixed label colour toward the surface only as far as 3:1 allows. */
	private fun mutedOn(surface: Int, text: Int): Int {
		var weight = 0.72f
		while (weight < 1f) {
			val candidate = ThemeColor.blend(surface, text, weight)
			if (ThemeColor.contrast(candidate, surface) >= MUTED_CONTRAST) {
				return candidate
			}
			weight += 0.02f
		}
		return text
	}

	/**
	 * Move [color]'s lightness until [text] clears [minimum]. Used for Enter,
	 * whose text is deliberately the inverse of the mode.
	 */
	private fun fitText(color: Int, text: Int, minimum: Float): Int {
		if (ThemeColor.contrast(color, text) >= minimum) return color
		val tone = ThemeColor.of(color)
		val direction = if (text == ThemeColor.WHITE) -1f else 1f
		var lightness = tone.l
		repeat(100) {
			lightness = (lightness + direction * 0.01f).coerceIn(0f, 1f)
			val candidate = ThemeColor.toColor(lightness, tone.c, tone.h)
			if (ThemeColor.contrast(candidate, text) >= minimum) return candidate
		}
		return text
	}

	private data class SeedTone(val h: Float, val c: Float)

	private fun withAlpha(color: Int, alpha: Float): Int {
		return Color.argb(
			(alpha.coerceIn(0f, 1f) * 255f).toInt(),
			Color.red(color),
			Color.green(color),
			Color.blue(color),
		)
	}

	private const val GREY_CHROMA = 0.02f
	private const val DARK_MIN_CHROMA = 0.075f
	private const val DARK_MAX_CHROMA = 0.14f
	private const val LIGHT_MIN_CHROMA = 0.045f
	private const val LIGHT_MAX_CHROMA = 0.13f
	private const val DARK_ENTER_MAX_CHROMA = 0.16f
	private const val LIGHT_ENTER_MAX_CHROMA = 0.13f
	private const val DARK_UTILITY_OFFSET = -0.03f
	private const val DARK_STRIP_OFFSET = -0.15f
	private const val LIGHT_UTILITY_OFFSET = 0.27f
	private const val LIGHT_STRIP_OFFSET = 0.35f
	private const val TEXT_CONTRAST = 4.55f
	private const val MUTED_CONTRAST = 3.0f
	private const val DARK_SETTINGS_BG = 0.18f
	private const val LIGHT_SETTINGS_BG = 0.98f
	private const val DARK_ACCENT_L = 0.80f
	private const val LIGHT_ACCENT_L = 0.50f
	private const val DARK_ENTER_L = 0.80f
	private const val LIGHT_ENTER_L = 0.30f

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
			is Type1Switch -> view.applyPalette(palette)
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
