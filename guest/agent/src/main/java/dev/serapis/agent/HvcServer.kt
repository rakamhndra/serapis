package dev.serapis.agent

import android.util.Log
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.File
import org.json.JSONObject

/**
 * Serves the `hvc3` channel.
 *
 * The framing matches `serapis-agent-protocol`: a little-endian `u32` length that covers the kind
 * byte and the payload, then the kind byte, then the payload (see [Frames]).
 *
 * A [Frames.EVENT] frame is the handshake: the host sends an 8-byte token and expects the same
 * bytes back. Any other frame is a [Frames.RPC_REQUEST] and its reply is a [Frames.RPC_RESPONSE].
 */
class HvcServer(private val device: File, private val commands: Commands) {
    fun run() {
        Log.i(TAG, "opening ${device.absolutePath}")
        val input = openFor("reading") { DataInputStream(device.inputStream().buffered()) } ?: return
        input.use {
            val output =
                openFor("writing") { DataOutputStream(device.outputStream().buffered()) } ?: return
            output.use { serve(it, input) }
        }
    }

    private fun serve(output: DataOutputStream, input: DataInputStream) {
        while (true) {
            val length = try {
                Integer.reverseBytes(input.readInt())
            } catch (_: Exception) {
                Log.i(TAG, "channel closed")
                return
            }
            if (length !in 1..Frames.MAX_FRAME) {
                Log.e(TAG, "invalid frame length: $length")
                return
            }
            // Guard the whole frame, not just the length: an EOF after the length would
            // otherwise throw and kill the process (and the hvc4 writer with it).
            val kind: Int
            val payload: ByteArray
            try {
                kind = input.readUnsignedByte()
                payload = ByteArray(length - 1).also { input.readFully(it) }
            } catch (_: Exception) {
                Log.i(TAG, "channel closed mid-frame")
                return
            }
            handle(output, kind, payload)
        }
    }

    /**
     * Open the console device, retrying a few times: it can be missing for a moment at boot. A
     * final failure is logged, so this daemon thread does not die silently with no channel.
     */
    private fun <T> openFor(what: String, open: () -> T): T? {
        repeat(OPEN_ATTEMPTS) { attempt ->
            try {
                return open()
            } catch (error: Exception) {
                Log.w(
                    TAG,
                    "cannot open ${device.absolutePath} for $what (attempt ${attempt + 1})",
                    error,
                )
                Thread.sleep(OPEN_RETRY_MS)
            }
        }
        Log.e(TAG, "giving up opening ${device.absolutePath} for $what")
        return null
    }

    private fun handle(output: DataOutputStream, kind: Int, payload: ByteArray) {
        when (kind) {
            Frames.EVENT -> Frames.write(output, Frames.EVENT, payload)
            Frames.RPC_REQUEST -> {
                val reply = commands.dispatch(payload)
                if (!Frames.write(output, Frames.RPC_RESPONSE, reply)) {
                    // An error frame is small and always fits; report the failure so the host is
                    // not left waiting out its deadline.
                    Log.e(TAG, "reply too large for one frame: ${reply.size} bytes")
                    val error = Json.error(requestId(payload), "reply too large for one frame")
                    Frames.write(output, Frames.RPC_RESPONSE, error)
                }
            }
            else -> Log.w(TAG, "ignoring frame kind $kind")
        }
    }

    private fun requestId(payload: ByteArray): Long = try {
        JSONObject(String(payload, Charsets.UTF_8)).optLong("id")
    } catch (_: Exception) {
        0L
    }

    private companion object {
        const val TAG = "SerapisAgent"
        const val OPEN_ATTEMPTS = 10
        const val OPEN_RETRY_MS = 500L
    }
}
