package app.clarity.android.model

import com.google.firebase.ai.type.JsonSchema
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/**
 * Core's verdict JSON Schema (`verdict_json_schema()`, the block in `docs/verdict.md`) as the
 * SDK's [JsonSchema], for the cloud's structured output. The SDK's schema type has no string
 * lengths, `$schema` or `additionalProperties`, so those are dropped here and enforced by
 * core's parser, which checks every rule itself; the types, the enums, the required fields
 * and the title are carried over as core states them. Anything this cannot carry faithfully
 * (another type, a nested object) is refused rather than guessed.
 */
object VerdictSchema {
    fun fromCore(schemaJson: String): JsonSchema<JsonObject> {
        val root = Json.parseToJsonElement(schemaJson).jsonObject
        require(root.string("type") == "object") { "the verdict schema's root is not an object" }
        val required = root["required"]?.jsonArray?.map { it.jsonPrimitive.content }.orEmpty()
        val properties =
            root.getValue("properties").jsonObject.mapValues { (name, value) -> property(name, value.jsonObject) }
        require(properties.keys.containsAll(required)) { "the verdict schema requires an undeclared field" }
        return JsonSchema.obj(
            properties = properties,
            optionalProperties = properties.keys.filterNot { it in required },
            title = root.string("title"),
        )
    }

    private fun property(name: String, p: JsonObject): JsonSchema<*> {
        require(p.string("type") == "string") { "verdict schema field $name is not a string" }
        val values = p["enum"]?.jsonArray?.map { it.jsonPrimitive.content }
        return if (values != null) JsonSchema.enumeration(values) else JsonSchema.string()
    }

    private fun JsonObject.string(key: String): String? = (this[key] as? JsonPrimitive)?.takeIf { it.isString }?.content
}
