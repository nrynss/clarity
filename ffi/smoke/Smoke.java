// Clarity FFI smoke test (JVM, plain Java so it needs only a JDK + the JNA
// jar — no Kotlin compiler). It is a faithful transcription of the JNA
// bindings committed at ffi/kotlin/app/clarity/ffi/clarity_ffi.kt: the same
// `Native.register("clarity_ffi")` direct mapping, the same native symbols,
// the same RustBuffer/CallStatus structs and the same serialization (fields
// in declaration order, big-endian, enums as 1-based ints, options as a tag
// byte). It checks the contract version and every API checksum the generated
// Kotlin checks, so it also proves the committed bindings and the .so agree.
//
// It loads the fixture definitions from core/tests/fixtures/ and the
// test-set allowlist from testset/, runs `assess` and `finalize` on a handful
// of test-set cases, and asserts the same verdicts the Rust tests
// (ffi/tests/surface.rs) assert. Exits non-zero on the first mismatch.
//
// Run it with ffi/smoke/run-smoke.sh, or directly:
//   java -cp jna.jar -Djna.library.path=target/release ffi/smoke/Smoke.java .

import com.sun.jna.Native;
import com.sun.jna.Pointer;
import com.sun.jna.Structure;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

public class Smoke {

    // ---- uniffi runtime structs (as in the generated Kotlin) ---------------

    @Structure.FieldOrder({"capacity", "len", "data"})
    public static class RustBuffer extends Structure {
        public long capacity;
        public long len;
        public Pointer data;

        public static class ByValue extends RustBuffer implements Structure.ByValue {
        }

        ByteBuffer view() {
            return data.getByteBuffer(0, len).order(ByteOrder.BIG_ENDIAN);
        }
    }

    @Structure.FieldOrder({"code", "error_buf"})
    public static class UniffiRustCallStatus extends Structure {
        public byte code;
        public RustBuffer.ByValue error_buf = new RustBuffer.ByValue();
    }

    // ---- the native library (direct mapping, as in the generated Kotlin) ---

    static {
        Native.register(Smoke.class, "clarity_ffi");
    }

    static native int ffi_clarity_ffi_uniffi_contract_version();

    static native int uniffi_clarity_ffi_checksum_func_assemble_prompt();
    static native int uniffi_clarity_ffi_checksum_func_assess();
    static native int uniffi_clarity_ffi_checksum_func_cloud_output_reserve();
    static native int uniffi_clarity_ffi_checksum_func_finalize_model_verdict();
    static native int uniffi_clarity_ffi_checksum_func_output_tokens();
    static native int uniffi_clarity_ffi_checksum_func_parse_model_verdict();
    static native int uniffi_clarity_ffi_checksum_func_redact();
    static native int uniffi_clarity_ffi_checksum_func_verdict_json_schema();
    static native int uniffi_clarity_ffi_checksum_method_assessment_allowlisted();
    static native int uniffi_clarity_ffi_checksum_method_assessment_finalize();
    static native int uniffi_clarity_ffi_checksum_method_assessment_floor();
    static native int uniffi_clarity_ffi_checksum_method_assessment_hits();
    static native int uniffi_clarity_ffi_checksum_method_assessment_reason();
    static native int uniffi_clarity_ffi_checksum_method_assessment_signals();
    static native int uniffi_clarity_ffi_checksum_method_assessment_stage();
    static native int uniffi_clarity_ffi_checksum_method_compileddefinitions_version();
    static native int uniffi_clarity_ffi_checksum_constructor_allowlist_from_json();
    static native int uniffi_clarity_ffi_checksum_constructor_compileddefinitions_from_json();
    static native int uniffi_clarity_ffi_checksum_constructor_compileddefinitions_load();

    static native long uniffi_clarity_ffi_fn_clone_allowlist(long handle, UniffiRustCallStatus err);
    static native void uniffi_clarity_ffi_fn_free_allowlist(long handle, UniffiRustCallStatus err);
    static native long uniffi_clarity_ffi_fn_constructor_allowlist_from_json(
            RustBuffer.ByValue json, UniffiRustCallStatus err);

    static native long uniffi_clarity_ffi_fn_clone_assessment(long handle, UniffiRustCallStatus err);
    static native void uniffi_clarity_ffi_fn_free_assessment(long handle, UniffiRustCallStatus err);
    static native RustBuffer.ByValue uniffi_clarity_ffi_fn_method_assessment_allowlisted(
            long ptr, UniffiRustCallStatus err);
    static native RustBuffer.ByValue uniffi_clarity_ffi_fn_method_assessment_finalize(
            long ptr, RustBuffer.ByValue model, UniffiRustCallStatus err);
    static native RustBuffer.ByValue uniffi_clarity_ffi_fn_method_assessment_floor(
            long ptr, UniffiRustCallStatus err);
    static native RustBuffer.ByValue uniffi_clarity_ffi_fn_method_assessment_hits(
            long ptr, UniffiRustCallStatus err);
    static native RustBuffer.ByValue uniffi_clarity_ffi_fn_method_assessment_reason(
            long ptr, UniffiRustCallStatus err);
    static native RustBuffer.ByValue uniffi_clarity_ffi_fn_method_assessment_signals(
            long ptr, UniffiRustCallStatus err);
    static native RustBuffer.ByValue uniffi_clarity_ffi_fn_method_assessment_stage(
            long ptr, UniffiRustCallStatus err);

    static native long uniffi_clarity_ffi_fn_clone_compileddefinitions(
            long handle, UniffiRustCallStatus err);
    static native void uniffi_clarity_ffi_fn_free_compileddefinitions(
            long handle, UniffiRustCallStatus err);
    static native long uniffi_clarity_ffi_fn_constructor_compileddefinitions_from_json(
            RustBuffer.ByValue json, UniffiRustCallStatus err);
    static native long uniffi_clarity_ffi_fn_constructor_compileddefinitions_load(
            RustBuffer.ByValue path, UniffiRustCallStatus err);

