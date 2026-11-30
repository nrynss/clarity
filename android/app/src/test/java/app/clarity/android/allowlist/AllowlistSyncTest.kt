package app.clarity.android.allowlist

import app.clarity.android.auth.AuthGateway
import app.clarity.android.auth.SignedInAccount
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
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

    private class FakeAuth(
        @Volatile var account: SignedInAccount?,
        @Volatile var configured: Boolean = true,
    ) : AuthGateway {
        override fun currentAccount(): SignedInAccount? = account
        override fun isConfigured(): Boolean = configured
    }

    private class FakeRemote(var result: AllowlistWriteResult = AllowlistWriteResult.SYNCED) : RemoteAllowlistStore {
        data class Write(val uid: String, val document: Map<String, Any>)

        val writes = mutableListOf<Write>()

        override fun write(uid: String, document: Map<String, Any>): AllowlistWriteResult {
            writes += Write(uid, document)
            return result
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
        val remote = FakeRemote(result = AllowlistWriteResult.FAILED)
        val sync = AllowlistSync(FakeAuth(SignedInAccount("opaque-uid-2")), populated(), remote)
        assertEquals(SyncResult.Failed, sync.sync())
        assertEquals(1, remote.writes.size)
    }

    @Test
    fun aQueuedRemoteWriteIsReportedAsQueued() {
        val remote = FakeRemote(result = AllowlistWriteResult.QUEUED)
        val sync = AllowlistSync(FakeAuth(SignedInAccount("opaque-uid-queued")), populated(), remote)
        assertEquals(SyncResult.Queued, sync.sync())
        assertEquals(1, remote.writes.size)
    }

    @Test
    fun aPendingRemoteWriteDoesNotHoldTheSyncMonitor() {
        val entered = CountDownLatch(1)
        val release = CountDownLatch(1)
        val writes = CopyOnWriteArrayList<Map<String, Any>>()
        val remote =
            object : RemoteAllowlistStore {
                override fun write(uid: String, document: Map<String, Any>): AllowlistWriteResult {
                    writes += document
                    if (writes.size == 1) {
                        entered.countDown()
                        check(release.await(5, TimeUnit.SECONDS))
                    }
                    return AllowlistWriteResult.SYNCED
                }
            }
        val repository = populated()
        val sync = AllowlistSync(FakeAuth(SignedInAccount("opaque-uid-busy")), repository, remote)
        val pool = Executors.newFixedThreadPool(2)
        try {
            val first = pool.submit<SyncResult> { sync.sync() }
            assertTrue("the first write reached the fake remote", entered.await(5, TimeUnit.SECONDS))
            repository.addSender("KVRGAS")
            val second = pool.submit<SyncResult> { sync.sync() }
            assertEquals("a later edit queues without waiting for remote I/O", SyncResult.Queued, second.get(1, TimeUnit.SECONDS))
            release.countDown()
            assertEquals(SyncResult.Synced, first.get(5, TimeUnit.SECONDS))
            assertEquals(2, writes.size)
            assertEquals(listOf("VM-ZEPHBK-S", "KVRGAS"), writes.last()["senders"])
        } finally {
            release.countDown()
            pool.shutdownNow()
            assertTrue(pool.awaitTermination(5, TimeUnit.SECONDS))
        }
    }

    @Test
    fun anOlderSnapshotNeverLandsLastWhenANewerSyncFinishesFirst() {
        val repository = populated()
        val oldCaptured = CountDownLatch(1)
        val resumeOld = CountDownLatch(1)
        val snapshots = AtomicInteger()
        val writes = CopyOnWriteArrayList<Map<String, Any>>()
        val remote =
            object : RemoteAllowlistStore {
                override fun write(uid: String, document: Map<String, Any>): AllowlistWriteResult {
                    writes += document
                    return AllowlistWriteResult.SYNCED
                }
            }
        val sync =
            AllowlistSync(
                FakeAuth(SignedInAccount("opaque-uid-order")),
                repository,
                remote,
                snapshot = {
                    val document = repository.document().toMap()
                    if (snapshots.incrementAndGet() == 1) {
                        oldCaptured.countDown()
                        check(resumeOld.await(5, TimeUnit.SECONDS))
                    }
                    document
                },
            )
        val pool = Executors.newFixedThreadPool(2)
        try {
            val first = pool.submit<SyncResult> { sync.sync() }
            assertTrue("sync A captured OLD", oldCaptured.await(5, TimeUnit.SECONDS))
            repository.addSender("KVRGAS")
            val second = pool.submit<SyncResult> { sync.sync() }
            val secondResult = second.get(1, TimeUnit.SECONDS)
            resumeOld.countDown()
            assertEquals(SyncResult.Synced, first.get(5, TimeUnit.SECONDS))
            assertEquals("the final remote document must contain OLD and NEW", listOf("VM-ZEPHBK-S", "KVRGAS"), writes.last()["senders"])
            assertEquals(SyncResult.Queued, secondResult)
        } finally {
            resumeOld.countDown()
            pool.shutdownNow()
            assertTrue(pool.awaitTermination(5, TimeUnit.SECONDS))
        }
    }

    @Test
    fun anAccountChangeWritesTheSameDocumentToBothAccounts() {
        val auth = FakeAuth(SignedInAccount("uid-a"))
        val entered = CountDownLatch(1)
        val release = CountDownLatch(1)
        val writes = CopyOnWriteArrayList<Pair<String, Map<String, Any>>>()
        val remote =
            object : RemoteAllowlistStore {
                override fun write(uid: String, document: Map<String, Any>): AllowlistWriteResult {
                    writes += uid to document
                    if (writes.size == 1) {
                        entered.countDown()
                        check(release.await(5, TimeUnit.SECONDS))
                    }
                    return AllowlistWriteResult.SYNCED
                }
            }
        val sync = AllowlistSync(auth, populated(), remote)
        val pool = Executors.newFixedThreadPool(2)
        try {
            val first = pool.submit<SyncResult> { sync.sync() }
            assertTrue(entered.await(5, TimeUnit.SECONDS))
            auth.account = SignedInAccount("uid-b")
            val second = pool.submit<SyncResult> { sync.sync() }
            assertFalse("an account transition waits for the write already started", second.isDone)
            release.countDown()
            assertEquals(SyncResult.Synced, first.get(5, TimeUnit.SECONDS))
            val secondResult = second.get(5, TimeUnit.SECONDS)
            assertTrue(secondResult == SyncResult.Synced || secondResult == SyncResult.Queued)
            assertEquals(listOf("uid-a", "uid-b"), writes.map { it.first })
        } finally {
            release.countDown()
            pool.shutdownNow()
            assertTrue(pool.awaitTermination(5, TimeUnit.SECONDS))
        }
    }

    @Test
    fun aStaleAccountRequestCannotOverwriteANewerAccount() {
        val auth = FakeAuth(SignedInAccount("uid-a"))
        val captured = CountDownLatch(1)
        val release = CountDownLatch(1)
        val snapshots = AtomicInteger()
        val writes = CopyOnWriteArrayList<String>()
        val remote =
            object : RemoteAllowlistStore {
                override fun write(uid: String, document: Map<String, Any>): AllowlistWriteResult {
                    writes += uid
                    return AllowlistWriteResult.SYNCED
                }
            }
        val repository = populated()
        val sync =
            AllowlistSync(
                auth,
                repository,
                remote,
                snapshot = {
                    val document = repository.document().toMap()
                    if (snapshots.incrementAndGet() == 1) {
                        captured.countDown()
                        check(release.await(5, TimeUnit.SECONDS))
                    }
                    document
                },
            )
        val pool = Executors.newFixedThreadPool(2)
        try {
            val first = pool.submit<SyncResult> { sync.sync() }
            assertTrue(captured.await(5, TimeUnit.SECONDS))
            auth.account = SignedInAccount("uid-b")
            val second = pool.submit<SyncResult> { sync.sync() }
            assertEquals(SyncResult.Queued, second.get(1, TimeUnit.SECONDS))
            release.countDown()
            assertEquals(SyncResult.Synced, first.get(5, TimeUnit.SECONDS))
            assertEquals("the stale uid-a request must not start a write", listOf("uid-b"), writes)
        } finally {
            release.countDown()
            pool.shutdownNow()
            assertTrue(pool.awaitTermination(5, TimeUnit.SECONDS))
        }
    }

    @Test
    fun signOutAfterTheLastRefreshStillStopsTheOldWrite() {
        runTransitionAfterFinalRefresh(
            expectedUids = listOf("uid-a"),
            prepare = { it.account = null },
        )
    }

    @Test
    fun accountChangeAfterTheLastRefreshReplacesTheOldWrite() {
        runTransitionAfterFinalRefresh(
            expectedUids = listOf("uid-a", "uid-b"),
            prepare = { it.account = SignedInAccount("uid-b") },
        )
    }

    @Test
    fun twoAccountChangesAfterTheLastRefreshKeepOnlyTheLatestWrite() {
        runTransitionAfterFinalRefresh(
            expectedUids = listOf("uid-a", "uid-c"),
            prepare = { it.account = SignedInAccount("uid-b") },
            afterDetected = { auth, sync ->
                auth.account = SignedInAccount("uid-c")
                sync.sync()
            },
        )
    }

    private fun runTransitionAfterFinalRefresh(
        expectedUids: List<String>,
        prepare: (FakeAuth) -> Unit,
        afterDetected: (FakeAuth, AllowlistSync) -> Unit = { _, _ -> },
    ) {
        val auth = FakeAuth(SignedInAccount("uid-a"))
        val firstWriteEntered = CountDownLatch(1)
        val releaseFirstWrite = CountDownLatch(1)
        val hookEntered = CountDownLatch(1)
        val releaseHook = CountDownLatch(1)
        val transitionDetected = CountDownLatch(1)
        val transitionArmed = AtomicBoolean(false)
        val hooks = AtomicInteger()
        val writes = CopyOnWriteArrayList<String>()
        val remote =
            object : RemoteAllowlistStore {
                override fun write(uid: String, document: Map<String, Any>): AllowlistWriteResult {
                    writes += uid
                    if (writes.size == 1) {
                        firstWriteEntered.countDown()
                        check(releaseFirstWrite.await(5, TimeUnit.SECONDS))
                    }
                    return AllowlistWriteResult.SYNCED
                }
            }
        val repository = populated()
        val sync =
            AllowlistSync(
                auth,
                repository,
                remote,
                afterComparison = {
                    if (hooks.incrementAndGet() == 2) {
                        hookEntered.countDown()
                        check(releaseHook.await(5, TimeUnit.SECONDS))
                    }
                },
                onTransitionDetected = { if (transitionArmed.get()) transitionDetected.countDown() },
            )
        val pool = Executors.newFixedThreadPool(2)
        try {
            val owner = pool.submit<SyncResult> { sync.sync() }
            assertTrue(firstWriteEntered.await(5, TimeUnit.SECONDS))
            repository.addSender("KVRGAS")
            val queued = pool.submit<SyncResult> { sync.sync() }
            assertEquals(SyncResult.Queued, queued.get(1, TimeUnit.SECONDS))
            releaseFirstWrite.countDown()
            assertTrue("the owner passed its final refresh", hookEntered.await(5, TimeUnit.SECONDS))
            transitionArmed.set(true)
            prepare(auth)
            val transitionJob = pool.submit<SyncResult> { sync.sync() }
            assertTrue("the transition began before the old write", transitionDetected.await(5, TimeUnit.SECONDS))
            afterDetected(auth, sync)
            releaseHook.countDown()
            owner.get(5, TimeUnit.SECONDS)
            transitionJob.get(5, TimeUnit.SECONDS)
            assertEquals(expectedUids, writes)
        } finally {
            releaseFirstWrite.countDown()
            releaseHook.countDown()
            pool.shutdownNow()
            assertTrue(pool.awaitTermination(5, TimeUnit.SECONDS))
        }
    }

    @Test
    fun signingOutInvalidatesPendingOldAccountWork() {
        val auth = FakeAuth(SignedInAccount("uid-a"))
        val entered = CountDownLatch(1)
        val release = CountDownLatch(1)
        val writes = CopyOnWriteArrayList<String>()
        val remote =
            object : RemoteAllowlistStore {
                override fun write(uid: String, document: Map<String, Any>): AllowlistWriteResult {
                    writes += uid
                    if (writes.size == 1) {
                        entered.countDown()
                        check(release.await(5, TimeUnit.SECONDS))
                    }
                    return AllowlistWriteResult.SYNCED
                }
            }
        val repository = populated()
        val sync = AllowlistSync(auth, repository, remote)
        val pool = Executors.newFixedThreadPool(2)
        try {
            val first = pool.submit<SyncResult> { sync.sync() }
            assertTrue(entered.await(5, TimeUnit.SECONDS))
            repository.addSender("KVRGAS")
            val second = pool.submit<SyncResult> { sync.sync() }
            assertEquals(SyncResult.Queued, second.get(1, TimeUnit.SECONDS))
            auth.account = null
            assertEquals(SyncResult.SkippedSignedOut, sync.sync())
            release.countDown()
            first.get(5, TimeUnit.SECONDS)
            assertEquals("no second uid-a write may start after sign-out", listOf("uid-a"), writes)
        } finally {
            release.countDown()
            pool.shutdownNow()
            assertTrue(pool.awaitTermination(5, TimeUnit.SECONDS))
        }
    }

    @Test
    fun aThrowingSnapshotHandsOffNewerPendingWork() {
        val captured = CountDownLatch(1)
        val release = CountDownLatch(1)
        val snapshots = AtomicInteger()
        val writes = CopyOnWriteArrayList<Map<String, Any>>()
        val remote =
            object : RemoteAllowlistStore {
                override fun write(uid: String, document: Map<String, Any>): AllowlistWriteResult {
                    writes += document
                    return AllowlistWriteResult.SYNCED
                }
            }
        val repository = populated()
        val sync =
            AllowlistSync(
                FakeAuth(SignedInAccount("uid-snapshot")),
                repository,
                remote,
                snapshot = {
                    if (snapshots.incrementAndGet() == 1) {
                        captured.countDown()
                        check(release.await(5, TimeUnit.SECONDS))
                        throw IllegalStateException("snapshot failed")
                    }
                    repository.document().toMap()
                },
            )
        val pool = Executors.newFixedThreadPool(2)
        try {
            val first = pool.submit<SyncResult> { sync.sync() }
            assertTrue(captured.await(5, TimeUnit.SECONDS))
            val second = pool.submit<SyncResult> { sync.sync() }
            assertEquals(SyncResult.Queued, second.get(1, TimeUnit.SECONDS))
            release.countDown()
            assertEquals(SyncResult.Synced, first.get(5, TimeUnit.SECONDS))
            assertEquals(2, snapshots.get())
            assertEquals(1, writes.size)
        } finally {
            release.countDown()
            pool.shutdownNow()
            assertTrue(pool.awaitTermination(5, TimeUnit.SECONDS))
        }
    }

    @Test
    fun aFailedRemoteWriteDoesNotSuppressAQueuedRetry() {
        assertRemoteFailureRetries(throwFailure = false)
    }

    @Test
    fun aThrowingRemoteWriteDoesNotSuppressAQueuedRetry() {
        assertRemoteFailureRetries(throwFailure = true)
    }

    private fun assertRemoteFailureRetries(throwFailure: Boolean) {
        val entered = CountDownLatch(1)
        val release = CountDownLatch(1)
        val calls = AtomicInteger()
        val remote =
            object : RemoteAllowlistStore {
                override fun write(uid: String, document: Map<String, Any>): AllowlistWriteResult {
                    if (calls.incrementAndGet() == 1) {
                        entered.countDown()
                        check(release.await(5, TimeUnit.SECONDS))
                        if (throwFailure) throw IllegalStateException("write failed")
                        return AllowlistWriteResult.FAILED
                    }
                    return AllowlistWriteResult.SYNCED
                }
            }
        val sync = AllowlistSync(FakeAuth(SignedInAccount("uid-retry")), populated(), remote)
        val pool = Executors.newFixedThreadPool(2)
        try {
            val first = pool.submit<SyncResult> { sync.sync() }
            assertTrue(entered.await(5, TimeUnit.SECONDS))
            val second = pool.submit<SyncResult> { sync.sync() }
            assertEquals(SyncResult.Queued, second.get(1, TimeUnit.SECONDS))
            release.countDown()
            assertEquals(SyncResult.Synced, first.get(5, TimeUnit.SECONDS))
            assertEquals("the queued same-document retry must reach the remote", 2, calls.get())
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
