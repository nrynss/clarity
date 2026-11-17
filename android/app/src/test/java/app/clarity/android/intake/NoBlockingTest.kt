package app.clarity.android.intake

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * T5.4: nothing in the app's main code blocks a thread on a coroutine. No `runBlocking` appears
 * anywhere under `main/`; every app path calls the suspending `typed` and suspends instead.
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
    fun noRunBlockingInMainCode() {
        val main = repoDir("android/app/src/main/java")
        val uses =
            main.walkTopDown().filter { it.isFile && it.extension == "kt" }.flatMap { f ->
                f.readLines().withIndex().filter { (_, line) -> line.contains("runBlocking {") || line.contains("runBlocking(") }
                    .map { (i, _) -> "${f.relativeTo(main).path}:${i + 1}" }
            }.toList()
        assertEquals(0, uses.size)
    }

    @Test
    fun theAppCallsTheSuspendingTypedWithASender() {
        val activity = File(repoDir("android/app/src/main/java"), "app/clarity/android/intake/IntakeActivity.kt").readText()
        val calls = Regex("""pipeline\.typed\(([^)]*)\)""").findAll(activity).map { it.groupValues[1].split(",").size }.toList()
        assertEquals(listOf(4), calls)
    }
}
