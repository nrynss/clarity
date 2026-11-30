package app.clarity.android.allowlist

import app.clarity.android.auth.AuthGateway
import app.clarity.android.auth.SignedInAccount
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The T5.5a gate, pinned against fakes: no Firebase, no credentials, no live project. Names
 * are invented and numbers undiallable (leading 0). The signed-out case proves that nothing
 * reaches the remote sink; the signed-in case proves that exactly the current document does.
 */
class AllowlistSyncTest {
    private class MemoryStore : AllowlistStore {
        var stored: String? = null
        override fun load(): String? = stored
        override fun save(document: String) {
            stored = document
        }
    }

    private class FakeAuth(var account: SignedInAccount?, var configured: Boolean = true) : AuthGateway {
        override fun currentAccount(): SignedInAccount? = account
        override fun isConfigured(): Boolean = configured
    }

    private class FakeRemote(var ok: Boolean = true) : RemoteAllowlistStore {
        data class Write(val uid: String, val document: Map<String, Any>)

        val writes = mutableListOf<Write>()

        override fun write(uid: String, document: Map<String, Any>): Boolean {
            writes += Write(uid, document)
            return ok
        }
    }

    private fun populated(): AllowlistRepository {
        val repository = AllowlistRepository(MemoryStore())
        repository.addSender("VM-ZEPHBK-S")
        repository.addContact("Asha Nair", "0123456789")
        repository.setTrusted("Ravi Menon", "0987654321")
        return repository
    }

    @Test
    fun signedOutWritesNothing() {
        val remote = FakeRemote()
        val result = AllowlistSync(FakeAuth(null), populated(), remote).sync()
        assertEquals(SyncResult.SkippedSignedOut, result)
        assertTrue("no remote write while signed out", remote.writes.isEmpty())
    }

    @Test
    fun unconfiguredAuthWritesNothingEvenWithAnAccount() {
        val remote = FakeRemote()
        val sync = AllowlistSync(FakeAuth(SignedInAccount("opaque-uid"), configured = false), populated(), remote)
        assertEquals(SyncResult.SkippedUnavailable, sync.sync())
        assertTrue("no remote write when sign-in is unavailable", remote.writes.isEmpty())
    }

    @Test
    fun signedInWritesExactlyTheCurrentAllowlistDocument() {
        val remote = FakeRemote()
        val repository = populated()
        val expected = repository.document().toMap()
        val result = AllowlistSync(FakeAuth(SignedInAccount("opaque-uid-1")), repository, remote).sync()
        assertEquals(SyncResult.Synced, result)
        assertEquals("exactly one write", 1, remote.writes.size)
        val write = remote.writes.single()
        assertEquals("opaque-uid-1", write.uid)
        assertEquals("the whole current document, unchanged", expected, write.document)
        assertEquals(listOf("VM-ZEPHBK-S"), write.document["senders"])
    }

    @Test
    fun aFailedWriteIsReportedAndStillWritesOnlyOnce() {
        val remote = FakeRemote(ok = false)
        val sync = AllowlistSync(FakeAuth(SignedInAccount("opaque-uid-2")), populated(), remote)
        assertEquals(SyncResult.Failed, sync.sync())
        assertEquals(1, remote.writes.size)
    }

    @Test
    fun aPendingRemoteWriteDoesNotHoldTheSyncMonitor() {
        val entered = CountDownLatch(1)
        val release = CountDownLatch(1)
        val calls = AtomicInteger()
        val remote =
            object : RemoteAllowlistStore {
                override fun write(uid: String, document: Map<String, Any>): Boolean {
                    if (calls.incrementAndGet() == 1) {
                        entered.countDown()
                        check(release.await(5, TimeUnit.SECONDS))
                    }
                    return true
                }
            }
        val sync = AllowlistSync(FakeAuth(SignedInAccount("opaque-uid-busy")), populated(), remote)
        val pool = Executors.newFixedThreadPool(2)
        try {
            val first = pool.submit<SyncResult> { sync.sync() }
            assertTrue("the first write reached the fake remote", entered.await(5, TimeUnit.SECONDS))
            val second = pool.submit<SyncResult> { sync.sync() }
            assertEquals("a second sync is not blocked by the pending remote call", SyncResult.Synced, second.get(1, TimeUnit.SECONDS))
            assertEquals(2, calls.get())
            release.countDown()
            assertEquals(SyncResult.Synced, first.get(5, TimeUnit.SECONDS))
        } finally {
            release.countDown()
            pool.shutdownNow()
            assertTrue(pool.awaitTermination(5, TimeUnit.SECONDS))
        }
    }

    @Test
    fun aLaterSyncSendsTheNewCurrentDocumentNotAStaleSnapshot() {
        val remote = FakeRemote()
        val repository = populated()
        val sync = AllowlistSync(FakeAuth(SignedInAccount("opaque-uid-3")), repository, remote)
        sync.sync()
        repository.addSender("KVRGAS")
        sync.sync()
        assertEquals(2, remote.writes.size)
        assertEquals(listOf("VM-ZEPHBK-S", "KVRGAS"), remote.writes[1].document["senders"])
    }
}
