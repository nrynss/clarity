package app.clarity.android.model

/**
 * A short, safe description of why a model call failed, for the log only.
 *
 * A failure from the AI Logic SDK is often a thin wrapper (`UnknownException`) several
 * exceptions above the real cause: a blocked network (`UnknownHostException`, `SocketException`
 * / `ECONNREFUSED`), or an AI Core background refusal (`[ErrorCode 30]`). The class name alone
 * names none of those, so this walks the cause chain and keeps only machine-written facts:
 * exception class names and a small allowlist of machine reason codes.
 *
 * An exception's message is scanned for those codes but is never copied. Its text can hold a
 * URL, a host, a project id, an account, a token, a credential, or words from the person's
 * message; none of that can reach the log through here. Class names are further limited to
 * identifier characters, so even an unusual exception cannot smuggle text into the line.
 */
object FailureCause {
    private const val MAX_CAUSES = 6
    private const val MAX_NAME = 64
    private const val MAX_RESULT = 180

    private val SAFE_NAME = Regex("[A-Za-z0-9_${'$'}]{1,$MAX_NAME}")
    private val ERROR_CODE = Regex("""ErrorCode[\s:=]+(\d{1,5})""", RegexOption.IGNORE_CASE)
    private val ERRNO =
        Regex("""\b(ECONNREFUSED|ECONNRESET|ECONNABORTED|ENETUNREACH|EHOSTUNREACH|ETIMEDOUT|EAI_AGAIN)\b""")

    /**
     * The cause chain as `Name|error_code=N|ERRNO`, de-duplicated and in order, from the outer
     * exception inwards. Falls back to the outer class name when nothing is recognised, so the
     * result is never blank and stays what the log already recorded in the common case.
     */
    fun describe(e: Throwable): String {
        val parts = LinkedHashSet<String>()
        val seen = HashSet<Throwable>()
        var cause: Throwable? = e
        var count = 0
        while (cause != null && count < MAX_CAUSES && seen.add(cause)) {
            val name = cause.javaClass.simpleName
            if (SAFE_NAME.matches(name)) parts.add(name)
            val message = cause.message.orEmpty()
            ERROR_CODE.findAll(message).forEach { parts.add("error_code=${it.groupValues[1]}") }
            ERRNO.findAll(message).forEach { parts.add(it.groupValues[1]) }
            cause = cause.cause
            count++
        }
        return parts.joinToString("|").ifEmpty { e.javaClass.simpleName }.take(MAX_RESULT)
    }
}
