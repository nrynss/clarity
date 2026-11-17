package app.clarity.android.auth

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The pure sign-in decision: a web client id comes from configuration, never from code. */
class AuthConfigTest {
    @Test
    fun signInNeedsBothAFirebaseAppAndAWebClientId() {
        assertTrue(signInIsConfigured(true, "client-id"))
        assertFalse(signInIsConfigured(false, "client-id"))
        assertFalse(signInIsConfigured(true, ""))
        assertFalse(signInIsConfigured(true, "   "))
        assertFalse(signInIsConfigured(false, ""))
    }

    @Test
    fun theSignedOutGatewayNeverHasAnAccount() {
        assertNull(SignedOutGateway.currentAccount())
        assertFalse(SignedOutGateway.isConfigured())
    }

    @Test
    fun aFixedConfigReturnsOnlyWhatItWasGiven() {
        assertEquals("client-id", FixedSignInConfig("client-id").webClientId())
        assertEquals("", FixedSignInConfig("").webClientId())
    }

    @Test
    fun theAccountCarriesOnlyAnOpaqueUid() {
        assertEquals("opaque-uid", SignedInAccount("opaque-uid").uid)
    }
}
