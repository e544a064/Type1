package fr.type1.keyboard

import android.graphics.Color
import kotlin.math.atan2
import kotlin.math.cbrt
import kotlin.math.cos
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.math.sqrt

/** A colour in OKLCH: perceptual lightness, chroma, and hue angle. */
internal data class Oklch(val l: Float, val c: Float, val h: Float)

/**
 * Small OKLCH colour engine for the keyboard palette.
 *
 * OKLCH lets the theme keep a seed's hue, clamp its chroma without the
 * hue-specific hacks HSV needs, and search for the brightest tone that still
 * meets a contrast target.
 */
internal object ThemeColor {
	const val WHITE = 0xFFFFFFFF.toInt()
	const val BLACK = 0xFF000000.toInt()

	fun of(color: Int): Oklch {
		val red = linear(Color.red(color) / 255f)
		val green = linear(Color.green(color) / 255f)
		val blue = linear(Color.blue(color) / 255f)

		val l = 0.4122214708f * red + 0.5363325363f * green + 0.0514459929f * blue
		val m = 0.2119034982f * red + 0.6806995451f * green + 0.1073969566f * blue
		val s = 0.0883024619f * red + 0.2817188376f * green + 0.6299787005f * blue

		val lRoot = cbrt(l.toDouble()).toFloat()
		val mRoot = cbrt(m.toDouble()).toFloat()
		val sRoot = cbrt(s.toDouble()).toFloat()

		val lightness = 0.2104542553f * lRoot + 0.7936177850f * mRoot - 0.0040720468f * sRoot
		val a = 1.9779984951f * lRoot - 2.4285922050f * mRoot + 0.4505937099f * sRoot
		val b = 0.0259040371f * lRoot + 0.7827717662f * mRoot - 0.8086757660f * sRoot

		val hue = (
			Math.toDegrees(atan2(b, a).toDouble()).toFloat() + 360f
		) % 360f
		return Oklch(
			lightness.coerceIn(0f, 1f),
			sqrt(a * a + b * b),
			hue,
		)
	}

	/** Convert OKLCH to sRGB, reducing chroma only when the hue is out of gamut. */
	fun toColor(l: Float, c: Float, h: Float): Int {
		val lightness = l.coerceIn(0f, 1f)
		val chroma = c.coerceAtLeast(0f)
		if (inGamut(linearRgb(lightness, chroma, h))) {
			return encode(linearRgb(lightness, chroma, h))
		}

		var low = 0f
		var high = chroma
		repeat(24) {
			val middle = (low + high) / 2f
			if (inGamut(linearRgb(lightness, middle, h))) {
				low = middle
			} else {
				high = middle
			}
		}
		return encode(linearRgb(lightness, low, h))
	}

	fun luminance(color: Int): Float {
		return (
			0.2126f * linear(Color.red(color) / 255f)
			+ 0.7152f * linear(Color.green(color) / 255f)
			+ 0.0722f * linear(Color.blue(color) / 255f)
		)
	}

	fun contrast(a: Int, b: Int): Float {
		val first = luminance(a)
		val second = luminance(b)
		return (maxOf(first, second) + 0.05f) / (minOf(first, second) + 0.05f)
	}

	fun bestTextOn(color: Int): Int {
		return if (contrast(color, WHITE) >= contrast(color, BLACK)) WHITE else BLACK
	}

	/**
	 * Highest lightness whose contrast with [text] is still at least [ratio].
	 * [text] must be white: contrast then decreases monotonically as L rises.
	 */
	fun maxLightnessForContrast(h: Float, c: Float, ratio: Float): Float {
		var low = 0f
		var high = 1f
		repeat(28) {
			val middle = (low + high) / 2f
			if (contrast(toColor(middle, c, h), WHITE) >= ratio) {
				low = middle
			} else {
				high = middle
			}
		}
		return low
	}

	/**
	 * Lowest lightness whose contrast with [text] is still at least [ratio].
	 * [text] must be black: contrast then increases monotonically as L rises.
	 */
	fun minLightnessForContrast(h: Float, c: Float, ratio: Float): Float {
		var low = 0f
		var high = 1f
		repeat(28) {
			val middle = (low + high) / 2f
			if (contrast(toColor(middle, c, h), BLACK) >= ratio) {
				high = middle
			} else {
				low = middle
			}
		}
		return high
	}

	fun blend(from: Int, to: Int, toWeight: Float): Int {
		val weight = toWeight.coerceIn(0f, 1f)
		return Color.rgb(
			(Color.red(from) * (1f - weight) + Color.red(to) * weight).roundToInt(),
			(Color.green(from) * (1f - weight) + Color.green(to) * weight).roundToInt(),
			(Color.blue(from) * (1f - weight) + Color.blue(to) * weight).roundToInt(),
		)
	}

	private data class LinearRgb(val r: Float, val g: Float, val b: Float)

	private fun linearRgb(l: Float, c: Float, h: Float): LinearRgb {
		val radians = Math.toRadians(h.toDouble())
		val a = c * cos(radians).toFloat()
		val b = c * sin(radians).toFloat()

		val lRoot = l + 0.3963377774f * a + 0.2158037573f * b
		val mRoot = l - 0.1055613458f * a - 0.0638541728f * b
		val sRoot = l - 0.0894841775f * a - 1.2914855480f * b

		val l3 = lRoot * lRoot * lRoot
		val m3 = mRoot * mRoot * mRoot
		val s3 = sRoot * sRoot * sRoot

		return LinearRgb(
			+4.0767416621f * l3 - 3.3077115913f * m3 + 0.2309699292f * s3,
			-1.2684380046f * l3 + 2.6097574011f * m3 - 0.3413193965f * s3,
			-0.0041960863f * l3 - 0.7034186147f * m3 + 1.7076147010f * s3,
		)
	}

	private fun inGamut(rgb: LinearRgb): Boolean {
		val epsilon = 1e-4f
		return (
			rgb.r >= -epsilon && rgb.r <= 1f + epsilon
			&& rgb.g >= -epsilon && rgb.g <= 1f + epsilon
			&& rgb.b >= -epsilon && rgb.b <= 1f + epsilon
		)
	}

	private fun encode(rgb: LinearRgb): Int {
		return Color.rgb(
			(encodeChannel(rgb.r) * 255f).roundToInt().coerceIn(0, 255),
			(encodeChannel(rgb.g) * 255f).roundToInt().coerceIn(0, 255),
			(encodeChannel(rgb.b) * 255f).roundToInt().coerceIn(0, 255),
		)
	}

	private fun encodeChannel(channel: Float): Float {
		val value = channel.coerceIn(0f, 1f)
		return if (value <= 0.0031308f) {
			12.92f * value
		} else {
			1.055f * value.pow(1f / 2.4f) - 0.055f
		}
	}

	private fun linear(channel: Float): Float {
		return if (channel <= 0.04045f) {
			channel / 12.92f
		} else {
			((channel + 0.055f) / 1.055f).pow(2.4f)
		}
	}
}
