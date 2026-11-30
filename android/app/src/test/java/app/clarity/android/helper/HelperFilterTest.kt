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
    fun everyIncomingMessageIsReturnedOldestFirstWithItsOwnDisplaySender() {
        val f =
            styled(
                msg("Newest", "Mira Example", 300),
                msg("Oldest", "Ravi Example", 100),
                msg("Middle", "Mira Example", 200),
                msg("My reply", null, 400, self = true),
                msg("   ", "Mira Example", 50),
            )
        assertEquals(
            listOf(
                Incoming(chat, null, "Oldest", "Ravi Example"),
                Incoming(chat, null, "Middle", "Mira Example"),
                Incoming(chat, null, "Newest", "Mira Example"),
            ),
            HelperFilter.incoming(f),
        )
    }

    @Test
    fun aNewestSelfMessageDoesNotHideEarlierIncomingMessages() {
        val f = styled(msg("Hello", "Mira Example", 100), msg("My reply", null, 200, self = true))
        assertEquals(listOf(Incoming(chat, null, "Hello", "Mira Example")), HelperFilter.incoming(f))
    }

    @Test
    fun onATimeTieTheNotificationsOrderIsPreserved() {
        val f = styled(msg("first", "A Example", 100), msg("second", "B Example", 100))
        assertEquals(listOf("first", "second"), HelperFilter.incoming(f).map { it.text })
    }

    @Test
    fun withNoSenderOnTheMessageAOneToOneConversationTitleIsTheDisplaySender() {
        assertEquals("AX-ZEPHBK-S", HelperFilter.incoming(styled(msg("Statement ready", null, 1), title = "AX-ZEPHBK-S")).single().displaySender)
        assertNull(HelperFilter.incoming(styled(msg("Statement ready", null, 1), title = "Family group", group = true)).single().displaySender)
        assertNull(HelperFilter.incoming(styled(msg("Statement ready", "  ", 1))).single().displaySender)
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
        assertEquals(emptyList<Incoming>(), HelperFilter.incoming(styled()))
        assertEquals(emptyList<Incoming>(), HelperFilter.incoming(styled(msg("   ", "Mira Example", 1))))
        assertEquals(emptyList<Incoming>(), HelperFilter.incoming(styled(msg(null, "Mira Example", 1))))
    }

    @Test
    fun aPlainMessageNotificationGivesItsTextAndTitle() {
        val f = NotificationFacts(chat, "msg", false, messagingStyle = false, title = " 0123456789 ", text = " Pay the fee today ")
        assertEquals(listOf(Incoming(chat, null, "Pay the fee today", "0123456789")), HelperFilter.incoming(f))
        assertEquals(emptyList<Incoming>(), HelperFilter.incoming(f.copy(text = null)))
        assertEquals(emptyList<Incoming>(), HelperFilter.incoming(f.copy(category = null)))
    }

    @Test
    fun dedupeLeavesOnlyTheNewMessageWhenAConversationIsReposted() {
        val dedupe = Dedupe()
        val first = styled(msg("Older line", "Ravi Example", 100), msg("Your parcel is held, pay now", "Mira Example", 300))
        assertEquals(2, HelperFilter.incoming(first).filter(dedupe::first).size)

        val updated = styled(msg("Older line", "Ravi Example", 100), msg("Your parcel is held, pay now", "Mira Example", 300), msg("Are you there?", "Mira Example", 400))
        assertEquals(listOf("Are you there?"), HelperFilter.incoming(updated).filter(dedupe::first).map { it.text })
    }
}
