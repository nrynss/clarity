package app.clarity.android.verdict

import java.io.File
import org.junit.Assert.assertEquals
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
}
