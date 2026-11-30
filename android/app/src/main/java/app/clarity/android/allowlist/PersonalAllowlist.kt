package app.clarity.android.allowlist

import app.clarity.android.auth.AuthGateway
import app.clarity.android.auth.SignedOutGateway
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.addJsonObject
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.put

/** A real contact whose number is allowlisted: [name] is for display, [number] is the identity. */
data class AllowlistedContact(val name: String, val number: String)

/** The contact an ASK SOMEONE verdict forwards to with one tap (T5.4). */
data class TrustedContact(val name: String, val number: String)

/**
 * What one add attempt did. [FULL] is distinct from [INVALID] so the screen can say the list
 * has reached its synced size rather than call a valid entry malformed. [ALREADY_PRESENT] is a
 * successful no-op for the existing entry.
 */
enum class AllowlistAddResult { ADDED, ALREADY_PRESENT, INVALID, FULL }

/**
 * What one trusted-contact attempt did. [TOO_LONG] means the name or number exceeds the
 * bounds `firestore.rules` accepts, so storing it would make every later sync fail.
 */
enum class TrustedContactResult { SET, INVALID, TOO_LONG }

/**
 * The personal allowlist document as stored: the sender headers typed by the user, the
 * allowlisted contacts with their display names, and the trusted contact. The shape the
 * core's `Allowlist` reads is derived from it: names are not identities, so only the
 * numbers cross to the engine (`core/src/allowlist.rs`: a contact entry is a number,
 * never a name). [toMap] is the T5.5a Firestore shape: the same three fields, sent only
 * after the user signs in with a Google account.
 */
data class AllowlistDocument(
    val senders: List<String> = emptyList(),
    val contacts: List<AllowlistedContact> = emptyList(),
    val trusted: TrustedContact? = null,
) {
    /** The JSON `Allowlist.fromJson` reads: `{"senders":[…],"contacts":[…]}`, numbers only. */
    fun coreJson(): String =
        buildJsonObject {
            put("senders", JsonArray(senders.map { JsonPrimitive(it) }))
            put("contacts", JsonArray(contacts.map { JsonPrimitive(it.number) }))
        }.toString()

    /**
     * The same document as a Firestore-ready map (T5.5a). Exactly the three stored fields:
     * the synced value is the current allowlist, nothing added and nothing left out. An absent
     * trusted contact is an empty map, which Firestore accepts without a null sentinel.
     */
    fun toMap(): Map<String, Any> {
        val contactMaps: List<Map<String, String>> =
            contacts.map { contact -> mapOf("name" to contact.name, "number" to contact.number) }
        val trustedMap: Map<String, String> =
            trusted?.let { mapOf("name" to it.name, "number" to it.number) } ?: emptyMap()
        return mapOf("senders" to senders, "contacts" to contactMaps, "trusted" to trustedMap)
    }

    /** The stored document: headers, contacts with names, and the trusted contact. */
    fun toJson(): String =
        buildJsonObject {
            put("senders", JsonArray(senders.map { JsonPrimitive(it) }))
            put(
                "contacts",
                buildJsonArray {
                    contacts.forEach { contact ->
                        addJsonObject {
                            put("name", contact.name)
                            put("number", contact.number)
                        }
                    }
                },
            )
            trusted?.let { trusted ->
                put(
                    "trusted",
                    buildJsonObject {
                        put("name", trusted.name)
                        put("number", trusted.number)
                    },
                )
            }
        }.toString()

    companion object {
        val EMPTY = AllowlistDocument()

        /** Parses a stored document; anything malformed or missing reads as empty (fail-safe: an empty allowlist can never make a message REAL). */
        fun from(raw: String?): AllowlistDocument {
            if (raw.isNullOrBlank()) return EMPTY
            return try {
                val root = Json.parseToJsonElement(raw).jsonObject
                val senders =
                    (root["senders"] as? JsonArray)
                        ?.mapNotNull { (it as? JsonPrimitive)?.takeUnless { p -> p is JsonNull }?.content }
                        ?: emptyList()
                val contacts =
                    (root["contacts"] as? JsonArray)?.mapNotNull { entry ->
                        val obj = entry as? JsonObject ?: return@mapNotNull null
                        val number = (obj["number"] as? JsonPrimitive)?.content ?: return@mapNotNull null
                        AllowlistedContact(name = (obj["name"] as? JsonPrimitive)?.content.orEmpty(), number = number)
                    } ?: emptyList()
                val trusted =
                    (root["trusted"] as? JsonObject)?.let { obj ->
                        (obj["number"] as? JsonPrimitive)?.content?.let { number ->
                            TrustedContact(name = (obj["name"] as? JsonPrimitive)?.content.orEmpty(), number = number)
                        }
                    }
                AllowlistDocument(senders = senders, contacts = contacts, trusted = trusted)
            } catch (_: IllegalArgumentException) {
                EMPTY
            } catch (_: SerializationException) {
                EMPTY
            }
        }
    }
}

