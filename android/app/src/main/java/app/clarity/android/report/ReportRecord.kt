package app.clarity.android.report

import app.clarity.android.intake.IntakeResult
import app.clarity.android.intake.IntakeSource
import app.clarity.android.model.AnswerPath
import app.clarity.android.model.AnsweringModel
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import java.security.SecureRandom
import java.time.Instant
import java.time.format.DateTimeFormatter
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/**
 * Where a reported message came from, spelt as the brain's input contract spells it
 * (`docs/brain.md`, `channel`; `clarity_core::testset::Channel`). [CHAT] is the contract's
 * `whatsapp` value, the chat-app channel; the screen never names the app.
 */
enum class ReportChannel(val code: String) {
    SMS("sms"),
    CHAT("whatsapp"),
    CALL("call"),
    ;

    companion object {
        fun fromCode(code: String?): ReportChannel? = entries.firstOrNull { it.code == code }

        /**
         * What the intake knows about the channel: a post-call debrief is a call; a share or a
         * paste does not say, so the screen asks (null).
         */
        fun known(source: IntakeSource): ReportChannel? = if (source == IntakeSource.DEBRIEF) CALL else null
    }
}

/**
 * Where a report is in its life. T5.4 only ever writes [SAVED]; T6.1 adds the consent screen
 * ([CONSENTED]) and the upload ([SUBMITTED]) without reshaping the record.
 */
enum class ReportState(val code: String) {
    SAVED("saved"),
    CONSENTED("consented"),
    SUBMITTED("submitted"),
    ;

    companion object {
        fun fromCode(code: String?): ReportState? = entries.firstOrNull { it.code == code }
    }
}

/** Why already-redacted text cannot be shown on the consent screen and sent. */
enum class SubmissionTextProblem { BLANK, TOO_LONG }

/** The value T6.1 turns into the Firestore server timestamp: the rules pin `created_at` to `request.time`. */
data object ServerTimestamp

/**
 * One reported message, kept on the phone until T6.1 submits it with consent.
 *
 * - [id] is random, 1 to 64 of `[A-Za-z0-9_-]`, never derived from the device or the person;
 *   it becomes the submission's document id (`docs/brain.md`).
 * - [text] is exactly core's `redact(message)`, computed when the report was made. The raw
 *   message is never stored.
 * - [sender] is the From the user typed, if any, **kept on the phone only**: the brain's
 *   contract forbids a sender or a number in a submission, so it lives apart from the
 *   contract's fields and [submission] drops it.
 * - [families], [modelPath] and [model] are local context for the person and for T6.1's
 *   screens; they are not in the contract either, and [submission] drops them too.
 * - [createdAtMillis] is the local time the report was made; the submission's `created_at` is
 *   the server's.
 */
