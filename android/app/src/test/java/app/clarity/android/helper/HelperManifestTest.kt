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
 * bound only by the system, the tap landing and the keep-alive service are private, and the
 * helper asks for no SMS permission (T5.2's ManifestTest forbids the rest).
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
    fun theTapLandingAndTheKeepAliveServiceArePrivate() {
        for (v in variants) {
            val root = merged(v)
            val open = root.named("activity", "app.clarity.android.helper.HelperOpenActivity")
            assertEquals(v, "false", open.getAttribute("android:exported"))
            assertEquals(v, 0, open.all("intent-filter").size)
            val keepAlive = root.named("service", "app.clarity.android.helper.HelperKeepAliveService")
            assertEquals(v, "false", keepAlive.getAttribute("android:exported"))
            assertEquals(v, "shortService", keepAlive.getAttribute("android:foregroundServiceType"))
        }
    }

    @Test
    fun theHelperAsksToPostNotificationsAndReadsNoSms() {
        for (v in variants) {
            val asked = merged(v).all("uses-permission").map { it.getAttribute("android:name") }
            assertTrue(v, "android.permission.POST_NOTIFICATIONS" in asked)
            assertTrue(v, "android.permission.FOREGROUND_SERVICE" in asked)
            assertFalse(v, asked.any { it.contains("SMS") || it == "android.permission.QUERY_ALL_PACKAGES" })
        }
    }
}
