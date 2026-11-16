package app.clarity.android.report

import android.content.Context
import app.clarity.ffi.Verdict
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/**
 * Where the reports live: one JSON document, written whole (T5.5's pattern). The app keeps it
 * in a private SharedPreferences file; the JVM tests use an in-memory fake.
 */
interface ReportStore {
    /** The stored document, or null when there is none yet. */
    fun load(): String?

    /** Replaces the stored document. */
    fun save(document: String)
}

/** The app's store: a private SharedPreferences file, one key, synchronous writes (a report survives a force-stop). */
class SharedPrefsReportStore(context: Context) : ReportStore {
    private val prefs = context.applicationContext.getSharedPreferences(STORE_NAME, Context.MODE_PRIVATE)

    override fun load(): String? = prefs.getString(KEY, null)

    override fun save(document: String) {
        prefs.edit().putString(KEY, document).commit()
    }

    companion object {
        const val STORE_NAME = "clarity_reports"
        const val KEY = "document"
    }
}

/**
 * The reports on this phone, oldest first, at most [cap] of them: adding one more drops the
 * oldest. The stored document is `{"schema":1,"reports":[record, ...]}`; a document that is
 * not that reads as no reports, and a record that is malformed is skipped. Nothing here sends
 * anything: T6.1 reads [all], asks for consent and submits [ReportRecord.submission].
 */
class ReportRepository(private val store: ReportStore, private val cap: Int = DEFAULT_CAP) {
    init {
        require(cap > 0) { "the cap must be positive" }
    }

    private var current: List<ReportRecord> = parse(store.load()).takeLast(cap)

    /** Every report, oldest first. */
    @Synchronized
    fun all(): List<ReportRecord> = current

    @Synchronized
    fun count(): Int = current.size

    /** Adds a report, dropping the oldest beyond the cap. REAL is never stored. Returns whether it was stored. */
    @Synchronized
    fun add(record: ReportRecord): Boolean {
        if (record.verdict == Verdict.REAL) return false
        current = (current.filterNot { it.id == record.id } + record).takeLast(cap)
        store.save(document(current))
        return true
    }

    companion object {
        const val DEFAULT_CAP = 100
        const val DOCUMENT_SCHEMA = 1

        fun document(records: List<ReportRecord>): String =
            buildJsonObject {
                put("schema", DOCUMENT_SCHEMA)
                put("reports", JsonArray(records.map { it.toJson() }))
            }.toString()

        /** Reads a stored document; anything malformed reads as no reports. */
        fun parse(raw: String?): List<ReportRecord> {
            if (raw.isNullOrBlank()) return emptyList()
            return try {
                val root = Json.parseToJsonElement(raw) as? JsonObject ?: return emptyList()
                val reports = root["reports"] as? JsonArray ?: return emptyList()
                reports.mapNotNull { (it as? JsonObject)?.let(ReportRecord::fromJson) }
            } catch (_: IllegalArgumentException) {
                emptyList()
            } catch (_: SerializationException) {
                emptyList()
            }
        }
    }
}

/** The app's report repository, built on first use from the application context. */
object Reports {
    @Volatile
    private var repository: ReportRepository? = null

    fun repository(context: Context): ReportRepository =
        repository ?: synchronized(this) {
            repository ?: ReportRepository(SharedPrefsReportStore(context)).also { repository = it }
        }
}
