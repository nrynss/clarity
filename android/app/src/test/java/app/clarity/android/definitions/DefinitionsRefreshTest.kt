package app.clarity.android.definitions

import android.util.Log
import app.clarity.ffi.CompiledDefinitions
import app.clarity.ffi.NoHandle
import java.io.IOException
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * One fetch-and-apply round of the delivery path, on the JVM: Remote Config's fetch and its
 * activated values are the two fakes below, and the provider the real one (its loader is
 * faked for the same reason as [DefinitionsProviderTest]: the JVM cannot load the arm64
 * core).
 *
 * The point of these tests is the round's order. A fetch that fails offline must still hand
 * Remote Config's already-activated pack to the provider, or a process that starts without
 * a network runs the bundled pack instead of the one an earlier run adopted; and a process
 * that stays alive must adopt the result of a later round.
 */
class DefinitionsRefreshTest {
    private val bundledPack =
        """{"schema":1,"version":1,"generated_by":"gemini-4-carbon","families":[{"id":"gas-water-cut"}]}"""
    private val fetchedPack =
        """{"schema":1,"version":2,"generated_by":"gemini-4-carbon","families":[{"id":"courier-fee"},{"id":"gas-water-cut"}]}"""
    private val newerPack =
        """{"schema":1,"version":3,"generated_by":"gemini-4-carbon","families":[{"id":"courier-fee"},{"id":"gas-water-cut"},{"id":"tax-refund"}]}"""

    /** A provider whose loader accepts every pack and records what it was asked to load. */
    private class Store {
        val asked = mutableListOf<String>()
        val provider = DefinitionsProvider(
            load = { json ->
                asked += json
                CompiledDefinitions(NoHandle)
            },
            log = { _, _ -> },
        )
    }

    /** Remote Config as the round sees it: a fetch that may fail, and activated values. */
    private class Remote {
        var failure: Exception? = null
        var activatedPack = ""
        var activatedVersion = 0L
        var fetches = 0

        suspend fun fetch() {
            fetches++
            failure?.let { throw it }
        }

        fun read(): Pair<String, Long> = activatedPack to activatedVersion
    }

    private val warnings = mutableListOf<String?>()
    private fun logSpy(priority: Int, message: String) {
        if (priority == Log.WARN) warnings += message
    }

    private fun refresh(store: Store, remote: Remote): PackOutcome? =
        runBlocking {
            DefinitionsRefresher(store.provider, ::logSpy).refresh(fetch = { remote.fetch() }, read = { remote.read() })
        }

    @Test
    fun anOfflineStartAdoptsThePackActivatedOnAnEarlierRun() {
        val store = Store()
        store.provider.adoptBundled(bundledPack)
        val remote =
            Remote().apply {
                failure = IOException("offline")
                activatedPack = fetchedPack
                activatedVersion = 2
            }

        val out = refresh(store, remote)

        assertNotNull("a failed fetch must still hand over the activated pack", out)
        assertEquals(Decision.ADOPTED, out!!.decision)
        assertEquals(2L, store.provider.activeVersion)
        assertEquals(listOf(bundledPack, fetchedPack), store.asked)
        assertEquals(1, warnings.size)
        assertTrue(warnings.single().orEmpty().contains("applying what is already activated"))
    }

    @Test
    fun aFailedFetchWithNothingActivatedKeepsTheBundledPack() {
        val store = Store()
        store.provider.adoptBundled(bundledPack)
        val bundled = store.provider.current
        val remote = Remote().apply { failure = IOException("offline") }

        val out = refresh(store, remote)

        assertEquals(Decision.EMPTY, out?.decision)
        assertEquals(bundled, store.provider.current)
        assertEquals(DefinitionsProvider.NO_VERSION, store.provider.activeVersion)
    }

    @Test
    fun theRefreshTriggerCoversAFirstOpenAndAReminderTap() {
        assertTrue(DefinitionsRefresh.wanted(firstOpenOfDay = true, fromReminder = false))
        assertTrue(DefinitionsRefresh.wanted(firstOpenOfDay = false, fromReminder = true))
        assertTrue(DefinitionsRefresh.wanted(firstOpenOfDay = true, fromReminder = true))
        assertFalse(DefinitionsRefresh.wanted(firstOpenOfDay = false, fromReminder = false))
    }

    @Test
    fun aLaterRoundInTheSameProcessAdoptsTheNewerPack() {
        val store = Store()
        store.provider.adoptBundled(bundledPack)
        val remote = Remote().apply { activatedPack = fetchedPack; activatedVersion = 2 }
        assertEquals(Decision.ADOPTED, refresh(store, remote)?.decision)
        assertEquals(2L, store.provider.activeVersion)

        remote.activatedPack = newerPack
        remote.activatedVersion = 3
        assertEquals(Decision.ADOPTED, refresh(store, remote)?.decision)
        assertEquals(3L, store.provider.activeVersion)
        assertEquals(listOf(bundledPack, fetchedPack, newerPack), store.asked)
    }
}
