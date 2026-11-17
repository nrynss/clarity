package app.clarity.android.submit

import app.clarity.android.report.ReportRecord

/** The consent screen's version, recorded in the document's `consent.screen` (brain contract). */
const val CONSENT_SCREEN_VERSION = 1

/**
 * The one thing the consent screen shows and submits.
 *
 * Both [displayedText] and [document] come from the same [ReportRecord.submission] call, so the
 * text the person reads is byte for byte the `text` that is written. The record's text is already
 * core's redaction (computed in `ReportRecord.create`); it is never re-redacted or transformed.
 */
data class ConsentContent(
    /** Shown verbatim on the consent screen. */
    val displayedText: String,
    /** The id the document is written under: random, never derived from the device or person. */
    val documentId: String,
    /** The exact brain-contract map that is written. */
    val document: Map<String, Any>,
) {
    companion object {
        internal const val TEXT_KEY = "text"

        /** Null when the record is not submittable under the contract (REAL verdict, bad length). */
        fun from(record: ReportRecord): ConsentContent? {
            val document = record.submission(CONSENT_SCREEN_VERSION) ?: return null
            val text = document[TEXT_KEY] as? String ?: return null
            return ConsentContent(displayedText = text, documentId = record.id, document = document)
        }
    }
}
