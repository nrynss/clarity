package app.clarity.android.model

import app.clarity.ffi.verdictJsonSchema
import com.google.firebase.ai.type.JsonSchema
import com.google.mlkit.genai.schema.guided.GenerableDetail
import com.google.mlkit.genai.schema.guided.GenerableProvider
import java.util.ServiceLoader
import kotlin.reflect.KClass
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/**
 * The on-device structured output (T5.3b). On the device, Nano answers `generateContent` with
 * the verdict object inside a Markdown code fence, which core rejects as `malformed` (the
 * contract wants the bare object); `generateObject` instead has ML Kit generate and decode an
 * object of a registered `@Generable` shape. This file is that shape, written out by hand:
 *
 * - [DeviceVerdict_MlKitCompanion] is the class ML Kit fills by reflection. Its name ends in
 *   `_MlKitCompanion` because firebase-ai-ondevice looks for `<class>_MlKitCompanion` and, for
 *   a class whose name already ends so, uses the class itself (read from the 16.0.0-beta08
 *   bytecode). The firebase KSP processor would generate such a class from a `@Generable` data
 *   class; it is not used, because adding the KSP plugin is outside this task's files.
 * - [DeviceVerdictProvider] is the `GenerableProvider` ML Kit finds with a `ServiceLoader`. Its
 *   schema is core's (`verdict_json_schema()`): the four fields, their types and their enums,
 *   nothing added.
 *
 * The decoded object is re-serialised by [answerJson] to the verdict JSON, and that text goes
 * to core, which parses and checks every field as it would the model's own text.
 */
class DeviceVerdict_MlKitCompanion {
    var verdict: String? = null
    var family: String? = null
    var reason: String? = null
    var lang: String? = null

    /**
     * firebase-ai-ondevice calls `toSdk()` by reflection on each decoded instance, to turn
     * the generated companion into the app's class; this class is both, so it is itself.
     */
    fun toSdk(): DeviceVerdict_MlKitCompanion = this
}

/** ML Kit's registration of [DeviceVerdict_MlKitCompanion], with core's schema. */
class DeviceVerdictProvider : GenerableProvider {
    private val detail: GenerableDetail<*> by lazy { DeviceVerdict.detail(verdictJsonSchema()) }

    override val targetClass: KClass<*> = DeviceVerdict_MlKitCompanion::class

    override fun getGenerableDetail(): GenerableDetail<*> = detail
}

object DeviceVerdict {
    /** The four fields in core's order; [answerJson] writes them so. */
    private val FIELDS = listOf("verdict", "family", "reason", "lang")

    /**
     * ML Kit's schema for [DeviceVerdict_MlKitCompanion] from core's JSON Schema: each field a
     * required, non-null String, with core's enum where core has one. Core's lengths and
     * `additionalProperties` have no place here (`docs/verdict.md`: no length constraint on the
     * device); core still enforces them on the re-serialised answer.
     */
    fun detail(schemaJson: String): GenerableDetail<DeviceVerdict_MlKitCompanion> {
        val root = Json.parseToJsonElement(schemaJson).jsonObject
        val properties = root.getValue("properties").jsonObject
        val required = root["required"]?.jsonArray?.map { it.jsonPrimitive.content }.orEmpty()
        require(properties.keys.toList() == FIELDS && required == FIELDS) { "the verdict schema's fields are not the four the device shape carries" }
        val guides =
            FIELDS.map { name ->
                val p = properties.getValue(name).jsonObject
                require(p["type"]?.jsonPrimitive?.content == "string") { "verdict schema field $name is not a string" }
                val values = p["enum"]?.jsonArray?.map { it.jsonPrimitive.content }?.toTypedArray()
                GenerableDetail.GuideDetail(name, String::class, false, "", null, null, null, null, values, false, null, null)
            }
        return GenerableDetail(root["title"]?.jsonPrimitive?.content ?: "", guides)
    }

    /**
     * The structured-output schema for `generateObject`: the cloud one ([VerdictSchema.fromCore],
     * so a fallback to the cloud sends the same schema as before), typed as the device class.
     */
    fun objectSchema(schemaJson: String): JsonSchema<DeviceVerdict_MlKitCompanion> {
        val cloud = VerdictSchema.fromCore(schemaJson)
        return JsonSchema.obj(
            properties = cloud.properties.orEmpty(),
            clazz = DeviceVerdict_MlKitCompanion::class,
            optionalProperties = cloud.properties.orEmpty().keys.filterNot { it in cloud.required.orEmpty() },
            title = cloud.title,
        )
    }

    /**
     * The decoded object as the verdict JSON, the four fields in core's order and nothing else.
     * A field ML Kit left unset is written as JSON `null`, which core rejects (`malformed`): the
     * object is carried as it was decoded, never repaired. Anything but the device class is no
     * answer (null).
     */
    fun answerJson(decoded: Any?): String? {
        val v = decoded as? DeviceVerdict_MlKitCompanion ?: return null
        val values = listOf(v.verdict, v.family, v.reason, v.lang)
        return buildJsonObject {
            FIELDS.zip(values).forEach { (k, value) -> put(k, value?.let(::JsonPrimitive) ?: JsonNull) }
        }.toString()
    }

    /**
     * Whether ML Kit will find [DeviceVerdictProvider] (its `META-INF/services` entry is in
     * this build). Without it a typed call fails on the device, and the SDK would fall back to
     * the cloud, so [HybridVerdictModel] then keeps `generateContent`.
     */
    val registered: Boolean by lazy {
        try {
            ServiceLoader.load(GenerableProvider::class.java, GenerableProvider::class.java.classLoader)
                .any { it is DeviceVerdictProvider }
        } catch (e: Throwable) {
            false
        }
    }
}
