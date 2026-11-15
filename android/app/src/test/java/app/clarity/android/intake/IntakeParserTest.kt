package app.clarity.android.intake

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class IntakeParserTest {
    private val send = IntakeParser.ACTION_SEND
    private val many = IntakeParser.ACTION_SEND_MULTIPLE

    private fun req(action: String?, mime: String?, text: CharSequence? = null, vararg streams: String) =
        IntakeRequest(action, mime, text, streams.toList())

    @Test
    fun textShareBecomesNormalisedText() {
        val input = IntakeParser.parse(req(send, "text/plain", "  Hello Asha\r\n\r\n\r\n\r\nvisit http://pay.example/x  "))
        assertEquals(IntakeInput.Text("Hello Asha\n\nvisit http://pay.example/x"), input)
    }

    @Test
    fun textShareWithCharsetParameterIsStillText() {
        val input = IntakeParser.parse(req(send, "text/plain; charset=utf-8", "hi"))
        assertEquals(IntakeInput.Text("hi"), input)
    }

    @Test
    fun imageShareBecomesOneImage() {
        val input = IntakeParser.parse(req(send, "image/png", null, "content://sender.example/a.png"))
        assertEquals(IntakeInput.Images(listOf("content://sender.example/a.png"), ""), input)
    }

    @Test
    fun imageShareKeepsItsCaption() {
        val input = IntakeParser.parse(req(send, "image/jpeg", " look at this ", "content://sender.example/a.jpg"))
        assertEquals(IntakeInput.Images(listOf("content://sender.example/a.jpg"), "look at this"), input)
    }

    @Test
    fun singleSendReadsOnlyTheFirstImage() {
        val input = IntakeParser.parse(req(send, "image/png", null, "content://s.example/1", "content://s.example/2"))
        assertEquals(IntakeInput.Images(listOf("content://s.example/1"), ""), input)
    }

    @Test
    fun multipleImagesAreKeptInOrderUpToTheCap() {
        val uris = (1..IntakeParser.MAX_IMAGES + 3).map { "content://s.example/$it" }
        val input = IntakeParser.parse(IntakeRequest(many, "image/*", null, uris))
        assertEquals(IntakeInput.Images(uris.take(IntakeParser.MAX_IMAGES), ""), input)
    }

    @Test
    fun emptyOrBlankTextIsEmpty() {
        assertEquals(IntakeInput.Rejected(Rejection.EMPTY), IntakeParser.parse(req(send, "text/plain", null)))
        assertEquals(IntakeInput.Rejected(Rejection.EMPTY), IntakeParser.parse(req(send, "text/plain", " \n​  ")))
    }

    @Test
    fun imageShareWithoutAStreamIsEmpty() {
        assertEquals(IntakeInput.Rejected(Rejection.EMPTY), IntakeParser.parse(req(send, "image/png", "caption only")))
        assertEquals(IntakeInput.Rejected(Rejection.EMPTY), IntakeParser.parse(IntakeRequest(many, "image/*", null, listOf(" "))))
    }

    @Test
    fun otherShapesAreUnsupported() {
        val unsupported = IntakeInput.Rejected(Rejection.UNSUPPORTED)
        assertEquals(unsupported, IntakeParser.parse(req(send, "application/pdf", null, "content://s.example/a.pdf")))
        assertEquals(unsupported, IntakeParser.parse(req(send, null, "text")))
        assertEquals(unsupported, IntakeParser.parse(req(many, "text/plain", "a")))
        assertEquals(unsupported, IntakeParser.parse(req("android.intent.action.VIEW", "text/plain", "a")))
        assertEquals(unsupported, IntakeParser.parse(req(null, null)))
    }

    @Test
    fun normaliserRemovesNoiseAndCaps() {
        assertEquals("a b\nc", TextNormaliser.normalise("a   b\r\n​c‏ "))
        assertEquals("", TextNormaliser.normalise(" \t\n "))
        val long = TextNormaliser.normalise("x".repeat(TextNormaliser.MAX_CHARS + 500))
        assertTrue(long.length == TextNormaliser.MAX_CHARS)
        assertEquals("a\n\nb", TextNormaliser.normalise("a\n \n \n \n b"))
    }
}
