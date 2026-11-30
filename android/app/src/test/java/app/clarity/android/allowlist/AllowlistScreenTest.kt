package app.clarity.android.allowlist

import app.clarity.android.R
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * T5.5b: the two contact sections are worded so they cannot be confused, and the person an
 * ASK SOMEONE verdict is forwarded to ("Ask someone else") is set only through the system
 * contact picker — there is no typed-number field for them. Both the wording and the
 * behaviour live in resources and in [AllowlistActivity], so these tests read that source
 * directly, the same offline source-inspection approach as NoBlockingTest.
 */
class AllowlistScreenTest {
    private fun appDir(): File {
        var dir: File? = File("").absoluteFile
        while (dir != null) {
            val f = File(dir, "app/src/main/AndroidManifest.xml")
            if (f.isFile) return File(dir, "app")
            val g = File(dir, "src/main/AndroidManifest.xml")
            if (g.isFile) return dir
            dir = dir.parentFile
        }
        throw AssertionError("the app module was not found above the working directory")
    }

    private fun stringsXml(): String =
        File(appDir(), "src/main/res/values/allowlist_strings.xml").readText()

    /** The body of the `<string name="...">` element, so the exact on-screen words are pinned. */
    private fun string(name: String): String {
        val match =
            Regex("""<string name="$name">(.*?)</string>""", RegexOption.DOT_MATCHES_ALL)
                .find(stringsXml()) ?: throw AssertionError("string $name not found")
        return match.groupValues[1]
    }

    private fun activity(): String =
        File(appDir(), "src/main/java/app/clarity/android/allowlist/AllowlistActivity.kt").readText()

    private fun authString(name: String): String {
        val xml = File(appDir(), "src/main/res/values/auth_strings.xml").readText()
        return Regex("""<string name="$name">(.*?)</string>""", RegexOption.DOT_MATCHES_ALL)
            .find(xml)
            ?.groupValues
            ?.get(1)
            ?: throw AssertionError("string $name not found")
    }

    @Test
    fun aFullListHasItsOwnMessageNotTheInvalidEntryOne() {
        val full = string("allowlist_full")
        assertTrue(full.contains("full", ignoreCase = true))
        assertNotEquals(string("allowlist_sender_invalid"), full)
        assertEquals(R.string.allowlist_full, senderFeedback(AllowlistAddResult.FULL))
        assertEquals(R.string.allowlist_sender_invalid, senderFeedback(AllowlistAddResult.INVALID))
        assertNull(senderFeedback(AllowlistAddResult.ADDED))
        assertNull(senderFeedback(AllowlistAddResult.ALREADY_PRESENT))
        assertEquals(R.string.allowlist_full, contactFeedback(AllowlistAddResult.FULL))
        assertEquals(R.string.allowlist_pick_no_number, contactFeedback(AllowlistAddResult.INVALID))
        assertNull(contactFeedback(AllowlistAddResult.ADDED))
        assertNull(contactFeedback(AllowlistAddResult.ALREADY_PRESENT))
    }

    @Test
    fun aTrustedContactBeyondTheSyncedBoundsIsRefusedWithItsOwnMessage() {
        assertNotEquals(string("allowlist_pick_no_number"), string("allowlist_trusted_too_long"))
        assertEquals(R.string.allowlist_trusted_too_long, trustedFeedback(TrustedContactResult.TOO_LONG))
        assertEquals(R.string.allowlist_pick_no_number, trustedFeedback(TrustedContactResult.INVALID))
        assertNull(trustedFeedback(TrustedContactResult.SET))
    }

