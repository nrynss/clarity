package app.clarity.android.definitions

import android.util.Log
import app.clarity.android.RemoteConfigOutcome
import app.clarity.ffi.CompiledDefinitions
import app.clarity.ffi.NoHandle
import java.io.IOException
import java.util.IdentityHashMap
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * One fetch-and-apply round of the delivery path, on the JVM: Remote Config's fetch and its
 * activated values are the two fakes below, and the provider is the real one (its loader
 * and version seam are faked for the same reason as [DefinitionsProviderTest]: the JVM
 * cannot load the arm64 core).
 *
 * The point of these tests is the round's order. A fetch that fails offline must still hand
 * Remote Config's already-activated pack to the provider, or a process that starts without
 * a network runs the bundled pack instead of the one an earlier run adopted; a process that
 * stays alive must adopt the result of a later round; a read that fails keeps the current
 * pack; and a slow, older round that finishes last must not replace a newer pack.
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
        private val versions = IdentityHashMap<CompiledDefinitions, Long>()
        private val loader: (String) -> CompiledDefinitions = { json ->
            asked += json
            val defs = CompiledDefinitions(NoHandle)
            versions[defs] = Json.parseToJsonElement(json).jsonObject.getValue("version").jsonPrimitive.long
            defs
        }
        val provider = DefinitionsProvider(loader, { _, _ -> }, { defs -> versions[defs] ?: error("unknown pack") })
    }

    /** Remote Config as the round sees it: a fetch that may fail, and activated values. */
    private class Remote {
        var failure: Exception? = null
        var activatedPack = ""
        var activatedVersion = 0L
        var fetches = 0

        suspend fun fetch(): RemoteConfigOutcome {
            fetches++
            failure?.let { throw it }
            return RemoteConfigOutcome(
                activated = activatedVersion != 0L,
                lastFetchStatus = 1,
                definitionsVersion = activatedVersion,
                packLength = activatedPack.length,
            )
        }

        fun read(): Pair<String, Long> = activatedPack to activatedVersion
    }

    private val warnings = mutableListOf<String?>()
    private fun logSpy(priority: Int, message: String) {
        if (priority == Log.WARN) warnings += message
    }

    private fun refresh(store: Store, remote: Remote): RefreshRound =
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

        val round = refresh(store, remote)

        assertNull("the fetch failed", round.fetch)
        assertEquals("IOException", round.fetchFailure)
        assertNotNull("a failed fetch must still hand over the activated pack", round.pack)
        assertEquals(Decision.ADOPTED, round.pack!!.decision)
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

        val round = refresh(store, remote)

        assertEquals(Decision.EMPTY, round.pack?.decision)
        assertEquals(bundled, store.provider.current)
        assertEquals(DefinitionsProvider.NO_VERSION, store.provider.activeVersion)
    }

    @Test
    fun aFailedReadKeepsTheCurrentPack() {
        val store = Store()
        store.provider.adoptBundled(bundledPack)
        val bundled = store.provider.current
        val remote = Remote().apply { activatedPack = fetchedPack; activatedVersion = 2 }

        val round =
            runBlocking {
                DefinitionsRefresher(store.provider, ::logSpy).refresh(
                    fetch = { remote.fetch() },
                    read = { throw IOException("config unreadable") },
                )
            }

        assertNotNull("the fetch succeeded", round.fetch)
        assertNull("nothing was applied", round.pack)
        assertSame("the current pack is kept", bundled, store.provider.current)
        assertEquals(DefinitionsProvider.NO_VERSION, store.provider.activeVersion)
        assertTrue(warnings.any { it.orEmpty().contains("apply failed") })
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
        assertEquals(Decision.ADOPTED, refresh(store, remote).pack?.decision)
        assertEquals(2L, store.provider.activeVersion)

        remote.activatedPack = newerPack
        remote.activatedVersion = 3
        assertEquals(Decision.ADOPTED, refresh(store, remote).pack?.decision)
        assertEquals(3L, store.provider.activeVersion)
        assertEquals(listOf(bundledPack, fetchedPack, newerPack), store.asked)
    }

    @Test
    fun aSlowOlderRoundThatFinishesLastDoesNotReplaceANewerPack() {
        val store = Store()
        store.provider.adoptBundled(bundledPack)
        val older = Remote().apply { activatedPack = fetchedPack; activatedVersion = 2 }
        val newer = Remote().apply { activatedPack = newerPack; activatedVersion = 3 }
        val olderMayRead = CompletableDeferred<Unit>()
        val refresher = DefinitionsRefresher(store.provider, { _, _ -> })

        runBlocking {
            val slow =
                async {
                    refresher.refresh(fetch = { older.fetch() }, read = { olderMayRead.await(); older.read() })
                }
            while (older.fetches == 0) delay(5)

            // The newer round completes while the older one is still waiting for its read.
            val fast = refresher.refresh(fetch = { newer.fetch() }, read = { newer.read() })
            assertEquals(Decision.ADOPTED, fast.pack?.decision)
            assertEquals(3L, store.provider.activeVersion)

            olderMayRead.complete(Unit)
            val late = slow.await()
            assertEquals("a late older round is refused", Decision.SKIPPED_OLDER, late.pack?.decision)
        }
        assertEquals(3L, store.provider.activeVersion)
        assertEquals(listOf(bundledPack, newerPack, fetchedPack), store.asked)
    }
}