    static native long uniffi_clarity_ffi_fn_func_assess(
            RustBuffer.ByValue defs, long allowlist, RustBuffer.ByValue text,
            RustBuffer.ByValue sender, UniffiRustCallStatus err);
    static native RustBuffer.ByValue uniffi_clarity_ffi_fn_func_redact(
            RustBuffer.ByValue text, UniffiRustCallStatus err);
    static native RustBuffer.ByValue uniffi_clarity_ffi_fn_func_assemble_prompt(
            RustBuffer.ByValue defs, long assessment, RustBuffer.ByValue text,
            RustBuffer.ByValue path, UniffiRustCallStatus err);
    static native RustBuffer.ByValue uniffi_clarity_ffi_fn_func_finalize_model_verdict(
            long assessment, RustBuffer.ByValue raw, RustBuffer.ByValue defs,
            RustBuffer.ByValue lang, UniffiRustCallStatus err);
    static native RustBuffer.ByValue uniffi_clarity_ffi_fn_func_parse_model_verdict(
            RustBuffer.ByValue raw, RustBuffer.ByValue defs, RustBuffer.ByValue lang,
            UniffiRustCallStatus err);
    static native RustBuffer.ByValue uniffi_clarity_ffi_fn_func_verdict_json_schema(
            UniffiRustCallStatus err);
    // u32 crosses as a plain 32-bit int (the Kotlin lifts it to UInt).
    static native int uniffi_clarity_ffi_fn_func_output_tokens(UniffiRustCallStatus err);
    static native int uniffi_clarity_ffi_fn_func_cloud_output_reserve(UniffiRustCallStatus err);

    static native RustBuffer.ByValue ffi_clarity_ffi_rustbuffer_alloc(
            long size, UniffiRustCallStatus err);
    static native void ffi_clarity_ffi_rustbuffer_free(
            RustBuffer.ByValue buf, UniffiRustCallStatus err);

    // ---- FFI mirror of the contract's enums ---------------------------------

    // Verdict: declaration order is the suspicion order; 1-based on the wire.
    static final int VERDICT_REAL = 1, VERDICT_ASK = 2, VERDICT_FAKE = 3;
    static final int STAGE_SETTLED = 1, STAGE_NEEDS_MODEL = 2;
    static final int REASON_DEFINITION_MATCH = 1, REASON_WEAK_DEFINITION_MATCH = 2,
            REASON_RISK_SIGNALS = 3, REASON_ALLOWLISTED = 4, REASON_CAUTION = 5,
            REASON_BENIGN = 6;
    static final int SEVERITY_LOW = 1, SEVERITY_MEDIUM = 2, SEVERITY_HIGH = 3;
    static final int SENDERKEY_PHONE = 1, SENDERKEY_HEADER = 2;
    static final int LANG_EN = 1, LANG_HI = 2, LANG_ML = 3;
    static final int PATH_ON_DEVICE = 1, PATH_CLOUD = 2;
    static final int REJECTION_TOO_LONG = 1, REJECTION_MALFORMED = 2,
            REJECTION_UNKNOWN_FAMILY = 3, REJECTION_WRONG_LANG = 4,
            REJECTION_EMPTY_REASON = 5, REJECTION_REASON_TOO_LONG = 6,
            REJECTION_REASON_NOT_ONE_LINE = 7, REJECTION_FAMILY_WITH_REAL = 8;

    static String verdictName(int v) {
        return switch (v) {
            case VERDICT_REAL -> "REAL";
            case VERDICT_ASK -> "ASK";
            case VERDICT_FAKE -> "FAKE";
            default -> "verdict?" + v;
        };
    }

    static String stageName(int s) {
        return s == STAGE_SETTLED ? "SETTLED" : s == STAGE_NEEDS_MODEL ? "NEEDS_MODEL" : "stage?" + s;
    }

    static String reasonName(int r) {
        return switch (r) {
            case REASON_DEFINITION_MATCH -> "DEFINITION_MATCH";
            case REASON_WEAK_DEFINITION_MATCH -> "WEAK_DEFINITION_MATCH";
            case REASON_RISK_SIGNALS -> "RISK_SIGNALS";
            case REASON_ALLOWLISTED -> "ALLOWLISTED";
            case REASON_CAUTION -> "CAUTION";
            case REASON_BENIGN -> "BENIGN";
            default -> "reason?" + r;
        };
    }

    static String severityName(int s) {
        return switch (s) {
            case SEVERITY_LOW -> "LOW";
            case SEVERITY_MEDIUM -> "MEDIUM";
            case SEVERITY_HIGH -> "HIGH";
            default -> "severity?" + s;
        };
    }

    // ---- uniffi call plumbing (as in the generated Kotlin helpers) ---------

    static final byte CALL_SUCCESS = 0, CALL_ERROR = 1, CALL_UNEXPECTED_ERROR = 2;

    static void check(UniffiRustCallStatus status) {
        if (status.code == CALL_SUCCESS) {
            return;
        }
        if (status.code == CALL_ERROR) {
            // The error buffer carries ClarityFfiError: variant int (1 Io,
            // 2 Json, 3 Invalid), then its fields: one detail string, or for
            // Invalid a sequence of issue strings.
            ByteBuffer buf = status.error_buf.view();
            int variant = readInt(buf);
            String detail = variant == 3
                    ? String.join("; ", readStringSequence(buf))
                    : readString(buf);
            String message = "ClarityFfiException variant " + variant + ": " + detail;
            rustBufferFree(status.error_buf);
            throw new IllegalStateException(message);
        }
        if (status.code == CALL_UNEXPECTED_ERROR) {
            String message = status.error_buf.len > 0
                    ? liftString(status.error_buf)
                    : "Rust panic";
            throw new IllegalStateException("rust panic: " + message);
        }
        throw new IllegalStateException("unknown call status " + status.code);
    }

