package app.clarity.android.allowlist

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The repository's round-trip, the JSON shape core's `Allowlist` reads, removal, and the
 * fail-safe reading of a broken store. All names and numbers here are invented; the
 * numbers are undiallable (ten digits, leading 0).
 */
class AllowlistRepositoryTest {
    private class MemoryStore : AllowlistStore {
        var stored: String? = null
        var saves = 0
        override fun load(): String? = stored
        override fun save(document: String) {
            stored = document
            saves += 1
        }
    }

    private fun populated(store: AllowlistStore = MemoryStore()): AllowlistRepository {
        val repository = AllowlistRepository(store)
        assertTrue(repository.addSender("vm-zephbk-s"))
        assertTrue(repository.addContact("Asha Nair", "0 1234 567 890"))
        assertTrue(repository.setTrusted("Ravi Menon", "+91 01234 56789"))
        return repository
    }

    @Test
    fun storeRetrieveUpdateRoundTripAcrossRepositories() {
        val store = MemoryStore()
        val first = populated(store)
        assertEquals(listOf("VM-ZEPHBK-S"), first.senders())
        assertEquals(listOf(AllowlistedContact("Asha Nair", "0 1234 567 890")), first.contacts())
        assertEquals(TrustedContact("Ravi Menon", "+91 01234 56789"), first.trusted())

        // A second repository over the same store (the app's next start) reads it all back.
        val second = AllowlistRepository(store)
        assertEquals(listOf("VM-ZEPHBK-S"), second.senders())
        assertEquals(listOf(AllowlistedContact("Asha Nair", "0 1234 567 890")), second.contacts())
        assertEquals(TrustedContact("Ravi Menon", "+91 01234 56789"), second.trusted())

        // An update through the second is persisted; a repository opened afterwards (the
        // engine's singleton keeps its own current document, so a peer does not see it live).
        second.addSender("ZEPHBK")
        assertEquals(listOf("VM-ZEPHBK-S", "ZEPHBK"), second.senders())
        assertEquals(listOf("VM-ZEPHBK-S", "ZEPHBK"), AllowlistRepository(store).senders())
    }

    @Test
    fun coreJsonIsExactlyTheShapeCoreReads() {
        assertEquals("""{"senders":[],"contacts":[]}""", AllowlistDocument.EMPTY.coreJson())
        val repository = populated()
        assertEquals(
            """{"senders":["VM-ZEPHBK-S"],"contacts":["0 1234 567 890"]}""",
            repository.coreJson(),
        )
    }

    @Test
    fun theStoredDocumentCarriesNamesAndTheTrustedContact() {
        val store = MemoryStore()
        val repository = populated(store)
        assertEquals(
            """{"senders":["VM-ZEPHBK-S"],""" +
                """"contacts":[{"name":"Asha Nair","number":"0 1234 567 890"}],""" +
                """"trusted":{"name":"Ravi Menon","number":"+91 01234 56789"}}""",
            store.stored,
        )
        assertEquals(repository.document(), AllowlistDocument.from(store.stored))
    }

    @Test
    fun removingASenderChangesTheCoreJson() {
        val repository = populated()
        repository.removeSender("vm-zephbk-s")
        assertEquals("""{"senders":[],"contacts":["0 1234 567 890"]}""", repository.coreJson())
        repository.removeSender("VM-ZEPHBK-S") // removing what is not there changes nothing
        assertEquals("""{"senders":[],"contacts":["0 1234 567 890"]}""", repository.coreJson())
    }

    @Test
    fun removingAContactMatchesOnTheNumberAlone() {
        val repository = populated()
        repository.removeContact("+91 01234 567 890") // same last ten digits as the stored number
        assertEquals(emptyList<AllowlistedContact>(), repository.contacts())
        assertEquals(listOf("VM-ZEPHBK-S"), repository.senders())
        assertEquals(TrustedContact("Ravi Menon", "+91 01234 56789"), repository.trusted())
    }

    @Test
    fun theSameNumberInAnotherFormatDoesNotDuplicate() {
        val repository = populated()
        repository.addContact("Asha N.", "+91 12345 67890") // same last ten digits as the stored number
        assertEquals(1, repository.contacts().size)
        assertEquals("Asha Nair", repository.contacts().single().name)
    }

    @Test
    fun blankAndPunctuationOnlySendersAreRefused() {
        val store = MemoryStore()
        val repository = AllowlistRepository(store)
        assertFalse(repository.addSender("   "))
        assertFalse(repository.addSender("--  "))
        assertFalse(repository.addContact("No digits", "no-digits"))
        assertFalse(repository.setTrusted("Nobody", ""))
        assertNull(store.stored)
    }

