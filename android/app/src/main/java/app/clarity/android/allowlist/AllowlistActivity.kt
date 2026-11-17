package app.clarity.android.allowlist

import android.Manifest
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
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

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
 */
class AllowlistActivity : ComponentActivity() {
    private lateinit var senderInput: EditText
    private lateinit var sendersList: LinearLayout
    private lateinit var contactsList: LinearLayout
    private lateinit var trustedValue: TextView
    private lateinit var status: TextView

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
        setContentView(buildScreen())
        refresh()
        if (intent.getBooleanExtra(PROOF_EXTRA, false)) runProof()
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
        when (pendingPurpose) {
            Purpose.ALLOWLISTED -> repository.addContact(name, number)
            Purpose.TRUSTED -> repository.setTrusted(name, number)
        }
        Log.i(TAG, "ALLOWLIST changed: contacts=${repository.contacts().size} senders=${repository.senders().size} trusted=${repository.trusted() != null}")
        refresh()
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
        if (repository.addSender(senderInput.text.toString())) {
            senderInput.setText("")
            note("")
        } else {
            note(getString(R.string.allowlist_sender_invalid))
        }
        refresh()
    }

    private fun refresh() {
        val repository = PersonalAllowlist.repositoryOrNull() ?: return
        sendersList.removeAllViews()
        val senders = repository.senders()
        if (senders.isEmpty()) {
            sendersList.addView(hint(R.string.allowlist_senders_empty))
        } else {
            senders.forEach { header -> sendersList.addView(row(header) { repository.removeSender(header); refresh() }) }
        }
        contactsList.removeAllViews()
        val contacts = repository.contacts()
        if (contacts.isEmpty()) {
            contactsList.addView(hint(R.string.allowlist_contacts_empty))
        } else {
            contacts.forEach { contact ->
                contactsList.addView(row("${contact.name}  ${contact.number}") { repository.removeContact(contact.number); refresh() })
            }
        }
        val trusted = repository.trusted()
        trustedValue.text = trusted?.let { "${it.name}  ${it.number}" } ?: getString(R.string.allowlist_none)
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
        })
        column.addView(status)
        return ScrollView(this).apply { fitsSystemWindows = true; addView(column) }
    }

    private companion object {
        const val TAG = "ClarityAllowlist"
        const val PROOF_EXTRA = "proof"
    }
}