    static RustBuffer.ByValue rustBufferAlloc(long size) {
        UniffiRustCallStatus status = new UniffiRustCallStatus();
        RustBuffer.ByValue buf = ffi_clarity_ffi_rustbuffer_alloc(size, status);
        check(status);
        if (buf.data == null) {
            throw new IllegalStateException("rustbuffer_alloc returned null data");
        }
        return buf;
    }

    static void rustBufferFree(RustBuffer.ByValue buf) {
        UniffiRustCallStatus status = new UniffiRustCallStatus();
        ffi_clarity_ffi_rustbuffer_free(buf, status);
        check(status);
    }

    /** Lower a String into a fresh RustBuffer holding exactly its UTF-8 bytes. */
    static RustBuffer.ByValue lowerString(String s) {
        byte[] bytes = s.getBytes(StandardCharsets.UTF_8);
        RustBuffer.ByValue buf = rustBufferAlloc(bytes.length);
        buf.data.write(0, bytes, 0, bytes.length);
        return buf;
    }

    /** Lift a String out of a returned RustBuffer (raw bytes, no prefix), freeing it. */
    static String liftString(RustBuffer.ByValue buf) {
        try {
            byte[] bytes = new byte[(int) buf.len];
            buf.data.read(0, bytes, 0, bytes.length);
            return new String(bytes, StandardCharsets.UTF_8);
        } finally {
            rustBufferFree(buf);
        }
    }

    /**
     * Lower a serialized (record/option/enum) value. The caller writes into
     * the buffer's view and the length is then fixed to what was written, as
     * the generated Kotlin's lowerIntoRustBuffer does.
     */
    static RustBuffer.ByValue lowerSerialized(java.util.function.Consumer<ByteBuffer> write,
            long allocationSize) {
        RustBuffer.ByValue rbuf = rustBufferAlloc(allocationSize);
        try {
            ByteBuffer view = rbuf.data.getByteBuffer(0, allocationSize)
                    .order(ByteOrder.BIG_ENDIAN);
            write.accept(view);
            rbuf.writeField("len", (long) view.position());
            return rbuf;
        } catch (RuntimeException e) {
            rustBufferFree(rbuf);
            throw e;
        }
    }

    /** Read a value out of a returned RustBuffer, freeing it. */
    static <T> T liftSerialized(RustBuffer.ByValue buf, java.util.function.Function<ByteBuffer, T> read) {
        try {
            ByteBuffer view = buf.view();
            T value = read.apply(view);
            if (view.hasRemaining()) {
                throw new IllegalStateException("junk remaining in buffer after lifting");
            }
            return value;
        } finally {
            rustBufferFree(buf);
        }
    }

    // ---- serialization primitives (fields in declaration order, big-endian) -

    static int readInt(ByteBuffer buf) {
        return buf.getInt();
    }

    static boolean readBool(ByteBuffer buf) {
        return buf.get() != 0;
    }

    static String readString(ByteBuffer buf) {
        int len = buf.getInt();
        byte[] bytes = new byte[len];
        buf.get(bytes);
        return new String(bytes, StandardCharsets.UTF_8);
    }

    static List<String> readStringSequence(ByteBuffer buf) {
        int len = buf.getInt();
        String[] out = new String[len];
        for (int i = 0; i < len; i++) {
            out[i] = readString(buf);
        }
        return List.of(out);
    }

    /** Hit { family: String, severity: Severity, evidence: Vec<String> } */
    record Hit(String family, int severity, List<String> evidence) {
    }

    static Hit readHit(ByteBuffer buf) {
        return new Hit(readString(buf), readInt(buf), readStringSequence(buf));
    }

    /**
     * Option<SenderKey> { tag; if some: variant int + key String }. Returns
     * null for none, otherwise e.g. "Header(ZEPHBK)".
     */
    static String readSenderKeyOption(ByteBuffer buf) {
        if (buf.get() == 0) {
            return null;
        }
        int variant = readInt(buf);
        String key = readString(buf);
        return (variant == SENDERKEY_PHONE ? "Phone(" : "Header(") + key + ")";
    }

    /** Option<Verdict> argument for finalize: tag byte + enum int (4 bytes). */
    static RustBuffer.ByValue lowerVerdictOption(Integer model) {
        return lowerSerialized(
                view -> {
                    if (model == null) {
                        view.put((byte) 0);
                    } else {
                        view.put((byte) 1).putInt(model);
                    }
                },
                model == null ? 1 : 5);
    }

    /** Option<Arc<CompiledDefinitions>> argument for assess: tag + handle. */
    static RustBuffer.ByValue lowerDefinitionsOption(Long handle) {
        return lowerSerialized(
                view -> {
                    if (handle == null) {
                        view.put((byte) 0);
                    } else {
                        view.put((byte) 1).putLong(handle);
                    }
                },
                handle == null ? 1 : 9);
    }

    /** Option<String> argument: tag + length-prefixed UTF-8 (pessimistic alloc). */
    static RustBuffer.ByValue lowerStringOption(String s) {
        if (s == null) {
            return lowerSerialized(view -> view.put((byte) 0), 1);
        }
        byte[] bytes = s.getBytes(StandardCharsets.UTF_8);
        return lowerSerialized(
                view -> view.put((byte) 1).putInt(bytes.length).put(bytes),
                1 + 4 + 3L * s.length());
    }

    // ---- assertions ----------------------------------------------------------

    static void check(boolean condition, String what) {
        if (!condition) {
            throw new AssertionError(what);
        }
    }

    static void eq(Object expected, Object actual, String what) {
        check(java.util.Objects.equals(expected, actual),
                what + ": expected " + expected + ", got " + actual);
    }

