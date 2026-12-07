package fr.type1.keyboard

import android.content.Context
import android.service.textservice.SpellCheckerService
import android.view.textservice.SentenceSuggestionsInfo
import android.view.textservice.SuggestionsInfo
import android.view.textservice.TextInfo
import fr.type1.keyboard.core.NativeBridge
import fr.type1.keyboard.model.stringList
import org.json.JSONObject

/**
 * System spell checker: underlines typos and offers Type1 corrections in
 * every app's text fields. Enabled in Languages & input → Spell checker.
 */
class Type1SpellCheckerService : SpellCheckerService() {

	override fun createSession(): Session = Type1Session(applicationContext)

	private inner class Type1Session(
		private val context: Context,
	) : Session() {

		private var layoutId: String = ""
		private var languageIds: String = ""

		override fun onCreate() {
			val prefix = locale.substringBefore('_').substringBefore('-')
			when (prefix) {
				"fr" -> {
					layoutId = "azerty"
					languageIds = "fr"
				}
				"en" -> {
					layoutId = "qwerty"
					languageIds = "en"
				}
				"es" -> {
					layoutId = "qwerty"
					languageIds = "es"
				}
				"it" -> {
					layoutId = "qwerty"
					languageIds = "it"
				}
				"ko" -> {
					layoutId = "sebeolsik"
					languageIds = "ko"
				}
				// Unsupported locales stay silent: no underlines, no suggestions.
				else -> {
					layoutId = ""
					languageIds = ""
				}
			}
		}

		/**
		 * Deprecated per-word entry point: apps on Android 12 and below send
		 * one TextInfo per word, so answer for its single token.
		 */
		override fun onGetSuggestions(
			textInfo: TextInfo,
			suggestionsLimit: Int,
		): SuggestionsInfo {
			val text = textInfo.text
			val tokens = if (layoutId.isEmpty()) emptyList() else tokenize(text)
			return if (tokens.size == 1) {
				suggestionsFor(tokens[0], suggestionsLimit).first
			} else {
				SuggestionsInfo(0, emptyArray(), 0, text.length)
			}
		}

		override fun onGetSentenceSuggestionsMultiple(
			textInfos: Array<out TextInfo>,
			suggestionsLimit: Int,
		): Array<SentenceSuggestionsInfo> {
			return Array(textInfos.size) { index ->
				val text = textInfos[index].text
				val infos = if (layoutId.isEmpty()) {
					emptyList()
				} else {
					tokenize(text).map { suggestionsFor(it, suggestionsLimit) }
				}
				if (infos.isEmpty()) {
					SentenceSuggestionsInfo(
						arrayOf(SuggestionsInfo(0, emptyArray())),
						intArrayOf(0),
						intArrayOf(text.length),
					)
				} else {
					SentenceSuggestionsInfo(
						infos.map { it.first }.toTypedArray(),
						infos.map { it.second }.toIntArray(),
						infos.map { it.third }.toIntArray(),
					)
				}
			}
		}

		private fun suggestionsFor(
			token: Token,
			limit: Int,
		): Triple<SuggestionsInfo, Int, Int> {
			val word = token.word
			val start = token.start
			val length = token.length
			// Single letters are never typos.
			if (word.length < 2) {
				return Triple(SuggestionsInfo(0, emptyArray(), start, length), start, length)
			}
			val hasApostrophe = '\'' in word
			val result = JSONObject(
				NativeBridge.nativeSpellSuggest(layoutId, languageIds, word, limit),
			)
			val known = result.optBoolean("known", false)
			val suggestions = result.stringList("suggestions").toTypedArray()
			var flags = 0
			if (known) {
				flags = flags or SuggestionsInfo.RESULT_ATTR_IN_THE_DICTIONARY
				if (!Prefs.spellKnownAlternatives(context)) {
					return Triple(SuggestionsInfo(flags, emptyArray(), start, length), start, length)
				}
			} else if (!hasApostrophe) {
				flags = flags or SuggestionsInfo.RESULT_ATTR_LOOKS_LIKE_TYPO
			} else {
				// An apostrophe word that misses the exact lookup is a rebuilt
				// elision (`j'ai`) rather than a mistake: never underline it.
				return Triple(SuggestionsInfo(0, emptyArray(), start, length), start, length)
			}
			if (suggestions.isNotEmpty()) {
				flags = flags or SuggestionsInfo.RESULT_ATTR_HAS_RECOMMENDED_SUGGESTIONS
			}
			return Triple(SuggestionsInfo(flags, suggestions, start, length), start, length)
		}

		private fun tokenize(text: CharSequence): List<Token> {
			val tokens = ArrayList<Token>()
			var index = 0
			val size = text.length
			while (index < size) {
				val c = text[index]
				if (c.isLetter() || c == '\'') {
					val start = index
					while (index < size && (text[index].isLetter() || text[index] == '\'')) {
						index++
					}
					tokens.add(Token(text.subSequence(start, index).toString(), start, index - start))
				} else {
					index++
				}
			}
			return tokens
		}
	}

	private data class Token(val word: String, val start: Int, val length: Int)
}
