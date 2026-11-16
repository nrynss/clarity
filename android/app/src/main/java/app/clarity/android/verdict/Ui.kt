package app.clarity.android.verdict

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import app.clarity.android.R

/**
 * The few building blocks the app's screens share (the home screen, the check screen and the
 * verdict screen): programmatic views, as T5.2 and T5.5 built theirs, with the colours in
 * `res/values/verdict_colors.xml`.
 */
object Ui {
    fun dp(context: Context, value: Int): Int = (value * context.resources.displayMetrics.density).toInt()

    fun color(context: Context, id: Int): Int = context.getColor(id)

    fun rounded(fill: Int, radiusPx: Float, strokePx: Int = 0, stroke: Int = 0): GradientDrawable =
        GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = radiusPx
            setColor(fill)
            if (strokePx > 0) setStroke(strokePx, stroke)
        }

    fun column(context: Context, padH: Int = 20, padV: Int = 0): LinearLayout =
        LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(context, padH), dp(context, padV), dp(context, padH), dp(context, padV))
        }

    fun text(context: Context, sizeSp: Float, colorId: Int, bold: Boolean = false): TextView =
        TextView(context).apply {
            setTextSize(TypedValue.COMPLEX_UNIT_SP, sizeSp)
            setTextColor(color(context, colorId))
            if (bold) typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
            setLineSpacing(0f, 1.15f)
        }

    /** A full-width filled button: the screen's one primary action. */
    fun primary(context: Context, fill: Int, label: CharSequence, onClick: () -> Unit): Button =
        button(context, label, onClick).apply {
            setTextColor(color(context, R.color.clarity_on_tone))
            background =
                RippleDrawable(
                    ColorStateList.valueOf(color(context, R.color.clarity_ripple)),
                    rounded(fill, dp(context, 16).toFloat()),
                    null,
                )
        }

    /** A full-width outlined button: a second action. */
    fun secondary(context: Context, ink: Int, label: CharSequence, onClick: () -> Unit): Button =
        button(context, label, onClick).apply {
            setTextColor(ink)
            background =
                RippleDrawable(
                    ColorStateList.valueOf(color(context, R.color.clarity_ripple)),
                    rounded(color(context, R.color.clarity_surface), dp(context, 16).toFloat(), dp(context, 2), ink),
                    null,
                )
        }

    /** A borderless text button for a quiet way out. */
    fun link(context: Context, ink: Int, label: CharSequence, onClick: () -> Unit): Button =
        button(context, label, onClick).apply {
            setTextColor(ink)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 16f)
            background =
                RippleDrawable(ColorStateList.valueOf(color(context, R.color.clarity_ripple)), null, rounded(0xFFFFFFFF.toInt(), dp(context, 12).toFloat()))
            minHeight = dp(context, 48)
        }

    private fun button(context: Context, label: CharSequence, onClick: () -> Unit): Button =
        Button(context).apply {
            text = label
            isAllCaps = false
            stateListAnimator = null
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 18f)
            typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
            gravity = Gravity.CENTER
            minHeight = dp(context, 56)
            setPadding(dp(context, 16), dp(context, 12), dp(context, 16), dp(context, 12))
            setOnClickListener { onClick() }
        }

    fun matchWidth(topMarginPx: Int = 0): LinearLayout.LayoutParams =
        LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
            topMargin = topMarginPx
        }

    fun gap(context: Context, heightDp: Int): View =
        View(context).apply { layoutParams = LinearLayout.LayoutParams(1, dp(context, heightDp)) }
}