    // ---- the surface, as the generated Kotlin's public API shapes it --------

    static long loadDefinitions(String path) {
        UniffiRustCallStatus status = new UniffiRustCallStatus();
        long handle = uniffi_clarity_ffi_fn_constructor_compileddefinitions_load(
                lowerString(path), status);
        check(status);
        return handle;
    }

    static long allowlistFromJson(String json) {
        UniffiRustCallStatus status = new UniffiRustCallStatus();
        long handle = uniffi_clarity_ffi_fn_constructor_allowlist_from_json(
                lowerString(json), status);
        check(status);
        return handle;
    }

    /** Object arguments are lowered by cloning the handle, as the Kotlin does. */
    static long cloneHandle(java.util.function.BiFunction<Long, UniffiRustCallStatus, Long> clone,
            long handle) {
        UniffiRustCallStatus status = new UniffiRustCallStatus();
        long cloned = clone.apply(handle, status);
        check(status);
        return cloned;
    }

    static long assess(Long defs, long allowlist, String text, String sender) {
        Long defsArg = defs == null ? null
                : cloneHandle(Smoke::uniffi_clarity_ffi_fn_clone_compileddefinitions, defs);
        long allowlistArg = cloneHandle(Smoke::uniffi_clarity_ffi_fn_clone_allowlist, allowlist);
        UniffiRustCallStatus status = new UniffiRustCallStatus();
        long handle = uniffi_clarity_ffi_fn_func_assess(
                lowerDefinitionsOption(defsArg), allowlistArg, lowerString(text),
                lowerStringOption(sender), status);
        check(status);
        return handle;
    }

    /** Method calls also go through a cloned handle, as the Kotlin does. */
    static <T> T callAssessment(
            java.util.function.BiFunction<Long, UniffiRustCallStatus, T> method, long assessment) {
        long ptr = cloneHandle(Smoke::uniffi_clarity_ffi_fn_clone_assessment, assessment);
        UniffiRustCallStatus status = new UniffiRustCallStatus();
        T result = method.apply(ptr, status);
        check(status);
        return result;
    }

    static int floor(long a) {
        return liftSerialized(callAssessment(Smoke::uniffi_clarity_ffi_fn_method_assessment_floor, a),
                Smoke::readInt);
    }

    static int stage(long a) {
        return liftSerialized(callAssessment(Smoke::uniffi_clarity_ffi_fn_method_assessment_stage, a),
                Smoke::readInt);
    }

    static int reason(long a) {
        return liftSerialized(callAssessment(Smoke::uniffi_clarity_ffi_fn_method_assessment_reason, a),
                Smoke::readInt);
    }

    static String allowlisted(long a) {
        return liftSerialized(
                callAssessment(Smoke::uniffi_clarity_ffi_fn_method_assessment_allowlisted, a),
                Smoke::readSenderKeyOption);
    }

    static List<Hit> hits(long a) {
        return liftSerialized(callAssessment(Smoke::uniffi_clarity_ffi_fn_method_assessment_hits, a),
                buf -> {
                    int len = readInt(buf);
                    Hit[] out = new Hit[len];
                    for (int i = 0; i < len; i++) {
                        out[i] = readHit(buf);
                    }
                    return List.of(out);
                });
    }

    static boolean[] signals(long a) {
        return liftSerialized(
                callAssessment(Smoke::uniffi_clarity_ffi_fn_method_assessment_signals, a),
                buf -> new boolean[] {
                        readBool(buf), // money
                        readBool(buf), // otp
                        readBool(buf), // credentials
                        readBool(buf), // urgency
                        readBool(buf), // link
                        readBool(buf), // phone_number
                });
    }

    static int finalizeVerdict(long a, Integer model) {
        long ptr = cloneHandle(Smoke::uniffi_clarity_ffi_fn_clone_assessment, a);
        RustBuffer.ByValue modelBuf = lowerVerdictOption(model);
        UniffiRustCallStatus status = new UniffiRustCallStatus();
        RustBuffer.ByValue out = uniffi_clarity_ffi_fn_method_assessment_finalize(
                ptr, modelBuf, status);
        check(status);
        return liftSerialized(out, Smoke::readInt);
    }

    static String redact(String text) {
        UniffiRustCallStatus status = new UniffiRustCallStatus();
        RustBuffer.ByValue out = uniffi_clarity_ffi_fn_func_redact(lowerString(text), status);
        check(status);
        return liftString(out);
    }

    /** Lower a fieldless enum argument: its 1-based variant as a 4-byte int. */
    static RustBuffer.ByValue lowerEnum(int variant) {
        return lowerSerialized(view -> view.putInt(variant), 4);
    }

    /** Option<String> result field. */
    static String readStringOption(ByteBuffer buf) {
        return buf.get() == 0 ? null : readString(buf);
    }

    /** Prompt { text, lang, path, estimated_tokens: u64, truncated, message_share: u64 } */
    record Prompt(String text, int lang, int path, long estimatedTokens, boolean truncated,
            long messageShare) {
    }

    /** ModelVerdict { verdict, family: Option<String>, reason, lang } */
    record ModelVerdictOut(int verdict, String family, String reason, int lang) {
    }

    /** Finalized { verdict, answer: Option<ModelVerdict>, rejection: Option<Rejection> } */
    record Finalized(int verdict, ModelVerdictOut answer, Integer rejection) {
    }

    static Prompt readPrompt(ByteBuffer buf) {
        return new Prompt(readString(buf), readInt(buf), readInt(buf), buf.getLong(),
                readBool(buf), buf.getLong());
    }

    static ModelVerdictOut readModelVerdict(ByteBuffer buf) {
        return new ModelVerdictOut(readInt(buf), readStringOption(buf), readString(buf),
                readInt(buf));
    }