data class ReportRecord(
    val id: String,
    val text: String,
    val verdict: Verdict,
    val stage: Stage,
    val definitionsVersion: Long,
    val lang: String,
    val channel: ReportChannel,
    val families: List<String>,
    val modelPath: AnswerPath,
    val model: AnsweringModel,
    val createdAtMillis: Long,
    val state: ReportState = ReportState.SAVED,
    val sender: String? = null,
) {
    /** The stored form: the contract-shaped fields, the local context, and the sender under `local`. */
    fun toJson(): JsonObject =
        buildJsonObject {
            put("id", id)
            put("text", text)
            put("verdict", verdict.name)
            put("stage", stageCode(stage))
            put("definitions_version", definitionsVersion)
            put("lang", lang)
            put("channel", channel.code)
            put("families", JsonArray(families.map { JsonPrimitive(it) }))
            put("model_path", modelPath.name)
            put("model", model.name)
            put("created_at", DateTimeFormatter.ISO_INSTANT.format(Instant.ofEpochMilli(createdAtMillis)))
            put("created_at_ms", createdAtMillis)
            put("state", state.code)
            put("local", buildJsonObject { sender?.let { put("sender", it) } })
        }

    /**
     * The submission document T6.1 writes once the person consents: exactly the brain's input
     * contract (`docs/brain.md`, "Input contract"), in its order, and nothing else. No sender,
     * no number, no device id, no families or model; `created_at` is [ServerTimestamp]. Null
     * when the record cannot be submitted under the contract: a REAL verdict (the brain
     * rejects it) or a text outside 1 to [MAX_SUBMISSION_TEXT] characters.
     */
    fun submission(consentScreen: Int): Map<String, Any>? {
        if (verdict == Verdict.REAL) return null
        if (text.isEmpty() || text.length > MAX_SUBMISSION_TEXT) return null
        return linkedMapOf(
            "schema" to SUBMISSION_SCHEMA,
            "text" to text,
            "verdict" to verdict.name,
            "stage" to stageCode(stage),
            "definitions_version" to definitionsVersion,
            "lang" to lang,
            "channel" to channel.code,
            "consent" to linkedMapOf("accepted" to true, "screen" to consentScreen),
            "created_at" to ServerTimestamp,
        )
    }

    companion object {
        const val SUBMISSION_SCHEMA = 1
        const val MAX_SUBMISSION_TEXT = 4000
        const val MAX_ID_LENGTH = 64

        /** The message's language: English until P9 (core's prompt language is English only). */
        const val LANG_EN = "en"

        private const val ID_ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"
        private const val ID_LENGTH = 22
        private val ID_PATTERN = Regex("^[A-Za-z0-9_-]{1,$MAX_ID_LENGTH}$")
        private val random = SecureRandom()

        /** A fresh random id: 22 characters of `[A-Za-z0-9_-]` (132 bits), from nothing about the phone or the person. */
        fun newId(): String = String(CharArray(ID_LENGTH) { ID_ALPHABET[random.nextInt(ID_ALPHABET.length)] })

        fun validId(id: String): Boolean = ID_PATTERN.matches(id)

        /** Null when the redacted text can be shown and sent unchanged; otherwise the visible reason. */
        fun submissionTextProblem(redactedText: String): SubmissionTextProblem? =
            when {
                redactedText.isBlank() -> SubmissionTextProblem.BLANK
                redactedText.length > MAX_SUBMISSION_TEXT -> SubmissionTextProblem.TOO_LONG
                else -> null
            }

        fun stageCode(stage: Stage): String =
            when (stage) {
                Stage.SETTLED -> "settled"
                Stage.NEEDS_MODEL -> "needs_model"
            }

        fun stageFromCode(code: String?): Stage? =
            when (code) {
                "settled" -> Stage.SETTLED
                "needs_model" -> Stage.NEEDS_MODEL
                else -> null
            }

        /**
         * The record for a verdict the person chose to report, or null when it cannot be one:
         * REAL is never reported, and a message that redacts to nothing has nothing to send.
         * [redact] is core's `redact` (the FFI's) in the app and a stand-in in the JVM tests.
         */
        fun create(
            result: IntakeResult,
            channel: ReportChannel,
            redact: (String) -> String,
            now: Long = System.currentTimeMillis(),
            id: String = newId(),
        ): ReportRecord? {
            if (result.verdict == Verdict.REAL) return null
            require(validId(id)) { "a report id must be 1 to 64 of [A-Za-z0-9_-]" }
            val text = redact(result.text)
            if (text.isBlank()) return null
            return ReportRecord(
                id = id,
                text = text,
                verdict = result.verdict,
                stage = result.stage,
                definitionsVersion = result.definitionsVersion,
                lang = LANG_EN,
                channel = channel,
                families = result.families,
                modelPath = result.model.path,
                model = result.model.model,
                createdAtMillis = now,
                sender = result.sender,
            )
        }

        /** Reads one stored record; null when anything the record needs is missing or malformed. */
        fun fromJson(obj: JsonObject): ReportRecord? {
            fun str(key: String): String? = (obj[key] as? JsonPrimitive)?.takeIf { it.isString }?.content

            fun long(key: String): Long? = (obj[key] as? JsonPrimitive)?.takeIf { !it.isString }?.content?.toLongOrNull()
            val id = str("id")?.takeIf { validId(it) } ?: return null
            val text = str("text")?.takeIf { it.isNotEmpty() } ?: return null
            val verdict = Verdict.entries.firstOrNull { it.name == str("verdict") }?.takeIf { it != Verdict.REAL } ?: return null
            val stage = stageFromCode(str("stage")) ?: return null
            val version = long("definitions_version") ?: return null
            val lang = str("lang") ?: return null
            val channel = ReportChannel.fromCode(str("channel")) ?: return null
            val families =
                (obj["families"] as? JsonArray)?.mapNotNull { (it as? JsonPrimitive)?.takeIf { p -> p.isString }?.content }
                    ?: return null
            val path = AnswerPath.entries.firstOrNull { it.name == str("model_path") } ?: return null
            val model = AnsweringModel.entries.firstOrNull { it.name == str("model") } ?: return null
            val created = long("created_at_ms") ?: return null
            val state = ReportState.fromCode(str("state")) ?: return null
            val sender =
                ((obj["local"] as? JsonObject)?.get("sender") as? JsonPrimitive)?.takeIf { it.isString }?.content
            return ReportRecord(id, text, verdict, stage, version, lang, channel, families, path, model, created, state, sender)
        }
    }
}
