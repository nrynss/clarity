package app.clarity.android.intake

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * T5.4: nothing in the app's main code blocks a thread on a coroutine. The one `runBlocking`
 * left is [IntakePipeline]'s two-argument `typed` bridge, kept only for `model/ModelStageTest`
 * (outside T5.4's owns), which no app code calls.
 */
class NoBlockingTest {
    private fun repoDir(relative: String): File {
        var dir: File? = File("").absoluteFile
        while (dir != null) {
            val f = File(dir, relative)
            if (f.isDirectory) return f
            dir = dir.parentFile
        }
        throw AssertionError("$relative not found above the working directory")
    }

    @Test
    fun runBlockingAppearsOnlyInTheTestBridge() {
        val main = repoDir("android/app/src/main/java")
        val uses =
            main.walkTopDown().filter { it.isFile && it.extension == "kt" }.flatMap { f ->
                f.readLines().withIndex().filter { (_, line) -> line.contains("runBlocking {") || line.contains("runBlocking(") }
                    .map { (i, _) -> "${f.relativeTo(main).path}:${i + 1}" }
            }.toList()
        assertEquals(1, uses.size)
        assertEquals(true, uses.single().startsWith("app/clarity/android/intake/IntakePipeline.kt:"))
    }

    @Test
    fun theAppCallsTheSuspendingTypedWithASender() {
        val activity = File(repoDir("android/app/src/main/java"), "app/clarity/android/intake/IntakeActivity.kt").readText()
        val calls = Regex("""pipeline\.typed\(([^)]*)\)""").findAll(activity).map { it.groupValues[1].split(",").size }.toList()
        assertEquals(listOf(4), calls)
    }
}