    static Finalized readFinalized(ByteBuffer buf) {
        int verdict = readInt(buf);
        ModelVerdictOut answer = buf.get() == 0 ? null : readModelVerdict(buf);
        Integer rejection = buf.get() == 0 ? null : readInt(buf);
        return new Finalized(verdict, answer, rejection);
    }

    /** Option<Arc<CompiledDefinitions>> argument: a cloned handle, or none. */
    static Long cloneDefinitions(Long defs) {
        return defs == null ? null
                : cloneHandle(Smoke::uniffi_clarity_ffi_fn_clone_compileddefinitions, defs);
    }

    /**
     * prompt::assemble. A ClarityPromptError (OverBudget) is thrown; the
     * test never reaches it.
     */
    static Prompt assemblePrompt(Long defs, long assessment, String text, int path) {
        Long defsArg = cloneDefinitions(defs);
        long assessmentArg = cloneHandle(Smoke::uniffi_clarity_ffi_fn_clone_assessment, assessment);
        UniffiRustCallStatus status = new UniffiRustCallStatus();
        RustBuffer.ByValue out = uniffi_clarity_ffi_fn_func_assemble_prompt(
                lowerDefinitionsOption(defsArg), assessmentArg, lowerString(text),
                lowerEnum(path), status);
        if (status.code == CALL_ERROR) {
            ByteBuffer buf = status.error_buf.view();
            int variant = readInt(buf);
            long fixed = buf.getLong();
            rustBufferFree(status.error_buf);
            throw new IllegalStateException("ClarityPromptError variant " + variant
                    + ": prompt without its message is ~" + fixed + " tokens");
        }
        check(status);
        return liftSerialized(out, Smoke::readPrompt);
    }

    /**
     * model_verdict::parse. Returns a ModelVerdictOut when the answer is
     * accepted, or the Integer rejection kind (ModelAnswerError) when not.
     */
    static Object parseModelVerdict(String raw, Long defs, int lang) {
        Long defsArg = cloneDefinitions(defs);
        UniffiRustCallStatus status = new UniffiRustCallStatus();
        RustBuffer.ByValue out = uniffi_clarity_ffi_fn_func_parse_model_verdict(
                lowerString(raw), lowerDefinitionsOption(defsArg), lowerEnum(lang), status);
        if (status.code == CALL_ERROR) {
            ByteBuffer buf = status.error_buf.view();
            int variant = readInt(buf); // ModelAnswerError::Rejected is the only variant
            check(variant == 1, "ModelAnswerError variant " + variant);
            int rejection = readInt(buf);
            rustBufferFree(status.error_buf);
            return rejection;
        }
        check(status);
        return liftSerialized(out, Smoke::readModelVerdict);
    }

    /** model_verdict::finalize: raw answer text (or none) in, the Finalized result out. */
    static Finalized finalizeModelVerdict(long assessment, String raw, Long defs, int lang) {
        long assessmentArg = cloneHandle(Smoke::uniffi_clarity_ffi_fn_clone_assessment, assessment);
        Long defsArg = cloneDefinitions(defs);
        UniffiRustCallStatus status = new UniffiRustCallStatus();
        RustBuffer.ByValue out = uniffi_clarity_ffi_fn_func_finalize_model_verdict(
                assessmentArg, lowerStringOption(raw), lowerDefinitionsOption(defsArg),
                lowerEnum(lang), status);
        check(status);
        return liftSerialized(out, Smoke::readFinalized);
    }

    static String verdictJsonSchema() {
        UniffiRustCallStatus status = new UniffiRustCallStatus();
        RustBuffer.ByValue out = uniffi_clarity_ffi_fn_func_verdict_json_schema(status);
        check(status);
        return liftString(out);
    }

    static long outputTokens() {
        UniffiRustCallStatus status = new UniffiRustCallStatus();
        int out = uniffi_clarity_ffi_fn_func_output_tokens(status);
        check(status);
        return Integer.toUnsignedLong(out);
    }

    static long cloudOutputReserve() {
        UniffiRustCallStatus status = new UniffiRustCallStatus();
        int out = uniffi_clarity_ffi_fn_func_cloud_output_reserve(status);
        check(status);
        return Integer.toUnsignedLong(out);
    }

    static void freeAssessment(long a) {
        UniffiRustCallStatus status = new UniffiRustCallStatus();
        uniffi_clarity_ffi_fn_free_assessment(a, status);
        check(status);
    }

    // ---- the checks -----------------------------------------------------------

