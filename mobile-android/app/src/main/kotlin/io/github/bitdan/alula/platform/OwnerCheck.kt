package io.github.bitdan.alula.platform

import android.app.KeyguardManager
import android.content.Context
import android.hardware.biometrics.BiometricManager.Authenticators.BIOMETRIC_STRONG
import android.hardware.biometrics.BiometricManager.Authenticators.DEVICE_CREDENTIAL
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import kotlin.coroutines.resume
import kotlinx.coroutines.suspendCancellableCoroutine

enum class OwnerCheck {
    Confirmed,
    Refused,

    /** The device has no screen lock, so nobody can be told apart from its owner. */
    NoScreenLock,
}

/** Asks for a fingerprint, a face or the screen lock, whichever the device has. */
suspend fun checkOwner(context: Context, title: String, text: String): OwnerCheck {
    if (!context.getSystemService(KeyguardManager::class.java).isDeviceSecure) return OwnerCheck.NoScreenLock
    val prompt = BiometricPrompt.Builder(context).setTitle(title).setDescription(text).setConfirmationRequired(true).allowScreenLock().build()
    return suspendCancellableCoroutine { waiting ->
        val cancel = CancellationSignal()
        waiting.invokeOnCancellation { cancel.cancel() }
        val answer = object : BiometricPrompt.AuthenticationCallback() {
            override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) = finish(OwnerCheck.Confirmed)

            /** Also when the user closes it. One finger that does not match is no error, the prompt goes on. */
            override fun onAuthenticationError(code: Int, message: CharSequence) = finish(OwnerCheck.Refused)

            private fun finish(result: OwnerCheck) {
                if (waiting.isActive) waiting.resume(result)
            }
        }
        prompt.authenticate(cancel, context.mainExecutor, answer)
    }
}

@Suppress("DEPRECATION")
private fun BiometricPrompt.Builder.allowScreenLock(): BiometricPrompt.Builder =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) setAllowedAuthenticators(BIOMETRIC_STRONG or DEVICE_CREDENTIAL) else setDeviceCredentialAllowed(true)
