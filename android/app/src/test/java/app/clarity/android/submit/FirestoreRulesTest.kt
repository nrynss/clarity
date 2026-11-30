package app.clarity.android.submit

import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * Offline evidence for the `firestore.rules` gate. There is no Firestore emulator here: these
 * tests parse the committed rules file and pin the properties that keep a submission anonymous
 * and create-only. They do not pretend to evaluate the rules with a Firebase runtime.
 */
class FirestoreRulesTest {
    private fun loadRules(): String {
        var dir = File(".").absoluteFile
        for (i in 0..8) {
            val file = File(dir, "firestore.rules")
            if (file.isFile) return file.readText()
            dir = dir.parentFile ?: break
        }
        error("firestore.rules not found from ${File(".").absolutePath}")
    }

    private val rules = loadRules()
    private val validSubmission: String get() = rules.substringAfter("function validSubmission()")

    @Test
    fun appCheckIsEnforcedAtTheServiceLevelNotInTheRules() {
        // Firestore rules cannot see App Check: `request.appcheck` does not exist, so a rule that
        // reads it errors and denies every write (T6.6). App Check is enforced for Cloud Firestore
        // at the service level instead, and the rules say so.
        assertTrue("no rule reads request.appcheck", !rules.contains("request.appcheck"))
        assertTrue("no verifiedClient gate", !rules.contains("verifiedClient"))
        assertTrue("the service-level enforcement is documented", rules.contains("App Check is enforced at the service level"))
        val create = rules.lineSequence().first { it.trimStart().startsWith("allow create:") }
        assertTrue("create still checks the id and the contract", create.contains("validId(submissionId)"))
        assertTrue("and the contract", rules.substringAfter("allow create:").substringBefore(";").contains("validSubmission()"))
    }

    @Test
    fun readsUpdatesAndDeletesAreDeniedOutright() {
        assertTrue("no client read", rules.contains("allow get, list: if false;"))
        assertTrue("no overwrite or erase", rules.contains("allow update, delete: if false;"))
        assertTrue("everything outside submissions is closed", rules.contains("allow read, write: if false;"))
    }

    @Test
    fun theDocumentMatchesTheBrainContractExactly() {
        val fields =
            listOf("schema", "text", "verdict", "stage", "definitions_version", "lang", "channel", "consent", "created_at")
        assertTrue("required fields are listed", validSubmission.contains("hasAll(["))
        assertTrue("no extra fields are allowed", validSubmission.contains("hasOnly(["))
        for (field in fields) assertTrue("field $field is pinned", validSubmission.contains("'$field'"))
        assertTrue("schema is 1", validSubmission.contains("request.resource.data.schema == 1"))
        assertTrue("text length is bounded", validSubmission.contains("request.resource.data.text.size() >= 1") && validSubmission.contains("request.resource.data.text.size() <= 4000"))
        assertTrue("only ASK and FAKE are accepted", validSubmission.contains("request.resource.data.verdict in ['ASK', 'FAKE']"))
        assertTrue("stage is one of the two engine stages", validSubmission.contains("request.resource.data.stage in ['settled', 'needs_model']"))
        assertTrue("consent is accepted", validSubmission.contains("request.resource.data.consent.accepted == true"))
        assertTrue("consent screen is version 1", validSubmission.contains("request.resource.data.consent.screen == 1"))
    }

    @Test
    fun theFixedSubmissionFieldsAreValidatedNotJustTyped() {
        assertTrue(
            "definitions_version must be positive",
            validSubmission.contains("request.resource.data.definitions_version >= 1"),
        )
        assertTrue(
            "lang is the contract's three values",
            validSubmission.contains("request.resource.data.lang in ['en', 'hi', 'ml']"),
        )
        assertTrue(
            "consent carries only the two contract keys",
            validSubmission.contains("request.resource.data.consent.keys().hasOnly(['accepted', 'screen'])"),
        )
        assertTrue(
            "consent carries both contract keys",
            validSubmission.contains("request.resource.data.consent.keys().hasAll(['accepted', 'screen'])"),
        )
    }

    @Test
    fun createdAtIsPinnedToTheServerTime() {
        assertTrue(validSubmission.contains("request.resource.data.created_at == request.time"))
    }

    @Test
    fun theDocumentIdIsTheRandomOnPhoneIdShape() {
        assertTrue(rules.contains("id.matches('^[A-Za-z0-9_-]{1,64}$')"))
        val createRule = rules.substringAfter("allow create:").substringBefore("allow update")
        assertTrue("create checks the id shape", createRule.contains("validId(submissionId)"))
    }
}
