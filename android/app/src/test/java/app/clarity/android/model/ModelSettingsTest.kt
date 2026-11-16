@file:OptIn(PublicPreviewAPI::class)

package app.clarity.android.model

import com.google.firebase.ai.OnDeviceModelOption
import com.google.firebase.ai.type.PublicPreviewAPI
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * T5.3d: release keeps a 30 s timeout and the SDK's default on-device model; only the debug
 * source set raises the timeout to 300 s and asks for the preview model (Nano 4), and only the
 * debug manifest installs those settings. The debug values are checked by reading the source,
 * so this test compiles against either variant.
 */
class ModelSettingsTest {
    private val reserves = ModelConfig.OutputReserves(onDevice = 111, cloud = 999)

    private fun appDir(): File {
        var dir: File? = File("").absoluteFile
        while (dir != null) {
            if (File(dir, "app/src/main/AndroidManifest.xml").isFile) return File(dir, "app")
            if (File(dir, "src/main/AndroidManifest.xml").isFile) return dir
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
    fun releaseKeepsThirtySecondsAndTheSdksDefaultModel() {
        assertEquals(30_000L, ModelStage.DEFAULT_TIMEOUT_MILLIS)
        assertEquals(30_000L, ModelSettings.RELEASE.timeoutMillis)
        assertNull(ModelSettings.RELEASE.onDeviceOption)
        assertEquals("DEFAULT", ModelSettings.RELEASE.optionName)
    }

    @Test
    fun theOnDeviceConfigCarriesTheOptionItIsGiven() {
        assertNull(ModelConfig.onDeviceConfig(reserves).modelOption)
        assertNull(ModelConfig.onDeviceConfig(reserves, ModelSettings.RELEASE.onDeviceOption).modelOption)
        for (o in listOf(OnDeviceModelOption.STABLE, OnDeviceModelOption.PREVIEW, OnDeviceModelOption.PREVIEW_FAST)) {
            val c = ModelConfig.onDeviceConfig(reserves, o)
            assertSame(o, c.modelOption)
            assertEquals(111, c.maxOutputTokens)
        }
    }

    @Test
    fun eachOptionNameRoundTripsAndNothingElseIsAName() {
        val names =
            mapOf(
                "DEFAULT" to null,
                "STABLE" to OnDeviceModelOption.STABLE,
                "PREVIEW" to OnDeviceModelOption.PREVIEW,
                "PREVIEW_FAST" to OnDeviceModelOption.PREVIEW_FAST,
            )
        for ((name, option) in names) {
            assertSame(name, option, ModelSettings.option(name).getOrThrow())
            assertSame(option, ModelSettings.option(" $name\n").getOrThrow())
            assertEquals(name, ModelSettings(1, option).optionName)
        }
        for (bad in listOf("", "preview", "Preview", "NANO4", "PREVIEW FAST", "PREVIEW_FAST_", "full")) {
            assertTrue(bad, ModelSettings.option(bad).isFailure)
        }
    }

    @Test
    fun onlyTheDebugManifestInstallsTheDebugSettings() {
        assertTrue(mergedManifest("debug").contains("DebugModelSettingsInstaller"))
        assertFalse(mergedManifest("release").contains("DebugModelSettingsInstaller"))
    }

    @Test
    fun theDebugSourceSetAsksForThreeHundredSecondsAndNanoFourFast() {
        val src = File(appDir(), "src")
        val debug = File(src, "debug/java/app/clarity/android/model/DebugModelSettings.kt").readText()
        assertTrue(debug.contains("const val TIMEOUT_MILLIS = 300_000L"))
        assertTrue(debug.contains("const val DEFAULT_OPTION = \"PREVIEW_FAST\""))
        assertTrue(debug.contains("VerdictModels.settings = settings"))
        // The debug values live in the debug source set only.
        val holders =
            src.walkTopDown().filter { it.isFile && (it.readText().contains("300_000") || it.readText().contains("DebugModelSettings")) }
                .map { it.relativeTo(src).path.substringBefore(File.separator) }
                .toSet()
        assertEquals(setOf("debug", "test"), holders)
    }
}
