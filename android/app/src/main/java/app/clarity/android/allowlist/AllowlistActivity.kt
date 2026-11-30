package app.clarity.android.allowlist

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Bundle
import android.util.Log
import android.view.Gravity
import android.view.View
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.ContextCompat
import androidx.lifecycle.lifecycleScope
import android.provider.ContactsContract
import app.clarity.android.R
import app.clarity.android.auth.FirebaseGoogleAuth
import app.clarity.android.auth.SignInActivity
import com.google.firebase.FirebaseApp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The visible result of a sync attempt; queued is not a failed sync. */
internal fun syncFeedback(result: SyncResult): Int =
    when (result) {
        SyncResult.Synced -> R.string.auth_sync_status_synced
        SyncResult.Queued -> R.string.auth_sync_status_queued
        SyncResult.Failed -> R.string.auth_sync_status_failed
        SyncResult.SkippedSignedOut -> R.string.auth_sync_status_signed_out
        SyncResult.SkippedUnavailable -> R.string.auth_sync_status_unconfigured
    }

/** The visible result of a sender add; null when it changed the list or already held it. */
internal fun senderFeedback(result: AllowlistAddResult): Int? =
    when (result) {
        AllowlistAddResult.ADDED, AllowlistAddResult.ALREADY_PRESENT -> null
        AllowlistAddResult.INVALID -> R.string.allowlist_sender_invalid
        AllowlistAddResult.FULL -> R.string.allowlist_full
    }

/** The visible result of a contact add; null when it changed the list or already held it. */
internal fun contactFeedback(result: AllowlistAddResult): Int? =
    when (result) {
        AllowlistAddResult.ADDED, AllowlistAddResult.ALREADY_PRESENT -> null
        AllowlistAddResult.INVALID -> R.string.allowlist_pick_no_number
        AllowlistAddResult.FULL -> R.string.allowlist_full
    }

/** The visible result of a trusted-contact attempt; null when it was stored. */
internal fun trustedFeedback(result: TrustedContactResult): Int? =
    when (result) {
        TrustedContactResult.SET -> null
        TrustedContactResult.INVALID -> R.string.allowlist_pick_no_number
        TrustedContactResult.TOO_LONG -> R.string.allowlist_trusted_too_long
    }

/**
 * The personal allowlist screen (T5.5): sender headers typed in, contacts picked from the
 * device, the person to ask about an ASK SOMEONE message chosen. All of it goes through
 * [PersonalAllowlist], which the intake engine reads on every message. The contacts
 * permission is asked in context, when the user first picks; without it nothing else on
 * the screen is affected.
 *
 * The two contact sections read differently on purpose (T5.5b): "Trust Contacts" allowlists
 * senders whose numbers are trusted; "Ask someone else" picks the one person an ASK SOMEONE
 * verdict is forwarded to, for that particular message — not a generally trusted contact.
 * The person to ask is set only through the system contact picker; a typed number is
 * deliberately not offered. The picker and its in-context permission flow are unchanged.
 *
 * Launching with `--ez proof true` runs [AllowlistProof] (the Done-when proof, on-device,
 * against the real core) and logs it under `ClarityAllowlist`; it is not part of the UI.
 *
 * T5.5a adds a sync section: sign in with a Google account, push the current document to
 * Firestore under that account and push again after each change. Every push is gated in
 * [AllowlistSync]; signed out or unconfigured, nothing is written and the local allowlist
 * is unchanged. The person-to-ask picker above is not touched by any of this.
 */
class AllowlistActivity : ComponentActivity() {
    private lateinit var senderInput: EditText
    private lateinit var sendersList: LinearLayout
    private lateinit var contactsList: LinearLayout
    private lateinit var trustedValue: TextView
    private lateinit var status: TextView
    private lateinit var syncStatus: TextView
    private lateinit var signInButton: Button
    private lateinit var signOutButton: Button

    /** What a granted-and-picked contact becomes: an allowlisted sender or the person to ask. */
    private enum class Purpose {
        ALLOWLISTED,
        TRUSTED,
    }

    private var pendingPurpose = Purpose.ALLOWLISTED

