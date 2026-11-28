package app.clarity.android.model

import com.google.firebase.ai.OnDeviceModelStatus
import com.google.firebase.ai.type.PublicPreviewAPI
import org.junit.Assert.assertEquals
import org.junit.Test

@OptIn(PublicPreviewAPI::class)
class OnDeviceCheckTest {
    private val available = OnDeviceModelStatus.AVAILABLE
    private val unavailable = OnDeviceModelStatus.UNAVAILABLE
    private val downloadable = OnDeviceModelStatus.DOWNLOADABLE
    private val downloading = OnDeviceModelStatus.DOWNLOADING

    @Test
    fun bothUnavailableIsTheCloud() {
        // The Pixel 7 Pro's stub AICore: fast_status=UNAVAILABLE stable_status=UNAVAILABLE.
        assertEquals(OnDeviceCheck.UNAVAILABLE, OnDeviceCheck.of(unavailable, unavailable))
        // A build with no Nano 4 extension and the stable model unavailable.
        assertEquals(OnDeviceCheck.UNAVAILABLE, OnDeviceCheck.of(null, unavailable, fastMissing = true))
    }

    @Test
    fun eitherAvailableIsThisPhone() {
        assertEquals(OnDeviceCheck.AVAILABLE, OnDeviceCheck.of(available, unavailable))
        assertEquals(OnDeviceCheck.AVAILABLE, OnDeviceCheck.of(unavailable, available))
        assertEquals(OnDeviceCheck.AVAILABLE, OnDeviceCheck.of(available, available))
        assertEquals(OnDeviceCheck.AVAILABLE, OnDeviceCheck.of(null, available, fastMissing = true))
    }

    @Test
    fun anythingElseIsNotKnown() {
        // A status the check could not read, or a model still to download, names no place.
        assertEquals(OnDeviceCheck.UNKNOWN, OnDeviceCheck.of(null, null))
        assertEquals(OnDeviceCheck.UNKNOWN, OnDeviceCheck.of(null, unavailable))
        assertEquals(OnDeviceCheck.UNKNOWN, OnDeviceCheck.of(unavailable, null))
        assertEquals(OnDeviceCheck.UNKNOWN, OnDeviceCheck.of(unavailable, downloadable))
        assertEquals(OnDeviceCheck.UNKNOWN, OnDeviceCheck.of(downloading, unavailable))
    }

    @Test
    fun beforeTheCheckRunsNothingIsKnown() {
        assertEquals(OnDeviceCheck.UNKNOWN, VerdictModels.onDevice)
    }
}
