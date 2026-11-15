package app.clarity.android.intake

import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.w3c.dom.Element

/**
 * Reads the merged manifests of the debug and the release build (the build script makes
 * the unit-test task produce both first): what ships is what the libraries merge in, not
 * only what this app declares.
 */
class ManifestTest {
    private val dir = File(requireNotNull(System.getProperty("clarity.manifestDir")) { "manifest dir not set" })

    private fun merged(variant: String): Element {
        val file = File(dir, "$variant/process${variant.replaceFirstChar { it.uppercase() }}MainManifest/AndroidManifest.xml")
        assertTrue("merged $variant manifest missing at ${file.path}", file.isFile)
        return DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(file).documentElement
    }

    private fun Element.names(tag: String): List<String> =
        (0 until getElementsByTagName(tag).length).map {
            (getElementsByTagName(tag).item(it) as Element).getAttribute("android:name")
        }

    private val forbidden =
        listOf(
            "READ_SMS", "RECEIVE_SMS", "SEND_SMS", "RECEIVE_MMS", "RECEIVE_WAP_PUSH", "READ_CALL_LOG",
            "WRITE_CALL_LOG", "READ_PHONE_STATE", "READ_PHONE_NUMBERS", "CALL_PHONE", "ANSWER_PHONE_CALLS",
            "PROCESS_OUTGOING_CALLS", "RECORD_AUDIO", "WRITE_CONTACTS", "GET_ACCOUNTS",
            "READ_EXTERNAL_STORAGE", "WRITE_EXTERNAL_STORAGE", "MANAGE_EXTERNAL_STORAGE",
            "READ_MEDIA_IMAGES", "READ_MEDIA_VIDEO", "READ_MEDIA_AUDIO", "READ_MEDIA_VISUAL_USER_SELECTED",
        )

    // T5.5's contacts picker reads contacts in context; of the contact and account family
    // only READ_CONTACTS may be asked (pinned below), and no SMS, call, audio or storage
    // permission ever.
    private val contactsRead = "android.permission.READ_CONTACTS"

    @Test
    fun noSensitivePermissionInDebugOrRelease() {
        for (variant in listOf("debug", "release")) {
            val root = merged(variant)
            val asked = root.names("uses-permission") + root.names("uses-permission-sdk-23")
            for (permission in asked) {
                for (bad in forbidden) {
                    assertFalse("$variant requests $permission", permission.endsWith(".$bad"))
                }
            }
            assertTrue("$variant does not request READ_CONTACTS", contactsRead in asked)
        }
    }

    @Test
    fun theShareTargetIsDeclaredInBothVariants() {
        for (variant in listOf("debug", "release")) {
            val activities = merged(variant).getElementsByTagName("activity")
            val intake =
                (0 until activities.length).map { activities.item(it) as Element }
                    .single { it.getAttribute("android:name").endsWith(".intake.IntakeActivity") }
            val filters = intake.getElementsByTagName("intent-filter")
            val shapes =
                (0 until filters.length).map { f ->
                    val filter = filters.item(f) as Element
                    val actions = filter.getElementsByTagName("action")
                    val data = filter.getElementsByTagName("data")
                    (0 until actions.length).map { (actions.item(it) as Element).getAttribute("android:name") } to
                        (0 until data.length).map { (data.item(it) as Element).getAttribute("android:mimeType") }
                }
            assertTrue(variant, (listOf("android.intent.action.SEND") to listOf("text/plain", "image/*")) in shapes)
            assertTrue(variant, (listOf("android.intent.action.SEND_MULTIPLE") to listOf("image/*")) in shapes)
            assertEquals(variant, "true", intake.getAttribute("android:exported"))
        }
    }
}