    private val requestContactsPermission =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
            if (granted) pickContact.launch(null) else note(getString(R.string.allowlist_needs_contacts))
        }

    private val pickContact =
        registerForActivityResult(ActivityResultContracts.PickContact()) { uri -> onPicked(uri) }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Idempotent: the app initialises this in ClarityApp; this covers a direct launch.
        PersonalAllowlist.init(applicationContext)
        // T5.5a: wire the optional Firestore sync from the app's Firebase instance and the
        // configured web client id. With neither present this leaves the local only path.
        AllowlistSyncWiring.configure(
            FirebaseApp.getApps(this).firstOrNull(),
            getString(R.string.auth_web_client_id),
        )
        setContentView(buildScreen())
        refresh()
        if (intent.getBooleanExtra(PROOF_EXTRA, false)) runProof()
    }

    override fun onResume() {
        super.onResume()
        // Coming back from the sign-in screen: re-render the sync state.
        refresh()
    }

    private fun runProof() {
        val repository = PersonalAllowlist.repositoryOrNull()
        if (repository == null) {
            note("proof: no allowlist store")
            return
        }
        lifecycleScope.launch {
            val lines =
                withContext(Dispatchers.Default) {
                    try {
                        AllowlistProof.run(repository)
                    } catch (e: Throwable) {
                        listOf("proof: FAIL — ${e.javaClass.simpleName}")
                    }
                }
            lines.forEach { Log.i(TAG, it) }
            note(lines.last())
        }
    }

    private fun onPicked(uri: Uri?) {
        // Booleans and counts only, never contact data (the intake logging rule).
        Log.i(TAG, "PICK returned=${uri != null} purpose=$pendingPurpose")
        if (uri == null) return
        val picked = readPicked(uri)
        if (picked == null) {
            Log.i(TAG, "PICK unreadable")
            note(getString(R.string.allowlist_pick_no_number))
            return
        }
        val (name, number) = picked
        val repository = PersonalAllowlist.repositoryOrNull() ?: return
        val feedback =
            when (pendingPurpose) {
                Purpose.ALLOWLISTED -> contactFeedback(repository.addContactResult(name, number))
                Purpose.TRUSTED -> trustedFeedback(repository.setTrustedResult(name, number))
            }
        if (feedback != null) {
            // A full list or an over-long trusted contact is refused before any sync: the
            // document did not change, so there is nothing to report as synced.
            note(getString(feedback))
            return
        }
        Log.i(TAG, "ALLOWLIST changed: contacts=${repository.contacts().size} senders=${repository.senders().size} trusted=${repository.trusted() != null}")
        refresh()
        syncInBackground()
    }

    /** The picked contact's display name and first stored number, or null when it has none. */
    private fun readPicked(uri: Uri): Pair<String, String>? {
        val projection = arrayOf(ContactsContract.Contacts._ID, ContactsContract.Contacts.DISPLAY_NAME)
        contentResolver.query(uri, projection, null, null, null)?.use { cursor ->
            Log.i(TAG, "PICK contact query rows=${cursor.count}")
            if (!cursor.moveToFirst()) return null
            val id = cursor.getLong(0)
            val name = cursor.getString(1).orEmpty()
            val where = "${ContactsContract.CommonDataKinds.Phone.CONTACT_ID} = ?"
            contentResolver
                .query(ContactsContract.CommonDataKinds.Phone.CONTENT_URI, null, where, arrayOf(id.toString()), null)
                ?.use { phones ->
                    Log.i(TAG, "PICK phone query rows=${phones.count}")
                    if (phones.moveToFirst()) {
                        val number = phones.getString(phones.getColumnIndexOrThrow(ContactsContract.CommonDataKinds.Phone.NUMBER))
                        if (!number.isNullOrBlank()) return name to number
                    }
                }
        }
        return null
    }

    private fun pickWithPermission(purpose: Purpose) {
        pendingPurpose = purpose
        if (ContextCompat.checkSelfPermission(this, Manifest.permission.READ_CONTACTS) == PackageManager.PERMISSION_GRANTED) {
            pickContact.launch(null)
        } else {
            requestContactsPermission.launch(Manifest.permission.READ_CONTACTS)
        }
    }

    private fun addTypedSender() {
        val repository = PersonalAllowlist.repositoryOrNull() ?: return
        val feedback = senderFeedback(repository.addSenderResult(senderInput.text.toString()))
        if (feedback != null) {
            // Keep the typed text so it can be retried after an entry is removed.
            note(getString(feedback))
            return
        }
        senderInput.setText("")
        note("")
        refresh()
        syncInBackground()
    }

    private fun refresh() {
        val repository = PersonalAllowlist.repositoryOrNull() ?: return
        sendersList.removeAllViews()
        val senders = repository.senders()
        if (senders.isEmpty()) {
            sendersList.addView(hint(R.string.allowlist_senders_empty))
        } else {
            senders.forEach { header ->
                sendersList.addView(
                    row(header) {
                        repository.removeSender(header)
                        refresh()
                        syncInBackground()
                    },
                )
            }
        }
        contactsList.removeAllViews()
        val contacts = repository.contacts()
        if (contacts.isEmpty()) {
            contactsList.addView(hint(R.string.allowlist_contacts_empty))
        } else {
            contacts.forEach { contact ->
                contactsList.addView(
                    row("${contact.name}  ${contact.number}") {
                        repository.removeContact(contact.number)
                        refresh()
                        syncInBackground()
                    },
                )
            }
        }
        val trusted = repository.trusted()
        trustedValue.text = trusted?.let { "${it.name}  ${it.number}" } ?: getString(R.string.allowlist_none)
        refreshSyncStatus()
    }

    /** Best-effort push on a background thread; the gate inside [AllowlistSync] decides. */
    private fun syncInBackground() {
        lifecycleScope.launch {
            val result = withContext(Dispatchers.IO) { PersonalAllowlist.syncNow() }
            // Booleans and a string-resource label only: no account or allowlist data in the UI log.
            note(getString(syncFeedback(result)))
            refreshSyncStatus()
        }
    }

    /** Reflects the auth state only; no account detail is shown or logged. */
    private fun refreshSyncStatus() {
        val auth = PersonalAllowlist.authGateway()
        val signedIn = auth.currentAccount() != null
        val configured = auth.isConfigured()
        syncStatus.text =
            getString(
                when {
                    !configured -> R.string.auth_sync_status_unconfigured
                    signedIn -> R.string.auth_sync_status_signed_in
                    else -> R.string.auth_sync_status_signed_out
                },
            )
        signInButton.visibility = if (configured && !signedIn) View.VISIBLE else View.GONE
        signOutButton.visibility = if (signedIn) View.VISIBLE else View.GONE
    }

    private fun note(message: String) {
        status.text = message
    }

    private fun pad(): Int = (16 * resources.displayMetrics.density).toInt()

    private fun label(res: Int): TextView =
        TextView(this).apply { setText(res); textSize = 16f; setPadding(0, pad(), 0, 0) }

    private fun hint(res: Int): TextView =
        TextView(this).apply { setText(res); setTextAppearance(android.R.style.TextAppearance_Small) }

    private fun button(res: Int, id: Int, onClick: () -> Unit): Button =
        Button(this).apply { setText(res); this.id = id; setOnClickListener { onClick() } }

    private fun row(text: String, onRemove: () -> Unit): View =
        LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            addView(
                TextView(this@AllowlistActivity).apply {
                    this.text = text
                    layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
                },
            )
            addView(button(R.string.allowlist_remove, View.NO_ID) { onRemove() })
        }

    private fun buildScreen(): View {
        senderInput =
            EditText(this).apply {
                id = R.id.allowlist_sender_input
                setHint(R.string.allowlist_senders_hint)
                setSingleLine(true)
            }
        sendersList = LinearLayout(this).apply { id = R.id.allowlist_senders_list; orientation = LinearLayout.VERTICAL }
        contactsList = LinearLayout(this).apply { id = R.id.allowlist_contacts_list; orientation = LinearLayout.VERTICAL }
        trustedValue = TextView(this).apply { id = R.id.allowlist_trusted_value; setPadding(0, pad() / 2, 0, 0) }
        status = TextView(this).apply { id = R.id.allowlist_status; setPadding(0, pad(), 0, 0) }
        syncStatus = TextView(this).apply { setPadding(0, pad() / 2, 0, 0) }
        signInButton =
            button(R.string.auth_sign_in, View.NO_ID) { startActivity(Intent(this, SignInActivity::class.java)) }
        signOutButton =
            button(R.string.auth_sign_out, View.NO_ID) {
                (PersonalAllowlist.authGateway() as? FirebaseGoogleAuth)?.signOut()
                refresh()
                syncInBackground()
            }

        val column =
            LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(pad(), pad(), pad(), pad())
            }
        column.addView(TextView(this).apply { setText(R.string.allowlist_title); textSize = 20f })
        column.addView(label(R.string.allowlist_senders_label))
        column.addView(senderInput)
        column.addView(button(R.string.allowlist_sender_add, R.id.allowlist_sender_add) { addTypedSender() })
        column.addView(sendersList)
        column.addView(label(R.string.allowlist_contacts_label))
        column.addView(hint(R.string.allowlist_contacts_explanation))
        column.addView(button(R.string.allowlist_contact_add, R.id.allowlist_contact_add) { pickWithPermission(Purpose.ALLOWLISTED) })
        column.addView(contactsList)
        column.addView(label(R.string.allowlist_trusted_label))
        column.addView(hint(R.string.allowlist_trusted_explanation))
        column.addView(trustedValue)
        column.addView(button(R.string.allowlist_trusted_add, R.id.allowlist_trusted_add) { pickWithPermission(Purpose.TRUSTED) })
        column.addView(button(R.string.allowlist_trusted_clear, R.id.allowlist_trusted_clear) {
            PersonalAllowlist.repositoryOrNull()?.clearTrusted()
            refresh()
            syncInBackground()
        })
        column.addView(label(R.string.auth_sync_label))
        column.addView(hint(R.string.auth_sync_explanation))
        column.addView(syncStatus)
        column.addView(signInButton)
        column.addView(signOutButton)
        column.addView(button(R.string.auth_sync_now, View.NO_ID) { syncInBackground() })
        column.addView(status)
        return ScrollView(this).apply { fitsSystemWindows = true; addView(column) }
    }

    private companion object {
        const val TAG = "ClarityAllowlist"
        const val PROOF_EXTRA = "proof"
    }
}
