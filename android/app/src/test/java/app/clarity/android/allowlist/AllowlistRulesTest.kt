package app.clarity.android.allowlist

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * Offline evidence for the allowlist stanza of `firestore.rules`: the signed-in account owns
 * its document, no client reads or deletes, and the shape is bounded. There is no emulator
 * here; these pin the committed rules text, the same source-inspection approach as the
 * submission rules test. They also assert the submission stanza keeps its anonymous
 * create-only shape.
 */
class AllowlistRulesTest {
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

    private fun brainDoc(): String {
        var dir = File(".").absoluteFile
        for (i in 0..8) {
            val file = File(dir, "docs/brain.md")
            if (file.isFile) return file.readText()
            dir = dir.parentFile ?: break
        }
        error("docs/brain.md not found from ${File(".").absolutePath}")
    }

    /** The allowlist match block, up to the catch-all that closes every other collection. */
    private fun stanza(): String =
        rules.substringAfter("match /allowlists/{uid}").substringBefore("match /{document=**}")

    @Test
    fun theAllowlistHasItsOwnStanzaKeyedByTheSignedInUid() {
        assertTrue(rules.contains("match /allowlists/{uid}"))
        val block = stanza()
        assertTrue(block.contains("request.auth.uid == uid"))
        assertTrue(block.contains("request.auth != null"))
        // App Check is enforced for Firestore at the service level, not in the rules (T6.6).
        assertTrue(!block.contains("verifiedClient") && !block.contains("request.appcheck"))
    }

    @Test
    fun onlyTheOwnerMayWriteAndNoClientMayReadOrDelete() {
        val block = stanza()
        assertTrue(block.contains("allow create, update:"))
        assertTrue(block.contains("allow get, list: if false;"))
        assertTrue(block.contains("allow delete: if false;"))
    }

    @Test
    fun theSyncedDocumentShapeIsPinnedAndBounded() {
        val valid = rules.substringAfter("function validAllowlistDocument()").substringBefore('}')
        for (field in listOf("senders", "contacts", "trusted")) {
            assertTrue("field '$field' is required", valid.contains("'$field'"))
        }
        assertTrue(valid.contains("hasAll(["))
        assertTrue(valid.contains("hasOnly(["))
        assertTrue(valid.contains("request.resource.data.senders is list"))
        assertTrue(valid.contains("request.resource.data.contacts is list"))
        assertTrue(valid.contains("request.resource.data.trusted is map"))
        assertTrue("list sizes are bounded", valid.contains(".size() <= 200"))
    }

    @Test
    fun thePhoneCapAndTheRulesCapAreTheSameNumber() {
        assertEquals(200, AllowlistRepository.MAX_ENTRIES)
        val valid = rules.substringAfter("function validAllowlistDocument()").substringBefore('}')
        assertTrue(
            "senders are capped at the phone's number",
            valid.contains("request.resource.data.senders.size() <= ${AllowlistRepository.MAX_ENTRIES}"),
        )
        assertTrue(
            "contacts are capped at the phone's number",
            valid.contains("request.resource.data.contacts.size() <= ${AllowlistRepository.MAX_ENTRIES}"),
        )
    }

    @Test
    fun theTrustedContactIsExactlyTwoBoundedStrings() {
        val valid = rules.substringAfter("function validAllowlistDocument()").substringBefore('}')
        assertTrue(valid.contains("request.resource.data.trusted.keys().hasOnly(['name', 'number'])"))
        assertTrue(valid.contains("request.resource.data.trusted.name is string"))
        assertTrue(valid.contains("request.resource.data.trusted.name.size() <= ${AllowlistRepository.MAX_TRUSTED_NAME_LENGTH}"))
        assertTrue(valid.contains("request.resource.data.trusted.number is string"))
        assertTrue(valid.contains("request.resource.data.trusted.number.size() <= ${AllowlistRepository.MAX_TRUSTED_NUMBER_LENGTH}"))
    }

    @Test
    fun theTrustedBoundsAndTheRulesBoundsAreTheSameNumbers() {
        assertEquals(200, AllowlistRepository.MAX_TRUSTED_NAME_LENGTH)
        assertEquals(40, AllowlistRepository.MAX_TRUSTED_NUMBER_LENGTH)
    }

    @Test
    fun theWriterTheRulesCanProveIsTheOnlyIntendedOne() {
        assertTrue(rules.contains("the only intended writer"))
        assertFalse("the rules cannot prove the stock phone binary wrote it", rules.contains("the phone is the only writer"))
        val docs = brainDoc()
        assertTrue(docs.contains("the only intended writer"))
        assertTrue(docs.contains("not that the stock phone binary did"))
    }

    @Test
    fun theSubmissionStanzaKeepsItsAnonymousCreateOnlyShape() {
        assertTrue(rules.contains("match /submissions/{submissionId}"))
        assertTrue(rules.contains("request.resource.data.consent.accepted == true"))
        assertTrue(rules.contains("request.resource.data.created_at == request.time"))
        assertTrue(rules.contains("allow create: if validId(submissionId)"))
    }
}
