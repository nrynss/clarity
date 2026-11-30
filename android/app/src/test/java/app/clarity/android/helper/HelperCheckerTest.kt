package app.clarity.android.helper

import app.clarity.android.intake.IntakeResult
import app.clarity.android.intake.IntakeSource
import app.clarity.android.intake.Provisional
import app.clarity.android.intake.TextEngine
import app.clarity.android.model.ModelRecord
import app.clarity.ffi.Reason
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The helper's automatic scan on a fake engine (the JVM cannot load the core): the message goes
 * through the intake path with its engine identity, while display text stays separate, and the
 * helper never asks the model on its own. No real message is sent.
 */
class HelperCheckerTest {
    /** A fake engine: [floor] and [stage] are the scan's; reaching the model stage is counted. */
    private class Engine(val stage: Stage, val floor: Verdict, val families: List<String> = emptyList()) : TextEngine {
        var modelCalls = 0
        val seen = mutableListOf<Pair<String, String?>>()

        override fun judge(source: IntakeSource, text: String): IntakeResult = throw AssertionError("the helper uses check")

        override suspend fun check(source: IntakeSource, text: String, sender: String?, onFloor: (Provisional) -> Unit): IntakeResult {
            assertEquals(IntakeSource.SHARED_TEXT, source)
            seen += text to sender
            if (stage == Stage.NEEDS_MODEL) {
                onFloor(Provisional(source, text, floor, Reason.RISK_SIGNALS, families, sender, null))
                modelCalls++
            }
            return IntakeResult(source, text, floor, floor, stage, Reason.RISK_SIGNALS, families, ModelRecord.NOT_NEEDED, sender)
        }
    }

    private val message = Incoming("app.example.chat", null, "Your parcel is held.​ Pay the fee now", "  Mira Example  ")

    @Test
    fun theMessageTakesTheIntakePathWithItsEngineIdentityAsTheFrom() = runBlocking {
        val engine = Engine(Stage.SETTLED, Verdict.FAKE)
        HelperChecker(engine).scan(message, bubblesOn = true)
        // Normalised as any intake text (the zero-width space removed); a chat display name is not a From.
        assertEquals(listOf("Your parcel is held. Pay the fee now" to null), engine.seen)
    }

    @Test
    fun aChatDisplayNameNeverReachesTheEngineAsAnIdentity() = runBlocking {
        val text = "Your statement is ready: https://statement.example/s"
        val facts =
            NotificationFacts(
                "app.example.chat",
                null,
                false,
                messagingStyle = true,
                messages = listOf(FactMessage(text, "ZEPHBK", fromSelf = false, time = 1)),
            )
        val incoming = requireNotNull(HelperFilter.newest(facts, smsApp = false))
        val engine = Engine(Stage.SETTLED, Verdict.ASK)

        HelperChecker(engine).scan(incoming, bubblesOn = true)

        assertEquals("ZEPHBK", incoming.displaySender)
        assertEquals(listOf(text to null), engine.seen)
    }

    @Test
    fun anSmsRawHeaderReachesTheEngineButASavedContactNameDoesNot() = runBlocking {
        val text = "Your statement is ready: https://statement.example/s"
        val facts =
            NotificationFacts(
                "app.example.sms",
                null,
                false,
                messagingStyle = true,
                messages = listOf(FactMessage(text, "AX-ZEPHBK-S", fromSelf = false, time = 1)),
            )
        val raw = requireNotNull(HelperFilter.newest(facts, smsApp = true))
        val engine = Engine(Stage.SETTLED, Verdict.ASK)

        HelperChecker(engine).scan(raw, bubblesOn = true)

        assertEquals("AX-ZEPHBK-S", raw.displaySender)
        assertEquals(listOf(text to "AX-ZEPHBK-S"), engine.seen)

        val named = requireNotNull(HelperFilter.newest(facts.copy(messages = listOf(FactMessage(text, "Zeph Bk", false, 1))), smsApp = true))
        val namedEngine = Engine(Stage.SETTLED, Verdict.ASK)
        HelperChecker(namedEngine).scan(named, bubblesOn = true)
        assertEquals("Zeph Bk", named.displaySender)
        assertEquals(listOf(text to null), namedEngine.seen)
    }

    @Test
    fun aSettledFakeWarnsAtOnceWithItsFamily() = runBlocking {
        val d = HelperChecker(Engine(Stage.SETTLED, Verdict.FAKE, listOf("parcel-fee"))).scan(message, bubblesOn = true)
        assertEquals(Warning.FAKE, d.warning)
        assertEquals(listOf("parcel-fee"), d.families)
        assertEquals(Verdict.FAKE, d.result?.verdict)
    }

    @Test
    fun warningSignsOfferABubbleAndTheModelIsNeverAskedAutomatically() = runBlocking {
        val engine = Engine(Stage.NEEDS_MODEL, Verdict.ASK, listOf("unverified-contact"))
        val d = HelperChecker(engine).scan(message, bubblesOn = true)
        assertEquals(Warning.BUBBLE, d.warning)
        assertEquals(0, engine.modelCalls)
        assertNull(d.result)
        assertEquals(Verdict.ASK, d.floor)
        assertEquals(Stage.NEEDS_MODEL, d.stage)
        assertEquals(listOf("unverified-contact"), d.families)
    }

    @Test
    fun whereBubblesAreOffTheSameMessageGetsTapToCheck() = runBlocking {
        val engine = Engine(Stage.NEEDS_MODEL, Verdict.ASK)
        assertEquals(Warning.TAP_TO_CHECK, HelperChecker(engine).scan(message, bubblesOn = false).warning)
        assertEquals(0, engine.modelCalls)
    }

    @Test
    fun noWarningSignsOrATrustedSendersPlainMessageGetNothing() = runBlocking {
        for (sender in listOf("AX-ZEPHBK-S", "0123456789")) {
            val engine = Engine(Stage.NEEDS_MODEL, Verdict.REAL)
            val d = HelperChecker(engine).scan(message.copy(sender = sender), bubblesOn = true)
            assertEquals(Warning.NONE, d.warning)
            assertEquals(0, engine.modelCalls)
        }
    }

    @Test
    fun anEmptyMessageIsNeverJudged() = runBlocking {
        val engine = Engine(Stage.SETTLED, Verdict.FAKE)
        val d = HelperChecker(engine).scan(message.copy(text = "​  "), bubblesOn = true)
        assertEquals(Warning.NONE, d.warning)
        assertTrue(engine.seen.isEmpty())
    }
}
