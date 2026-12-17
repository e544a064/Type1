package fr.type1.keyboard

import android.content.Context
import android.content.SharedPreferences
import fr.type1.keyboard.model.KeyboardProfile
import org.json.JSONArray

/** What a long press on the backspace key does. */
enum class BackspaceHold { None, Repeat, Select }

/** Base colour direction for the keyboard and settings. */
enum class ThemeMode { MATERIAL_YOU, STATIC }

/** Whether surfaces follow the system light/dark setting or an explicit one. */
enum class AppearanceMode { SYSTEM, LIGHT, DARK }

/** Small preference store shared by the IME and the setup screen. */
object Prefs {
	private const val PREFS = "type1"
	private const val SPACE_CURSOR = "space_cursor"
	private const val BACKSPACE_HOLD = "backspace_hold"
	private const val SWIPE_SENSITIVITY = "swipe_sensitivity"
	private const val SUGGESTION_ROW_HEIGHT = "suggestion_row_height"
	private const val LETTER_ROW_HEIGHT = "letter_row_height"
	private const val EXPANDED_LETTER_ROW_HEIGHT = "expanded_letter_row_height"
	private const val UTILITY_ROW_HEIGHT = "utility_row_height"
	private const val AUTOCORRECT_TOGGLE = "autocorrect_toggle"
	private const val PERSONAL_DICTIONARY_WRITES = "personal_dictionary_writes"
	private const val RECENT_EMOJIS = "recent_emojis"
	private const val SPELL_KNOWN_ALTERNATIVES = "spell_known_alternatives"
	const val THEME_MODE = "theme_mode"
	const val THEME_PRIMARY = "theme_primary"
	const val THEME_ACCENT = "theme_accent"
	const val FOLLOW_HOST_APP = "follow_host_app"
	const val APPEARANCE_MODE = "appearance_mode"
	const val PROFILES = "profiles"
	const val ACTIVE_PROFILE = "active_profile"
	const val DEFAULT_THEME_PRIMARY = 0xFF4C6FFF.toInt()
	const val DEFAULT_THEME_ACCENT = 0xFFFFC857.toInt()
	val SUGGESTION_HEIGHT_RANGE = 28..56
	val LETTER_HEIGHT_RANGE = 44..80
	val EXPANDED_LETTER_HEIGHT_RANGE = 36..64
	val UTILITY_HEIGHT_RANGE = 36..72
	const val DEFAULT_SUGGESTION_HEIGHT = 38
	const val DEFAULT_LETTER_HEIGHT = 56
	const val DEFAULT_EXPANDED_LETTER_HEIGHT = 48
	const val DEFAULT_UTILITY_HEIGHT = 48
	private const val MAX_RECENT_EMOJIS = 30

	fun preferences(context: Context): SharedPreferences {
		return context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
	}

	private inline fun edit(context: Context, block: SharedPreferences.Editor.() -> Unit) {
		preferences(context).edit().apply(block).apply()
	}

	/** Drag horizontally on the spacebar to move the caret. Enabled by default. */
	fun spaceCursor(context: Context): Boolean = preferences(context).getBoolean(SPACE_CURSOR, true)

	fun setSpaceCursor(context: Context, enabled: Boolean) {
		edit(context) { putBoolean(SPACE_CURSOR, enabled) }
	}

	/** Offer alternatives for words that are already in the dictionary. */
	fun spellKnownAlternatives(context: Context): Boolean {
		return preferences(context).getBoolean(SPELL_KNOWN_ALTERNATIVES, true)
	}

	fun setSpellKnownAlternatives(context: Context, enabled: Boolean) {
		edit(context) { putBoolean(SPELL_KNOWN_ALTERNATIVES, enabled) }
	}

	/**
	 * Stored state of the expanded-keyboard autocorrect switch. Default on.
	 * Compact mode ignores this state and always behaves as if it were on.
	 */
	fun autocorrectToggle(context: Context): Boolean {
		return preferences(context).getBoolean(AUTOCORRECT_TOGGLE, true)
	}

