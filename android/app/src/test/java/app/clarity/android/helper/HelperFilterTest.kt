package app.clarity.android.helper

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Which notifications the helper reads, and what it takes from a `MessagingStyle` one. Invented names and texts only. */
class HelperFilterTest {
    private val own = "app.clarity.android"
    private val chat = "app.example.chat"

    private fun styled(vararg messages: FactMessage, title: String? = null, group: Boolean = false, pkg: String = chat, summary: Boolean = false) =
        NotificationFacts(pkg, null, summary, messagingStyle = true, messages = messages.toList(), conversationTitle = title, isGroupConversation = group)

    private fun msg(text: String?, sender: String?, time: Long, self: Boolean = false) = FactMessage(text, sender, self, time)

    @Test
    fun aMessagingStyleOrTheMessageCategoryIsAMessagingSource() {
        assertTrue(HelperFilter.isMessaging(styled()))
        assertTrue(HelperFilter.isMessaging(NotificationFacts(chat, "msg", false, messagingStyle = false)))
        assertFalse(HelperFilter.isMessaging(NotificationFacts(chat, "email", false, messagingStyle = false)))
        assertFalse(HelperFilter.isMessaging(NotificationFacts(chat, null, false, messagingStyle = false)))
    }

    @Test
    fun clarityItselfGroupSummariesOtherNotificationsAndAppsTurnedOffAreNeverRead() {
        val on = { _: String -> true }
        assertTrue(HelperFilter.accepts(styled(), own, on))
        assertFalse(HelperFilter.accepts(styled(pkg = own), own, on))
        assertFalse(HelperFilter.accepts(styled(summary = true), own, on))
        assertFalse(HelperFilter.accepts(NotificationFacts(chat, "progress", false, messagingStyle = false), own, on))
        assertFalse(HelperFilter.accepts(styled(), own) { it != chat })
    }

    @Test
    fun theNewestMessageIsTakenWithItsOwnSender() {
        val f = styled(msg("Older line", "Ravi Example", 100), msg("Your parcel is held, pay now", "Mira Example", 300), msg("Middle", "Ravi Example", 200))
        assertEquals(Incoming(chat, null, "Your parcel is held, pay now", "Mira Example"), HelperFilter.newest(f))
    }

    @Test
    fun onATimeTieTheLaterMessageInTheListWins() {
        val f = styled(msg("first", "A Example", 100), msg("second", "B Example", 100))
        assertEquals("second", HelperFilter.newest(f)?.text)
    }

    @Test
    fun aMessageThePhonesUserWroteIsNotChecked() {
        val f = styled(msg("Hello", "Mira Example", 100), msg("My reply", null, 200, self = true))
        assertNull(HelperFilter.newest(f))
    }

    @Test
    fun withNoSenderOnTheMessageAOneToOneConversationTitleIsTheDisplaySender() {
        assertEquals("AX-ZEPHBK-S", HelperFilter.newest(styled(msg("Statement ready", null, 1), title = "AX-ZEPHBK-S"))?.displaySender)
        assertNull(HelperFilter.newest(styled(msg("Statement ready", null, 1), title = "Family group", group = true))?.displaySender)
        assertNull(HelperFilter.newest(styled(msg("Statement ready", "  ", 1)))?.displaySender)
    }

    @Test
    fun onlyAnSmsAppCanOfferAPlausibleRawHeaderOrNumberAsIdentity() {
        assertEquals("AX-ZEPHBK-S", HelperFilter.senderIdentity("AX-ZEPHBK-S", smsApp = true))
        assertEquals("0123456789", HelperFilter.senderIdentity("0123456789", smsApp = true))
        assertEquals("+91 01234 56789", HelperFilter.senderIdentity("+91 01234 56789", smsApp = true))
        assertEquals("ZEPHBK", HelperFilter.senderIdentity("ZEPHBK", smsApp = true))
        assertNull(HelperFilter.senderIdentity("ZEPHBK", smsApp = false))
        assertNull(HelperFilter.senderIdentity("Zeph Bk", smsApp = true))
        assertNull(HelperFilter.senderIdentity("Mira Example", smsApp = true))
        assertNull(HelperFilter.senderIdentity("zephbk", smsApp = true))
    }

    @Test
    fun anEmptyMessageOrAnEmptyConversationGivesNothing() {
        assertNull(HelperFilter.newest(styled()))
        assertNull(HelperFilter.newest(styled(msg("   ", "Mira Example", 1))))
        assertNull(HelperFilter.newest(styled(msg(null, "Mira Example", 1))))
    }

    @Test
    fun aPlainMessageNotificationGivesItsTextAndTitle() {
        val f = NotificationFacts(chat, "msg", false, messagingStyle = false, title = " 0123456789 ", text = " Pay the fee today ")
        assertEquals(Incoming(chat, null, "Pay the fee today", "0123456789"), HelperFilter.newest(f))
        assertNull(HelperFilter.newest(f.copy(text = null)))
        assertNull(HelperFilter.newest(f.copy(category = null)))
    }
}