    public static void main(String[] args) throws Exception {
        Path root = Path.of(args.length > 0 ? args[0] : ".");

        // The library must be the bindings' contract: same version, same
        // checksums as the committed clarity_ffi.kt asserts.
        eq(30, ffi_clarity_ffi_uniffi_contract_version(), "uniffi contract version");
        eq(11758, uniffi_clarity_ffi_checksum_func_assess() & 0xFFFF, "checksum assess");
        eq(24672, uniffi_clarity_ffi_checksum_func_redact() & 0xFFFF, "checksum redact");
        eq(33584, uniffi_clarity_ffi_checksum_method_assessment_allowlisted() & 0xFFFF,
                "checksum allowlisted");
        eq(29026, uniffi_clarity_ffi_checksum_method_assessment_finalize() & 0xFFFF,
                "checksum finalize");
        eq(64928, uniffi_clarity_ffi_checksum_method_assessment_floor() & 0xFFFF, "checksum floor");
        eq(45749, uniffi_clarity_ffi_checksum_method_assessment_hits() & 0xFFFF, "checksum hits");
        eq(32053, uniffi_clarity_ffi_checksum_method_assessment_reason() & 0xFFFF,
                "checksum reason");
        eq(65252, uniffi_clarity_ffi_checksum_method_assessment_signals() & 0xFFFF,
                "checksum signals");
        eq(25533, uniffi_clarity_ffi_checksum_method_assessment_stage() & 0xFFFF, "checksum stage");
        eq(40493, uniffi_clarity_ffi_checksum_method_compileddefinitions_version() & 0xFFFF,
                "checksum compileddefinitions_version");
        eq(26009, uniffi_clarity_ffi_checksum_constructor_allowlist_from_json() & 0xFFFF,
                "checksum allowlist_from_json");
        eq(26355, uniffi_clarity_ffi_checksum_constructor_compileddefinitions_from_json() & 0xFFFF,
                "checksum compileddefinitions_from_json");
        eq(10068, uniffi_clarity_ffi_checksum_constructor_compileddefinitions_load() & 0xFFFF,
                "checksum compileddefinitions_load");
        eq(38325, uniffi_clarity_ffi_checksum_func_assemble_prompt() & 0xFFFF,
                "checksum assemble_prompt");
        eq(16021, uniffi_clarity_ffi_checksum_func_finalize_model_verdict() & 0xFFFF,
                "checksum finalize_model_verdict");
        eq(43626, uniffi_clarity_ffi_checksum_func_parse_model_verdict() & 0xFFFF,
                "checksum parse_model_verdict");
        eq(14113, uniffi_clarity_ffi_checksum_func_verdict_json_schema() & 0xFFFF,
                "checksum verdict_json_schema");
        eq(28938, uniffi_clarity_ffi_checksum_func_output_tokens() & 0xFFFF,
                "checksum output_tokens");
        eq(47763, uniffi_clarity_ffi_checksum_func_cloud_output_reserve() & 0xFFFF,
                "checksum cloud_output_reserve");
        System.out.println("PASS contract version and 19 API checksums match the generated Kotlin");

        long defs = loadDefinitions(
                root.resolve("core/tests/fixtures/defs_small.json").toString());
        long allowlist = allowlistFromJson(
                Files.readString(root.resolve("testset/allowlist.json")));
        System.out.println("PASS fixture definitions and test-set allowlist load through the bindings");

        // en-015: FAKE by a high-severity family hit (the look-alike sender's
        // low family matches too and sorts behind); settled; the model cannot
        // rescue it.
        long a = assess(defs, allowlist,
                "Dear customer, your Zephyr Bank account will be blocked today. Update your KYC immediately at http://zephyr-kyc.example/upd",
                "AX-ZEPHBNK");
        eq(verdictName(VERDICT_FAKE), verdictName(floor(a)), "en-015 floor");
        eq(stageName(STAGE_SETTLED), stageName(stage(a)), "en-015 stage");
        eq(reasonName(REASON_DEFINITION_MATCH), reasonName(reason(a)), "en-015 reason");
        eq(VERDICT_FAKE, finalizeVerdict(a, null), "en-015 finalize(no model)");
        eq(VERDICT_FAKE, finalizeVerdict(a, VERDICT_REAL), "en-015 finalize(REAL) stays FAKE");
        List<Hit> hits = hits(a);
        eq(2, hits.size(), "en-015 hit count");
        eq("kyc-account-block", hits.get(0).family(), "en-015 strongest hit family");
        eq(severityName(SEVERITY_HIGH), severityName(hits.get(0).severity()), "en-015 strongest hit severity");
        check(!hits.get(0).evidence().isEmpty(), "en-015 hit evidence non-empty");
        eq("lookalike-bank-sender", hits.get(1).family(), "en-015 second hit family");
        eq(severityName(SEVERITY_LOW), severityName(hits.get(1).severity()), "en-015 second hit severity");
        eq(null, allowlisted(a), "en-015 look-alike sender is not allowlisted");
        freeAssessment(a);
        System.out.println("PASS en-015 (FAKE, kyc-block, invariant holds against a REAL model answer)");

        // en-016: FAKE by a medium-severity family hit.
        a = assess(defs, allowlist,
                "Your parcel could not be delivered due to incomplete address. Pay Rs 25 redelivery fee within 12 hours: http://parcel-redeliver.example",
                "+91 01999 00123");
        eq(VERDICT_FAKE, floor(a), "en-016 floor");
        eq(STAGE_SETTLED, stage(a), "en-016 stage");
        eq("fee-to-receive", hits(a).get(0).family(), "en-016 hit family");
        eq(SEVERITY_MEDIUM, hits(a).get(0).severity(), "en-016 hit severity");
        eq(VERDICT_FAKE, finalizeVerdict(a, VERDICT_REAL), "en-016 finalize(REAL) stays FAKE");
        freeAssessment(a);
        System.out.println("PASS en-016 (FAKE, courier fee, invariant holds)");

        // en-045: an allowlisted sender asking for money is ASK (risk signals
        // beat the allowlist) and stays ASK against a REAL model answer.
        a = assess(defs, allowlist,
                "Your electricity bill of Rs 1,140 for October is due on 20-Nov. Pay via the Periyar Power app. Ignore if already paid.",
                "AX-PRNPWR");
        eq(VERDICT_ASK, floor(a), "en-045 floor");
        eq(STAGE_NEEDS_MODEL, stage(a), "en-045 stage");
        eq(REASON_RISK_SIGNALS, reason(a), "en-045 reason");
        check(signals(a)[0], "en-045 money signal");
        eq(VERDICT_ASK, finalizeVerdict(a, null), "en-045 finalize(no model)");
        eq(VERDICT_ASK, finalizeVerdict(a, VERDICT_REAL), "en-045 finalize(REAL) stays ASK");
        freeAssessment(a);
        System.out.println("PASS en-045 (ASK, risk signals beat the allowlist, invariant holds)");

        // en-047: a real contact asking for money — phone allowlist key, still
        // ASK, and the model cannot lower it.
        a = assess(defs, allowlist,
                "Hey, can you send me 3000 till Monday? Stuck at the hospital, will return.",
                "+91 01234 56702");
        eq(VERDICT_ASK, floor(a), "en-047 floor");
        eq(REASON_RISK_SIGNALS, reason(a), "en-047 reason");
        eq("Phone(0123456702)", allowlisted(a), "en-047 allowlist key");
        eq(VERDICT_ASK, finalizeVerdict(a, VERDICT_REAL), "en-047 finalize(REAL) stays ASK");
        freeAssessment(a);
        System.out.println("PASS en-047 (ASK, contact phone key, invariant holds)");

        // en-001: a genuine OTP delivery from the bank — floor REAL, asked of the
        // model (T1.3d), header allowlist key.
        a = assess(defs, allowlist,
                "482913 is your OTP to log in to Zephyr Bank net banking. Valid for 5 mins. Do not share it with anyone. Bank never asks for OTP.",
                "AX-ZEPHBK");
        eq(VERDICT_REAL, floor(a), "en-001 floor");
        eq(STAGE_NEEDS_MODEL, stage(a), "en-001 stage");
        eq(REASON_ALLOWLISTED, reason(a), "en-001 reason");
        eq("Header(ZEPHBK)", allowlisted(a), "en-001 allowlist key");
        eq(0, hits(a).size(), "en-001 no hits");
        eq(VERDICT_REAL, finalizeVerdict(a, null), "en-001 finalize(no model) is REAL");
        freeAssessment(a);
        System.out.println("PASS en-001 (REAL floor, needs the model, bank header key)");

        // en-012: unknown benign sender — floor REAL but the model must clear
        // it: no answer means ASK.
        a = assess(defs, allowlist,
                "Hi, this is the class teacher. The parent meeting is moved to Friday 4 PM. Thank you.",
                null);
        eq(VERDICT_REAL, floor(a), "en-012 floor");
        eq(STAGE_NEEDS_MODEL, stage(a), "en-012 stage");
        eq(REASON_BENIGN, reason(a), "en-012 reason");
        eq(VERDICT_ASK, finalizeVerdict(a, null), "en-012 finalize(no model) is ASK");
        eq(VERDICT_REAL, finalizeVerdict(a, VERDICT_REAL), "en-012 finalize(REAL) is REAL");
        freeAssessment(a);
        System.out.println("PASS en-012 (benign unknown: ASK unchecked, REAL once the model clears it)");

        // No definitions at all: the signal rows still route.
        a = assess(null, allowlist, "Share the OTP you just received", null);
        eq(VERDICT_ASK, floor(a), "no-defs floor");
        eq(REASON_RISK_SIGNALS, reason(a), "no-defs reason");
        check(signals(a)[1], "otp signal");
        eq(VERDICT_ASK, finalizeVerdict(a, VERDICT_REAL), "no-defs finalize(REAL) stays ASK");
        freeAssessment(a);
        // The allowlist row neither (the case ffi/tests/surface.rs pins with
        // the same sender): floor Real, asked of the model, on the header key alone.
        a = assess(null, allowlist, "Rs 500 debited from A/c XX4521.", "VM-ZEPHBK-T");
        eq(VERDICT_REAL, floor(a), "no-defs allowlist floor");
        eq(STAGE_NEEDS_MODEL, stage(a), "no-defs allowlist stage");
        eq(REASON_ALLOWLISTED, reason(a), "no-defs allowlist reason");
        eq("Header(ZEPHBK)", allowlisted(a), "no-defs allowlist key");
        freeAssessment(a);
        System.out.println("PASS assess with no definitions routes the OTP signal and the allowlist row");

        // Redaction through the same library.
        String original = "Dear customer, update your KYC at http://zephyr-kyc.example/upd?token=482913 - code 482913, call +91 01234 56789";
        String once = redact(original);
        eq(once, redact(once), "redact is idempotent");
        check(once.contains("http://zephyr-kyc.example/[PATH]"),
                "path and query dropped: " + once);
        check(!once.contains("token="), "query dropped: " + once);
        check(!once.contains("482913"), "the OTP digits are gone: " + once);
        check(once.contains("[CODE]"), "digit runs become codes: " + once);
        System.out.println("PASS redact strips paths, queries and digit runs, and is idempotent");

        // ---- the verdict contract (T3.1's surface, through the bindings) ---

        // en-045 again: ASK on risk signals, needs the model.
        String en045 = "Your electricity bill of Rs 1,140 for October is due on 20-Nov. Pay via the Periyar Power app. Ignore if already paid.";
        a = assess(defs, allowlist, en045, "AX-PRNPWR");
        eq(VERDICT_ASK, floor(a), "en-045 floor (contract)");

        // A valid model answer that says REAL: it parses, and the invariant
        // still gives ASK because a money signal is present.
        String rawReal = "{\"verdict\": \"REAL\", \"family\": \"none\", \"reason\": \"An ordinary bill reminder with a payment request.\", \"lang\": \"en\"}";
        Object parsed = parseModelVerdict(rawReal, defs, LANG_EN);
        check(parsed instanceof ModelVerdictOut, "valid answer parses: " + parsed);
        ModelVerdictOut mv = (ModelVerdictOut) parsed;
        eq(VERDICT_REAL, mv.verdict(), "parsed verdict");
        eq(null, mv.family(), "family none parses to no family");
        eq(LANG_EN, mv.lang(), "parsed lang");
        Finalized fin = finalizeModelVerdict(a, rawReal, defs, LANG_EN);
        eq(VERDICT_ASK, fin.verdict(), "en-045 REAL answer finalizes to ASK through the invariant");
        eq(VERDICT_REAL, fin.answer().verdict(), "accepted answer is kept");
        eq(null, fin.rejection(), "accepted answer has no rejection");
        System.out.println("PASS model answer REAL on en-045 finalizes to ASK through the bindings");

        // A family id from the loaded definitions is accepted; FAKE stands.
        String rawFake = "{\"verdict\": \"FAKE\", \"family\": \"kyc-account-block\", \"reason\": \"Asks for a KYC update through a link.\", \"lang\": \"en\"}";
        fin = finalizeModelVerdict(a, rawFake, defs, LANG_EN);
        eq(VERDICT_FAKE, fin.verdict(), "FAKE answer with a known family is FAKE");
        eq("kyc-account-block", fin.answer().family(), "known family id kept");
        // An id the definitions do not hold is rejected: no answer.
        fin = finalizeModelVerdict(a, rawFake.replace("kyc-account-block", "invented-family"),
                defs, LANG_EN);
        eq(null, fin.answer(), "unknown family is no answer");
        eq(REJECTION_UNKNOWN_FAMILY, fin.rejection(), "unknown family rejection kind");
        eq(VERDICT_ASK, fin.verdict(), "unknown family finalizes to the no-answer verdict");

        // One json fence around valid JSON is accepted, like the bare object.
        String fenced = "```json\n" + rawReal + "\n```";
        fin = finalizeModelVerdict(a, fenced, defs, LANG_EN);
        eq(null, fin.rejection(), "json-fenced answer is accepted");
        check(fin.answer() != null, "json-fenced answer carries the answer");
        eq(VERDICT_ASK, fin.verdict(), "json-fenced REAL on en-045 finalizes to ASK");

        // The fence is presentation: any tag, or none, and an unclosed one, are
        // accepted too.
        eq(null, finalizeModelVerdict(a, "```js\n" + rawReal + "\n```", defs, LANG_EN).rejection(),
                "js-fenced answer is accepted");
        eq(null, finalizeModelVerdict(a, "```json\n" + rawReal, defs, LANG_EN).rejection(),
                "answer with no closing fence is accepted");

        // A malformed answer (prose after the fence) is no answer:
        // finalize(None), with its rejection kind.
        String jsFenced = "```json\n" + rawReal + "\n```\nHope this helps!";
        Object rejected = parseModelVerdict(jsFenced, defs, LANG_EN);
        eq(REJECTION_MALFORMED, rejected, "answer with prose after the fence is malformed");
        fin = finalizeModelVerdict(a, jsFenced, defs, LANG_EN);
        eq(null, fin.answer(), "malformed answer carries no answer");
        eq(REJECTION_MALFORMED, fin.rejection(), "malformed answer rejection kind");
        eq(finalizeVerdict(a, null), fin.verdict(), "malformed answer finalizes as finalize(None)");
        // No model answer at all: finalize(None), with no rejection.
        fin = finalizeModelVerdict(a, null, defs, LANG_EN);
        eq(null, fin.rejection(), "no answer has no rejection");
        eq(VERDICT_ASK, fin.verdict(), "no answer on en-045 is ASK");
        freeAssessment(a);
        System.out.println("PASS malformed answer is finalize(None) with its rejection kind");

        // The cloud-path prompt is redacted; the on-device prompt is not.
        String link = "Your electricity bill of Rs 1,140 for October is due on 20-Nov. Pay via http://periyar-pay.example/bill?ref=482913 . Ignore if already paid.";
        a = assess(defs, allowlist, link, "AX-PRNPWR");
        Prompt cloud = assemblePrompt(defs, a, link, PATH_CLOUD);
        eq(PATH_CLOUD, cloud.path(), "cloud prompt path");
        eq(LANG_EN, cloud.lang(), "prompt lang");
        check(cloud.text().contains("periyar-pay.example/[PATH]"),
                "cloud prompt redacts the link path: " + cloud.text());
        check(!cloud.text().contains("482913") && !cloud.text().contains("ref="),
                "cloud prompt drops the digits and the query");
        check(cloud.text().contains("<message>") && cloud.text().contains("</message>"),
                "cloud prompt holds the message in delimiters");
        check(cloud.text().contains("floor: ASK"), "cloud prompt carries the checker floor");
        check(cloud.estimatedTokens() <= 3400, "prompt within the 3,400-token budget");
        Prompt device = assemblePrompt(defs, a, link, PATH_ON_DEVICE);
        eq(PATH_ON_DEVICE, device.path(), "on-device prompt path");
        check(device.text().contains("http://periyar-pay.example/bill?ref=482913"),
                "on-device prompt sends the message as received");
        freeAssessment(a);
        System.out.println("PASS cloud-path prompt is redacted, on-device prompt is as received");

        // The schema string is the one docs/verdict.md carries.
        String schema = verdictJsonSchema();
        String doc = Files.readString(root.resolve("docs/verdict.md"));
        String open = "<!-- schema:start -->", close = "<!-- schema:end -->";
        int from = doc.indexOf(open), to = doc.indexOf(close);
        check(from >= 0 && to > from, "schema markers in docs/verdict.md");
        String block = doc.substring(from + open.length(), to).trim();
        check(block.startsWith("```json") && block.endsWith("```"), "schema block is a json fence");
        String docSchema = block.substring("```json".length(), block.length() - 3).trim();
        eq(docSchema, schema.trim(), "verdict JSON Schema matches docs/verdict.md");
        System.out.println("PASS verdict JSON Schema matches docs/verdict.md");

        // The two answer reserves the app sets as maxOutputTokens (docs/verdict.md:
        // 256 on the device, 2,048 in the cloud), read from core's budget.
        eq(256L, outputTokens(), "on-device output reserve (budget::OUTPUT_TOKENS)");
        eq(2048L, cloudOutputReserve(), "cloud output reserve (budget::CLOUD_OUTPUT_RESERVE)");
        System.out.println("PASS output reserves: on device 256, cloud 2048, from core's budget");

        System.out.println("SMOKE TEST PASSED");
    }
}
