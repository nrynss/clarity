package app.clarity.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ConfigTest {
    @Test
    fun firebaseValuesNeedKeyAppIdAndProject() {
        val full = FirebaseValues("k", "a", "p", "", "")
        assertTrue(full.isComplete)
        assertFalse(full.copy(apiKey = "").isComplete)
        assertFalse(full.copy(appId = " ").isComplete)
        assertFalse(full.copy(projectId = "").isComplete)
    }

    @Test
    fun remoteConfigDefaultsKeepTheBundledPack() {
        // Empty pack and version 0: until a fetch succeeds the app uses what it ships with.
        assertEquals("", RemoteConfigKeys.defaults[RemoteConfigKeys.DEFINITIONS_PACK])
        assertEquals(0L, RemoteConfigKeys.defaults[RemoteConfigKeys.DEFINITIONS_VERSION])
        assertEquals(2, RemoteConfigKeys.defaults.size)
    }

    @Test
    fun syntheticProbeTextIsInventedData() {
        // AGENTS.md rule 6: invented names, undiallable numbers, .example URLs.
        assertTrue(CoreBridge.SYNTHETIC_TEXT.contains(".example/"))
        assertTrue(CoreBridge.SYNTHETIC_TEXT.contains("0123456789"))
    }
}
