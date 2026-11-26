package app.clarity.android.helper

import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.w3c.dom.Element

/**
 * The helper's manifest entries, in the merged debug and release manifests: the listener can be
 * bound only by the system, the tap landing and the bubble's check are private, the bubble's
 * activity can be embedded, and the helper asks for no SMS permission and runs no foreground service (T5.2's ManifestTest forbids the rest).
 */
class HelperManifestTest {
    private val dir = File(requireNotNull(System.getProperty("clarity.manifestDir")) { "manifest dir not set" })

    private fun merged(variant: String): Element {
        val file = File(dir, "$variant/process${variant.replaceFirstChar { it.uppercase() }}MainManifest/AndroidManifest.xml")
        assertTrue("merged $variant manifest missing at ${file.path}", file.isFile)
        return DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(file).documentElement
    }

    private fun Element.all(tag: String): List<Element> {
        val nodes = getElementsByTagName(tag)
        return (0 until nodes.length).map { nodes.item(it) as Element }
    }

    private fun Element.named(tag: String, name: String): Element =
        all(tag).single { it.getAttribute("android:name").let { n -> n == name || "app.clarity.android$n" == name } }

    private val variants = listOf("debug", "release")

    @Test
    fun theListenerCanBeBoundOnlyByTheSystem() {
        for (v in variants) {
            val listener = merged(v).named("service", "app.clarity.android.helper.HelperListener")
            assertEquals(v, "android.permission.BIND_NOTIFICATION_LISTENER_SERVICE", listener.getAttribute("android:permission"))
            val actions = listener.all("action").map { it.getAttribute("android:name") }
            assertEquals(v, listOf("android.service.notification.NotificationListenerService"), actions)
        }
    }

    @Test
    fun theTapLandingAndTheBubbleCheckArePrivateAndTheBubbleCanEmbed() {
        for (v in variants) {
            val root = merged(v)
            val open = root.named("activity", "app.clarity.android.helper.HelperOpenActivity")
            assertEquals(v, "false", open.getAttribute("android:exported"))
            assertEquals(v, 0, open.all("intent-filter").size)
            val bubble = root.named("activity", "app.clarity.android.helper.HelperBubbleActivity")
            assertEquals(v, "false", bubble.getAttribute("android:exported"))
            assertEquals(v, 0, bubble.all("intent-filter").size)
            assertEquals(v, "true", bubble.getAttribute("android:allowEmbedded"))
            assertEquals(v, "true", bubble.getAttribute("android:resizeableActivity"))
            assertEquals(v, "always", bubble.getAttribute("android:documentLaunchMode"))
        }
    }

    @Test
    fun theHelperAsksToPostNotificationsAndReadsNoSms() {
        for (v in variants) {
            val asked = merged(v).all("uses-permission").map { it.getAttribute("android:name") }
            assertTrue(v, "android.permission.POST_NOTIFICATIONS" in asked)
            // No foreground service of the helper's: it never runs the model on its own.
            val helperServices = merged(v).all("service").filter { it.getAttribute("android:name").contains(".helper.") }
            assertTrue(v, helperServices.none { it.hasAttribute("android:foregroundServiceType") })
            assertFalse(v, asked.any { it.contains("SMS") || it == "android.permission.QUERY_ALL_PACKAGES" })
        }
    }
}
