package app.clarity.android.model

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The raw-answer capture (T5.3b) is debug-only: its code, its installer and the device-shape
 * registration live in `src/debug/`, the release manifest has no installer, and nothing in
 * `src/main/` or `src/release/` names the capture or writes a reply anywhere.
 */
class RawAnswerCaptureScopeTest {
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

    private fun mergedManifest(variant: String): String {
        val dir = File(requireNotNull(System.getProperty("clarity.manifestDir")) { "manifest dir not set" })
        val file = File(dir, "$variant/process${variant.replaceFirstChar { it.uppercase() }}MainManifest/AndroidManifest.xml")
        assertTrue("merged $variant manifest missing", file.isFile)
        return file.readText()
    }

    @Test
    fun onlyTheDebugManifestInstallsTheCapture() {
        assertTrue(mergedManifest("debug").contains("RawAnswerCaptureInstaller"))
        assertFalse(mergedManifest("release").contains("RawAnswerCaptureInstaller"))
    }

    @Test
    fun theCaptureCodeIsOnlyInTheDebugSourceSet() {
        val src = File(appDir(), "src")
        val holders =
            src.walkTopDown().filter { it.isFile && it.readText().contains("RawAnswerCapture") }
                .map { it.relativeTo(src).path.substringBefore(File.separator) }
                .toSet()
        // The capture's own source and manifest are in debug; this test names it from test.
        assertEquals(setOf("debug", "test"), holders)
    }
}
