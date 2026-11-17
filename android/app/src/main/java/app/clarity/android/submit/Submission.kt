package app.clarity.android.submit

/**
 * A create-only destination for one submission document. The Firestore rules refuse any write to
 * an existing document (there is no `allow update`), so [create] can never overwrite a report.
 */
fun interface SubmissionSink {
    /** Returns true only when a new document was created. */
    fun create(id: String, document: Map<String, Any>): Boolean
}

/**
 * The person's explicit acceptance. [NotGiven] is the value every code path starts with; only a
 * real tap on the consent screen's accept button produces [Accepted].
 */
sealed interface Consent {
    data object NotGiven : Consent
    data object Accepted : Consent
}

/** The only way a consented document leaves the phone. */
object Submission {
    /**
     * Writes exactly the document the consent screen showed, and nothing else, and only with
     * [Consent.Accepted]. With [Consent.NotGiven] this returns false without calling the sink:
     * the write path is unreachable until the person accepts.
     */
    fun send(content: ConsentContent, consent: Consent, sink: SubmissionSink): Boolean {
        if (consent !is Consent.Accepted) return false
        return sink.create(content.documentId, content.document)
    }
}
