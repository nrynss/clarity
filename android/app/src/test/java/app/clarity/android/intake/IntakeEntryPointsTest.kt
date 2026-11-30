package app.clarity.android.intake

import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.w3c.dom.Element

/** T5.8: the text-selection entry and the clipboard tile's intent. */
class IntakeEntryPointsTest {
    private val process = IntakeParser.ACTION_PROCESS_TEXT

    private fun req(action: String?, mime: String?, text: CharSequence?) = IntakeRequest(action, mime, text, emptyList())

    @Test
    fun selectedTextIsNormalisedLikeAPaste() {
        val input = IntakeParser.parse(req(process, "text/plain", "  Your parcel is held\r\n\r\n\r\n\r\npay at http://fee.example/x  "))
        assertEquals(IntakeInput.Text("Your parcel is held\n\npay at http://fee.example/x"), input)
    }

    @Test
    fun selectionWithoutAMimeTypeIsStillText() {
        // The system sets the type from the manifest filter, but a sender may leave it off.
        assertEquals(IntakeInput.Text("hi"), IntakeParser.parse(req(process, null, "hi")))
        assertEquals(IntakeInput.Text("hi"), IntakeParser.parse(req(process, "text/plain; charset=utf-8", "hi")))
    }

    @Test
    fun emptySelectionIsEmpty() {
        assertEquals(IntakeInput.Rejected(Rejection.EMPTY), IntakeParser.parse(req(process, "text/plain", null)))
        assertEquals(IntakeInput.Rejected(Rejection.EMPTY), IntakeParser.parse(req(process, "text/plain", " \n​ ")))
    }

    @Test
    fun selectionOfOtherTypesIsUnsupported() {
        assertEquals(IntakeInput.Rejected(Rejection.UNSUPPORTED), IntakeParser.parse(req(process, "image/png", "x")))
    }

    @Test
    fun longSelectionIsCapped() {
        val input = IntakeParser.parse(req(process, "text/plain", "x".repeat(TextNormaliser.MAX_CHARS + 50)))
        assertEquals(TextNormaliser.MAX_CHARS, (input as IntakeInput.Text).text.length)
    }

    @Test
    fun onlyTheTilesActionIsAClipboardCheck() {
        assertTrue(IntakeParser.isClipboardCheck(IntakeParser.ACTION_CHECK_CLIPBOARD))
        assertFalse(IntakeParser.isClipboardCheck(process))
        assertFalse(IntakeParser.isClipboardCheck(IntakeParser.ACTION_SEND))
        assertFalse(IntakeParser.isClipboardCheck(null))
        // It carries no text, so as a parse it is unsupported rather than a way to inject text.
        assertEquals(
            IntakeInput.Rejected(Rejection.UNSUPPORTED),
            IntakeParser.parse(req(IntakeParser.ACTION_CHECK_CLIPBOARD, "text/plain", "x")),
        )
    }

    @Test
    fun clipboardAndSelectionEntriesNeverReuseATypedSender() {
        val from = "  AX-ZEPHBK-S  "
        assertNull(SenderEntry.CLIPBOARD.sender(from))
        assertNull(SenderEntry.TEXT_SELECTION.sender(from))
        assertEquals("AX-ZEPHBK-S", SenderEntry.CHECK.sender(from))
        assertEquals("AX-ZEPHBK-S", SenderEntry.DEBRIEF.sender(from))
        assertNull(SenderEntry.CHECK.sender("   "))
    }

    @Test
    fun clipboardAndSelectionClearTheSenderWhenTheyReplaceTheMessage() {
        var dir = File("").absoluteFile
        var source: File? = null
        while (dir != null) {
            source = File(dir, "android/app/src/main/java/app/clarity/android/intake/IntakeActivity.kt").takeIf { it.isFile }
            if (source != null) break
            dir = dir.parentFile ?: break
        }
        val code = requireNotNull(source).readText()
        for ((name, next) in listOf("private fun checkClipboard()" to "override fun onDestroy()", "private fun processText(" to "private fun prefill(")) {
            val body = code.substringAfter(name).substringBefore(next)
            val clear = body.indexOf("fromField.setText(\"\")")
            val check = body.indexOf("typed(")
            assertTrue("$name clears From", clear >= 0)
            assertTrue("$name clears From before checking", clear < check)
        }
    }

    @Test
    fun manifestDeclaresTheSelectionAliasAndTheTileWithoutAskingForAnything() {
        val dir = File(requireNotNull(System.getProperty("clarity.manifestDir")) { "manifest dir not set" })
        for (variant in listOf("debug", "release")) {
            val file = File(dir, "$variant/process${variant.replaceFirstChar { it.uppercase() }}MainManifest/AndroidManifest.xml")
            assertTrue(file.isFile)
            val root = DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(file).documentElement
            fun all(tag: String) = (0 until root.getElementsByTagName(tag).length).map { root.getElementsByTagName(tag).item(it) as Element }

            val alias = all("activity-alias").single { it.getAttribute("android:name").endsWith("CheckSelection") }
            assertTrue(alias.getAttribute("android:targetActivity").endsWith("IntakeActivity"))
            val actions = (0 until alias.getElementsByTagName("action").length).map { (alias.getElementsByTagName("action").item(it) as Element).getAttribute("android:name") }
            assertEquals(listOf(process), actions)

            val tile = all("service").single { it.getAttribute("android:name").endsWith("ClipboardTileService") }
            assertEquals("android.permission.BIND_QUICK_SETTINGS_TILE", tile.getAttribute("android:permission"))

            val asked = all("uses-permission").map { it.getAttribute("android:name") }
            assertFalse("$variant asks for the tile's bind permission", asked.any { it.endsWith("BIND_QUICK_SETTINGS_TILE") })
            assertFalse("$variant asks for a clipboard permission", asked.any { it.contains("CLIP") })
        }
    }
}
