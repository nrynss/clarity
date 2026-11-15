package app.clarity.android.intake

import android.content.Context
import android.net.Uri
import com.google.mlkit.vision.common.InputImage
import com.google.mlkit.vision.text.TextRecognition
import com.google.mlkit.vision.text.latin.TextRecognizerOptions
import kotlinx.coroutines.tasks.await

/**
 * On-device OCR with the bundled Latin model (`com.google.mlkit:text-recognition`, not the
 * Play-services download), so it works offline. The image arrives as a content URI the
 * sender granted; no storage permission is involved.
 */
class MlKitTextReader(private val context: Context) : ImageTextReader {
    private val recognizer = TextRecognition.getClient(TextRecognizerOptions.DEFAULT_OPTIONS)

    override suspend fun read(uri: String): String {
        val image = InputImage.fromFilePath(context, Uri.parse(uri))
        return recognizer.process(image).await().text
    }

    fun close() = recognizer.close()
}
