package app.clarity.android.auth

/**
 * The only account fact the allowlist sync needs: an opaque Firebase uid. No e-mail, name or
 * other account detail is read, stored or logged anywhere on this path.
 */
data class SignedInAccount(val uid: String)

/**
 * What the allowlist sync needs from sign-in. [currentAccount] is null when signed out, when
 * sign-in is not configured, or when auth is unavailable — in all three cases the sync writes
 * nothing. [isConfigured] distinguishes "this build cannot sign in" from "signed out".
 */
interface AuthGateway {
    fun currentAccount(): SignedInAccount?
    fun isConfigured(): Boolean
}

/** A gateway that is always signed out: the fail-safe when Firebase or sign-in is unavailable. */
object SignedOutGateway : AuthGateway {
    override fun currentAccount(): SignedInAccount? = null
    override fun isConfigured(): Boolean = false
}

/** Where the Google web client id comes from. Configuration or a resource — never a constant. */
interface SignInConfig {
    fun webClientId(): String
}

/** A config source with a fixed value, for tests and for wiring from a resource string. */
class FixedSignInConfig(private val value: String) : SignInConfig {
    override fun webClientId(): String = value
}

/**
 * Pure decision: sign-in is possible only when there is a Firebase app and a web client id.
 * The local client config has no `oauth_client`, so the id is blank and sync stays off.
 */
fun signInIsConfigured(appPresent: Boolean, webClientId: String): Boolean =
    appPresent && webClientId.isNotBlank()
