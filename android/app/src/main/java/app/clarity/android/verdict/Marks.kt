package app.clarity.android.verdict

import app.clarity.android.R

/**
 * The verdict screen's images (T8.10), drawn from the SVG sources in `docs/img/app/`: one mark
 * per verdict and one per place a verdict came from. Every image sits beside text that says the
 * same thing (the headline, the chip), so each is decorative and the words carry the meaning.
 */
object Marks {
    /**
     * The mark in the hero's badge. A screen still waiting ([Tone.PENDING]) has none: it shows
     * the checking visual instead, so nothing provisional ever wears a verdict's mark.
     */
    fun verdict(tone: Tone): Int? =
        when (tone) {
            Tone.REAL -> R.drawable.mark_real
            Tone.ASK -> R.drawable.mark_ask
            Tone.FAKE -> R.drawable.mark_fake
            Tone.PROBLEM -> R.drawable.mark_problem
            Tone.PENDING -> null
        }

    /** The mark beside the "How Clarity decided" chip; none for a chip that names no source. */
    fun source(chip: Line?): Int? =
        when (chip?.res) {
            R.string.verdict_chip_scan -> R.drawable.source_scan
            R.string.verdict_chip_device, R.string.verdict_chip_device_waiting -> R.drawable.source_device
            R.string.verdict_chip_cloud -> R.drawable.source_cloud
            else -> null
        }
}
