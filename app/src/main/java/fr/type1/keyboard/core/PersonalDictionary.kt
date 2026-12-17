package fr.type1.keyboard.core

import android.content.ComponentName
import android.content.Context
import android.provider.UserDictionary
import android.view.inputmethod.InputMethodManager
import fr.type1.keyboard.Type1Ime
import java.util.Locale

internal data class PersonalDictionaryEntry(
	val word: String,
	val locale: String?,
	val frequency: Int,
)

internal enum class PersonalDictionaryAddResult {
	ADDED,
	ALREADY_PRESENT,
	INVALID,
	UNAVAILABLE,
	FAILED,
}

/**
 * Read and write the system personal dictionary. Android only exposes the
 * provider to enabled input methods and spell checkers, so failures are
 * treated as "unavailable" rather than crashing the keyboard.
 *
 * Personal words containing whitespace or hyphens are skipped: the core
 * tokenizer treats those as separate tokens.
 */
internal object PersonalDictionary {

	private const val DEFAULT_FREQUENCY = 250

	fun load(context: Context): List<PersonalDictionaryEntry> = runCatching {
		queryEntries(context)
	}.getOrDefault(emptyList())

	/** Whether this enabled IME can currently access the system dictionary. */
	fun isAvailable(context: Context): Boolean {
		val manager = (
			context.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
		) ?: return false
		val expected = ComponentName(context, Type1Ime::class.java)
		val enabled = manager.enabledInputMethodList.any {
			it.packageName == expected.packageName && it.serviceName == expected.className
		}
		if (!enabled) return false
		return runCatching {
			context
			.contentResolver
			.query(
				UserDictionary.Words.CONTENT_URI,
				arrayOf(UserDictionary.Words.WORD),
				null,
				null,
				null,
			)
			?. use { true } ?: false
		}.getOrDefault(false)
	}

	/**
	 * Add [word] to the system personal dictionary for [languageId], or with
	 * no locale when [languageId] is null (all languages).
	 */
	fun add(
		context: Context,
		word: String,
		languageId: String?,
	): PersonalDictionaryAddResult {
		val trimmed = word.trim()
		if (
			trimmed.isEmpty()
			|| trimmed.any { it.isWhitespace() || it == '-' }
		) {
			return PersonalDictionaryAddResult.INVALID
		}
		if (!isAvailable(context)) {
			return PersonalDictionaryAddResult.UNAVAILABLE
		}
		val entries = runCatching { queryEntries(context) }.getOrElse {
			return PersonalDictionaryAddResult.UNAVAILABLE
		}
		val folded = fold(trimmed)
		if (entries.any { fold(it.word) == folded && targetCovered(it.locale, languageId) }) {
			return PersonalDictionaryAddResult.ALREADY_PRESENT
		}
		return runCatching {
			UserDictionary.Words.addWord(
				context,
				trimmed,
				DEFAULT_FREQUENCY,
				null,
				localeForLanguage(languageId),
			)
			val stored = queryEntries(context).any {
				fold(it.word) == folded && targetCovered(it.locale, languageId)
			}
			if (stored) {
				PersonalDictionaryAddResult.ADDED
			} else {
				PersonalDictionaryAddResult.FAILED
			}
		}.getOrDefault(PersonalDictionaryAddResult.FAILED)
	}

	fun localeForLanguage(languageId: String?): Locale? {
		return when (languageId) {
			null -> null
			"en" -> Locale.UK
			"en-US" -> Locale.US
			else -> Locale.forLanguageTag(languageId)
		}
	}

	private fun queryEntries(context: Context): List<PersonalDictionaryEntry> {
		val projection = arrayOf(
			UserDictionary.Words.WORD,
			UserDictionary.Words.LOCALE,
			UserDictionary.Words.FREQUENCY,
		)
		val entries = mutableListOf<PersonalDictionaryEntry>()
		context
		. contentResolver
		. query(
			UserDictionary.Words.CONTENT_URI,
			projection,
			null,
			null,
			null,
		)
		?. use { cursor ->
			val wordIndex = cursor.getColumnIndexOrThrow(UserDictionary.Words.WORD)
			val localeIndex = cursor.getColumnIndexOrThrow(UserDictionary.Words.LOCALE)
			val frequencyIndex = cursor.getColumnIndexOrThrow(UserDictionary.Words.FREQUENCY)
			while (cursor.moveToNext()) {
				val word = cursor.getString(wordIndex)?.trim().orEmpty()
				if (word.isEmpty() || word.any { it.isWhitespace() || it == '-' }) {
					continue
				}
				val locale = cursor.getString(localeIndex)?.trim().orEmpty().ifEmpty { null }
				val frequency = cursor.getInt(frequencyIndex).coerceIn(0, 255)
				entries.add(PersonalDictionaryEntry(word, locale, frequency))
			}
		}
		return entries
	}

	/** Whether an existing entry's locale already covers the target scope. */
	private fun targetCovered(entryLocale: String?, targetLanguageId: String?): Boolean {
		if (entryLocale == null) return true
		if (targetLanguageId == null) return false
		val normalized = entryLocale.replace('_', '-').lowercase()
		val active = targetLanguageId.lowercase()
		if (active == "en-us") {
			return (
				normalized == "en"
				|| normalized == active
				|| normalized.startsWith("en-us-")
			)
		}
		if (active == "en") {
			return (
				normalized == "en"
				|| (normalized.startsWith("en-") && !normalized.startsWith("en-us"))
			)
		}
		if (active.contains('-')) {
			return normalized == active || normalized.startsWith("$active-")
		}
		return normalized.substringBefore('-') == active
	}

	/** Mirrors the core's accent-insensitive fold for duplicate detection. */
	private fun fold(value: String): String {
		val out = StringBuilder(value.length)
		for (character in value.lowercase()) {
			when (character) {
				'œ' -> out.append("oe")
				'æ' -> out.append("ae")
				'à', 'á', 'â', 'ã', 'ä', 'å' -> out.append('a')
				'è', 'é', 'ê', 'ë' -> out.append('e')
				'ì', 'í', 'î', 'ï' -> out.append('i')
				'ò', 'ó', 'ô', 'õ', 'ö' -> out.append('o')
				'ù', 'ú', 'û', 'ü' -> out.append('u')
				'ç' -> out.append('c')
				'ÿ' -> out.append('y')
				'ñ' -> out.append('n')
				else -> out.append(character)
			}
		}
		return out.toString()
	}
}