	fun setAutocorrectToggle(context: Context, enabled: Boolean) {
		edit(context) { putBoolean(AUTOCORRECT_TOGGLE, enabled) }
	}

	/**
	 * Whether the expanded-keyboard add-word button may write to Android's
	 * personal dictionary. Off by default; the Setup page asks for opt-in.
	 */
	fun allowPersonalDictionaryWrites(context: Context): Boolean {
		return preferences(context).getBoolean(PERSONAL_DICTIONARY_WRITES, false)
	}

	fun setAllowPersonalDictionaryWrites(context: Context, enabled: Boolean) {
		edit(context) { putBoolean(PERSONAL_DICTIONARY_WRITES, enabled) }
	}

	/** Long-press behaviour of the backspace key. Selects text by default. */
	fun backspaceHold(context: Context): BackspaceHold {
		val stored = (
			preferences(context)
			. getString(BACKSPACE_HOLD, null)
		)
		return when (stored) {
			BackspaceHold.None.name -> BackspaceHold.None
			BackspaceHold.Repeat.name -> BackspaceHold.Repeat
			else -> BackspaceHold.Select
		}
	}

	fun setBackspaceHold(context: Context, mode: BackspaceHold) {
		edit(context) { putString(BACKSPACE_HOLD, mode.name) }
	}

	/**
	 * Horizontal travel, in dp, needed to advance one caret/selection step.
	 * Lower values make both swipe gestures faster. Default 20 dp.
	 */
	fun swipeSensitivity(context: Context): Int {
		return preferences(context).getInt(SWIPE_SENSITIVITY, 20).coerceIn(8, 40)
	}

	fun setSwipeSensitivity(context: Context, dpPerStep: Int) {
		edit(context) { putInt(SWIPE_SENSITIVITY, dpPerStep.coerceIn(8, 40)) }
	}

	/** Height in dp of the suggestion row. Default 38 dp. */
	fun suggestionRowHeight(context: Context): Int {
		return rowHeight(context, SUGGESTION_ROW_HEIGHT, DEFAULT_SUGGESTION_HEIGHT, SUGGESTION_HEIGHT_RANGE)
	}

	fun setSuggestionRowHeight(context: Context, heightDp: Int) {
		setRowHeight(context, SUGGESTION_ROW_HEIGHT, heightDp, SUGGESTION_HEIGHT_RANGE)
	}

	/** Height in dp of the compact letter row. Default 56 dp. */
	fun letterRowHeight(context: Context): Int {
		return rowHeight(context, LETTER_ROW_HEIGHT, DEFAULT_LETTER_HEIGHT, LETTER_HEIGHT_RANGE)
	}

	fun setLetterRowHeight(context: Context, heightDp: Int) {
		setRowHeight(context, LETTER_ROW_HEIGHT, heightDp, LETTER_HEIGHT_RANGE)
	}

	/** Height in dp of each letter row in the expanded layout. Default 48 dp. */
	fun expandedLetterRowHeight(context: Context): Int {
		return rowHeight(
			context,
			EXPANDED_LETTER_ROW_HEIGHT,
			DEFAULT_EXPANDED_LETTER_HEIGHT,
			EXPANDED_LETTER_HEIGHT_RANGE,
		)
	}

	fun setExpandedLetterRowHeight(context: Context, heightDp: Int) {
		setRowHeight(context, EXPANDED_LETTER_ROW_HEIGHT, heightDp, EXPANDED_LETTER_HEIGHT_RANGE)
	}

	/** Height in dp of the bottom row holding the spacebar. Default 48 dp. */
	fun utilityRowHeight(context: Context): Int {
		return rowHeight(context, UTILITY_ROW_HEIGHT, DEFAULT_UTILITY_HEIGHT, UTILITY_HEIGHT_RANGE)
	}

	fun setUtilityRowHeight(context: Context, heightDp: Int) {
		setRowHeight(context, UTILITY_ROW_HEIGHT, heightDp, UTILITY_HEIGHT_RANGE)
	}