/**
 * The personal allowlist, curated by the user (T5.5): bank sender headers typed in, real
 * contacts picked from the device, and the trusted contact, stored locally and handed to
 * the engine as the JSON core's `Allowlist` reads. Sync to the signed-in Google account is
 * opt-in and lives in [AllowlistSync]; the repository itself stays local and never calls
 * the network, so every existing caller keeps working with or without sign-in.
 */
class AllowlistRepository(private val store: AllowlistStore) {
    private var current: AllowlistDocument = AllowlistDocument.from(store.load())

    /** The current document. */
    @Synchronized
    fun document(): AllowlistDocument = current

    /** The allowlisted sender headers, as typed (trimmed, uppercased). */
    @Synchronized
    fun senders(): List<String> = current.senders

    /** The allowlisted contacts. */
    @Synchronized
    fun contacts(): List<AllowlistedContact> = current.contacts

    /** The trusted contact, if one is chosen. */
    @Synchronized
    fun trusted(): TrustedContact? = current.trusted

    /** The JSON the engine's `Allowlist.fromJson` reads for this moment's allowlist. */
    @Synchronized
    fun coreJson(): String = current.coreJson()

    /** Adds a sender header. Blank entries and entries with no letter or digit are refused. */
    @Synchronized
    fun addSender(header: String): Boolean =
        when (addSenderResult(header)) {
            AllowlistAddResult.ADDED, AllowlistAddResult.ALREADY_PRESENT -> true
            AllowlistAddResult.INVALID, AllowlistAddResult.FULL -> false
        }

    /**
     * Adds a sender header and says why it was refused. A blank or punctuation-only header is
     * [AllowlistAddResult.INVALID]; the entry after [MAX_ENTRIES] is [AllowlistAddResult.FULL]
     * and is not stored, so the synced document can never cross the rules' cap.
     */
    @Synchronized
    fun addSenderResult(header: String): AllowlistAddResult {
        val cleaned = header.trim().uppercase()
        if (cleaned.isEmpty() || cleaned.none { it.isLetterOrDigit() }) return AllowlistAddResult.INVALID
        if (cleaned in current.senders) return AllowlistAddResult.ALREADY_PRESENT
        if (current.senders.size >= MAX_ENTRIES) return AllowlistAddResult.FULL
        update(current.copy(senders = current.senders + cleaned))
        return AllowlistAddResult.ADDED
    }

    /** Removes a sender header. */
    @Synchronized
    fun removeSender(header: String) {
        val cleaned = header.trim().uppercase()
        if (cleaned !in current.senders) return
        update(current.copy(senders = current.senders - cleaned))
    }

    /** Adds a contact by number; an existing entry with the same number is kept as it is. */
    @Synchronized
    fun addContact(name: String, number: String): Boolean =
        when (addContactResult(name, number)) {
            AllowlistAddResult.ADDED, AllowlistAddResult.ALREADY_PRESENT -> true
            AllowlistAddResult.INVALID, AllowlistAddResult.FULL -> false
        }

    /**
     * Adds a contact and says why it was refused. A number with no digits is [INVALID]; the
     * entry after [MAX_ENTRIES] is [FULL] and is not stored, so the synced document can never
     * cross the rules' cap.
     */
    @Synchronized
    fun addContactResult(name: String, number: String): AllowlistAddResult {
        if (numberKey(number).isEmpty()) return AllowlistAddResult.INVALID
        val cleaned = AllowlistedContact(name = name.trim(), number = number.trim())
        if (current.contacts.any { numberKey(it.number) == numberKey(cleaned.number) }) return AllowlistAddResult.ALREADY_PRESENT
        if (current.contacts.size >= MAX_ENTRIES) return AllowlistAddResult.FULL
        update(current.copy(contacts = current.contacts + cleaned))
        return AllowlistAddResult.ADDED
    }

    /** Removes the contact with this number, if allowlisted. */
    @Synchronized
    fun removeContact(number: String) {
        val key = numberKey(number)
        val remaining = current.contacts.filterNot { numberKey(it.number) == key }
        if (remaining.size == current.contacts.size) return
        update(current.copy(contacts = remaining))
    }

