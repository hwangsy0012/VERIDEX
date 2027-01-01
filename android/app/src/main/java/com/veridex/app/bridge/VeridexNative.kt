package com.veridex.app.bridge

object VeridexNative {
    init {
        System.loadLibrary("veridex_ffi")
    }

    external fun nativeInit(dataDir: String): String
    external fun nativeCall(action: String, payloadJson: String): String
    external fun nativeReadAsset(cardId: String, filename: String): ByteArray?
    external fun nativeSaveAsset(cardId: String, filename: String, bytes: ByteArray): String
}