    @Test
    fun theTrustedContactIsReplacedAndCleared() {
        val repository = populated()
        repository.setTrusted("Meera Kapoor", "09876543210")
        assertEquals(TrustedContact("Meera Kapoor", "09876543210"), repository.trusted())
        repository.clearTrusted()
        assertNull(repository.trusted())
        assertEquals("""{"senders":["VM-ZEPHBK-S"],"contacts":["0 1234 567 890"]}""", repository.coreJson())
    }

    @Test
    fun aBrokenStoredDocumentReadsAsEmptyAndNeverThrows() {
        for (broken in listOf("not json", "{", """{"senders":"one"}""", """[1,2]""", """{"trusted":3}""", """{"contacts":"x"}""")) {
            val store = MemoryStore()
            store.stored = broken
            val repository = AllowlistRepository(store)
            assertEquals(broken, AllowlistDocument.EMPTY, repository.document())
            assertEquals("""{"senders":[],"contacts":[]}""", repository.coreJson())
        }
    }

    @Test
    fun quotesAndBackslashesInNamesRoundTripThroughTheStore() {
        val store = MemoryStore()
        val repository = AllowlistRepository(store)
        assertTrue(repository.addContact("""Asha "Bee" \Nair""", "01234567890"))
        val reloaded = AllowlistRepository(store)
        assertEquals(listOf(AllowlistedContact("""Asha "Bee" \Nair""", "01234567890")), reloaded.contacts())
    }

    @Test
    fun unknownFieldsInAStoredDocumentAreIgnored() {
        val store = MemoryStore()
        store.stored =
            """{"senders":["ZEPHBK"],"contacts":[],"trusted":null,"later":{"a":1}}"""
        val repository = AllowlistRepository(store)
        assertEquals(listOf("ZEPHBK"), repository.senders())
        assertNull(repository.trusted())
    }

    @Test
    fun replaceSwapsTheWholeDocumentAndRestoresIt() {
        val store = MemoryStore()
        val repository = populated(store)
        val saved = repository.document()
        // The proof's shape: exactly one sender, no trusted contact, contacts kept.
        repository.replace(saved.copy(senders = listOf("ZEPHBK"), trusted = null))
        assertEquals(listOf("ZEPHBK"), repository.senders())
        assertNull(repository.trusted())
        assertEquals(listOf(AllowlistedContact("Asha Nair", "0 1234 567 890")), repository.contacts())
        repository.replace(saved)
        assertEquals(saved, repository.document())
        assertEquals(saved, AllowlistDocument.from(store.stored))
    }

    @Test
    fun theTwoHundredthEntryIsAcceptedAndTheTwoHundredAndFirstIsRefused() {
        val store = MemoryStore()
        val repository = AllowlistRepository(store)
        repeat(AllowlistRepository.MAX_ENTRIES) { index ->
            assertEquals(AllowlistAddResult.ADDED, repository.addSenderResult("SENDER-$index"))
        }
        assertEquals(AllowlistRepository.MAX_ENTRIES, repository.senders().size)
        val fullSenders = repository.document()
        assertEquals(AllowlistAddResult.FULL, repository.addSenderResult("SENDER-200"))
        assertFalse(repository.addSender("SENDER-201"))
        assertEquals(fullSenders, repository.document())
        assertEquals(AllowlistRepository.MAX_ENTRIES, repository.senders().size)

        repeat(AllowlistRepository.MAX_ENTRIES) { index ->
            assertEquals(AllowlistAddResult.ADDED, repository.addContactResult("Person $index", "0%09d".format(index)))
        }
        assertEquals(AllowlistRepository.MAX_ENTRIES, repository.contacts().size)
        val fullContacts = repository.document()
        assertEquals(AllowlistAddResult.FULL, repository.addContactResult("Person 200", "0%09d".format(200)))
        assertFalse(repository.addContact("Person 201", "0%09d".format(201)))
        assertEquals(fullContacts, repository.document())
        assertEquals(AllowlistRepository.MAX_ENTRIES, repository.contacts().size)
    }