    /** Chooses the trusted contact for T5.4's one-tap forward; replaces any previous one. */
    @Synchronized
    fun setTrusted(name: String, number: String): Boolean =
        setTrustedResult(name, number) == TrustedContactResult.SET

    /**
     * Chooses the trusted contact and says why it was refused. A number with no digits is
     * [TrustedContactResult.INVALID]; a name or number beyond the rules' bounds is
     * [TrustedContactResult.TOO_LONG] and is not stored.
     */
    @Synchronized
    fun setTrustedResult(name: String, number: String): TrustedContactResult {
        if (numberKey(number).isEmpty()) return TrustedContactResult.INVALID
        val cleaned = TrustedContact(name = name.trim(), number = number.trim())
        if (cleaned.name.length > MAX_TRUSTED_NAME_LENGTH ||
            cleaned.number.length > MAX_TRUSTED_NUMBER_LENGTH
        ) {
            return TrustedContactResult.TOO_LONG
        }
        update(current.copy(trusted = cleaned))
        return TrustedContactResult.SET
    }

    /** Forgets the trusted contact. */
    @Synchronized
    fun clearTrusted() {
        if (current.trusted == null) return
        update(current.copy(trusted = null))
    }

    /** Replaces the whole document. Not for the UI: the on-device proof snapshots and restores. */
    @Synchronized
    fun replace(document: AllowlistDocument) = update(document)

    private fun update(document: AllowlistDocument) {
        current = document
        store.save(document.toJson())
    }

    companion object {
        /**
         * The most sender headers and the most contacts one document may hold. It is the same
         * number as `validAllowlistDocument()` in `firestore.rules`: each sync writes the whole
         * document, so a local list over the cap would make every later write fail. The
         * repository refuses the entry that would cross it instead. Reading an older document
         * over the cap keeps every entry; nothing is truncated.
         */
        const val MAX_ENTRIES = 200

        /** The longest trusted-contact name `firestore.rules` accepts, in characters. */
        const val MAX_TRUSTED_NAME_LENGTH = 200

        /** The longest trusted-contact number `firestore.rules` accepts, in characters. */
        const val MAX_TRUSTED_NUMBER_LENGTH = 40

        /**
         * The number key two stored numbers are compared on, mirroring the engine's phone
         * rule: the digits only, the last ten when there are at least ten, so `+91 …`,
         * `0…` and bare forms agree.
         */
        fun numberKey(number: String): String {
            val digits = number.filter { it.isDigit() }
            return if (digits.length >= 10) digits.takeLast(10) else digits
        }
    }
}

/**
 * The app's allowlist singleton, initialised from the application context ([init], called
 * once at start-up) and read by the intake engine on every message. Before initialisation
 * it is the empty allowlist — the same fail-safe as before T5.5: nothing matches, so no
 * message is made REAL by a missing store.
 *
 * T5.5a adds an optional [AllowlistSync] and [AuthGateway], installed by
 * `AllowlistSyncWiring.configure` once the app's Firebase app is known. Until then (and
 * whenever sign-in is not configured) there is no sink, so [syncNow] writes nothing.
 */
object PersonalAllowlist {
    @Volatile
    private var repository: AllowlistRepository? = null

    @Volatile
    private var sync: AllowlistSync? = null

    @Volatile
    private var auth: AuthGateway = SignedOutGateway

    fun init(context: android.content.Context) {
        if (repository == null) {
            synchronized(this) {
                if (repository == null) repository = AllowlistRepository(SharedPrefsAllowlistStore(context))
            }
        }
    }

    /** Installs (or clears) the sync graph. Called by the wiring after Firebase is known. */
    @Synchronized
    fun configureSync(newSync: AllowlistSync?, newAuth: AuthGateway) {
        sync = newSync
        auth = newAuth
    }

    /** The current auth view, for the screen's signed-in state. Never exposes account data. */
    fun authGateway(): AuthGateway = auth

    /** Pushes the current document; a no-op result when there is no signed-in sink. */
    fun syncNow(): SyncResult = sync?.sync() ?: SyncResult.SkippedUnavailable

    /** The repository, or null before [init]: callers treat null as the empty allowlist. */
    fun repositoryOrNull(): AllowlistRepository? = repository

    /** The JSON the engine's `Allowlist.fromJson` reads: empty until the app is initialised. */
    fun coreJson(): String = repository?.coreJson() ?: AllowlistDocument.EMPTY.coreJson()
}
