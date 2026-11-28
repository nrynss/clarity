package app.clarity.android.verdict

import app.clarity.android.R
import app.clarity.android.allowlist.AllowlistRepository
import app.clarity.android.allowlist.AllowlistedContact
import app.clarity.android.allowlist.TrustedContact
import app.clarity.android.intake.IntakeOutcome
import app.clarity.android.intake.IntakeResult
import app.clarity.android.intake.Provisional
import app.clarity.android.model.AnswerPath
import app.clarity.android.model.AnsweringModel
import app.clarity.android.model.ModelOutcome
import app.clarity.android.model.OnDeviceCheck
import app.clarity.android.report.ReportChannel
import app.clarity.ffi.SenderKey
import app.clarity.ffi.Signals
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict

/** The screen's colour and glyph: one per final verdict, one for the wait, one for a problem. */
enum class Tone { PENDING, REAL, ASK, FAKE, PROBLEM }

/** The one action a screen offers (FAKE has its two: block and report). */
enum class Action { NONE, FORWARD, BLOCK_AND_REPORT, BACK }

/** An argument to a string resource: text from the data, another resource, or resources joined into a list. */
sealed interface Arg {
    data class Plain(val text: String) : Arg

    data class Res(val id: Int) : Arg

    data class Joined(val ids: List<Int>) : Arg
}

/** One line of the screen: a string resource and its arguments. Every word the screen shows is a resource (P9 adds translations). */
data class Line(val res: Int, val args: List<Arg> = emptyList()) {
    constructor(res: Int, first: String, vararg rest: String) : this(res, (listOf(first) + rest).map { Arg.Plain(it) })
}

/**
 * Everything the verdict screen shows for one state, decided here so the rules are tested on
 * the JVM: [final] is false for every state but a finished check, and a non-final screen is
 * never [Tone.REAL] and never says REAL.
 */
data class Screen(
    val tone: Tone,
    val headline: Int,
    val final: Boolean,
    /** The family's name, for a FAKE or ASK that matched one, from the definitions pack. */
    val family: String? = null,
    val lines: List<Line> = emptyList(),
    /** Where the verdict came from: a short chip and a sentence. */
    val chip: Line? = null,
    val source: Line? = null,
    val action: Action = Action.NONE,
    val forward: Line? = null,
    /** An ASK or an unrecognised verdict can be submitted with consent (T6.1). */
    val submitWithConsent: Boolean = false,
    val waiting: Boolean = false,
    /**
     * T5.3f: set only on a finished check whose floor was kept because the check could not
     * finish (a failed or unusable model attempt, never a model answer). Never set while the
     * screen is still provisional, and never before the model has had its chance.
     */
    val incompleteNote: Line? = null,
)

/**
 * What the screen looks up besides the state: family words, allowlisted contacts, the trusted
 * contact, and what the start-up model check found ([onDevice], T5.11), which says where the wait
 * is happening.
 */
data class Lookups(
    val family: (String) -> FamilyText? = { null },
    val contacts: List<AllowlistedContact> = emptyList(),
    val trusted: TrustedContact? = null,
    val onDevice: OnDeviceCheck = OnDeviceCheck.UNKNOWN,
)

object VerdictPresentation {
    fun screen(state: VerdictState, look: Lookups): Screen =
        when (state) {
            VerdictState.Idle -> Screen(Tone.PROBLEM, R.string.verdict_idle_title, final = false, lines = listOf(Line(R.string.verdict_idle)), action = Action.BACK)
            is VerdictState.Reading -> Screen(Tone.PENDING, R.string.verdict_reading_title, final = false, lines = listOf(Line(R.string.verdict_reading)), waiting = true)
            is VerdictState.Checking -> checking(state.provisional, look)
            is VerdictState.Done -> done(state.result, look)
            is VerdictState.Problem -> problem(state.outcome)
        }

    /**
     * The wait while the model runs. The floor is shown as "so far" in the neutral tone, never
     * as a verdict: the model can only raise it, and a floor of REAL is not safe until the
     * model has answered (the safety invariant).
     */
    private fun checking(p: Provisional, look: Lookups): Screen {
        val family = p.families.firstNotNullOfOrNull(look.family)
        val soFar =
            when (p.floor) {
                Verdict.FAKE -> Line(R.string.verdict_so_far_fake)
                Verdict.ASK -> Line(R.string.verdict_so_far_ask)
                Verdict.REAL -> p.matched?.let { Line(R.string.verdict_so_far_trusted, listOf(matched(it, look))) } ?: Line(R.string.verdict_so_far_nothing)
            }
        return Screen(
            tone = Tone.PENDING,
            headline = R.string.verdict_checking_title,
            final = false,
            family = family?.name?.takeIf { p.floor != Verdict.REAL },
            lines = listOf(soFar, Line(R.string.verdict_checking_not_final)),
            chip = waitingChip(look.onDevice),
            source = waitingSource(look.onDevice),
            waiting = true,
        )
    }