	private fun rowHeight(context: Context, key: String, default: Int, range: IntRange): Int {
		return preferences(context).getInt(key, default).coerceIn(range)
	}

	private fun setRowHeight(context: Context, key: String, heightDp: Int, range: IntRange) {
		edit(context) { putInt(key, heightDp.coerceIn(range)) }
	}

	/** Base colour direction. Material You falls back to static below API 31. */
	fun themeMode(context: Context): ThemeMode {
		return when (preferences(context).getString(THEME_MODE, null)) {
			ThemeMode.STATIC.name -> ThemeMode.STATIC
			else -> ThemeMode.MATERIAL_YOU
		}
	}

	fun setThemeMode(context: Context, mode: ThemeMode) {
		edit(context) { putString(THEME_MODE, mode.name) }
	}

	fun themePrimary(context: Context): Int {
		return preferences(context).getInt(THEME_PRIMARY, DEFAULT_THEME_PRIMARY)
	}

	fun setThemePrimary(context: Context, color: Int) {
		edit(context) { putInt(THEME_PRIMARY, color) }
	}

	fun themeAccent(context: Context): Int {
		return preferences(context).getInt(THEME_ACCENT, DEFAULT_THEME_ACCENT)
	}

	fun setThemeAccent(context: Context, color: Int) {
		edit(context) { putInt(THEME_ACCENT, color) }
	}

	/** Prefer the foreground app's theme colour when it can be resolved. */
	fun followHostApp(context: Context): Boolean {
		return preferences(context).getBoolean(FOLLOW_HOST_APP, false)
	}

	fun setFollowHostApp(context: Context, enabled: Boolean) {
		edit(context) { putBoolean(FOLLOW_HOST_APP, enabled) }
	}

	/** System, explicit light, or explicit dark. */
	fun appearanceMode(context: Context): AppearanceMode {
		return when (preferences(context).getString(APPEARANCE_MODE, null)) {
			AppearanceMode.LIGHT.name -> AppearanceMode.LIGHT
			AppearanceMode.DARK.name -> AppearanceMode.DARK
			else -> AppearanceMode.SYSTEM
		}
	}

	fun setAppearanceMode(context: Context, mode: AppearanceMode) {
		edit(context) { putString(APPEARANCE_MODE, mode.name) }
	}

	/** User-created keyboard profiles, newest last. */
	fun profiles(context: Context): List<KeyboardProfile> {
		return KeyboardProfile.parseList(preferences(context).getString(PROFILES, null))
	}

	fun setProfiles(context: Context, profiles: List<KeyboardProfile>) {
		edit(context) { putString(PROFILES, KeyboardProfile.listJson(profiles)) }
	}

	/** Id of the active profile, or null when none is configured. */
	fun activeProfileId(context: Context): String? {
		return preferences(context).getString(ACTIVE_PROFILE, null)
	}

	fun setActiveProfileId(context: Context, profileId: String?) {
		edit(context) {
			if (profileId == null) remove(ACTIVE_PROFILE) else putString(ACTIVE_PROFILE, profileId)
		}
	}

	/** The active profile, falling back to the first configured one. */
	fun activeProfile(context: Context): KeyboardProfile? {
		val profiles = profiles(context)
		val id = activeProfileId(context)
		return profiles.firstOrNull { it.id == id } ?: profiles.firstOrNull()
	}

	/** Recently inserted emoji, newest first. */
	fun recentEmojis(context: Context): List<String> {
		val raw = preferences(context).getString(RECENT_EMOJIS, null) ?: return emptyList()
		return try {
			val array = JSONArray(raw)
			List(array.length()) { array.getString(it) }
		} catch (_: Exception) {
			emptyList()
		}
	}

	fun addRecentEmoji(context: Context, emoji: String) {
		val recent = buildList {
			add(emoji)
			addAll(recentEmojis(context).filterNot { it == emoji })
		}
		edit(context) {
			putString(RECENT_EMOJIS, JSONArray(recent.take(MAX_RECENT_EMOJIS)).toString())
		}
	}
}