    @Test
    fun theScreenUsesTheTypedResultsAndDoesNotSyncARefusedAdd() {
        val code = activity()
        assertTrue(code.contains("repository.addSenderResult("))
        assertTrue(code.contains("repository.addContactResult("))
        assertTrue(code.contains("repository.setTrustedResult("))
        assertTrue(code.contains("senderFeedback(repository.addSenderResult("))
        assertTrue(code.contains("contactFeedback(repository.addContactResult("))
        assertTrue(code.contains("trustedFeedback(repository.setTrustedResult("))
        assertFalse(code.contains("repository.addSender("))
        assertFalse(code.contains("repository.addContact("))
        assertFalse(code.contains("repository.setTrusted("))
        // The refused path returns before any sync, so a full list never reports "synced".
        val picked = code.substringAfter("private fun onPicked").substringBefore("private fun readPicked")
        val refused = picked.indexOf("if (feedback != null)")
        assertTrue("the picked-result path guards a refusal", refused >= 0)
        assertTrue("no sync after a refusal", picked.indexOf("syncInBackground()") > refused)
    }

    @Test
    fun aQueuedAllowlistWriteSaysNotYetSynced() {
        assertEquals("Not synced yet. Your changes are queued and will sync when the phone is online.", authString("auth_sync_status_queued"))
        assertEquals(R.string.auth_sync_status_queued, syncFeedback(SyncResult.Queued))
        assertEquals(R.string.auth_sync_status_synced, syncFeedback(SyncResult.Synced))
        assertEquals(R.string.auth_sync_status_failed, syncFeedback(SyncResult.Failed))
    }

    @Test
    fun theTwoSectionHeadingsAreTheApprovedWords() {
        assertEquals("Trust Contacts", string("allowlist_contacts_label"))
        assertEquals("Ask someone else", string("allowlist_trusted_label"))
        assertNotEquals(string("allowlist_contacts_label"), string("allowlist_trusted_label"))
    }

    @Test
    fun theButtonLabelsAreDistinctAndMatchTheirSections() {
        assertEquals("Add a contact", string("allowlist_contact_add"))
        assertEquals("Choose who to ask", string("allowlist_trusted_add"))
        assertNotEquals(string("allowlist_contact_add"), string("allowlist_trusted_add"))
    }

    @Test
    fun theAskSectionSaysItIsAboutOneMessageNotGlobalTrust() {
        val explanation = string("allowlist_trusted_explanation")
        assertTrue(explanation.contains("ASK SOMEONE"))
        assertTrue(explanation.contains("school", ignoreCase = true))
        assertTrue(explanation.contains("does not make them a trusted contact"))
        assertTrue(explanation.contains("allowlist their number"))
    }

    @Test
    fun theTrustContactsSectionKeepsItsSenderAllowlistMeaning() {
        val explanation = string("allowlist_contacts_explanation")
        assertTrue(explanation.contains("allowlist their numbers"))
        assertTrue(explanation.contains("still checked by the model"))
    }

    @Test
    fun thePersonToAskIsChosenThroughTheContactPicker() {
        val code = activity()
        // The "Ask someone else" button routes to the picker for the TRUSTED purpose.
        assertTrue(
            code.contains(
                "button(R.string.allowlist_trusted_add, R.id.allowlist_trusted_add) { pickWithPermission(Purpose.TRUSTED) }",
            ),
        )
        // setTrustedResult is reached once, only from the picker callback's TRUSTED branch:
        // there is no typed path to setting the person to ask.
        assertEquals(1, Regex("""setTrustedResult\(""").findAll(code).toList().size)
        assertTrue(code.contains("Purpose.TRUSTED -> trustedFeedback(repository.setTrustedResult(name, number))"))
        // The picker and its in-context READ_CONTACTS permission flow are intact.
        assertTrue(code.contains("ActivityResultContracts.PickContact()"))
        assertTrue(code.contains("Manifest.permission.READ_CONTACTS"))
        assertTrue(code.contains("ActivityResultContracts.RequestPermission()"))
    }

    @Test
    fun thereIsNoTypedNumberFieldForThePersonToAsk() {
        val code = activity()
        // The only EditText on the screen is the sender-header field; the person to ask has
        // no typed-number input (the user rejected one in T5.5b).
        assertEquals(1, Regex("""EditText\(this\)""").findAll(code).toList().size)
        assertTrue(code.contains("id = R.id.allowlist_sender_input"))
        assertFalse(code.contains("allowlist_trusted_input"))
    }
}