    @Test
    fun aFullListStillAcceptsAnEntryItAlreadyHolds() {
        val repository = AllowlistRepository(MemoryStore())
        repeat(AllowlistRepository.MAX_ENTRIES) { index ->
            repository.addSender("SENDER-$index")
            repository.addContact("Person $index", "0%09d".format(index))
        }
        assertEquals(AllowlistAddResult.ALREADY_PRESENT, repository.addSenderResult("SENDER-0"))
        assertTrue(repository.addSender("SENDER-1"))
        assertEquals(AllowlistAddResult.ALREADY_PRESENT, repository.addContactResult("Someone Else", "0000000000"))
        assertTrue(repository.addContact("Someone Else", "0000000000"))
        assertEquals(AllowlistRepository.MAX_ENTRIES, repository.senders().size)
        assertEquals(AllowlistRepository.MAX_ENTRIES, repository.contacts().size)
    }

    @Test
    fun aFullListStillReportsInvalidEntriesAsInvalidNotFull() {
        val repository = AllowlistRepository(MemoryStore())
        repeat(AllowlistRepository.MAX_ENTRIES) { index ->
            repository.addSender("SENDER-$index")
            repository.addContact("Person $index", "0%09d".format(index))
        }
        assertEquals(AllowlistAddResult.INVALID, repository.addSenderResult("   "))
        assertEquals(AllowlistAddResult.INVALID, repository.addContactResult("No digits", "no-digits"))
    }

    @Test
    fun aStoredDocumentOverTheCapIsNotTruncatedAndCannotGrow() {
        // An older build could have stored more than the cap. Reading it must keep every
        // entry (silent truncation would lose the user's data); only new entries are refused.
        val over =
            AllowlistDocument(
                senders = (0..AllowlistRepository.MAX_ENTRIES).map { "SENDER-$it" },
                contacts = (0..AllowlistRepository.MAX_ENTRIES).map {
                    AllowlistedContact("Person $it", "0%09d".format(it))
                },
            )
        val store = MemoryStore()
        store.stored = over.toJson()
        val repository = AllowlistRepository(store)
        assertEquals(over.senders, repository.senders())
        assertEquals(over.contacts, repository.contacts())
        assertEquals(AllowlistAddResult.FULL, repository.addSenderResult("NEW-SENDER"))
        assertEquals(AllowlistAddResult.FULL, repository.addContactResult("New Person", "0999999999"))
        assertEquals(over, repository.document())
    }

    @Test
    fun theCapIsTheCommittedTwoHundred() {
        assertEquals(200, AllowlistRepository.MAX_ENTRIES)
    }

    @Test
    fun theTrustedContactBoundsMatchTheSyncedContract() {
        val store = MemoryStore()
        val repository = AllowlistRepository(store)
        val longestName = "N".repeat(AllowlistRepository.MAX_TRUSTED_NAME_LENGTH)
        val longestNumber = "1".repeat(AllowlistRepository.MAX_TRUSTED_NUMBER_LENGTH)
        assertEquals(TrustedContactResult.SET, repository.setTrustedResult(longestName, longestNumber))
        assertEquals(TrustedContact(longestName, longestNumber), repository.trusted())

        val saved = repository.document()
        val tooLongName = longestName + "N"
        val tooLongNumber = longestNumber + "1"
        assertEquals(TrustedContactResult.TOO_LONG, repository.setTrustedResult(tooLongName, longestNumber))
        assertEquals(TrustedContactResult.TOO_LONG, repository.setTrustedResult(longestName, tooLongNumber))
        assertFalse(repository.setTrusted(tooLongName, longestNumber))
        assertFalse(repository.setTrusted(longestName, tooLongNumber))
        assertEquals(saved, repository.document())
    }

    @Test
    fun anInvalidTrustedNumberIsInvalidBeforeTheLengthBound() {
        val repository = AllowlistRepository(MemoryStore())
        val tooLongName = "N".repeat(AllowlistRepository.MAX_TRUSTED_NAME_LENGTH + 1)
        assertEquals(TrustedContactResult.INVALID, repository.setTrustedResult(tooLongName, ""))
    }

    @Test
    fun theTrustedBoundsAreTheCommittedNumbers() {
        assertEquals(200, AllowlistRepository.MAX_TRUSTED_NAME_LENGTH)
        assertEquals(40, AllowlistRepository.MAX_TRUSTED_NUMBER_LENGTH)
    }

    @Test
    fun beforeInitialisationTheEngineSeesTheEmptyAllowlist() {
        // No test initialises the singleton (it needs a Context): the engine's fail-safe
        // is the same empty allowlist the intake shipped with before T5.5.
        assertNull(PersonalAllowlist.repositoryOrNull())
        assertEquals("""{"senders":[],"contacts":[]}""", PersonalAllowlist.coreJson())
    }
}