    /**
     * T5.11: where the wait is happening, from the start-up model check. Both on-device models
     * unavailable means the cloud; at least one available means this phone; not known yet names
     * neither place, and so has no chip.
     */
    private fun waitingChip(onDevice: OnDeviceCheck): Line? =
        when (onDevice) {
            OnDeviceCheck.AVAILABLE -> Line(R.string.verdict_chip_device_waiting)
            OnDeviceCheck.UNAVAILABLE -> Line(R.string.verdict_chip_cloud)
            OnDeviceCheck.UNKNOWN -> null
        }

    private fun waitingSource(onDevice: OnDeviceCheck): Line =
        when (onDevice) {
            OnDeviceCheck.AVAILABLE -> Line(R.string.verdict_checking_on_phone)
            OnDeviceCheck.UNAVAILABLE -> Line(R.string.verdict_checking_in_cloud)
            OnDeviceCheck.UNKNOWN -> Line(R.string.verdict_checking_somewhere)
        }

    private fun done(r: IntakeResult, look: Lookups): Screen {
        val family = r.families.firstNotNullOfOrNull(look.family)
        val (chip, source) = source(r)
        // An ASK is unrecognised by definition; a FAKE with no known family was raised by the
        // model on something new. Both are worth a consented submission. A recognised signature
        // hit and a REAL are not (the brain rejects REAL).
        val submitWithConsent = r.verdict == Verdict.ASK || (r.verdict == Verdict.FAKE && family == null)
        val screen = when (r.verdict) {
            Verdict.REAL ->
                Screen(
                    tone = Tone.REAL,
                    headline = R.string.verdict_real,
                    final = true,
                    lines = listOf(r.matched?.let { realWhy(it, look) } ?: Line(R.string.verdict_real_checked)),
                    chip = chip,
                    source = source,
                )
            Verdict.FAKE ->
                Screen(
                    tone = Tone.FAKE,
                    headline = R.string.verdict_fake,
                    final = true,
                    family = family?.name,
                    lines =
                        buildList {
                            if (family == null) add(Line(R.string.verdict_fake_no_family)) else if (family.explanation.isNotEmpty()) add(Line(R.string.verdict_plain, family.explanation))
                            add(family?.action?.takeIf { it.isNotEmpty() }?.let { Line(R.string.verdict_plain, it) } ?: Line(R.string.verdict_fake_advice))
                        },
                    chip = chip,
                    source = source,
                    action = Action.BLOCK_AND_REPORT,
                    submitWithConsent = submitWithConsent,
                )
            Verdict.ASK ->
                Screen(
                    tone = Tone.ASK,
                    headline = R.string.verdict_ask,
                    final = true,
                    family = family?.name,
                    lines =
                        buildList {
                            add(if (family == null) Line(R.string.verdict_ask_unknown) else Line(R.string.verdict_ask_family))
                            asks(r.signals)?.let { add(it) }
                            add(Line(R.string.verdict_ask_advice))
                        },
                    chip = chip,
                    source = source,
                    action = Action.FORWARD,
                    submitWithConsent = submitWithConsent,
                    forward = look.trusted?.let { Line(R.string.verdict_forward_to, it.name.ifBlank { it.number }) } ?: Line(R.string.verdict_forward_choose),
                )
        }
        return screen.copy(incompleteNote = if (keptFloorBecauseIncomplete(r)) Line(R.string.verdict_incomplete_note) else null)
    }

    /**
     * T5.3f: the floor is shown as the final verdict because no usable model answer came back —
     * a call was attempted but it failed, timed out, or core could not use its answer. A settled
     * verdict (NOT_NEEDED) or a model answer (ACCEPTED) is the real verdict, not a kept floor, so
     * neither gets the note. This is only ever called from [done], after the attempt has ended:
     * the note cannot appear while the screen is still provisional or before the model's chance.
     */
    private fun keptFloorBecauseIncomplete(r: IntakeResult): Boolean =
        when (r.model.outcome) {
            ModelOutcome.NO_ANSWER, ModelOutcome.REJECTED -> true
            ModelOutcome.NOT_NEEDED, ModelOutcome.ACCEPTED, ModelOutcome.NO_MODEL, ModelOutcome.NO_PROMPT, ModelOutcome.BACKING_OFF -> false
        }

    private fun problem(outcome: IntakeOutcome): Screen {
        val line =
            when (outcome) {
                IntakeOutcome.NoText -> R.string.intake_no_text
                IntakeOutcome.Unsupported -> R.string.intake_unsupported
                is IntakeOutcome.Unreadable -> R.string.intake_unreadable
                is IntakeOutcome.Failed -> R.string.verdict_failed
                is IntakeOutcome.Judged -> R.string.verdict_idle
            }
        return Screen(Tone.PROBLEM, R.string.verdict_problem_title, final = false, lines = listOf(Line(line)), action = Action.BACK)
    }

