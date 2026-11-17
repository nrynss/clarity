package app.clarity.android.verdict

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FamilyCatalogTest {
    private fun repoFile(relative: String): File {
        var dir: File? = File("").absoluteFile
        while (dir != null) {
            val f = File(dir, relative)
            if (f.exists()) return f
            dir = dir.parentFile
        }
        throw AssertionError("$relative not found above the working directory")
    }

    @Test
    fun theBundledPackNamesEveryFamilyInEnglish() {
        val pack = repoFile("android/app/src/main/res/raw/definitions_v1.json").readText()
        val catalog = FamilyCatalog.parse(pack)
        val ids = Regex("\"id\": \"([a-z0-9-]+)\"").findAll(pack).map { it.groupValues[1] }.toList()
        assertTrue(ids.isNotEmpty())
        assertEquals(ids.size, catalog.size)
        for (id in ids) {
            val words = catalog.lookup(id, "en")
            assertTrue(id, words != null && words.name.isNotEmpty() && words.explanation.isNotEmpty() && words.action.isNotEmpty())
        }
    }

    @Test
    fun anotherLanguageFallsBackToEnglish() {
        val catalog =
            FamilyCatalog.parse(
                """{"families":[{"id":"a","name":{"en":"Name","hi":"Naam"},"explanation":{"en":"Why"},"action":{"en":"Do"}}]}""",
            )
        assertEquals(FamilyText("Naam", "", ""), catalog.lookup("a", "hi"))
        assertEquals(FamilyText("Name", "Why", "Do"), catalog.lookup("a", "ml"))
        assertNull(catalog.lookup("b", "en"))
    }

    @Test
    fun malformedPacksReadAsEmpty() {
        for (pack in listOf(null, "", "x", "[]", "{}", """{"families":{}}""", """{"families":[{"id":1}]}""", """{"families":[""")) {
            assertEquals(pack, 0, FamilyCatalog.parse(pack).size)
        }
    }

    private fun familiesSource(): String {
        var dir: File? = File("").absoluteFile
        while (dir != null) {
            val f = File(dir, "android/app/src/main/java/app/clarity/android/verdict/FamilyCatalog.kt")
            if (f.exists()) return f.readText().substringAfter("object Families")
            dir = dir.parentFile
        }
        throw AssertionError("FamilyCatalog.kt not found above the working directory")
    }

    @Test
    fun theCacheKeyIsTheLoadedPacksOwnVersion() {
        val families = familiesSource()
        // Families.current snapshots one version from the loaded pack's own FFI accessor
        // and uses it for both the cache hit and the cache write. The JVM cannot load the
        // arm64 core `CompiledDefinitions.version()` calls, so pin the wiring at source
        // level; the accessor itself is pinned at runtime in ffi/tests/surface.rs.
        assertTrue(
            "current takes its cache key from the pack-version helper",
            Regex("""val version = packVersion\(\)""").containsMatchIn(families),
        )
        assertTrue(
            "the helper reads the loaded pack's own version",
            Regex("""Definitions\.current\?\.version\(\)\?\.toLong\(\)""").containsMatchIn(families),
        )
        assertTrue(
            "a cache hit compares against that version",
            Regex("""if \(v == version\) return catalog""").containsMatchIn(families),
        )
        assertTrue(
            "the cache is keyed on that version",
            Regex("""cached = version to catalog""").containsMatchIn(families),
        )
    }

    @Test
    fun theRemoteConfigMarkerIsNotTheCacheKey() {
        val families = familiesSource()
        assertFalse(
            "the cache key is not the Remote Config version marker",
            families.contains("val version = Definitions.activeVersion"),
        )
    }

    @Test
    fun theNoPackCaseFallsBackToTheBundledVersion() {
        val families = familiesSource()
        assertTrue(
            "the bundled version is the fallback when no pack is loaded",
            Regex("""Definitions\.current\?\.version\(\)\?\.toLong\(\) \?: BUNDLED_DEFINITIONS_VERSION""")
                .containsMatchIn(families),
        )
    }
}