    /** Why a REAL is REAL: the allowlist entry the sender matched. */
    private fun realWhy(key: SenderKey, look: Lookups): Line =
        when (key) {
            is SenderKey.Header -> Line(R.string.verdict_real_header, key.key)
            is SenderKey.Phone ->
                contact(key, look)?.let { Line(R.string.verdict_real_contact, it.name.ifBlank { it.number }, it.number) }
                    ?: Line(R.string.verdict_real_number, key.key)
        }

    /** The matched entry as a short phrase for the wait: a header, or a contact's name. */
    private fun matched(key: SenderKey, look: Lookups): Arg =
        when (key) {
            is SenderKey.Header -> Arg.Plain(key.key)
            is SenderKey.Phone -> Arg.Plain(contact(key, look)?.name?.ifBlank { null } ?: key.key)
        }

    private fun contact(key: SenderKey.Phone, look: Lookups): AllowlistedContact? =
        look.contacts.firstOrNull { AllowlistRepository.numberKey(it.number) == key.key }

    /** What the message asks for, from core's signals; null when it asks for none of them. */
    private fun asks(signals: Signals?): Line? {
        val s = signals ?: return null
        val ids =
            buildList {
                if (s.money) add(R.string.verdict_asks_money)
                if (s.otp) add(R.string.verdict_asks_otp)
                if (s.credentials) add(R.string.verdict_asks_credentials)
                if (s.urgency) add(R.string.verdict_asks_urgency)
            }
        return if (ids.isEmpty()) null else Line(R.string.verdict_asks_for, listOf(Arg.Joined(ids)))
    }

    /**
     * Where the verdict came from (`IntakeResult.model`): the signature scan for a settled
     * message, the model on this phone (and which), the cloud, or no model answer, labelled
     * as such, when the model was needed and did not answer.
     */
    fun source(r: IntakeResult): Pair<Line, Line> {
        val m = r.model
        return when (m.outcome) {
            ModelOutcome.NOT_NEEDED ->
                if (r.stage == Stage.SETTLED) {
                    Line(R.string.verdict_chip_scan) to Line(R.string.verdict_source_scan)
                } else {
                    Line(R.string.verdict_chip_no_answer) to Line(R.string.verdict_source_no_model)
                }
            ModelOutcome.ACCEPTED ->
                when (m.path) {
                    AnswerPath.ON_DEVICE -> {
                        val chip = Line(R.string.verdict_chip_device, listOf(Arg.Res(modelName(m.model))))
                        val first = m.retry
                        chip to
                            if (first == null) {
                                Line(R.string.verdict_source_device, listOf(Arg.Res(modelName(m.model))))
                            } else {
                                Line(R.string.verdict_source_device_retry, listOf(Arg.Res(modelName(m.model)), Arg.Res(modelName(first.model))))
                            }
                    }
                    AnswerPath.CLOUD -> Line(R.string.verdict_chip_cloud) to Line(R.string.verdict_source_cloud)
                    AnswerPath.NONE -> Line(R.string.verdict_chip_no_answer) to Line(R.string.verdict_source_no_answer)
                }
            ModelOutcome.NO_ANSWER -> Line(R.string.verdict_chip_no_answer) to Line(R.string.verdict_source_no_answer)
            ModelOutcome.REJECTED -> Line(R.string.verdict_chip_no_answer) to Line(R.string.verdict_source_rejected)
            ModelOutcome.BACKING_OFF -> Line(R.string.verdict_chip_no_answer) to Line(R.string.verdict_source_busy)
            ModelOutcome.NO_MODEL -> Line(R.string.verdict_chip_no_answer) to Line(R.string.verdict_source_no_model)
            ModelOutcome.NO_PROMPT -> Line(R.string.verdict_chip_no_answer) to Line(R.string.verdict_source_no_prompt)
        }
    }

    fun modelName(model: AnsweringModel): Int =
        when (model) {
            AnsweringModel.NANO_V4_FAST -> R.string.verdict_model_nano4_fast
            AnsweringModel.NANO_V4_FULL -> R.string.verdict_model_nano4_full
            AnsweringModel.NANO_V3 -> R.string.verdict_model_nano3
            AnsweringModel.CLOUD -> R.string.verdict_model_cloud
            AnsweringModel.NONE -> R.string.verdict_model_none
        }

    /** The block guide for a channel: the app cannot block a sender itself, so it says how. */
    fun blockSteps(channel: ReportChannel): Int =
        when (channel) {
            ReportChannel.SMS -> R.string.verdict_block_steps_sms
            ReportChannel.CHAT -> R.string.verdict_block_steps_chat
            ReportChannel.CALL -> R.string.verdict_block_steps_call
        }
}
